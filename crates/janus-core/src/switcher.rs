//! Eigener Fensterumschalter für Alt+Tab.
//!
//! Jeder Desktop hat einen eigenen Alt+Tab-Umschalter, und viele davon sind
//! nicht barrierefrei. Deshalb übernimmt Janus Alt+Tab selbst, sobald die
//! Plattform eine Fensterliste liefern kann (X11 mit jedem Fenstermanager,
//! Wayland mit wlr-foreign-toplevel):
//!
//! * **Alt+Tab** – nächstes Fenster ansagen (Umschalt+Tab: voriges).
//!   Solange Alt gehalten wird, gehen auch die Pfeiltasten.
//! * **Alt loslassen** (oder Eingabe) – gewähltes Fenster nach vorne holen.
//! * **Escape** – abbrechen, nichts ändert sich.
//!
//! Der Ablauf ist rein: Der erste Tab verlangt die Fensterliste
//! ([`Effect::Switcher`] mit [`SwitcherRequest::List`]), die Plattform
//! antwortet mit [`Event::WindowList`](crate::Event::WindowList). Tabs, die
//! vorher kommen, werden mitgezählt.

use crate::effect::{Effect, Priority, SwitcherRequest};
use crate::reducer::State;

/// Ein Fenster in der Liste, das zuletzt benutzte zuerst.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowEntry {
    /// Kennung der Plattform (X11-Fensternummer, Wayland-Objekt …).
    pub id: String,
    pub title: String,
    pub app: String,
}

#[derive(Debug, Default)]
pub struct Switcher {
    /// Kann die Plattform Fenster auflisten und aktivieren? Nur dann fängt
    /// Janus Alt+Tab ab; sonst bleibt es beim Umschalter des Desktops.
    pub available: bool,
    /// Wird gerade umgeschaltet (Alt gehalten, mindestens ein Tab)?
    pub active: bool,
    list: Option<Vec<WindowEntry>>,
    index: usize,
    /// Schritte, die vor dem Eintreffen der Liste kamen.
    pending: i64,
    /// Titel des zuletzt per Umschalter gewählten Fensters (damit Janus ihn
    /// nach dem Wechsel nicht noch einmal ansagt).
    pub committed_title: Option<String>,
}

impl Switcher {
    fn current(&self) -> Option<&WindowEntry> {
        self.list.as_ref()?.get(self.index)
    }
}

/// Wie ein Fenster angesagt wird.
fn label(w: &WindowEntry) -> String {
    match (w.title.trim(), w.app.trim()) {
        ("", "") => crate::i18n::tr("Fenster ohne Namen", "Untitled window").into(),
        ("", app) => app.into(),
        (title, _) => title.into(),
    }
}

fn announce(state: &mut State) -> Vec<Effect> {
    let Some(w) = state.switcher.current() else {
        return vec![];
    };
    let text = label(w);
    let mut fx = vec![
        Effect::StopSpeech,
        Effect::Speak {
            text: text.clone(),
            priority: Priority::Interrupt,
        },
    ];
    if state.braille_cells > 0 {
        state.braille_cursor = None;
        state.braille_caret = None;
        state.braille_text = text;
        state.braille_offset = 0;
        fx.extend(crate::reducer::braille_refresh(state));
    }
    fx
}

/// Ein Schritt vor (`+1`) oder zurück (`-1`).
pub fn step(state: &mut State, dir: i64) -> Vec<Effect> {
    let sw = &mut state.switcher;
    if !sw.active {
        sw.active = true;
        sw.list = None;
        sw.index = 0;
        sw.pending = dir;
        return vec![Effect::Switcher(SwitcherRequest::List)];
    }
    match &sw.list {
        None => {
            sw.pending += dir;
            vec![]
        }
        Some(list) if list.is_empty() => vec![],
        Some(list) => {
            let n = list.len() as i64;
            sw.index = (sw.index as i64 + dir).rem_euclid(n) as usize;
            announce(state)
        }
    }
}

/// Die Plattform hat die Fensterliste geschickt.
pub fn on_list(state: &mut State, list: Vec<WindowEntry>) -> Vec<Effect> {
    let sw = &mut state.switcher;
    if !sw.active {
        return vec![]; // Alt wurde schon losgelassen oder abgebrochen.
    }
    if list.is_empty() {
        sw.active = false;
        return vec![Effect::Speak {
            text: crate::i18n::tr("Keine Fenster", "No windows").into(),
            priority: Priority::Interrupt,
        }];
    }
    let n = list.len() as i64;
    // Eintrag 0 ist das Fenster, das gerade vorne ist.
    sw.index = sw.pending.rem_euclid(n) as usize;
    sw.pending = 0;
    let only_one = list.len() == 1;
    sw.list = Some(list);
    let mut fx = announce(state);
    if only_one {
        fx.push(Effect::Speak {
            text: crate::i18n::tr("einziges Fenster", "only window").into(),
            priority: Priority::Normal,
        });
    }
    fx
}

/// Alt losgelassen oder Eingabe: gewähltes Fenster nach vorne holen.
pub fn commit(state: &mut State) -> Vec<Effect> {
    let sw = &mut state.switcher;
    sw.active = false;
    let chosen = sw.current().cloned();
    sw.list = None;
    match chosen {
        // Das Fenster, das ohnehin vorne ist: nichts tun.
        Some(_) if sw.index == 0 => vec![],
        Some(w) => {
            sw.committed_title = Some(w.title.clone());
            vec![Effect::Switcher(SwitcherRequest::Activate(w.id))]
        }
        None => vec![],
    }
}

/// Escape: abbrechen.
pub fn cancel(state: &mut State) -> Vec<Effect> {
    let sw = &mut state.switcher;
    sw.active = false;
    sw.list = None;
    vec![
        Effect::StopSpeech,
        Effect::Speak {
            text: crate::i18n::tr("Abgebrochen", "Cancelled").into(),
            priority: Priority::Interrupt,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{code, on_key, KeyEvent};

    fn win(id: &str, title: &str) -> WindowEntry {
        WindowEntry {
            id: id.into(),
            title: title.into(),
            app: String::new(),
        }
    }

    fn spoken(fx: &[Effect]) -> Vec<String> {
        fx.iter()
            .filter_map(|e| match e {
                Effect::Speak { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    fn forwards(fx: &[Effect]) -> Vec<(u16, i32)> {
        fx.iter()
            .filter_map(|e| match e {
                Effect::ForwardKey { code, value } => Some((*code, *value)),
                _ => None,
            })
            .collect()
    }

    fn ready() -> State {
        let mut s = State::new();
        s.switcher.available = true;
        s
    }

    #[test]
    fn alt_tab_cycles_and_activates() {
        let mut s = ready();
        let mut fx = on_key(&mut s, KeyEvent::down(code::LEFTALT, 0));
        assert_eq!(forwards(&fx), vec![(code::LEFTALT, 1)]);
        fx = on_key(&mut s, KeyEvent::down(code::TAB, 10));
        assert!(fx.contains(&Effect::Switcher(SwitcherRequest::List)));
        assert!(forwards(&fx).is_empty(), "Tab darf nicht durchgehen");
        // Zweiter Tab, bevor die Liste da ist.
        on_key(&mut s, KeyEvent::up(code::TAB, 20));
        on_key(&mut s, KeyEvent::down(code::TAB, 30));
        let fx = on_list(
            &mut s,
            vec![win("1", "Terminal"), win("2", "Firefox"), win("3", "Caja")],
        );
        assert_eq!(spoken(&fx), vec!["Caja"]);
        let fx = on_key(&mut s, KeyEvent::down(code::TAB, 40));
        assert_eq!(spoken(&fx), vec!["Terminal"]); // rundherum
        let mut sh = on_key(&mut s, KeyEvent::down(code::LEFTSHIFT, 50));
        sh.extend(on_key(&mut s, KeyEvent::down(code::TAB, 60)));
        assert_eq!(spoken(&sh), vec!["Caja"]);
        on_key(&mut s, KeyEvent::up(code::LEFTSHIFT, 70));
        let fx = on_key(&mut s, KeyEvent::up(code::LEFTALT, 80));
        assert!(fx.contains(&Effect::Switcher(SwitcherRequest::Activate("3".into()))));
        // Alt wird losgelassen weitergereicht, vorher eine harmlose Taste,
        // damit Programme die Menüleiste nicht öffnen.
        let f = forwards(&fx);
        assert_eq!(f.last(), Some(&(code::LEFTALT, 0)));
        assert!(f.contains(&(code::F24, 1)));
        assert!(!s.switcher.active);
    }

    #[test]
    fn escape_cancels() {
        let mut s = ready();
        on_key(&mut s, KeyEvent::down(code::LEFTALT, 0));
        on_key(&mut s, KeyEvent::down(code::TAB, 10));
        on_list(&mut s, vec![win("1", "A"), win("2", "B")]);
        let fx = on_key(&mut s, KeyEvent::down(code::ESC, 20));
        assert_eq!(spoken(&fx), vec!["Abgebrochen"]);
        assert!(forwards(&fx).is_empty());
        let fx = on_key(&mut s, KeyEvent::up(code::LEFTALT, 30));
        assert!(!fx
            .iter()
            .any(|e| matches!(e, Effect::Switcher(SwitcherRequest::Activate(_)))));
    }

    #[test]
    fn without_platform_support_alt_tab_passes() {
        let mut s = State::new();
        on_key(&mut s, KeyEvent::down(code::LEFTALT, 0));
        let fx = on_key(&mut s, KeyEvent::down(code::TAB, 10));
        assert_eq!(forwards(&fx), vec![(code::TAB, 1)]);
    }

    #[test]
    fn late_list_after_release_is_ignored() {
        let mut s = ready();
        on_key(&mut s, KeyEvent::down(code::LEFTALT, 0));
        on_key(&mut s, KeyEvent::down(code::TAB, 10));
        on_key(&mut s, KeyEvent::up(code::LEFTALT, 20));
        assert!(on_list(&mut s, vec![win("1", "A"), win("2", "B")]).is_empty());
    }

    #[test]
    fn single_window() {
        let mut s = ready();
        on_key(&mut s, KeyEvent::down(code::LEFTALT, 0));
        on_key(&mut s, KeyEvent::down(code::TAB, 10));
        let fx = on_list(&mut s, vec![win("1", "Terminal")]);
        assert_eq!(spoken(&fx), vec!["Terminal", "einziges Fenster"]);
        let fx = on_key(&mut s, KeyEvent::up(code::LEFTALT, 20));
        assert!(!fx
            .iter()
            .any(|e| matches!(e, Effect::Switcher(SwitcherRequest::Activate(_)))));
    }
}

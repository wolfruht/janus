//! Der Reducer: `reduce(&mut State, Input) -> Vec<Effect>`.
//!
//! Hier steckt die eigentliche Screenreader-Logik. Keine Plattform-APIs,
//! keine Threads, keine Ein-/Ausgabe – nur Daten rein, Daten raus.

use crate::browse::{self, Browse};
use crate::effect::{Action, Effect, Priority};
use crate::event::{Command, Event, Input};
use crate::i18n::{describe_for_braille, describe_for_speech, describe_for_speech_opts, tr};
use crate::keys::{self, KeyState};
use crate::sounds::SoundConfig;
use crate::tree::Node;
use crate::tree::{NodeId, Role, StateSet, Tree};

#[derive(Debug, Default)]
pub struct State {
    pub tree: Tree,
    /// Wo der Tastaturfokus ist.
    pub focus: Option<NodeId>,
    /// Wo der Navigator (Objektnavigation, "Review-Cursor") steht.
    pub navigator: Option<NodeId>,
    /// Anwendung, die zuletzt angesagt wurde (für "Wechsel zu ...").
    pub last_app: Option<NodeId>,
    /// Fenster, das zuletzt angesagt wurde.
    pub last_window: Option<NodeId>,
    /// Breite der Braillezeile, 0 = keine.
    pub braille_cells: usize,
    /// Aktueller Braille-Text und Blätterposition.
    pub braille_text: String,
    pub braille_offset: usize,
    /// Cursorposition (Zeichen) im Braille-Text, falls ein Textcursor gezeigt wird.
    pub braille_cursor: Option<usize>,
    /// Zeigt die Zeile gerade eine Textzeile? (Objekt, Zeilenanfang im Text,
    /// Länge der Beschriftung davor) – für die Routing-Tasten.
    pub braille_caret: Option<(NodeId, usize, usize)>,
    /// Zuletzt als ganze Zeile angesagte Tabellenzelle (gegen Doppelansage
    /// durch das folgende Fokusereignis).
    pub last_row: Option<NodeId>,
    /// Kam seit dem letzten Fensterwechsel ein Fokusereignis?
    pub focus_since_foreground: bool,
    /// Zustand der Tastatur (Modifier, Janus-Taste).
    pub keys: KeyState,
    /// Lesemodus, solange der Fokus in einem Dokument ist.
    pub browse: Option<Browse>,
    /// Das Fenster, das laut Fenstermanager vorne ist.
    pub foreground: Option<Foreground>,
    /// Ist mindestens eine Wine-Brücke verbunden?
    pub wine_bridge: bool,
    /// Gerade eben fokussiert (bis zur nächsten Taste): verhindert, dass die
    /// Zeile nach einem Fokuswechsel doppelt gelesen wird.
    pub just_focused: Option<NodeId>,
    /// Objektnavigation wartet auf nachgeladene Kinder dieses Knotens.
    pub pending_nav: Option<(NodeId, Command)>,
    /// Knoten, deren Kinder schon angefordert wurden.
    pub children_requested: std::collections::HashSet<NodeId>,
    /// Gruppen, mit denen gerade interagiert wird (wie bei VoiceOver),
    /// außen zuerst.
    pub interaction: Vec<NodeId>,
    /// Welche Töne das Klangthema hat und wie Rollentöne eingesetzt werden.
    pub sounds: SoundConfig,
    /// Eigener Alt+Tab-Umschalter.
    pub switcher: crate::switcher::Switcher,
    /// Einstellungen aus `~/.config/janus/einstellungen.ini`.
    pub settings: crate::settings::Settings,
    /// Wort, das gerade getippt wird (für das Wortecho).
    pub echo_word: String,
    /// Wurden schon einmal Einstellungen übernommen?
    pub settings_seen: bool,
    /// Tastaturhilfe an (Janus+K): Tasten werden nur beschrieben.
    pub key_help: bool,
    /// Schritt der Einführung (Janus+E), solange sie läuft.
    pub tutorial: Option<usize>,
    /// Objekt, um das der Fokusrahmen liegt (bzw. gerade angefragt ist).
    pub highlight_target: Option<NodeId>,
    /// Großschrift-Fenster ist offen.
    pub large_print_open: bool,
    /// Laufende Positionsabfrage (Janus+P): Objekt, Fenster und ihre Rechtecke.
    pub location: Option<crate::vision::LocationQuery>,
    /// Spracheingabe: wofür gerade zugehört bzw. erkannt wird.
    pub voice: Option<(crate::voice::VoiceMode, crate::voice::Phase)>,
    /// Das letzte Diktat endete mitten im Satz (das nächste beginnt klein).
    pub dictation_mid_sentence: bool,
    /// Befehle der laufenden Erweiterungen (mit ihren Tasten).
    pub extensions: Vec<crate::extension::ExtCommand>,
    /// Welche Erweiterung welche Ereignisse bekommt.
    pub ext_events: Vec<(String, Vec<String>)>,
    /// Janus hat den Systemfokus gerade dem Lesecursor nachgeführt: Der
    /// zugehörige Fokuswechsel wird still übernommen (nicht nochmal ansagen,
    /// nicht in den Fokusmodus springen).
    pub browse_focus: Vec<NodeId>,
}

/// Vorderstes Fenster, wie es der Fenstermanager meldet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Foreground {
    pub title: String,
    pub app: String,
    /// Windows-Programm unter Wine?
    pub wine: bool,
}

impl State {
    /// Ist gerade ein Wine-Programm vorne?
    pub fn in_wine(&self) -> bool {
        self.foreground.as_ref().is_some_and(|f| f.wine)
    }

    /// Ist ein Wine-Programm vorne, das die Brücke *nicht* abdeckt (Fokus
    /// liegt nicht auf einem Objekt aus der Brücke)?
    pub fn wine_uncovered(&self) -> bool {
        self.in_wine() && !self.focus.as_ref().is_some_and(crate::bridge::is_wine_id)
    }

    /// Rollenton (falls vorhanden) und Sprechtext für einen Knoten.
    pub(crate) fn node_speech(&self, node: &Node) -> (Option<&'static str>, String) {
        (
            self.sounds.role_sound(node.role),
            describe_for_speech_opts(node, self.sounds.omit_role(node.role)),
        )
    }
}

impl State {
    pub fn new() -> Self {
        Self::default()
    }
}

pub fn reduce(state: &mut State, input: Input) -> Vec<Effect> {
    let mut fx = reduce_inner(state, input);
    crate::vision::after(state, &mut fx);
    fx
}

fn reduce_inner(state: &mut State, input: Input) -> Vec<Effect> {
    match input {
        Input::Event(e) => {
            let ext = matches!(e, Event::FocusChanged(_) | Event::ForegroundChanged { .. })
                .then(|| e.clone());
            let mut fx = on_event(state, e);
            if let Some(e) = ext {
                fx.extend(crate::extension::notify(state, &e));
            }
            fx
        }
        Input::Extension(x) => crate::extension::on_input(state, x),
        Input::Command(c) => on_command(state, c),
        Input::BrailleDisplayReady { cells } => {
            state.braille_cells = cells;
            braille_refresh(state)
        }
        Input::Key(ev) => {
            state.just_focused = None;
            keys::on_key(state, ev)
        }
        Input::Quit => vec![],
        Input::BrailleText(text) => {
            if text.is_empty() {
                vec![]
            } else {
                vec![Effect::Platform(Action::TypeText(text))]
            }
        }
        Input::BrailleKey {
            code,
            shift,
            ctrl,
            alt,
            meta,
        } => braille_key(code, shift, ctrl, alt, meta),
        Input::Settings(s) => on_settings(state, *s),
        Input::Voice(ev) => crate::voice::on_voice(state, ev),
        Input::BackendError(msg) => vec![Effect::Speak {
            text: format!("{}: {msg}", tr("Fehler", "Error")),
            priority: Priority::Normal,
        }],
    }
}

fn on_event(state: &mut State, e: Event) -> Vec<Effect> {
    match e {
        Event::Extents { id, rect } => {
            let mut fx = crate::vision::on_location_extents(state, &id, rect);
            fx.extend(crate::vision::on_extents(state, &id, rect));
            fx
        }
        Event::PressEnter(_) => vec![
            Effect::ForwardKey {
                code: keys::code::ENTER,
                value: 1,
            },
            Effect::ForwardKey {
                code: keys::code::ENTER,
                value: 0,
            },
        ],
        Event::NodeAdded { node, parent } => {
            let id = node.id.clone();
            state.tree.insert(node, parent);
            browse::mark_dirty(state, &id);
            vec![]
        }
        Event::NodeUpdated(node) => {
            let id = node.id.clone();
            state.tree.update(node);
            browse::mark_dirty(state, &id);
            vec![]
        }
        Event::SubtreeLoaded(id) => browse::on_subtree_loaded(state, &id),
        Event::NodeRemoved(id) => {
            browse::mark_dirty(state, &id);
            // Entfernt auch den Unterbaum; danach prüfen, ob Fokus oder
            // Navigator darin lagen.
            state.tree.remove(&id);
            let gone =
                |x: &Option<NodeId>, t: &Tree| x.as_ref().is_some_and(|n| t.get(n).is_none());
            if gone(&state.focus, &state.tree) {
                state.focus = None;
            }
            if gone(&state.navigator, &state.tree) {
                state.navigator = state.focus.clone();
            }
            vec![]
        }
        Event::ChildrenChanged { parent, children } => {
            browse::mark_dirty(state, &parent);
            state.tree.set_children(&parent, children);
            let gone =
                |x: &Option<NodeId>, t: &Tree| x.as_ref().is_some_and(|n| t.get(n).is_none());
            if gone(&state.focus, &state.tree) {
                state.focus = None;
            }
            if gone(&state.navigator, &state.tree) {
                state.navigator = state.focus.clone();
            }
            // Wartet die Objektnavigation auf genau diese Kinder?
            match state.pending_nav.take() {
                Some((p, cmd)) if p == parent => on_command(state, cmd),
                other => {
                    state.pending_nav = other;
                    vec![]
                }
            }
        }
        Event::FocusChanged(id) => on_focus(state, id),
        Event::Selected(id) => on_selected(state, id),
        Event::RowSelected { id, text } => on_row_selected(state, id, text),
        Event::BrailleLine {
            id,
            line,
            cursor,
            start,
        } => on_braille_line(state, id, line, cursor, start),
        Event::Caret { id, unit, text } => on_caret(state, id, unit, text),
        Event::Echo { id, text } => {
            if !relevant_text_node(state, &id) || text.is_empty() {
                return vec![];
            }
            on_echo(state, &id, text)
        }
        Event::NameChanged { id, name } => {
            let Some(n) = state.tree.get_mut(&id) else {
                return vec![];
            };
            n.name = name;
            browse::mark_dirty(state, &id);
            if state.focus.as_ref() == Some(&id) {
                speak_and_braille_node(state, &id, Priority::Normal)
            } else {
                vec![]
            }
        }
        Event::ValueChanged { id, value } => {
            let Some(n) = state.tree.get_mut(&id) else {
                return vec![];
            };
            let role = n.role;
            n.value = Some(value.clone());
            browse::mark_dirty(state, &id);
            if state.focus.as_ref() != Some(&id) {
                return vec![];
            }
            let mut fx = Vec::new();
            // Bei Eingabefeldern spricht die Tastaturecho-Logik; hier nur
            // Schieberegler, Fortschritt und Ausklapplisten ansagen.
            if matches!(role, Role::Slider | Role::ProgressBar | Role::ComboBox) {
                fx.push(Effect::Speak {
                    text: value,
                    priority: Priority::Normal,
                });
            }
            fx.extend(braille_node(state, &id));
            fx
        }
        Event::StateChanged {
            id,
            state: s,
            enabled,
        } => {
            let Some(n) = state.tree.get_mut(&id) else {
                return vec![];
            };
            let was = n.states.contains(s);
            if enabled {
                n.states.insert(s);
            } else {
                n.states.remove(s);
            }
            // „nicht verfügbar“ nur ansagen, wenn es sich wirklich ändert.
            if s == StateSet::DISABLED && was == enabled {
                return vec![];
            }
            if state.focus.as_ref() != Some(&id) {
                return vec![];
            }
            let sound = state.sounds.state_sound(s, enabled);
            let omit_word =
                sound.is_some() && state.sounds.roles == crate::sounds::RoleSounds::Instead;
            let word = match (s, enabled) {
                (x, true) if x == StateSet::CHECKED => Some(tr("aktiviert", "checked")),
                (x, false) if x == StateSet::CHECKED => Some(tr("nicht aktiviert", "not checked")),
                (x, true) if x == StateSet::EXPANDED => Some(tr("erweitert", "expanded")),
                (x, false) if x == StateSet::EXPANDED => Some(tr("reduziert", "collapsed")),
                (x, true) if x == StateSet::DISABLED => Some(tr("nicht verfügbar", "unavailable")),
                _ => None,
            };
            let mut fx: Vec<Effect> = sound.map(Effect::Sound).into_iter().collect();
            if !omit_word {
                fx.extend(word.map(|w| Effect::Speak {
                    text: w.into(),
                    priority: Priority::Interrupt,
                }));
            }
            fx.extend(braille_node(state, &id));
            fx
        }
        Event::TextInserted { id, text } => {
            // Terminal-Ausgabe nur vorlesen, wenn sie zur fokussierten Anwendung gehört.
            let focused_app = state
                .focus
                .as_ref()
                .and_then(|f| state.tree.application_of(f))
                .map(|a| a.id.clone());
            let this_app = state.tree.application_of(&id).map(|a| a.id.clone());
            if focused_app.is_some() && focused_app == this_app {
                // Gegen "Terminal-Fluten": nur die letzten Zeilen ansagen.
                let tail: Vec<&str> = text.lines().rev().take(5).collect();
                let text: Vec<&str> = tail.into_iter().rev().collect();
                vec![Effect::Speak {
                    text: text.join("\n"),
                    priority: Priority::Normal,
                }]
            } else {
                vec![]
            }
        }
        Event::ForegroundChanged { title, app, wine } => on_foreground(state, title, app, wine),
        Event::ForegroundSettled { title } => on_foreground_settled(state, title),
        Event::SwitcherReady { .. } => {
            state.switcher.available = true;
            vec![]
        }
        Event::WindowList(list) => crate::switcher::on_list(state, list),
        Event::BridgeConnected(on) => {
            let was = state.wine_bridge;
            state.wine_bridge = on;
            match (was, on) {
                (false, true) => vec![Effect::Speak {
                    text: tr("Wine-Brücke verbunden", "Wine bridge connected").into(),
                    priority: Priority::Normal,
                }],
                (true, false) => vec![Effect::Speak {
                    text: tr("Wine-Brücke getrennt", "Wine bridge disconnected").into(),
                    priority: Priority::Normal,
                }],
                _ => vec![],
            }
        }
        Event::Announcement { text, important } => {
            // Wichtige Ansagen (z. B. der Fensterumschalter bei Alt+Tab)
            // unterbrechen und stehen auch auf der Braillezeile.
            let mut fx = Vec::new();
            if important {
                fx.push(Effect::StopSpeech);
                state.braille_cursor = None;
                state.braille_caret = None;
                state.braille_text = text.clone();
                state.braille_offset = 0;
            }
            fx.push(Effect::Speak {
                text,
                priority: if important {
                    Priority::Interrupt
                } else {
                    Priority::Normal
                },
            });
            if important {
                fx.extend(braille_refresh(state));
            }
            fx
        }
    }
}

/// Sondertaste von der Braillezeile über die virtuelle Tastatur senden:
/// Zusatztasten drücken, Taste drücken und loslassen, Zusatztasten los.
fn braille_key(code: u16, shift: bool, ctrl: bool, alt: bool, meta: bool) -> Vec<Effect> {
    use crate::keys::code as k;
    let mods: Vec<u16> = [
        (shift, k::LEFTSHIFT),
        (ctrl, k::LEFTCTRL),
        (alt, k::LEFTALT),
        (meta, k::LEFTMETA),
    ]
    .iter()
    .filter(|(on, _)| *on)
    .map(|(_, c)| *c)
    .collect();
    let mut fx: Vec<Effect> = mods
        .iter()
        .map(|c| Effect::ForwardKey { code: *c, value: 1 })
        .collect();
    fx.push(Effect::ForwardKey { code, value: 1 });
    fx.push(Effect::ForwardKey { code, value: 0 });
    fx.extend(
        mods.iter()
            .rev()
            .map(|c| Effect::ForwardKey { code: *c, value: 0 }),
    );
    fx
}

/// Routing-Taste über Zelle `cell` der Braillezeile.
fn route(state: &mut State, cell: usize) -> Vec<Effect> {
    let pos = state.braille_offset + cell;
    // Lesemodus: Element an dieser Stelle der Zeile aktivieren.
    if browse::is_reading(state) {
        return browse::route(state, pos);
    }
    // Textzeile mit Cursor: Cursor dorthin setzen.
    if let Some((id, start, prefix)) = state.braille_caret.clone() {
        if state.focus.as_ref() == Some(&id) {
            return match pos.checked_sub(prefix) {
                Some(col) => vec![Effect::Platform(Action::SetCaret(id, start + col))],
                // Auf der Beschriftung: nichts zu tun.
                None => vec![],
            };
        }
    }
    on_command(state, Command::Activate)
}

/// Tastaturecho je nach Einstellung: Zeichen, Wörter, beides oder nichts.
fn on_echo(state: &mut State, id: &NodeId, text: String) -> Vec<Effect> {
    use crate::settings::Echo;
    let mode = state.settings.keyboard.echo;
    if mode == Echo::Off {
        return vec![];
    }
    let speak = |t: String, p| Effect::Speak {
        text: t,
        priority: p,
    };
    if is_protected(state, id) {
        // Passwort: nie die Zeichen selbst sagen, keine Wörter merken.
        state.echo_word.clear();
        return if matches!(mode, Echo::Chars | Echo::Both) {
            vec![speak(tr("Stern", "star").into(), Priority::Interrupt)]
        } else {
            vec![]
        };
    }
    let mut chars = text.chars();
    let single = match (chars.next(), chars.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    };
    let mut fx = Vec::new();
    let chars_on = matches!(mode, Echo::Chars | Echo::Both);
    let words_on = matches!(mode, Echo::Words | Echo::Both);
    match single {
        Some(c) if c.is_alphanumeric() || c == '-' || c == '\'' => {
            state.echo_word.push(c);
            if chars_on {
                fx.push(speak(crate::i18n::char_name(c), Priority::Interrupt));
            }
        }
        Some(c) => {
            // Wortgrenze (Leerzeichen, Satzzeichen, Zeilenende).
            let word = std::mem::take(&mut state.echo_word);
            if chars_on {
                fx.push(speak(crate::i18n::char_name(c), Priority::Interrupt));
            }
            if words_on && !word.is_empty() {
                let p = if chars_on {
                    Priority::Normal
                } else {
                    Priority::Interrupt
                };
                fx.push(speak(word, p));
            }
        }
        None => {
            // Mehrere Zeichen auf einmal (Einfügen, Autovervollständigen).
            state.echo_word.clear();
            fx.push(speak(text, Priority::Interrupt));
        }
    }
    fx
}

/// Neue Einstellungen übernehmen (beim Start und bei jeder Änderung der Datei).
fn on_settings(state: &mut State, s: crate::settings::Settings) -> Vec<Effect> {
    let first = !state.settings_seen;
    let changed = state.settings != s;
    let braille_was = state.settings.braille.clone();
    if state.settings.vision != s.vision {
        // Neue Farbe/Breite: Rahmen neu anfragen.
        state.highlight_target = None;
    }
    state.sounds.roles = s.sound.roles;
    state.settings = s;
    state.settings_seen = true;
    let mut fx = Vec::new();
    if state.settings.braille != braille_was {
        if state.settings.braille.enabled {
            fx.extend(braille_refresh(state));
        } else if state.braille_cells > 0 {
            fx.push(Effect::Braille {
                text: String::new(),
                cursor: None,
            });
        }
    }
    if changed && !first {
        fx.push(Effect::Speak {
            text: tr("Einstellungen übernommen", "Settings applied").into(),
            priority: Priority::Normal,
        });
    }
    fx
}

/// Ist der Knoten (oder ein Vorfahre) ein Passwortfeld?
fn is_protected(state: &State, id: &NodeId) -> bool {
    let mut cur = Some(id);
    while let Some(c) = cur {
        if state
            .tree
            .get(c)
            .is_some_and(|n| n.states.contains(StateSet::PROTECTED))
        {
            return true;
        }
        cur = state.tree.parent(c);
    }
    false
}

/// Gehört dieser Textknoten zum Fokus (er selbst, darin oder darüber)?
fn relevant_text_node(state: &State, id: &NodeId) -> bool {
    match &state.focus {
        Some(f) => state.tree.is_ancestor_or_self(f, id) || state.tree.is_ancestor_or_self(id, f),
        None => false,
    }
}

/// Eintrag ausgewählt: Liegt der Fokus auf dem Behälter (Liste, Baum,
/// Tabelle, Dateiansicht), wird der Eintrag wie ein Fokus angesagt. Register
/// werden immer angesagt.
fn on_selected(state: &mut State, id: NodeId) -> Vec<Effect> {
    let Some(node) = state.tree.get(&id) else {
        return vec![];
    };
    let role = node.role;
    let inside_focus = state
        .focus
        .as_ref()
        .is_some_and(|f| f != &id && state.tree.is_ancestor_or_self(f, &id));
    if inside_focus {
        // Fokus bleibt beim Behälter, Navigator und Ansage gehen zum Eintrag.
        state.navigator = Some(id.clone());
        speak_and_braille_node(state, &id, Priority::Interrupt)
    } else if role == Role::Tab && state.focus.as_ref() != Some(&id) {
        speak_and_braille_node(state, &id, Priority::Interrupt)
    } else {
        vec![]
    }
}

/// Eine ganze Tabellenzeile ist ausgewählt (z. B. Datei in der Listenansicht).
fn on_row_selected(state: &mut State, id: NodeId, text: String) -> Vec<Effect> {
    let Some(node) = state.tree.get(&id) else {
        return vec![];
    };
    // Der Fokus ist auf der Tabelle oder in ihr. GTK meldet die neue Auswahl
    // oft, bevor der Fokus auf die neue Zeile wandert; dann steht er noch auf
    // einer Zelle der alten Zeile derselben Tabelle.
    let ok = state.focus.as_ref().is_some_and(|f| {
        state.tree.is_ancestor_or_self(f, &id)
            || state
                .tree
                .parent(f)
                .is_some_and(|table| state.tree.is_ancestor_or_self(table, &id))
                && state.tree.get(f).is_some_and(|n| n.role == Role::Cell)
    });
    if !ok {
        return vec![];
    }
    let (sound, _) = state.node_speech(node);
    state.navigator = Some(id.clone());
    state.last_row = Some(id);
    let mut fx = vec![Effect::StopSpeech];
    fx.extend(sound.map(Effect::Sound));
    fx.push(Effect::Speak {
        text: text.clone(),
        priority: Priority::Interrupt,
    });
    state.braille_cursor = None;
    state.braille_caret = None;
    state.braille_text = text;
    state.braille_offset = 0;
    fx.extend(braille_refresh(state));
    fx
}

/// Textcursor bewegt.
fn on_caret(
    state: &mut State,
    id: NodeId,
    unit: crate::event::CaretUnit,
    text: String,
) -> Vec<Effect> {
    use crate::event::CaretUnit;
    if !relevant_text_node(state, &id) || browse::is_reading(state) {
        return vec![];
    }
    // Direkt nach einem Fokuswechsel wurde die Zeile schon angesagt.
    if unit == CaretUnit::Line && state.just_focused.as_ref() == Some(&id) {
        return vec![];
    }
    if is_protected(state, &id) {
        let spoken = if unit == CaretUnit::Char {
            tr("Stern", "star")
        } else {
            tr("geschützt", "protected")
        };
        return vec![
            Effect::StopSpeech,
            Effect::Speak {
                text: spoken.into(),
                priority: Priority::Interrupt,
            },
        ];
    }
    let line = text.trim_end_matches(['\n', '\r']).to_string();
    let spoken = match unit {
        CaretUnit::Char => match text.chars().next() {
            Some(c) => crate::i18n::char_name(c),
            None => tr("Ende", "end").into(),
        },
        CaretUnit::Word | CaretUnit::Line if line.trim().is_empty() => tr("leer", "blank").into(),
        CaretUnit::Word => line.trim().to_string(),
        CaretUnit::Line => line,
    };
    // Die Braillezeile führt `Event::BrailleLine` nach (mit Cursor).
    vec![
        Effect::StopSpeech,
        Effect::Speak {
            text: spoken,
            priority: Priority::Interrupt,
        },
    ]
}

fn on_focus(state: &mut State, id: NodeId) -> Vec<Effect> {
    if state.tree.get(&id).is_none() {
        return vec![];
    }
    state.focus_since_foreground = true;
    state.echo_word.clear();
    // Fokus folgt dem Lesecursor: Janus hat ihn selbst gesetzt und die
    // Stelle schon vorgelesen.
    let tree = &state.tree;
    let from_browse = state
        .browse_focus
        .iter()
        .position(|p| tree.is_ancestor_or_self(p, &id) || tree.is_ancestor_or_self(&id, p));
    if let Some(i) = from_browse {
        state.browse_focus.drain(..=i);
    }
    let from_browse = from_browse.is_some();
    // Die Zeile wurde gerade schon als Ganzes angesagt: nur Fokus übernehmen.
    if from_browse || state.last_row.as_ref() == Some(&id) {
        if let Some(old) = state.focus.take() {
            if let Some(n) = state.tree.get_mut(&old) {
                n.states.remove(StateSet::FOCUSED);
            }
        }
        state.focus = Some(id.clone());
        state.navigator = Some(id);
        return vec![];
    }
    state.last_row = None;
    state.just_focused = Some(id.clone());
    let tree = &state.tree;
    state
        .interaction
        .retain(|g| tree.is_ancestor_or_self(g, &id));
    // Ein AT-SPI-Fokus heißt: Ein Linux-Programm ist vorne. Fokus aus der
    // Wine-Brücke gehört dagegen zum Wine-Programm.
    if state.in_wine() && !crate::bridge::is_wine_id(&id) {
        state.foreground = None;
    }
    // Alten Fokus-Zustand entfernen, neuen setzen.
    if let Some(old) = state.focus.take() {
        if let Some(n) = state.tree.get_mut(&old) {
            n.states.remove(StateSet::FOCUSED);
        }
    }
    if let Some(n) = state.tree.get_mut(&id) {
        n.states.insert(StateSet::FOCUSED);
    }
    state.focus = Some(id.clone());
    state.navigator = Some(id.clone());

    // Kontext ansagen: neue Anwendung, neues Fenster, dann das Objekt.
    let mut prefix: Vec<String> = Vec::new();
    if let Some(app) = state.tree.application_of(&id) {
        if state.last_app.as_ref() != Some(&app.id) {
            if !app.name.is_empty() {
                prefix.push(app.name.clone());
            }
            state.last_app = Some(app.id.clone());
            state.last_window = None;
        }
    }
    if let Some(win) = state.tree.window_of(&id) {
        if state.last_window.as_ref() != Some(&win.id) && win.id != id {
            prefix.push(describe_for_speech(win));
            state.last_window = Some(win.id.clone());
        }
    }
    let node = state.tree.get(&id).expect("oben geprüft");
    let (sound, text) = state.node_speech(node);
    prefix.push(text);

    let mut fx = vec![Effect::StopSpeech];
    fx.extend(sound.map(Effect::Sound));
    fx.push(Effect::Speak {
        text: prefix.join(", "),
        priority: Priority::Interrupt,
    });
    fx.extend(braille_node(state, &id));
    fx.extend(browse::on_focus(state, &id));
    fx
}

const HELP_DE: &str = "Janus-Taste ist die Feststelltaste oder Einfügen. \
Janus plus Tab: Fokus. Janus plus T: Titel. Janus plus Pfeile: Objektnavigation. \
Janus plus Eingabe: aktivieren. Janus plus Leertaste: aus dem Lesemodus in den Fokusmodus, \
aus dem Fokusmodus Bereich für Bereich bis zum ganzen Dokument und Fenster, danach wieder Fokusmodus; \
Janus plus Umschalt plus Leertaste: einen Bereich kleiner. \
Janus plus Strg plus Leertaste: Lesemodus sofort für das ganze Dokument oder Fenster, und alles vorlesen. \
Janus plus B: Lesemodus beim Öffnen an oder aus. \
Janus plus P: wo liegt das Element im Fenster. \
Janus plus V: Sprachbefehl, Janus plus Umschalt plus V: diktieren, Janus plus Strg plus V: Spracherkennung wechseln. \
Janus plus F12: Uhrzeit, mit Umschalt Datum. Janus plus F1: was kann ich hier tun. Janus plus K: Tastaturhilfe. Janus plus E: Einführung mit Übungen. Janus plus Umschalt plus Pfeil runter oder hoch: in eine Gruppe hinein oder heraus. Janus plus F5: Puffer neu aufbauen. \
Im Lesemodus: H Überschrift, K Link, F Formularfeld, B Schalter, E Eingabefeld, \
I Listeneintrag, L Liste, T Tabelle, G Grafik, Ziffern 1 bis 6 Überschriftenebenen, \
mit Umschalt rückwärts. Alt plus Tab: Fenster wechseln, Janus sagt jedes Fenster an, \
Escape bricht ab. Janus plus J: Einstellungen. Janus plus Q beendet.";

const HELP_EN: &str = "The Janus key is Caps Lock or Insert. \
Janus plus Tab: focus. Janus plus T: title. Janus plus arrows: object navigation. \
Janus plus Enter: activate. Janus plus Space: from browse mode to focus mode, \
from focus mode region by region up to the whole document and window, then focus mode again; \
Janus plus Shift plus Space: one region smaller. \
Janus plus Control plus Space: browse mode for the whole document or window at once, and read it all. \
Janus plus B: browse mode on open on or off. \
Janus plus P: where is the element in the window. \
Janus plus V: voice command, Janus plus Shift plus V: dictate, Janus plus Control plus V: switch speech recognition. \
Janus plus F12: time, with Shift the date. Janus plus F1: what can I do here. Janus plus K: keyboard help. Janus plus E: introduction with exercises. Janus plus Shift plus Down or Up arrow: enter or leave a group. Janus plus F5: rebuild the buffer. \
In browse mode: H heading, K link, F form field, B button, E edit field, \
I list item, L list, T table, G graphic, digits 1 to 6 heading levels, \
with Shift backwards. Alt plus Tab: switch windows, Janus announces each window, \
Escape cancels. Janus plus J: settings. Janus plus Q quits.";

/// Ein anderes Fenster ist vorne. Linux-Programme meldet AT-SPI selbst mit
/// einem Fokusereignis; Wine-Programme sieht AT-SPI nicht, deshalb sagt
/// Janus sie hier an.
fn on_foreground(state: &mut State, title: String, app: String, wine: bool) -> Vec<Effect> {
    let fg = Foreground { title, app, wine };
    if state.foreground.as_ref() == Some(&fg) {
        return vec![];
    }
    state.foreground = Some(fg.clone());
    state.focus_since_foreground = false;
    if !wine {
        return vec![];
    }
    // Lesemodus und Fokus gehören zum letzten Linux-Programm.
    state.browse = None;
    state.last_app = None;
    state.last_window = None;
    // Mit Brücke kommt gleich ihr Fokusereignis und sagt alles an.
    if state.wine_bridge {
        return vec![];
    }
    let mut text = if fg.app.is_empty() {
        tr("Windows-Programm", "Windows program").to_string()
    } else {
        format!("{}, {}", fg.app, tr("Windows-Programm", "Windows program"))
    };
    if !fg.title.is_empty() && !fg.title.eq_ignore_ascii_case(&fg.app) {
        text.push_str(", ");
        text.push_str(&fg.title);
    }
    let mut fx = vec![Effect::StopSpeech];
    if state.sounds.has("switch-wine") {
        fx.push(Effect::Sound("switch-wine"));
    }
    fx.push(Effect::Speak {
        text,
        priority: Priority::Interrupt,
    });
    if state.braille_cells > 0 {
        state.braille_cursor = None;
        state.braille_caret = None;
        state.braille_text = format!("{} wine", fg.title);
        state.braille_offset = 0;
        fx.extend(braille_refresh(state));
    }
    fx
}

/// Ein Fensterwechsel liegt eine halbe Sekunde zurück. Hat das Programm
/// keinen Fokus gemeldet (oder einen in einem anderen Fenster), sagt Janus
/// wenigstens den Fenstertitel an. So hört man jeden Wechsel, auch bei
/// Programmen ohne Barrierefreiheit und bei jedem Fenstermanager.
fn on_foreground_settled(state: &mut State, title: String) -> Vec<Effect> {
    match &state.foreground {
        Some(fg) if !fg.wine && fg.title == title => {}
        _ => return vec![], // inzwischen schon wieder ein anderes Fenster
    }
    if title.trim().is_empty()
        || state.focus_since_foreground
        || !state.settings.general.window_titles
    {
        return vec![]; // Das Programm hat selbst einen Fokus gemeldet.
    }
    let committed = state.switcher.committed_title.take();
    let focus_window = state
        .focus
        .as_ref()
        .and_then(|f| state.tree.window_of(f))
        .map(|w| w.name.clone());
    if focus_window.as_deref() == Some(title.as_str()) {
        return vec![]; // Fokusereignis hat schon alles gesagt
    }
    if committed.as_deref() == Some(title.as_str()) {
        return vec![]; // gerade beim Umschalten angesagt
    }
    let mut fx = vec![Effect::Speak {
        text: title.clone(),
        priority: Priority::Interrupt,
    }];
    if state.braille_cells > 0 {
        state.braille_cursor = None;
        state.braille_caret = None;
        state.braille_text = title;
        state.braille_offset = 0;
        fx.extend(braille_refresh(state));
    }
    fx
}

fn wine_not_yet() -> &'static str {
    tr(
        "Den Inhalt dieses Windows-Programms kann Janus noch nicht lesen.",
        "Janus cannot read the content of this Windows program yet.",
    )
}

pub(crate) fn on_command(state: &mut State, c: Command) -> Vec<Effect> {
    if state.wine_uncovered() {
        let fg = state.foreground.clone().expect("in_wine geprüft");
        match c {
            Command::ReadTitle => {
                return say(&format!(
                    "{}, {}",
                    fg.title,
                    tr("Windows-Programm", "Windows program")
                ))
            }
            Command::ReadFocus
            | Command::ReadLine
            | Command::NextObject
            | Command::PrevObject
            | Command::ParentObject
            | Command::FirstChildObject
            | Command::NavigatorToFocus
            | Command::Activate => return say(&format!("{}: {}", fg.app, wine_not_yet())),
            _ => {}
        }
    }
    match c {
        Command::ToggleBrowseMode => browse::toggle(state),
        Command::ForceBrowseMode => browse::force(state),
        Command::RefreshBuffer => browse::refresh(state),
        Command::ToggleInteraction => toggle_interaction(state),
        Command::RegionBrowseMode => browse::region(state),
        Command::SmallerRegion => browse::smaller_region(state),
        Command::Interact => interact(state),
        Command::StopInteract => stop_interact(state),
        Command::ReadLine => match browse::read_line(state) {
            Some(fx) => fx,
            None => on_command(state, Command::ReadFocus),
        },
        Command::Help => match crate::extension::help_text(state) {
            Some(ext) => say(&format!("{} {ext}", tr(HELP_DE, HELP_EN))),
            None => say(tr(HELP_DE, HELP_EN)),
        },
        Command::Extension(i) => crate::extension::command(state, i as usize),
        Command::ReloadExtensions => vec![Effect::ReloadExtensions],
        Command::OpenSettings => vec![Effect::OpenSettings],
        Command::ToggleKeyHelp => crate::learn::toggle_key_help(state),
        Command::ContextHelp => crate::learn::context_help(state),
        Command::ReportLocation => crate::vision::report_location(state),
        Command::VoiceCommand => crate::voice::listen(state, crate::voice::VoiceMode::Command),
        Command::Dictate => crate::voice::listen(state, crate::voice::VoiceMode::Dictation),
        Command::SwitchVoiceEngine => crate::voice::switch_engine(state),
        Command::AnnounceTime => vec![Effect::AnnounceClock { date: false }],
        Command::AnnounceDate => vec![Effect::AnnounceClock { date: true }],
        Command::Tutorial => crate::learn::start_tutorial(state),
        Command::QuitJanus => vec![
            Effect::StopSpeech,
            Effect::Sound("quit"),
            Effect::Speak {
                text: tr("Janus beendet", "Janus quit").into(),
                priority: Priority::Interrupt,
            },
            Effect::Quit,
        ],
        Command::ToggleBrowseOnOpen => {
            let on = !state.settings.general.browse_on_open;
            state.settings.general.browse_on_open = on;
            vec![
                Effect::Sound(if on { "browse-mode" } else { "focus-mode" }),
                Effect::Speak {
                    text: if on {
                        tr("Lesemodus beim Öffnen an", "Browse mode on open on")
                    } else {
                        tr("Lesemodus beim Öffnen aus", "Browse mode on open off")
                    }
                    .into(),
                    priority: Priority::Interrupt,
                },
                Effect::SaveSettings(Box::new(state.settings.clone())),
            ]
        }
        Command::BrailleLineUp | Command::BrailleLineDown => {
            let up = c == Command::BrailleLineUp;
            if browse::is_reading(state) {
                let key = if up {
                    crate::keys::code::UP
                } else {
                    crate::keys::code::DOWN
                };
                browse::on_key(state, key, false).unwrap_or_default()
            } else {
                on_command(
                    state,
                    if up {
                        Command::PrevObject
                    } else {
                        Command::NextObject
                    },
                )
            }
        }
        Command::BrailleTop | Command::BrailleBottom => {
            let key = if c == Command::BrailleTop {
                crate::keys::code::HOME
            } else {
                crate::keys::code::END
            };
            if browse::is_reading(state) {
                browse::on_ctrl_key(state, key).unwrap_or_default()
            } else {
                vec![]
            }
        }
        Command::Route(cell) => route(state, cell),
        Command::StopSpeech => vec![Effect::StopSpeech],
        Command::ReadFocus => match state.focus.clone() {
            Some(f) => speak_and_braille_node(state, &f, Priority::Interrupt),
            None => say(tr("Kein Fokus", "No focus")),
        },
        Command::ReadTitle => {
            let win = state
                .focus
                .as_ref()
                .and_then(|f| state.tree.window_of(f))
                .map(|w| w.name.clone());
            match win {
                Some(t) => say(&t),
                None => say(tr("Kein Fenster", "No window")),
            }
        }
        Command::NavigatorToFocus => match state.focus.clone() {
            Some(f) => {
                state.navigator = Some(f.clone());
                speak_and_braille_node(state, &f, Priority::Interrupt)
            }
            None => say(tr("Kein Fokus", "No focus")),
        },
        Command::NextObject => nav_sibling(state, true),
        Command::PrevObject => nav_sibling(state, false),
        Command::ParentObject => move_nav(state, |t, id| {
            // Leere Behälter (namenlose Bereiche) überspringen.
            let mut p = t.parent(id)?.clone();
            while !interesting(t, &p) {
                match t.parent(&p) {
                    Some(pp) => p = pp.clone(),
                    None => break,
                }
            }
            Some(p)
        }),
        Command::FirstChildObject => nav_first_child(state),
        Command::Activate => match state.navigator.clone() {
            Some(n) => vec![Effect::Platform(Action::Activate(n))],
            None => say(tr("Kein Objekt", "No object")),
        },
        Command::BrailleScrollForward => {
            if state.braille_cells == 0 {
                return vec![];
            }
            let len = state.braille_text.chars().count();
            if state.braille_offset + state.braille_cells < len {
                state.braille_offset += state.braille_cells;
                braille_refresh(state)
            } else {
                vec![Effect::Sound("edge")]
            }
        }
        Command::BrailleScrollBack => {
            if state.braille_cells == 0 {
                return vec![];
            }
            if state.braille_offset > 0 {
                state.braille_offset = state.braille_offset.saturating_sub(state.braille_cells);
                braille_refresh(state)
            } else {
                vec![Effect::Sound("edge")]
            }
        }
    }
}

fn move_nav(state: &mut State, step: impl Fn(&Tree, &NodeId) -> Option<NodeId>) -> Vec<Effect> {
    let Some(cur) = state.navigator.clone().or_else(|| state.focus.clone()) else {
        return say(tr("Kein Objekt", "No object"));
    };
    match step(&state.tree, &cur) {
        Some(next) => {
            state.navigator = Some(next.clone());
            speak_and_braille_node(state, &next, Priority::Interrupt)
        }
        None => vec![Effect::Sound("edge")],
    }
}

/// Lohnt es sich, bei diesem Objekt anzuhalten? Namenlose Bereiche ohne Text
/// sind nur Verpackung (GTK-Filler, Panels) und werden übersprungen.
pub(crate) fn interesting(t: &Tree, id: &NodeId) -> bool {
    let Some(n) = t.get(id) else { return false };
    let plain = matches!(
        n.role,
        Role::Pane | Role::Unknown | Role::Text | Role::Label
    );
    let has_text = n
        .text
        .as_deref()
        .is_some_and(|x| x.chars().any(|c| !c.is_whitespace() && c != '\u{FFFC}'));
    !(plain && n.name.trim().is_empty() && !has_text && n.value.as_deref().unwrap_or("").is_empty())
}

/// Kinder anfordern, falls noch nicht geschehen. `true` = angefordert, warten.
fn request_children(state: &mut State, parent: &NodeId, cmd: Command) -> Option<Vec<Effect>> {
    if crate::bridge::is_wine_id(parent) || !state.children_requested.insert(parent.clone()) {
        return None;
    }
    state.pending_nav = Some((parent.clone(), cmd));
    Some(vec![Effect::Platform(Action::LoadChildren(parent.clone()))])
}

fn nav_sibling(state: &mut State, forward: bool) -> Vec<Effect> {
    let Some(cur) = state.navigator.clone().or_else(|| state.focus.clone()) else {
        return say(tr("Kein Objekt", "No object"));
    };
    let cmd = if forward {
        Command::NextObject
    } else {
        Command::PrevObject
    };
    // Geschwister noch nicht geladen? Dann erst nachladen.
    if let Some(p) = state.tree.parent(&cur).cloned() {
        let listed = state
            .tree
            .get(&p)
            .is_some_and(|pn| pn.children.contains(&cur));
        if !listed {
            if let Some(fx) = request_children(state, &p, cmd) {
                return fx;
            }
        }
    }
    let mut s = cur.clone();
    loop {
        let next = if forward {
            state.tree.next_sibling(&s)
        } else {
            state.tree.prev_sibling(&s)
        };
        match next.cloned() {
            None => return vec![Effect::Sound("edge")],
            Some(n) => {
                let leaf = state.tree.get(&n).is_some_and(|x| x.children.is_empty());
                if interesting(&state.tree, &n) || !leaf {
                    state.navigator = Some(n.clone());
                    return speak_and_braille_node(state, &n, Priority::Interrupt);
                }
                s = n;
            }
        }
    }
}

fn nav_first_child(state: &mut State) -> Vec<Effect> {
    let Some(cur) = state.navigator.clone().or_else(|| state.focus.clone()) else {
        return say(tr("Kein Objekt", "No object"));
    };
    if state.tree.first_child(&cur).is_none() {
        if let Some(fx) = request_children(state, &cur, Command::FirstChildObject) {
            return fx;
        }
        return vec![Effect::Sound("edge")];
    }
    // Erstes lohnendes Kind; einzelne leere Verpackungen durchsteigen.
    let mut c = state.tree.first_child(&cur).cloned();
    while let Some(id) = c.clone() {
        if interesting(&state.tree, &id) {
            break;
        }
        let node = state.tree.get(&id).expect("vorhanden");
        if node.children.len() == 1 {
            c = node.children.first().cloned();
            continue;
        }
        match state.tree.next_sibling(&id).cloned() {
            Some(n) if node.children.is_empty() => c = Some(n),
            _ => break,
        }
    }
    match c {
        Some(id) => {
            state.navigator = Some(id.clone());
            speak_and_braille_node(state, &id, Priority::Interrupt)
        }
        None => vec![Effect::Sound("edge")],
    }
}

/// Rollen, die andere Objekte enthalten und mit denen man interagieren kann.
pub(crate) fn is_group(role: Role) -> bool {
    matches!(
        role,
        Role::ToolBar
            | Role::Pane
            | Role::List
            | Role::Tree
            | Role::Table
            | Role::TabList
            | Role::MenuBar
            | Role::Menu
            | Role::Dialog
            | Role::Window
            | Role::Application
            | Role::Document
            | Role::ComboBox
    )
}

/// Erstes lohnendes Kind (durch einzelne leere Verpackungen hindurch).
fn first_interesting_child(t: &Tree, id: &NodeId) -> Option<NodeId> {
    let mut c = t.first_child(id).cloned();
    while let Some(cur) = c.clone() {
        if interesting(t, &cur) {
            return Some(cur);
        }
        let node = t.get(&cur)?;
        if node.children.len() == 1 {
            c = node.children.first().cloned();
            continue;
        }
        match t.next_sibling(&cur).cloned() {
            Some(n) if node.children.is_empty() => c = Some(n),
            _ => return Some(cur),
        }
    }
    None
}

/// Mit dem Objekt unter dem Navigator interagieren: hineingehen und die
/// Gruppe merken. Pfeil rechts/links bewegen sich dann nur darin.
fn interact(state: &mut State) -> Vec<Effect> {
    let Some(group) = state.navigator.clone().or_else(|| state.focus.clone()) else {
        return say(tr("Kein Objekt", "No object"));
    };
    if state.tree.first_child(&group).is_none() {
        if let Some(fx) = request_children(state, &group, Command::Interact) {
            return fx;
        }
        let name = state
            .tree
            .get(&group)
            .map(describe_for_speech)
            .unwrap_or_default();
        return vec![
            Effect::Sound("error"),
            Effect::Speak {
                text: format!(
                    "{name}: {}",
                    tr("nichts zum Interagieren", "nothing to interact with")
                ),
                priority: Priority::Interrupt,
            },
        ];
    }
    let Some(child) = first_interesting_child(&state.tree, &group) else {
        return vec![Effect::Sound("edge")];
    };
    if state.interaction.last() != Some(&group) {
        state.interaction.push(group.clone());
    }
    state.navigator = Some(child.clone());
    let group_text = state
        .tree
        .get(&group)
        .map(|n| state.node_speech(n).1)
        .unwrap_or_default();
    let mut fx = speak_and_braille_node(state, &child, Priority::Interrupt);
    for e in fx.iter_mut() {
        if let Effect::Speak { text, .. } = e {
            *text = format!(
                "{} {group_text}, {text}",
                tr("Interagieren mit", "Interacting with")
            );
            break;
        }
    }
    fx
}

/// Interaktion beenden: zurück zur Gruppe. Ohne Interaktion wie "Elternobjekt".
fn stop_interact(state: &mut State) -> Vec<Effect> {
    let Some(group) = state.interaction.pop() else {
        return on_command(state, Command::ParentObject);
    };
    if state.tree.get(&group).is_none() {
        return stop_interact(state);
    }
    state.navigator = Some(group.clone());
    let mut fx = speak_and_braille_node(state, &group, Priority::Interrupt);
    for e in fx.iter_mut() {
        if let Effect::Speak { text, .. } = e {
            *text = format!(
                "{}, {text}",
                tr("Interaktion beendet", "Stopped interacting")
            );
            break;
        }
    }
    fx
}

/// Hinein (ohne eigene Taste, Janus+Umschalt+Pfeile sind Interact/StopInteract), wenn das Objekt etwas enthält, sonst
/// heraus aus der aktuellen Gruppe.
fn toggle_interaction(state: &mut State) -> Vec<Effect> {
    let Some(nav) = state.navigator.clone().or_else(|| state.focus.clone()) else {
        return say(tr("Kein Objekt", "No object"));
    };
    let node = state.tree.get(&nav);
    let has_children = node.is_some_and(|n| !n.children.is_empty());
    let maybe_children =
        node.is_some_and(|n| is_group(n.role)) && !state.children_requested.contains(&nav);
    if has_children || (maybe_children && !crate::bridge::is_wine_id(&nav)) {
        interact(state)
    } else if !state.interaction.is_empty() {
        stop_interact(state)
    } else {
        vec![
            Effect::Sound("error"),
            Effect::Speak {
                text: tr("Nichts zum Interagieren", "Nothing to interact with").into(),
                priority: Priority::Interrupt,
            },
        ]
    }
}

fn say(text: &str) -> Vec<Effect> {
    vec![Effect::Speak {
        text: text.into(),
        priority: Priority::Interrupt,
    }]
}

fn speak_and_braille_node(state: &mut State, id: &NodeId, prio: Priority) -> Vec<Effect> {
    let Some(node) = state.tree.get(id) else {
        return vec![];
    };
    let mut fx = Vec::new();
    if prio == Priority::Interrupt {
        fx.push(Effect::StopSpeech);
    }
    let (sound, mut text) = state.node_speech(node);
    // Gruppen mit Anzahl ansagen, wie bei VoiceOver: "Format, Symbolleiste, 3 Elemente".
    if matches!(
        node.role,
        Role::ToolBar
            | Role::List
            | Role::Tree
            | Role::Table
            | Role::TabList
            | Role::MenuBar
            | Role::Menu
    ) {
        match node.children.len() {
            0 => {}
            1 => text.push_str(tr(", 1 Element", ", 1 item")),
            n => text.push_str(&format!(", {n} {}", tr("Elemente", "items"))),
        }
    }
    fx.extend(sound.map(Effect::Sound));
    fx.push(Effect::Speak {
        text,
        priority: prio,
    });
    fx.extend(braille_node(state, id));
    fx
}

fn braille_node(state: &mut State, id: &NodeId) -> Vec<Effect> {
    let Some(node) = state.tree.get(id) else {
        return vec![];
    };
    state.braille_cursor = None;
    state.braille_caret = None;
    state.braille_text = describe_for_braille(node);
    state.braille_offset = 0;
    braille_refresh(state)
}

pub(crate) fn braille_refresh(state: &State) -> Vec<Effect> {
    if state.braille_cells == 0 || !state.settings.braille.enabled {
        return vec![];
    }
    let window: String = state
        .braille_text
        .chars()
        .skip(state.braille_offset)
        .take(state.braille_cells)
        .collect();
    let cursor = state
        .braille_cursor
        .filter(|_| state.settings.braille.cursor)
        .and_then(|c| c.checked_sub(state.braille_offset))
        .filter(|c| *c < state.braille_cells);
    vec![Effect::Braille {
        text: window,
        cursor,
    }]
}

/// Textzeile mit Cursor auf die Braillezeile (Eingabefeld, Terminal,
/// Textdokument). Der Ausschnitt springt mit, wenn der Cursor ihn verlässt.
fn on_braille_line(
    state: &mut State,
    id: NodeId,
    line: String,
    cursor: usize,
    start: usize,
) -> Vec<Effect> {
    if state.focus.as_ref() != Some(&id) || state.braille_cells == 0 || browse::is_reading(state) {
        return vec![];
    }
    let Some(node) = state.tree.get(&id) else {
        return vec![];
    };
    // Passwortfelder: nur Punkte zeigen, nie den Inhalt.
    let line = if is_protected(state, &id) {
        "*".repeat(line.chars().count())
    } else {
        line
    };
    // Eingabefelder mit Beschriftung: "Name: Text", wie bei NVDA/Orca.
    let prefix =
        if node.role == Role::Edit && state.settings.braille.labels && !node.name.trim().is_empty()
        {
            format!("{}: ", node.name.trim())
        } else {
            String::new()
        };
    let cur = prefix.chars().count() + cursor;
    state.braille_caret = Some((id.clone(), start, prefix.chars().count()));
    state.braille_text = format!("{prefix}{line}");
    state.braille_cursor = Some(cur);
    let cells = state.braille_cells;
    let off = state.braille_offset;
    if cur < off || cur >= off + cells {
        state.braille_offset = (cur / cells) * cells;
    }
    braille_refresh(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::Node;

    fn id(s: &str) -> NodeId {
        NodeId::new(s)
    }

    fn add(state: &mut State, node: Node, parent: Option<&str>) {
        reduce(
            state,
            Event::NodeAdded {
                node,
                parent: parent.map(id),
            }
            .into(),
        );
    }

    /// Ein Wine-Dialog: "Speichern unter" in einer Windows-Anwendung.
    fn wine_dialog() -> State {
        let mut s = State::new();
        add(
            &mut s,
            Node::new("app", Role::Application, "Editor (Wine)"),
            None,
        );
        add(
            &mut s,
            Node::new("dlg", Role::Dialog, "Speichern unter"),
            Some("app"),
        );
        add(
            &mut s,
            Node::new("name", Role::Edit, "Dateiname").with_value("brief.txt"),
            Some("dlg"),
        );
        add(
            &mut s,
            Node::new("utf8", Role::CheckBox, "Als UTF-8 speichern").with_states(StateSet::CHECKED),
            Some("dlg"),
        );
        add(
            &mut s,
            Node::new("ok", Role::Button, "Speichern"),
            Some("dlg"),
        );
        s
    }

    fn spoken(fx: &[Effect]) -> Vec<String> {
        fx.iter()
            .filter_map(|e| match e {
                Effect::Speak { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn focus_announces_app_window_and_control() {
        let mut s = wine_dialog();
        let fx = reduce(&mut s, Event::FocusChanged(id("name")).into());
        assert_eq!(fx[0], Effect::StopSpeech);
        assert_eq!(
            spoken(&fx),
            vec!["Editor (Wine), Speichern unter, Dialog, Dateiname, Eingabefeld, brief.txt"]
        );
        // Zweiter Fokus im selben Fenster: nur noch das Element.
        let fx = reduce(&mut s, Event::FocusChanged(id("utf8")).into());
        assert_eq!(
            spoken(&fx),
            vec!["Als UTF-8 speichern, Kontrollfeld, aktiviert"]
        );
    }

    #[test]
    fn checkbox_toggle_is_announced() {
        let mut s = wine_dialog();
        reduce(&mut s, Event::FocusChanged(id("utf8")).into());
        let fx = reduce(
            &mut s,
            Event::StateChanged {
                id: id("utf8"),
                state: StateSet::CHECKED,
                enabled: false,
            }
            .into(),
        );
        assert_eq!(spoken(&fx), vec!["nicht aktiviert"]);
    }

    #[test]
    fn object_navigation_and_activate() {
        let mut s = wine_dialog();
        reduce(&mut s, Event::FocusChanged(id("name")).into());
        let fx = reduce(&mut s, Command::NextObject.into());
        assert_eq!(
            spoken(&fx),
            vec!["Als UTF-8 speichern, Kontrollfeld, aktiviert"]
        );
        reduce(&mut s, Command::NextObject.into());
        let fx = reduce(&mut s, Command::NextObject.into());
        assert_eq!(fx, vec![Effect::Sound("edge")]);
        let fx = reduce(&mut s, Command::Activate.into());
        assert_eq!(fx, vec![Effect::Platform(Action::Activate(id("ok")))]);
        let fx = reduce(&mut s, Command::ParentObject.into());
        assert_eq!(spoken(&fx), vec!["Speichern unter, Dialog"]);
    }

    #[test]
    fn braille_scrolls() {
        let mut s = wine_dialog();
        reduce(&mut s, Input::BrailleDisplayReady { cells: 10 });
        let fx = reduce(&mut s, Event::FocusChanged(id("utf8")).into());
        assert!(fx.contains(&Effect::Braille {
            text: "(x) Als UT".into(),
            cursor: None
        }));
        let fx = reduce(&mut s, Command::BrailleScrollForward.into());
        assert_eq!(
            fx,
            vec![Effect::Braille {
                text: "F-8 speich".into(),
                cursor: None
            }]
        );
    }

    #[test]
    fn role_and_state_sounds() {
        let mut s = wine_dialog();
        s.sounds
            .available
            .extend(["role-check-box", "state-unchecked"]);
        let fx = reduce(&mut s, Event::FocusChanged(id("utf8")).into());
        assert!(fx.contains(&Effect::Sound("role-check-box")));
        assert!(spoken(&fx)[0].ends_with("Als UTF-8 speichern, Kontrollfeld, aktiviert"));
        s.sounds.roles = crate::sounds::RoleSounds::Instead;
        let fx = reduce(&mut s, Command::ReadFocus.into());
        assert_eq!(spoken(&fx), vec!["Als UTF-8 speichern, aktiviert"]);
        let fx = reduce(
            &mut s,
            Event::StateChanged {
                id: id("utf8"),
                state: StateSet::CHECKED,
                enabled: false,
            }
            .into(),
        );
        assert!(fx.contains(&Effect::Sound("state-unchecked")));
        assert!(spoken(&fx).is_empty());
    }

    #[test]
    fn wine_window_is_announced() {
        let mut s = wine_dialog();
        reduce(&mut s, Event::FocusChanged(id("name")).into());
        let fx = reduce(
            &mut s,
            Event::ForegroundChanged {
                title: "Unbenannt - Editor".into(),
                app: "notepad".into(),
                wine: true,
            }
            .into(),
        );
        assert_eq!(
            spoken(&fx),
            vec!["notepad, Windows-Programm, Unbenannt - Editor"]
        );
        assert!(s.in_wine());
        let fx = reduce(&mut s, Command::ReadFocus.into());
        assert!(spoken(&fx)[0].starts_with("notepad: Den Inhalt dieses Windows-Programms"));
        assert_eq!(
            spoken(&reduce(&mut s, Command::ReadTitle.into())),
            vec!["Unbenannt - Editor, Windows-Programm"]
        );
        // Zurück in ein Linux-Programm: AT-SPI meldet den Fokus, Anwendung wird neu angesagt.
        let fx = reduce(&mut s, Event::FocusChanged(id("ok")).into());
        assert!(!s.in_wine());
        assert!(spoken(&fx)[0].starts_with("Editor (Wine), Speichern unter"));
        // Linux-Fenster vom Fenstermanager: nichts doppelt ansagen.
        let fx = reduce(
            &mut s,
            Event::ForegroundChanged {
                title: "Terminal".into(),
                app: "gnome-terminal".into(),
                wine: false,
            }
            .into(),
        );
        assert!(fx.is_empty());
    }

    #[test]
    fn wine_bridge_covers_wine_programs() {
        use crate::bridge::BridgeMsg;
        let mut s = State::new();
        reduce(&mut s, Event::BridgeConnected(true).into());
        let fx = reduce(
            &mut s,
            Event::ForegroundChanged {
                title: "Unbenannt - Editor".into(),
                app: "notepad".into(),
                wine: true,
            }
            .into(),
        );
        assert!(fx.is_empty(), "mit Brücke sagt die Brücke an");
        for line in [
            "NODE\tp9\t-\tapplication\t0\tnotepad (Windows)\t\t",
            "NODE\th10\tp9\twindow\t0\tUnbenannt - Editor\t\t",
            "NODE\th11\th10\tedit\t1\tTextbereich\tHallo\t",
            "NODE\th12\th10\tbutton\t1\tOK\t\t",
            "FOCUS\th11",
        ] {
            let ev = BridgeMsg::decode(line)
                .unwrap()
                .into_event("wine:1:")
                .unwrap();
            let fx = reduce(&mut s, ev.into());
            if line.starts_with("FOCUS") {
                assert_eq!(
                    spoken(&fx),
                    vec!["notepad (Windows), Unbenannt - Editor, Fenster, Textbereich, Eingabefeld, Hallo"]
                );
            }
        }
        assert!(s.in_wine() && !s.wine_uncovered());
        // Objektnavigation und Aktivieren gehen jetzt auch in Wine.
        assert_eq!(
            spoken(&reduce(&mut s, Command::NextObject.into())),
            vec!["OK, Schalter"]
        );
        let fx = reduce(&mut s, Command::Activate.into());
        assert_eq!(
            fx,
            vec![Effect::Platform(Action::Activate(id("wine:1:h12")))]
        );
        assert_eq!(
            spoken(&reduce(&mut s, Command::ReadTitle.into())),
            vec!["Unbenannt - Editor"]
        );
    }

    /// Dateiansicht wie in Caja: Fokus auf der Tabelle, Zellen ohne Namen, aber mit Text.
    fn file_table() -> State {
        let mut s = State::new();
        add(&mut s, Node::new("caja", Role::Application, "Caja"), None);
        add(
            &mut s,
            Node::new("w", Role::Window, "Dokumente"),
            Some("caja"),
        );
        add(&mut s, Node::new("pane", Role::Pane, ""), Some("w"));
        add(
            &mut s,
            Node::new("tbl", Role::Table, "Dateien").with_states(StateSet::FOCUSABLE),
            Some("pane"),
        );
        for (i, f) in ["brief.odt", "foto.jpg", "notizen.txt"].iter().enumerate() {
            add(
                &mut s,
                Node::new(format!("c{i}"), Role::Cell, "").with_text(*f),
                Some("tbl"),
            );
        }
        s
    }

    #[test]
    fn cells_read_their_text_and_selection_follows() {
        let mut s = file_table();
        reduce(&mut s, Event::FocusChanged(id("tbl")).into());
        // Aktives Kind (Pfeil runter) kommt als Fokus: Text statt nur "Zelle".
        let fx = reduce(&mut s, Event::FocusChanged(id("c1")).into());
        assert_eq!(spoken(&fx), vec!["foto.jpg, Zelle"]);
        // Auswahl bei Fokus auf dem Behälter.
        reduce(&mut s, Event::FocusChanged(id("tbl")).into());
        let fx = reduce(&mut s, Event::Selected(id("c2")).into());
        assert_eq!(spoken(&fx), vec!["notizen.txt, Zelle"]);
        // Auswahl woanders (nicht im Fokus): still.
        assert!(reduce(&mut s, Event::Selected(id("w")).into()).is_empty());
    }

    #[test]
    fn caret_and_echo() {
        use crate::event::CaretUnit;
        let mut s = wine_dialog();
        reduce(&mut s, Event::FocusChanged(id("name")).into());
        // Direkt nach dem Fokus keine doppelte Zeile.
        let line = |t: &str| Event::Caret {
            id: id("name"),
            unit: CaretUnit::Line,
            text: t.into(),
        };
        assert!(reduce(&mut s, line("brief.txt").into()).is_empty());
        // Nach einer Taste schon.
        reduce(&mut s, Input::Key(crate::keys::KeyEvent::up(1, 0)));
        assert_eq!(
            spoken(&reduce(&mut s, line("brief.txt\n").into())),
            vec!["brief.txt"]
        );
        let ch = Event::Caret {
            id: id("name"),
            unit: CaretUnit::Char,
            text: " ".into(),
        };
        assert_eq!(spoken(&reduce(&mut s, ch.into())), vec!["Leerzeichen"]);
        assert_eq!(spoken(&reduce(&mut s, line("").into())), vec!["leer"]);
        let echo = Event::Echo {
            id: id("name"),
            text: "B".into(),
        };
        assert_eq!(spoken(&reduce(&mut s, echo.into())), vec!["groß B"]);
        // Fremdes Feld: still.
        let other = Event::Echo {
            id: id("ok"),
            text: "x".into(),
        };
        assert!(reduce(&mut s, other.into()).is_empty());
    }

    #[test]
    fn object_navigation_skips_empty_panes_and_loads_children() {
        let mut s = file_table();
        reduce(&mut s, Event::FocusChanged(id("tbl")).into());
        // Eltern: der namenlose Bereich wird übersprungen.
        assert_eq!(
            spoken(&reduce(&mut s, Command::ParentObject.into())),
            vec!["Dokumente, Fenster"]
        );
        // Erstes Kind vom Fenster: durch den leeren Bereich hindurch zur Tabelle.
        assert_eq!(
            spoken(&reduce(&mut s, Command::FirstChildObject.into())),
            vec!["Dateien, Tabelle, 3 Elemente"]
        );
        assert_eq!(
            spoken(&reduce(&mut s, Command::FirstChildObject.into())),
            vec!["brief.odt, Zelle"]
        );
        // Zelle ohne bekannte Kinder: Kinder werden angefordert …
        let fx = reduce(&mut s, Command::FirstChildObject.into());
        assert_eq!(fx, vec![Effect::Platform(Action::LoadChildren(id("c0")))]);
        // … und wenn sie da sind, geht die Navigation weiter.
        add(
            &mut s,
            Node::new("c0.i", Role::Image, "Dokument-Symbol"),
            Some("c0"),
        );
        let fx = reduce(
            &mut s,
            Event::ChildrenChanged {
                parent: id("c0"),
                children: vec![id("c0.i")],
            }
            .into(),
        );
        assert_eq!(spoken(&fx), vec!["Dokument-Symbol, Grafik"]);
        // Die Grafik: einmal anfordern, beim zweiten Mal nicht erneut.
        assert_eq!(
            reduce(&mut s, Command::FirstChildObject.into()),
            vec![Effect::Platform(Action::LoadChildren(id("c0.i")))]
        );
        assert_eq!(
            reduce(&mut s, Command::FirstChildObject.into()),
            vec![Effect::Sound("edge")]
        );
    }

    #[test]
    fn interact_like_voiceover() {
        let mut s = State::new();
        add(&mut s, Node::new("app", Role::Application, "Writer"), None);
        add(&mut s, Node::new("w", Role::Window, "Brief"), Some("app"));
        add(&mut s, Node::new("tb", Role::ToolBar, "Format"), Some("w"));
        for (i, n) in ["Fett", "Kursiv", "Unterstrichen"].iter().enumerate() {
            add(
                &mut s,
                Node::new(format!("b{i}"), Role::Button, *n),
                Some("tb"),
            );
        }
        add(
            &mut s,
            Node::new("doc", Role::Edit, "Text").with_value("Hallo"),
            Some("w"),
        );
        reduce(&mut s, Event::FocusChanged(id("doc")).into());
        // Vorheriges Objekt: die Symbolleiste als ein Element, mit Anzahl.
        assert_eq!(
            spoken(&reduce(&mut s, Command::PrevObject.into())),
            vec!["Format, Symbolleiste, 3 Elemente"]
        );
        // Hinein.
        assert_eq!(
            spoken(&reduce(&mut s, Command::ToggleInteraction.into())),
            vec!["Interagieren mit Format, Symbolleiste, Fett, Schalter"]
        );
        assert_eq!(s.interaction, vec![id("tb")]);
        // Pfeile bleiben in der Symbolleiste.
        assert_eq!(
            spoken(&reduce(&mut s, Command::NextObject.into())),
            vec!["Kursiv, Schalter"]
        );
        reduce(&mut s, Command::NextObject.into());
        assert_eq!(
            reduce(&mut s, Command::NextObject.into()),
            vec![Effect::Sound("edge")]
        );
        // Auf einem Schalter (nichts darin): wieder heraus.
        assert_eq!(
            spoken(&reduce(&mut s, Command::ToggleInteraction.into())),
            vec!["Interaktion beendet, Format, Symbolleiste, 3 Elemente"]
        );
        assert!(s.interaction.is_empty());
        assert_eq!(
            spoken(&reduce(&mut s, Command::NextObject.into())),
            vec!["Text, Eingabefeld, Hallo"]
        );
        // Ohne Gruppe und ohne Interaktion: Fehlerton.
        let fx = reduce(&mut s, Command::ToggleInteraction.into());
        assert!(fx.contains(&Effect::Sound("error")));
        // Fokus verlässt die Gruppe: Interaktion endet von selbst.
        reduce(&mut s, Command::PrevObject.into());
        reduce(&mut s, Command::Interact.into());
        assert_eq!(s.interaction, vec![id("tb")]);
        reduce(&mut s, Event::FocusChanged(id("doc")).into());
        assert!(s.interaction.is_empty());
    }

    #[test]
    fn password_fields_never_reveal_text() {
        use crate::event::CaretUnit;
        let mut s = State::new();
        add(
            &mut s,
            Node::new("app", Role::Application, "Anmeldung"),
            None,
        );
        add(
            &mut s,
            Node::new("pw", Role::Edit, "Passwort")
                .with_states(StateSet::PROTECTED)
                .with_value("3 Zeichen"),
            Some("app"),
        );
        let fx = reduce(&mut s, Event::FocusChanged(id("pw")).into());
        assert_eq!(
            spoken(&fx),
            vec!["Anmeldung, Passwort, Eingabefeld, geschützt, 3 Zeichen"]
        );
        let fx = reduce(
            &mut s,
            Event::Echo {
                id: id("pw"),
                text: "x".into(),
            }
            .into(),
        );
        assert_eq!(spoken(&fx), vec!["Stern"]);
        let fx = reduce(
            &mut s,
            Event::Caret {
                id: id("pw"),
                unit: CaretUnit::Char,
                text: "x".into(),
            }
            .into(),
        );
        assert_eq!(spoken(&fx), vec!["Stern"]);
    }

    #[test]
    fn removed_focus_is_cleared() {
        let mut s = wine_dialog();
        reduce(&mut s, Event::FocusChanged(id("ok")).into());
        reduce(&mut s, Event::NodeRemoved(id("dlg")).into());
        assert_eq!(s.focus, None);
        assert_eq!(
            spoken(&reduce(&mut s, Command::ReadFocus.into())),
            vec!["Kein Fokus"]
        );
    }

    fn braille_of(fx: &[Effect]) -> Vec<(String, Option<usize>)> {
        fx.iter()
            .filter_map(|e| match e {
                Effect::Braille { text, cursor } => Some((text.clone(), *cursor)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn braille_follows_the_text_cursor() {
        let mut s = wine_dialog();
        reduce(&mut s, Input::BrailleDisplayReady { cells: 20 });
        reduce(&mut s, Event::FocusChanged(id("name")).into());
        let line = |t: &str, c: usize| Event::BrailleLine {
            id: id("name"),
            line: t.into(),
            cursor: c,
            start: 0,
        };
        // "Dateiname: " sind 11 Zeichen, Cursor hinter "brief" → Zelle 16.
        let fx = reduce(&mut s, line("brief.txt", 5).into());
        assert_eq!(
            braille_of(&fx),
            vec![("Dateiname: brief.txt".into(), Some(16))]
        );
        // Cursor läuft über den Rand: Ausschnitt springt mit.
        let long = "ein sehr langer Dateiname.txt";
        let fx = reduce(&mut s, line(long, 20).into());
        let (text, cur) = &braille_of(&fx)[0];
        assert_eq!(*cur, Some(11));
        assert_eq!(text, "langer Dateiname.txt");
        // Nicht fokussiertes Feld: Zeile bleibt.
        let other = Event::BrailleLine {
            id: id("ok"),
            line: "x".into(),
            cursor: 0,
            start: 0,
        };
        assert!(reduce(&mut s, other.into()).is_empty());
    }

    #[test]
    fn password_line_shows_only_stars() {
        let mut s = wine_dialog();
        s.tree
            .get_mut(&id("name"))
            .unwrap()
            .states
            .insert(StateSet::PROTECTED);
        reduce(&mut s, Input::BrailleDisplayReady { cells: 40 });
        reduce(&mut s, Event::FocusChanged(id("name")).into());
        let fx = reduce(
            &mut s,
            Event::BrailleLine {
                id: id("name"),
                line: "geheim".into(),
                cursor: 6,
                start: 0,
            }
            .into(),
        );
        assert_eq!(
            braille_of(&fx),
            vec![("Dateiname: ******".into(), Some(17))]
        );
    }

    #[test]
    fn whole_row_is_announced_once() {
        let mut s = file_table();
        reduce(&mut s, Input::BrailleDisplayReady { cells: 40 });
        reduce(&mut s, Event::FocusChanged(id("tbl")).into());
        let fx = reduce(
            &mut s,
            Event::RowSelected {
                id: id("c2"),
                text: "notizen.txt, Text, 2 KiB".into(),
            }
            .into(),
        );
        assert_eq!(spoken(&fx), vec!["notizen.txt, Text, 2 KiB"]);
        assert_eq!(braille_of(&fx)[0].0, "notizen.txt, Text, 2 KiB");
        // Das folgende Fokusereignis auf derselben Zelle bleibt still.
        assert!(spoken(&reduce(&mut s, Event::FocusChanged(id("c2")).into())).is_empty());
        assert_eq!(s.focus, Some(id("c2")));
    }

    #[test]
    fn row_selected_while_focus_is_still_on_the_old_row() {
        // GTK (PCManFM): erst die Auswahl der neuen Zeile, dann der Fokus.
        let mut s = file_table();
        reduce(&mut s, Event::FocusChanged(id("c0")).into());
        let fx = reduce(
            &mut s,
            Event::RowSelected {
                id: id("c1"),
                text: "foto.jpg, 2 MB, JPEG-Bild".into(),
            }
            .into(),
        );
        assert_eq!(spoken(&fx), vec!["foto.jpg, 2 MB, JPEG-Bild"]);
    }

    #[test]
    fn window_title_only_without_focus_event() {
        let mut s = file_table();
        let fg = |t: &str| Event::ForegroundChanged {
            title: t.into(),
            app: "x".into(),
            wine: false,
        };
        let settled = |t: &str| Event::ForegroundSettled { title: t.into() };
        // Programm meldet einen Fokus (auch in einem namenlosen Fenster): still.
        reduce(&mut s, fg("mintMenu.py").into());
        reduce(&mut s, Event::FocusChanged(id("tbl")).into());
        assert!(reduce(&mut s, settled("mintMenu.py").into()).is_empty());
        // Ohne Fokusereignis: Titel ansagen.
        reduce(&mut s, fg("Ohne Barrierefreiheit").into());
        assert_eq!(
            spoken(&reduce(&mut s, settled("Ohne Barrierefreiheit").into())),
            vec!["Ohne Barrierefreiheit"]
        );
    }

    #[test]
    fn echo_modes_follow_settings() {
        use crate::settings::{Echo, Settings};
        let mut s = wine_dialog();
        reduce(&mut s, Event::FocusChanged(id("name")).into());
        let mut set = Settings::default();
        set.keyboard.echo = Echo::Words;
        reduce(&mut s, Input::Settings(Box::new(set.clone())));
        let typed = |s: &mut State, t: &str| {
            spoken(&reduce(
                s,
                Event::Echo {
                    id: id("name"),
                    text: t.into(),
                }
                .into(),
            ))
        };
        assert!(typed(&mut s, "H").is_empty());
        assert!(typed(&mut s, "a").is_empty());
        assert_eq!(typed(&mut s, " "), vec!["Ha"]);
        set.keyboard.echo = Echo::Both;
        reduce(&mut s, Input::Settings(Box::new(set.clone())));
        assert_eq!(typed(&mut s, "o"), vec!["o"]);
        assert_eq!(typed(&mut s, "."), vec!["Punkt", "o"]);
        set.keyboard.echo = Echo::Off;
        reduce(&mut s, Input::Settings(Box::new(set)));
        assert!(typed(&mut s, "x").is_empty());
    }

    #[test]
    fn settings_change_is_announced_but_not_the_first_load() {
        use crate::settings::Settings;
        let mut s = State::new();
        assert!(spoken(&reduce(&mut s, Input::Settings(Box::default()))).is_empty());
        let mut set = Settings::default();
        set.speech.rate = 30;
        assert_eq!(
            spoken(&reduce(&mut s, Input::Settings(Box::new(set.clone())))),
            vec!["Einstellungen übernommen"]
        );
        // Unverändert gespeichert: still.
        assert!(spoken(&reduce(&mut s, Input::Settings(Box::new(set)))).is_empty());
    }

    #[test]
    fn janus_key_and_alt_tab_follow_settings() {
        use crate::keys::{code, KeyEvent};
        use crate::settings::{JanusKey, Settings};
        let mut s = State::new();
        let mut set = Settings::default();
        set.keyboard.janus_key = JanusKey::Insert;
        set.keyboard.alt_tab = false;
        reduce(&mut s, Input::Settings(Box::new(set)));
        // Feststelltaste ist jetzt eine normale Taste.
        let fx = reduce(&mut s, Input::Key(KeyEvent::down(code::CAPSLOCK, 0)));
        assert!(fx.contains(&Effect::ForwardKey {
            code: code::CAPSLOCK,
            value: 1
        }));
        reduce(&mut s, Input::Key(KeyEvent::up(code::CAPSLOCK, 5)));
        // Alt+Tab bleibt beim Desktop, obwohl der Umschalter bereit wäre.
        s.switcher.available = true;
        reduce(&mut s, Input::Key(KeyEvent::down(code::LEFTALT, 10)));
        let fx = reduce(&mut s, Input::Key(KeyEvent::down(code::TAB, 20)));
        assert!(fx.contains(&Effect::ForwardKey {
            code: code::TAB,
            value: 1
        }));
    }

    #[test]
    fn english_output() {
        use crate::i18n::{set_thread_language, Lang};
        set_thread_language(Some(Lang::En));
        let mut s = wine_dialog();
        let fx = reduce(&mut s, Event::FocusChanged(id("ok")).into());
        let text = spoken(&fx).join(" ");
        assert!(text.contains("button"), "{text}");
        assert!(text.contains("dialog"), "{text}");
        let help = spoken(&reduce(&mut s, Command::Help.into())).join(" ");
        assert!(help.starts_with("The Janus key is Caps Lock"), "{help}");
        assert!(help.contains("Janus plus J: settings"));
        set_thread_language(None);
        let help = spoken(&reduce(&mut s, Command::Help.into())).join(" ");
        assert!(help.contains("Janus plus J: Einstellungen"));
    }

    #[test]
    fn janus_ctrl_space_forces_browse_mode_and_janus_space_reads_regions() {
        use crate::keys::{code, KeyEvent};
        let mut s = wine_dialog();
        s.settings.general.browse_on_open = false;
        reduce(&mut s, Event::FocusChanged(id("ok")).into());
        let press = |s: &mut State, mods: &[u16]| {
            reduce(s, Input::Key(KeyEvent::down(code::CAPSLOCK, 0)));
            for m in mods {
                reduce(s, Input::Key(KeyEvent::down(*m, 1)));
            }
            let fx = reduce(s, Input::Key(KeyEvent::down(code::SPACE, 2)));
            reduce(s, Input::Key(KeyEvent::up(code::SPACE, 3)));
            for m in mods {
                reduce(s, Input::Key(KeyEvent::up(*m, 4)));
            }
            reduce(s, Input::Key(KeyEvent::up(code::CAPSLOCK, 5)));
            spoken(&fx).join(" ")
        };
        let t = press(&mut s, &[]);
        assert!(t.starts_with("Bereich:"), "{t}");
        assert!(s.browse.as_ref().is_some_and(|b| b.region));
        let t = press(&mut s, &[code::LEFTCTRL]);
        assert!(t.contains("Lesemodus"), "{t}");
        assert!(s.browse.as_ref().is_some_and(|b| b.forced && !b.region));
    }

    #[test]
    fn braille_display_input() {
        use crate::keys::code;
        let mut s = wine_dialog();
        reduce(&mut s, Input::BrailleDisplayReady { cells: 40 });
        reduce(&mut s, Event::FocusChanged(id("name")).into());
        reduce(
            &mut s,
            Event::BrailleLine {
                id: id("name"),
                line: "brief.txt".into(),
                cursor: 0,
                start: 100,
            }
            .into(),
        );
        // Zeile: "Dateiname: brief.txt". Routing über dem "i" (Zelle 13):
        // 11 Zeichen Beschriftung, also Spalte 2, im Text Position 102.
        let fx = reduce(&mut s, Command::Route(13).into());
        assert_eq!(
            fx,
            vec![Effect::Platform(Action::SetCaret(id("name"), 102))]
        );
        // Routing auf der Beschriftung tut nichts.
        assert!(reduce(&mut s, Command::Route(3).into()).is_empty());
        // Getippter Text geht als Eingabe ans Programm.
        assert_eq!(
            reduce(&mut s, Input::BrailleText("ü".into())),
            vec![Effect::Platform(Action::TypeText("ü".into()))]
        );
        // Strg+Pos1 von der Zeile: Strg drücken, Pos1, loslassen, Strg los.
        let fx = reduce(
            &mut s,
            Input::BrailleKey {
                code: code::HOME,
                shift: false,
                ctrl: true,
                alt: false,
                meta: false,
            },
        );
        let fwd = |c, v| Effect::ForwardKey { code: c, value: v };
        assert_eq!(
            fx,
            vec![
                fwd(code::LEFTCTRL, 1),
                fwd(code::HOME, 1),
                fwd(code::HOME, 0),
                fwd(code::LEFTCTRL, 0)
            ]
        );
        // Ohne Textzeile (Schalter fokussiert): Routing aktiviert.
        reduce(&mut s, Event::FocusChanged(id("ok")).into());
        let fx = reduce(&mut s, Command::Route(0).into());
        assert!(fx.contains(&Effect::Platform(Action::Activate(id("ok")))));
    }

    #[test]
    fn janus_b_toggles_browse_on_open_and_saves() {
        use crate::keys::{code, KeyEvent};
        let mut s = wine_dialog();
        assert!(s.settings.general.browse_on_open);
        reduce(&mut s, Input::Key(KeyEvent::down(code::CAPSLOCK, 0)));
        let fx = reduce(&mut s, Input::Key(KeyEvent::down(code::B, 1)));
        reduce(&mut s, Input::Key(KeyEvent::up(code::B, 2)));
        reduce(&mut s, Input::Key(KeyEvent::up(code::CAPSLOCK, 3)));
        assert_eq!(spoken(&fx), vec!["Lesemodus beim Öffnen aus"]);
        assert!(!s.settings.general.browse_on_open);
        assert!(fx.iter().any(|e| matches!(
            e,
            Effect::SaveSettings(st) if !st.general.browse_on_open
        )));
        // Die gespeicherte Datei kommt zurück: keine zweite Ansage.
        let saved = s.settings.clone();
        assert!(spoken(&reduce(&mut s, Input::Settings(Box::new(saved)))).is_empty());
        let fx = reduce(&mut s, Command::ToggleBrowseOnOpen.into());
        assert_eq!(spoken(&fx), vec!["Lesemodus beim Öffnen an"]);
    }
}

#[cfg(test)]
mod disabled_tests {
    use super::*;
    use crate::tree::{Node, Role};

    #[test]
    fn unavailable_only_when_it_changes() {
        crate::i18n::set_thread_language(Some(crate::i18n::Lang::De));
        let mut s = State::new();
        let app = Node::new("app", Role::Application, "Caja");
        let icon = Node::new("icon", Role::ListItem, "Firefox");
        s.tree.insert(app, None);
        s.tree.insert(icon, Some(NodeId::new("app")));
        s.focus = Some(NodeId::new("icon"));
        let ev = |on| Event::StateChanged {
            id: NodeId::new("icon"),
            state: StateSet::DISABLED,
            enabled: on,
        };
        // Bleibt bedienbar: nichts sagen.
        assert!(reduce(&mut s, ev(false).into()).is_empty());
        // Wird wirklich ausgegraut: einmal sagen, beim zweiten Mal nicht mehr.
        let fx = reduce(&mut s, ev(true).into());
        assert!(fx
            .iter()
            .any(|e| matches!(e, Effect::Speak { text, .. } if text == "nicht verfügbar")));
        assert!(reduce(&mut s, ev(true).into()).is_empty());
    }
}

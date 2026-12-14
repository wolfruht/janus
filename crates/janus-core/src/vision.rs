//! Für Sehbehinderte: Fokusrahmen und Großschrift-Fenster.
//!
//! Nach jedem Schritt des Reducers schaut [`after`] nach:
//! * **Fokusrahmen:** Hat sich das aktuelle Objekt geändert (Fokus,
//!   Navigator oder die Zeile im Lesemodus), fragt Janus das Backend nach
//!   seinem Rechteck (`Action::GetExtents`). Kommt die Antwort
//!   (`Event::Extents`), zeichnet die Shell den Rahmen (`Effect::Highlight`).
//! * **Großschrift:** Alles, was gesprochen wird, geht zusätzlich als
//!   `Effect::LargePrint` an ein Fenster mit großer Schrift und starkem
//!   Kontrast.

use crate::effect::{Action, Effect, HighlightFrame, Priority, Rect};
use crate::i18n::tr;
use crate::reducer::State;
use crate::tree::NodeId;

/// Das Objekt, um das der Rahmen gehört: im Lesemodus das aktuelle Element
/// der Zeile, sonst das Navigatorobjekt bzw. der Fokus.
pub fn current_object(state: &State) -> Option<NodeId> {
    if crate::browse::is_reading(state) {
        let b = state.browse.as_ref()?;
        let line = b.lines.get(b.line)?;
        return Some(
            b.item
                .and_then(|i| line.items.get(i))
                .or_else(|| line.items.iter().find(|i| i.whole))
                .map_or(line.node.clone(), |i| i.node.clone()),
        );
    }
    state.navigator.clone().or_else(|| state.focus.clone())
}

/// Nach jedem Reducer-Schritt: Rahmen und Großschrift nachziehen.
pub fn after(state: &mut State, fx: &mut Vec<Effect>) {
    let v = state.settings.vision.clone();
    if v.large_print {
        let texts: Vec<String> = fx
            .iter()
            .filter_map(|e| match e {
                Effect::Speak { text, .. } if !text.trim().is_empty() => Some(text.clone()),
                _ => None,
            })
            .collect();
        for text in texts {
            fx.push(Effect::LargePrint {
                text,
                size: v.font_size,
                colors: v.colors,
            });
            state.large_print_open = true;
        }
    } else if state.large_print_open {
        state.large_print_open = false;
        fx.push(Effect::LargePrintClose);
    }

    if v.focus_frame {
        let target = current_object(state);
        if target != state.highlight_target {
            state.highlight_target = target.clone();
            fx.push(match target {
                Some(id) => Effect::Platform(Action::GetExtents(id)),
                None => Effect::Highlight(None),
            });
        }
    } else if state.highlight_target.take().is_some() {
        fx.push(Effect::Highlight(None));
    }
}

/// Antwort des Backends mit dem Rechteck eines Objekts.
pub fn on_extents(state: &State, id: &NodeId, rect: Rect) -> Vec<Effect> {
    let v = &state.settings.vision;
    if !v.focus_frame || state.highlight_target.as_ref() != Some(id) {
        return vec![]; // veraltet: inzwischen ist ein anderes Objekt dran
    }
    if rect.w <= 0 || rect.h <= 0 {
        return vec![Effect::Highlight(None)];
    }
    vec![Effect::Highlight(Some(HighlightFrame {
        rect,
        color: v.frame_rgb(),
        width: v.frame_width,
    }))]
}

// ───────────────────────── Positionsabfrage (Janus+P) ─────────────────────────

/// Janus+P: Objekt und Fenster, auf deren Rechtecke Janus wartet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocationQuery {
    pub target: NodeId,
    pub window: NodeId,
    pub target_rect: Option<Rect>,
    pub window_rect: Option<Rect>,
}

fn say(text: impl Into<String>) -> Vec<Effect> {
    vec![
        Effect::StopSpeech,
        Effect::Speak {
            text: text.into(),
            priority: Priority::Interrupt,
        },
    ]
}

/// Janus+P: fragt die Rechtecke des aktuellen Elements und seines Fensters
/// an; die Antwort spricht [`on_location_extents`].
pub fn report_location(state: &mut State) -> Vec<Effect> {
    let Some(target) = current_object(state) else {
        return say(tr("Kein Element", "No element"));
    };
    if target.0.starts_with("wine:") {
        return say(tr(
            "Die Lage ist in Wine-Programmen noch nicht bekannt",
            "The location is not yet known in Wine programs",
        ));
    }
    let window = state
        .tree
        .window_of(&target)
        .or_else(|| state.tree.application_of(&target))
        .map_or(target.clone(), |n| n.id.clone());
    let mut fx = vec![Effect::Platform(Action::GetExtents(target.clone()))];
    if window != target {
        fx.push(Effect::Platform(Action::GetExtents(window.clone())));
    }
    state.location = Some(LocationQuery {
        target,
        window,
        target_rect: None,
        window_rect: None,
    });
    fx
}

/// Lage eines Rechtecks im Fenster in Worten: Neun Felder, je Drittel
/// oben/Mitte/unten und links/Mitte/rechts, nach der Mitte des Elements.
pub fn location_words(target: Rect, window: Rect) -> String {
    if window.w <= 0 || window.h <= 0 {
        return String::new();
    }
    let cx = (target.x + target.w / 2 - window.x) as f64 / window.w as f64;
    let cy = (target.y + target.h / 2 - window.y) as f64 / window.h as f64;
    let third = |v: f64| {
        if v < 1.0 / 3.0 {
            0
        } else if v < 2.0 / 3.0 {
            1
        } else {
            2
        }
    };
    let vert = [
        tr("oben", "top"),
        tr("Mitte", "middle"),
        tr("unten", "bottom"),
    ][third(cy)];
    let horiz = [
        tr("links", "left"),
        tr("Mitte", "centre"),
        tr("rechts", "right"),
    ][third(cx)];
    match (third(cy), third(cx)) {
        (1, 1) => tr("in der Mitte", "in the centre").to_string(),
        (1, _) => format!("{} {horiz}", tr("Mitte", "middle")),
        (_, 1) => format!("{vert} {}", tr("Mitte", "centre")),
        _ => format!("{vert} {horiz}"),
    }
}

/// Antwort des Backends für die Ortsabfrage.
pub fn on_location_extents(state: &mut State, id: &NodeId, rect: Rect) -> Vec<Effect> {
    let Some(q) = state.location.as_mut() else {
        return vec![];
    };
    if *id == q.target {
        q.target_rect = Some(rect);
    }
    if *id == q.window {
        q.window_rect = Some(rect);
    }
    let (Some(t), Some(w)) = (q.target_rect, q.window_rect) else {
        return vec![];
    };
    let same = q.target == q.window;
    state.location = None;
    if t.w <= 0 || t.h <= 0 {
        return say(tr(
            "Das Element ist nicht sichtbar",
            "The element is not visible",
        ));
    }
    if same {
        return say(tr("Das ist das ganze Fenster", "That is the whole window"));
    }
    let words = location_words(t, w);
    if words.is_empty() {
        return say(tr("Lage unbekannt", "Location unknown"));
    }
    say(format!("{words}{}", tr(" im Fenster", " of the window")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{Command, Event};
    use crate::reducer::reduce;
    use crate::tree::{Node, Role};

    fn add(s: &mut State, n: Node, parent: Option<&str>) {
        reduce(
            s,
            Event::NodeAdded {
                node: n,
                parent: parent.map(NodeId::new),
            }
            .into(),
        );
    }

    fn setup() -> State {
        let mut s = State::new();
        s.settings.general.browse_on_open = false;
        add(&mut s, Node::new("app", Role::Application, "Editor"), None);
        add(&mut s, Node::new("win", Role::Window, "Brief"), Some("app"));
        add(&mut s, Node::new("ok", Role::Button, "OK"), Some("win"));
        add(
            &mut s,
            Node::new("no", Role::Button, "Abbrechen"),
            Some("win"),
        );
        s
    }

    fn rect() -> Rect {
        Rect {
            x: 10,
            y: 20,
            w: 80,
            h: 30,
        }
    }

    #[test]
    fn frame_follows_the_focus() {
        let mut s = setup();
        // Aus: keine Anfrage.
        let fx = reduce(&mut s, Event::FocusChanged(NodeId::new("ok")).into());
        assert!(!fx
            .iter()
            .any(|e| matches!(e, Effect::Platform(Action::GetExtents(_)))));
        s.settings.vision.focus_frame = true;
        s.settings.vision.frame_color = "gelb".into();
        let fx = reduce(&mut s, Event::FocusChanged(NodeId::new("no")).into());
        assert!(fx.contains(&Effect::Platform(Action::GetExtents(NodeId::new("no")))));
        // Antwort: Rahmen in Gelb.
        let fx = reduce(
            &mut s,
            Event::Extents {
                id: NodeId::new("no"),
                rect: rect(),
            }
            .into(),
        );
        assert_eq!(
            fx,
            vec![Effect::Highlight(Some(HighlightFrame {
                rect: rect(),
                color: 0xFFE000,
                width: 6
            }))]
        );
        // Veraltete Antwort für ein anderes Objekt: nichts.
        let fx = reduce(
            &mut s,
            Event::Extents {
                id: NodeId::new("ok"),
                rect: rect(),
            }
            .into(),
        );
        assert!(fx.is_empty());
        // Navigator wandert: neues Objekt.
        let fx = reduce(&mut s, Command::PrevObject.into());
        assert!(fx.contains(&Effect::Platform(Action::GetExtents(NodeId::new("ok")))));
        // Abschalten: Rahmen weg.
        s.settings.vision.focus_frame = false;
        let fx = reduce(&mut s, Command::ReadFocus.into());
        assert!(fx.contains(&Effect::Highlight(None)));
    }

    #[test]
    fn large_print_shows_what_is_spoken() {
        let mut s = setup();
        s.settings.vision.large_print = true;
        s.settings.vision.font_size = 48;
        let fx = reduce(&mut s, Event::FocusChanged(NodeId::new("ok")).into());
        let shown: Vec<&String> = fx
            .iter()
            .filter_map(|e| match e {
                Effect::LargePrint { text, size: 48, .. } => Some(text),
                _ => None,
            })
            .collect();
        assert_eq!(shown.len(), 1);
        assert!(shown[0].contains("OK"), "{shown:?}");
        s.settings.vision.large_print = false;
        let fx = reduce(&mut s, Command::ReadFocus.into());
        assert!(fx.contains(&Effect::LargePrintClose));
        assert!(!fx.iter().any(|e| matches!(e, Effect::LargePrint { .. })));
    }

    #[test]
    fn location_words_nine_fields() {
        let w = Rect {
            x: 100,
            y: 100,
            w: 900,
            h: 600,
        };
        let at = |x, y| {
            location_words(
                Rect {
                    x: 100 + x,
                    y: 100 + y,
                    w: 20,
                    h: 10,
                },
                w,
            )
        };
        assert_eq!(at(10, 10), "oben links");
        assert_eq!(at(440, 10), "oben Mitte");
        assert_eq!(at(850, 10), "oben rechts");
        assert_eq!(at(10, 300), "Mitte links");
        assert_eq!(at(440, 300), "in der Mitte");
        assert_eq!(at(850, 300), "Mitte rechts");
        assert_eq!(at(10, 580), "unten links");
        assert_eq!(at(850, 580), "unten rechts");
    }

    #[test]
    fn janus_o_reports_where_the_element_is() {
        let mut s = setup();
        reduce(&mut s, Event::FocusChanged(NodeId::new("no")).into());
        let fx = reduce(&mut s, Command::ReportLocation.into());
        assert!(fx.contains(&Effect::Platform(Action::GetExtents(NodeId::new("no")))));
        assert!(fx.contains(&Effect::Platform(Action::GetExtents(NodeId::new("win")))));
        let ext = |s: &mut State, id: &str, rect| {
            reduce(
                s,
                Event::Extents {
                    id: NodeId::new(id),
                    rect,
                }
                .into(),
            )
        };
        // Erst das Element: noch nichts.
        let fx = ext(
            &mut s,
            "no",
            Rect {
                x: 700,
                y: 520,
                w: 80,
                h: 30,
            },
        );
        assert!(fx.is_empty());
        let fx = ext(
            &mut s,
            "win",
            Rect {
                x: 0,
                y: 0,
                w: 800,
                h: 600,
            },
        );
        assert!(fx.contains(&Effect::Speak {
            text: "unten rechts im Fenster".into(),
            priority: Priority::Interrupt
        }));
        assert!(s.location.is_none());
    }
}

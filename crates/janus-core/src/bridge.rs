//! Protokoll der Wine-Brücke.
//!
//! Das Brückenprogramm `janus-wine-bridge.exe` läuft *in* Wine, liest dort
//! die Windows-Fenster aus und schickt Zeilen über eine TCP-Verbindung an
//! Janus unter Linux. Janus schickt Aktionen zurück.
//!
//! Jede Nachricht ist eine Zeile, Felder sind mit Tabulator getrennt.
//! Tabulator, Zeilenumbruch und Backslash in Texten werden als `\t`, `\n`
//! und `\\` geschrieben.
//!
//! ```text
//! Brücke → Janus
//!   HELLO   <wine-version> <token>
//!   NODE    <id> <eltern-id oder -> <rolle> <zustände> <name> <wert> <beschreibung>
//!   CHILDREN <eltern-id> <id,id,id>
//!   REMOVE  <id>
//!   FOCUS   <id>
//!   STATE   <id> <zustand> <0|1>
//!   NAME    <id> <name>
//!   VALUE   <id> <wert>
//!   ANNOUNCE <text>
//! Janus → Brücke
//!   ACTIVATE <id>
//!   FOCUS    <id>
//! ```
//!
//! IDs sind innerhalb einer Brücke eindeutig (z. B. `h1a2b` für ein
//! Fensterhandle). Janus stellt jeder Verbindung einen eigenen Namensraum
//! voran (`wine:1:h1a2b`), weil mehrere Wine-Umgebungen gleiche Handles haben
//! können.

use crate::event::Event;
use crate::tree::{Node, NodeId, Role, StateSet};

/// Nachricht von der Brücke.
#[derive(Debug, Clone, PartialEq)]
pub enum BridgeMsg {
    Hello {
        version: String,
        token: String,
    },
    Node {
        node: Node,
        parent: Option<String>,
    },
    Children {
        parent: String,
        children: Vec<String>,
    },
    Remove(String),
    Focus(String),
    State {
        id: String,
        state: StateSet,
        enabled: bool,
    },
    Name {
        id: String,
        name: String,
    },
    Value {
        id: String,
        value: String,
    },
    Announce(String),
}

/// Befehl an die Brücke.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BridgeCmd {
    Activate(String),
    Focus(String),
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn opt(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

impl BridgeMsg {
    pub fn encode(&self) -> String {
        match self {
            BridgeMsg::Hello { version, token } => {
                format!("HELLO\t{}\t{}", escape(version), escape(token))
            }
            BridgeMsg::Node { node, parent } => format!(
                "NODE\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                escape(&node.id.0),
                parent.as_deref().map_or("-".to_string(), escape),
                node.role.as_str(),
                node.states.bits(),
                escape(&node.name),
                escape(node.value.as_deref().unwrap_or("")),
                escape(node.description.as_deref().unwrap_or("")),
            ),
            BridgeMsg::Children { parent, children } => format!(
                "CHILDREN\t{}\t{}",
                escape(parent),
                children
                    .iter()
                    .map(|c| escape(c))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            BridgeMsg::Remove(id) => format!("REMOVE\t{}", escape(id)),
            BridgeMsg::Focus(id) => format!("FOCUS\t{}", escape(id)),
            BridgeMsg::State { id, state, enabled } => {
                format!(
                    "STATE\t{}\t{}\t{}",
                    escape(id),
                    state.bits(),
                    *enabled as u8
                )
            }
            BridgeMsg::Name { id, name } => format!("NAME\t{}\t{}", escape(id), escape(name)),
            BridgeMsg::Value { id, value } => format!("VALUE\t{}\t{}", escape(id), escape(value)),
            BridgeMsg::Announce(t) => format!("ANNOUNCE\t{}", escape(t)),
        }
    }

    pub fn decode(line: &str) -> Option<BridgeMsg> {
        let f: Vec<String> = line
            .trim_end_matches(['\r', '\n'])
            .split('\t')
            .map(unescape)
            .collect();
        let get = |i: usize| f.get(i).map(String::as_str);
        Some(match get(0)? {
            "HELLO" => BridgeMsg::Hello {
                version: get(1)?.into(),
                token: get(2).unwrap_or("").into(),
            },
            "NODE" => {
                let mut node = Node::new(get(1)?, Role::from_name(get(3)?), get(5).unwrap_or(""));
                node.states = StateSet::from_bits(get(4)?.parse().ok()?);
                node.value = get(6).and_then(opt);
                node.description = get(7).and_then(opt);
                let parent = get(2).filter(|p| *p != "-").map(String::from);
                BridgeMsg::Node { node, parent }
            }
            "CHILDREN" => BridgeMsg::Children {
                parent: get(1)?.into(),
                children: get(2)
                    .unwrap_or("")
                    .split(',')
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect(),
            },
            "REMOVE" => BridgeMsg::Remove(get(1)?.into()),
            "FOCUS" => BridgeMsg::Focus(get(1)?.into()),
            "STATE" => BridgeMsg::State {
                id: get(1)?.into(),
                state: StateSet::from_bits(get(2)?.parse().ok()?),
                enabled: get(3)? == "1",
            },
            "NAME" => BridgeMsg::Name {
                id: get(1)?.into(),
                name: get(2).unwrap_or("").into(),
            },
            "VALUE" => BridgeMsg::Value {
                id: get(1)?.into(),
                value: get(2).unwrap_or("").into(),
            },
            "ANNOUNCE" => BridgeMsg::Announce(get(1)?.into()),
            _ => return None,
        })
    }

    /// Übersetzt in ein Janus-Ereignis; `ns` ist der Namensraum der Verbindung
    /// (z. B. `wine:1:`). `Hello` ergibt kein Ereignis.
    pub fn into_event(self, ns: &str) -> Option<Event> {
        let id = |s: &str| NodeId(format!("{ns}{s}"));
        Some(match self {
            BridgeMsg::Hello { .. } => return None,
            BridgeMsg::Node { mut node, parent } => {
                node.id = id(&node.id.0);
                Event::NodeAdded {
                    node,
                    parent: parent.map(|p| id(&p)),
                }
            }
            BridgeMsg::Children { parent, children } => Event::ChildrenChanged {
                parent: id(&parent),
                children: children.iter().map(|c| id(c)).collect(),
            },
            BridgeMsg::Remove(i) => Event::NodeRemoved(id(&i)),
            BridgeMsg::Focus(i) => Event::FocusChanged(id(&i)),
            BridgeMsg::State {
                id: i,
                state,
                enabled,
            } => Event::StateChanged {
                id: id(&i),
                state,
                enabled,
            },
            BridgeMsg::Name { id: i, name } => Event::NameChanged { id: id(&i), name },
            BridgeMsg::Value { id: i, value } => Event::ValueChanged { id: id(&i), value },
            BridgeMsg::Announce(text) => Event::Announcement {
                text,
                important: false,
            },
        })
    }
}

impl BridgeCmd {
    pub fn encode(&self) -> String {
        match self {
            BridgeCmd::Activate(id) => format!("ACTIVATE\t{}", escape(id)),
            BridgeCmd::Focus(id) => format!("FOCUS\t{}", escape(id)),
        }
    }

    pub fn decode(line: &str) -> Option<BridgeCmd> {
        let mut f = line
            .trim_end_matches(['\r', '\n'])
            .split('\t')
            .map(unescape);
        Some(match f.next()?.as_str() {
            "ACTIVATE" => BridgeCmd::Activate(f.next()?),
            "FOCUS" => BridgeCmd::Focus(f.next()?),
            _ => return None,
        })
    }
}

/// Ist das eine Janus-ID aus der Wine-Brücke?
pub fn is_wine_id(id: &NodeId) -> bool {
    id.0.starts_with("wine:")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let node = Node::new("h1f", Role::CheckBox, "Groß\tklein")
            .with_states(StateSet::CHECKED | StateSet::FOCUSABLE)
            .with_value("a\\b\nc");
        let msgs = vec![
            BridgeMsg::Hello {
                version: "9.0".into(),
                token: "abc".into(),
            },
            BridgeMsg::Node {
                node,
                parent: Some("h1".into()),
            },
            BridgeMsg::Node {
                node: Node::new("p7", Role::Application, "notepad"),
                parent: None,
            },
            BridgeMsg::Children {
                parent: "h1".into(),
                children: vec!["h1f".into(), "h20".into()],
            },
            BridgeMsg::Children {
                parent: "h2".into(),
                children: vec![],
            },
            BridgeMsg::Remove("h1f".into()),
            BridgeMsg::Focus("h1f".into()),
            BridgeMsg::State {
                id: "h1f".into(),
                state: StateSet::CHECKED,
                enabled: false,
            },
            BridgeMsg::Name {
                id: "h1".into(),
                name: "Neu".into(),
            },
            BridgeMsg::Value {
                id: "h1".into(),
                value: "".into(),
            },
            BridgeMsg::Announce("Gespeichert".into()),
        ];
        for m in msgs {
            let line = m.encode();
            assert!(!line.contains('\n'), "{line}");
            assert_eq!(BridgeMsg::decode(&line), Some(m));
        }
        for c in [
            BridgeCmd::Activate("h1".into()),
            BridgeCmd::Focus("h2:3".into()),
        ] {
            assert_eq!(BridgeCmd::decode(&c.encode()), Some(c));
        }
        assert_eq!(BridgeMsg::decode("UNSINN\t1"), None);
        assert_eq!(BridgeMsg::decode("NODE\tx"), None);
    }

    #[test]
    fn namespaced_events() {
        let e = BridgeMsg::Node {
            node: Node::new("h1", Role::Button, "OK"),
            parent: Some("h0".into()),
        }
        .into_event("wine:2:")
        .unwrap();
        match e {
            Event::NodeAdded { node, parent } => {
                assert_eq!(node.id, NodeId::new("wine:2:h1"));
                assert_eq!(parent, Some(NodeId::new("wine:2:h0")));
                assert!(is_wine_id(&node.id));
            }
            other => panic!("{other:?}"),
        }
        for r in [Role::Button, Role::ListItem, Role::Unknown] {
            assert_eq!(Role::from_name(r.as_str()), r);
        }
    }
}

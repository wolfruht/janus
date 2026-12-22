//! AT-SPI-Backend: liest Linux-Programme über den Accessibility-Bus aus.
//!
//! Ablauf:
//! 1. Über den Session-Bus die Adresse des Accessibility-Busses holen
//!    (`org.a11y.Bus.GetAddress`) und `IsEnabled` setzen, damit
//!    GTK, Qt und Co. ihre Barrierefreiheit einschalten.
//! 2. Ereignisse abonnieren (`AddMatch` + `Registry.RegisterEvent`).
//! 3. Alle Anwendungen und ihre Fenster einlesen.
//! 4. Bei jedem Fokuswechsel die Umgebung des Fokus nachladen (Vorfahren,
//!    Geschwister, Kinder) – so bleibt der Baum klein, und die
//!    Objektnavigation funktioniert trotzdem rund um den Fokus.
//!
//! Alles läuft in einem eigenen Thread. Jeder Aufruf hat ein Zeitlimit, damit
//! eine hängende Anwendung Janus nicht einfriert.

use crate::dbus::{Connection, Error, Message, Value};
use crate::map_role;
use janus_core::i18n::tr;
use janus_core::platform::{AccessibilityBackend, BoxError};
use janus_core::{Action, CaretUnit, Event, Input, Node, NodeId, Role, StateSet};
use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const ACC: &str = "org.a11y.atspi.Accessible";
const TEXT: &str = "org.a11y.atspi.Text";
const VALUE: &str = "org.a11y.atspi.Value";
const TABLE: &str = "org.a11y.atspi.Table";
const APPLICATION: &str = "org.a11y.atspi.Application";
const REGISTRY: &str = "org.a11y.atspi.Registry";
const ROOT_PATH: &str = "/org/a11y/atspi/accessible/root";
const NULL_PATH: &str = "/org/a11y/atspi/null";

/// Höchstens so viele Kinder pro Objekt laden (Tabellen können riesig sein).
const MAX_CHILDREN: usize = 300;
/// Höchstens so viele Knoten einer Webseite laden.
const MAX_DOCUMENT_NODES: usize = 8000;
/// Zeitlimit für einzelne Aufrufe an Anwendungen.
const CALL_TIMEOUT: Duration = Duration::from_millis(1500);

/// AT-SPI-Zustände (Bitnummern aus `AtspiStateType`).
mod st {
    pub const CHECKED: u32 = 4;
    pub const COLLAPSED: u32 = 5;
    pub const ENABLED: u32 = 8;
    pub const EXPANDABLE: u32 = 9;
    pub const EXPANDED: u32 = 10;
    pub const FOCUSABLE: u32 = 11;
    pub const FOCUSED: u32 = 12;
    pub const MULTI_LINE: u32 = 17;
    pub const PRESSED: u32 = 20;
    #[allow(dead_code)]
    pub const SELECTABLE: u32 = 22;
    pub const SELECTED: u32 = 23;
    pub const SENSITIVE: u32 = 24;
    pub const SHOWING: u32 = 25;
    pub const REQUIRED: u32 = 33;
    pub const READ_ONLY: u32 = 43;
}

fn has(bits: u64, n: u32) -> bool {
    bits & (1u64 << n) != 0
}

/// Janus-ID aus Bus-Name und Objektpfad.
pub fn node_id(bus: &str, path: &str) -> NodeId {
    NodeId(format!("{bus}{path}"))
}

/// Zerlegt eine Janus-ID wieder in Bus-Name und Objektpfad.
pub fn split_id(id: &NodeId) -> Option<(&str, &str)> {
    let i = id.0.find('/')?;
    Some((&id.0[..i], &id.0[i..]))
}

/// Übersetzt AT-SPI-Zustände in Janus-Zustände.
pub fn map_states(bits: u64, role: Role) -> StateSet {
    let mut s = StateSet::empty();
    if has(bits, st::FOCUSABLE) {
        s.insert(StateSet::FOCUSABLE);
    }
    if has(bits, st::FOCUSED) {
        s.insert(StateSet::FOCUSED);
    }
    if has(bits, st::CHECKED) || (role == Role::CheckBox && has(bits, st::PRESSED)) {
        s.insert(StateSet::CHECKED);
    }
    if has(bits, st::EXPANDED) {
        s.insert(StateSet::EXPANDED);
    } else if has(bits, st::EXPANDABLE) || has(bits, st::COLLAPSED) {
        s.insert(StateSet::COLLAPSED);
    }
    // "ausgewählt" bei Listen- und Menüeinträgen weglassen, das ist beim Fokus selbstverständlich.
    if has(bits, st::SELECTED)
        && !matches!(
            role,
            Role::ListItem | Role::TreeItem | Role::MenuItem | Role::Tab | Role::Cell
        )
    {
        s.insert(StateSet::SELECTED);
    }
    let interactive = matches!(
        role,
        Role::Button
            | Role::CheckBox
            | Role::RadioButton
            | Role::Edit
            | Role::MenuItem
            | Role::ComboBox
            | Role::Link
            | Role::ListItem
            | Role::Tab
            | Role::Slider
    );
    // Manche Programme melden bei eigenen Elementen gar nicht, ob sie
    // bedienbar sind (z. B. die Symbole auf dem MATE-Schreibtisch in Caja,
    // Symbolansichten, eigene Listen). Wer den Fokus hat, oder ein
    // ausgewählter Listeneintrag bzw. ein ausgewähltes Symbol, ist bedienbar:
    // ausgegraute GTK-Elemente bekommen keinen Fokus. Ausgegraute
    // Menüpunkte (ausgewählt, aber ohne Fokus) heißen weiter „nicht verfügbar“.
    let usable = has(bits, st::FOCUSED)
        || (has(bits, st::SELECTED) && matches!(role, Role::ListItem | Role::TreeItem));
    if interactive && !usable && !has(bits, st::ENABLED) && !has(bits, st::SENSITIVE) {
        s.insert(StateSet::DISABLED);
    }
    if has(bits, st::READ_ONLY) {
        s.insert(StateSet::READ_ONLY);
    }
    if has(bits, st::REQUIRED) {
        s.insert(StateSet::REQUIRED);
    }
    if !has(bits, st::SHOWING) && matches!(role, Role::Window | Role::Dialog) {
        s.insert(StateSet::INVISIBLE);
    }
    s
}

fn fmt_number(x: f64) -> String {
    if x.fract() == 0.0 {
        format!("{}", x as i64)
    } else {
        format!("{x:.1}").replace('.', ",")
    }
}

// ───────────────────────── Leser-Thread ─────────────────────────

/// Bekannte Knoten und ihre Rolle, geteilt zwischen dem Ereignis-Thread und
/// den Threads, die Webseiten laden.
#[derive(Clone, Default)]
struct Known(Arc<Mutex<HashMap<NodeId, Role>>>);

impl Known {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<NodeId, Role>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn contains_key(&self, id: &NodeId) -> bool {
        self.lock().contains_key(id)
    }
    fn get(&self, id: &NodeId) -> Option<Role> {
        self.lock().get(id).copied()
    }
    fn insert(&self, id: NodeId, role: Role) {
        self.lock().insert(id, role);
    }
    fn remove(&self, id: &NodeId) -> Option<Role> {
        self.lock().remove(id)
    }
    fn retain(&self, f: impl FnMut(&NodeId, &mut Role) -> bool) {
        self.lock().retain(f);
    }
}

struct Reader {
    conn: Connection,
    tx: Sender<Input>,
    roles: Known,
    registry_owner: String,
    /// Letzte Cursorposition: (Objekt, Position, Zeilenanfang).
    caret: Option<(NodeId, i32, i32)>,
    /// Nach Tippen/Löschen die folgende Cursorbewegung nicht vorlesen.
    suppress_caret: Option<NodeId>,
    /// Auch bekannte Objekte frisch lesen (Puffer neu aufbauen).
    refresh: bool,
    /// Zuletzt gemeldeter Fokus mit Zeitpunkt. Nach "Fenster aktiviert" kommt
    /// oft gleich danach noch ein Fokus-Ereignis für dasselbe Objekt; das soll
    /// nicht doppelt gesprochen werden.
    last_focus: Option<(NodeId, std::time::Instant)>,
    /// Name der Anwendung je Busname (zwischengespeichert).
    app_names: HashMap<String, String>,
    /// Zuletzt angesagter Eintrag des Fensterumschalters.
    last_switch: Option<(String, std::time::Instant)>,
    /// Zuletzt angesagte Tabellenzeile: (Tabelle, Zeile, Zeitpunkt).
    last_row: Option<(NodeId, i32, std::time::Instant)>,
    /// Je Busname: schon geprüft, ob es ein Chromium-Programm ist (und es
    /// dann geweckt).
    chromium: HashMap<String, bool>,
}

/// Werkzeugkasten-Namen von Chromium (Chrome, Chromium, Edge, Brave, Vivaldi,
/// Opera und alle Electron-Programme wie VS Code, Discord, Signal).
fn is_chromium_toolkit(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    n == "chromium" || n == "chrome" || n == "electron"
}

/// Fenstermanager, deren Alt+Tab-Umschalter ein GTK-Fenster mit einer
/// Beschriftung ist (MATE: marco, GNOME Flashback: metacity).
fn is_window_manager(app: &str) -> bool {
    matches!(app, "marco" | "metacity")
}

/// Rollen, deren Textinhalt Janus liest (für den Lesemodus).
fn wants_text(role: Role) -> bool {
    !matches!(
        role,
        Role::Application
            | Role::Window
            | Role::Dialog
            | Role::MenuBar
            | Role::Menu
            | Role::Terminal
    )
}

fn prop_call(bus: &str, path: &str, iface: &str, name: &str) -> Message {
    Message::method_call(
        bus,
        path,
        "org.freedesktop.DBus.Properties",
        "Get",
        vec![Value::str(iface), Value::str(name)],
    )
}

fn first(r: &Result<Vec<Value>, Error>) -> Option<&Value> {
    r.as_ref().ok()?.first().map(Value::unwrap_variant)
}

impl Reader {
    fn new(conn: Connection, tx: Sender<Input>, roles: Known, registry_owner: String) -> Self {
        Reader {
            conn,
            tx,
            roles,
            registry_owner,
            caret: None,
            suppress_caret: None,
            refresh: false,
            last_focus: None,
            app_names: HashMap::new(),
            last_switch: None,
            last_row: None,
            chromium: HashMap::new(),
        }
    }

    /// Die AT-SPI-Zustandsbits eines Objekts.
    fn state_bits(&mut self, bus: &str, path: &str) -> Option<u64> {
        let r = self.conn.call_many(
            vec![Message::method_call(bus, path, ACC, "GetState", vec![])],
            CALL_TIMEOUT,
        );
        let a = first(r.first()?)?.as_array()?;
        let lo = a.first().and_then(Value::as_u32).unwrap_or(0) as u64;
        let hi = a.get(1).and_then(Value::as_u32).unwrap_or(0) as u64;
        Some(lo | (hi << 32))
    }

    /// Chromium baut den Baum der Webinhalte (auch in Electron-Programmen)
    /// erst, wenn ein Screenreader danach fragt; sonst braucht es
    /// `--force-renderer-accessibility`. Als Zeichen gelten die Aufrufe
    /// `GetAttributes` und `GetRelationSet`, die Orca auch macht. Janus ruft
    /// sie einmal je Programm auf dem Programm, seinen Fenstern und dem
    /// gegebenen Objekt auf. Gibt `true` zurück, wenn das Programm gerade erst
    /// geweckt wurde (dann braucht der Baum einen Moment).
    fn wake_chromium(&mut self, bus: &str, path: &str) -> bool {
        if self.chromium.contains_key(bus) || self.is_registry(bus, path) {
            return false;
        }
        let toolkit = self
            .prop(bus, ROOT_PATH, APPLICATION, "ToolkitName")
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default();
        let chromium = is_chromium_toolkit(&toolkit);
        self.chromium.insert(bus.to_string(), chromium);
        if !chromium {
            return false;
        }
        let mut objs = vec![(bus.to_string(), ROOT_PATH.to_string())];
        objs.extend(self.children(bus, ROOT_PATH).unwrap_or_default());
        if path != ROOT_PATH {
            objs.push((bus.to_string(), path.to_string()));
        }
        let calls = objs
            .iter()
            .flat_map(|(b, p)| {
                [
                    Message::method_call(b, p, ACC, "GetAttributes", vec![]),
                    Message::method_call(b, p, ACC, "GetRelationSet", vec![]),
                ]
            })
            .collect();
        let _ = self.conn.call_many(calls, CALL_TIMEOUT);
        true
    }

    /// Text an einer Position: (Text, Anfang, Ende). `gran`: 0 Zeichen,
    /// 1 Wort, 3 Zeile. Ältere Programme kennen nur `GetTextAtOffset`.
    fn text_at(
        &mut self,
        bus: &str,
        path: &str,
        offset: i32,
        gran: u32,
    ) -> Option<(String, i32, i32)> {
        let parse = |b: Vec<Value>| -> Option<(String, i32, i32)> {
            Some((
                b.first()?.as_str()?.to_string(),
                b.get(1)?.as_i32()?,
                b.get(2)?.as_i32()?,
            ))
        };
        if let Some(r) = self
            .call(
                bus,
                path,
                TEXT,
                "GetStringAtOffset",
                vec![Value::I32(offset), Value::U32(gran)],
            )
            .ok()
            .and_then(parse)
        {
            return Some(r);
        }
        let boundary = match gran {
            0 => 0, // CHAR
            1 => 1, // WORD_START
            _ => 5, // LINE_START
        };
        self.call(
            bus,
            path,
            TEXT,
            "GetTextAtOffset",
            vec![Value::I32(offset), Value::U32(boundary)],
        )
        .ok()
        .and_then(parse)
    }

    /// Textcursor bewegt: Zeichen, Wort oder Zeile bestimmen und melden.
    fn on_caret(&mut self, bus: &str, path: &str, offset: i32) {
        let id = node_id(bus, path);
        if self.suppress_caret.take().as_ref() == Some(&id) {
            // Bewegung durch Tippen: nur merken und die Braillezeile
            // nachführen, nicht vorlesen.
            let line = self.text_at(bus, path, offset, 3);
            let start = line.as_ref().map_or(0, |l| l.1);
            if let Some((text, start, _)) = line {
                self.send_line(&id, text, start, offset);
            }
            self.caret = Some((id, offset, start));
            return;
        }
        let Some((line, start, _)) = self.text_at(bus, path, offset, 3) else {
            return;
        };
        self.send_line(&id, line.clone(), start, offset);
        let old = self.caret.take().filter(|(i, _, _)| *i == id);
        let unit = match old {
            Some((_, o, s)) if s == start && (offset - o).abs() == 1 => CaretUnit::Char,
            Some((_, _, s)) if s == start => CaretUnit::Word,
            _ => CaretUnit::Line,
        };
        let text = match unit {
            CaretUnit::Line => line,
            CaretUnit::Char => self
                .call(
                    bus,
                    path,
                    TEXT,
                    "GetText",
                    vec![Value::I32(offset), Value::I32(offset + 1)],
                )
                .ok()
                .and_then(|b| b.first().and_then(Value::as_str).map(String::from))
                .unwrap_or_default(),
            CaretUnit::Word => self
                .text_at(bus, path, offset, 1)
                .map(|w| w.0)
                .unwrap_or_default(),
        };
        self.caret = Some((id.clone(), offset, start));
        self.send(Event::Caret { id, unit, text });
    }

    /// Zeile und Cursorspalte an den Kern (für die Braillezeile).
    fn send_line(&self, id: &NodeId, line: String, start: i32, offset: i32) {
        let line = line.trim_end_matches(['\n', '\r']).to_string();
        let cursor = (offset - start).max(0) as usize;
        self.send(Event::BrailleLine {
            id: id.clone(),
            line,
            cursor,
            start: start.max(0) as usize,
        });
    }

    /// Aktuelle Zeile eines Textobjekts am Cursor an den Kern schicken
    /// (nach Fokus, Tippen, Löschen, Terminal-Ausgabe).
    fn send_line_at_caret(&mut self, bus: &str, path: &str) {
        let Some(offset) = self
            .prop(bus, path, TEXT, "CaretOffset")
            .ok()
            .and_then(|v| v.as_i32())
            .filter(|o| *o >= 0)
        else {
            return;
        };
        if let Some((line, start, _)) = self.text_at(bus, path, offset, 3) {
            self.send_line(&node_id(bus, path), line, start, offset);
        }
    }

    /// Ganze Tabellenzeile zu einer ausgewählten Zelle: (Tabelle, Zeile,
    /// erste Zelle, Text). GTK meldet jede Spalte einzeln als ausgewählt und
    /// steckt z. B. den Dateinamen in ein Unterelement der Namensspalte.
    fn table_row(&mut self, bus: &str, path: &str) -> Option<(NodeId, i32, NodeId, String)> {
        let (tb, tp) = self.parent_of(bus, path)?;
        let index = self
            .call(bus, path, ACC, "GetIndexInParent", vec![])
            .ok()?
            .first()?
            .as_i32()?;
        let row = self
            .call(&tb, &tp, TABLE, "GetRowAtIndex", vec![Value::I32(index)])
            .ok()?
            .first()?
            .as_i32()
            .filter(|r| *r >= 0)?;
        let ncols = self
            .prop(&tb, &tp, TABLE, "NColumns")
            .ok()?
            .as_i32()?
            .clamp(0, 30);
        let mut parts = Vec::new();
        let mut first: Option<NodeId> = None;
        for c in 0..ncols {
            let Some((cb, cp)) = self
                .call(
                    &tb,
                    &tp,
                    TABLE,
                    "GetAccessibleAt",
                    vec![Value::I32(row), Value::I32(c)],
                )
                .ok()
                .and_then(|r| r.first().and_then(obj_ref))
            else {
                continue;
            };
            if first.is_none() {
                first = Some(node_id(&cb, &cp));
            }
            let mut text = self.cell_text(&cb, &cp);
            if text.is_empty() {
                // Behälterzelle (Symbol + Name): Namen der Unterelemente.
                let kids = self.children(&cb, &cp).unwrap_or_default();
                text = kids
                    .iter()
                    .take(6)
                    .map(|(kb, kp)| self.cell_text(kb, kp))
                    .filter(|t| !t.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
            }
            if !text.is_empty() {
                parts.push(text);
            }
        }
        if parts.is_empty() {
            return None;
        }
        Some((node_id(&tb, &tp), row, first?, parts.join(", ")))
    }

    /// Name einer Zelle, ersatzweise ihr Text.
    fn cell_text(&mut self, bus: &str, path: &str) -> String {
        let name = self
            .prop(bus, path, ACC, "Name")
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default();
        if !name.trim().is_empty() {
            return name.trim().to_string();
        }
        // Nur fragen, wenn das Objekt Text hat (sonst meckert GTK, z. B. bei
        // Symbolzellen).
        let has_text = self
            .call(bus, path, ACC, "GetInterfaces", vec![])
            .ok()
            .and_then(|r| {
                r.first()
                    .and_then(Value::as_array)
                    .map(|a| a.iter().any(|v| v.as_str() == Some(TEXT)))
            })
            .unwrap_or(false);
        if !has_text {
            return String::new();
        }
        let n = self
            .prop(bus, path, TEXT, "CharacterCount")
            .ok()
            .and_then(|v| v.as_i32())
            .unwrap_or(0);
        if n <= 0 {
            return String::new();
        }
        self.call(
            bus,
            path,
            TEXT,
            "GetText",
            vec![Value::I32(0), Value::I32(n.min(500))],
        )
        .ok()
        .and_then(|b| {
            b.first()
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string())
        })
        .unwrap_or_default()
    }

    fn send(&self, e: Event) -> bool {
        self.tx.send(Input::Event(e)).is_ok()
    }

    fn call(
        &mut self,
        bus: &str,
        path: &str,
        iface: &str,
        member: &str,
        body: Vec<Value>,
    ) -> Result<Vec<Value>, Error> {
        self.conn
            .call_timeout(bus, path, iface, member, body, CALL_TIMEOUT)
    }

    fn prop(&mut self, bus: &str, path: &str, iface: &str, name: &str) -> Result<Value, Error> {
        let body = self.call(
            bus,
            path,
            "org.freedesktop.DBus.Properties",
            "Get",
            vec![Value::str(iface), Value::str(name)],
        )?;
        body.into_iter()
            .next()
            .map(|v| v.unwrap_variant().clone())
            .ok_or_else(|| "leere Antwort".into())
    }

    /// Liste der Kinder als (Bus, Pfad).
    fn children(&mut self, bus: &str, path: &str) -> Result<Vec<(String, String)>, Error> {
        let refs: Vec<(String, String)> = match self.call(bus, path, ACC, "GetChildren", vec![]) {
            Ok(body) => body
                .first()
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(obj_ref).collect())
                .unwrap_or_default(),
            Err(_) => {
                // Ältere Anwendungen: ChildCount + GetChildAtIndex.
                let n = self
                    .prop(bus, path, ACC, "ChildCount")?
                    .as_i32()
                    .unwrap_or(0)
                    .clamp(0, MAX_CHILDREN as i32);
                let calls = (0..n)
                    .map(|i| {
                        Message::method_call(bus, path, ACC, "GetChildAtIndex", vec![Value::I32(i)])
                    })
                    .collect();
                self.conn
                    .call_many(calls, CALL_TIMEOUT)
                    .iter()
                    .filter_map(|r| first(r).and_then(obj_ref))
                    .collect()
            }
        };
        Ok(refs
            .into_iter()
            .filter(|(_, p)| p != NULL_PATH)
            .take(MAX_CHILDREN)
            .collect())
    }

    /// Liest ein einzelnes Objekt aus.
    fn fetch_node(&mut self, bus: &str, path: &str) -> Result<Node, Error> {
        self.fetch_nodes(&[(bus.to_string(), path.to_string())])
            .pop()
            .flatten()
            .ok_or_else(|| {
                janus_core::trf!("{bus}{path} antwortet nicht", "{bus}{path} does not answer")
                    .into()
            })
    }

    /// Liest viele Objekte auf einmal, mit gebündelten Aufrufen in zwei Runden:
    /// 1. Rolle, Name, Beschreibung, Zustände, Textlänge
    /// 2. Text, Überschriftenebene, Reglerwerte
    fn fetch_nodes(&mut self, objs: &[(String, String)]) -> Vec<Option<Node>> {
        const PER: usize = 5;
        let mut calls = Vec::with_capacity(objs.len() * PER);
        for (b, p) in objs {
            calls.push(Message::method_call(b, p, ACC, "GetRoleName", vec![]));
            calls.push(prop_call(b, p, ACC, "Name"));
            calls.push(prop_call(b, p, ACC, "Description"));
            calls.push(Message::method_call(b, p, ACC, "GetState", vec![]));
            calls.push(prop_call(b, p, TEXT, "CharacterCount"));
        }
        let r1 = self.conn.call_many(calls, CALL_TIMEOUT);

        struct Partial {
            node: Node,
            count: i32,
            multi_line: bool,
        }
        let mut parts: Vec<Option<Partial>> = Vec::with_capacity(objs.len());
        for (i, (b, p)) in objs.iter().enumerate() {
            let r = &r1[i * PER..(i + 1) * PER];
            let Some(role_name) = first(&r[0]).and_then(Value::as_str) else {
                parts.push(None); // Objekt gibt es nicht (mehr) oder es hängt
                continue;
            };
            let role = map_role(role_name);
            let name = first(&r[1])
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let description = first(&r[2])
                .and_then(Value::as_str)
                .filter(|d| !d.is_empty() && *d != name)
                .map(String::from);
            let bits = first(&r[3])
                .and_then(Value::as_array)
                .map(|a| {
                    let lo = a.first().and_then(Value::as_u32).unwrap_or(0) as u64;
                    let hi = a.get(1).and_then(Value::as_u32).unwrap_or(0) as u64;
                    lo | (hi << 32)
                })
                .unwrap_or(0);
            let count = first(&r[4]).and_then(Value::as_i32).unwrap_or(0);
            let mut node =
                Node::new(node_id(b, p).0, role, name).with_states(map_states(bits, role));
            if role_name == "password text" {
                node.states.insert(StateSet::PROTECTED);
            }
            node.description = description;
            parts.push(Some(Partial {
                node,
                count,
                multi_line: has(bits, st::MULTI_LINE),
            }));
        }

        // Zellen ohne Namen sind in GTK-Tabellen oft Behälter (Symbol + Name,
        // z. B. die Namensspalte in PCManFM, Caja, Thunar): Name aus den
        // Unterelementen holen.
        for (i, part) in parts.iter_mut().enumerate() {
            let Some(pt) = part else { continue };
            if pt.node.role == Role::Cell && pt.node.name.trim().is_empty() && pt.count == 0 {
                let (b, p) = &objs[i];
                let kids = self.children(b, p).unwrap_or_default();
                let text = kids
                    .iter()
                    .take(6)
                    .map(|(kb, kp)| self.cell_text(kb, kp))
                    .filter(|t| !t.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                if !text.is_empty() {
                    pt.node.name = text;
                }
            }
        }

        #[derive(Clone, Copy)]
        enum Want {
            Text(usize),
            Level(usize),
            Cur(usize),
            Max(usize),
        }
        let mut calls = Vec::new();
        let mut wants = Vec::new();
        for (i, part) in parts.iter().enumerate() {
            let Some(pt) = part else { continue };
            let (b, p) = &objs[i];
            let role = pt.node.role;
            if pt.count > 0 && (role == Role::Edit || wants_text(role)) {
                let limit = if role == Role::Edit { 2000 } else { 4000 };
                calls.push(Message::method_call(
                    b,
                    p,
                    TEXT,
                    "GetText",
                    vec![Value::I32(0), Value::I32(pt.count.min(limit))],
                ));
                wants.push(Want::Text(i));
            }
            if role == Role::Heading {
                calls.push(Message::method_call(b, p, ACC, "GetAttributes", vec![]));
                wants.push(Want::Level(i));
            }
            if matches!(role, Role::Slider | Role::ProgressBar) {
                calls.push(prop_call(b, p, VALUE, "CurrentValue"));
                wants.push(Want::Cur(i));
                calls.push(prop_call(b, p, VALUE, "MaximumValue"));
                wants.push(Want::Max(i));
            }
        }
        let r2 = if calls.is_empty() {
            Vec::new()
        } else {
            self.conn.call_many(calls, CALL_TIMEOUT)
        };
        let mut cur_vals: HashMap<usize, f64> = HashMap::new();
        for (w, r) in wants.iter().zip(r2.iter()) {
            match *w {
                Want::Text(i) => {
                    if let (Some(pt), Some(t)) =
                        (parts[i].as_mut(), first(r).and_then(Value::as_str))
                    {
                        if pt.node.states.contains(StateSet::PROTECTED) {
                            // Passwort: nur die Länge, nie den Inhalt.
                            let n = t.chars().count();
                            pt.node.value =
                                (n > 0).then(|| format!("{n} {}", tr("Zeichen", "characters")));
                        } else if pt.node.role == Role::Edit {
                            pt.node.value = Some(if pt.multi_line {
                                // Nur die erste Zeile; Zeilen lesen kommt mit der Caret-Verfolgung.
                                t.lines().next().unwrap_or("").chars().take(200).collect()
                            } else {
                                t.to_string()
                            });
                        } else {
                            pt.node.text = Some(t.to_string());
                        }
                    }
                }
                Want::Level(i) => {
                    let level = first(r).and_then(Value::as_array).and_then(|a| {
                        a.iter().find_map(|e| match e {
                            Value::DictEntry(k, v) if k.as_str() == Some("level") => {
                                v.as_str().and_then(|s| s.parse::<u8>().ok())
                            }
                            _ => None,
                        })
                    });
                    if let (Some(pt), Some(l)) = (parts[i].as_mut(), level) {
                        pt.node.level = Some(l);
                    }
                }
                Want::Cur(i) => {
                    if let (Some(pt), Some(v)) =
                        (parts[i].as_mut(), first(r).and_then(Value::as_f64))
                    {
                        pt.node.value = Some(fmt_number(v));
                        cur_vals.insert(i, v);
                    }
                }
                Want::Max(i) => {
                    if let (Some(pt), Some(max), Some(cur)) = (
                        parts[i].as_mut(),
                        first(r).and_then(Value::as_f64),
                        cur_vals.get(&i),
                    ) {
                        if pt.node.role == Role::ProgressBar && max > 0.0 {
                            pt.node.value =
                                Some(format!("{} Prozent", (cur / max * 100.0).round() as i64));
                        }
                    }
                }
            }
        }
        self.apply_labels(
            objs,
            &mut parts
                .iter_mut()
                .map(|p| p.as_mut().map(|p| &mut p.node))
                .collect::<Vec<_>>(),
        );
        parts.into_iter().map(|p| p.map(|p| p.node)).collect()
    }

    /// Beschriftungen über die Beziehung "labelled-by" holen. GTK gibt
    /// Eingabefeldern, Drehfeldern und Ausklapplisten oft keinen eigenen
    /// Namen; die Beschriftung daneben ist nur über diese Beziehung
    /// verbunden (so macht es auch Orca). Bei Ausklapplisten ist der Name
    /// meist der gewählte Eintrag: der wird zum Wert, die Beschriftung zum Namen.
    fn apply_labels(&mut self, objs: &[(String, String)], nodes: &mut [Option<&mut Node>]) {
        const LABELLED_BY: u32 = 2;
        let wanted: Vec<usize> = nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| {
                let n = n.as_ref()?;
                let field = matches!(
                    n.role,
                    Role::Edit
                        | Role::ComboBox
                        | Role::Slider
                        | Role::ProgressBar
                        | Role::List
                        | Role::Table
                        | Role::Tree
                );
                (field && (n.name.trim().is_empty() || n.role == Role::ComboBox)).then_some(i)
            })
            .collect();
        if wanted.is_empty() {
            return;
        }
        let calls = wanted
            .iter()
            .map(|&i| {
                let (b, p) = &objs[i];
                Message::method_call(b, p, ACC, "GetRelationSet", vec![])
            })
            .collect();
        let rels = self.conn.call_many(calls, CALL_TIMEOUT);
        let mut labels: Vec<(usize, (String, String))> = Vec::new();
        for (&i, r) in wanted.iter().zip(rels.iter()) {
            let Some(set) = first(r).and_then(Value::as_array) else {
                continue;
            };
            let target = set.iter().find_map(|rel| {
                let f = rel.as_struct()?;
                if f.first()?.as_u32()? != LABELLED_BY {
                    return None;
                }
                f.get(1)?.as_array()?.first().and_then(obj_ref)
            });
            if let Some(t) = target {
                labels.push((i, t));
            }
        }
        if labels.is_empty() {
            return;
        }
        let calls = labels
            .iter()
            .map(|(_, (b, p))| prop_call(b, p, ACC, "Name"))
            .collect();
        let names = self.conn.call_many(calls, CALL_TIMEOUT);
        for ((i, _), r) in labels.iter().zip(names.iter()) {
            let Some(label) = first(r)
                .and_then(Value::as_str)
                .map(|l| l.trim().trim_end_matches(':').trim().to_string())
                .filter(|l| !l.is_empty())
            else {
                continue;
            };
            let Some(node) = nodes[*i].as_mut() else {
                continue;
            };
            if node.role == Role::ComboBox && node.value.is_none() && !node.name.trim().is_empty() {
                node.value = Some(std::mem::take(&mut node.name));
            }
            if node.name.trim().is_empty() {
                node.name = label;
            }
        }
    }

    /// Wert eines Objekts neu lesen (nach einer Änderung).
    fn fetch_value(&mut self, bus: &str, path: &str) -> Option<String> {
        self.fetch_node(bus, path).ok()?.value
    }

    fn parent_of(&mut self, bus: &str, path: &str) -> Option<(String, String)> {
        let v = self.prop(bus, path, ACC, "Parent").ok()?;
        obj_ref(&v)
    }

    /// Ist (bus, path) eine Anwendungswurzel? Dann hat sie keinen Elternknoten im Baum.
    fn is_registry(&self, bus: &str, path: &str) -> bool {
        path == NULL_PATH || bus == REGISTRY || (bus == self.registry_owner && path == ROOT_PATH)
    }

    /// Schickt einen Knoten an den Kern und merkt sich seine Rolle.
    fn emit(&mut self, node: Node, parent: Option<NodeId>) {
        self.roles.insert(node.id.clone(), node.role);
        self.send(Event::NodeAdded { node, parent });
    }

    /// Lädt die Kinder eines bekannten Knotens und legt ihre Reihenfolge fest.
    /// Gibt die geladenen Kinder mit ihrer Rolle zurück.
    fn load_children(&mut self, bus: &str, path: &str) -> Vec<(String, String, Role)> {
        let parent = node_id(bus, path);
        let Ok(kids) = self.children(bus, path) else {
            return Vec::new();
        };
        let unknown: Vec<(String, String)> = kids
            .iter()
            .filter(|(b, p)| self.refresh || !self.roles.contains_key(&node_id(b, p)))
            .cloned()
            .collect();
        let mut fresh: HashMap<NodeId, Node> = self
            .fetch_nodes(&unknown)
            .into_iter()
            .flatten()
            .map(|n| (n.id.clone(), n))
            .collect();
        let mut out = Vec::with_capacity(kids.len());
        let mut ids = Vec::with_capacity(kids.len());
        for (cb, cp) in kids {
            let cid = node_id(&cb, &cp);
            let role = match fresh.remove(&cid) {
                Some(n) => {
                    let r = n.role;
                    self.emit(n, Some(parent.clone()));
                    r
                }
                None => match self.roles.get(&cid) {
                    Some(r) => r,
                    None => continue, // antwortet nicht
                },
            };
            ids.push(cid);
            out.push((cb, cp, role));
        }
        self.send(Event::ChildrenChanged {
            parent,
            children: ids,
        });
        out
    }

    /// Lädt einen ganzen Teilbaum (Webseite) in die Breite, höchstens `limit` Knoten.
    fn load_subtree(&mut self, bus: &str, path: &str, limit: usize) -> usize {
        let mut queue = std::collections::VecDeque::from([(bus.to_string(), path.to_string())]);
        let mut loaded = 0;
        while let Some((b, p)) = queue.pop_front() {
            if loaded >= limit {
                break;
            }
            for (cb, cp, role) in self.load_children(&b, &p) {
                loaded += 1;
                // In Eingabefelder, Ausklapplisten und Grafiken nicht hineinsteigen.
                if !matches!(
                    role,
                    Role::Edit | Role::ComboBox | Role::Image | Role::Slider
                ) {
                    queue.push_back((cb, cp));
                }
            }
        }
        loaded
    }

    /// Stellt sicher, dass ein Objekt samt aller Vorfahren im Baum ist.
    /// Gibt die Kette von oben nach unten zurück.
    fn ensure_with_ancestors(&mut self, bus: &str, path: &str) -> Vec<(String, String)> {
        let mut chain = vec![(bus.to_string(), path.to_string())];
        let (mut b, mut p) = (bus.to_string(), path.to_string());
        for _ in 0..64 {
            if self.roles.contains_key(&node_id(&b, &p)) && chain.len() > 1 {
                break;
            }
            match self.parent_of(&b, &p) {
                Some((pb, pp)) if !self.is_registry(&pb, &pp) => {
                    chain.push((pb.clone(), pp.clone()));
                    b = pb;
                    p = pp;
                }
                _ => break,
            }
        }
        chain.reverse();
        let mut parent: Option<NodeId> = None;
        for (i, (cb, cp)) in chain.iter().enumerate() {
            let id = node_id(cb, cp);
            let is_focus = i == chain.len() - 1;
            // Unbekannte Vorfahren neu anlegen, den Fokus selbst immer frisch lesen.
            if is_focus || !self.roles.contains_key(&id) {
                if let Ok(n) = self.fetch_node(cb, cp) {
                    self.emit(n, parent.clone());
                }
            }
            parent = Some(id);
        }
        chain
    }

    fn app_name(&mut self, bus: &str) -> String {
        if let Some(n) = self.app_names.get(bus) {
            return n.clone();
        }
        let n = self
            .prop(bus, ROOT_PATH, ACC, "Name")
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default();
        self.app_names.insert(bus.to_string(), n.clone());
        n
    }

    /// Alt+Tab-Umschalter des Fenstermanagers: Er zeigt den Namen des
    /// gewählten Fensters in einer Beschriftung, die sich bei jedem Tab ändert.
    /// `text` ist der neue Name, falls das Ereignis ihn schon mitbringt.
    fn on_switcher(&mut self, bus: &str, path: &str, text: Option<String>) {
        let text = text
            .filter(|t| !t.trim().is_empty())
            .or_else(|| self.label_text(bus, path, 80));
        let Some(text) = text else { return };
        let text = text.trim().to_string();
        if let Some((last, at)) = &self.last_switch {
            if *last == text && at.elapsed() < std::time::Duration::from_millis(400) {
                return;
            }
        }
        self.last_switch = Some((text.clone(), std::time::Instant::now()));
        self.send(Event::Announcement {
            text,
            important: true,
        });
    }

    /// Text der ersten nicht leeren Beschriftung in einem Objekt (Breitensuche).
    fn label_text(&mut self, bus: &str, path: &str, limit: usize) -> Option<String> {
        let mut queue = std::collections::VecDeque::from([(bus.to_string(), path.to_string())]);
        let mut seen = 0;
        while let Some((b, p)) = queue.pop_front() {
            seen += 1;
            if seen > limit {
                break;
            }
            let role = self
                .call(&b, &p, ACC, "GetRoleName", vec![])
                .ok()
                .and_then(|r| r.first().and_then(Value::as_str).map(String::from));
            if role.as_deref() == Some("label") {
                if let Some(n) = self
                    .prop(&b, &p, ACC, "Name")
                    .ok()
                    .and_then(|v| v.as_str().map(String::from))
                    .filter(|n| !n.trim().is_empty())
                {
                    return Some(n);
                }
            }
            queue.extend(self.children(&b, &p).unwrap_or_default());
        }
        None
    }

    /// Ein Fenster wurde aktiviert (Alt+Tab, Klick, neues Fenster). Viele
    /// Programme melden dabei keinen neuen Fokus, also sucht Janus selbst das
    /// fokussierte Objekt im Fenster. Findet es keins, gilt das Fenster selbst.
    fn on_window_activate(&mut self, bus: &str, path: &str) {
        if self.wake_chromium(bus, path) {
            std::thread::sleep(Duration::from_millis(500));
        }
        let target = self
            .find_focused(bus, path, 600)
            .unwrap_or_else(|| (bus.to_string(), path.to_string()));
        self.on_focus(&target.0, &target.1);
    }

    /// Breitensuche nach dem Nachfahren mit Zustand "fokussiert". Zustände
    /// werden pro Ebene gebündelt abgefragt.
    fn find_focused(&mut self, bus: &str, path: &str, limit: usize) -> Option<(String, String)> {
        let mut level = vec![(bus.to_string(), path.to_string())];
        let mut seen = 0usize;
        for _depth in 0..40 {
            let mut next = Vec::new();
            for (b, p) in &level {
                if seen >= limit {
                    break;
                }
                let kids = self.children(b, p).unwrap_or_default();
                seen += kids.len();
                next.extend(kids);
            }
            if next.is_empty() {
                return None;
            }
            let calls = next
                .iter()
                .map(|(b, p)| Message::method_call(b, p, ACC, "GetState", vec![]))
                .collect();
            let states = self.conn.call_many(calls, CALL_TIMEOUT);
            let mut descend = Vec::new();
            for (obj, r) in next.into_iter().zip(states.iter()) {
                let lo = first(r)
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .and_then(Value::as_u32)
                    .unwrap_or(0) as u64;
                if has(lo, st::FOCUSED) {
                    return Some(obj);
                }
                // Nur sichtbare Teile durchsuchen.
                if has(lo, st::SHOWING) || lo == 0 {
                    descend.push(obj);
                }
            }
            if seen >= limit {
                return None;
            }
            level = descend;
        }
        None
    }

    /// Fokus ist auf (bus, path) gewandert.
    fn on_focus(&mut self, bus: &str, path: &str) {
        if self.wake_chromium(bus, path) {
            std::thread::sleep(Duration::from_millis(300));
        }
        let id = node_id(bus, path);
        if let Some((last, at)) = &self.last_focus {
            if *last == id && at.elapsed() < std::time::Duration::from_millis(700) {
                return;
            }
        }
        self.last_focus = Some((id, std::time::Instant::now()));
        let chain = self.ensure_with_ancestors(bus, path);
        // Geschwister des Fokus und der Vorfahren für die Objektnavigation.
        for (cb, cp) in chain.iter().rev().skip(1).take(3) {
            let (cb, cp) = (cb.clone(), cp.clone());
            self.load_children(&cb, &cp);
        }
        self.load_children(bus, path);
        let id = node_id(bus, path);
        let role = self.roles.get(&id);
        self.send(Event::FocusChanged(id));
        if matches!(role, Some(Role::Edit | Role::Terminal | Role::Text)) {
            self.send_line_at_caret(bus, path);
        }
    }

    /// Erster Durchlauf: alle Anwendungen mit ihren Fenstern.
    fn initial_crawl(&mut self) -> usize {
        let apps = self.children(REGISTRY, ROOT_PATH).unwrap_or_default();
        let mut count = 0;
        for (ab, ap) in apps {
            let Ok(app) = self.fetch_node(&ab, &ap) else {
                continue; // hängende oder beendete Anwendung überspringen
            };
            self.emit(app, None);
            count += 1;
            // Schon laufende Chromium-Programme gleich wecken.
            self.wake_chromium(&ab, &ap);
            self.load_children(&ab, &ap);
        }
        count
    }

    fn on_signal(&mut self, m: Message) {
        let (Some(iface), Some(member)) = (m.interface.as_deref(), m.member.as_deref()) else {
            return;
        };
        if iface == "org.freedesktop.DBus" && member == "NameOwnerChanged" {
            // Anwendung beendet: (name, alter Besitzer, neuer Besitzer)
            if let [_, Value::Str(old), Value::Str(new)] = m.body.as_slice() {
                if new.is_empty() && old.starts_with(':') {
                    let app = node_id(old, ROOT_PATH);
                    if self.roles.remove(&app).is_some() {
                        self.roles.retain(|k, _| {
                            !k.0.starts_with(old.as_str())
                                || k.0.as_bytes().get(old.len()) != Some(&b'/')
                        });
                        self.send(Event::NodeRemoved(app));
                    }
                }
            }
            return;
        }
        let (Some(bus), Some(path)) = (m.sender.clone(), m.path.clone()) else {
            return;
        };
        let kind = m
            .body
            .first()
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let d1 = m.body.get(1).and_then(Value::as_i32).unwrap_or(0);
        let any = m.body.get(3).map(|v| v.unwrap_variant().clone());
        let id = node_id(&bus, &path);
        let known = self.roles.contains_key(&id);

        // Fenstermanager (MATE): nur den Alt+Tab-Umschalter vorlesen, sein
        // namenloses Fenster sonst nicht wie ein Programm behandeln.
        let wm_event = matches!(
            (iface, member),
            ("org.a11y.atspi.Event.Window", _)
                | ("org.a11y.atspi.Event.Object", "PropertyChange")
                | ("org.a11y.atspi.Event.Object", "TextChanged")
                | ("org.a11y.atspi.Event.Object", "StateChanged")
                | ("org.a11y.atspi.Event.Focus", _)
        );
        if wm_event && is_window_manager(&self.app_name(&bus)) {
            let text = match (member, kind.as_str()) {
                ("PropertyChange", "accessible-name") => {
                    any.as_ref().and_then(Value::as_str).map(String::from)
                }
                ("PropertyChange", _) => return,
                ("TextChanged", k) if k.starts_with("insert") => None,
                ("TextChanged", _) => return,
                ("StateChanged", "showing") if d1 == 1 => None,
                ("StateChanged", _) => return,
                _ => None,
            };
            if member == "Deactivate" || member == "Destroy" || member == "Minimize" {
                return;
            }
            self.on_switcher(&bus, &path, text);
            return;
        }

        match (iface, member) {
            ("org.a11y.atspi.Event.Focus", "Focus") => self.on_focus(&bus, &path),
            ("org.a11y.atspi.Event.Window", "Activate") => self.on_window_activate(&bus, &path),
            ("org.a11y.atspi.Event.Object", "StateChanged") => {
                let state = match kind.as_str() {
                    "focused" if d1 == 1 => return self.on_focus(&bus, &path),
                    // Auswahl in Listen, Bäumen, Tabellen, Dateiansichten, Registern
                    "selected" if d1 == 1 => {
                        self.ensure_with_ancestors(&bus, &path);
                        if self.roles.get(&id) == Some(Role::Cell) {
                            if let Some((table, row, first, text)) = self.table_row(&bus, &path) {
                                // Dieselbe Zeile gerade schon angesagt (weitere Spalten)?
                                let same = self.last_row.as_ref().is_some_and(|(t, r, at)| {
                                    *t == table
                                        && *r == row
                                        && at.elapsed() < std::time::Duration::from_millis(700)
                                });
                                self.last_row = Some((table, row, std::time::Instant::now()));
                                if !same {
                                    if !self.roles.contains_key(&first) {
                                        let (fb, fp) = split_id(&first)
                                            .map(|(b, p)| (b.to_string(), p.to_string()))
                                            .unwrap_or_default();
                                        self.ensure_with_ancestors(&fb, &fp);
                                    }
                                    self.send(Event::RowSelected { id: first, text });
                                }
                                return;
                            }
                        }
                        self.send(Event::Selected(id));
                        return;
                    }
                    "checked" => Some((StateSet::CHECKED, d1 == 1)),
                    "pressed" if self.roles.get(&id) == Some(Role::CheckBox) => {
                        Some((StateSet::CHECKED, d1 == 1))
                    }
                    "expanded" => Some((StateSet::EXPANDED, d1 == 1)),
                    // Nicht aus einem einzelnen Ereignis schließen (GTK meldet
                    // enabled und sensitive getrennt): den ganzen Zustand
                    // neu lesen und genauso wie beim Laden auswerten.
                    "enabled" | "sensitive" => {
                        let role = self.roles.get(&id).unwrap_or(Role::Unknown);
                        self.state_bits(&bus, &path).map(|bits| {
                            (
                                StateSet::DISABLED,
                                map_states(bits, role).contains(StateSet::DISABLED),
                            )
                        })
                    }
                    _ => None,
                };
                if let (Some((state, enabled)), true) = (state, known) {
                    self.send(Event::StateChanged { id, state, enabled });
                }
            }
            ("org.a11y.atspi.Event.Object", "PropertyChange") if known => match kind.as_str() {
                "accessible-name" => {
                    if let Some(name) = any.as_ref().and_then(Value::as_str) {
                        if self.roles.get(&id) == Some(Role::ComboBox) {
                            // Bei GTK-Ausklapplisten ist der Name der gewählte
                            // Eintrag; der Name bleibt die Beschriftung.
                            self.send(Event::ValueChanged {
                                id,
                                value: name.to_string(),
                            });
                        } else {
                            self.send(Event::NameChanged {
                                id,
                                name: name.to_string(),
                            });
                        }
                    }
                }
                "accessible-value" => {
                    if let Some(v) = self.fetch_value(&bus, &path) {
                        self.send(Event::ValueChanged { id, value: v });
                    }
                }
                _ => {}
            },
            ("org.a11y.atspi.Event.Object", "ChildrenChanged") => {
                let child = any.as_ref().and_then(obj_ref);
                // Anwendungen kommen und gehen über die Registry-Wurzel.
                if self.is_registry(&bus, &path) || path == ROOT_PATH && bus == self.registry_owner
                {
                    if kind.starts_with("add") {
                        if let Some((cb, cp)) = child {
                            if let Ok(app) = self.fetch_node(&cb, &cp) {
                                self.emit(app, None);
                                self.load_children(&cb, &cp);
                            }
                        }
                    }
                    return;
                }
                if !known {
                    return;
                }
                if kind.starts_with("add") {
                    if let Some((cb, cp)) = child {
                        if let Ok(n) = self.fetch_node(&cb, &cp) {
                            self.emit(n, Some(id));
                            self.load_children(&bus, &path);
                            // Neu eingefügter Inhalt (z. B. nachgeladener Teil einer
                            // Webseite) bringt oft eigene Kinder mit.
                            self.load_subtree(&cb, &cp, 500);
                        }
                    }
                } else if kind.starts_with("remove") {
                    if let Some((cb, cp)) = child {
                        let cid = node_id(&cb, &cp);
                        if self.roles.remove(&cid).is_some() {
                            self.send(Event::NodeRemoved(cid));
                        }
                    }
                }
            }
            // Listen, Bäume und Tabellen in GTK: Der Fokus bleibt beim Behälter,
            // das "aktive Kind" wechselt (Pfeiltasten in Caja, PCManFM …).
            ("org.a11y.atspi.Event.Object", "ActiveDescendantChanged") => {
                if let Some((cb, cp)) = any.as_ref().and_then(obj_ref) {
                    if cp != NULL_PATH {
                        self.on_focus(&cb, &cp);
                    }
                }
            }
            ("org.a11y.atspi.Event.Object", "TextCaretMoved") if known => {
                self.on_caret(&bus, &path, d1);
            }
            ("org.a11y.atspi.Event.Object", "TextChanged") if known => {
                let role = self.roles.get(&id).unwrap_or(Role::Unknown);
                // Tastaturecho: kurze Einfügungen und Löschungen ansagen.
                if role != Role::Terminal {
                    if let Some(t) = any.as_ref().and_then(Value::as_str) {
                        let n = t.chars().count();
                        if (1..=3).contains(&n)
                            && (kind.starts_with("insert") || kind.starts_with("delete"))
                        {
                            self.suppress_caret = Some(id.clone());
                            self.send(Event::Echo {
                                id: id.clone(),
                                text: t.to_string(),
                            });
                        }
                    }
                }
                if role == Role::Terminal && kind.starts_with("insert") {
                    if let Some(t) = any.as_ref().and_then(Value::as_str) {
                        self.send(Event::TextInserted {
                            id,
                            text: t.to_string(),
                        });
                    }
                    self.send_line_at_caret(&bus, &path);
                } else if role == Role::Edit {
                    if let Some(v) = self.fetch_value(&bus, &path) {
                        self.send(Event::ValueChanged { id, value: v });
                    }
                    // Löschen mit Entf bewegt den Cursor nicht: Zeile trotzdem nachführen.
                    self.send_line_at_caret(&bus, &path);
                } else if wants_text(role) {
                    // Text in einer Webseite hat sich geändert: Knoten neu lesen.
                    if let Ok(n) = self.fetch_node(&bus, &path) {
                        self.send(Event::NodeUpdated(n));
                    }
                }
            }
            ("org.a11y.atspi.Event.Object", "Announcement") => {
                if let Some(t) = any.as_ref().and_then(Value::as_str) {
                    self.send(Event::Announcement {
                        text: t.to_string(),
                        important: d1 == 1, // 1 = assertive
                    });
                }
            }
            _ => {}
        }
    }
}

/// Liest eine AT-SPI-Objektreferenz `(so)`.
fn obj_ref(v: &Value) -> Option<(String, String)> {
    let f = v.unwrap_variant().as_struct()?;
    Some((
        f.first()?.as_str()?.to_string(),
        f.get(1)?.as_str()?.to_string(),
    ))
}

/// Ermittelt die Adresse des Accessibility-Busses.
pub fn a11y_bus_address() -> Result<String, Error> {
    if let Ok(a) = std::env::var("AT_SPI_BUS_ADDRESS") {
        return Ok(a);
    }
    let mut session = Connection::session()?;
    // Barrierefreiheit der Anwendungen einschalten. Bewusst NUR `IsEnabled`:
    // `ScreenReaderEnabled` ist an die Desktop-Einstellung "Screenreader
    // eingeschaltet" gekoppelt (gsettings screen-reader-enabled), und dann
    // startet Cinnamon bzw. GNOME Orca mit.
    let _ = session.set_property(
        "org.a11y.Bus",
        "/org/a11y/bus",
        "org.a11y.Status",
        "IsEnabled",
        Value::Bool(true),
    );
    if session
        .get_property(
            "org.a11y.Bus",
            "/org/a11y/bus",
            "org.a11y.Status",
            "ScreenReaderEnabled",
        )
        .ok()
        .and_then(|v| v.as_bool())
        == Some(true)
    {
        eprintln!(
            "Hinweis: Der Desktop-Screenreader (Orca) ist eingeschaltet und startet mit. \
             Abschalten: gsettings set org.gnome.desktop.a11y.applications screen-reader-enabled false"
        );
    }
    let body = session
        .call(
            "org.a11y.Bus",
            "/org/a11y/bus",
            "org.a11y.Bus",
            "GetAddress",
            vec![],
        )
        .map_err(|e| {
            janus_core::trf!(
                "Accessibility-Bus nicht gefunden ({e}). Ist at-spi2-core installiert?",
                "Accessibility bus not found ({e}). Is at-spi2-core installed?"
            )
        })?;
    body.first()
        .and_then(Value::as_str)
        .map(String::from)
        .ok_or_else(|| "GetAddress ohne Adresse".into())
}

fn register_events(conn: &mut Connection) {
    for rule in [
        "type='signal',interface='org.a11y.atspi.Event.Object'",
        "type='signal',interface='org.a11y.atspi.Event.Focus'",
        "type='signal',interface='org.a11y.atspi.Event.Window'",
        "type='signal',interface='org.freedesktop.DBus',member='NameOwnerChanged'",
    ] {
        let _ = conn.add_match(rule);
    }
    // Der Registry sagen, welche Ereignisse uns interessieren. Neuere
    // at-spi2-core-Versionen erwarten mehr Argumente, ältere nur den Namen.
    for ev in [
        "object:state-changed",
        "object:property-change",
        "object:children-changed",
        "object:text-changed",
        "object:announcement",
        "focus:",
        "window:",
    ] {
        let attempts = [
            vec![
                Value::str(ev),
                Value::Array("s".into(), vec![]),
                Value::str(""),
            ],
            vec![Value::str(ev), Value::Array("s".into(), vec![])],
            vec![Value::str(ev)],
        ];
        for body in attempts {
            if conn
                .call(
                    REGISTRY,
                    "/org/a11y/atspi/registry",
                    REGISTRY,
                    "RegisterEvent",
                    body,
                )
                .is_ok()
            {
                break;
            }
        }
    }
}

// ───────────────────────── Backend ─────────────────────────

#[derive(Default)]
pub struct AtspiBackend {
    address: Arc<Mutex<Option<String>>>,
    action_conn: Option<Connection>,
    tx: Option<Sender<Input>>,
    roles: Known,
    registry_owner: String,
}

impl AtspiBackend {
    pub fn new() -> Self {
        Self::default()
    }

    fn address(&self) -> Result<String, BoxError> {
        self.address
            .lock()
            .map_err(|_| "Sperre vergiftet")?
            .clone()
            .ok_or_else(|| {
                janus_core::i18n::tr(
                    "AT-SPI ist noch nicht verbunden",
                    "AT-SPI is not connected yet",
                )
                .into()
            })
    }

    fn action_conn(&mut self) -> Result<&mut Connection, BoxError> {
        if self.action_conn.is_none() {
            let addr = self.address()?;
            self.action_conn = Some(Connection::open(&addr)?);
        }
        Ok(self.action_conn.as_mut().expect("eben gesetzt"))
    }

    /// Lädt eine ganze Webseite in einem eigenen Thread mit eigener Verbindung,
    /// damit Janus währenddessen weiter reagiert.
    /// Nur die Kinder eines Objekts laden (Objektnavigation), eigener Thread.
    /// Aktivieren wie mit der Eingabetaste – nie über die Maus: Hat das
    /// Objekt Aktionen, nimmt Janus die passendste ("activate", "click",
    /// "press", "jump", "open", "toggle", sonst die erste). Hat es keine
    /// (Listeneinträge, Tabellenzellen, Register in manchen Programmen),
    /// bekommt es den Fokus und Janus drückt die Eingabetaste dafür.
    fn activate(&mut self, id: &NodeId) -> Result<(), BoxError> {
        const PREFERRED: [&str; 6] = ["activate", "click", "press", "jump", "open", "toggle"];
        let (bus, path) = split_id(id).ok_or(janus_core::i18n::tr(
            "ungültige Objekt-ID",
            "invalid object ID",
        ))?;
        let (bus, path) = (bus.to_string(), path.to_string());
        let tx = self.tx.clone();
        let conn = self.action_conn()?;
        let short = Duration::from_millis(400);
        let n = conn
            .call_timeout(
                &bus,
                &path,
                "org.freedesktop.DBus.Properties",
                "Get",
                vec![Value::str("org.a11y.atspi.Action"), Value::str("NActions")],
                short,
            )
            .ok()
            .and_then(|r| r.first().map(|v| v.unwrap_variant().as_i32().unwrap_or(0)))
            .unwrap_or(0);
        if n > 0 {
            let mut index = 0;
            'find: for want in PREFERRED {
                for i in 0..n.min(16) {
                    let name = conn
                        .call_timeout(
                            &bus,
                            &path,
                            "org.a11y.atspi.Action",
                            "GetName",
                            vec![Value::I32(i)],
                            short,
                        )
                        .ok()
                        .and_then(|r| r.first().and_then(Value::as_str).map(str::to_lowercase));
                    if name.as_deref() == Some(want) {
                        index = i;
                        break 'find;
                    }
                }
            }
            return match conn.call_timeout(
                &bus,
                &path,
                "org.a11y.atspi.Action",
                "DoAction",
                vec![Value::I32(index)],
                Duration::from_millis(800),
            ) {
                Ok(_) => Ok(()),
                // Manche Programme antworten erst, wenn ein Dialog wieder zu ist.
                Err(e) if e.to_string().starts_with("Zeitlimit") => Ok(()),
                Err(e) => Err(e),
            };
        }
        // Keine Aktion: Fokus hin und Eingabetaste.
        let _ = conn.call_timeout(
            &bus,
            &path,
            "org.a11y.atspi.Component",
            "GrabFocus",
            vec![],
            short,
        );
        if let Some(tx) = tx {
            let _ = tx.send(Input::Event(Event::PressEnter(id.clone())));
        }
        Ok(())
    }

    /// Fokus setzen (Lesemodus: Fokus folgt dem Lesecursor, Eingabefelder).
    /// Nimmt ein Element den Fokus nicht an (manche Symbol- und
    /// Listenansichten), wird es über die Auswahl seiner Liste gewählt –
    /// dann wirken Entf, Kontextmenü und Kopieren trotzdem auf diese Datei.
    fn focus(&mut self, id: &NodeId) -> Result<(), BoxError> {
        let (bus, path) = split_id(id).ok_or(janus_core::i18n::tr(
            "ungültige Objekt-ID",
            "invalid object ID",
        ))?;
        let (bus, path) = (bus.to_string(), path.to_string());
        let wait = Duration::from_millis(800);
        let conn = self.action_conn()?;
        match conn.call_timeout(
            &bus,
            &path,
            "org.a11y.atspi.Component",
            "GrabFocus",
            vec![],
            wait,
        ) {
            Ok(v) if v.first().and_then(|x| x.as_bool()) != Some(false) => return Ok(()),
            Err(e) if e.to_string().starts_with("Zeitlimit") => return Ok(()),
            _ => {}
        }
        let index = conn
            .call_timeout(&bus, &path, ACC, "GetIndexInParent", vec![], wait)?
            .first()
            .and_then(|v| v.as_i32())
            .ok_or("GetIndexInParent")?;
        let parent = conn.call_timeout(
            &bus,
            &path,
            "org.freedesktop.DBus.Properties",
            "Get",
            vec![Value::str(ACC), Value::str("Parent")],
            wait,
        )?;
        let (pb, pp) = parent
            .first()
            .and_then(|v| obj_ref(v.unwrap_variant()))
            .ok_or(janus_core::i18n::tr(
                "kein Elternobjekt",
                "no parent object",
            ))?;
        conn.call_timeout(
            &pb,
            &pp,
            "org.a11y.atspi.Selection",
            "SelectChild",
            vec![Value::I32(index)],
            wait,
        )?;
        Ok(())
    }

    /// Bildschirmrechteck für den Fokusrahmen (Koordinaten: Bildschirm).
    fn get_extents(&mut self, id: &NodeId) -> Result<(), BoxError> {
        const COORD_SCREEN: u32 = 0;
        let (bus, path) = split_id(id).ok_or(janus_core::i18n::tr(
            "ungültige Objekt-ID",
            "invalid object ID",
        ))?;
        let (bus, path) = (bus.to_string(), path.to_string());
        let tx = self.tx.clone().ok_or(janus_core::i18n::tr(
            "AT-SPI ist noch nicht gestartet",
            "AT-SPI is not started yet",
        ))?;
        let conn = self.action_conn()?;
        let r = conn.call_timeout(
            &bus,
            &path,
            "org.a11y.atspi.Component",
            "GetExtents",
            vec![Value::U32(COORD_SCREEN)],
            Duration::from_millis(300),
        )?;
        let f = r
            .first()
            .and_then(Value::as_struct)
            .ok_or("GetExtents: unerwartete Antwort")?;
        let n = |i: usize| f.get(i).and_then(Value::as_i32).unwrap_or(0);
        let rect = janus_core::Rect {
            x: n(0),
            y: n(1),
            w: n(2),
            h: n(3),
        };
        let _ = tx.send(Input::Event(Event::Extents {
            id: id.clone(),
            rect,
        }));
        Ok(())
    }

    fn load_children_async(&mut self, id: &NodeId) -> Result<(), BoxError> {
        let (bus, path) = split_id(id).ok_or(janus_core::i18n::tr(
            "ungültige Objekt-ID",
            "invalid object ID",
        ))?;
        let (bus, path) = (bus.to_string(), path.to_string());
        let addr = self.address()?;
        let tx = self.tx.clone().ok_or(janus_core::i18n::tr(
            "AT-SPI ist noch nicht gestartet",
            "AT-SPI is not started yet",
        ))?;
        let (roles, registry_owner) = (self.roles.clone(), self.registry_owner.clone());
        let id = id.clone();
        std::thread::Builder::new()
            .name("atspi-kinder".into())
            .spawn(move || {
                let Ok(conn) = Connection::open(&addr) else {
                    return;
                };
                let mut r = Reader::new(conn, tx, roles, registry_owner);
                // Antwortet das Programm nicht, kommt nichts zurück; beim nächsten
                // Tastendruck navigiert Janus dann mit dem, was es schon kennt.
                let _ = id;
                r.load_children(&bus, &path);
            })?;
        Ok(())
    }

    fn load_subtree_async(&mut self, id: &NodeId, refresh: bool) -> Result<(), BoxError> {
        let (bus, path) = split_id(id).ok_or(janus_core::i18n::tr(
            "ungültige Objekt-ID",
            "invalid object ID",
        ))?;
        let (bus, path) = (bus.to_string(), path.to_string());
        let addr = self.address()?;
        let tx = self.tx.clone().ok_or(janus_core::i18n::tr(
            "AT-SPI ist noch nicht gestartet",
            "AT-SPI is not started yet",
        ))?;
        let roles = self.roles.clone();
        let registry_owner = self.registry_owner.clone();
        let id = id.clone();
        std::thread::Builder::new()
            .name("atspi-seite".into())
            .spawn(move || {
                let conn = match Connection::open(&addr) {
                    Ok(c) => c,
                    Err(e) => {
                        let _ = tx.send(Input::BackendError(format!(
                            "{}: {e}",
                            tr("Seite laden", "Loading page")
                        )));
                        return;
                    }
                };
                let mut r = Reader::new(conn, tx, roles, registry_owner);
                r.refresh = refresh;
                if refresh {
                    // Auch das Wurzelobjekt selbst frisch lesen.
                    if let Ok(n) = r.fetch_node(&bus, &path) {
                        r.send(Event::NodeUpdated(n));
                    }
                }
                r.load_subtree(&bus, &path, MAX_DOCUMENT_NODES);
                r.send(Event::SubtreeLoaded(id));
            })?;
        Ok(())
    }
}

impl AccessibilityBackend for AtspiBackend {
    fn name(&self) -> &str {
        "AT-SPI"
    }

    fn start(&mut self, tx: Sender<Input>) -> Result<(), BoxError> {
        let addr = a11y_bus_address()?;
        let mut conn = Connection::open(&addr)?;
        *self.address.lock().map_err(|_| "Sperre vergiftet")? = Some(addr);
        register_events(&mut conn);
        self.registry_owner = conn
            .call(
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "GetNameOwner",
                vec![Value::str(REGISTRY)],
            )
            .ok()
            .and_then(|b| b.first().and_then(Value::as_str).map(String::from))
            .unwrap_or_default();
        self.tx = Some(tx.clone());
        let roles = self.roles.clone();
        let registry_owner = self.registry_owner.clone();

        std::thread::Builder::new()
            .name("atspi".into())
            .spawn(move || {
                let mut r = Reader::new(conn, tx, roles, registry_owner);
                let n = r.initial_crawl();
                r.send(Event::Announcement {
                    text: match n {
                        1 => tr(
                            "Janus bereit, eine Anwendung gefunden",
                            "Janus ready, one application found",
                        )
                        .to_string(),
                        n => match janus_core::i18n::language() {
                            janus_core::i18n::Lang::De => {
                                format!("Janus bereit, {n} Anwendungen gefunden")
                            }
                            janus_core::i18n::Lang::En => {
                                format!("Janus ready, {n} applications found")
                            }
                        },
                    },
                    important: false,
                });
                loop {
                    match r.conn.next_message(None) {
                        Ok(Some(m)) => {
                            if m.kind == Some(crate::dbus::MsgType::Signal) {
                                r.on_signal(m);
                            }
                        }
                        Ok(None) => {}
                        Err(e) => {
                            let _ = r.tx.send(Input::BackendError(format!("AT-SPI: {e}")));
                            break;
                        }
                    }
                }
            })?;
        Ok(())
    }

    fn perform(&mut self, action: &Action) -> Result<(), BoxError> {
        let (id, iface, member, body) = match action {
            Action::Activate(id) => return self.activate(id),
            Action::Focus(id) => return self.focus(id),
            Action::LoadSubtree(id) => return self.load_subtree_async(id, false),
            Action::ReloadSubtree(id) => return self.load_subtree_async(id, true),
            Action::LoadChildren(id) => return self.load_children_async(id),
            Action::GetExtents(id) => return self.get_extents(id),
            Action::SetCaret(id, offset) => (
                id,
                "org.a11y.atspi.Text",
                "SetCaretOffset",
                vec![Value::I32((*offset).min(i32::MAX as usize) as i32)],
            ),
            Action::TypeText(text) => {
                // Wie getippt: der Registry-Dienst erzeugt die Tasten (XTest),
                // passend zur eingestellten Tastaturbelegung.
                const KEY_STRING: u32 = 4;
                let conn = self.action_conn()?;
                conn.call_timeout(
                    "org.a11y.atspi.Registry",
                    "/org/a11y/atspi/registry/deviceeventcontroller",
                    "org.a11y.atspi.DeviceEventController",
                    "GenerateKeyboardEvent",
                    vec![
                        Value::I32(0),
                        Value::Str(text.clone()),
                        Value::U32(KEY_STRING),
                    ],
                    Duration::from_millis(800),
                )?;
                return Ok(());
            }
        };
        let (bus, path) = split_id(id).ok_or(janus_core::i18n::tr(
            "ungültige Objekt-ID",
            "invalid object ID",
        ))?;
        let (bus, path) = (bus.to_string(), path.to_string());
        let conn = self.action_conn()?;
        // Manche Anwendungen antworten erst, wenn ein geöffneter Dialog wieder
        // zu ist. Ein Zeitlimit ist deshalb hier kein Fehler.
        match conn.call_timeout(&bus, &path, iface, member, body, Duration::from_millis(800)) {
            Ok(_) => Ok(()),
            Err(e) if e.to_string().starts_with("Zeitlimit") => Ok(()),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        let id = node_id(":1.42", "/org/a11y/atspi/accessible/7");
        assert_eq!(
            split_id(&id),
            Some((":1.42", "/org/a11y/atspi/accessible/7"))
        );
    }

    #[test]
    fn states() {
        let bits = (1 << st::CHECKED) | (1 << st::ENABLED) | (1 << st::FOCUSABLE);
        let s = map_states(bits, Role::CheckBox);
        assert!(s.contains(StateSet::CHECKED));
        assert!(!s.contains(StateSet::DISABLED));
        let s = map_states(1 << st::FOCUSABLE, Role::Button);
        assert!(s.contains(StateSet::DISABLED));
        let s = map_states(1 << st::EXPANDABLE, Role::TreeItem);
        assert!(s.contains(StateSet::COLLAPSED));
    }

    #[test]
    fn desktop_icons_are_not_unavailable() {
        // Caja-Schreibtischsymbol: ausgewählt und mit Fokus, aber ohne
        // ENABLED/SENSITIVE.
        let icon = (1 << st::SELECTABLE) | (1 << st::SELECTED) | (1 << st::FOCUSABLE);
        assert!(!map_states(icon, Role::ListItem).contains(StateSet::DISABLED));
        let focused = (1 << st::FOCUSABLE) | (1 << st::FOCUSED);
        assert!(!map_states(focused, Role::Button).contains(StateSet::DISABLED));
        // Ausgegrauter Menüpunkt: ausgewählt, ohne Fokus – bleibt „nicht verfügbar“.
        let grey = (1 << st::SELECTABLE) | (1 << st::SELECTED);
        assert!(map_states(grey, Role::MenuItem).contains(StateSet::DISABLED));
    }
}

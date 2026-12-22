//! Die Wine-Brücke: läuft *in* Wine und macht Windows-Programme für Janus
//! unter Linux lesbar.
//!
//! Aufbau:
//! * [`WinApi`] – die wenigen Windows-Funktionen, die gebraucht werden. Die
//!   echte Umsetzung steht in `win32.rs` (nur unter Windows/Wine), eine
//!   nachgebaute in [`fake`] für Tests unter Linux.
//! * [`Bridge`] – die eigentliche Logik: Baum der Steuerelemente bauen, Fokus
//!   und Zustände verfolgen, Befehle ausführen. Sie kennt keine Windows-Typen
//!   außer Fensterhandles und lässt sich deshalb vollständig unter Linux testen.
//! * [`run`] – Verbindung zu Janus halten und alle 100 ms nachsehen.
//!
//! Gelesen werden die Standard-Steuerelemente von Windows, die Wine selbst
//! zeichnet: Schalter, Kontroll- und Auswahlfelder, Eingabefelder,
//! Ausklapplisten, Listen, Schieberegler, Fortschrittsanzeigen, Beschriftungen,
//! Fenster und Dialoge. Das deckt viele klassische Windows-Programme ab.
//! Programme mit eigenen Steuerelementen (Delphi-, Qt-, Electron-Programme)
//! brauchen später MSAA/UI Automation.

pub mod fake;
#[cfg(any(windows, feature = "win32-pruefen"))]
pub mod win32;

use janus_core::bridge::{BridgeCmd, BridgeMsg};
use janus_core::{Node, Role, StateSet};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::mpsc;
use std::time::Duration;

/// Fensterhandle (unter Windows ein Zeiger, hier als Zahl).
pub type Hwnd = isize;

/// Die Windows-Funktionen, die die Brücke braucht.
pub trait WinApi {
    /// Fenster im Vordergrund (`GetForegroundWindow`).
    fn foreground(&self) -> Option<Hwnd>;
    /// Steuerelement mit Tastaturfokus im Thread dieses Fensters (`GetGUIThreadInfo`).
    fn focus(&self, top: Hwnd) -> Option<Hwnd>;
    fn first_child(&self, h: Hwnd) -> Option<Hwnd>;
    fn next_sibling(&self, h: Hwnd) -> Option<Hwnd>;
    fn class(&self, h: Hwnd) -> String;
    fn style(&self, h: Hwnd) -> u32;
    /// Text über `WM_GETTEXT` (geht auch bei fremden Prozessen).
    fn text(&self, h: Hwnd) -> String;
    fn visible(&self, h: Hwnd) -> bool;
    fn pid(&self, h: Hwnd) -> u32;
    /// Name der Programmdatei, z. B. `notepad.exe`.
    fn process_name(&self, pid: u32) -> String;
    /// `BM_GETCHECK`: 0 aus, 1 an, 2 unbestimmt.
    fn button_check(&self, h: Hwnd) -> u32;
    fn list_count(&self, h: Hwnd) -> usize;
    fn list_cursel(&self, h: Hwnd) -> Option<usize>;
    fn list_text(&self, h: Hwnd, i: usize) -> String;
    /// Position, Minimum, Maximum von Schiebereglern und Fortschrittsanzeigen.
    fn range(&self, h: Hwnd, progress: bool) -> Option<(i32, i32, i32)>;
    /// Schalter drücken (`BM_CLICK`).
    fn click(&self, h: Hwnd);
    fn set_focus(&self, h: Hwnd);
    fn list_select(&self, h: Hwnd, i: usize);
}

// Fensterstile
pub const WS_TABSTOP: u32 = 0x0001_0000;
pub const WS_DISABLED: u32 = 0x0800_0000;
pub const ES_MULTILINE: u32 = 0x0004;
pub const ES_PASSWORD: u32 = 0x0020;
pub const ES_READONLY: u32 = 0x0800;

/// Art eines Steuerelements, aus Fensterklasse und Stil.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    PushButton,
    CheckBox,
    Radio,
    GroupBox,
    Edit,
    Static,
    Combo,
    List,
    ListView,
    TreeView,
    Slider,
    Progress,
    Tab,
    Toolbar,
    StatusBar,
    Dialog,
    Other,
}

pub fn kind(class: &str, style: u32) -> Kind {
    match class.to_ascii_lowercase().as_str() {
        "button" => match style & 0x0F {
            2 | 3 | 5 | 6 => Kind::CheckBox,
            4 | 9 => Kind::Radio,
            7 => Kind::GroupBox,
            _ => Kind::PushButton,
        },
        "edit" | "richedit20w" | "richedit20a" | "richedit50w" | "richedit" => Kind::Edit,
        "static" => Kind::Static,
        "combobox" | "comboboxex32" => Kind::Combo,
        "listbox" | "combolbox" => Kind::List,
        "syslistview32" => Kind::ListView,
        "systreeview32" => Kind::TreeView,
        "msctls_trackbar32" => Kind::Slider,
        "msctls_progress32" => Kind::Progress,
        "systabcontrol32" => Kind::Tab,
        "toolbarwindow32" | "rebarwindow32" => Kind::Toolbar,
        "msctls_statusbar32" => Kind::StatusBar,
        "#32770" => Kind::Dialog,
        _ => Kind::Other,
    }
}

/// `&Speichern` → `Speichern`, `A && B` → `A & B`.
pub fn strip_accel(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '&' {
            if it.peek() == Some(&'&') {
                out.push('&');
                it.next();
            }
        } else {
            out.push(c);
        }
    }
    out.trim_end_matches(':').trim().to_string()
}

pub fn hwnd_id(h: Hwnd) -> String {
    format!("h{:x}", h as usize)
}

/// `h1a2b` → (Handle, None), `h1a2b.3` → (Handle, Some(3)) für Listeneinträge.
pub fn parse_id(id: &str) -> Option<(Hwnd, Option<usize>)> {
    let rest = id.strip_prefix('h')?;
    let (h, item) = match rest.split_once('.') {
        Some((h, i)) => (h, Some(i.parse().ok()?)),
        None => (rest, None),
    };
    Some((usize::from_str_radix(h, 16).ok()? as Hwnd, item))
}

const MAX_NODES: usize = 3000;
const MAX_LIST_ITEMS: usize = 500;

/// Die Brückenlogik.
pub struct Bridge<A: WinApi> {
    pub api: A,
    top: Option<Hwnd>,
    focus: Option<String>,
    focus_node: Option<Node>,
    known: HashSet<String>,
    apps_sent: HashSet<u32>,
    ticks: u64,
}

impl<A: WinApi> Bridge<A> {
    pub fn new(api: A) -> Self {
        Bridge {
            api,
            top: None,
            focus: None,
            focus_node: None,
            known: HashSet::new(),
            apps_sent: HashSet::new(),
            ticks: 0,
        }
    }

    fn is_interactive(k: Kind) -> bool {
        matches!(
            k,
            Kind::PushButton
                | Kind::CheckBox
                | Kind::Radio
                | Kind::Edit
                | Kind::Combo
                | Kind::List
                | Kind::ListView
                | Kind::TreeView
                | Kind::Slider
                | Kind::Tab
        )
    }

    /// Liest ein Fenster als Knoten. `label` ist die Beschriftung davor.
    pub fn read_node(&self, h: Hwnd, top: Hwnd, label: Option<&str>) -> Node {
        let class = self.api.class(h);
        let style = self.api.style(h);
        let k = kind(&class, style);
        let text = strip_accel(&self.api.text(h));
        let label = label.map(strip_accel).filter(|l| !l.is_empty());
        let (role, name, value) = match k {
            Kind::PushButton => (Role::Button, text, None),
            Kind::CheckBox => (Role::CheckBox, text, None),
            Kind::Radio => (Role::RadioButton, text, None),
            Kind::GroupBox => (Role::Pane, text, None),
            Kind::Edit => {
                let raw = self.api.text(h);
                let value = if style & ES_PASSWORD != 0 {
                    if raw.is_empty() {
                        String::new()
                    } else {
                        janus_core::trf!("{} Zeichen", "{} characters", raw.chars().count())
                    }
                } else if style & ES_MULTILINE != 0 {
                    raw.lines().next().unwrap_or("").chars().take(200).collect()
                } else {
                    raw
                };
                (Role::Edit, label.unwrap_or_default(), Some(value))
            }
            Kind::Static => (Role::Label, text, None),
            Kind::Combo => (
                Role::ComboBox,
                label.unwrap_or_default(),
                Some(self.api.text(h)),
            ),
            Kind::List => (Role::List, label.unwrap_or(text), None),
            Kind::ListView => (Role::List, label.unwrap_or(text), None),
            Kind::TreeView => (Role::Tree, label.unwrap_or(text), None),
            Kind::Slider | Kind::Progress => {
                let progress = k == Kind::Progress;
                let value = self.api.range(h, progress).map(|(pos, min, max)| {
                    if progress && max > min {
                        format!(
                            "{} Prozent",
                            ((pos - min) as f64 * 100.0 / (max - min) as f64).round() as i64
                        )
                    } else {
                        pos.to_string()
                    }
                });
                (
                    if progress {
                        Role::ProgressBar
                    } else {
                        Role::Slider
                    },
                    label.unwrap_or(text),
                    value,
                )
            }
            Kind::Tab => (Role::TabList, text, None),
            Kind::Toolbar => (Role::ToolBar, text, None),
            Kind::StatusBar => (Role::Label, text, None),
            Kind::Dialog if h == top => (Role::Dialog, text, None),
            _ if h == top => (Role::Window, text, None),
            Kind::Dialog | Kind::Other => (Role::Pane, text, None),
        };
        let mut states = StateSet::empty();
        if style & WS_DISABLED != 0 {
            states.insert(StateSet::DISABLED);
        }
        if style & WS_TABSTOP != 0 || Self::is_interactive(k) {
            states.insert(StateSet::FOCUSABLE);
        }
        if matches!(k, Kind::CheckBox | Kind::Radio) && self.api.button_check(h) == 1 {
            states.insert(StateSet::CHECKED);
        }
        if k == Kind::Edit && style & ES_READONLY != 0 {
            states.insert(StateSet::READ_ONLY);
        }
        if k == Kind::Edit && style & ES_PASSWORD != 0 {
            states.insert(StateSet::PROTECTED);
        }
        let mut node = Node::new(hwnd_id(h), role, name).with_states(states);
        node.value = value;
        node
    }

    fn app_node(&self, pid: u32) -> Node {
        let exe = self.api.process_name(pid);
        let stem = exe.rsplit(['\\', '/']).next().unwrap_or(&exe);
        let stem = stem
            .strip_suffix(".exe")
            .or_else(|| stem.strip_suffix(".EXE"))
            .unwrap_or(stem);
        let name = if stem.is_empty() {
            janus_core::i18n::tr("Windows-Programm", "Windows program").to_string()
        } else {
            format!("{stem} (Windows)")
        };
        Node::new(format!("p{pid}"), Role::Application, name)
    }

    /// Baut den Baum eines Fensters: (Knoten, Eltern-ID) in Lesereihenfolge.
    pub fn build(&self, top: Hwnd) -> Vec<(Node, Option<String>)> {
        let pid = self.api.pid(top);
        let mut out = vec![(self.app_node(pid), None)];
        out.push((self.read_node(top, top, None), Some(format!("p{pid}"))));
        self.walk(top, top, 0, &mut out);
        out
    }

    fn walk(&self, parent: Hwnd, top: Hwnd, depth: usize, out: &mut Vec<(Node, Option<String>)>) {
        if depth > 20 {
            return;
        }
        let pid = hwnd_id(parent);
        let mut label: Option<String> = None;
        let mut child = self.api.first_child(parent);
        while let Some(h) = child {
            child = self.api.next_sibling(h);
            if out.len() >= MAX_NODES {
                return;
            }
            if !self.api.visible(h) {
                continue;
            }
            let class = self.api.class(h);
            let k = kind(&class, self.api.style(h));
            if class.eq_ignore_ascii_case("scrollbar") {
                continue;
            }
            let node = self.read_node(h, top, label.as_deref());
            // Beschriftungen merken für das nächste Eingabefeld.
            label = if k == Kind::Static || k == Kind::GroupBox {
                Some(node.name.clone())
            } else {
                None
            };
            out.push((node, Some(pid.clone())));
            match k {
                Kind::List => {
                    let n = self.api.list_count(h).min(MAX_LIST_ITEMS);
                    for i in 0..n {
                        let item = Node::new(
                            format!("{}.{i}", hwnd_id(h)),
                            Role::ListItem,
                            self.api.list_text(h, i),
                        )
                        .with_states(StateSet::FOCUSABLE);
                        out.push((item, Some(hwnd_id(h))));
                    }
                }
                // In zusammengesetzte Steuerelemente nicht hineinsteigen.
                Kind::Combo
                | Kind::Edit
                | Kind::Slider
                | Kind::Progress
                | Kind::ListView
                | Kind::TreeView => {}
                _ => self.walk(h, top, depth + 1, out),
            }
        }
    }

    /// Schickt den ganzen Baum eines Fensters.
    fn send_tree(&mut self, top: Hwnd) -> Vec<BridgeMsg> {
        let nodes = self.build(top);
        let mut out = Vec::new();
        let mut new_known = HashSet::new();
        let mut children: Vec<(String, Vec<String>)> = Vec::new();
        for (node, parent) in &nodes {
            let id = node.id.0.clone();
            if node.role == Role::Application {
                let pid: u32 = id[1..].parse().unwrap_or(0);
                if !self.apps_sent.insert(pid) {
                    continue; // Anwendung schon bekannt
                }
            } else {
                new_known.insert(id.clone());
            }
            if let Some(p) = parent {
                match children.iter_mut().find(|(pp, _)| pp == p) {
                    Some((_, list)) => list.push(id.clone()),
                    None => children.push((p.clone(), vec![id.clone()])),
                }
            }
            out.push(BridgeMsg::Node {
                node: node.clone(),
                parent: parent.clone(),
            });
        }
        // Kinder ohne Einträge (leer gewordene Behälter) auch melden.
        for (node, _) in &nodes {
            if node.role != Role::Application && !children.iter().any(|(p, _)| *p == node.id.0) {
                children.push((node.id.0.clone(), Vec::new()));
            }
        }
        for (parent, list) in children {
            if parent.starts_with('p') {
                continue; // Fenster einer Anwendung: Janus hängt sie selbst an
            }
            out.push(BridgeMsg::Children {
                parent,
                children: list,
            });
        }
        for gone in self.known.difference(&new_known) {
            // Nur Fenster entfernen, die nicht mehr existieren; Listeneinträge
            // verschwinden mit ihrer Liste.
            if !gone.contains('.') {
                out.push(BridgeMsg::Remove(gone.clone()));
            }
        }
        self.known = new_known;
        out
    }

    /// ID des Fokus: bei Listen der ausgewählte Eintrag.
    fn focus_id(&self, h: Hwnd) -> String {
        if kind(&self.api.class(h), self.api.style(h)) == Kind::List {
            if let Some(i) = self.api.list_cursel(h) {
                return format!("{}.{i}", hwnd_id(h));
            }
        }
        hwnd_id(h)
    }

    /// Einmal nachsehen, was sich geändert hat (alle 100 ms aufrufen).
    pub fn tick(&mut self) -> Vec<BridgeMsg> {
        self.ticks += 1;
        let Some(fg) = self.api.foreground() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if Some(fg) != self.top {
            self.top = Some(fg);
            self.focus = None;
            self.focus_node = None;
            out.extend(self.send_tree(fg));
        } else if self.ticks % 10 == 0 {
            // Etwa jede Sekunde: neue oder verschwundene Steuerelemente?
            let ids: HashSet<String> = self
                .build(fg)
                .into_iter()
                .filter(|(n, _)| n.role != Role::Application)
                .map(|(n, _)| n.id.0)
                .collect();
            if ids != self.known {
                out.extend(self.send_tree(fg));
            }
        }

        let fh = self.api.focus(fg).unwrap_or(fg);
        let fid = self.focus_id(fh);
        let node = match parse_id(&fid) {
            Some((h, Some(i))) => Node::new(fid.clone(), Role::ListItem, self.api.list_text(h, i)),
            _ => self.read_node(fh, fg, None),
        };
        if self.focus.as_deref() != Some(fid.as_str()) {
            if !self.known.contains(&fid) {
                out.extend(self.send_tree(fg));
            }
            out.push(BridgeMsg::Focus(fid.clone()));
            self.focus = Some(fid);
            self.focus_node = Some(node);
            return out;
        }
        // Gleicher Fokus: Zustand, Name, Wert vergleichen.
        if let Some(old) = &self.focus_node {
            for st in [StateSet::CHECKED, StateSet::DISABLED] {
                let (a, b) = (old.states.contains(st), node.states.contains(st));
                if a != b {
                    out.push(BridgeMsg::State {
                        id: fid.clone(),
                        state: st,
                        enabled: b,
                    });
                }
            }
            if old.name != node.name && node.role != Role::Edit {
                out.push(BridgeMsg::Name {
                    id: fid.clone(),
                    name: node.name.clone(),
                });
            }
            if old.value != node.value {
                out.push(BridgeMsg::Value {
                    id: fid.clone(),
                    value: node.value.clone().unwrap_or_default(),
                });
            }
        }
        self.focus_node = Some(node);
        out
    }

    /// Führt einen Befehl von Janus aus.
    pub fn command(&mut self, cmd: &BridgeCmd) {
        let (BridgeCmd::Activate(id) | BridgeCmd::Focus(id)) = cmd;
        let Some((h, item)) = parse_id(id) else {
            return;
        };
        match (cmd, item) {
            (_, Some(i)) => {
                self.api.set_focus(h);
                self.api.list_select(h, i);
            }
            (BridgeCmd::Activate(_), None) => match kind(&self.api.class(h), self.api.style(h)) {
                Kind::PushButton | Kind::CheckBox | Kind::Radio => self.api.click(h),
                _ => self.api.set_focus(h),
            },
            (BridgeCmd::Focus(_), None) => self.api.set_focus(h),
        }
    }
}

/// Wie die Brücke Janus erreicht: Port und Zugangsschlüssel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnInfo {
    pub port: u16,
    pub token: String,
}

impl ConnInfo {
    /// Inhalt der Datei, die Janus anlegt: `<port> <token>`.
    pub fn parse(s: &str) -> Option<ConnInfo> {
        let mut it = s.split_whitespace();
        Some(ConnInfo {
            port: it.next()?.parse().ok()?,
            token: it.next()?.to_string(),
        })
    }

    /// Sucht die Verbindungsdaten: Umgebungsvariable `JANUS_BRIDGE`, sonst die
    /// Datei `$XDG_RUNTIME_DIR/janus/bridge`. Unter Wine ist das Linux-
    /// Dateisystem als Laufwerk `Z:` erreichbar.
    pub fn find() -> Option<ConnInfo> {
        if let Ok(v) = std::env::var("JANUS_BRIDGE") {
            return ConnInfo::parse(&v);
        }
        let dir = std::env::var("XDG_RUNTIME_DIR").ok()?;
        let unix = format!("{dir}/janus/bridge");
        let candidates = [format!("Z:{unix}"), unix];
        candidates
            .iter()
            .find_map(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| ConnInfo::parse(&s))
    }
}

/// Hält die Verbindung zu Janus und schickt Änderungen, bis `stop` meldet.
/// Bricht die Verbindung ab, wird neu verbunden.
pub fn run<A: WinApi>(api: A, version: &str, log: impl Fn(&str)) {
    let mut bridge = Bridge::new(api);
    let mut waited = 0u32;
    loop {
        let Some(info) = ConnInfo::find() else {
            if waited == 0 {
                log(janus_core::i18n::tr(
                    "Janus läuft noch nicht (keine Verbindungsdaten), warte …",
                    "Janus is not running yet (no connection data), waiting …",
                ));
            }
            waited += 1;
            if waited > 150 {
                log(janus_core::i18n::tr(
                    "Janus nicht gefunden, Brücke beendet.",
                    "Janus not found, bridge ended.",
                ));
                return;
            }
            std::thread::sleep(Duration::from_secs(2));
            continue;
        };
        let stream = match TcpStream::connect(("127.0.0.1", info.port)) {
            Ok(s) => s,
            Err(_) => {
                waited += 1;
                if waited > 150 {
                    return;
                }
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
        };
        waited = 0;
        log(janus_core::i18n::tr(
            "Mit Janus verbunden.",
            "Connected to Janus.",
        ));
        let _ = stream.set_nodelay(true);
        let mut writer = stream.try_clone().expect("Socket klonen");
        let (cmd_tx, cmd_rx) = mpsc::channel::<BridgeCmd>();
        std::thread::spawn(move || {
            for line in BufReader::new(stream).lines() {
                let Ok(line) = line else { break };
                if let Some(cmd) = BridgeCmd::decode(&line) {
                    if cmd_tx.send(cmd).is_err() {
                        break;
                    }
                }
            }
        });
        let hello = BridgeMsg::Hello {
            version: version.to_string(),
            token: info.token.clone(),
        };
        if writeln!(writer, "{}", hello.encode()).is_err() {
            continue;
        }
        // Nach einem Neuverbinden alles neu schicken.
        bridge = Bridge::new(bridge.api);
        'conn: loop {
            loop {
                match cmd_rx.try_recv() {
                    Ok(cmd) => bridge.command(&cmd),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => break 'conn,
                }
            }
            let msgs = bridge.tick();
            if !msgs.is_empty() {
                let mut buf = String::new();
                for m in msgs {
                    buf.push_str(&m.encode());
                    buf.push('\n');
                }
                if writer.write_all(buf.as_bytes()).is_err() {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        log(janus_core::i18n::tr(
            "Verbindung zu Janus getrennt, verbinde neu …",
            "Connection to Janus lost, reconnecting …",
        ));
        std::thread::sleep(Duration::from_secs(1));
    }
}

#[cfg(test)]
mod tests {
    use super::fake::FakeApi;
    use super::*;

    #[test]
    fn kinds_and_names() {
        assert_eq!(kind("Button", 0x50010003), Kind::CheckBox);
        assert_eq!(kind("BUTTON", 0x50010001), Kind::PushButton);
        assert_eq!(kind("Button", 0x50000007), Kind::GroupBox);
        assert_eq!(kind("Button", 0x50010009), Kind::Radio);
        assert_eq!(kind("#32770", 0), Kind::Dialog);
        assert_eq!(strip_accel("&Speichern"), "Speichern");
        assert_eq!(strip_accel("Datei&name:"), "Dateiname");
        assert_eq!(strip_accel("A && B"), "A & B");
        assert_eq!(parse_id("h1a2b"), Some((0x1a2b, None)));
        assert_eq!(parse_id("h1a2b.3"), Some((0x1a2b, Some(3))));
        assert_eq!(parse_id("p12"), None);
    }

    fn spoken_ids(msgs: &[BridgeMsg]) -> Vec<String> {
        msgs.iter()
            .map(|m| m.encode().split('\t').take(2).collect::<Vec<_>>().join(" "))
            .collect()
    }

    #[test]
    fn tree_focus_and_changes() {
        let api = FakeApi::save_dialog();
        let mut b = Bridge::new(api);
        let first = b.tick();
        let lines = spoken_ids(&first);
        assert_eq!(lines[0], "NODE p42");
        assert!(lines.contains(&"NODE h100".to_string()));
        assert_eq!(lines.last().unwrap(), "FOCUS h102");
        // Das Eingabefeld hat die Beschriftung davor als Namen.
        let edit = first.iter().find_map(|m| match m {
            BridgeMsg::Node { node, .. } if node.id.0 == "h102" => Some(node.clone()),
            _ => None,
        });
        let edit = edit.unwrap();
        assert_eq!(
            (edit.role, edit.name.as_str(), edit.value.as_deref()),
            (Role::Edit, "Dateiname", Some("brief.txt"))
        );
        // Listeneinträge kommen mit.
        assert!(lines.contains(&"NODE h105.1".to_string()));
        // Nichts geändert: nichts zu melden.
        assert!(b.tick().is_empty());
        // Tab auf das Kontrollfeld.
        b.api.set_focus_for_test(0x103);
        assert_eq!(spoken_ids(&b.tick()), vec!["FOCUS h103"]);
        // Leertaste: Kontrollfeld umgeschaltet.
        b.api.toggle_for_test(0x103);
        assert_eq!(
            b.tick(),
            vec![BridgeMsg::State {
                id: "h103".into(),
                state: StateSet::CHECKED,
                enabled: false
            }]
        );
        // Fokus in die Liste: der ausgewählte Eintrag hat den Fokus.
        b.api.set_focus_for_test(0x105);
        assert_eq!(spoken_ids(&b.tick()), vec!["FOCUS h105.2"]);
        // Befehl von Janus: Schalter drücken.
        b.command(&BridgeCmd::Activate("h104".into()));
        assert_eq!(b.api.clicked(), vec![0x104]);
        b.command(&BridgeCmd::Activate("h105.0".into()));
        assert_eq!(b.api.cursel(0x105), Some(0));
    }

    #[test]
    fn foreground_change_sends_new_tree() {
        let mut b = Bridge::new(FakeApi::save_dialog());
        b.tick();
        b.api.add_second_window_for_test();
        let msgs = b.tick();
        let lines = spoken_ids(&msgs);
        assert!(lines.contains(&"NODE h200".to_string()));
        assert!(
            !lines.contains(&"NODE p42".to_string()),
            "Anwendung nur einmal"
        );
        assert!(lines.contains(&"REMOVE h100".to_string()));
        assert_eq!(lines.last().unwrap(), "FOCUS h201");
    }

    #[test]
    fn conn_info() {
        assert_eq!(
            ConnInfo::parse("41234 abcd\n"),
            Some(ConnInfo {
                port: 41234,
                token: "abcd".into()
            })
        );
        assert_eq!(ConnInfo::parse("kaputt"), None);
    }
}

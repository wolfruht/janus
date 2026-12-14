//! Erweiterungen aus Sicht des Kerns.
//!
//! Eine Erweiterung ist ein eigenes Programm (in Rust geschrieben, siehe
//! das Hilfspaket `janus-extension`), das Janus startet. Die Shell spricht mit
//! ihm über JSON-Zeilen und meldet dem Kern nur, was er wissen muss:
//! welche Befehle es mit welchen Tasten gibt ([`ExtInput::Registered`]) und
//! was gesagt werden soll. Umgekehrt sagt der Kern über
//! [`Effect::ToExtension`], wenn eine Taste der Erweiterung gedrückt wurde
//! oder der Fokus wechselt.
//!
//! Regeln: Tasten von Janus haben immer Vorrang; jede Taste hat genau eine
//! Bedeutung. Kennwortfelder: Inhalt und Länge gehen an keine Erweiterung.
//! Getippte Tasten sieht eine Erweiterung nie, nur ihre eigenen Befehle.

use crate::effect::{Effect, Priority};
use crate::event::Command;
use crate::i18n::{language, tr, Lang};
use crate::json::Json;
use crate::keys::{code, janus_command};
use crate::reducer::State;
use crate::tree::StateSet;

/// Janus+Taste, wie sie eine Erweiterung belegt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyCombo {
    pub code: u16,
    pub shift: bool,
    pub ctrl: bool,
}

/// Ein Befehl einer Erweiterung.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtCommand {
    /// Kennung der Erweiterung (Ordnername, z. B. "clock").
    pub ext: String,
    /// Anzeigename der Erweiterung in der Sprache der Oberfläche.
    pub ext_name: String,
    /// Name des Befehls (englische Kennung, z. B. "announce_week").
    pub name: String,
    /// Beschreibung für Tastaturhilfe und Janus+H.
    pub description: String,
    pub key: Option<KeyCombo>,
}

/// Von der Shell an den Kern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtInput {
    /// Erweiterung ist bereit (ersetzt ihre bisherigen Befehle).
    Registered {
        ext: String,
        ext_name: String,
        commands: Vec<ExtCommand>,
        /// Gewünschte und erlaubte Ereignisse: "focus", "foreground".
        events: Vec<String>,
    },
    /// Erweiterung beendet oder abgeschaltet.
    Removed {
        ext: String,
    },
    Speak {
        text: String,
        interrupt: bool,
    },
    Braille {
        text: String,
    },
    Sound {
        name: String,
    },
    /// Meldung von Janus selbst über Erweiterungen (schon übersetzt).
    Notice(String),
}

/// Vom Kern an eine Erweiterung.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtOut {
    /// Eine Taste der Erweiterung wurde gedrückt.
    Command(String),
    /// Neuer Fokus. `value` fehlt bei Kennwortfeldern immer.
    Focus {
        name: String,
        role: String,
        value: Option<String>,
    },
    /// Anderes Fenster vorne.
    Foreground { title: String, app: String },
}

impl ExtOut {
    pub fn to_json(&self) -> Json {
        match self {
            ExtOut::Command(name) => Json::obj([
                ("type", Json::str("command")),
                ("name", Json::str(name.as_str())),
            ]),
            ExtOut::Focus { name, role, value } => Json::obj([
                ("type", Json::str("event")),
                ("event", Json::str("focus")),
                ("name", Json::str(name.as_str())),
                ("role", Json::str(role.as_str())),
                (
                    "value",
                    value.as_ref().map_or(Json::Null, |v| Json::str(v.as_str())),
                ),
            ]),
            ExtOut::Foreground { title, app } => Json::obj([
                ("type", Json::str("event")),
                ("event", Json::str("foreground")),
                ("title", Json::str(title.as_str())),
                ("app", Json::str(app.as_str())),
            ]),
        }
    }
}

/// "janus+shift+f11" → Taste. Erweiterungen bekommen nur Janus-Tasten.
pub fn parse_key(spec: &str) -> Option<KeyCombo> {
    let spec = spec.trim().to_lowercase();
    let mut parts = spec.split('+').map(str::trim);
    if !matches!(parts.next()?, "janus" | "insert" | "einfg") {
        return None;
    }
    let mut k = KeyCombo {
        code: 0,
        shift: false,
        ctrl: false,
    };
    for p in parts {
        match p {
            "shift" | "umschalt" | "umsch" => k.shift = true,
            "ctrl" | "strg" | "control" => k.ctrl = true,
            name => {
                if k.code != 0 {
                    return None;
                }
                k.code = crate::keys::code::from_name(name)?;
            }
        }
    }
    (k.code != 0).then_some(k)
}

/// "Janus+Umschalt+F11" in der Sprache der Oberfläche.
pub fn key_text(k: &KeyCombo) -> String {
    let mut s = String::from("Janus");
    if k.shift {
        s.push_str(tr("+Umschalt", "+Shift"));
    }
    if k.ctrl {
        s.push_str(tr("+Strg", "+Ctrl"));
    }
    s.push('+');
    s.push_str(&crate::learn::key_name(k.code));
    s
}

/// Gehört diese Taste schon Janus selbst? (Umschalt/Strg ohne eigene
/// Bedeutung, die nur auf die Taste ohne Umschalt zurückfallen, zählen
/// nicht: die sind frei.)
pub fn janus_owns(k: &KeyCombo) -> Option<Command> {
    let mut s = State::new();
    s.keys.shift = k.shift;
    s.keys.ctrl = k.ctrl;
    let cmd = janus_command(&s, k.code)?;
    if k.shift || k.ctrl {
        let mut plain = State::new();
        plain.keys.shift = false;
        plain.keys.ctrl = false;
        if janus_command(&plain, k.code) == Some(cmd) {
            return None;
        }
    }
    Some(cmd)
}

/// Taste einer Erweiterung zum gerade gedrückten Janus+Taste.
pub fn find_key(state: &State, c: u16) -> Option<usize> {
    state.extensions.iter().position(|e| {
        e.key
            == Some(KeyCombo {
                code: c,
                shift: state.keys.shift,
                ctrl: state.keys.ctrl,
            })
    })
}

fn say(text: String, priority: Priority) -> Vec<Effect> {
    vec![Effect::Speak { text, priority }]
}

pub fn on_input(state: &mut State, input: ExtInput) -> Vec<Effect> {
    match input {
        ExtInput::Registered {
            ext,
            ext_name: _,
            commands,
            events,
        } => {
            state.extensions.retain(|c| c.ext != ext);
            state.ext_events.retain(|(e, _)| *e != ext);
            let mut fx = Vec::new();
            for mut c in commands {
                if let Some(k) = c.key {
                    let taken_by_janus = janus_owns(&k).is_some() || k.code == code::ESC;
                    let taken_by_ext = state.extensions.iter().find(|o| o.key == Some(k));
                    if taken_by_janus || taken_by_ext.is_some() {
                        let other = match taken_by_ext {
                            Some(o) => o.ext_name.clone(),
                            None => "Janus".into(),
                        };
                        let t = match language() {
                            Lang::De => format!(
                                "Erweiterung {}: Die Taste {} gehört schon {other}. Der Befehl {} bekommt keine Taste.",
                                c.ext_name,
                                key_text(&k),
                                c.description
                            ),
                            Lang::En => format!(
                                "Extension {}: the key {} already belongs to {other}. The command {} gets no key.",
                                c.ext_name,
                                key_text(&k),
                                c.description
                            ),
                        };
                        fx.extend(say(t, Priority::Normal));
                        c.key = None;
                    }
                }
                state.extensions.push(c);
            }
            if !events.is_empty() {
                state.ext_events.push((ext, events));
            }
            fx
        }
        ExtInput::Removed { ext } => {
            state.extensions.retain(|c| c.ext != ext);
            state.ext_events.retain(|(e, _)| *e != ext);
            vec![]
        }
        ExtInput::Speak { text, interrupt } => say(
            text,
            if interrupt {
                Priority::Interrupt
            } else {
                Priority::Normal
            },
        ),
        ExtInput::Braille { text } => vec![Effect::Braille { text, cursor: None }],
        ExtInput::Sound { name } => crate::sounds::ALL_KEYS
            .iter()
            .find(|k| **k == name)
            .map(|k| vec![Effect::Sound(k)])
            .unwrap_or_default(),
        ExtInput::Notice(text) => say(text, Priority::Normal),
    }
}

/// Taste einer Erweiterung gedrückt.
pub fn command(state: &State, index: usize) -> Vec<Effect> {
    match state.extensions.get(index) {
        Some(c) => vec![Effect::ToExtension {
            ext: c.ext.clone(),
            message: ExtOut::Command(c.name.clone()),
        }],
        None => vec![Effect::Sound("error")],
    }
}

/// Nach einem Ereignis: was davon geht an welche Erweiterung?
pub fn notify(state: &State, event: &crate::event::Event) -> Vec<Effect> {
    use crate::event::Event;
    if state.ext_events.is_empty() {
        return vec![];
    }
    let out = match event {
        Event::FocusChanged(id) => {
            let Some(n) = state.tree.get(id) else {
                return vec![];
            };
            let protected = n.states.contains(StateSet::PROTECTED);
            ExtOut::Focus {
                name: n.name.clone(),
                role: format!("{:?}", n.role).to_lowercase(),
                value: if protected { None } else { n.value.clone() },
            }
        }
        Event::ForegroundChanged { title, app, .. } => ExtOut::Foreground {
            title: title.clone(),
            app: app.clone(),
        },
        _ => return vec![],
    };
    let kind = match out {
        ExtOut::Focus { .. } => "focus",
        _ => "foreground",
    };
    state
        .ext_events
        .iter()
        .filter(|(_, ev)| ev.iter().any(|e| e == kind))
        .map(|(ext, _)| Effect::ToExtension {
            ext: ext.clone(),
            message: out.clone(),
        })
        .collect()
}

/// Für Janus+H: die Befehle der Erweiterungen.
pub fn help_text(state: &State) -> Option<String> {
    let parts: Vec<String> = state
        .extensions
        .iter()
        .filter_map(|c| {
            c.key
                .map(|k| format!("{}: {} ({})", key_text(&k), c.description, c.ext_name))
        })
        .collect();
    (!parts.is_empty()).then(|| {
        format!(
            "{} {}.",
            tr("Erweiterungen:", "Extensions:"),
            parts.join(", ")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::set_thread_language;
    use crate::keys::KeyEvent;
    use crate::{reduce, Event, Input, Node, Role};

    fn clock(key: &str) -> ExtInput {
        ExtInput::Registered {
            ext: "clock".into(),
            ext_name: "Uhr".into(),
            commands: vec![ExtCommand {
                ext: "clock".into(),
                ext_name: "Uhr".into(),
                name: "announce_week".into(),
                description: "Kalenderwoche ansagen".into(),
                key: parse_key(key),
            }],
            events: vec!["focus".into()],
        }
    }

    #[test]
    fn keys_from_text() {
        assert_eq!(
            parse_key("janus+shift+f11"),
            Some(KeyCombo {
                code: 87,
                shift: true,
                ctrl: false
            })
        );
        assert_eq!(
            parse_key("Janus+Strg+U").map(|k| (k.code, k.ctrl)),
            Some((22, true))
        );
        assert_eq!(parse_key("ctrl+u"), None, "nur Janus-Tasten");
        assert_eq!(parse_key("janus+a+b"), None);
    }

    #[test]
    fn janus_keys_stay_with_janus() {
        assert_eq!(
            janus_owns(&parse_key("janus+t").unwrap()),
            Some(Command::ReadTitle)
        );
        assert_eq!(
            janus_owns(&parse_key("janus+f12").unwrap()),
            Some(Command::AnnounceTime)
        );
        // Janus+Umschalt+T ist nur ein Rückfall auf Janus+T: frei.
        assert_eq!(janus_owns(&parse_key("janus+shift+t").unwrap()), None);
        assert_eq!(janus_owns(&parse_key("janus+f11").unwrap()), None);
    }

    fn press_janus(s: &mut State, c: u16, shift: bool) -> Vec<Effect> {
        let mut fx = Vec::new();
        if shift {
            fx.extend(reduce(s, Input::Key(KeyEvent::down(code::LEFTSHIFT, 0))));
        }
        fx.extend(reduce(s, Input::Key(KeyEvent::down(code::CAPSLOCK, 1))));
        fx.extend(reduce(s, Input::Key(KeyEvent::down(c, 2))));
        fx.extend(reduce(s, Input::Key(KeyEvent::up(c, 3))));
        fx.extend(reduce(s, Input::Key(KeyEvent::up(code::CAPSLOCK, 4))));
        if shift {
            fx.extend(reduce(s, Input::Key(KeyEvent::up(code::LEFTSHIFT, 5))));
        }
        fx
    }

    #[test]
    fn extension_key_sends_the_command() {
        set_thread_language(Some(Lang::De));
        let mut s = State::new();
        let fx = reduce(&mut s, Input::Extension(clock("janus+shift+f11")));
        assert!(fx.is_empty(), "{fx:?}");
        let fx = press_janus(&mut s, 87, true);
        assert!(
            fx.contains(&Effect::ToExtension {
                ext: "clock".into(),
                message: ExtOut::Command("announce_week".into())
            }),
            "{fx:?}"
        );
        // Janus+H nennt den Befehl.
        assert!(help_text(&s)
            .unwrap()
            .contains("Janus+Umschalt+F11: Kalenderwoche ansagen (Uhr)"));
        set_thread_language(None);
    }

    #[test]
    fn taken_keys_are_refused() {
        set_thread_language(Some(Lang::De));
        let mut s = State::new();
        let fx = reduce(&mut s, Input::Extension(clock("janus+t")));
        assert!(fx.iter().any(
            |e| matches!(e, Effect::Speak { text, .. } if text.contains("gehört schon Janus"))
        ));
        assert_eq!(s.extensions[0].key, None);
        // Janus+T liest weiter den Titel.
        let fx = press_janus(&mut s, code::T, false);
        assert!(!fx.iter().any(|e| matches!(e, Effect::ToExtension { .. })));
        set_thread_language(None);
    }

    #[test]
    fn focus_goes_out_but_never_passwords() {
        let mut s = State::new();
        reduce(&mut s, Input::Extension(clock("janus+f11")));
        let pw = Node::new("pw", Role::Edit, "Kennwort")
            .with_states(StateSet::PROTECTED | StateSet::FOCUSABLE)
            .with_value("geheim");
        reduce(
            &mut s,
            Event::NodeAdded {
                node: pw,
                parent: None,
            }
            .into(),
        );
        let fx = reduce(&mut s, Event::FocusChanged(crate::NodeId::new("pw")).into());
        let out = fx.iter().find_map(|e| match e {
            Effect::ToExtension { message, .. } => Some(message.clone()),
            _ => None,
        });
        assert_eq!(
            out,
            Some(ExtOut::Focus {
                name: "Kennwort".into(),
                role: "edit".into(),
                value: None
            })
        );
        assert!(!out.unwrap().to_json().to_line().contains("geheim"));
    }

    #[test]
    fn speak_and_sound_from_extensions() {
        let mut s = State::new();
        let fx = reduce(
            &mut s,
            Input::Extension(ExtInput::Speak {
                text: "Woche 50".into(),
                interrupt: true,
            }),
        );
        assert_eq!(
            fx,
            vec![Effect::Speak {
                text: "Woche 50".into(),
                priority: Priority::Interrupt
            }]
        );
        assert_eq!(
            reduce(
                &mut s,
                Input::Extension(ExtInput::Sound {
                    name: "error".into()
                })
            ),
            vec![Effect::Sound("error")]
        );
        // Unbekannter Klang: nichts.
        assert!(reduce(
            &mut s,
            Input::Extension(ExtInput::Sound {
                name: "../x".into()
            })
        )
        .is_empty());
    }
}

// ───────────────────────────── Beschreibungsdatei ─────────────────────────────

/// Inhalt von `extension.ini` (Kennungen englisch, Namen je Sprache).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Manifest {
    pub id: String,
    pub version: String,
    pub api: u32,
    /// "extension" (später auch "speech").
    pub kind: String,
    /// Programm im Ordner der Erweiterung.
    pub run: String,
    pub author: String,
    pub license: String,
    pub homepage: String,
    /// (Sprache, Text)
    pub names: Vec<(String, String)>,
    pub descriptions: Vec<(String, String)>,
    /// Gewünschte Ereignisse: "focus", "foreground".
    pub events: Vec<String>,
    /// Befehle in der Reihenfolge der Datei: (Name, Taste, Beschreibungen).
    pub commands: Vec<ManifestCommand>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ManifestCommand {
    pub name: String,
    /// Vorgeschlagene Taste, z. B. "janus+shift+f11".
    pub key: String,
    pub descriptions: Vec<(String, String)>,
}

/// Ereignisse, die eine Erweiterung bekommen kann.
pub const KNOWN_EVENTS: &[&str] = &["focus", "foreground"];

/// Ist das eine gültige Kennung (a-z, 0-9, Bindestrich)?
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !id.starts_with('-')
}

fn pick<'a>(list: &'a [(String, String)], fallback: &'a str) -> &'a str {
    let want = match language() {
        Lang::De => "de",
        Lang::En => "en",
    };
    list.iter()
        .find(|(l, _)| l == want)
        .or_else(|| list.iter().find(|(l, _)| l == "en"))
        .or_else(|| list.first())
        .map_or(fallback, |(_, t)| t.as_str())
}

fn ini_sections(text: &str) -> Vec<(String, Vec<(String, String)>)> {
    let mut out: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            out.push((name.trim().to_lowercase(), Vec::new()));
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        // Kommentar am Zeilenende: " ; …"
        let v = v.split(" ;").next().unwrap_or(v).trim();
        if let Some((_, entries)) = out.last_mut() {
            entries.push((k.trim().to_lowercase(), v.to_string()));
        }
    }
    out
}

fn list(v: &str) -> Vec<String> {
    v.split(',')
        .map(|x| x.trim().to_lowercase())
        .filter(|x| !x.is_empty())
        .collect()
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Manifest, String> {
        let mut m = Manifest::default();
        for (section, entries) in ini_sections(text) {
            for (k, v) in entries {
                match section.as_str() {
                    "extension" => match k.as_str() {
                        "id" => m.id = v,
                        "version" => m.version = v,
                        "api" => m.api = v.parse().unwrap_or(0),
                        "kind" => m.kind = v,
                        "run" => m.run = v,
                        "author" => m.author = v,
                        "license" => m.license = v,
                        "homepage" => m.homepage = v,
                        _ => {}
                    },
                    "name" => m.names.push((k, v)),
                    "description" => m.descriptions.push((k, v)),
                    "permissions" if k == "events" => m.events = list(&v),
                    "keys" => {
                        let c = m.command_mut(&k);
                        c.key = v;
                    }
                    "commands" => {
                        if let Some((name, lang)) = k.split_once('.') {
                            let c = m.command_mut(name);
                            c.descriptions.push((lang.to_string(), v));
                        } else {
                            // Ohne Sprache: Beschreibung für alle.
                            let c = m.command_mut(&k);
                            c.descriptions.push(("en".into(), v));
                        }
                    }
                    _ => {}
                }
            }
        }
        if m.kind.is_empty() {
            m.kind = "extension".into();
        }
        if !valid_id(&m.id) {
            return Err(format!("id: {:?} (a-z, 0-9, -)", m.id));
        }
        if m.api != 1 {
            return Err(format!("api: {} (Janus kann API 1)", m.api));
        }
        if m.run.is_empty() || m.run.contains('/') || m.run.contains("..") {
            return Err(format!("run: {:?}", m.run));
        }
        if let Some(e) = m
            .events
            .iter()
            .find(|e| !KNOWN_EVENTS.contains(&e.as_str()))
        {
            return Err(format!("events: {e}"));
        }
        Ok(m)
    }

    fn command_mut(&mut self, name: &str) -> &mut ManifestCommand {
        if let Some(i) = self.commands.iter().position(|c| c.name == name) {
            return &mut self.commands[i];
        }
        self.commands.push(ManifestCommand {
            name: name.to_string(),
            ..Default::default()
        });
        self.commands.last_mut().expect("eben angelegt")
    }

    /// Anzeigename in der Sprache der Oberfläche.
    pub fn name(&self) -> &str {
        pick(&self.names, &self.id)
    }

    pub fn description(&self) -> &str {
        pick(&self.descriptions, "")
    }

    /// Befehle für den Kern, mit Tasten (eigene Belegung geht vor).
    pub fn ext_commands(&self, overrides: &[(String, String)]) -> Vec<ExtCommand> {
        self.commands
            .iter()
            .map(|c| {
                let spec = overrides
                    .iter()
                    .find(|(n, _)| *n == c.name)
                    .map_or(c.key.as_str(), |(_, k)| k.as_str());
                ExtCommand {
                    ext: self.id.clone(),
                    ext_name: self.name().to_string(),
                    name: c.name.clone(),
                    description: pick(&c.descriptions, &c.name).to_string(),
                    key: parse_key(spec),
                }
            })
            .collect()
    }

    /// Was die Erweiterung darf, als Satz (für die Rückfrage beim Installieren).
    pub fn permission_text(&self) -> String {
        if self.events.is_empty() {
            return tr(
                "Sie braucht keine besonderen Rechte: nur sprechen, Braille, Töne und eigene Tasten.",
                "It needs no special permissions: only speech, braille, sounds and its own keys.",
            )
            .into();
        }
        let parts: Vec<&str> = self
            .events
            .iter()
            .map(|e| match e.as_str() {
                "focus" => tr(
                    "erfahren, welches Element den Fokus hat (Name, Rolle, Wert; nie Kennwörter)",
                    "learn which element has the focus (name, role, value; never passwords)",
                ),
                _ => tr(
                    "erfahren, welches Fenster vorne ist (Titel, Programm)",
                    "learn which window is in front (title, program)",
                ),
            })
            .collect();
        format!(
            "{} {}.",
            tr("Sie möchte:", "It wants to:"),
            parts.join(", ")
        )
    }
}

// ───────────────────────────── Ein/aus und Rechte ─────────────────────────────

/// Eine Zeile aus `~/.config/janus/extensions.ini`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExtChoice {
    pub id: String,
    pub enabled: bool,
    /// Erlaubte Ereignisse (beim Installieren bestätigt).
    pub granted: Vec<String>,
    /// Eigene Tasten: (Befehl, Taste).
    pub keys: Vec<(String, String)>,
}

/// Alle Entscheidungen des Benutzers über Erweiterungen.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExtChoices(pub Vec<ExtChoice>);

impl ExtChoices {
    pub fn parse(text: &str) -> ExtChoices {
        let mut out = Vec::new();
        for (section, entries) in ini_sections(text) {
            if !valid_id(&section) {
                continue;
            }
            let mut c = ExtChoice {
                id: section,
                ..Default::default()
            };
            for (k, v) in entries {
                match k.as_str() {
                    "enabled" | "an" => {
                        c.enabled = matches!(
                            v.to_lowercase().as_str(),
                            "yes" | "ja" | "true" | "1" | "on"
                        )
                    }
                    "granted" | "erlaubt" => c.granted = list(&v),
                    _ => {
                        if let Some(cmd) = k.strip_prefix("key.") {
                            c.keys.push((cmd.to_string(), v));
                        }
                    }
                }
            }
            out.push(c);
        }
        ExtChoices(out)
    }

    pub fn to_text(&self) -> String {
        let mut s = String::from(
            "# Janus: Erweiterungen (janus-ext oder Einstellungen) / Janus extensions\n",
        );
        for c in &self.0 {
            s.push_str(&format!(
                "\n[{}]\nenabled = {}\ngranted = {}\n",
                c.id,
                if c.enabled { "yes" } else { "no" },
                c.granted.join(", ")
            ));
            for (cmd, key) in &c.keys {
                s.push_str(&format!("key.{cmd} = {key}\n"));
            }
        }
        s
    }

    pub fn get(&self, id: &str) -> Option<&ExtChoice> {
        self.0.iter().find(|c| c.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> &mut ExtChoice {
        if let Some(i) = self.0.iter().position(|c| c.id == id) {
            return &mut self.0[i];
        }
        self.0.push(ExtChoice {
            id: id.to_string(),
            ..Default::default()
        });
        self.0.last_mut().expect("eben angelegt")
    }

    pub fn remove(&mut self, id: &str) {
        self.0.retain(|c| c.id != id);
    }
}

#[cfg(test)]
mod manifest_tests {
    use super::*;

    const CLOCK: &str = "[extension]
id = clock
version = 1.0.0
api = 1
run = clock ; das Programm
[name]
en = Clock
de = Uhr
[permissions]
events = foreground
[keys]
announce_week = janus+shift+f11
[commands]
announce_week.en = Announce the calendar week
announce_week.de = Kalenderwoche ansagen
";

    #[test]
    fn manifest() {
        crate::i18n::set_thread_language(Some(Lang::De));
        let m = Manifest::parse(CLOCK).unwrap();
        assert_eq!(
            (m.id.as_str(), m.run.as_str(), m.api),
            ("clock", "clock", 1)
        );
        assert_eq!(m.name(), "Uhr");
        let cmds = m.ext_commands(&[]);
        assert_eq!(cmds[0].description, "Kalenderwoche ansagen");
        assert_eq!(cmds[0].key, parse_key("janus+shift+f11"));
        let own = m.ext_commands(&[("announce_week".into(), "janus+ctrl+u".into())]);
        assert_eq!(own[0].key, parse_key("janus+ctrl+u"));
        assert!(m.permission_text().contains("Fenster"));
        crate::i18n::set_thread_language(None);
        assert!(Manifest::parse(&CLOCK.replace("run = clock", "run = ../x")).is_err());
        assert!(Manifest::parse(&CLOCK.replace("id = clock", "id = Uhr!")).is_err());
        assert!(Manifest::parse(&CLOCK.replace("events = foreground", "events = keys")).is_err());
    }

    #[test]
    fn choices_round_trip() {
        let mut c = ExtChoices::default();
        let x = c.get_mut("clock");
        x.enabled = true;
        x.granted = vec!["foreground".into()];
        x.keys.push(("announce_week".into(), "janus+u".into()));
        c.get_mut("weather");
        assert_eq!(ExtChoices::parse(&c.to_text()), c);
    }
}

// ───────────────────────────── Ordner und Dateien ─────────────────────────────

use std::path::{Path, PathBuf};

/// Wo Erweiterungen liegen: zuerst die eigenen, dann die für alle.
pub fn dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|x| !x.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    if let Some(d) = data {
        v.push(d.join("janus/extensions"));
    }
    v.push(PathBuf::from("/usr/local/share/janus/extensions"));
    v.push(PathBuf::from("/usr/share/janus/extensions"));
    v
}

/// Der eigene Ordner für Erweiterungen (`~/.local/share/janus/extensions`).
pub fn user_dir() -> Option<PathBuf> {
    dirs().into_iter().next()
}

/// Alle gefundenen Erweiterungen: (Ordner, Beschreibung). Gibt es eine
/// Kennung zweimal, gilt die eigene. Kaputte Beschreibungen kommen als Fehler.
pub fn discover() -> Vec<(PathBuf, Result<Manifest, String>)> {
    let mut out: Vec<(PathBuf, Result<Manifest, String>)> = Vec::new();
    for d in dirs() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for dir in entries {
            let ini = dir.join("extension.ini");
            if !ini.is_file() {
                continue;
            }
            let m = std::fs::read_to_string(&ini)
                .map_err(|e| e.to_string())
                .and_then(|t| Manifest::parse(&t));
            let id = match &m {
                Ok(m) => m.id.clone(),
                Err(_) => dir
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            };
            let seen = out
                .iter()
                .any(|(_, x)| x.as_ref().map(|m| m.id == id).unwrap_or(false));
            if !seen {
                out.push((dir, m));
            }
        }
    }
    out
}

pub fn choices_path() -> Option<PathBuf> {
    Some(crate::settings::config_dir()?.join("extensions.ini"))
}

pub fn load_choices() -> ExtChoices {
    choices_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|t| ExtChoices::parse(&t))
        .unwrap_or_default()
}

pub fn save_choices(c: &ExtChoices) -> std::io::Result<()> {
    let p = choices_path().ok_or_else(|| std::io::Error::other("HOME fehlt"))?;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(p, c.to_text())
}

/// Das Programm einer Erweiterung.
pub fn program(dir: &Path, m: &Manifest) -> PathBuf {
    dir.join(&m.run)
}

//! Simulations-Backend: spielt drei Anwendungen vor, damit man den Kern ohne
//! echten Desktop ausprobieren kann.
//!
//! * "Editor (Wine)" – eine Windows-Anwendung mit Dialog "Speichern unter",
//!   so wie sie später über UIA/MSAA aus Wine käme.
//! * "Dateien (GTK)" – eine Linux-Anwendung, wie sie über AT-SPI käme.
//! * "Firefox" – eine Webseite zum Ausprobieren von Lese- und Fokusmodus.
//!
//! Mit `Alt+Tab` wechselt man zwischen ihnen – genau das soll Janus später
//! können: Windows- und Linux-Programme in einem Screenreader.

use janus_core::keys::code;
use janus_core::platform::{AccessibilityBackend, BoxError, KeySink};
use janus_core::{Action, Event, Input, Node, NodeId, Role, StateSet};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

/// Tasten, die nicht an Janus, sondern an die (simulierte) Anwendung gehen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppKey {
    Tab,
    ShiftTab,
    Space,
    AltTab,
    /// Direkt zu einer Anwendung wechseln (0 Wine, 1 GTK, 2 Firefox).
    SwitchTo(usize),
}

#[derive(Default)]
struct Model {
    tx: Option<Sender<Input>>,
    /// Fokusreihenfolge je Anwendung (Index 0 = Wine, 1 = GTK, 2 = Firefox).
    order: [Vec<NodeId>; 3],
    pos: [usize; 3],
    app: usize,
    utf8: bool,
    dialog_open: bool,
}

fn id(s: &str) -> NodeId {
    NodeId::new(s)
}

impl Model {
    fn send(&self, e: Event) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Input::Event(e));
        }
    }

    fn add(&self, node: Node, parent: Option<&str>) {
        self.send(Event::NodeAdded {
            node,
            parent: parent.map(id),
        });
    }

    fn build(&mut self) {
        // --- Windows-Anwendung unter Wine ---
        self.add(Node::new("wine", Role::Application, "Editor (Wine)"), None);
        self.add(
            Node::new("wine.win", Role::Window, "brief.txt – Editor"),
            Some("wine"),
        );
        self.add(
            Node::new("wine.menu", Role::MenuBar, "Menüleiste"),
            Some("wine.win"),
        );
        self.add(
            Node::new("wine.doc", Role::Edit, "Textbereich")
                .with_value("Liebe Grüße aus Augsburg")
                .with_states(StateSet::FOCUSABLE),
            Some("wine.win"),
        );
        self.add(
            Node::new("wine.dlg", Role::Dialog, "Speichern unter"),
            Some("wine.win"),
        );
        self.add(
            Node::new("wine.name", Role::Edit, "Dateiname")
                .with_value("brief.txt")
                .with_states(StateSet::FOCUSABLE),
            Some("wine.dlg"),
        );
        self.utf8 = true;
        self.add(
            Node::new("wine.utf8", Role::CheckBox, "Als UTF-8 speichern")
                .with_states(StateSet::FOCUSABLE | StateSet::CHECKED),
            Some("wine.dlg"),
        );
        self.add(
            Node::new("wine.save", Role::Button, "Speichern").with_states(StateSet::FOCUSABLE),
            Some("wine.dlg"),
        );
        self.add(
            Node::new("wine.cancel", Role::Button, "Abbrechen").with_states(StateSet::FOCUSABLE),
            Some("wine.dlg"),
        );
        self.dialog_open = true;
        self.order[0] = ["wine.name", "wine.utf8", "wine.save", "wine.cancel"]
            .map(id)
            .to_vec();

        // --- Linux-Anwendung über AT-SPI ---
        self.add(Node::new("gtk", Role::Application, "Dateien (GTK)"), None);
        self.add(
            Node::new("gtk.win", Role::Window, "Persönlicher Ordner"),
            Some("gtk"),
        );
        self.add(
            Node::new("gtk.list", Role::List, "Dateien"),
            Some("gtk.win"),
        );
        for (i, name) in ["Dokumente", "Musik", "sftpc", "tcap"].iter().enumerate() {
            self.add(
                Node::new(format!("gtk.item{i}"), Role::ListItem, *name)
                    .with_states(StateSet::FOCUSABLE | StateSet::COLLAPSED)
                    .with_description("Ordner"),
                Some("gtk.list"),
            );
        }
        self.order[1] = (0..4).map(|i| id(&format!("gtk.item{i}"))).collect();

        // --- Webseite in Firefox ---
        self.add(Node::new("ff", Role::Application, "Firefox"), None);
        self.add(
            Node::new(
                "ff.win",
                Role::Window,
                "Janus – Projektseite – Mozilla Firefox",
            ),
            Some("ff"),
        );
        self.add(
            Node::new("ff.doc", Role::Document, "Janus – Projektseite")
                .with_states(StateSet::FOCUSABLE),
            Some("ff.win"),
        );
        self.add(
            Node::new("ff.h1", Role::Heading, "")
                .with_text("Janus")
                .with_level(1),
            Some("ff.doc"),
        );
        self.add(
            Node::new("ff.p1", Role::Text, "").with_text(
                "Ein Screenreader für Linux und Windows, inspiriert von \u{FFFC} und \u{FFFC}.",
            ),
            Some("ff.doc"),
        );
        self.add(
            Node::new("ff.a1", Role::Link, "")
                .with_text("Verbatim")
                .with_states(StateSet::FOCUSABLE),
            Some("ff.p1"),
        );
        self.add(
            Node::new("ff.a2", Role::Link, "")
                .with_text("Odilia")
                .with_states(StateSet::FOCUSABLE),
            Some("ff.p1"),
        );
        self.add(
            Node::new("ff.h2", Role::Heading, "")
                .with_text("Funktionen")
                .with_level(2),
            Some("ff.doc"),
        );
        self.add(Node::new("ff.list", Role::List, ""), Some("ff.doc"));
        for (i, t) in [
            "Lesemodus mit Schnellnavigation",
            "Braille über BRLTTY",
            "Wine-Brücke (geplant)",
        ]
        .iter()
        .enumerate()
        {
            self.add(
                Node::new(format!("ff.li{i}"), Role::ListItem, "").with_text(*t),
                Some("ff.list"),
            );
        }
        self.add(
            Node::new("ff.h3", Role::Heading, "")
                .with_text("Suche")
                .with_level(2),
            Some("ff.doc"),
        );
        self.add(
            Node::new("ff.q", Role::Edit, "Suchbegriff").with_states(StateSet::FOCUSABLE),
            Some("ff.doc"),
        );
        self.add(
            Node::new("ff.go", Role::Button, "Suchen").with_states(StateSet::FOCUSABLE),
            Some("ff.doc"),
        );
        self.order[2] = ["ff.doc", "ff.a1", "ff.a2", "ff.q", "ff.go"]
            .map(id)
            .to_vec();

        self.app = 0;
        self.pos = [0, 0, 0];
        self.focus_current();
    }

    fn focus_current(&self) {
        let list = &self.order[self.app];
        if let Some(n) = list.get(self.pos[self.app]) {
            self.send(Event::FocusChanged(n.clone()));
        }
    }

    fn key(&mut self, k: AppKey) {
        let len = self.order[self.app].len().max(1);
        match k {
            AppKey::Tab => {
                self.pos[self.app] = (self.pos[self.app] + 1) % len;
                self.focus_current();
            }
            AppKey::ShiftTab => {
                self.pos[self.app] = (self.pos[self.app] + len - 1) % len;
                self.focus_current();
            }
            AppKey::SwitchTo(n) => {
                self.app = n % 3;
                self.focus_current();
            }
            AppKey::AltTab => {
                self.app = (self.app + 1) % 3;
                self.focus_current();
            }
            AppKey::Space => {
                if let Some(n) = self.order[self.app].get(self.pos[self.app]).cloned() {
                    self.activate(&n);
                }
            }
        }
    }

    fn activate(&mut self, n: &NodeId) {
        match n.0.as_str() {
            "wine.utf8" => {
                self.utf8 = !self.utf8;
                self.send(Event::StateChanged {
                    id: n.clone(),
                    state: StateSet::CHECKED,
                    enabled: self.utf8,
                });
            }
            "wine.save" | "wine.cancel" if self.dialog_open => {
                let saved = n.0 == "wine.save";
                self.dialog_open = false;
                self.send(Event::NodeRemoved(id("wine.dlg")));
                if saved {
                    self.send(Event::Announcement {
                        text: "Datei gespeichert".into(),
                        important: false,
                    });
                }
                self.order[0] = vec![id("wine.doc")];
                self.pos[0] = 0;
                self.focus_current();
            }
            "ff.a1" | "ff.a2" => {
                let name = if n.0 == "ff.a1" { "Verbatim" } else { "Odilia" };
                self.send(Event::Announcement {
                    text: format!("Link geöffnet: {name}"),
                    important: false,
                });
            }
            "ff.go" => self.send(Event::Announcement {
                text: "Suche gestartet".into(),
                important: false,
            }),
            s if s.starts_with("gtk.item") => {
                self.send(Event::StateChanged {
                    id: n.clone(),
                    state: StateSet::EXPANDED,
                    enabled: true,
                });
            }
            _ => self.send(Event::Announcement {
                text: "Keine Aktion verfügbar".into(),
                important: false,
            }),
        }
    }
}

#[derive(Clone, Default)]
pub struct SimBackend {
    model: Arc<Mutex<Model>>,
}

impl SimBackend {
    pub fn new() -> Self {
        Self::default()
    }

    /// Schickt einen Tastendruck an die simulierte Anwendung.
    pub fn app_key(&self, k: AppKey) {
        self.model.lock().expect("Model vergiftet").key(k);
    }
}

impl AccessibilityBackend for SimBackend {
    fn name(&self) -> &str {
        "Simulation"
    }

    fn start(&mut self, tx: Sender<Input>) -> Result<(), BoxError> {
        let mut m = self.model.lock().map_err(|_| "Model vergiftet")?;
        m.tx = Some(tx);
        m.build();
        Ok(())
    }

    fn perform(&mut self, action: &Action) -> Result<(), BoxError> {
        let mut m = self.model.lock().map_err(|_| "Model vergiftet")?;
        match action {
            Action::Activate(n) => m.activate(n),
            Action::Focus(n) => {
                let app = m.app;
                if let Some(i) = m.order[app].iter().position(|x| x == n) {
                    m.pos[app] = i;
                }
                m.send(Event::FocusChanged(n.clone()));
            }
            // Die Simulation kennt ihren ganzen Baum schon.
            Action::LoadSubtree(n) | Action::ReloadSubtree(n) => {
                m.send(Event::SubtreeLoaded(n.clone()))
            }
            // Die Simulation schickt ihren Baum vollständig; angefragt werden
            // nur Blätter, und die haben keine Kinder.
            Action::LoadChildren(n) => m.send(Event::ChildrenChanged {
                parent: n.clone(),
                children: Vec::new(),
            }),
            Action::SetCaret(..) | Action::GetExtents(_) => {}
            Action::TypeText(t) => println!("[Eingabe] {t}"),
        }
        Ok(())
    }
}

/// Durchgereichte Tasten landen in der simulierten Anwendung.
pub struct SimKeySink {
    sim: SimBackend,
    shift: bool,
    alt: bool,
}

impl SimKeySink {
    pub fn new(sim: SimBackend) -> Self {
        SimKeySink {
            sim,
            shift: false,
            alt: false,
        }
    }
}

impl KeySink for SimKeySink {
    fn forward(&mut self, c: u16, value: i32) -> Result<(), BoxError> {
        let down = value != 0;
        match c {
            code::LEFTSHIFT | code::RIGHTSHIFT => self.shift = down,
            code::LEFTALT | code::RIGHTALT => self.alt = down,
            code::TAB if value == 1 => self.sim.app_key(if self.alt {
                AppKey::AltTab
            } else if self.shift {
                AppKey::ShiftTab
            } else {
                AppKey::Tab
            }),
            code::SPACE | code::ENTER if value == 1 => self.sim.app_key(AppKey::Space),
            _ => {}
        }
        Ok(())
    }
}

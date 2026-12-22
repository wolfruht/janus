//! Lesemodus (NVDA: Browse Mode) und Fokusmodus für Webseiten und Dokumente.
//!
//! Sobald der Fokus in einem Dokument landet (Firefox, Chromium, Thunderbird,
//! LibreOffice-Hilfe …), lädt Janus den ganzen Teilbaum und baut daraus einen
//! **virtuellen Puffer**: eine Liste von Zeilen, so wie man sie lesen würde.
//! Links, Grafiken und Formularfelder stehen mitten im Text und sind als
//! "Elemente" markiert.
//!
//! * **Lesemodus**: Pfeiltasten lesen im Puffer, Einzeltasten springen
//!   (H Überschrift, K Link, F Formularfeld …), Eingabe aktiviert.
//! * **Fokusmodus**: alle Tasten gehen an die Seite. Er schaltet sich in
//!   Eingabefeldern von selbst ein; Escape oder Janus+Leertaste führt zurück.

use crate::effect::{Action, Effect, Priority};
use crate::i18n::{describe_for_speech, describe_for_speech_opts};
use crate::keys::code;
use crate::reducer::State;
use crate::sounds::SoundConfig;
use crate::tree::{Node, NodeId, Role, StateSet, Tree};
use std::collections::HashMap;

const OBJ: char = '\u{FFFC}';

/// Ein markiertes Element in einer Zeile.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub node: NodeId,
    pub role: Role,
    pub level: Option<u8>,
    /// Zeichenbereich in der Zeile.
    pub start: usize,
    pub end: usize,
    /// Gehört die ganze Zeile zu diesem Element (Überschrift, Listeneintrag …)?
    pub whole: bool,
    /// Erster Eintrag einer Liste (für die Taste L).
    pub list_start: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub text: String,
    /// Block, aus dem die Zeile stammt.
    pub node: NodeId,
    pub items: Vec<Item>,
}

impl Line {
    fn len(&self) -> usize {
        self.text.chars().count()
    }
}

#[derive(Debug, Clone)]
pub struct Browse {
    pub doc: NodeId,
    pub lines: Vec<Line>,
    pub loaded: bool,
    pub dirty: bool,
    pub line: usize,
    pub col: usize,
    pub item: Option<usize>,
    pub focus_mode: bool,
    /// Fokusmodus wurde automatisch eingeschaltet (nicht per Janus+Leertaste).
    pub auto_focus: bool,
    /// Vom Benutzer erzwungen (Janus+Strg+Leertaste), z. B. für ein
    /// Fenster, das kein Dokument ist. Bleibt, solange der Fokus darin ist.
    pub forced: bool,
    /// Bereichsweiser Lesemodus (Janus+Leertaste): nur dieser Bereich,
    /// z. B. eine Symbolleiste oder ein Dialog, nicht das ganze Fenster.
    pub region: bool,
    /// Nach dem Aufbau alles vorlesen (Janus+Strg+Leertaste).
    pub read_all: bool,
    /// Kleinere Bereiche, aus denen heraus vergrößert wurde (der letzte ist
    /// der nächstkleinere); für Janus+Umschalt+Leertaste.
    pub smaller: Vec<NodeId>,
    index: HashMap<NodeId, usize>,
}

impl Browse {
    fn new(doc: NodeId) -> Self {
        Browse {
            doc,
            lines: Vec::new(),
            loaded: false,
            dirty: false,
            line: 0,
            col: 0,
            item: None,
            focus_mode: false,
            auto_focus: false,
            forced: false,
            region: false,
            read_all: false,
            smaller: Vec::new(),
            index: HashMap::new(),
        }
    }
}

// ───────────────────────── Puffer bauen ─────────────────────────

struct Renderer<'a> {
    tree: &'a Tree,
    lines: Vec<Line>,
    cur: Option<Line>,
    last_list: Option<NodeId>,
}

fn is_field(role: Role) -> bool {
    matches!(
        role,
        Role::Edit
            | Role::ComboBox
            | Role::CheckBox
            | Role::RadioButton
            | Role::Button
            | Role::Slider
            | Role::ProgressBar
    )
}

fn visible_text(t: &str) -> bool {
    t.chars().any(|c| !c.is_whitespace() && c != OBJ)
}

impl<'a> Renderer<'a> {
    fn line(&mut self, node: &NodeId) -> &mut Line {
        self.cur.get_or_insert_with(|| Line {
            text: String::new(),
            node: node.clone(),
            items: Vec::new(),
        })
    }

    fn flush(&mut self) {
        if let Some(l) = self.cur.take() {
            if visible_text(&l.text) || !l.items.is_empty() {
                self.lines.push(Line {
                    text: l.text.trim_end().to_string(),
                    ..l
                });
            }
        }
    }

    fn push_text(&mut self, node: &NodeId, s: &str) {
        self.line(node).text.push_str(s);
    }

    /// Fügt ein Element mit Text ein und markiert es.
    fn push_item(&mut self, owner: &NodeId, n: &Node, text: &str, whole: bool, list_start: bool) {
        let line = self.line(owner);
        if !whole && !line.text.is_empty() && !line.text.ends_with(' ') {
            line.text.push(' ');
        }
        let start = line.text.chars().count();
        line.text.push_str(text);
        let end = line.text.chars().count();
        line.items.push(Item {
            node: n.id.clone(),
            role: n.role,
            level: n.level,
            start,
            end,
            whole,
            list_start,
        });
    }

    fn block(&mut self, id: &NodeId) {
        let Some(n) = self.tree.get(id) else { return };
        if n.states.contains(StateSet::INVISIBLE) {
            return;
        }
        match n.role {
            r if is_field(r) => {
                self.flush();
                self.push_item(id, n, &describe_for_speech(n), true, false);
                self.flush();
            }
            Role::Image => {
                if !n.name.is_empty() {
                    self.flush();
                    self.push_item(id, n, &describe_for_speech(n), true, false);
                    self.flush();
                }
            }
            Role::Heading | Role::ListItem | Role::Link => {
                self.flush();
                let list_start = n.role == Role::ListItem && {
                    let first = self.last_list != n.parent;
                    self.last_list = n.parent.clone();
                    first
                };
                // Platzhalter-Element über die ganze Zeile; Ende wird nachgetragen.
                self.push_item(id, n, "", n.role != Role::Link, list_start);
                let idx = self.cur.as_ref().map_or(0, |l| l.items.len() - 1);
                self.content(id, n);
                if let Some(l) = self.cur.as_mut() {
                    let len = l.text.chars().count();
                    if let Some(it) = l.items.get_mut(idx) {
                        it.end = len;
                    }
                }
                self.flush();
            }
            Role::Table => {
                self.flush();
                // Tabellen-Element an die erste Zeile der Tabelle hängen.
                let before = self.lines.len();
                for c in &n.children {
                    self.block(c);
                }
                self.flush();
                if let Some(first) = self.lines.get_mut(before) {
                    first.items.insert(
                        0,
                        Item {
                            node: id.clone(),
                            role: Role::Table,
                            level: None,
                            start: 0,
                            end: first.text.chars().count(),
                            whole: true,
                            list_start: false,
                        },
                    );
                }
            }
            _ => {
                let has_text = n.text.as_deref().is_some_and(|t| !t.is_empty());
                if has_text {
                    self.flush();
                    self.content(id, n);
                    self.flush();
                } else if !n.children.is_empty() {
                    for c in &n.children {
                        self.block(c);
                    }
                } else if !n.name.is_empty()
                    && !matches!(n.role, Role::Pane | Role::Document | Role::Application)
                {
                    self.flush();
                    self.push_text(id, &n.name);
                    self.flush();
                }
            }
        }
    }

    /// Inhalt eines Blocks: Text mit eingebetteten Objekten, sonst Kinder, sonst Name.
    fn content(&mut self, owner: &NodeId, n: &Node) {
        match n.text.as_deref() {
            Some(t) if !t.is_empty() => {
                let mut kids = n.children.iter();
                for ch in t.chars() {
                    match ch {
                        OBJ => {
                            if let Some(c) = kids.next() {
                                self.inline(owner, c);
                            }
                        }
                        '\n' => {
                            self.flush();
                        }
                        c => self.push_text(owner, &c.to_string()),
                    }
                }
                // Kinder ohne Platzhalter im Text als eigene Blöcke.
                let rest: Vec<NodeId> = kids.cloned().collect();
                if !rest.is_empty() {
                    self.flush();
                    for c in &rest {
                        self.block(c);
                    }
                }
            }
            _ if !n.children.is_empty() => {
                for c in &n.children {
                    self.inline(owner, c);
                }
            }
            _ => {
                let name = n.name.clone();
                self.push_text(owner, &name);
            }
        }
    }

    /// Steht in der aktuellen Zeile schon sichtbarer Text?
    fn in_text(&self) -> bool {
        self.cur.as_ref().is_some_and(|l| visible_text(&l.text))
    }

    /// Kindobjekt mitten im Text.
    fn inline(&mut self, owner: &NodeId, id: &NodeId) {
        let Some(n) = self.tree.get(id) else { return };
        if n.states.contains(StateSet::INVISIBLE) {
            return;
        }
        // Behälter wie das Dokument selbst bestehen nur aus Platzhaltern; ihre
        // Formularfelder und Grafiken sind dann eigene Zeilen.
        if (is_field(n.role) || n.role == Role::Image) && !self.in_text() {
            self.flush();
            self.block(id);
            return;
        }
        match n.role {
            Role::Link => {
                let text = flat_text(self.tree, n);
                let text = if text.trim().is_empty() {
                    tr("Link", "link").to_string()
                } else {
                    text
                };
                self.push_item(owner, n, &text, false, false);
            }
            Role::Image => {
                if !n.name.is_empty() {
                    self.push_item(
                        owner,
                        n,
                        &format!("{} {}", tr("Grafik", "graphic"), n.name),
                        false,
                        false,
                    );
                }
            }
            r if is_field(r) => self.push_item(owner, n, &describe_for_speech(n), false, false),
            Role::Label | Role::Text if n.children.is_empty() => {
                let t = flat_text(self.tree, n);
                self.push_text(owner, &t);
            }
            _ => {
                // Blockelement mitten im Text (Absatz in einem Abschnitt …).
                self.flush();
                self.block(id);
            }
        }
    }
}

/// Text eines Knotens ohne Struktur (für Links und Beschriftungen).
fn flat_text(tree: &Tree, n: &Node) -> String {
    match n.text.as_deref() {
        Some(t) if !t.is_empty() => {
            let mut out = String::new();
            let mut kids = n.children.iter();
            for ch in t.chars() {
                if ch == OBJ {
                    if let Some(c) = kids.next().and_then(|c| tree.get(c)) {
                        let inner = flat_text(tree, c);
                        if inner.is_empty() && c.role == Role::Image {
                            out.push_str(&c.name);
                        } else {
                            out.push_str(&inner);
                        }
                    }
                } else {
                    out.push(ch);
                }
            }
            out
        }
        _ if !n.children.is_empty() => n
            .children
            .iter()
            .filter_map(|c| tree.get(c))
            .map(|c| flat_text(tree, c))
            .collect::<Vec<_>>()
            .join(" "),
        _ => n.name.clone(),
    }
}

/// Baut die Zeilen eines Dokuments.
pub fn build(tree: &Tree, doc: &NodeId) -> Vec<Line> {
    let mut r = Renderer {
        tree,
        lines: Vec::new(),
        cur: None,
        last_list: None,
    };
    if let Some(d) = tree.get(doc) {
        if d.text.as_deref().is_some_and(|t| !t.is_empty()) {
            r.content(doc, d);
        } else {
            for c in &d.children {
                r.block(c);
            }
        }
    }
    r.flush();
    r.lines
}

fn build_index(lines: &[Line]) -> HashMap<NodeId, usize> {
    let mut idx = HashMap::new();
    for (i, l) in lines.iter().enumerate() {
        idx.entry(l.node.clone()).or_insert(i);
        for it in &l.items {
            idx.entry(it.node.clone()).or_insert(i);
        }
    }
    idx
}

// ───────────────────────── Sprache ─────────────────────────

fn heading_prefix(level: Option<u8>) -> String {
    match level {
        Some(l) => format!("{} {l}", tr("Überschrift Ebene", "heading level")),
        None => tr("Überschrift", "heading").into(),
    }
}

/// Text einer Zeile zum Vorlesen, mit Rollen vor den Elementen.
pub fn line_speech(line: &Line) -> String {
    line_speech_opts(line, &|_| false)
}

/// Wie [`line_speech`]; `omit` sagt, welche Rollennamen ein Ton ersetzt.
fn line_speech_opts(line: &Line, omit: &dyn Fn(Role) -> bool) -> String {
    let chars: Vec<char> = line.text.chars().collect();
    let mut out = String::new();
    for it in line.items.iter().filter(|i| i.whole) {
        match it.role {
            Role::Heading if omit(Role::Heading) => {
                if let Some(l) = it.level {
                    out.push_str(&format!("{} {l}, ", tr("Ebene", "level")));
                }
            }
            Role::Heading => out.push_str(&format!("{}, ", heading_prefix(it.level))),
            Role::Table if omit(Role::Table) => {}
            Role::Table => out.push_str(tr("Tabelle, ", "table, ")),
            Role::ListItem if it.list_start => out.push_str(tr("Liste, ", "list, ")),
            _ => {}
        }
    }
    for (i, c) in chars.iter().enumerate() {
        for it in line.items.iter().filter(|it| !it.whole && it.start == i) {
            if it.role == Role::Link {
                out.push_str(tr("Link ", "link "));
            }
        }
        out.push(*c);
    }
    if !visible_text(&out) {
        tr("leer", "blank").into()
    } else {
        out
    }
}

fn item_speech(line: &Line, it: &Item, omit: &dyn Fn(Role) -> bool) -> String {
    if it.whole {
        return line_speech_opts(line, omit);
    }
    let text: String = line
        .text
        .chars()
        .skip(it.start)
        .take(it.end - it.start)
        .collect();
    match it.role {
        Role::Link if omit(Role::Link) => text,
        Role::Link => format!("{} {text}", tr("Link", "link")),
        _ => text,
    }
}

use crate::i18n::{char_name, tr};

// ───────────────────────── Zustandswechsel ─────────────────────────

fn editable(n: &Node) -> bool {
    matches!(n.role, Role::Edit | Role::ComboBox | Role::Terminal)
        && !n.states.contains(StateSet::READ_ONLY)
}

/// Im Lesemodus und der Puffer ist bereit?
pub fn is_reading(state: &State) -> bool {
    state
        .browse
        .as_ref()
        .is_some_and(|b| b.loaded && !b.focus_mode)
}

pub fn is_focus_mode(state: &State) -> bool {
    state.browse.as_ref().is_some_and(|b| b.focus_mode)
}

fn mode_effects(focus_mode: bool) -> Vec<Effect> {
    vec![
        Effect::Sound(if focus_mode {
            "focus-mode"
        } else {
            "browse-mode"
        }),
        Effect::Speak {
            text: if focus_mode {
                tr("Fokusmodus", "Focus mode")
            } else {
                tr("Lesemodus", "Browse mode")
            }
            .into(),
            priority: Priority::Normal,
        },
    ]
}

/// Escape im Fokusmodus.
pub fn to_reading(state: &mut State) -> Vec<Effect> {
    let Some(b) = state.browse.as_mut() else {
        return vec![];
    };
    b.focus_mode = false;
    b.auto_focus = false;
    mode_effects(false)
}

/// Janus+Leertaste, überall gleich: Im Lesemodus des ganzen Dokuments geht
/// es in den Fokusmodus (wie gewohnt). Aus dem Fokusmodus (oder ohne
/// Lesemodus) kommt der kleinste Bereich um den Fokus, jeder weitere Druck
/// nimmt den nächstgrößeren – über das ganze Dokument bis zum ganzen
/// Fenster –, danach geht es zurück in den Fokusmodus.
pub fn toggle(state: &mut State) -> Vec<Effect> {
    match state.browse.as_mut() {
        Some(b) if b.region && !b.focus_mode => region(state),
        Some(b) if b.focus_mode => region(state),
        Some(b) => {
            b.focus_mode = true;
            b.auto_focus = false;
            mode_effects(true)
        }
        None => region(state),
    }
}

/// Janus+Umschalt+Leertaste: zurück zum nächstkleineren Bereich. Ohne
/// Bereich: der kleinste Bereich um den Fokus.
pub fn smaller_region(state: &mut State) -> Vec<Effect> {
    let Some(b) = state.browse.as_ref().filter(|b| b.region && !b.focus_mode) else {
        return region(state);
    };
    let mut smaller = b.smaller.clone();
    match smaller.pop() {
        Some(root) if state.tree.get(&root).is_some() => open_region(state, root, smaller),
        _ => vec![Effect::Speak {
            text: tr("Kleinster Bereich", "Smallest region").into(),
            priority: Priority::Interrupt,
        }],
    }
}

/// Größer geht es nicht mehr: den Bereich verlassen und in den Fokusmodus.
/// Liegt der Fokus in einem Dokument, kommt dessen Puffer zurück, im
/// Fokusmodus.
fn end_region(state: &mut State) -> Vec<Effect> {
    state.browse = None;
    let mut fx = vec![Effect::StopSpeech];
    if let Some(focus) = state.focus.clone() {
        fx.extend(on_focus(state, &focus));
        if let Some(b) = state.browse.as_mut() {
            b.focus_mode = true;
            b.auto_focus = false;
        }
    }
    fx.retain(|e| !matches!(e, Effect::Sound(_)));
    fx.extend(mode_effects(true));
    fx
}

/// Lesemodus von Hand erzwingen (Janus+Strg+Leertaste): für das
/// Dokument um den Fokus oder, wenn es keines gibt, für das ganze Fenster.
/// So lassen sich auch Dialoge, Hilfefenster oder Programme lesen, die Janus
/// nicht als Dokument erkennt.
pub fn force(state: &mut State) -> Vec<Effect> {
    let Some(focus) = state.focus.clone() else {
        return vec![Effect::Speak {
            text: tr("Kein Fokus", "No focus").into(),
            priority: Priority::Interrupt,
        }];
    };
    let root = state
        .tree
        .document_of(&focus)
        .or_else(|| state.tree.window_of(&focus))
        .or_else(|| state.tree.application_of(&focus))
        .map(|n| n.id.clone())
        .unwrap_or(focus);
    let mut b = Browse::new(root.clone());
    b.forced = true;
    b.read_all = true;
    state.browse = Some(b);
    vec![
        Effect::Sound("browse-mode"),
        Effect::Speak {
            text: tr("Lesemodus wird aufgebaut", "Building browse mode").into(),
            priority: Priority::Interrupt,
        },
        Effect::Platform(Action::ReloadSubtree(root)),
    ]
}

/// Rollen, die einen eigenen Bereich bilden (bereichsweiser Lesemodus).
/// Unbenannte Fensterbereiche zählen nicht, das sind meist nur Layout-Kästen.
fn is_region(n: &Node) -> bool {
    match n.role {
        Role::ToolBar
        | Role::List
        | Role::Tree
        | Role::Table
        | Role::TabList
        | Role::MenuBar
        | Role::Menu
        | Role::Document
        | Role::Dialog
        | Role::Window => true,
        Role::Pane => !n.name.trim().is_empty(),
        _ => false,
    }
}

/// Bereichsweiser Lesemodus (Janus+Leertaste außerhalb von Dokumenten): liest nur den Bereich
/// um den Fokus bzw. die aktuelle Zeile, z. B. eine Symbolleiste, eine Liste
/// oder einen Dialog. Nochmal drücken nimmt den nächstgrößeren Bereich, nach
/// dem ganzen Fenster geht es zurück in den Fokusmodus.
pub fn region(state: &mut State) -> Vec<Effect> {
    let current = state.browse.as_ref().filter(|b| b.region && !b.focus_mode);
    let widening = current.is_some();
    // Beim Vergrößern merken, woher es kam (für Janus+Umschalt+Leertaste).
    let smaller = current
        .map(|b| {
            let mut v = b.smaller.clone();
            v.push(b.doc.clone());
            v
        })
        .unwrap_or_default();
    let start = match current {
        // Schon bereichsweise: beim Elternteil des Bereichs weitersuchen.
        Some(b) => {
            let at_top = state
                .tree
                .get(&b.doc)
                .is_some_and(|n| matches!(n.role, Role::Window | Role::Application));
            match state.tree.parent(&b.doc).cloned() {
                Some(p) if !at_top => Some(p),
                _ => None,
            }
        }
        None if is_reading(state) => state.browse.as_ref().and_then(|b| {
            let line = b.lines.get(b.line)?;
            Some(
                b.item
                    .and_then(|i| line.items.get(i))
                    .or_else(|| line.items.first())
                    .map_or(line.node.clone(), |i| i.node.clone()),
            )
        }),
        None => state.navigator.clone().or_else(|| state.focus.clone()),
    };
    let Some(start) = start else {
        if widening {
            return end_region(state);
        }
        return vec![
            Effect::Sound("error"),
            Effect::Speak {
                text: tr("Kein Fokus", "No focus").into(),
                priority: Priority::Interrupt,
            },
        ];
    };
    // Vom Startpunkt nach oben bis zum ersten Bereich; spätestens das Fenster.
    let mut cur = Some(start.clone());
    let mut root = None;
    while let Some(id) = cur {
        match state.tree.get(&id) {
            Some(n) if is_region(n) || n.role == Role::Application => {
                root = Some(id);
                break;
            }
            Some(_) => cur = state.tree.parent(&id).cloned(),
            None => break,
        }
    }
    let Some(root) = root else {
        return vec![
            Effect::Sound("error"),
            Effect::Speak {
                text: tr("Kein Bereich gefunden", "No region found").into(),
                priority: Priority::Interrupt,
            },
        ];
    };
    open_region(state, root, smaller)
}

/// Lesemodus für genau diesen Bereich aufbauen.
fn open_region(state: &mut State, root: NodeId, smaller: Vec<NodeId>) -> Vec<Effect> {
    let name = state
        .tree
        .get(&root)
        .map(describe_for_speech)
        .unwrap_or_default();
    let mut b = Browse::new(root.clone());
    b.forced = true;
    b.region = true;
    b.smaller = smaller;
    state.browse = Some(b);
    vec![
        Effect::Sound("browse-mode"),
        Effect::StopSpeech,
        Effect::Speak {
            text: format!("{}: {name}", tr("Bereich", "Region")),
            priority: Priority::Interrupt,
        },
        Effect::Platform(Action::ReloadSubtree(root)),
    ]
}

/// Puffer neu aufbauen (Janus+F5), z. B. wenn sich die Seite geändert hat und
/// Janus es nicht mitbekommen hat. Alles wird frisch vom Programm gelesen.
pub fn refresh(state: &mut State) -> Vec<Effect> {
    match state.browse.as_mut() {
        Some(b) => {
            let root = b.doc.clone();
            b.loaded = false;
            vec![
                Effect::Speak {
                    text: tr("Puffer wird neu aufgebaut", "Rebuilding buffer").into(),
                    priority: Priority::Interrupt,
                },
                Effect::Platform(Action::ReloadSubtree(root)),
            ]
        }
        None => force(state),
    }
}

/// Wird nach jedem Fokuswechsel aufgerufen.
pub fn on_focus(state: &mut State, id: &NodeId) -> Vec<Effect> {
    // Ein erzwungener Lesemodus bleibt, solange der Fokus in seinem Bereich ist.
    let forced_root = state
        .browse
        .as_ref()
        .filter(|b| b.forced && state.tree.is_ancestor_or_self(&b.doc, id))
        .map(|b| b.doc.clone());
    let doc = forced_root.or_else(|| state.tree.document_of(id).map(|d| d.id.clone()));
    // Einstellung "Lesemodus beim Öffnen": Fenster ohne Dokument bekommen
    // einen Lesemodus fürs ganze Fenster, sobald man hineinkommt.
    let (doc, opened) = match doc {
        Some(d) => (Some(d), false),
        None if state.settings.general.browse_on_open => (
            state
                .tree
                .window_of(id)
                .or_else(|| state.tree.application_of(id))
                .map(|n| n.id.clone()),
            true,
        ),
        None => (None, false),
    };
    let Some(doc) = doc else {
        state.browse = None;
        return vec![];
    };
    let forced = opened
        || state
            .browse
            .as_ref()
            .is_some_and(|b| b.forced && b.doc == doc);
    // In einem erzwungenen Lesemodus gehören Menüs in den Fokusmodus, sonst
    // kämen die Pfeiltasten nicht im Menü an.
    let is_editable = state
        .tree
        .get(id)
        .is_some_and(|n| editable(n) || (forced && matches!(n.role, Role::Menu | Role::MenuItem)));
    let mut fx = Vec::new();
    match state.browse.as_mut() {
        Some(b) if b.doc == doc => {
            if is_editable && !b.focus_mode {
                b.focus_mode = true;
                b.auto_focus = true;
                fx.push(Effect::Sound("focus-mode"));
            } else if !is_editable && b.focus_mode && b.auto_focus {
                b.focus_mode = false;
                b.auto_focus = false;
                fx.push(Effect::Sound("browse-mode"));
            }
            sync_cursor(state, id);
        }
        _ => {
            let mut b = Browse::new(doc.clone());
            b.focus_mode = is_editable;
            b.auto_focus = is_editable;
            b.forced = opened;
            state.browse = Some(b);
            fx.push(Effect::Platform(Action::LoadSubtree(doc)));
        }
    }
    fx
}

/// Das Backend hat den Teilbaum geladen.
pub fn on_subtree_loaded(state: &mut State, id: &NodeId) -> Vec<Effect> {
    let Some(b) = state.browse.as_mut() else {
        return vec![];
    };
    if &b.doc != id {
        return vec![];
    }
    let refreshed = !b.lines.is_empty();
    let keep_line = b.line;
    b.lines = build(&state.tree, id);
    b.index = build_index(&b.lines);
    b.loaded = true;
    b.dirty = false;
    let headings = count(&b.lines, |i| i.role == Role::Heading);
    let links = count(&b.lines, |i| i.role == Role::Link);
    let fields = count(&b.lines, |i| is_field(i.role));
    if refreshed {
        // Beim Neuaufbau an der alten Stelle weiterlesen.
        let b = state.browse.as_mut().expect("eben geprüft");
        b.line = keep_line.min(b.lines.len().saturating_sub(1));
    } else if let Some(f) = state.focus.clone() {
        sync_cursor(state, &f);
    }
    let b = state.browse.as_ref().expect("eben geprüft");
    if b.region && !refreshed {
        // Bereich: Name kam schon, jetzt nur die erste Zeile.
        return speak_line_fx(state)
            .into_iter()
            .filter(|e| !matches!(e, Effect::StopSpeech))
            .map(|e| match e {
                Effect::Speak { text, .. } => Effect::Speak {
                    text,
                    priority: Priority::Normal,
                },
                e => e,
            })
            .collect();
    }
    let read_all = std::mem::take(&mut state.browse.as_mut().expect("eben geprüft").read_all);
    // "Lesemodus beim Öffnen", aber der Fokus steht in einem Eingabefeld
    // oder Terminal (Fokusmodus): leise aufbauen, man tippt ja gerade.
    let b = state.browse.as_ref().expect("eben geprüft");
    if b.forced && b.focus_mode && b.auto_focus && !read_all && !refreshed {
        return vec![];
    }
    let mut fx: Vec<Effect> = state
        .sounds
        .has("page-loaded")
        .then_some(Effect::Sound("page-loaded"))
        .into_iter()
        .collect();
    fx.push(Effect::Speak {
        text: format!(
            "{}, {}, {}",
            plural(
                headings,
                tr("Überschrift", "heading"),
                tr("Überschriften", "headings")
            ),
            plural(links, tr("Link", "link"), tr("Links", "links")),
            plural(
                fields,
                tr("Formularfeld", "form field"),
                tr("Formularfelder", "form fields")
            )
        ),
        priority: Priority::Normal,
    });
    if read_all && !refreshed {
        // Janus+Strg+Leertaste: alles von oben vorlesen, der Cursor steht
        // am Anfang. Strg hält die Sprache wie immer an.
        let b = state.browse.as_mut().expect("eben geprüft");
        b.line = 0;
        b.col = 0;
        b.item = None;
        let omit = |r: Role| state.sounds.omit_role(r);
        let b = state.browse.as_ref().expect("eben geprüft");
        let texts: Vec<String> = b
            .lines
            .iter()
            .map(|l| line_speech_opts(l, &omit))
            .filter(|t| !t.trim().is_empty())
            .collect();
        // In Häppchen zu 20 Zeilen, damit lange Seiten die Sprachausgabe
        // nicht mit tausend Einzelnachrichten fluten.
        fx.extend(texts.chunks(20).map(|c| Effect::Speak {
            text: c.join("\n"),
            priority: Priority::Normal,
        }));
    }
    fx
}

fn plural(n: usize, one: &str, many: &str) -> String {
    match n {
        0 => format!("{} {many}", tr("keine", "no")),
        1 => format!("1 {one}"),
        n => format!("{n} {many}"),
    }
}

fn count(lines: &[Line], f: impl Fn(&Item) -> bool) -> usize {
    lines.iter().flat_map(|l| &l.items).filter(|i| f(i)).count()
}

/// Ändert sich etwas im Dokument, muss der Puffer neu gebaut werden.
pub fn mark_dirty(state: &mut State, id: &NodeId) {
    if let Some(b) = state.browse.as_mut() {
        if b.loaded && state.tree.is_ancestor_or_self(&b.doc, id) {
            b.dirty = true;
        }
    }
}

fn ensure_fresh(state: &mut State) {
    let Some(b) = state.browse.as_mut() else {
        return;
    };
    if !b.dirty {
        return;
    }
    let keep = b.lines.get(b.line).map(|l| l.node.clone());
    b.lines = build(&state.tree, &b.doc);
    b.index = build_index(&b.lines);
    b.dirty = false;
    b.item = None;
    b.line = keep
        .and_then(|k| b.index.get(&k).copied())
        .unwrap_or(b.line)
        .min(b.lines.len().saturating_sub(1));
    b.col = b.col.min(b.lines.get(b.line).map_or(0, Line::len));
}

/// Setzt den Lesecursor auf die Zeile des Fokus.
fn sync_cursor(state: &mut State, id: &NodeId) {
    let Some(b) = state.browse.as_mut() else {
        return;
    };
    if !b.loaded {
        return;
    }
    if id == &b.doc {
        // Fokus auf dem Dokument selbst (Seite geladen): an den Anfang.
        b.line = 0;
        b.col = 0;
        b.item = None;
        return;
    }
    let mut cur = Some(id.clone());
    while let Some(c) = cur {
        if let Some(&l) = b.index.get(&c) {
            b.line = l;
            b.item = b.lines[l].items.iter().position(|i| i.node == c);
            b.col = b.item.map_or(0, |i| b.lines[l].items[i].start);
            return;
        }
        cur = state.tree.parent(&c).cloned();
    }
}

// ───────────────────────── Navigation ─────────────────────────

fn speak_line_fx(state: &mut State) -> Vec<Effect> {
    let Some(b) = state.browse.as_ref() else {
        return vec![];
    };
    let Some(line) = b.lines.get(b.line) else {
        return vec![Effect::Speak {
            text: tr("leer", "blank").into(),
            priority: Priority::Interrupt,
        }];
    };
    let cfg: &SoundConfig = &state.sounds;
    let omit = |r: Role| cfg.omit_role(r);
    let current = b.item.and_then(|i| line.items.get(i));
    // Ton für das Element unter dem Cursor bzw. das Element, dem die Zeile gehört.
    let sound_item = current.or_else(|| line.items.iter().find(|i| i.whole));
    let sound = sound_item.and_then(|it| cfg.role_sound(it.role));
    let field_item = sound_item.filter(|it| is_field(it.role) && (it.whole || current.is_some()));
    let text = match (
        field_item,
        field_item.and_then(|it| state.tree.get(&it.node)),
    ) {
        // Formularfelder frisch aus dem Baum beschreiben (Wert, Zustand, ggf. ohne Rolle).
        (Some(it), Some(n)) => describe_for_speech_opts(n, omit(it.role)),
        _ => match current {
            Some(it) => item_speech(line, it, &omit),
            None => line_speech_opts(line, &omit),
        },
    };
    let mut fx = vec![Effect::StopSpeech];
    fx.extend(sound.map(Effect::Sound));
    fx.push(Effect::Speak {
        text,
        priority: Priority::Interrupt,
    });
    fx.extend(braille_line(state));
    fx
}

fn braille_line(state: &mut State) -> Vec<Effect> {
    let Some(b) = state.browse.as_ref() else {
        return vec![];
    };
    let text = b
        .lines
        .get(b.line)
        .map(|l| l.text.clone())
        .unwrap_or_default();
    let col = b.col;
    state.braille_cursor = None;
    state.braille_caret = None;
    state.braille_text = text;
    let cells = state.braille_cells;
    if cells == 0 {
        return vec![];
    }
    state.braille_offset = (col / cells) * cells;
    let window: String = state
        .braille_text
        .chars()
        .skip(state.braille_offset)
        .take(cells)
        .collect();
    vec![Effect::Braille {
        text: window,
        cursor: Some(col - state.braille_offset),
    }]
}

/// Aktuelle Zeile vorlesen (Janus+Pfeil hoch).
pub fn read_line(state: &mut State) -> Option<Vec<Effect>> {
    if !is_reading(state) {
        return None;
    }
    ensure_fresh(state);
    Some(speak_line_fx(state))
}

fn move_line(state: &mut State, delta: isize) -> Vec<Effect> {
    let b = state.browse.as_mut().expect("is_reading geprüft");
    let n = b.lines.len() as isize;
    let target = b.line as isize + delta;
    if n == 0 || (delta > 0 && b.line as isize >= n - 1) || (delta < 0 && b.line == 0) {
        let edge = match (delta > 0, b.region) {
            (true, false) => tr("Ende", "bottom"),
            (false, false) => tr("Anfang", "top"),
            (true, true) => tr("Ende des Bereichs", "end of region"),
            (false, true) => tr("Anfang des Bereichs", "start of region"),
        };
        return vec![
            Effect::Sound("edge"),
            Effect::Speak {
                text: edge.into(),
                priority: Priority::Interrupt,
            },
        ];
    }
    b.line = target.clamp(0, n - 1) as usize;
    b.col = 0;
    b.item = None;
    speak_line_fx(state)
}

fn move_char(state: &mut State, delta: isize) -> Vec<Effect> {
    let b = state.browse.as_mut().expect("is_reading geprüft");
    let (lo, hi) = (0, b.lines.len().saturating_sub(1));
    let len = b.lines.get(b.line).map_or(0, Line::len);
    let target = b.col as isize + delta;
    if target < 0 {
        // An den Anfang der vorigen Zeile springen wie NVDA: hier einfach Zeile wechseln.
        if b.line <= lo {
            return vec![Effect::Sound("edge")];
        }
        b.line -= 1;
        b.col = b.lines[b.line].len();
        b.item = None;
        return vec![Effect::Speak {
            text: tr("Zeilenende", "end of line").into(),
            priority: Priority::Interrupt,
        }];
    }
    if target as usize >= len {
        if b.line >= hi {
            return vec![Effect::Sound("edge")];
        }
        b.line += 1;
        b.col = 0;
        b.item = None;
        let c = b.lines[b.line].text.chars().next().unwrap_or(' ');
        let mut fx = vec![Effect::Speak {
            text: char_name(c),
            priority: Priority::Interrupt,
        }];
        fx.extend(braille_line(state));
        return fx;
    }
    b.col = target as usize;
    b.item = None;
    let c = b.lines[b.line].text.chars().nth(b.col).unwrap_or(' ');
    let mut fx = vec![
        Effect::StopSpeech,
        Effect::Speak {
            text: char_name(c),
            priority: Priority::Interrupt,
        },
    ];
    fx.extend(braille_line(state));
    fx
}

/// Schnellnavigation: Ziel suchen und hinspringen.
fn jump(state: &mut State, back: bool, what: &str, pred: impl Fn(&Item) -> bool) -> Vec<Effect> {
    let pred = |_l: usize, it: &Item| pred(it);
    let b = state.browse.as_mut().expect("is_reading geprüft");
    let (line, col, item) = (b.line, b.col, b.item);
    let is_after = |l: usize, j: usize, it: &Item| -> bool {
        match item {
            Some(i) => (l, j) > (line, i),
            None => l > line || (l == line && !it.whole && it.start > col),
        }
    };
    let is_before = |l: usize, j: usize, it: &Item| -> bool {
        match item {
            Some(i) => (l, j) < (line, i),
            None => l < line || (l == line && !it.whole && it.start < col),
        }
    };
    let mut found: Option<(usize, usize)> = None;
    if back {
        'outer: for l in (0..b.lines.len()).rev() {
            for (j, it) in b.lines[l].items.iter().enumerate().rev() {
                if is_before(l, j, it) && pred(l, it) {
                    found = Some((l, j));
                    break 'outer;
                }
            }
        }
    } else {
        'outer2: for l in 0..b.lines.len() {
            for (j, it) in b.lines[l].items.iter().enumerate() {
                if is_after(l, j, it) && pred(l, it) {
                    found = Some((l, j));
                    break 'outer2;
                }
            }
        }
    }
    match found {
        Some((l, j)) => {
            b.line = l;
            b.item = Some(j);
            b.col = b.lines[l].items[j].start;
            speak_line_fx(state)
        }
        None => vec![
            Effect::Sound("edge"),
            Effect::Speak {
                text: not_found(what, back),
                priority: Priority::Interrupt,
            },
        ],
    }
}

/// "Kein weiterer Link", "Keine vorherige Überschrift", "Kein weiteres Eingabefeld".
/// Englisch: "No next link", "No previous heading".
fn not_found(what: &str, back: bool) -> String {
    if crate::i18n::language() == crate::i18n::Lang::En {
        let dir = if back { "previous" } else { "next" };
        return format!("No {dir} {}", noun_en(what));
    }
    let first = what.split_whitespace().next().unwrap_or(what);
    let (art, adj) = match first {
        "Link" | "Schalter" | "Auswahlschalter" | "Listeneintrag" => ("Kein", "er"),
        "Formularfeld" | "Eingabefeld" | "Kontrollfeld" => ("Kein", "es"),
        _ => ("Keine", "e"),
    };
    let word = if back { "vorherig" } else { "weiter" };
    format!("{art} {word}{adj} {what}")
}

/// Englischer Name einer Elementart der Schnellnavigation.
fn noun_en(what: &str) -> String {
    if let Some(level) = what.strip_prefix("Überschrift Ebene ") {
        return format!("heading level {level}");
    }
    match what {
        "Überschrift" => "heading",
        "Link" => "link",
        "Formularfeld" => "form field",
        "Schalter" => "button",
        "Eingabefeld" => "edit field",
        "Kontrollfeld" => "check box",
        "Auswahlschalter" => "radio button",
        "Ausklappliste" => "combo box",
        "Grafik" => "graphic",
        "Listeneintrag" => "list item",
        "Liste" => "list",
        "Tabelle" => "table",
        other => other,
    }
    .to_string()
}

/// Routing-Taste im Lesemodus: Cursor an Zeichen `col` der Zeile und das
/// Element dort aktivieren (Link öffnen, Schalter drücken, ins Feld).
pub fn route(state: &mut State, col: usize) -> Vec<Effect> {
    ensure_fresh(state);
    let Some(b) = state.browse.as_mut() else {
        return vec![];
    };
    let len = b.lines.get(b.line).map_or(0, Line::len);
    b.col = col.min(len.saturating_sub(1));
    b.item = None;
    activate(state)
}

fn activate(state: &mut State) -> Vec<Effect> {
    let b = state.browse.as_mut().expect("is_reading geprüft");
    let Some(line) = b.lines.get(b.line) else {
        return vec![];
    };
    let target = match b.item.and_then(|i| line.items.get(i)) {
        Some(it) => Some((it.node.clone(), it.role)),
        None => line
            .items
            .iter()
            .find(|it| !it.whole && it.start <= b.col && b.col < it.end)
            .or_else(|| line.items.iter().find(|it| it.role != Role::Table))
            .map(|it| (it.node.clone(), it.role)),
    };
    let (node, role) = target.unwrap_or((line.node.clone(), Role::Unknown));
    if matches!(role, Role::Edit | Role::ComboBox) {
        b.focus_mode = true;
        b.auto_focus = true;
        let mut fx = vec![Effect::Platform(Action::Focus(node))];
        fx.extend(mode_effects(true));
        fx
    } else {
        vec![Effect::Platform(Action::Activate(node))]
    }
}

/// Taste ohne Strg/Alt/Super im Lesemodus. `None` = nicht zuständig.
pub fn on_key(state: &mut State, c: u16, shift: bool) -> Option<Vec<Effect>> {
    ensure_fresh(state);
    let fx = match c {
        code::DOWN => move_line(state, 1),
        code::UP => move_line(state, -1),
        code::PAGEDOWN => move_line(state, 25),
        code::PAGEUP => move_line(state, -25),
        code::RIGHT => move_char(state, 1),
        code::LEFT => move_char(state, -1),
        code::HOME | code::END => {
            let b = state.browse.as_mut()?;
            b.col = if c == code::HOME {
                0
            } else {
                b.lines.get(b.line).map_or(0, |l| l.len().saturating_sub(1))
            };
            b.item = None;
            speak_line_fx(state)
        }
        code::ENTER | code::SPACE => activate(state),
        code::H => jump(state, shift, "Überschrift", |i| i.role == Role::Heading),
        n @ code::N1..=code::N6 => {
            let level = (n - code::N1 + 1) as u8;
            jump(
                state,
                shift,
                &format!("Überschrift Ebene {level}"),
                move |i| i.role == Role::Heading && i.level == Some(level),
            )
        }
        code::K => jump(state, shift, "Link", |i| i.role == Role::Link),
        code::F => jump(state, shift, "Formularfeld", |i| is_field(i.role)),
        code::B => jump(state, shift, "Schalter", |i| i.role == Role::Button),
        code::E => jump(state, shift, "Eingabefeld", |i| {
            matches!(i.role, Role::Edit | Role::ComboBox)
        }),
        code::X => jump(state, shift, "Kontrollfeld", |i| i.role == Role::CheckBox),
        code::R => jump(state, shift, "Auswahlschalter", |i| {
            i.role == Role::RadioButton
        }),
        code::C => jump(state, shift, "Ausklappliste", |i| i.role == Role::ComboBox),
        code::G => jump(state, shift, "Grafik", |i| i.role == Role::Image),
        code::I => jump(state, shift, "Listeneintrag", |i| i.role == Role::ListItem),
        code::L => jump(state, shift, "Liste", |i| {
            i.role == Role::ListItem && i.list_start
        }),
        code::T => jump(state, shift, "Tabelle", |i| i.role == Role::Table),
        _ => return None,
    };
    let mut fx = fx;
    if !matches!(c, code::ENTER | code::SPACE) {
        fx.extend(follow_focus(state));
    }
    Some(fx)
}

/// Bewegt diese Taste den Lesecursor (und damit ggf. den Fokus)?
pub fn is_nav_key(c: u16) -> bool {
    matches!(
        c,
        code::DOWN
            | code::UP
            | code::PAGEDOWN
            | code::PAGEUP
            | code::RIGHT
            | code::LEFT
            | code::HOME
            | code::END
            | code::H
            | code::K
            | code::F
            | code::B
            | code::E
            | code::X
            | code::R
            | code::C
            | code::G
            | code::I
            | code::L
            | code::T
            | code::LEFTSHIFT
            | code::RIGHTSHIFT
            | code::LEFTCTRL
            | code::RIGHTCTRL
    ) || (code::N1..=code::N6).contains(&c)
}

/// Strg+Pos1 / Strg+Ende im Lesemodus.
pub fn on_ctrl_key(state: &mut State, c: u16) -> Option<Vec<Effect>> {
    ensure_fresh(state);
    let b = state.browse.as_mut()?;
    let (lo, hi) = (0, b.lines.len().saturating_sub(1));
    b.line = if c == code::HOME { lo } else { hi };
    b.col = 0;
    b.item = None;
    let mut fx = speak_line_fx(state);
    fx.extend(follow_focus(state));
    Some(fx)
}

/// Systemfokus folgt dem Lesecursor (wie bei NVDA): Steht der Lesecursor auf
/// einem Element, das den Fokus haben kann (Datei in der Liste, Tabellenzelle,
/// Schalter, Link), bekommt es den echten Fokus. Dann wirken Entf, das
/// Kontextmenü oder Strg+C auf genau dieses Element. Eingabefelder, Menüs und
/// Terminals bekommen ihn nicht, sonst wäre man ungewollt im Fokusmodus.
fn follow_focus(state: &mut State) -> Vec<Effect> {
    if !state.settings.general.focus_follows_browse {
        return vec![];
    }
    let Some(b) = state.browse.as_ref().filter(|b| !b.focus_mode) else {
        return vec![];
    };
    let Some(line) = b.lines.get(b.line) else {
        return vec![];
    };
    let start = b
        .item
        .and_then(|i| line.items.get(i))
        .or_else(|| {
            line.items
                .iter()
                .find(|it| !it.whole && it.start <= b.col && b.col < it.end)
        })
        // Sonst der Block der Zeile selbst (z. B. die Zelle mit dem
        // Dateinamen), nicht die Tabelle oder Liste drumherum – die kommt
        // beim Hochgehen ohnehin, falls nötig.
        .map_or_else(|| line.node.clone(), |it| it.node.clone());
    let mut cur = Some(start);
    while let Some(c) = cur {
        if c == b.doc {
            break;
        }
        if let Some(n) = state.tree.get(&c) {
            let skip =
                editable(n) || matches!(n.role, Role::Menu | Role::MenuItem | Role::Terminal);
            if n.states.contains(StateSet::FOCUSABLE) && !skip {
                // Schon dort (und nicht gerade unterwegs woandershin)?
                let settled = state.focus.as_ref() == Some(&c) && state.browse_focus.is_empty();
                if settled || state.browse_focus.last() == Some(&c) {
                    return vec![];
                }
                state.browse_focus.push(c.clone());
                if state.browse_focus.len() > 8 {
                    state.browse_focus.remove(0);
                }
                return vec![Effect::Platform(Action::Focus(c))];
            }
            if skip {
                return vec![];
            }
        }
        cur = state.tree.parent(&c).cloned();
    }
    vec![]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{Command, Event, Input};
    use crate::keys::{on_key as key, KeyEvent};
    use crate::reducer::reduce;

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

    /// Kleine Webseite wie aus Firefox: Absätze mit eingebetteten Links (U+FFFC).
    fn page() -> State {
        let mut s = State::new();
        add(&mut s, Node::new("ff", Role::Application, "Firefox"), None);
        add(
            &mut s,
            Node::new("win", Role::Window, "Rust – Firefox"),
            Some("ff"),
        );
        add(
            &mut s,
            Node::new("doc", Role::Document, "Rust"),
            Some("win"),
        );
        add(
            &mut s,
            Node::new("h1", Role::Heading, "")
                .with_text("Rust lernen")
                .with_level(1),
            Some("doc"),
        );
        add(
            &mut s,
            Node::new("p1", Role::Text, "").with_text("Lies das \u{FFFC} oder die \u{FFFC}."),
            Some("doc"),
        );
        add(
            &mut s,
            Node::new("a1", Role::Link, "").with_text("Buch"),
            Some("p1"),
        );
        add(
            &mut s,
            Node::new("a2", Role::Link, "").with_text("Doku"),
            Some("p1"),
        );
        add(
            &mut s,
            Node::new("h2", Role::Heading, "")
                .with_text("Suche")
                .with_level(2),
            Some("doc"),
        );
        add(
            &mut s,
            Node::new("q", Role::Edit, "Suchbegriff").with_states(StateSet::FOCUSABLE),
            Some("doc"),
        );
        add(&mut s, Node::new("go", Role::Button, "Los"), Some("doc"));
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

    fn tap(s: &mut State, c: u16) -> Vec<Effect> {
        let mut fx = key(s, KeyEvent::down(c, 0));
        fx.extend(key(s, KeyEvent::up(c, 1)));
        fx
    }

    fn load(s: &mut State) {
        let fx = reduce(s, Event::FocusChanged(NodeId::new("doc")).into());
        assert!(fx.contains(&Effect::Platform(Action::LoadSubtree(NodeId::new("doc")))));
        let fx = reduce(s, Event::SubtreeLoaded(NodeId::new("doc")).into());
        assert_eq!(
            spoken(&fx),
            vec!["2 Überschriften, 2 Links, 2 Formularfelder"]
        );
    }

    #[test]
    fn buffer_lines() {
        let s = page();
        let lines = build(&s.tree, &NodeId::new("doc"));
        let texts: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(
            texts,
            vec![
                "Rust lernen",
                "Lies das Buch oder die Doku.",
                "Suche",
                "Suchbegriff, Eingabefeld, leer",
                "Los, Schalter"
            ]
        );
        assert_eq!(line_speech(&lines[0]), "Überschrift Ebene 1, Rust lernen");
        assert_eq!(
            line_speech(&lines[1]),
            "Lies das Link Buch oder die Link Doku."
        );
    }

    #[test]
    fn arrows_and_quick_nav() {
        let mut s = page();
        load(&mut s);
        assert_eq!(
            spoken(&tap(&mut s, code::DOWN)),
            vec!["Lies das Link Buch oder die Link Doku."]
        );
        assert_eq!(spoken(&tap(&mut s, code::K)), vec!["Link Buch"]);
        assert_eq!(spoken(&tap(&mut s, code::K)), vec!["Link Doku"]);
        assert_eq!(spoken(&tap(&mut s, code::K)), vec!["Kein weiterer Link"]);
        // Eingabe aktiviert den Link, nichts geht an die Seite.
        let fx = tap(&mut s, code::ENTER);
        assert!(fx.contains(&Effect::Platform(Action::Activate(NodeId::new("a2")))));
        assert!(!fx.iter().any(|e| matches!(e, Effect::ForwardKey { .. })));
        assert_eq!(
            spoken(&tap(&mut s, code::H)),
            vec!["Überschrift Ebene 2, Suche"]
        );
        // Umschalt+H: zurück
        let mut fx = key(&mut s, KeyEvent::down(code::LEFTSHIFT, 0));
        fx.extend(tap(&mut s, code::H));
        key(&mut s, KeyEvent::up(code::LEFTSHIFT, 2));
        assert_eq!(spoken(&fx), vec!["Überschrift Ebene 1, Rust lernen"]);
        assert_eq!(
            spoken(&tap(&mut s, code::N2)),
            vec!["Überschrift Ebene 2, Suche"]
        );
        // Unbekannte Buchstaben werden geschluckt.
        let fx = tap(&mut s, code::Q);
        assert!(!fx.iter().any(|e| matches!(e, Effect::ForwardKey { .. })));
    }

    #[test]
    fn focus_mode_switches_automatically() {
        let mut s = page();
        load(&mut s);
        // Fokus ins Eingabefeld: Fokusmodus, Tasten gehen an die Seite.
        let fx = reduce(&mut s, Event::FocusChanged(NodeId::new("q")).into());
        assert!(fx.contains(&Effect::Sound("focus-mode")));
        let fx = tap(&mut s, code::H);
        assert!(fx.contains(&Effect::ForwardKey {
            code: code::H,
            value: 1
        }));
        // Escape zurück in den Lesemodus.
        let fx = tap(&mut s, code::ESC);
        assert_eq!(spoken(&fx), vec!["Lesemodus"]);
        assert_eq!(spoken(&tap(&mut s, code::DOWN)), vec!["Los, Schalter"]);
        // Fokus auf den Schalter: Lesemodus bleibt.
        let fx = reduce(&mut s, Event::FocusChanged(NodeId::new("go")).into());
        assert!(!fx.contains(&Effect::Sound("focus-mode")));
        // Fokus verlässt das Dokument: kein Lesemodus mehr (ohne
        // "Lesemodus beim Öffnen").
        s.settings.general.browse_on_open = false;
        reduce(&mut s, Event::FocusChanged(NodeId::new("win")).into());
        assert!(s.browse.is_none());
        let _ = Input::Quit;
    }

    #[test]
    fn enter_on_field_enters_focus_mode() {
        let mut s = page();
        load(&mut s);
        tap(&mut s, code::E);
        let fx = tap(&mut s, code::ENTER);
        assert!(fx.contains(&Effect::Platform(Action::Focus(NodeId::new("q")))));
        assert!(is_focus_mode(&s));
    }

    #[test]
    fn document_with_placeholder_text() {
        // So liefert Firefox das Dokument: Text nur aus Platzhaltern.
        let mut s = State::new();
        add(&mut s, Node::new("app", Role::Application, "App"), None);
        add(&mut s, Node::new("f", Role::Window, "Seite"), Some("app"));
        add(
            &mut s,
            Node::new("doc", Role::Document, "Seite").with_text("\u{FFFC}\u{FFFC}\u{FFFC}"),
            Some("f"),
        );
        add(
            &mut s,
            Node::new("h", Role::Heading, "")
                .with_text("Willkommen")
                .with_level(1),
            Some("doc"),
        );
        add(
            &mut s,
            Node::new("p", Role::Text, "").with_text("Mehr bei \u{FFFC} hier."),
            Some("doc"),
        );
        add(
            &mut s,
            Node::new("a", Role::Link, "").with_text("Odilia"),
            Some("p"),
        );
        add(
            &mut s,
            Node::new("b", Role::Button, "Absenden"),
            Some("doc"),
        );
        reduce(&mut s, Event::FocusChanged(NodeId::new("doc")).into());
        reduce(&mut s, Event::SubtreeLoaded(NodeId::new("doc")).into());
        let b = s.browse.as_ref().unwrap();
        assert_eq!(b.line, 0);
        assert_eq!(b.lines[2].node, NodeId::new("b"));
        assert_eq!(
            spoken(&tap(&mut s, code::DOWN)),
            vec!["Mehr bei Link Odilia hier."]
        );
    }

    #[test]
    fn role_sounds_in_browse_mode() {
        let mut s = page();
        s.sounds
            .available
            .extend(["role-link", "role-heading", "role-button"]);
        s.sounds.roles = crate::sounds::RoleSounds::Instead;
        load(&mut s);
        let fx = tap(&mut s, code::K);
        assert!(fx.contains(&Effect::Sound("role-link")));
        assert_eq!(spoken(&fx), vec!["Buch"]);
        let fx = tap(&mut s, code::H);
        assert!(fx.contains(&Effect::Sound("role-heading")));
        assert_eq!(spoken(&fx), vec!["Ebene 2, Suche"]);
        let fx = tap(&mut s, code::B);
        assert!(fx.contains(&Effect::Sound("role-button")));
        assert_eq!(spoken(&fx), vec!["Los"]);
        // Zusätzlich-Modus: Ton und Wort.
        s.sounds.roles = crate::sounds::RoleSounds::Additional;
        key(&mut s, KeyEvent::down(code::LEFTCTRL, 0));
        tap(&mut s, code::HOME);
        key(&mut s, KeyEvent::up(code::LEFTCTRL, 2));
        let fx = tap(&mut s, code::H);
        assert!(fx.contains(&Effect::Sound("role-heading")));
        assert_eq!(spoken(&fx), vec!["Überschrift Ebene 2, Suche"]);
    }

    #[test]
    fn forced_browse_mode_for_a_window() {
        // Ein Dialog ohne Dokument: Janus+Strg+Leertaste erzwingt den
        // Lesemodus fürs ganze Fenster und liest alles vor.
        let mut s = State::new();
        s.settings.general.browse_on_open = false;
        add(
            &mut s,
            Node::new("app", Role::Application, "Einstellungen"),
            None,
        );
        add(
            &mut s,
            Node::new("dlg", Role::Dialog, "Drucken"),
            Some("app"),
        );
        add(
            &mut s,
            Node::new("l", Role::Label, "Drucker: Brother im Büro"),
            Some("dlg"),
        );
        add(
            &mut s,
            Node::new("c", Role::CheckBox, "Beidseitig"),
            Some("dlg"),
        );
        add(
            &mut s,
            Node::new("ok", Role::Button, "Drucken"),
            Some("dlg"),
        );
        reduce(&mut s, Event::FocusChanged(NodeId::new("ok")).into());
        assert!(s.browse.is_none());
        let mut fx = key(&mut s, KeyEvent::down(code::CAPSLOCK, 0));
        fx.extend(key(&mut s, KeyEvent::down(code::LEFTCTRL, 1)));
        fx.extend(tap(&mut s, code::SPACE));
        fx.extend(key(&mut s, KeyEvent::up(code::LEFTCTRL, 4)));
        fx.extend(key(&mut s, KeyEvent::up(code::CAPSLOCK, 5)));
        assert!(fx.contains(&Effect::Platform(Action::ReloadSubtree(NodeId::new("dlg")))));
        let fx = reduce(&mut s, Event::SubtreeLoaded(NodeId::new("dlg")).into());
        let t = spoken(&fx);
        assert!(t[0].contains("Formularfelder"), "{t:?}");
        // Danach wird alles vorgelesen, ohne die Ansage zu unterbrechen.
        let all = t[1..].join(" ");
        assert!(all.contains("Drucker: Brother im Büro"), "{all}");
        assert!(all.contains("Beidseitig"), "{all}");
        assert!(!fx.iter().any(|e| matches!(
            e,
            Effect::Speak {
                priority: Priority::Interrupt,
                ..
            }
        )));
        // Der Cursor steht oben; runter liest die nächste Zeile.
        assert_eq!(
            spoken(&tap(&mut s, code::DOWN)),
            vec!["Beidseitig, Kontrollfeld, nicht aktiviert"]
        );
        assert_eq!(
            spoken(&tap(&mut s, code::UP)),
            vec!["Drucker: Brother im Büro"]
        );
        // Fokus bleibt im Dialog: der erzwungene Lesemodus bleibt.
        reduce(&mut s, Event::FocusChanged(NodeId::new("c")).into());
        assert!(is_reading(&s));
        // Janus+F5 baut neu auf.
        let mut fx = key(&mut s, KeyEvent::down(code::CAPSLOCK, 100));
        fx.extend(tap(&mut s, code::F5));
        key(&mut s, KeyEvent::up(code::CAPSLOCK, 110));
        assert!(fx.contains(&Effect::Platform(Action::ReloadSubtree(NodeId::new("dlg")))));
    }

    #[test]
    fn not_found_grammar() {
        assert_eq!(
            not_found("Überschrift Ebene 2", true),
            "Keine vorherige Überschrift Ebene 2"
        );
        assert_eq!(not_found("Eingabefeld", false), "Kein weiteres Eingabefeld");
    }

    #[test]
    fn rebuild_after_change() {
        let mut s = page();
        load(&mut s);
        add(
            &mut s,
            Node::new("h3", Role::Heading, "")
                .with_text("Neu")
                .with_level(2),
            Some("doc"),
        );
        tap(&mut s, code::N2);
        assert_eq!(
            spoken(&tap(&mut s, code::N2)),
            vec!["Überschrift Ebene 2, Neu"]
        );
    }

    #[test]
    fn region_browse_mode_reads_only_the_region_and_widens() {
        let mut s = State::new();
        s.settings.general.browse_on_open = false;
        add(
            &mut s,
            Node::new("app", Role::Application, "Schreiber"),
            None,
        );
        add(&mut s, Node::new("win", Role::Window, "Brief"), Some("app"));
        add(&mut s, Node::new("box", Role::Pane, ""), Some("win"));
        add(
            &mut s,
            Node::new("tb", Role::ToolBar, "Format"),
            Some("box"),
        );
        add(
            &mut s,
            Node::new("bold", Role::Button, "Fett").with_states(StateSet::FOCUSABLE),
            Some("tb"),
        );
        add(
            &mut s,
            Node::new("ital", Role::Button, "Kursiv"),
            Some("tb"),
        );
        add(
            &mut s,
            Node::new("status", Role::Text, "").with_text("Bereit"),
            Some("win"),
        );
        reduce(&mut s, Event::FocusChanged(NodeId::new("bold")).into());

        // Erster Druck: nur die Symbolleiste (der unbenannte Kasten zählt nicht).
        let fx = reduce(&mut s, Command::RegionBrowseMode.into());
        let t = spoken(&fx).join(" ");
        assert!(t.starts_with("Bereich: Format, Symbolleiste"), "{t}");
        assert!(fx.contains(&Effect::Platform(Action::ReloadSubtree(NodeId::new("tb")))));
        reduce(&mut s, Event::SubtreeLoaded(NodeId::new("tb")).into());
        let mut heard = Vec::new();
        for _ in 0..4 {
            heard.push(spoken(&tap(&mut s, code::DOWN)).join(" "));
        }
        let all = heard.join(" | ");
        assert!(all.contains("Kursiv"), "{all}");
        assert!(all.contains("Ende des Bereichs"), "{all}");
        assert!(
            !all.contains("Bereit"),
            "Statuszeile gehört nicht dazu: {all}"
        );

        // Zweiter Druck: der nächstgrößere Bereich ist das Fenster.
        let t = spoken(&reduce(&mut s, Command::RegionBrowseMode.into())).join(" ");
        assert!(t.starts_with("Bereich: Brief"), "{t}");
        reduce(&mut s, Event::SubtreeLoaded(NodeId::new("win")).into());
        let mut all = String::new();
        for _ in 0..6 {
            all += &spoken(&tap(&mut s, code::DOWN)).join(" ");
        }
        assert!(all.contains("Bereit"), "{all}");

        // Fokus bleibt im Bereich: der Lesemodus bleibt.
        reduce(&mut s, Event::FocusChanged(NodeId::new("ital")).into());
        assert!(s.browse.as_ref().is_some_and(|b| b.region));

        // Dritter Druck: größer geht es nicht, zurück in den Fokusmodus.
        let fx = reduce(&mut s, Command::RegionBrowseMode.into());
        assert_eq!(spoken(&fx), vec!["Fokusmodus"]);
        assert!(s.browse.is_none());
    }

    /// Wie PCManFM: Dateiliste als Tabelle mit fokussierbaren Zellen.
    fn file_manager() -> State {
        let mut s = State::new();
        s.settings.general.browse_on_open = false;
        add(&mut s, Node::new("app", Role::Application, "pcmanfm"), None);
        add(
            &mut s,
            Node::new("win", Role::Window, "Dokumente"),
            Some("app"),
        );
        add(
            &mut s,
            Node::new("path", Role::Edit, "Pfad").with_states(StateSet::FOCUSABLE),
            Some("win"),
        );
        add(
            &mut s,
            Node::new("tab", Role::Table, "Dateien"),
            Some("win"),
        );
        for (id, name) in [("c1", "brief.txt"), ("c2", "musik"), ("c3", "bilder")] {
            add(
                &mut s,
                Node::new(id, Role::Cell, name).with_states(StateSet::FOCUSABLE),
                Some("tab"),
            );
        }
        reduce(&mut s, Event::FocusChanged(NodeId::new("c1")).into());
        reduce(&mut s, Command::RegionBrowseMode.into());
        reduce(&mut s, Event::SubtreeLoaded(NodeId::new("tab")).into());
        s
    }

    fn focus_action(fx: &[Effect]) -> Option<NodeId> {
        fx.iter().find_map(|e| match e {
            Effect::Platform(Action::Focus(id)) => Some(id.clone()),
            _ => None,
        })
    }

    #[test]
    fn system_focus_follows_the_browse_cursor() {
        let mut s = file_manager();
        assert!(is_reading(&s));

        let mut heard = String::new();
        let mut focus = None;
        for _ in 0..3 {
            let fx = tap(&mut s, code::DOWN);
            heard += &spoken(&fx).join(" ");
            focus = focus.or(focus_action(&fx));
            if focus_action(&fx).is_some() {
                break;
            }
        }
        assert_eq!(focus, Some(NodeId::new("c2")), "{heard}");
        // Der Fokuswechsel kommt zurück: still, Lesemodus bleibt.
        let fx = reduce(&mut s, Event::FocusChanged(NodeId::new("c2")).into());
        assert!(spoken(&fx).is_empty(), "{:?}", spoken(&fx));
        assert!(is_reading(&s));
        assert_eq!(s.focus, Some(NodeId::new("c2")));

        // Schnell zweimal weiter: späte Fokusmeldungen ziehen den Lesecursor
        // nicht zurück.
        let a = focus_action(&tap(&mut s, code::DOWN));
        assert_eq!(a, Some(NodeId::new("c3")));
        let up = focus_action(&tap(&mut s, code::UP));
        assert_eq!(up, Some(NodeId::new("c2")));
        let fx = reduce(&mut s, Event::FocusChanged(NodeId::new("c3")).into());
        assert!(spoken(&fx).is_empty());
        let fx = reduce(&mut s, Event::FocusChanged(NodeId::new("c2")).into());
        assert!(spoken(&fx).is_empty());
        assert!(is_reading(&s));

        // Eine andere Taste (Tab): der nächste Fokus ist wieder echt.
        tap(&mut s, code::TAB);
        let fx = reduce(&mut s, Event::FocusChanged(NodeId::new("c1")).into());
        assert!(spoken(&fx).join(" ").contains("brief.txt"));
    }

    #[test]
    fn focus_does_not_follow_into_edit_fields_or_when_off() {
        let mut s = file_manager();
        s.settings.general.focus_follows_browse = false;
        for _ in 0..3 {
            assert_eq!(focus_action(&tap(&mut s, code::DOWN)), None);
        }
        // Das Pfad-Feld (Eingabefeld) bekommt den Fokus nie vom Lesecursor.
        let mut s = State::new();
        s.settings.general.browse_on_open = false;
        add(&mut s, Node::new("app", Role::Application, "pcmanfm"), None);
        add(
            &mut s,
            Node::new("win", Role::Window, "Dokumente"),
            Some("app"),
        );
        add(
            &mut s,
            Node::new("ok", Role::Button, "OK").with_states(StateSet::FOCUSABLE),
            Some("win"),
        );
        add(
            &mut s,
            Node::new("path", Role::Edit, "Pfad").with_states(StateSet::FOCUSABLE),
            Some("win"),
        );
        reduce(&mut s, Event::FocusChanged(NodeId::new("ok")).into());
        reduce(&mut s, Command::RegionBrowseMode.into());
        reduce(&mut s, Event::SubtreeLoaded(NodeId::new("win")).into());
        for _ in 0..3 {
            let fx = tap(&mut s, code::DOWN);
            assert_ne!(focus_action(&fx), Some(NodeId::new("path")));
        }
    }

    #[test]
    fn janus_space_cycles_regions_outside_documents() {
        let mut s = State::new();
        s.settings.general.browse_on_open = false;
        add(
            &mut s,
            Node::new("app", Role::Application, "Schreiber"),
            None,
        );
        add(&mut s, Node::new("win", Role::Window, "Brief"), Some("app"));
        add(
            &mut s,
            Node::new("tb", Role::ToolBar, "Format"),
            Some("win"),
        );
        add(&mut s, Node::new("bold", Role::Button, "Fett"), Some("tb"));
        reduce(&mut s, Event::FocusChanged(NodeId::new("bold")).into());
        let t = spoken(&reduce(&mut s, Command::ToggleBrowseMode.into())).join(" ");
        assert!(t.starts_with("Bereich: Format"), "{t}");
        let t = spoken(&reduce(&mut s, Command::ToggleBrowseMode.into())).join(" ");
        assert!(t.starts_with("Bereich: Brief"), "{t}");
        let fx = reduce(&mut s, Command::ToggleBrowseMode.into());
        assert_eq!(spoken(&fx), vec!["Fokusmodus"]);
        assert!(fx.contains(&Effect::Sound("focus-mode")));
        // Und wieder von vorn.
        let t = spoken(&reduce(&mut s, Command::ToggleBrowseMode.into())).join(" ");
        assert!(t.starts_with("Bereich: Format"), "{t}");
    }

    #[test]
    fn janus_space_steps_through_regions_in_documents_too() {
        // Wie Thunderbird: Fenster mit Ordnerliste und Nachricht (Dokument),
        // in der Nachricht eine Liste.
        let mut s = State::new();
        add(
            &mut s,
            Node::new("tb", Role::Application, "Thunderbird"),
            None,
        );
        add(
            &mut s,
            Node::new("win", Role::Window, "Posteingang"),
            Some("tb"),
        );
        add(
            &mut s,
            Node::new("folders", Role::Tree, "Ordner"),
            Some("win"),
        );
        add(
            &mut s,
            Node::new("inbox", Role::TreeItem, "Posteingang"),
            Some("folders"),
        );
        add(
            &mut s,
            Node::new("msg", Role::Document, "Einladung"),
            Some("win"),
        );
        add(
            &mut s,
            Node::new("p", Role::Text, "").with_text("Hallo Wolfram"),
            Some("msg"),
        );
        add(
            &mut s,
            Node::new("todo", Role::List, "Mitbringen"),
            Some("msg"),
        );
        add(
            &mut s,
            Node::new("li", Role::ListItem, "")
                .with_text("Salat")
                .with_states(StateSet::FOCUSABLE),
            Some("todo"),
        );
        reduce(&mut s, Event::FocusChanged(NodeId::new("msg")).into());
        reduce(&mut s, Event::SubtreeLoaded(NodeId::new("msg")).into());
        assert!(is_reading(&s));
        s.navigator = Some(NodeId::new("li"));
        s.focus = Some(NodeId::new("li"));

        // Lesemodus → Fokusmodus (wie gewohnt).
        let fx = reduce(&mut s, Command::ToggleBrowseMode.into());
        assert_eq!(spoken(&fx), vec!["Fokusmodus"]);
        // Dann Bereich für Bereich: Liste, ganzes Dokument, ganzes Fenster.
        let t = spoken(&reduce(&mut s, Command::ToggleBrowseMode.into())).join(" ");
        assert!(t.starts_with("Bereich: Mitbringen"), "{t}");
        let t = spoken(&reduce(&mut s, Command::ToggleBrowseMode.into())).join(" ");
        assert!(t.starts_with("Bereich: Einladung"), "{t}");
        let t = spoken(&reduce(&mut s, Command::ToggleBrowseMode.into())).join(" ");
        assert!(t.starts_with("Bereich: Posteingang"), "{t}");

        // Janus+Umschalt+Leertaste geht zurück: Dokument, Liste, Schluss.
        let t = spoken(&reduce(&mut s, Command::SmallerRegion.into())).join(" ");
        assert!(t.starts_with("Bereich: Einladung"), "{t}");
        reduce(&mut s, Event::SubtreeLoaded(NodeId::new("msg")).into());
        let all: Vec<String> = s
            .browse
            .as_ref()
            .unwrap()
            .lines
            .iter()
            .map(|l| l.text.clone())
            .collect();
        let all = all.join(" | ");
        assert!(
            all.contains("Hallo Wolfram") && all.contains("Salat"),
            "{all}"
        );
        assert!(!all.contains("Ordner"), "nur das Dokument: {all}");
        let t = spoken(&reduce(&mut s, Command::SmallerRegion.into())).join(" ");
        assert!(t.starts_with("Bereich: Mitbringen"), "{t}");
        assert_eq!(
            spoken(&reduce(&mut s, Command::SmallerRegion.into())),
            vec!["Kleinster Bereich"]
        );

        // Wieder vergrößern bis über das Fenster hinaus: Fokusmodus.
        reduce(&mut s, Command::ToggleBrowseMode.into());
        reduce(&mut s, Command::ToggleBrowseMode.into());
        let fx = reduce(&mut s, Command::ToggleBrowseMode.into());
        assert!(
            spoken(&fx).contains(&"Fokusmodus".to_string()),
            "{:?}",
            spoken(&fx)
        );
    }

    #[test]
    fn janus_shift_space_without_region_starts_the_smallest() {
        let mut s = page();
        load(&mut s);
        s.focus = Some(NodeId::new("q"));
        s.navigator = Some(NodeId::new("q"));
        reduce(&mut s, Command::ToggleBrowseMode.into());
        let t = spoken(&reduce(&mut s, Command::SmallerRegion.into())).join(" ");
        assert!(t.starts_with("Bereich: Rust"), "{t}");
    }

    #[test]
    fn browse_on_open_setting() {
        let mut s = State::new();
        assert!(s.settings.general.browse_on_open, "Standard: an");
        add(&mut s, Node::new("app", Role::Application, "Dateien"), None);
        add(&mut s, Node::new("win", Role::Window, "Home"), Some("app"));
        add(&mut s, Node::new("mb", Role::MenuBar, "Menü"), Some("win"));
        add(&mut s, Node::new("m", Role::MenuItem, "Datei"), Some("mb"));
        add(
            &mut s,
            Node::new("f", Role::ListItem, "brief.txt"),
            Some("win"),
        );
        let fx = reduce(&mut s, Event::FocusChanged(NodeId::new("f")).into());
        assert!(fx.contains(&Effect::Platform(Action::LoadSubtree(NodeId::new("win")))));
        reduce(&mut s, Event::SubtreeLoaded(NodeId::new("win")).into());
        assert!(is_reading(&s));
        assert!(s.browse.as_ref().is_some_and(|b| b.forced));
        // Ins Menü: Fokusmodus von selbst, wieder heraus: Lesemodus.
        reduce(&mut s, Event::FocusChanged(NodeId::new("m")).into());
        assert!(is_focus_mode(&s));
        reduce(&mut s, Event::FocusChanged(NodeId::new("f")).into());
        assert!(is_reading(&s));
        // Janus+Leertaste: Fokusmodus, dann der kleinste Bereich.
        assert_eq!(
            spoken(&reduce(&mut s, Command::ToggleBrowseMode.into())),
            vec!["Fokusmodus"]
        );
        let t = spoken(&reduce(&mut s, Command::ToggleBrowseMode.into())).join(" ");
        assert!(t.starts_with("Bereich: Home"), "{t}");
        // Ohne die Einstellung bleibt alles wie bisher.
        s.settings.general.browse_on_open = false;
        s.browse = None;
        reduce(&mut s, Event::FocusChanged(NodeId::new("f")).into());
        assert!(s.browse.is_none());
    }
}

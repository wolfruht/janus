//! Der Barrierefreiheitsbaum im Speicher.
//!
//! Beide Plattformen liefern im Kern dasselbe: Objekte mit Rolle, Name, Wert,
//! Zuständen und Kindern. AT-SPI nennt sie Accessibles, UIA nennt sie
//! Elements. Janus speichert sie einheitlich als [`Node`].

use std::collections::HashMap;
use std::fmt;

/// Plattformübergreifende ID eines Knotens.
///
/// Das Backend bildet seine eigenen Kennungen darauf ab, z. B. AT-SPI
/// (Bus-Name + Objektpfad) oder UIA (RuntimeId).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub String);

impl NodeId {
    pub fn new(s: impl Into<String>) -> Self {
        NodeId(s.into())
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Gemeinsame Rollen. Die Backends übersetzen ihre Rollen hierauf
/// (AT-SPI `Role::PushButton` → `Button`, UIA `ButtonControlTypeId` → `Button`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    Application,
    Window,
    Dialog,
    Pane,
    Button,
    CheckBox,
    RadioButton,
    Edit,
    Text,
    Label,
    Link,
    List,
    ListItem,
    Menu,
    MenuBar,
    MenuItem,
    ComboBox,
    Tab,
    TabList,
    Table,
    Cell,
    Tree,
    TreeItem,
    Document,
    Heading,
    Slider,
    ProgressBar,
    Terminal,
    Image,
    ToolBar,
    Unknown,
}

/// Alle Rollen mit ihrem festen Namen (für das Brückenprotokoll).
const ROLE_NAMES: &[(Role, &str)] = &[
    (Role::Application, "application"),
    (Role::Window, "window"),
    (Role::Dialog, "dialog"),
    (Role::Pane, "pane"),
    (Role::Button, "button"),
    (Role::CheckBox, "checkbox"),
    (Role::RadioButton, "radiobutton"),
    (Role::Edit, "edit"),
    (Role::Text, "text"),
    (Role::Label, "label"),
    (Role::Link, "link"),
    (Role::List, "list"),
    (Role::ListItem, "listitem"),
    (Role::Menu, "menu"),
    (Role::MenuBar, "menubar"),
    (Role::MenuItem, "menuitem"),
    (Role::ComboBox, "combobox"),
    (Role::Tab, "tab"),
    (Role::TabList, "tablist"),
    (Role::Table, "table"),
    (Role::Cell, "cell"),
    (Role::Tree, "tree"),
    (Role::TreeItem, "treeitem"),
    (Role::Document, "document"),
    (Role::Heading, "heading"),
    (Role::Slider, "slider"),
    (Role::ProgressBar, "progressbar"),
    (Role::Terminal, "terminal"),
    (Role::Image, "image"),
    (Role::ToolBar, "toolbar"),
    (Role::Unknown, "unknown"),
];

impl Role {
    /// Fester englischer Name, z. B. `checkbox`.
    pub fn as_str(self) -> &'static str {
        ROLE_NAMES
            .iter()
            .find(|(r, _)| *r == self)
            .map_or("unknown", |(_, n)| n)
    }

    pub fn from_name(name: &str) -> Role {
        ROLE_NAMES
            .iter()
            .find(|(_, n)| *n == name)
            .map_or(Role::Unknown, |(r, _)| *r)
    }
}

/// Zustände eines Knotens als kleine Bitmenge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct StateSet(u32);

impl StateSet {
    pub const FOCUSABLE: StateSet = StateSet(1 << 0);
    pub const FOCUSED: StateSet = StateSet(1 << 1);
    pub const CHECKED: StateSet = StateSet(1 << 2);
    pub const EXPANDED: StateSet = StateSet(1 << 3);
    pub const COLLAPSED: StateSet = StateSet(1 << 4);
    pub const DISABLED: StateSet = StateSet(1 << 5);
    pub const SELECTED: StateSet = StateSet(1 << 6);
    pub const READ_ONLY: StateSet = StateSet(1 << 7);
    pub const REQUIRED: StateSet = StateSet(1 << 8);
    pub const INVISIBLE: StateSet = StateSet(1 << 9);
    /// Passwortfeld: Inhalt wird nie vorgelesen.
    pub const PROTECTED: StateSet = StateSet(1 << 10);

    pub const fn empty() -> Self {
        StateSet(0)
    }
    pub const fn bits(self) -> u32 {
        self.0
    }
    pub const fn from_bits(bits: u32) -> Self {
        StateSet(bits)
    }
    pub const fn union(self, other: StateSet) -> Self {
        StateSet(self.0 | other.0)
    }
    pub fn contains(self, other: StateSet) -> bool {
        self.0 & other.0 == other.0
    }
    pub fn insert(&mut self, other: StateSet) {
        self.0 |= other.0;
    }
    pub fn remove(&mut self, other: StateSet) {
        self.0 &= !other.0;
    }
}

impl std::ops::BitOr for StateSet {
    type Output = StateSet;
    fn bitor(self, rhs: StateSet) -> StateSet {
        self.union(rhs)
    }
}

/// Ein Objekt im Baum.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: NodeId,
    pub role: Role,
    pub name: String,
    pub value: Option<String>,
    pub description: Option<String>,
    pub states: StateSet,
    /// Textinhalt (AT-SPI Text-Schnittstelle). Eingebettete Kindobjekte, z. B.
    /// Links in einem Absatz, stehen als U+FFFC im Text.
    pub text: Option<String>,
    /// Ebene, z. B. bei Überschriften 1–6.
    pub level: Option<u8>,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
}

impl Node {
    pub fn new(id: impl Into<String>, role: Role, name: impl Into<String>) -> Self {
        Node {
            id: NodeId::new(id),
            role,
            name: name.into(),
            value: None,
            description: None,
            states: StateSet::empty(),
            text: None,
            level: None,
            parent: None,
            children: Vec::new(),
        }
    }
    pub fn with_value(mut self, v: impl Into<String>) -> Self {
        self.value = Some(v.into());
        self
    }
    pub fn with_states(mut self, s: StateSet) -> Self {
        self.states = s;
        self
    }
    pub fn with_text(mut self, t: impl Into<String>) -> Self {
        self.text = Some(t.into());
        self
    }
    pub fn with_level(mut self, l: u8) -> Self {
        self.level = Some(l);
        self
    }
    pub fn with_description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
}

/// Der ganze Baum. Wurzeln sind die Anwendungen (eine pro Programm).
#[derive(Debug, Default, Clone)]
pub struct Tree {
    nodes: HashMap<NodeId, Node>,
    roots: Vec<NodeId>,
}

impl Tree {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, id: &NodeId) -> Option<&Node> {
        self.nodes.get(id)
    }

    pub fn get_mut(&mut self, id: &NodeId) -> Option<&mut Node> {
        self.nodes.get_mut(id)
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn roots(&self) -> &[NodeId] {
        &self.roots
    }

    /// Fügt einen Knoten ein oder ersetzt ihn. Mit `parent = None` wird er Wurzel.
    pub fn insert(&mut self, mut node: Node, parent: Option<NodeId>) {
        let id = node.id.clone();
        // Bekannte Kinder behalten, falls der Knoten nur aktualisiert wird.
        if let Some(old) = self.nodes.get(&id) {
            if node.children.is_empty() {
                node.children = old.children.clone();
            }
        }
        node.parent = parent.clone();
        match &parent {
            Some(p) => {
                if let Some(pn) = self.nodes.get_mut(p) {
                    if !pn.children.contains(&id) {
                        pn.children.push(id.clone());
                    }
                }
            }
            None => {
                if !self.roots.contains(&id) {
                    self.roots.push(id.clone());
                }
            }
        }
        self.nodes.insert(id, node);
    }

    /// Legt die Kinder eines Knotens und ihre Reihenfolge fest. Kinder, die
    /// wegfallen, werden samt Unterbaum entfernt.
    pub fn set_children(&mut self, parent: &NodeId, children: Vec<NodeId>) {
        let Some(p) = self.nodes.get_mut(parent) else {
            return;
        };
        let old = std::mem::replace(&mut p.children, children.clone());
        for gone in old.iter().filter(|c| !children.contains(c)) {
            if let Some(n) = self.nodes.get_mut(gone) {
                // Elternverweis lösen, damit remove() die neue Liste nicht anfasst.
                n.parent = None;
            }
            self.remove_detached(gone);
        }
        for c in &children {
            if let Some(n) = self.nodes.get_mut(c) {
                n.parent = Some(parent.clone());
            }
        }
    }

    fn remove_detached(&mut self, id: &NodeId) {
        if let Some(node) = self.nodes.remove(id) {
            self.roots.retain(|r| r != id);
            for child in node.children {
                self.remove_detached(&child);
            }
        }
    }

    /// Aktualisiert die Eigenschaften eines bekannten Knotens; Elternknoten
    /// und Kinder bleiben erhalten. Unbekannte Knoten werden ignoriert.
    pub fn update(&mut self, mut node: Node) {
        if let Some(old) = self.nodes.get(&node.id) {
            node.parent = old.parent.clone();
            node.children = old.children.clone();
            self.nodes.insert(node.id.clone(), node);
        }
    }

    /// Ist `ancestor` gleich `id` oder ein Vorfahre davon?
    pub fn is_ancestor_or_self(&self, ancestor: &NodeId, id: &NodeId) -> bool {
        let mut cur = Some(id);
        while let Some(c) = cur {
            if c == ancestor {
                return true;
            }
            cur = self.parent(c);
        }
        false
    }

    /// Nächstes Dokument (Webseite) oberhalb eines Knotens, oder er selbst.
    pub fn document_of(&self, id: &NodeId) -> Option<&Node> {
        let mut cur = self.get(id)?;
        loop {
            if cur.role == Role::Document {
                return Some(cur);
            }
            cur = self.get(cur.parent.as_ref()?)?;
        }
    }

    /// Entfernt einen Knoten samt Unterbaum.
    pub fn remove(&mut self, id: &NodeId) {
        let Some(node) = self.nodes.remove(id) else {
            return;
        };
        match &node.parent {
            Some(p) => {
                if let Some(pn) = self.nodes.get_mut(p) {
                    pn.children.retain(|c| c != id);
                }
            }
            None => self.roots.retain(|r| r != id),
        }
        for child in node.children {
            self.remove(&child);
        }
    }

    pub fn parent(&self, id: &NodeId) -> Option<&NodeId> {
        self.get(id)?.parent.as_ref()
    }

    pub fn first_child(&self, id: &NodeId) -> Option<&NodeId> {
        self.get(id)?.children.first()
    }

    fn siblings(&self, id: &NodeId) -> &[NodeId] {
        match self.parent(id).and_then(|p| self.get(p)) {
            Some(p) => &p.children,
            None => &self.roots,
        }
    }

    pub fn next_sibling(&self, id: &NodeId) -> Option<&NodeId> {
        let sib = self.siblings(id);
        let pos = sib.iter().position(|s| s == id)?;
        sib.get(pos + 1)
    }

    pub fn prev_sibling(&self, id: &NodeId) -> Option<&NodeId> {
        let sib = self.siblings(id);
        let pos = sib.iter().position(|s| s == id)?;
        pos.checked_sub(1).and_then(|p| sib.get(p))
    }

    /// Nächstes Fenster bzw. Dialog oberhalb eines Knotens (für "Titel lesen").
    pub fn window_of(&self, id: &NodeId) -> Option<&Node> {
        let mut cur = self.get(id)?;
        loop {
            if matches!(cur.role, Role::Window | Role::Dialog) {
                return Some(cur);
            }
            cur = self.get(cur.parent.as_ref()?)?;
        }
    }

    /// Anwendung, zu der ein Knoten gehört.
    pub fn application_of(&self, id: &NodeId) -> Option<&Node> {
        let mut cur = self.get(id)?;
        while let Some(p) = &cur.parent {
            cur = self.get(p)?;
        }
        Some(cur)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Tree {
        let mut t = Tree::new();
        t.insert(Node::new("app", Role::Application, "Notepad"), None);
        t.insert(
            Node::new("win", Role::Window, "Unbenannt"),
            Some(NodeId::new("app")),
        );
        t.insert(Node::new("a", Role::Button, "A"), Some(NodeId::new("win")));
        t.insert(Node::new("b", Role::Button, "B"), Some(NodeId::new("win")));
        t
    }

    #[test]
    fn navigation() {
        let t = sample();
        let a = NodeId::new("a");
        let b = NodeId::new("b");
        assert_eq!(t.next_sibling(&a), Some(&b));
        assert_eq!(t.prev_sibling(&b), Some(&a));
        assert_eq!(t.prev_sibling(&a), None);
        assert_eq!(t.parent(&a), Some(&NodeId::new("win")));
        assert_eq!(t.window_of(&a).unwrap().name, "Unbenannt");
        assert_eq!(t.application_of(&b).unwrap().name, "Notepad");
    }

    #[test]
    fn set_children_reorders_and_drops() {
        let mut t = sample();
        t.insert(Node::new("c", Role::Button, "C"), None);
        let win = NodeId::new("win");
        t.set_children(&win, vec![NodeId::new("b"), NodeId::new("c")]);
        assert_eq!(
            t.get(&win).unwrap().children,
            vec![NodeId::new("b"), NodeId::new("c")]
        );
        assert!(t.get(&NodeId::new("a")).is_none());
        assert_eq!(t.parent(&NodeId::new("c")), Some(&win));
    }

    #[test]
    fn remove_subtree() {
        let mut t = sample();
        t.remove(&NodeId::new("win"));
        assert_eq!(t.len(), 1);
        assert!(t.get(&NodeId::new("a")).is_none());
        assert!(t.get(&NodeId::new("app")).unwrap().children.is_empty());
    }
}

//! Texte für Rollen, Zustände und Meldungen, auf Deutsch und Englisch.
//!
//! Die Sprache gilt für den ganzen Prozess ([`set_language`]); sie kommt aus
//! den Einstellungen ("automatisch" = Systemsprache). Jede Meldung steht als
//! Paar im Code: `tr("Kein Objekt", "No object")`.

use crate::tree::{Node, Role, StateSet};
use std::sync::atomic::{AtomicU8, Ordering};

/// Sprache der Oberfläche.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    De,
    En,
}

static LANG: AtomicU8 = AtomicU8::new(0);

thread_local! {
    /// Nur für Tests: Sprache eines einzelnen Threads (Tests laufen parallel).
    static OVERRIDE: std::cell::Cell<Option<Lang>> = const { std::cell::Cell::new(None) };
}

pub fn set_language(l: Lang) {
    LANG.store(matches!(l, Lang::En) as u8, Ordering::Relaxed);
}

pub fn language() -> Lang {
    if let Some(l) = OVERRIDE.with(|o| o.get()) {
        return l;
    }
    if LANG.load(Ordering::Relaxed) == 1 {
        Lang::En
    } else {
        Lang::De
    }
}

/// Für Tests: Sprache nur in diesem Thread setzen.
pub fn set_thread_language(l: Option<Lang>) {
    OVERRIDE.with(|o| o.set(l));
}

/// Systemsprache aus LANGUAGE, LC_ALL, LC_MESSAGES, LANG: Deutsch bei `de…`,
/// sonst Englisch.
pub fn system_language() -> Lang {
    for var in ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(v) = std::env::var(var) {
            let v = v.trim();
            if v.is_empty() || v == "C" || v == "POSIX" {
                continue;
            }
            return if v.to_lowercase().starts_with("de") {
                Lang::De
            } else {
                Lang::En
            };
        }
    }
    Lang::De
}

/// Text in der aktuellen Sprache.
pub fn tr(de: &'static str, en: &'static str) -> &'static str {
    match language() {
        Lang::De => de,
        Lang::En => en,
    }
}

/// Formatierter Text in der aktuellen Sprache:
/// `trf!("Datei {name} fehlt", "File {name} is missing")`.
#[macro_export]
macro_rules! trf {
    ($de:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::language() == $crate::i18n::Lang::De {
            format!($de $(, $arg)*)
        } else {
            format!($en $(, $arg)*)
        }
    };
}

/// `eprintln!` in der aktuellen Sprache.
#[macro_export]
macro_rules! eprintln_tr {
    ($de:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        eprintln!("{}", $crate::trf!($de, $en $(, $arg)*))
    };
}

/// `println!` in der aktuellen Sprache.
#[macro_export]
macro_rules! println_tr {
    ($de:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        println!("{}", $crate::trf!($de, $en $(, $arg)*))
    };
}

fn is_de() -> bool {
    language() == Lang::De
}

pub fn role_name(role: Role) -> &'static str {
    if !is_de() {
        return role_name_en(role);
    }
    match role {
        Role::Application => "Anwendung",
        Role::Window => "Fenster",
        Role::Dialog => "Dialog",
        Role::Pane => "Bereich",
        Role::Button => "Schalter",
        Role::CheckBox => "Kontrollfeld",
        Role::RadioButton => "Auswahlschalter",
        Role::Edit => "Eingabefeld",
        Role::Text => "",
        Role::Label => "",
        Role::Link => "Link",
        Role::List => "Liste",
        Role::ListItem => "",
        Role::Menu => "Menü",
        Role::MenuBar => "Menüleiste",
        Role::MenuItem => "Menüeintrag",
        Role::ComboBox => "Ausklappliste",
        Role::Tab => "Register",
        Role::TabList => "Registerleiste",
        Role::Table => "Tabelle",
        Role::Cell => "Zelle",
        Role::Tree => "Baumansicht",
        Role::TreeItem => "",
        Role::Document => "Dokument",
        Role::Heading => "Überschrift",
        Role::Slider => "Schieberegler",
        Role::ProgressBar => "Fortschrittsanzeige",
        Role::Terminal => "Terminal",
        Role::Image => "Grafik",
        Role::ToolBar => "Symbolleiste",
        Role::Unknown => "",
    }
}

fn role_name_en(role: Role) -> &'static str {
    match role {
        Role::Application => "application",
        Role::Window => "window",
        Role::Dialog => "dialog",
        Role::Pane => "pane",
        Role::Button => "button",
        Role::CheckBox => "check box",
        Role::RadioButton => "radio button",
        Role::Edit => "edit",
        Role::Link => "link",
        Role::List => "list",
        Role::Menu => "menu",
        Role::MenuBar => "menu bar",
        Role::MenuItem => "menu item",
        Role::ComboBox => "combo box",
        Role::Tab => "tab",
        Role::TabList => "tab list",
        Role::Table => "table",
        Role::Cell => "cell",
        Role::Tree => "tree view",
        Role::Document => "document",
        Role::Heading => "heading",
        Role::Slider => "slider",
        Role::ProgressBar => "progress bar",
        Role::Terminal => "terminal",
        Role::Image => "graphic",
        Role::ToolBar => "tool bar",
        Role::Text | Role::Label | Role::ListItem | Role::TreeItem | Role::Unknown => "",
    }
}

/// Kurze Rollen-Kürzel für die Braillezeile, ähnlich wie bei NVDA.
pub fn role_braille(role: Role) -> &'static str {
    if !is_de() {
        // Englische Kürzel wie bei NVDA.
        return match role {
            Role::Button => "btn",
            Role::CheckBox => "chk",
            Role::RadioButton => "rbtn",
            Role::Edit => "edt",
            Role::Link => "lnk",
            Role::List => "lst",
            Role::Menu | Role::MenuItem => "mnu",
            Role::ComboBox => "cbo",
            Role::Tab => "tab",
            Role::Dialog => "dlg",
            Role::Window => "wnd",
            Role::Heading => "h",
            Role::Table => "tbl",
            Role::Cell => "cell",
            Role::Image => "gra",
            Role::ToolBar => "tlbr",
            _ => "",
        };
    }
    match role {
        Role::Button => "btn",
        Role::CheckBox => "kfd",
        Role::RadioButton => "asw",
        Role::Edit => "edt",
        Role::Link => "lnk",
        Role::List => "lst",
        Role::Menu => "mnu",
        Role::MenuItem => "mnu",
        Role::ComboBox => "akl",
        Role::Tab => "reg",
        Role::Dialog => "dlg",
        Role::Window => "fen",
        Role::Heading => "h",
        Role::Table => "tbl",
        Role::Cell => "zel",
        Role::Image => "gra",
        Role::ToolBar => "sym",
        _ => "",
    }
}

fn state_words(node: &Node) -> Vec<&'static str> {
    let s = node.states;
    let mut out = Vec::new();
    if matches!(node.role, Role::CheckBox | Role::RadioButton) {
        out.push(if s.contains(StateSet::CHECKED) {
            tr("aktiviert", "checked")
        } else {
            tr("nicht aktiviert", "not checked")
        });
    }
    if s.contains(StateSet::EXPANDED) {
        out.push(tr("erweitert", "expanded"));
    } else if s.contains(StateSet::COLLAPSED) {
        out.push(tr("reduziert", "collapsed"));
    }
    if s.contains(StateSet::SELECTED) && !matches!(node.role, Role::Tab) {
        out.push(tr("ausgewählt", "selected"));
    }
    if s.contains(StateSet::DISABLED) {
        out.push(tr("nicht verfügbar", "unavailable"));
    }
    if s.contains(StateSet::READ_ONLY) && node.role == Role::Edit {
        out.push(tr("schreibgeschützt", "read only"));
    }
    if s.contains(StateSet::REQUIRED) {
        out.push(tr("erforderlich", "required"));
    }
    if s.contains(StateSet::PROTECTED) {
        out.push(tr("geschützt", "protected"));
    }
    out
}

/// Text, der für einen Knoten gesprochen wird: "Name Rolle Zustände Wert Beschreibung".
pub fn describe_for_speech(node: &Node) -> String {
    describe_for_speech_opts(node, false)
}

/// Wie [`describe_for_speech`], aber auf Wunsch ohne Rollennamen (wenn ein
/// Rollenton ihn ersetzt).
pub fn describe_for_speech_opts(node: &Node, omit_role: bool) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !node.name.is_empty() {
        parts.push(node.name.clone());
    } else if let Some(t) = node.text.as_deref().filter(|_| node.role != Role::Document) {
        // Zellen, Listeneinträge, Absätze: oft kein Name, aber Text.
        let t: String = t
            .replace('\u{FFFC}', " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if !t.is_empty() {
            parts.push(t.chars().take(400).collect());
        }
    }
    let r = role_name(node.role);
    if !r.is_empty() && !omit_role {
        parts.push(r.to_string());
    }
    parts.extend(state_words(node).into_iter().map(String::from));
    if let Some(v) = &node.value {
        if !v.is_empty() {
            parts.push(v.clone());
        } else if node.role == Role::Edit {
            parts.push(tr("leer", "blank").into());
        }
    } else if node.role == Role::Edit {
        parts.push(tr("leer", "blank").into());
    }
    if let Some(d) = &node.description {
        if !d.is_empty() {
            parts.push(d.clone());
        }
    }
    if parts.is_empty() {
        tr("unbeschriftet", "unlabeled").into()
    } else {
        parts.join(", ")
    }
}

/// Kompakter Text für die Braillezeile.
pub fn describe_for_braille(node: &Node) -> String {
    let mut s = String::new();
    if matches!(node.role, Role::CheckBox | Role::RadioButton) {
        s.push_str(if node.states.contains(StateSet::CHECKED) {
            "(x) "
        } else {
            "( ) "
        });
    }
    if !node.name.is_empty() {
        s.push_str(&node.name);
    } else if let Some(t) = node.text.as_deref() {
        // Ohne Namen den Anfang des Textes zeigen (wie bei der Sprache).
        s.push_str(t.lines().next().unwrap_or("").trim());
    }
    if let Some(v) = &node.value {
        if !v.is_empty() {
            if !s.is_empty() {
                s.push(' ');
            }
            s.push_str(v);
        }
    }
    let r = role_braille(node.role);
    if !r.is_empty() {
        if !s.is_empty() && !s.ends_with(' ') {
            s.push(' ');
        }
        s.push_str(r);
    }
    s
}

/// Name eines einzelnen Zeichens zum Vorlesen.
pub fn char_name(c: char) -> String {
    let name = match c {
        ' ' => tr("Leerzeichen", "space"),
        '\n' | '\r' => tr("Zeilenende", "new line"),
        '\t' => tr("Tabulator", "tab"),
        '.' => tr("Punkt", "dot"),
        ',' => tr("Komma", "comma"),
        '-' => tr("Bindestrich", "dash"),
        ':' => tr("Doppelpunkt", "colon"),
        ';' => tr("Semikolon", "semicolon"),
        '!' => tr("Ausrufezeichen", "exclamation mark"),
        '?' => tr("Fragezeichen", "question mark"),
        '(' => tr("Klammer auf", "left paren"),
        ')' => tr("Klammer zu", "right paren"),
        '"' => tr("Anführungszeichen", "quote"),
        '/' => tr("Schrägstrich", "slash"),
        '@' => tr("At", "at"),
        '\u{FFFC}' => tr("Objekt", "object"),
        c if c.is_uppercase() => {
            return format!("{} {c}", tr("groß", "cap"));
        }
        c => return c.to_string(),
    };
    name.to_string()
}

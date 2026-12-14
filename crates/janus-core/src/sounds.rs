//! Töne für Rollen, Zustände und Ereignisse (Klangthemen).
//!
//! Der Kern entscheidet nur, *welcher* Ton passt – als Name wie
//! `rolle-schalter` oder `zustand-aktiviert`. Welche Datei dazu gehört und
//! wie sie abgespielt wird, regelt das Klangthema in der Shell
//! (Crate `janus-sound`). Die Shell teilt dem Kern über [`SoundConfig`] mit,
//! welche Töne das aktuelle Thema hat.

use crate::tree::{Role, StateSet};
use std::collections::HashSet;

/// Wie Rollentöne eingesetzt werden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RoleSounds {
    /// Keine Rollentöne, nur Sprache.
    Off,
    /// Ton und Rollenname (Standard, gut zum Lernen der Töne).
    #[default]
    Additional,
    /// Ton statt Rollenname: kürzere Ansagen, wie bei NVDA-Audiothemen.
    Instead,
}

#[derive(Debug, Clone, Default)]
pub struct SoundConfig {
    /// Töne, die das aktuelle Thema mitbringt.
    pub available: HashSet<&'static str>,
    pub roles: RoleSounds,
}

impl SoundConfig {
    pub fn has(&self, key: &str) -> bool {
        self.available.contains(key)
    }

    /// Ton für eine Rolle, falls Rollentöne an sind und das Thema ihn hat.
    pub fn role_sound(&self, role: Role) -> Option<&'static str> {
        if self.roles == RoleSounds::Off {
            return None;
        }
        role_key(role).filter(|k| self.has(k))
    }

    /// Soll der Rollenname weggelassen werden, weil ein Ton ihn ersetzt?
    pub fn omit_role(&self, role: Role) -> bool {
        self.roles == RoleSounds::Instead && self.role_sound(role).is_some()
    }

    /// Ton für einen Zustandswechsel.
    pub fn state_sound(&self, state: StateSet, enabled: bool) -> Option<&'static str> {
        if self.roles == RoleSounds::Off {
            return None;
        }
        state_key(state, enabled).filter(|k| self.has(k))
    }
}

/// Frühere deutsche Tonnamen; Themen mit diesen Dateinamen gehen weiter.
pub const GERMAN_NAMES: &[(&str, &str)] = &[
    ("beenden", "quit"),
    ("fokusmodus", "focus-mode"),
    ("lesemodus", "browse-mode"),
    ("ende", "edge"),
    ("fehler", "error"),
    ("seite-geladen", "page-loaded"),
    ("wechsel-wine", "switch-wine"),
    ("zustand-aktiviert", "state-checked"),
    ("zustand-nicht-aktiviert", "state-unchecked"),
    ("zustand-erweitert", "state-expanded"),
    ("zustand-reduziert", "state-collapsed"),
    ("zustand-nicht-verfuegbar", "state-unavailable"),
    ("rolle-anwendung", "role-application"),
    ("rolle-fenster", "role-window"),
    ("rolle-dialog", "role-dialog"),
    ("rolle-schalter", "role-button"),
    ("rolle-kontrollfeld", "role-check-box"),
    ("rolle-auswahlschalter", "role-radio-button"),
    ("rolle-eingabefeld", "role-edit"),
    ("rolle-link", "role-link"),
    ("rolle-liste", "role-list"),
    ("rolle-listeneintrag", "role-list-item"),
    ("rolle-menue", "role-menu"),
    ("rolle-menueleiste", "role-menu-bar"),
    ("rolle-menueeintrag", "role-menu-item"),
    ("rolle-ausklappliste", "role-combo-box"),
    ("rolle-register", "role-tab"),
    ("rolle-registerleiste", "role-tab-list"),
    ("rolle-tabelle", "role-table"),
    ("rolle-zelle", "role-cell"),
    ("rolle-baumansicht", "role-tree"),
    ("rolle-baumeintrag", "role-tree-item"),
    ("rolle-dokument", "role-document"),
    ("rolle-ueberschrift", "role-heading"),
    ("rolle-schieberegler", "role-slider"),
    ("rolle-fortschritt", "role-progress-bar"),
    ("rolle-terminal", "role-terminal"),
    ("rolle-grafik", "role-image"),
    ("rolle-symbolleiste", "role-tool-bar"),
];

/// Alle Tonnamen, die ein Thema haben kann (für Themen-Ersteller und Prüfung).
pub const ALL_KEYS: &[&str] = &[
    // Ereignisse
    "start",
    "quit",
    "focus-mode",
    "browse-mode",
    "edge",
    "error",
    "page-loaded",
    "switch-wine",
    // Spracheingabe: Mikrofon an bzw. aus
    "voice-on",
    "voice-off",
    // Zustände
    "state-checked",
    "state-unchecked",
    "state-expanded",
    "state-collapsed",
    "state-unavailable",
    // Rollen
    "role-application",
    "role-window",
    "role-dialog",
    "role-button",
    "role-check-box",
    "role-radio-button",
    "role-edit",
    "role-link",
    "role-list",
    "role-list-item",
    "role-menu",
    "role-menu-bar",
    "role-menu-item",
    "role-combo-box",
    "role-tab",
    "role-tab-list",
    "role-table",
    "role-cell",
    "role-tree",
    "role-tree-item",
    "role-document",
    "role-heading",
    "role-slider",
    "role-progress-bar",
    "role-terminal",
    "role-image",
    "role-tool-bar",
];

pub fn role_key(role: Role) -> Option<&'static str> {
    Some(match role {
        Role::Application => "role-application",
        Role::Window => "role-window",
        Role::Dialog => "role-dialog",
        Role::Button => "role-button",
        Role::CheckBox => "role-check-box",
        Role::RadioButton => "role-radio-button",
        Role::Edit => "role-edit",
        Role::Link => "role-link",
        Role::List => "role-list",
        Role::ListItem => "role-list-item",
        Role::Menu => "role-menu",
        Role::MenuBar => "role-menu-bar",
        Role::MenuItem => "role-menu-item",
        Role::ComboBox => "role-combo-box",
        Role::Tab => "role-tab",
        Role::TabList => "role-tab-list",
        Role::Table => "role-table",
        Role::Cell => "role-cell",
        Role::Tree => "role-tree",
        Role::TreeItem => "role-tree-item",
        Role::Document => "role-document",
        Role::Heading => "role-heading",
        Role::Slider => "role-slider",
        Role::ProgressBar => "role-progress-bar",
        Role::Terminal => "role-terminal",
        Role::Image => "role-image",
        Role::ToolBar => "role-tool-bar",
        Role::Pane | Role::Text | Role::Label | Role::Unknown => return None,
    })
}

pub fn state_key(state: StateSet, enabled: bool) -> Option<&'static str> {
    Some(match (state, enabled) {
        (s, true) if s == StateSet::CHECKED => "state-checked",
        (s, false) if s == StateSet::CHECKED => "state-unchecked",
        (s, true) if s == StateSet::EXPANDED => "state-expanded",
        (s, false) if s == StateSet::EXPANDED => "state-collapsed",
        (s, true) if s == StateSet::DISABLED => "state-unavailable",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_role_key_is_listed() {
        for r in [
            Role::Button,
            Role::CheckBox,
            Role::Link,
            Role::Heading,
            Role::Image,
        ] {
            assert!(ALL_KEYS.contains(&role_key(r).unwrap()));
        }
    }

    #[test]
    fn modes() {
        let mut c = SoundConfig::default();
        assert_eq!(c.role_sound(Role::Button), None);
        c.available.insert("role-button");
        assert_eq!(c.role_sound(Role::Button), Some("role-button"));
        assert!(!c.omit_role(Role::Button));
        c.roles = RoleSounds::Instead;
        assert!(c.omit_role(Role::Button));
        assert!(!c.omit_role(Role::Link)); // kein Ton im Thema → Wort bleibt
        c.roles = RoleSounds::Off;
        assert_eq!(c.role_sound(Role::Button), None);
    }
}

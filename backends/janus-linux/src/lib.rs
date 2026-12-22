//! Linux-Backend: AT-SPI über D-Bus.
//!
//! Liest Linux-Programme (GTK, Qt, Firefox, LibreOffice …) aus. Die
//! D-Bus-Anbindung ist selbst geschrieben ([`dbus`]), damit Janus ohne
//! externe Crates baut. Die eigentliche Logik steckt in [`atspi`].

#[cfg(not(unix))]
use janus_core::platform::{AccessibilityBackend, BoxError};
use janus_core::Role;
#[cfg(not(unix))]
use janus_core::{Action, Input};
#[cfg(not(unix))]
use std::sync::mpsc::Sender;

/// Übersetzt den AT-SPI-Rollennamen (`Accessible.GetRoleName`, z. B.
/// "push button") in eine Janus-Rolle. Die Namen sind seit Jahren stabil.
pub fn map_role(atspi_role_name: &str) -> Role {
    match atspi_role_name {
        "application" => Role::Application,
        "frame" | "window" => Role::Window,
        "dialog" | "alert" | "file chooser" => Role::Dialog,
        "panel" | "filler" | "scroll pane" | "section" | "grouping" | "split pane" | "viewport"
        | "layered pane" | "root pane" | "internal frame" | "landmark" | "form" | "article"
        | "block quote" => Role::Pane,
        "tool bar" => Role::ToolBar,
        "push button" | "toggle button" | "button" => Role::Button,
        "check box" | "check menu item" | "switch" => Role::CheckBox,
        "radio button" | "radio menu item" => Role::RadioButton,
        "text" | "entry" | "password text" | "spin button" => Role::Edit,
        "label" | "static" | "caption" | "status bar" => Role::Label,
        "paragraph" => Role::Text,
        "link" => Role::Link,
        "list" | "list box" => Role::List,
        "list item" | "icon" => Role::ListItem,
        "menu" | "popup menu" => Role::Menu,
        "menu bar" => Role::MenuBar,
        "menu item" => Role::MenuItem,
        "combo box" => Role::ComboBox,
        "page tab" => Role::Tab,
        "page tab list" => Role::TabList,
        "table" => Role::Table,
        "table cell"
        | "column header"
        | "row header"
        | "table column header"
        | "table row header" => Role::Cell,
        "tree" | "tree table" => Role::Tree,
        "tree item" => Role::TreeItem,
        "document frame" | "document web" | "document text" => Role::Document,
        "heading" => Role::Heading,
        "slider" => Role::Slider,
        "progress bar" => Role::ProgressBar,
        "terminal" => Role::Terminal,
        _ => Role::Unknown,
    }
}

#[cfg(unix)]
pub mod atspi;
#[cfg(target_os = "linux")]
pub mod console;
#[cfg(unix)]
pub mod dbus;
#[cfg(target_os = "linux")]
pub mod evdev;
#[cfg(unix)]
pub mod focus_frame;
#[cfg(unix)]
pub mod wayland;
#[cfg(unix)]
pub mod wine_bridge;
pub mod x11;

#[cfg(unix)]
pub use atspi::AtspiBackend;
#[cfg(target_os = "linux")]
pub use console::ConsoleBackend;

/// Auf Nicht-Unix-Systemen gibt es kein AT-SPI.
#[cfg(not(unix))]
#[derive(Default)]
pub struct AtspiBackend;

#[cfg(not(unix))]
impl AtspiBackend {
    pub fn new() -> Self {
        AtspiBackend
    }
}

#[cfg(not(unix))]
impl AccessibilityBackend for AtspiBackend {
    fn name(&self) -> &str {
        "AT-SPI"
    }
    fn start(&mut self, _tx: Sender<Input>) -> Result<(), BoxError> {
        Err(janus_core::i18n::tr(
            "AT-SPI gibt es nur unter Linux",
            "AT-SPI is only available on Linux",
        )
        .into())
    }
    fn perform(&mut self, _action: &Action) -> Result<(), BoxError> {
        Err(janus_core::i18n::tr(
            "AT-SPI gibt es nur unter Linux",
            "AT-SPI is only available on Linux",
        )
        .into())
    }
}

// ───────────────────── Fensterumschalter (Alt+Tab) ─────────────────────

use janus_core::platform::{BoxError, WindowSwitcher};
use janus_core::WindowEntry;

fn entries(v: Vec<(u32, String, String)>) -> Vec<WindowEntry> {
    v.into_iter()
        .map(|(id, title, app)| WindowEntry {
            id: id.to_string(),
            title,
            app,
        })
        .collect()
}

fn parse_id(id: &str) -> Result<u32, BoxError> {
    id.parse()
        .map_err(|_| janus_core::i18n::tr("ungültige Fensterkennung", "invalid window ID").into())
}

impl WindowSwitcher for x11::X11Switcher {
    fn name(&self) -> &str {
        "X11"
    }
    fn list(&mut self) -> Result<Vec<WindowEntry>, BoxError> {
        Ok(entries(x11::X11Switcher::list(self)?))
    }
    fn activate(&mut self, id: &str) -> Result<(), BoxError> {
        x11::X11Switcher::activate(self, parse_id(id)?)
    }
}

impl WindowSwitcher for wayland::WaylandSwitcher {
    fn name(&self) -> &str {
        "Wayland"
    }
    fn list(&mut self) -> Result<Vec<WindowEntry>, BoxError> {
        Ok(entries(wayland::WaylandSwitcher::list(self)?))
    }
    fn activate(&mut self, id: &str) -> Result<(), BoxError> {
        wayland::WaylandSwitcher::activate(self, parse_id(id)?)
    }
}

/// Sucht den passenden Fensterumschalter für diese Sitzung.
///
/// Unter Wayland nie X11 nehmen: Über XWayland sähe Janus nur die alten
/// X11-Programme, nicht alle Fenster.
pub fn window_switcher() -> Result<Box<dyn WindowSwitcher>, String> {
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some()
        || std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland");
    if wayland {
        return wayland::WaylandSwitcher::connect()
            .map(|s| Box::new(s) as Box<dyn WindowSwitcher>)
            .map_err(|e| {
                format!(
                    "{e}. Dieser Wayland-Desktop lässt kein fremdes Programm Fenster \
                     umschalten (z. B. GNOME, KDE); Alt+Tab bleibt beim Desktop"
                )
            });
    }
    x11::X11Switcher::connect()
        .map(|s| Box::new(s) as Box<dyn WindowSwitcher>)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles() {
        assert_eq!(map_role("push button"), Role::Button);
        assert_eq!(map_role("check box"), Role::CheckBox);
        assert_eq!(map_role("frame"), Role::Window);
        assert_eq!(map_role("irgendwas"), Role::Unknown);
    }
}

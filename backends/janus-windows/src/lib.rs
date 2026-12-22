//! Windows-Backend: UI Automation (später auch MSAA/IA2).
//!
//! **Stand: Gerüst.** Die Rollenübersetzung ist fertig und getestet, die
//! UIA-Anbindung fehlt noch. Wie sie aus Verbatim übernommen wird, steht in
//! `PLAN.md` in diesem Ordner.

use janus_core::platform::{AccessibilityBackend, BoxError};
use janus_core::{Action, Input, Role};
use std::sync::mpsc::Sender;

/// Übersetzt eine UIA-ControlTypeId (`UIA_ButtonControlTypeId` = 50000 …)
/// in eine Janus-Rolle. Die Zahlen sind fest von Microsoft vergeben.
pub fn map_control_type(id: i32) -> Role {
    match id {
        50000 | 50031 => Role::Button, // Button, SplitButton
        50002 => Role::CheckBox,
        50003 => Role::ComboBox,
        50004 => Role::Edit,
        50005 => Role::Link,
        50007 | 50029 => Role::ListItem, // ListItem, DataItem
        50008 => Role::List,
        50009 => Role::Menu,
        50010 => Role::MenuBar,
        50011 => Role::MenuItem,
        50012 => Role::ProgressBar,
        50013 => Role::RadioButton,
        50015 => Role::Slider,
        50016 => Role::Edit, // Spinner
        50018 => Role::TabList,
        50019 => Role::Tab,
        50020 => Role::Text,
        50021 => Role::ToolBar,
        50023 => Role::Tree,
        50024 => Role::TreeItem,
        50026 | 50033 => Role::Pane,  // Group, Pane
        50028 | 50036 => Role::Table, // DataGrid, Table
        50030 => Role::Document,
        50032 => Role::Window,
        _ => Role::Unknown,
    }
}

/// Läuft dieses Programm unter Wine? Dann gibt es die Wine-Version zurück.
///
/// Wine stellt in seiner `ntdll.dll` die Funktion `wine_get_version` bereit,
/// die es unter echtem Windows nicht gibt. Unter Linux und echtem Windows:
/// `None`.
pub fn wine_version() -> Option<String> {
    #[cfg(windows)]
    {
        use std::ffi::{c_char, c_void, CStr};
        #[link(name = "kernel32")]
        extern "system" {
            fn GetModuleHandleA(name: *const u8) -> *mut c_void;
            fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
        }
        // SAFETY: nullterminierte Namen; ntdll ist in jedem Prozess geladen.
        unsafe {
            let ntdll = GetModuleHandleA(b"ntdll.dll\0".as_ptr());
            if ntdll.is_null() {
                return None;
            }
            let f = GetProcAddress(ntdll, b"wine_get_version\0".as_ptr());
            if f.is_null() {
                return None;
            }
            let get: extern "C" fn() -> *const c_char = std::mem::transmute(f);
            let v = get();
            if v.is_null() {
                return Some(janus_core::i18n::tr("unbekannt", "unknown").into());
            }
            Some(CStr::from_ptr(v).to_string_lossy().into_owned())
        }
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[derive(Default)]
pub struct UiaBackend;

impl AccessibilityBackend for UiaBackend {
    fn name(&self) -> &str {
        "UI Automation"
    }

    fn start(&mut self, _tx: Sender<Input>) -> Result<(), BoxError> {
        // TODO (siehe PLAN.md):
        // 1. COM initialisieren, CUIAutomation8 erzeugen.
        // 2. FocusChanged-, PropertyChanged-, StructureChanged- und
        //    Notification-Handler registrieren.
        // 3. Pro Anwendung einen "Outpost"-Thread, damit hängende Programme
        //    Janus nicht blockieren (Verbatim).
        Err(janus_core::i18n::tr(
            "UIA-Backend ist noch nicht umgesetzt (siehe backends/janus-windows/PLAN.md)",
            "UIA backend is not implemented yet (see backends/janus-windows/PLAN.md)",
        )
        .into())
    }

    fn perform(&mut self, action: &Action) -> Result<(), BoxError> {
        // Activate → InvokePattern.Invoke() bzw. TogglePattern.Toggle()
        // Focus    → IUIAutomationElement::SetFocus()
        Err(janus_core::trf!(
            "UIA: {action:?} noch nicht umgesetzt",
            "UIA: {action:?} not implemented yet"
        )
        .into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_types() {
        assert_eq!(map_control_type(50000), Role::Button);
        assert_eq!(map_control_type(50004), Role::Edit);
        assert_eq!(map_control_type(50032), Role::Window);
        assert_eq!(map_control_type(1), Role::Unknown);
    }
}

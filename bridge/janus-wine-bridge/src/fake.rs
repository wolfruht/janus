//! Nachgebaute Windows-Fenster für Tests und Vorführungen unter Linux.

use crate::{Hwnd, WinApi};
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Debug, Clone, Default)]
pub struct FakeWindow {
    pub class: String,
    pub style: u32,
    pub text: String,
    pub children: Vec<Hwnd>,
    pub check: u32,
    pub items: Vec<String>,
    pub cursel: Option<usize>,
    pub hidden: bool,
}

#[derive(Default)]
struct Inner {
    windows: HashMap<Hwnd, FakeWindow>,
    parents: HashMap<Hwnd, Hwnd>,
    foreground: Option<Hwnd>,
    focus: Option<Hwnd>,
    clicked: Vec<Hwnd>,
}

/// Eine Handvoll Fenster im Speicher, die sich wie Win32 verhalten.
#[derive(Default)]
pub struct FakeApi {
    inner: RefCell<Inner>,
    pub pid: u32,
    pub exe: String,
}

impl FakeApi {
    pub fn add(&self, h: Hwnd, parent: Option<Hwnd>, w: FakeWindow) {
        let mut i = self.inner.borrow_mut();
        if let Some(p) = parent {
            i.parents.insert(h, p);
            if let Some(pw) = i.windows.get_mut(&p) {
                pw.children.push(h);
            }
        }
        i.windows.insert(h, w);
    }

    fn win(class: &str, style: u32, text: &str) -> FakeWindow {
        FakeWindow {
            class: class.into(),
            style,
            text: text.into(),
            ..Default::default()
        }
    }

    /// "Speichern unter"-Dialog von Notepad, wie er in Wine aussieht.
    pub fn save_dialog() -> FakeApi {
        let api = FakeApi {
            pid: 42,
            exe: "C:\\windows\\system32\\notepad.exe".into(),
            ..Default::default()
        };
        const TAB: u32 = crate::WS_TABSTOP | 0x5000_0000;
        api.add(
            0x100,
            None,
            Self::win("#32770", 0x94C8_0000, "Speichern unter"),
        );
        api.add(
            0x101,
            Some(0x100),
            Self::win("Static", 0x5000_0000, "Datei&name:"),
        );
        api.add(0x102, Some(0x100), Self::win("Edit", TAB, "brief.txt"));
        api.add(
            0x103,
            Some(0x100),
            FakeWindow {
                check: 1,
                ..Self::win("Button", TAB | 3, "Als &UTF-8 speichern")
            },
        );
        api.add(
            0x104,
            Some(0x100),
            Self::win("Button", TAB | 1, "&Speichern"),
        );
        api.add(
            0x106,
            Some(0x100),
            Self::win("Static", 0x5000_0000, "&Kodierung:"),
        );
        api.add(
            0x105,
            Some(0x100),
            FakeWindow {
                items: vec!["ANSI".into(), "UTF-8".into(), "UTF-16".into()],
                cursel: Some(2),
                ..Self::win("ListBox", TAB, "")
            },
        );
        api.add(
            0x107,
            Some(0x100),
            FakeWindow {
                hidden: true,
                ..Self::win("Button", TAB, "Unsichtbar")
            },
        );
        {
            let mut i = api.inner.borrow_mut();
            i.foreground = Some(0x100);
            i.focus = Some(0x102);
        }
        api
    }

    /// Zweites Fenster (Hauptfenster von Notepad) nach vorne holen.
    pub fn add_second_window_for_test(&self) {
        self.add(
            0x200,
            None,
            Self::win("Notepad", 0x14CF_0000, "Unbenannt - Editor"),
        );
        self.add(
            0x201,
            Some(0x200),
            Self::win("Edit", 0x5020_0004, "Liebe Grüße aus Augsburg"),
        );
        let mut i = self.inner.borrow_mut();
        i.windows.remove(&0x100);
        i.foreground = Some(0x200);
        i.focus = Some(0x201);
    }

    pub fn set_focus_for_test(&self, h: Hwnd) {
        self.inner.borrow_mut().focus = Some(h);
    }

    pub fn toggle_for_test(&self, h: Hwnd) {
        if let Some(w) = self.inner.borrow_mut().windows.get_mut(&h) {
            w.check = 1 - w.check.min(1);
        }
    }

    pub fn set_text_for_test(&self, h: Hwnd, t: &str) {
        if let Some(w) = self.inner.borrow_mut().windows.get_mut(&h) {
            w.text = t.into();
        }
    }

    pub fn clicked(&self) -> Vec<Hwnd> {
        self.inner.borrow().clicked.clone()
    }

    pub fn cursel(&self, h: Hwnd) -> Option<usize> {
        self.inner.borrow().windows.get(&h).and_then(|w| w.cursel)
    }

    fn get<T>(&self, h: Hwnd, f: impl Fn(&FakeWindow) -> T, default: T) -> T {
        self.inner
            .borrow()
            .windows
            .get(&h)
            .map(f)
            .unwrap_or(default)
    }
}

impl WinApi for FakeApi {
    fn foreground(&self) -> Option<Hwnd> {
        self.inner.borrow().foreground
    }
    fn focus(&self, _top: Hwnd) -> Option<Hwnd> {
        self.inner.borrow().focus
    }
    fn first_child(&self, h: Hwnd) -> Option<Hwnd> {
        self.get(h, |w| w.children.first().copied(), None)
    }
    fn next_sibling(&self, h: Hwnd) -> Option<Hwnd> {
        let i = self.inner.borrow();
        let p = i.parents.get(&h)?;
        let sib = &i.windows.get(p)?.children;
        let pos = sib.iter().position(|x| *x == h)?;
        sib.get(pos + 1).copied()
    }
    fn class(&self, h: Hwnd) -> String {
        self.get(h, |w| w.class.clone(), String::new())
    }
    fn style(&self, h: Hwnd) -> u32 {
        self.get(h, |w| w.style, 0)
    }
    fn text(&self, h: Hwnd) -> String {
        self.get(h, |w| w.text.clone(), String::new())
    }
    fn visible(&self, h: Hwnd) -> bool {
        self.get(h, |w| !w.hidden, false)
    }
    fn pid(&self, _h: Hwnd) -> u32 {
        self.pid
    }
    fn process_name(&self, _pid: u32) -> String {
        self.exe.clone()
    }
    fn button_check(&self, h: Hwnd) -> u32 {
        self.get(h, |w| w.check, 0)
    }
    fn list_count(&self, h: Hwnd) -> usize {
        self.get(h, |w| w.items.len(), 0)
    }
    fn list_cursel(&self, h: Hwnd) -> Option<usize> {
        self.get(h, |w| w.cursel, None)
    }
    fn list_text(&self, h: Hwnd, i: usize) -> String {
        self.get(
            h,
            |w| w.items.get(i).cloned().unwrap_or_default(),
            String::new(),
        )
    }
    fn range(&self, _h: Hwnd, _progress: bool) -> Option<(i32, i32, i32)> {
        None
    }
    fn click(&self, h: Hwnd) {
        self.inner.borrow_mut().clicked.push(h);
        self.toggle_if_checkbox(h);
    }
    fn set_focus(&self, h: Hwnd) {
        self.inner.borrow_mut().focus = Some(h);
    }
    fn list_select(&self, h: Hwnd, i: usize) {
        if let Some(w) = self.inner.borrow_mut().windows.get_mut(&h) {
            w.cursel = Some(i);
        }
    }
}

impl FakeApi {
    fn toggle_if_checkbox(&self, h: Hwnd) {
        let is_check = self.get(
            h,
            |w| crate::kind(&w.class, w.style) == crate::Kind::CheckBox,
            false,
        );
        if is_check {
            self.toggle_for_test(h);
        }
    }
}

//! Die echte Windows-Schicht der Brücke (nur unter Windows bzw. Wine).
//!
//! Bewusst ohne externe Crates: nur die nötigen Funktionen aus `user32` und
//! `kernel32`, direkt deklariert. Alle Nachrichten an fremde Fenster gehen über
//! `SendMessageTimeoutW` mit `SMTO_ABORTIFHUNG`, damit ein hängendes Programm
//! die Brücke nicht einfriert. `WM_GETTEXT` und `LB_GETTEXT` werden von
//! Windows und Wine automatisch zwischen Prozessen übertragen.

use crate::{Hwnd, WinApi};
use std::ffi::{c_char, c_void, CStr};

type Bool = i32;
type Handle = isize;

#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct GuiThreadInfo {
    cb_size: u32,
    flags: u32,
    hwnd_active: Hwnd,
    hwnd_focus: Hwnd,
    hwnd_capture: Hwnd,
    hwnd_menu_owner: Hwnd,
    hwnd_move_size: Hwnd,
    hwnd_caret: Hwnd,
    rc_caret: Rect,
}

#[link(name = "user32")]
extern "system" {
    fn GetForegroundWindow() -> Hwnd;
    fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
    fn GetGUIThreadInfo(tid: u32, info: *mut GuiThreadInfo) -> Bool;
    fn GetWindow(hwnd: Hwnd, cmd: u32) -> Hwnd;
    fn GetClassNameW(hwnd: Hwnd, buf: *mut u16, max: i32) -> i32;
    #[cfg(target_pointer_width = "64")]
    fn GetWindowLongPtrW(hwnd: Hwnd, index: i32) -> isize;
    #[cfg(not(target_pointer_width = "64"))]
    fn GetWindowLongW(hwnd: Hwnd, index: i32) -> i32;
    fn IsWindowVisible(hwnd: Hwnd) -> Bool;
    fn SendMessageTimeoutW(
        hwnd: Hwnd,
        msg: u32,
        wparam: usize,
        lparam: isize,
        flags: u32,
        timeout: u32,
        result: *mut usize,
    ) -> isize;
    fn PostMessageW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> Bool;
    fn GetAncestor(hwnd: Hwnd, flags: u32) -> Hwnd;
    fn SetForegroundWindow(hwnd: Hwnd) -> Bool;
    fn SetFocus(hwnd: Hwnd) -> Hwnd;
    fn AttachThreadInput(attach: u32, to: u32, attach_flag: Bool) -> Bool;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentThreadId() -> u32;
    fn OpenProcess(access: u32, inherit: Bool, pid: u32) -> Handle;
    fn QueryFullProcessImageNameW(h: Handle, flags: u32, buf: *mut u16, size: *mut u32) -> Bool;
    fn CloseHandle(h: Handle) -> Bool;
    fn GetModuleHandleA(name: *const u8) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

const GW_HWNDNEXT: u32 = 2;
const GW_CHILD: u32 = 5;
const GA_PARENT: u32 = 1;
const GA_ROOT: u32 = 2;
const GWL_STYLE: i32 = -16;
const GWLP_ID: i32 = -12;
const SMTO_ABORTIFHUNG: u32 = 0x0002;
const TIMEOUT_MS: u32 = 300;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

const WM_GETTEXT: u32 = 0x000D;
const WM_GETTEXTLENGTH: u32 = 0x000E;
const WM_COMMAND: u32 = 0x0111;
const BM_GETCHECK: u32 = 0x00F0;
const BM_CLICK: u32 = 0x00F5;
const LB_SETCURSEL: u32 = 0x0186;
const LB_GETCURSEL: u32 = 0x0188;
const LB_GETTEXT: u32 = 0x0189;
const LB_GETTEXTLEN: u32 = 0x018A;
const LB_GETCOUNT: u32 = 0x018B;
const LB_GETCARETINDEX: u32 = 0x019F;
const LBN_SELCHANGE: usize = 1;
const LBS_OWNERDRAWFIXED: u32 = 0x0010;
const LBS_OWNERDRAWVARIABLE: u32 = 0x0020;
const LBS_HASSTRINGS: u32 = 0x0040;
const TBM_GETPOS: u32 = 0x0400;
const TBM_GETRANGEMIN: u32 = 0x0401;
const TBM_GETRANGEMAX: u32 = 0x0402;
const PBM_GETRANGE: u32 = 0x0407;
const PBM_GETPOS: u32 = 0x0408;

/// Gibt die Wine-Version zurück, wenn das Programm unter Wine läuft.
pub fn wine_version() -> Option<String> {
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

pub struct Win32Api;

impl Win32Api {
    pub fn new() -> Self {
        Win32Api
    }

    /// Nachricht mit Zeitlimit schicken; `None` bei Zeitüberschreitung.
    fn send(&self, h: Hwnd, msg: u32, wparam: usize, lparam: isize) -> Option<usize> {
        let mut result: usize = 0;
        // SAFETY: Handle kann ungültig sein, dann gibt die Funktion 0 zurück.
        let ok = unsafe {
            SendMessageTimeoutW(
                h,
                msg,
                wparam,
                lparam,
                SMTO_ABORTIFHUNG,
                TIMEOUT_MS,
                &mut result,
            )
        };
        (ok != 0).then_some(result)
    }

    fn long(&self, h: Hwnd, index: i32) -> isize {
        // SAFETY: liefert 0 bei ungültigem Handle.
        #[cfg(target_pointer_width = "64")]
        unsafe {
            GetWindowLongPtrW(h, index)
        }
        #[cfg(not(target_pointer_width = "64"))]
        unsafe {
            GetWindowLongW(h, index) as isize
        }
    }

    fn opt(h: Hwnd) -> Option<Hwnd> {
        (h != 0).then_some(h)
    }
}

impl Default for Win32Api {
    fn default() -> Self {
        Self::new()
    }
}

impl WinApi for Win32Api {
    fn foreground(&self) -> Option<Hwnd> {
        // SAFETY: keine Vorbedingungen.
        Self::opt(unsafe { GetForegroundWindow() })
    }

    fn focus(&self, top: Hwnd) -> Option<Hwnd> {
        // SAFETY: Struktur wird genullt und ihre Größe gesetzt.
        unsafe {
            let tid = GetWindowThreadProcessId(top, std::ptr::null_mut());
            if tid == 0 {
                return None;
            }
            let mut info: GuiThreadInfo = std::mem::zeroed();
            info.cb_size = std::mem::size_of::<GuiThreadInfo>() as u32;
            if GetGUIThreadInfo(tid, &mut info) == 0 {
                return None;
            }
            Self::opt(info.hwnd_focus)
        }
    }

    fn first_child(&self, h: Hwnd) -> Option<Hwnd> {
        // SAFETY: liefert 0, wenn es kein Kind gibt.
        Self::opt(unsafe { GetWindow(h, GW_CHILD) })
    }

    fn next_sibling(&self, h: Hwnd) -> Option<Hwnd> {
        // SAFETY: wie oben.
        Self::opt(unsafe { GetWindow(h, GW_HWNDNEXT) })
    }

    fn class(&self, h: Hwnd) -> String {
        let mut buf = [0u16; 256];
        // SAFETY: Puffer mit passender Größe.
        let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32) };
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }

    fn style(&self, h: Hwnd) -> u32 {
        self.long(h, GWL_STYLE) as u32
    }

    fn text(&self, h: Hwnd) -> String {
        let Some(len) = self.send(h, WM_GETTEXTLENGTH, 0, 0) else {
            return String::new();
        };
        if len == 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len.min(32_000) + 1];
        let n = self
            .send(h, WM_GETTEXT, buf.len(), buf.as_mut_ptr() as isize)
            .unwrap_or(0)
            .min(buf.len());
        String::from_utf16_lossy(&buf[..n])
    }

    fn visible(&self, h: Hwnd) -> bool {
        // SAFETY: keine Vorbedingungen.
        unsafe { IsWindowVisible(h) != 0 }
    }

    fn pid(&self, h: Hwnd) -> u32 {
        let mut pid = 0u32;
        // SAFETY: Zeiger auf lokale Variable.
        unsafe { GetWindowThreadProcessId(h, &mut pid) };
        pid
    }

    fn process_name(&self, pid: u32) -> String {
        // SAFETY: Handle wird geprüft und geschlossen.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h == 0 {
                return String::new();
            }
            let mut buf = [0u16; 1024];
            let mut size = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut size);
            CloseHandle(h);
            if ok == 0 {
                return String::new();
            }
            String::from_utf16_lossy(&buf[..size as usize])
        }
    }

    fn button_check(&self, h: Hwnd) -> u32 {
        self.send(h, BM_GETCHECK, 0, 0).unwrap_or(0) as u32
    }

    fn list_count(&self, h: Hwnd) -> usize {
        match self.send(h, LB_GETCOUNT, 0, 0) {
            Some(n) if (n as isize) >= 0 => n,
            _ => 0,
        }
    }

    fn list_cursel(&self, h: Hwnd) -> Option<usize> {
        let valid = |r: Option<usize>| r.filter(|n| (*n as isize) >= 0);
        valid(self.send(h, LB_GETCARETINDEX, 0, 0))
            .or_else(|| valid(self.send(h, LB_GETCURSEL, 0, 0)))
    }

    fn list_text(&self, h: Hwnd, i: usize) -> String {
        let style = self.style(h);
        let owner_draw = style & (LBS_OWNERDRAWFIXED | LBS_OWNERDRAWVARIABLE) != 0;
        if owner_draw && style & LBS_HASSTRINGS == 0 {
            // Selbst gezeichnete Liste ohne Text: wenigstens die Nummer.
            return janus_core::trf!("Eintrag {}", "Entry {}", i + 1);
        }
        let len = match self.send(h, LB_GETTEXTLEN, i, 0) {
            Some(n) if (n as isize) >= 0 => n,
            _ => return String::new(),
        };
        let mut buf = vec![0u16; len.min(32_000) + 1];
        let n = match self.send(h, LB_GETTEXT, i, buf.as_mut_ptr() as isize) {
            Some(n) if (n as isize) >= 0 => n.min(buf.len()),
            _ => 0,
        };
        String::from_utf16_lossy(&buf[..n])
    }

    fn range(&self, h: Hwnd, progress: bool) -> Option<(i32, i32, i32)> {
        if progress {
            let pos = self.send(h, PBM_GETPOS, 0, 0)? as i32;
            let min = self.send(h, PBM_GETRANGE, 1, 0)? as i32;
            let max = self.send(h, PBM_GETRANGE, 0, 0)? as i32;
            Some((pos, min, max))
        } else {
            let pos = self.send(h, TBM_GETPOS, 0, 0)? as i32;
            let min = self.send(h, TBM_GETRANGEMIN, 0, 0)? as i32;
            let max = self.send(h, TBM_GETRANGEMAX, 0, 0)? as i32;
            Some((pos, min, max))
        }
    }

    fn click(&self, h: Hwnd) {
        // Posten statt senden: Öffnet der Schalter einen Dialog, wartet die
        // Brücke nicht, bis er wieder zu ist.
        // SAFETY: keine Vorbedingungen.
        unsafe { PostMessageW(h, BM_CLICK, 0, 0) };
    }

    fn set_focus(&self, h: Hwnd) {
        // SetFocus wirkt nur im eigenen Eingabe-Thread; deshalb kurz an den
        // Thread des Programms anhängen.
        // SAFETY: Handles dürfen ungültig sein, dann passiert nichts.
        unsafe {
            let top = GetAncestor(h, GA_ROOT);
            let tid = GetWindowThreadProcessId(h, std::ptr::null_mut());
            let me = GetCurrentThreadId();
            let attached = tid != 0 && tid != me && AttachThreadInput(me, tid, 1) != 0;
            if top != 0 {
                SetForegroundWindow(top);
            }
            SetFocus(h);
            if attached {
                AttachThreadInput(me, tid, 0);
            }
        }
    }

    fn list_select(&self, h: Hwnd, i: usize) {
        if self.send(h, LB_SETCURSEL, i, 0).is_none() {
            return;
        }
        // Dem Dialog Bescheid sagen, als hätte man selbst ausgewählt.
        let id = self.long(h, GWLP_ID) as usize & 0xFFFF;
        // SAFETY: keine Vorbedingungen.
        unsafe {
            let parent = GetAncestor(h, GA_PARENT);
            if parent != 0 {
                PostMessageW(parent, WM_COMMAND, (LBN_SELCHANGE << 16) | id, h);
            }
        }
    }
}

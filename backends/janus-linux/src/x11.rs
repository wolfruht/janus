//! Erkennt das aktive Fenster unter X11 und ob es zu einem Wine-Programm gehört.
//!
//! Wine-Programme erscheinen nicht über AT-SPI. Damit Janus trotzdem weiß,
//! dass du gerade in einem Windows-Programm bist, beobachtet es die
//! Eigenschaft `_NET_ACTIVE_WINDOW` des Fenstermanagers und prüft beim
//! Wechsel, wem das Fenster gehört:
//!
//! * `WM_CLASS` endet bei Wine auf `.exe` (z. B. `notepad.exe`),
//! * der Prozess (`_NET_WM_PID`) ist `wine-preloader`/`wine64-preloader`
//!   oder seine Kommandozeile endet auf `.exe`.
//!
//! Dafür spricht dieses Modul selbst das X11-Protokoll über den Unix-Socket –
//! ohne Xlib und ohne externe Crates. Unter Wayland laufen Wine-Programme über
//! XWayland; ob der Fenstermanager das aktive Fenster dort meldet, hängt vom
//! Desktop ab. Linux Mint (Cinnamon) nutzt standardmäßig X11.

use janus_core::{Event, Input};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::mpsc::Sender;

pub type Error = Box<dyn std::error::Error + Send + Sync>;

const PROPERTY_NOTIFY: u8 = 28;
const PROPERTY_CHANGE_MASK: u32 = 0x0040_0000;
const CW_EVENT_MASK: u32 = 0x0800;
const ATOM_STRING: u32 = 31;
const ATOM_WM_NAME: u32 = 39;
const ATOM_WM_CLASS: u32 = 67;

fn pad4(n: usize) -> usize {
    (4 - n % 4) % 4
}

/// Eine Verbindung zum X-Server.
pub struct X11 {
    stream: UnixStream,
    seq: u16,
    pub root: u32,
    id_base: u32,
    next_id: u32,
    events: VecDeque<[u8; 32]>,
}

/// Displaynummer aus `DISPLAY`, z. B. `:0`, `:1.0`, `unix:0`.
pub fn display_number(display: &str) -> Option<u32> {
    let after = display.rsplit_once(':')?.1;
    after.split('.').next()?.parse().ok()
}

/// Liest das Cookie für ein Display aus `~/.Xauthority` (Format von xauth).
pub fn find_cookie(data: &[u8], display: u32) -> Option<Vec<u8>> {
    let mut i = 0;
    let read = |i: &mut usize| -> Option<Vec<u8>> {
        let len = u16::from_be_bytes(data.get(*i..*i + 2)?.try_into().ok()?) as usize;
        let v = data.get(*i + 2..*i + 2 + len)?.to_vec();
        *i += 2 + len;
        Some(v)
    };
    let want = display.to_string();
    while i + 2 <= data.len() {
        i += 2; // family
        let _addr = read(&mut i)?;
        let number = read(&mut i)?;
        let name = read(&mut i)?;
        let cookie = read(&mut i)?;
        if name == b"MIT-MAGIC-COOKIE-1" && (number.is_empty() || number == want.as_bytes()) {
            return Some(cookie);
        }
    }
    None
}

impl X11 {
    /// Verbindet mit dem Display aus `DISPLAY`.
    pub fn connect() -> Result<X11, Error> {
        let display = std::env::var("DISPLAY").map_err(|_| {
            janus_core::i18n::tr(
                "DISPLAY ist nicht gesetzt (kein X11)",
                "DISPLAY is not set (no X11)",
            )
        })?;
        let n = display_number(&display).ok_or(janus_core::i18n::tr(
            "DISPLAY nicht verständlich",
            "DISPLAY not understandable",
        ))?;
        let stream = UnixStream::connect(format!("/tmp/.X11-unix/X{n}"))?;
        let auth_file = std::env::var_os("XAUTHORITY")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".Xauthority"))
            });
        let cookie = auth_file
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|d| find_cookie(&d, n));
        X11::setup(stream, cookie)
    }

    fn setup(mut stream: UnixStream, cookie: Option<Vec<u8>>) -> Result<X11, Error> {
        let (name, data): (&[u8], Vec<u8>) = match &cookie {
            Some(c) => (b"MIT-MAGIC-COOKIE-1", c.clone()),
            None => (b"", Vec::new()),
        };
        let mut req = vec![b'l', 0];
        req.extend_from_slice(&11u16.to_le_bytes());
        req.extend_from_slice(&0u16.to_le_bytes());
        req.extend_from_slice(&(name.len() as u16).to_le_bytes());
        req.extend_from_slice(&(data.len() as u16).to_le_bytes());
        req.extend_from_slice(&[0, 0]);
        req.extend_from_slice(name);
        req.extend(std::iter::repeat(0).take(pad4(name.len())));
        req.extend_from_slice(&data);
        req.extend(std::iter::repeat(0).take(pad4(data.len())));
        stream.write_all(&req)?;

        let mut head = [0u8; 8];
        stream.read_exact(&mut head)?;
        let extra = u16::from_le_bytes([head[6], head[7]]) as usize * 4;
        let mut body = vec![0u8; extra];
        stream.read_exact(&mut body)?;
        if head[0] != 1 {
            let reason =
                String::from_utf8_lossy(&body[..(head[1] as usize).min(body.len())]).into_owned();
            return Err(format!("X-Server lehnt Verbindung ab: {reason}").into());
        }
        let u32_at = |o: usize| u32::from_le_bytes(body[o..o + 4].try_into().unwrap());
        let id_base = u32_at(4);
        let vendor_len = u16::from_le_bytes([body[16], body[17]]) as usize;
        let n_formats = body[21] as usize;
        let screen = 32 + vendor_len + pad4(vendor_len) + 8 * n_formats;
        let root = u32_at(screen);
        Ok(X11 {
            stream,
            seq: 0,
            root,
            id_base,
            next_id: 1,
            events: VecDeque::new(),
        })
    }

    fn send(&mut self, req: &[u8]) -> Result<u16, Error> {
        self.stream.write_all(req)?;
        self.seq = self.seq.wrapping_add(1);
        Ok(self.seq)
    }

    /// Liest Pakete, bis die Antwort auf `seq` da ist; Ereignisse werden gemerkt.
    fn reply(&mut self, seq: u16) -> Result<Vec<u8>, Error> {
        loop {
            let mut p = [0u8; 32];
            self.stream.read_exact(&mut p)?;
            match p[0] {
                0 => {
                    let s = u16::from_le_bytes([p[2], p[3]]);
                    if s == seq {
                        return Err(janus_core::trf!(
                            "X11-Fehler {} bei Anfrage {s}",
                            "X11 error {} with request {s}",
                            p[1]
                        )
                        .into());
                    }
                }
                1 => {
                    let extra = u32::from_le_bytes(p[4..8].try_into().unwrap()) as usize * 4;
                    let mut full = p.to_vec();
                    full.resize(32 + extra, 0);
                    self.stream.read_exact(&mut full[32..])?;
                    if u16::from_le_bytes([p[2], p[3]]) == seq {
                        return Ok(full);
                    }
                }
                _ => self.events.push_back(p),
            }
        }
    }

    pub fn intern_atom(&mut self, name: &str) -> Result<u32, Error> {
        let n = name.len();
        let mut req = vec![16, 0];
        req.extend_from_slice(&((2 + (n + pad4(n)) / 4) as u16).to_le_bytes());
        req.extend_from_slice(&(n as u16).to_le_bytes());
        req.extend_from_slice(&[0, 0]);
        req.extend_from_slice(name.as_bytes());
        req.extend(std::iter::repeat(0).take(pad4(n)));
        let seq = self.send(&req)?;
        let r = self.reply(seq)?;
        Ok(u32::from_le_bytes(r[8..12].try_into().unwrap()))
    }

    /// Liest eine Eigenschaft; gibt (Format, Rohdaten) zurück.
    pub fn get_property(&mut self, window: u32, prop: u32) -> Result<(u8, Vec<u8>), Error> {
        let mut req = vec![20, 0];
        req.extend_from_slice(&6u16.to_le_bytes());
        for v in [window, prop, 0 /* AnyPropertyType */, 0, 4096] {
            req.extend_from_slice(&v.to_le_bytes());
        }
        let seq = self.send(&req)?;
        let r = self.reply(seq)?;
        let format = r[1];
        let n = u32::from_le_bytes(r[16..20].try_into().unwrap()) as usize;
        let bytes = n * (format as usize / 8);
        Ok((format, r.get(32..32 + bytes).unwrap_or(&[]).to_vec()))
    }

    pub fn get_u32(&mut self, window: u32, prop: u32) -> Option<u32> {
        let (f, d) = self.get_property(window, prop).ok()?;
        (f == 32 && d.len() >= 4).then(|| u32::from_le_bytes(d[0..4].try_into().unwrap()))
    }

    pub fn get_text(&mut self, window: u32, prop: u32) -> Option<String> {
        let (f, d) = self.get_property(window, prop).ok()?;
        (f == 8 && !d.is_empty()).then(|| {
            String::from_utf8_lossy(&d)
                .trim_end_matches('\0')
                .to_string()
        })
    }

    /// Eigenschaftsänderungen an einem Fenster abonnieren.
    pub fn watch_properties(&mut self, window: u32) -> Result<(), Error> {
        let mut req = vec![2, 0];
        req.extend_from_slice(&4u16.to_le_bytes());
        for v in [window, CW_EVENT_MASK, PROPERTY_CHANGE_MASK] {
            req.extend_from_slice(&v.to_le_bytes());
        }
        self.send(&req)?;
        Ok(())
    }

    /// Wartet auf das nächste Ereignis (32 Bytes).
    pub fn next_event(&mut self) -> Result<[u8; 32], Error> {
        if let Some(e) = self.events.pop_front() {
            return Ok(e);
        }
        let mut p = [0u8; 32];
        loop {
            self.stream.read_exact(&mut p)?;
            match p[0] {
                1 => {
                    // Antwort ohne Wartenden (sollte nicht vorkommen): überspringen.
                    let extra = u32::from_le_bytes(p[4..8].try_into().unwrap()) as usize * 4;
                    let mut skip = vec![0u8; extra];
                    self.stream.read_exact(&mut skip)?;
                }
                0 => {} // Fehler zu einer Anfrage ohne Antwort
                _ => return Ok(p),
            }
        }
    }

    /// Schickt ein ClientMessage-Ereignis an das Wurzelfenster, wie es
    /// Taskleisten tun (EWMH). `window` ist das betroffene Fenster.
    pub fn send_client_message(
        &mut self,
        window: u32,
        message_type: u32,
        data: [u32; 5],
    ) -> Result<(), Error> {
        let mut req = vec![25, 0]; // SendEvent, propagate = false
        req.extend_from_slice(&11u16.to_le_bytes());
        req.extend_from_slice(&self.root.to_le_bytes());
        // SubstructureNotify | SubstructureRedirect
        req.extend_from_slice(&0x0018_0000u32.to_le_bytes());
        let mut ev = vec![33u8, 32, 0, 0]; // ClientMessage, Format 32
        ev.extend_from_slice(&window.to_le_bytes());
        ev.extend_from_slice(&message_type.to_le_bytes());
        for d in data {
            ev.extend_from_slice(&d.to_le_bytes());
        }
        req.extend_from_slice(&ev);
        self.send(&req)?;
        // Kurz auf eine Antwort warten, damit Fehler auffallen und die Anfrage
        // sicher beim X-Server ist.
        self.sync()
    }

    /// Wartet, bis der X-Server alle bisherigen Anfragen bearbeitet hat.
    pub fn sync(&mut self) -> Result<(), Error> {
        let seq = self.send(&[43, 0, 1, 0])?; // GetInputFocus
        self.reply(seq).map(|_| ())
    }

    pub fn root(&self) -> u32 {
        self.root
    }

    /// Liest eine Liste von 32-Bit-Werten (Fenster, Atome).
    pub fn get_u32_list(&mut self, window: u32, prop: u32) -> Vec<u32> {
        match self.get_property(window, prop) {
            Ok((32, d)) => d
                .chunks_exact(4)
                .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
                .collect(),
            _ => Vec::new(),
        }
    }

    // ── Für Tests: Fenster anlegen und Eigenschaften setzen ──

    /// Ereignismaske eines Fensters setzen (Test: Schein-Fenstermanager).
    pub fn select_events(&mut self, window: u32, mask: u32) -> Result<(), Error> {
        let mut req = vec![2, 0];
        req.extend_from_slice(&4u16.to_le_bytes());
        for v in [window, CW_EVENT_MASK, mask] {
            req.extend_from_slice(&v.to_le_bytes());
        }
        self.send(&req)?;
        self.sync()
    }

    pub fn create_window(&mut self) -> Result<u32, Error> {
        let wid = self.id_base | self.next_id;
        self.next_id += 1;
        let mut req = vec![1, 0];
        req.extend_from_slice(&8u16.to_le_bytes());
        req.extend_from_slice(&wid.to_le_bytes());
        req.extend_from_slice(&self.root.to_le_bytes());
        for v in [0u16, 0, 10, 10, 0, 1] {
            req.extend_from_slice(&v.to_le_bytes()); // x, y, Breite, Höhe, Rand, InputOutput
        }
        req.extend_from_slice(&0u32.to_le_bytes()); // Visual: wie Elternfenster
        req.extend_from_slice(&0u32.to_le_bytes()); // keine Attribute
        self.send(&req)?;
        Ok(wid)
    }

    /// Randloses Fenster in einer Farbe, am Fenstermanager vorbei
    /// (override-redirect): ein Balken des Fokusrahmens.
    pub fn create_overlay(&mut self, rgb: u32) -> Result<u32, Error> {
        const CW_BACK_PIXEL: u32 = 0x0002;
        const CW_OVERRIDE_REDIRECT: u32 = 0x0200;
        let wid = self.id_base | self.next_id;
        self.next_id += 1;
        let mut req = vec![1, 0];
        req.extend_from_slice(&10u16.to_le_bytes());
        req.extend_from_slice(&wid.to_le_bytes());
        req.extend_from_slice(&self.root.to_le_bytes());
        for v in [0u16, 0, 1, 1, 0, 1] {
            req.extend_from_slice(&v.to_le_bytes()); // x, y, Breite, Höhe, Rand, InputOutput
        }
        req.extend_from_slice(&0u32.to_le_bytes()); // Visual wie Elternfenster
        req.extend_from_slice(&(CW_BACK_PIXEL | CW_OVERRIDE_REDIRECT).to_le_bytes());
        req.extend_from_slice(&rgb.to_le_bytes());
        req.extend_from_slice(&1u32.to_le_bytes());
        self.send(&req)?;
        Ok(wid)
    }

    /// Hintergrundfarbe ändern und neu zeichnen.
    pub fn set_background(&mut self, window: u32, rgb: u32) -> Result<(), Error> {
        let mut req = vec![2, 0];
        req.extend_from_slice(&4u16.to_le_bytes());
        for v in [window, 0x0002, rgb] {
            req.extend_from_slice(&v.to_le_bytes());
        }
        self.send(&req)?;
        // ClearArea über das ganze Fenster.
        let mut req = vec![61, 0];
        req.extend_from_slice(&4u16.to_le_bytes());
        req.extend_from_slice(&window.to_le_bytes());
        req.extend_from_slice(&[0u8; 8]);
        self.send(&req)?;
        Ok(())
    }

    /// Lage und Größe setzen und nach ganz oben legen.
    pub fn place(&mut self, window: u32, x: i32, y: i32, w: u32, h: u32) -> Result<(), Error> {
        // x, y, Breite, Höhe, Stapelung (Above)
        let mask: u16 = 0x01 | 0x02 | 0x04 | 0x08 | 0x40;
        let mut req = vec![12, 0];
        req.extend_from_slice(&8u16.to_le_bytes());
        req.extend_from_slice(&window.to_le_bytes());
        req.extend_from_slice(&mask.to_le_bytes());
        req.extend_from_slice(&[0, 0]);
        for v in [x as u32, y as u32, w.max(1), h.max(1), 0] {
            req.extend_from_slice(&v.to_le_bytes());
        }
        self.send(&req)?;
        Ok(())
    }

    pub fn map(&mut self, window: u32) -> Result<(), Error> {
        let mut req = vec![8, 0];
        req.extend_from_slice(&2u16.to_le_bytes());
        req.extend_from_slice(&window.to_le_bytes());
        self.send(&req)?;
        Ok(())
    }

    pub fn unmap(&mut self, window: u32) -> Result<(), Error> {
        let mut req = vec![10, 0];
        req.extend_from_slice(&2u16.to_le_bytes());
        req.extend_from_slice(&window.to_le_bytes());
        self.send(&req)?;
        Ok(())
    }

    pub fn set_property(
        &mut self,
        window: u32,
        prop: u32,
        kind: u32,
        format: u8,
        data: &[u8],
    ) -> Result<(), Error> {
        let mut req = vec![18, 0];
        let len = 6 + (data.len() + pad4(data.len())) / 4;
        req.extend_from_slice(&(len as u16).to_le_bytes());
        for v in [window, prop, kind] {
            req.extend_from_slice(&v.to_le_bytes());
        }
        req.extend_from_slice(&[format, 0, 0, 0]);
        req.extend_from_slice(&((data.len() / (format as usize / 8)) as u32).to_le_bytes());
        req.extend_from_slice(data);
        req.extend(std::iter::repeat(0).take(pad4(data.len())));
        self.send(&req)?;
        Ok(())
    }
}

/// Was Janus über ein Fenster wissen will.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub title: String,
    /// Programmname, z. B. `notepad` (aus WM_CLASS, ohne `.exe`).
    pub app: String,
    pub pid: Option<u32>,
    pub wine: bool,
}

/// Entscheidet anhand von WM_CLASS, Programmdatei und Kommandozeile, ob ein
/// Fenster zu Wine gehört.
pub fn looks_like_wine(wm_class: &str, exe: &str, cmdline: &str) -> bool {
    let class_exe = wm_class
        .split('\0')
        .any(|c| c.to_lowercase().ends_with(".exe"));
    let exe_name = exe.rsplit('/').next().unwrap_or("").to_lowercase();
    let exe_wine = exe_name.starts_with("wine")
        || exe_name.contains("wine-preloader")
        || exe_name.contains("wine64");
    let first_arg = cmdline.split('\0').next().unwrap_or("").to_lowercase();
    let cmd_exe = first_arg.ends_with(".exe");
    class_exe || exe_wine || cmd_exe
}

fn pid_info(pid: u32) -> (String, String) {
    let exe = std::fs::read_link(format!("/proc/{pid}/exe"))
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let cmd = std::fs::read(format!("/proc/{pid}/cmdline"))
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    (exe, cmd)
}

struct Atoms {
    active: u32,
    pid: u32,
    net_name: u32,
}

fn describe(x: &mut X11, atoms: &Atoms, win: u32) -> WindowInfo {
    let title = x
        .get_text(win, atoms.net_name)
        .or_else(|| x.get_text(win, ATOM_WM_NAME))
        .unwrap_or_default();
    let class = x.get_text(win, ATOM_WM_CLASS).unwrap_or_default();
    let pid = x.get_u32(win, atoms.pid);
    let (exe, cmd) = pid.map(pid_info).unwrap_or_default();
    let app = class
        .split('\0')
        .find(|s| !s.is_empty())
        .unwrap_or("")
        .trim_end_matches(".exe")
        .trim_end_matches(".EXE")
        .to_string();
    WindowInfo {
        wine: looks_like_wine(&class, &exe, &cmd),
        title,
        app,
        pid,
    }
}

/// Startet die Fensterbeobachtung in einem eigenen Thread. Bei jedem Wechsel
/// des aktiven Fensters kommt `Event::ForegroundChanged`.
///
/// `on_wine` wird mit der Prozessnummer aufgerufen, wenn ein Wine-Programm
/// nach vorne kommt (z. B. um die Wine-Brücke zu starten).
pub fn start_watcher(
    tx: Sender<Input>,
    mut on_wine: Option<Box<dyn FnMut(u32) + Send>>,
) -> Result<(), Error> {
    let mut x = X11::connect()?;
    let atoms = Atoms {
        active: x.intern_atom("_NET_ACTIVE_WINDOW")?,
        pid: x.intern_atom("_NET_WM_PID")?,
        net_name: x.intern_atom("_NET_WM_NAME")?,
    };
    let root = x.root;
    x.watch_properties(root)?;
    std::thread::Builder::new()
        .name("x11-fenster".into())
        .spawn(move || {
            let mut last: Option<u32> = None;
            let mut report = |x: &mut X11, last: &mut Option<u32>| {
                let Some(win) = x.get_u32(root, atoms.active).filter(|w| *w != 0) else {
                    return true;
                };
                if Some(win) == *last {
                    return true;
                }
                *last = Some(win);
                let info = describe(x, &atoms, win);
                if info.wine {
                    if let (Some(f), Some(pid)) = (on_wine.as_mut(), info.pid) {
                        f(pid);
                    }
                }
                if !info.wine {
                    // Etwas später nachfragen lassen, ob das Programm selbst
                    // einen Fokus gemeldet hat; sonst sagt Janus den Titel an.
                    let (tx2, title) = (tx.clone(), info.title.clone());
                    let _ = std::thread::Builder::new()
                        .name("x11-titel".into())
                        .spawn(move || {
                            std::thread::sleep(std::time::Duration::from_millis(500));
                            let _ = tx2.send(Input::Event(Event::ForegroundSettled { title }));
                        });
                }
                tx.send(Input::Event(Event::ForegroundChanged {
                    title: info.title,
                    app: info.app,
                    wine: info.wine,
                }))
                .is_ok()
            };
            if !report(&mut x, &mut last) {
                return;
            }
            loop {
                let Ok(ev) = x.next_event() else { return };
                let atom = u32::from_le_bytes(ev[8..12].try_into().unwrap());
                if ev[0] & 0x7f == PROPERTY_NOTIFY
                    && atom == atoms.active
                    && !report(&mut x, &mut last)
                {
                    return;
                }
            }
        })?;
    Ok(())
}

// ───────────────────── Fensterumschalter (Alt+Tab) ─────────────────────

/// Fensterliste und Aktivieren nach EWMH. Das können alle gängigen
/// Fenstermanager unter X11: Marco, Muffin (Cinnamon), Xfwm, Openbox, KWin,
/// Mutter, i3 …
pub struct X11Switcher {
    x: X11,
    a: SwitchAtoms,
}

struct SwitchAtoms {
    stacking: u32,
    client_list: u32,
    active: u32,
    net_name: u32,
    wm_type: u32,
    wm_state: u32,
    skip_taskbar: u32,
    wm_desktop: u32,
    current_desktop: u32,
    /// Fenstertypen, die nicht in die Liste gehören.
    hidden_types: Vec<u32>,
}

impl X11Switcher {
    /// Verbindet mit X11 und prüft, ob ein EWMH-Fenstermanager läuft.
    pub fn connect() -> Result<Self, Error> {
        let mut x = X11::connect()?;
        let mut atom = |n: &str| x.intern_atom(n);
        let a = SwitchAtoms {
            stacking: atom("_NET_CLIENT_LIST_STACKING")?,
            client_list: atom("_NET_CLIENT_LIST")?,
            active: atom("_NET_ACTIVE_WINDOW")?,
            net_name: atom("_NET_WM_NAME")?,
            wm_type: atom("_NET_WM_WINDOW_TYPE")?,
            wm_state: atom("_NET_WM_STATE")?,
            skip_taskbar: atom("_NET_WM_STATE_SKIP_TASKBAR")?,
            wm_desktop: atom("_NET_WM_DESKTOP")?,
            current_desktop: atom("_NET_CURRENT_DESKTOP")?,
            hidden_types: [
                "_NET_WM_WINDOW_TYPE_DESKTOP",
                "_NET_WM_WINDOW_TYPE_DOCK",
                "_NET_WM_WINDOW_TYPE_TOOLBAR",
                "_NET_WM_WINDOW_TYPE_MENU",
                "_NET_WM_WINDOW_TYPE_SPLASH",
                "_NET_WM_WINDOW_TYPE_UTILITY",
                "_NET_WM_WINDOW_TYPE_NOTIFICATION",
                "_NET_WM_WINDOW_TYPE_DROPDOWN_MENU",
                "_NET_WM_WINDOW_TYPE_POPUP_MENU",
                "_NET_WM_WINDOW_TYPE_TOOLTIP",
            ]
            .iter()
            .map(|n| atom(n))
            .collect::<Result<_, _>>()?,
        };
        let mut s = X11Switcher { x, a };
        let root = s.x.root;
        if s.x.get_u32_list(root, s.a.client_list).is_empty()
            && s.x.get_u32_list(root, s.a.stacking).is_empty()
        {
            return Err(janus_core::i18n::tr(
                "kein EWMH-Fenstermanager (keine Fensterliste)",
                "no EWMH window manager (no window list)",
            )
            .into());
        }
        Ok(s)
    }

    /// Fenster, das zuletzt benutzte zuerst: (Fensternummer, Titel, Programm).
    pub fn list(&mut self) -> Result<Vec<(u32, String, String)>, Error> {
        let root = self.x.root;
        let a = &self.a;
        let mut wins = self.x.get_u32_list(root, a.stacking);
        if wins.is_empty() {
            wins = self.x.get_u32_list(root, a.client_list);
        }
        wins.reverse(); // Stapel: unten zuerst → oben zuerst
        if let Some(active) = self.x.get_u32(root, a.active).filter(|w| *w != 0) {
            if let Some(i) = wins.iter().position(|w| *w == active) {
                let w = wins.remove(i);
                wins.insert(0, w);
            }
        }
        let current = self.x.get_u32(root, self.a.current_desktop);
        let mut out = Vec::new();
        for w in wins {
            let types = self.x.get_u32_list(w, self.a.wm_type);
            if types.iter().any(|t| self.a.hidden_types.contains(t)) {
                continue;
            }
            if self
                .x
                .get_u32_list(w, self.a.wm_state)
                .contains(&self.a.skip_taskbar)
            {
                continue;
            }
            // Nur Fenster der aktuellen Arbeitsfläche (0xFFFFFFFF = auf allen).
            if let (Some(cur), Some(d)) = (current, self.x.get_u32(w, self.a.wm_desktop)) {
                if d != cur && d != u32::MAX {
                    continue;
                }
            }
            let title = self
                .x
                .get_text(w, self.a.net_name)
                .or_else(|| self.x.get_text(w, ATOM_WM_NAME))
                .unwrap_or_default();
            let app = self
                .x
                .get_text(w, ATOM_WM_CLASS)
                .unwrap_or_default()
                .split('\0')
                .rfind(|s| !s.is_empty())
                .unwrap_or("")
                .trim_end_matches(".exe")
                .to_string();
            out.push((w, title, app));
        }
        Ok(out)
    }

    /// Holt ein Fenster nach vorne (holt es auch aus der Taskleiste zurück
    /// und wechselt bei Bedarf die Arbeitsfläche – das macht der Fenstermanager).
    pub fn activate(&mut self, window: u32) -> Result<(), Error> {
        let current = self.x.get_u32(self.x.root, self.a.active).unwrap_or(0);
        // Quelle 2 = "Taskleiste/Pager": Fenstermanager führen das ohne
        // Rückfrage (Fokusdiebstahl-Schutz) aus. Zeitstempel 0 = jetzt.
        self.x
            .send_client_message(window, self.a.active, [2, 0, current, 0, 0])
    }
}

/// Nur für Tests: setzt das aktive Fenster wie ein Fenstermanager.
pub fn set_active_for_test(x: &mut X11, win: u32) -> Result<(), Error> {
    let active = x.intern_atom("_NET_ACTIVE_WINDOW")?;
    let root = x.root;
    x.set_property(root, active, 33 /* WINDOW */, 32, &win.to_le_bytes())
}

/// Nur für Tests: Fenster mit Titel und WM_CLASS anlegen.
pub fn make_window_for_test(x: &mut X11, title: &str, class: &str) -> Result<u32, Error> {
    let w = x.create_window()?;
    let net_name = x.intern_atom("_NET_WM_NAME")?;
    let utf8 = x.intern_atom("UTF8_STRING")?;
    x.set_property(w, net_name, utf8, 8, title.as_bytes())?;
    x.set_property(w, ATOM_WM_CLASS, ATOM_STRING, 8, class.as_bytes())?;
    Ok(w)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn displays() {
        assert_eq!(display_number(":0"), Some(0));
        assert_eq!(display_number(":1.0"), Some(1));
        assert_eq!(display_number("unix:2"), Some(2));
        assert_eq!(display_number("kaputt"), None);
    }

    #[test]
    fn xauthority() {
        // Zwei Einträge im xauth-Format: erst Display 1, dann Display 0.
        let mut d = Vec::new();
        for (num, cookie) in [(&b"1"[..], &[1u8, 1][..]), (&b"0"[..], &[7u8, 7, 7][..])] {
            d.extend_from_slice(&256u16.to_be_bytes());
            for f in [&b"rechner"[..], num, b"MIT-MAGIC-COOKIE-1", cookie] {
                d.extend_from_slice(&(f.len() as u16).to_be_bytes());
                d.extend_from_slice(f);
            }
        }
        assert_eq!(find_cookie(&d, 0), Some(vec![7, 7, 7]));
        assert_eq!(find_cookie(&d, 1), Some(vec![1, 1]));
        assert_eq!(find_cookie(&d, 5), None);
    }

    #[test]
    fn wine_detection() {
        assert!(looks_like_wine("notepad.exe\0notepad.exe\0", "", ""));
        assert!(looks_like_wine("", "/usr/lib/wine/wine64-preloader", ""));
        assert!(looks_like_wine(
            "",
            "/usr/bin/foo",
            "C:\\Programme\\Spiel\\spiel.exe\0"
        ));
        assert!(!looks_like_wine(
            "gnome-terminal-server\0Gnome-terminal\0",
            "/usr/libexec/gnome-terminal-server",
            "/usr/libexec/gnome-terminal-server\0"
        ));
        assert!(!looks_like_wine(
            "Navigator\0firefox\0",
            "/usr/lib/firefox/firefox",
            "/usr/lib/firefox/firefox\0"
        ));
    }
}

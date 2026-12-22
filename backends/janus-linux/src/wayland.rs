//! Fensterliste unter Wayland über `zwlr_foreign_toplevel_manager_v1`.
//!
//! Unter Wayland darf ein Programm fremde Fenster nur sehen und nach vorne
//! holen, wenn der Compositor dafür ein Protokoll anbietet. Dieses hier
//! bieten die wlroots-Compositoren an (Sway, Hyprland, labwc, Wayfire, river …)
//! und einige andere. GNOME (Mutter) und KDE (KWin) bieten es nicht an; dort
//! bleibt Alt+Tab beim Desktop (siehe README).
//!
//! Eigener, sehr kleiner Wayland-Client ohne externe Crates: Das Protokoll
//! ist einfach (Nachrichten aus 32-Bit-Wörtern über einen Unix-Socket).
//! Ein eigener Thread liest laufend mit und merkt sich, in welcher
//! Reihenfolge Fenster aktiviert wurden – der Compositor verrät das nicht.

use janus_core::platform::BoxError;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};

type Error = BoxError;

const DISPLAY: u32 = 1;
const REGISTRY: u32 = 2;
const CALLBACK: u32 = 3;
const MANAGER: u32 = 4;
const SEAT: u32 = 5;

const MANAGER_IFACE: &str = "zwlr_foreign_toplevel_manager_v1";

/// Ein Fenster, wie der Compositor es meldet.
#[derive(Debug, Clone, Default)]
struct Toplevel {
    id: u32,
    title: String,
    app_id: String,
    activated: bool,
    /// Änderungen gelten erst mit dem `done`-Ereignis.
    pending_title: Option<String>,
    pending_app: Option<String>,
    pending_activated: Option<bool>,
    /// Schon mindestens ein `done` bekommen (vorher unvollständig).
    ready: bool,
}

#[derive(Default)]
struct Shared {
    /// Zuletzt aktiviertes Fenster zuerst.
    tops: Vec<Toplevel>,
    finished: bool,
}

pub struct WaylandSwitcher {
    shared: Arc<Mutex<Shared>>,
    writer: Arc<Mutex<UnixStream>>,
}

// ───────────────────────── Nachrichten ─────────────────────────

fn put_u32(b: &mut Vec<u8>, v: u32) {
    b.extend_from_slice(&v.to_ne_bytes());
}

fn put_str(b: &mut Vec<u8>, s: &str) {
    let len = s.len() + 1;
    put_u32(b, len as u32);
    b.extend_from_slice(s.as_bytes());
    b.push(0);
    while b.len() % 4 != 0 {
        b.push(0);
    }
}

fn message(object: u32, opcode: u16, args: &[u8]) -> Vec<u8> {
    let size = 8 + args.len();
    let mut m = Vec::with_capacity(size);
    put_u32(&mut m, object);
    put_u32(&mut m, ((size as u32) << 16) | opcode as u32);
    m.extend_from_slice(args);
    m
}

/// Liest Argumente einer eingehenden Nachricht der Reihe nach.
struct Args<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Args<'a> {
    fn u32(&mut self) -> Option<u32> {
        let v = u32::from_ne_bytes(self.b.get(self.at..self.at + 4)?.try_into().ok()?);
        self.at += 4;
        Some(v)
    }
    fn bytes(&mut self) -> Option<&'a [u8]> {
        let len = self.u32()? as usize;
        let data = self.b.get(self.at..self.at + len)?;
        self.at += (len + 3) & !3;
        Some(data)
    }
    fn string(&mut self) -> Option<String> {
        let d = self.bytes()?;
        let d = d.strip_suffix(&[0]).unwrap_or(d);
        Some(String::from_utf8_lossy(d).into_owned())
    }
    fn u32_array(&mut self) -> Option<Vec<u32>> {
        Some(
            self.bytes()?
                .chunks_exact(4)
                .map(|c| u32::from_ne_bytes(c.try_into().unwrap()))
                .collect(),
        )
    }
}

fn read_message(s: &mut UnixStream) -> std::io::Result<(u32, u16, Vec<u8>)> {
    let mut head = [0u8; 8];
    s.read_exact(&mut head)?;
    let object = u32::from_ne_bytes(head[0..4].try_into().unwrap());
    let word = u32::from_ne_bytes(head[4..8].try_into().unwrap());
    let size = (word >> 16) as usize;
    let mut body = vec![0u8; size.saturating_sub(8)];
    s.read_exact(&mut body)?;
    Ok((object, (word & 0xffff) as u16, body))
}

fn socket_path() -> Result<std::path::PathBuf, Error> {
    let name = std::env::var("WAYLAND_DISPLAY").map_err(|_| {
        janus_core::i18n::tr(
            "WAYLAND_DISPLAY ist nicht gesetzt",
            "WAYLAND_DISPLAY is not set",
        )
    })?;
    if name.starts_with('/') {
        return Ok(name.into());
    }
    let dir = std::env::var("XDG_RUNTIME_DIR").map_err(|_| {
        janus_core::i18n::tr(
            "XDG_RUNTIME_DIR ist nicht gesetzt",
            "XDG_RUNTIME_DIR is not set",
        )
    })?;
    Ok(std::path::Path::new(&dir).join(name))
}

// ───────────────────────── Umschalter ─────────────────────────

impl WaylandSwitcher {
    /// Verbindet mit dem Compositor. Fehler, wenn er die Fensterliste nicht anbietet.
    pub fn connect() -> Result<Self, Error> {
        Self::connect_to(&socket_path()?)
    }

    /// Wie [`connect`](Self::connect), aber mit festem Socket-Pfad.
    pub fn connect_to(path: &std::path::Path) -> Result<Self, Error> {
        let mut s = UnixStream::connect(path)?;
        s.set_read_timeout(Some(std::time::Duration::from_secs(3)))?;
        // Registry holen und mit sync auf die vollständige Liste warten.
        let mut req = Vec::new();
        let mut a = Vec::new();
        put_u32(&mut a, REGISTRY);
        req.extend(message(DISPLAY, 1, &a)); // wl_display.get_registry
        let mut a = Vec::new();
        put_u32(&mut a, CALLBACK);
        req.extend(message(DISPLAY, 0, &a)); // wl_display.sync
        s.write_all(&req)?;

        let mut manager: Option<(u32, u32)> = None;
        let mut seat: Option<u32> = None;
        loop {
            let (obj, op, body) = read_message(&mut s)?;
            let mut args = Args { b: &body, at: 0 };
            match (obj, op) {
                (REGISTRY, 0) => {
                    let (Some(name), Some(iface), Some(ver)) =
                        (args.u32(), args.string(), args.u32())
                    else {
                        continue;
                    };
                    match iface.as_str() {
                        MANAGER_IFACE => manager = Some((name, ver)),
                        "wl_seat" if seat.is_none() => seat = Some(name),
                        _ => {}
                    }
                }
                (CALLBACK, 0) => break,
                (DISPLAY, 0) => {
                    return Err(janus_core::i18n::tr(
                        "Wayland-Fehler beim Verbinden",
                        "Wayland error while connecting",
                    )
                    .into())
                }
                _ => {}
            }
        }
        let (Some((mname, mver)), Some(sname)) = (manager, seat) else {
            return Err(janus_core::trf!(
                "Compositor bietet {MANAGER_IFACE} nicht an",
                "The compositor does not offer {MANAGER_IFACE}"
            )
            .into());
        };
        // Binden: wl_registry.bind(name, interface, version, neue id).
        let mut req = Vec::new();
        let mut a = Vec::new();
        put_u32(&mut a, mname);
        put_str(&mut a, MANAGER_IFACE);
        put_u32(&mut a, mver.min(3));
        put_u32(&mut a, MANAGER);
        req.extend(message(REGISTRY, 0, &a));
        let mut a = Vec::new();
        put_u32(&mut a, sname);
        put_str(&mut a, "wl_seat");
        put_u32(&mut a, 1);
        put_u32(&mut a, SEAT);
        req.extend(message(REGISTRY, 0, &a));
        s.write_all(&req)?;
        s.set_read_timeout(None)?;

        let shared = Arc::new(Mutex::new(Shared::default()));
        let writer = Arc::new(Mutex::new(s.try_clone()?));
        let (sh, wr) = (shared.clone(), writer.clone());
        std::thread::Builder::new()
            .name("wayland-fenster".into())
            .spawn(move || read_loop(s, sh, wr))?;
        Ok(WaylandSwitcher { shared, writer })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Fenster, das zuletzt aktivierte zuerst: (Kennung, Titel, Programm).
    pub fn list(&self) -> Result<Vec<(u32, String, String)>, Error> {
        let sh = self.lock();
        if sh.finished {
            return Err(janus_core::i18n::tr(
                "Compositor hat die Fensterliste beendet",
                "The compositor ended the window list",
            )
            .into());
        }
        Ok(sh
            .tops
            .iter()
            .filter(|t| t.ready)
            .map(|t| (t.id, t.title.clone(), t.app_id.clone()))
            .collect())
    }

    /// Holt ein Fenster nach vorne.
    pub fn activate(&self, id: u32) -> Result<(), Error> {
        if !self.lock().tops.iter().any(|t| t.id == id) {
            return Err(janus_core::i18n::tr(
                "Fenster gibt es nicht mehr",
                "the window no longer exists",
            )
            .into());
        }
        let mut a = Vec::new();
        put_u32(&mut a, SEAT);
        let m = message(id, 4, &a); // zwlr_foreign_toplevel_handle_v1.activate(seat)
        self.writer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .write_all(&m)?;
        Ok(())
    }
}

fn read_loop(mut s: UnixStream, shared: Arc<Mutex<Shared>>, writer: Arc<Mutex<UnixStream>>) {
    const ACTIVATED: u32 = 2;
    loop {
        let Ok((obj, op, body)) = read_message(&mut s) else {
            shared.lock().unwrap_or_else(|e| e.into_inner()).finished = true;
            return;
        };
        let mut args = Args { b: &body, at: 0 };
        let mut sh = shared.lock().unwrap_or_else(|e| e.into_inner());
        if obj == MANAGER {
            match op {
                0 => {
                    if let Some(id) = args.u32() {
                        sh.tops.push(Toplevel {
                            id,
                            ..Default::default()
                        });
                    }
                }
                1 => sh.finished = true,
                _ => {}
            }
            continue;
        }
        let Some(i) = sh.tops.iter().position(|t| t.id == obj) else {
            continue; // wl_display, Sitz usw.
        };
        match op {
            0 => sh.tops[i].pending_title = args.string(),
            1 => sh.tops[i].pending_app = args.string(),
            4 => {
                sh.tops[i].pending_activated = args.u32_array().map(|st| st.contains(&ACTIVATED));
            }
            5 => {
                // done: Änderungen übernehmen.
                let t = &mut sh.tops[i];
                if let Some(v) = t.pending_title.take() {
                    t.title = v;
                }
                if let Some(v) = t.pending_app.take() {
                    t.app_id = v;
                }
                let now_active = t.pending_activated.take().unwrap_or(t.activated);
                let became_active = now_active && !t.activated;
                t.activated = now_active;
                t.ready = true;
                if became_active {
                    let t = sh.tops.remove(i);
                    sh.tops.insert(0, t);
                }
            }
            6 => {
                // closed: vergessen und das Objekt freigeben (destroy).
                sh.tops.remove(i);
                let m = message(obj, 7, &[]);
                let _ = writer
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .write_all(&m);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_are_padded() {
        let mut b = Vec::new();
        put_str(&mut b, "wl_seat");
        assert_eq!(b.len(), 4 + 8);
        let mut a = Args { b: &b, at: 0 };
        assert_eq!(a.string().as_deref(), Some("wl_seat"));
        assert_eq!(a.at, b.len());
    }
}

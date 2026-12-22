//! Globale Tastatur über evdev (funktioniert unter X11 und Wayland).
//!
//! Janus liest die Tastaturen direkt aus `/dev/input/event*`. Damit
//! Janus-Befehle nicht auch beim Programm ankommen, wird die Tastatur
//! **abgefangen** (`EVIOCGRAB`) und alles, was Janus nicht selbst braucht,
//! über eine virtuelle Tastatur (`/dev/uinput`) weitergereicht.
//!
//! Sicherheitsnetz, damit niemand ohne Tastatur dasteht:
//! * Abgefangen wird nur, wenn die virtuelle Tastatur funktioniert.
//! * Schlägt das Weiterreichen einmal fehl, gibt Janus die Tastatur sofort frei.
//! * Endet Janus (auch durch einen Absturz), gibt der Kernel sie automatisch frei.
//!
//! Rechte: Der Benutzer muss in der Gruppe `input` sein, und `/dev/uinput`
//! muss für diese Gruppe schreibbar sein (siehe README).

use janus_core::platform::{BoxError, InputSource, KeySink};
use janus_core::{Input, KeyEvent};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::raw::{c_int, c_long, c_ulong};
use std::os::unix::io::AsRawFd;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

extern "C" {
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
}

// ioctl-Nummern (_IOW/_IO aus linux/input.h und linux/uinput.h)
const EVIOCGRAB: c_ulong = 0x4004_4590;
const UI_SET_EVBIT: c_ulong = 0x4004_5564;
const UI_SET_KEYBIT: c_ulong = 0x4004_5565;
const UI_DEV_SETUP: c_ulong = 0x405c_5503;
const UI_DEV_CREATE: c_ulong = 0x5501;
const UI_DEV_DESTROY: c_ulong = 0x5502;

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const SYN_REPORT: u16 = 0;
const BUS_VIRTUAL: u16 = 0x06;

/// `struct input_event` (64-Bit: 24 Bytes).
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct RawEvent {
    tv_sec: c_long,
    tv_usec: c_long,
    kind: u16,
    code: u16,
    value: i32,
}

const EVENT_SIZE: usize = std::mem::size_of::<RawEvent>();

impl RawEvent {
    fn to_bytes(self) -> [u8; EVENT_SIZE] {
        // SAFETY: RawEvent ist repr(C) und besteht nur aus Ganzzahlen.
        unsafe { std::mem::transmute(self) }
    }
    fn from_bytes(b: &[u8; EVENT_SIZE]) -> Self {
        // SAFETY: wie oben; jedes Bitmuster ist gültig.
        unsafe { std::ptr::read_unaligned(b.as_ptr() as *const RawEvent) }
    }
}

#[repr(C)]
struct UinputSetup {
    bustype: u16,
    vendor: u16,
    product: u16,
    version: u16,
    name: [u8; 80],
    ff_effects_max: u32,
}

/// Eine gefundene Tastatur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keyboard {
    pub name: String,
    pub path: String,
}

/// Findet Tastaturen anhand von `/proc/bus/input/devices`: Gerät mit
/// Handler `kbd` und den Ereignistypen KEY und REP (Wiederholung).
pub fn parse_devices(text: &str) -> Vec<Keyboard> {
    let mut out = Vec::new();
    for block in text.split("\n\n") {
        let mut name = String::new();
        let mut handlers = "";
        let mut ev: u64 = 0;
        for line in block.lines() {
            if let Some(n) = line.strip_prefix("N: Name=") {
                name = n.trim_matches('"').to_string();
            } else if let Some(h) = line.strip_prefix("H: Handlers=") {
                handlers = h;
            } else if let Some(e) = line.strip_prefix("B: EV=") {
                ev = u64::from_str_radix(e.trim(), 16).unwrap_or(0);
            }
        }
        let is_kbd = handlers.split_whitespace().any(|h| h == "kbd");
        let key_and_rep = ev & (1 << EV_KEY) != 0 && ev & (1 << 20) != 0;
        if !is_kbd || !key_and_rep || name.starts_with("Janus") {
            continue;
        }
        if let Some(ev) = handlers.split_whitespace().find(|h| h.starts_with("event")) {
            out.push(Keyboard {
                name,
                path: format!("/dev/input/{ev}"),
            });
        }
    }
    out
}

pub fn find_keyboards() -> std::io::Result<Vec<Keyboard>> {
    Ok(parse_devices(&std::fs::read_to_string(
        "/proc/bus/input/devices",
    )?))
}

/// Virtuelle Tastatur zum Weiterreichen.
struct Uinput {
    file: File,
}

impl Uinput {
    fn create() -> Result<Self, BoxError> {
        let file = OpenOptions::new().write(true).open("/dev/uinput")?;
        let fd = file.as_raw_fd();
        // SAFETY: gültiger Deskriptor, ioctl-Nummern aus den Kernel-Headern.
        unsafe {
            if ioctl(fd, UI_SET_EVBIT, EV_KEY as c_int) < 0 {
                return Err("UI_SET_EVBIT fehlgeschlagen".into());
            }
            for key in 1..=0x2ff {
                ioctl(fd, UI_SET_KEYBIT, key as c_int);
            }
            let mut setup = UinputSetup {
                bustype: BUS_VIRTUAL,
                vendor: 0x4a61,  // "Ja"
                product: 0x6e75, // "nu"
                version: 1,
                name: [0; 80],
                ff_effects_max: 0,
            };
            let name = b"Janus virtuelle Tastatur";
            setup.name[..name.len()].copy_from_slice(name);
            if ioctl(fd, UI_DEV_SETUP, &setup as *const UinputSetup) < 0 {
                return Err("UI_DEV_SETUP fehlgeschlagen".into());
            }
            if ioctl(fd, UI_DEV_CREATE) < 0 {
                return Err("UI_DEV_CREATE fehlgeschlagen".into());
            }
        }
        // Dem Desktop Zeit geben, das neue Gerät zu erkennen.
        std::thread::sleep(std::time::Duration::from_millis(200));
        Ok(Uinput { file })
    }

    fn emit(&mut self, code: u16, value: i32) -> std::io::Result<()> {
        let key = RawEvent {
            kind: EV_KEY,
            code,
            value,
            ..Default::default()
        };
        let syn = RawEvent {
            kind: EV_SYN,
            code: SYN_REPORT,
            value: 0,
            ..Default::default()
        };
        let mut buf = Vec::with_capacity(EVENT_SIZE * 2);
        buf.extend_from_slice(&key.to_bytes());
        buf.extend_from_slice(&syn.to_bytes());
        self.file.write_all(&buf)
    }
}

impl Drop for Uinput {
    fn drop(&mut self) {
        // SAFETY: Gerät wurde in create() angelegt.
        unsafe {
            ioctl(self.file.as_raw_fd(), UI_DEV_DESTROY);
        }
    }
}

/// Gemeinsamer Zustand: abgefangene Geräte, damit sie im Fehlerfall
/// freigegeben werden können.
#[derive(Default)]
struct Shared {
    /// Abgefangene Geräte (Pfad, Datei).
    grabbed: Vec<(String, File)>,
    /// Geräte, die gerade gelesen werden.
    open: std::collections::HashSet<String>,
    /// Nach einem Fehler beim Weiterreichen freigegeben: nichts mehr abfangen.
    released: bool,
}

impl Shared {
    fn release_all(&mut self) {
        for (_, f) in &self.grabbed {
            // SAFETY: gültiger Deskriptor; 0 = freigeben.
            unsafe {
                ioctl(f.as_raw_fd(), EVIOCGRAB, 0 as c_int);
            }
        }
        self.grabbed.clear();
        self.released = true;
    }

    /// Ein Gerät ist weg (abgesteckt, Ruhezustand, Bluetooth …).
    fn forget(&mut self, path: &str) {
        self.open.remove(path);
        self.grabbed.retain(|(p, f)| {
            if p == path {
                // SAFETY: gültiger Deskriptor; 0 = freigeben (falls es noch da ist).
                unsafe {
                    ioctl(f.as_raw_fd(), EVIOCGRAB, 0 as c_int);
                }
            }
            p != path
        });
    }
}

fn lock(shared: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(|p| p.into_inner())
}

/// Eine Tastatur öffnen, ggf. abfangen und in einem eigenen Faden lesen.
fn open_keyboard(
    kb: &Keyboard,
    grab: bool,
    shared: &Arc<Mutex<Shared>>,
    tx: &Sender<Input>,
    start: Instant,
) -> Result<(), String> {
    if lock(shared).open.contains(&kb.path) {
        return Ok(());
    }
    let file = File::open(&kb.path).map_err(|e| format!("{} ({}): {e}", kb.name, kb.path))?;
    if grab && !lock(shared).released {
        // SAFETY: gültiger Deskriptor; 1 = abfangen.
        let r = unsafe { ioctl(file.as_raw_fd(), EVIOCGRAB, 1 as c_int) };
        if r == 0 {
            if let Ok(dup) = file.try_clone() {
                lock(shared).grabbed.push((kb.path.clone(), dup));
            }
        }
    }
    lock(shared).open.insert(kb.path.clone());
    let tx = tx.clone();
    let shared2 = Arc::clone(shared);
    let path = kb.path.clone();
    std::thread::Builder::new()
        .name(format!("evdev-{}", kb.path))
        .spawn(move || read_loop(file, path, tx, start, shared2))
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Tastaturen kommen und gehen (USB, Bluetooth, nach dem Ruhezustand, eigene
/// virtuelle Geräte anderer Programme): alle zwei Sekunden nachsehen, neue
/// öffnen. „Tastatur getrennt“ sagt Janus nur, wenn mehrere Sekunden lang
/// gar keine Tastatur mehr da ist, und „wieder da“, sobald eine zurückkommt.
fn watch_keyboards(grab: bool, shared: Arc<Mutex<Shared>>, tx: Sender<Input>, start: Instant) {
    let mut empty_since: Option<Instant> = None;
    let mut announced = false;
    loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        if let Ok(list) = find_keyboards() {
            for kb in &list {
                if let Err(e) = open_keyboard(kb, grab, &shared, &tx, start) {
                    if !lock(&shared).open.is_empty() {
                        continue; // z. B. noch keine Rechte am neuen Gerät
                    }
                    eprintln!("evdev: {e}");
                }
            }
        }
        let none = lock(&shared).open.is_empty();
        if none {
            let since = *empty_since.get_or_insert_with(Instant::now);
            if !announced && since.elapsed() >= std::time::Duration::from_secs(5) {
                announced = true;
                if tx
                    .send(Input::BackendError(
                        janus_core::i18n::tr("Tastatur getrennt", "Keyboard disconnected").into(),
                    ))
                    .is_err()
                {
                    return;
                }
            }
        } else {
            empty_since = None;
            if announced {
                announced = false;
                let _ = tx.send(Input::Event(janus_core::Event::Announcement {
                    text: janus_core::i18n::tr("Tastatur wieder da", "Keyboard back").into(),
                    important: false,
                }));
            }
        }
    }
}

struct Sink {
    uinput: Uinput,
    shared: Arc<Mutex<Shared>>,
}

impl KeySink for Sink {
    fn forward(&mut self, code: u16, value: i32) -> Result<(), BoxError> {
        if let Err(e) = self.uinput.emit(code, value) {
            // Sicherheitsnetz: lieber Janus-Befehle verlieren als die Tastatur.
            self.shared
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .release_all();
            return Err(janus_core::trf!(
                "Weiterreichen fehlgeschlagen, Tastatur freigegeben: {e}",
                "Passing keys on failed, keyboard released: {e}"
            )
            .into());
        }
        Ok(())
    }
}

/// Die globale Tastatur.
pub struct EvdevKeyboard {
    grab: bool,
    sink: Option<Sink>,
    shared: Arc<Mutex<Shared>>,
    pub status: String,
}

impl EvdevKeyboard {
    /// `grab = true`: Tastatur abfangen (empfohlen). Ohne Abfangen kommen
    /// Janus-Befehle zusätzlich beim Programm an.
    pub fn new(grab: bool) -> Self {
        EvdevKeyboard {
            grab,
            sink: None,
            shared: Arc::new(Mutex::new(Shared::default())),
            status: String::new(),
        }
    }
}

impl InputSource for EvdevKeyboard {
    fn name(&self) -> &str {
        "evdev"
    }

    fn start(&mut self, tx: Sender<Input>) -> Result<(), BoxError> {
        let keyboards = find_keyboards()?;
        if keyboards.is_empty() {
            return Err(janus_core::i18n::tr(
                "keine Tastatur in /proc/bus/input/devices gefunden",
                "no keyboard found in /proc/bus/input/devices",
            )
            .into());
        }
        // Erst die virtuelle Tastatur, dann abfangen – nie umgekehrt.
        let mut grab = self.grab;
        if grab {
            match Uinput::create() {
                Ok(u) => {
                    self.sink = Some(Sink {
                        uinput: u,
                        shared: self.shared.clone(),
                    });
                }
                Err(e) => {
                    grab = false;
                    self.status = format!(
                        "/dev/uinput nicht nutzbar ({e}); Tastatur wird nicht abgefangen, \
                         Janus-Befehle kommen auch beim Programm an."
                    );
                }
            }
        }
        let start = Instant::now();
        if grab {
            // Kurz warten, bis alle gerade gedrückten Tasten (z. B. Enter vom
            // Programmstart) losgelassen sind, sonst bleiben sie hängen.
            std::thread::sleep(std::time::Duration::from_millis(400));
        }
        let mut opened = 0;
        let mut errors = Vec::new();
        for kb in &keyboards {
            match open_keyboard(kb, grab, &self.shared, &tx, start) {
                Ok(()) => opened += 1,
                Err(e) => errors.push(e),
            }
        }
        if opened > 0 {
            let shared = Arc::clone(&self.shared);
            let tx = tx.clone();
            std::thread::Builder::new()
                .name("evdev-watch".into())
                .spawn(move || watch_keyboards(grab, shared, tx, start))?;
        }
        if opened == 0 {
            return Err(janus_core::trf!(
                "keine Tastatur lesbar: {}. Ist der Benutzer in der Gruppe 'input'?",
                "no keyboard readable: {}. Is the user in the group 'input'?",
                errors.join("; ")
            )
            .into());
        }
        Ok(())
    }

    fn key_sink(&mut self) -> Option<Box<dyn KeySink>> {
        self.sink.take().map(|s| Box::new(s) as Box<dyn KeySink>)
    }
}

fn read_loop(
    mut file: File,
    path: String,
    tx: Sender<Input>,
    start: Instant,
    shared: Arc<Mutex<Shared>>,
) {
    let mut buf = [0u8; EVENT_SIZE];
    loop {
        if let Err(e) = file.read_exact(&mut buf) {
            // Einzelnes Gerät weg: nur merken; ob gar keine Tastatur mehr da
            // ist, entscheidet watch_keyboards.
            janus_core::eprintln_tr!(
                "evdev: {path} getrennt ({e})",
                "evdev: {path} disconnected ({e})"
            );
            lock(&shared).forget(&path);
            return;
        }
        let ev = RawEvent::from_bytes(&buf);
        if ev.kind != EV_KEY {
            continue;
        }
        let key = KeyEvent {
            code: ev.code,
            value: ev.value,
            time_ms: start.elapsed().as_millis() as u64,
        };
        if tx.send(Input::Key(key)).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_keyboards_only() {
        let text = "\
I: Bus=0011 Vendor=0001 Product=0001 Version=ab41
N: Name=\"AT Translated Set 2 keyboard\"
H: Handlers=sysrq kbd leds event3
B: EV=120013

I: Bus=0003 Vendor=046d Product=c52b Version=0111
N: Name=\"Logitech USB Receiver Mouse\"
H: Handlers=mouse0 event5
B: EV=17

I: Bus=0019 Vendor=0000 Product=0001 Version=0000
N: Name=\"Power Button\"
H: Handlers=kbd event0
B: EV=3

I: Bus=0006 Vendor=4a61 Product=6e75 Version=0001
N: Name=\"Janus virtuelle Tastatur\"
H: Handlers=sysrq kbd event9
B: EV=120003
";
        assert_eq!(
            parse_devices(text),
            vec![Keyboard {
                name: "AT Translated Set 2 keyboard".into(),
                path: "/dev/input/event3".into()
            }]
        );
    }

    #[test]
    fn event_layout() {
        #[cfg(target_pointer_width = "64")]
        assert_eq!(EVENT_SIZE, 24);
        let e = RawEvent {
            kind: 1,
            code: 30,
            value: 1,
            ..Default::default()
        };
        let back = RawEvent::from_bytes(&e.to_bytes());
        assert_eq!((back.kind, back.code, back.value), (1, 30, 1));
        assert_eq!(std::mem::size_of::<UinputSetup>(), 92);
    }
}

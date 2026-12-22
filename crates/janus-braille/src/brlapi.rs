//! BrlAPI in reinem Rust: Janus spricht das Protokoll von BRLTTY selbst,
//! ohne die C-Bibliothek libbrlapi.
//!
//! BRLTTY bleibt (es bringt die Treiber für hunderte Braillezeilen mit);
//! nur die Verbindung dorthin ist neu geschrieben. Das Protokoll (Version 8)
//! ist schlicht: Pakete aus Länge (u32), Typ (u32) und Nutzdaten, alle Zahlen
//! in Netzwerk-Byte-Reihenfolge, über einen Unix-Socket oder TCP.
//!
//! Ablauf einer Verbindung:
//! 1. Server schickt seine Version, Janus antwortet mit Version 8.
//! 2. Server nennt die Anmeldearten: `N` (keine/implizit, z. B. Polkit) oder
//!    `K` (Schlüsseldatei `/etc/brlapi.key`, lesbar für die Gruppe brlapi).
//! 3. Größe der Zeile abfragen (`s`).
//! 4. tty-Modus (`t`) für die ganze grafische Sitzung (WINDOWPATH bzw.
//!    XDG_VTNR) – wie Orca, damit die Ausgabe nicht an einem Terminal klebt.
//! 5. Tastenfilter: alle Tasten ignorieren (`m`), nur die von Janus
//!    verstandenen annehmen (`u`). Alle anderen bleiben bei BRLTTY.
//! 6. Danach: Text schreiben (`w`, ohne Bestätigung), Tasten kommen von
//!    selbst (`k`). Ein eigener Thread liest blockierend und reicht jedes
//!    Paket sofort an die Hauptschleife weiter (kein Abfragen im Takt).
//!
//! Quelle der Konstanten: BRLTTY `Programs/brlapi_protocol.h`,
//! `brlapi_client.c`, `api_common.h`, `brlapi_keycodes.h`.

use janus_core::platform::{BoxError, BrailleOutput};
use janus_core::{Command, Input};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const PROTOCOL_VERSION: u32 = 8;
const MAX_PACKET: usize = 4096;
const TCP_PORT_BASE: u16 = 4101;

// Pakettypen
const P_VERSION: u32 = b'v' as u32;
const P_AUTH: u32 = b'a' as u32;
const P_DISPLAYSIZE: u32 = b's' as u32;
const P_ENTERTTY: u32 = b't' as u32;
const P_LEAVETTY: u32 = b'L' as u32;
const P_KEY: u32 = b'k' as u32;
const P_WRITE: u32 = b'w' as u32;
const P_ACK: u32 = b'A' as u32;
const P_IGNOREKEYRANGES: u32 = b'm' as u32;
const P_ACCEPTKEYRANGES: u32 = b'u' as u32;
const P_ERROR: u32 = b'e' as u32;
const P_EXCEPTION: u32 = b'E' as u32;

// Anmeldearten
const AUTH_NONE: u32 = b'N' as u32;
const AUTH_KEY: u32 = b'K' as u32;

// Schreib-Flags (Felder folgen in dieser Reihenfolge)
const WF_REGION: u32 = 0x02;
const WF_TEXT: u32 = 0x04;
const WF_CURSOR: u32 = 0x20;
const WF_CHARSET: u32 = 0x40;

// Aus brlapi_keycodes.h
const KEY_TYPE_MASK: u64 = 0xE000_0000;
const KEY_TYPE_CMD: u64 = 0x2000_0000;
const KEY_CMD_BLK_MASK: u64 = 0x1FFF_0000;
const KEY_CMD_ARG_MASK: u64 = 0x0000_FFFF;
/// Obere 32 Bit: Zusatzschalter einer Taste (z. B. gedrückt gehalten).
const KEY_FLAGS_MASK: u64 = 0xFFFF_FFFF_0000_0000;
// Aus brl_cmds.h (Block 0 = einfache Befehle)
const CMD_LNUP: u64 = 1;
const CMD_LNDN: u64 = 2;
const CMD_TOP: u64 = 9;
const CMD_BOT: u64 = 10;
const CMD_HWINLT: u64 = 21;
const CMD_HWINRT: u64 = 22;
const CMD_FWINLT: u64 = 23;
const CMD_FWINRT: u64 = 24;
const CMD_HOME: u64 = 29;
const CMD_RETURN: u64 = 31;
/// Block der Routing-Tasten (BRL_BLK_ROUTE = 1, in BrlAPI um 16 verschoben).
const CMD_BLK_ROUTE: u64 = 1 << 16;
/// Alle einfachen Befehle, die Janus selbst ausführt.
const JANUS_COMMANDS: [u64; 10] = [
    CMD_LNUP, CMD_LNDN, CMD_TOP, CMD_BOT, CMD_HWINLT, CMD_HWINRT, CMD_FWINLT, CMD_FWINRT, CMD_HOME,
    CMD_RETURN,
];

// Tastensymbole (wie X11-Keysyms), aus brlapi_keycodes.h
const KEY_CODE_MASK: u64 = 0x1FFF_FFFF;
const KEY_SYM_UNICODE: u64 = 0x0100_0000;
// Zusatzschalter (obere 32 Bit, wie die X11-Modifier)
const FLG_SHIFT: u64 = 0x01;
const FLG_CONTROL: u64 = 0x04;
const FLG_MOD1: u64 = 0x08; // Alt
const FLG_MOD4: u64 = 0x40; // Super

// ───────────────────────── Verbindung ─────────────────────────

/// Unix-Socket (lokal) oder TCP (BRLAPI_HOST=rechner:n).
enum Sock {
    Unix(std::os::unix::net::UnixStream),
    Tcp(std::net::TcpStream),
}

impl Sock {
    fn try_clone(&self) -> std::io::Result<Sock> {
        Ok(match self {
            Sock::Unix(s) => Sock::Unix(s.try_clone()?),
            Sock::Tcp(s) => Sock::Tcp(s.try_clone()?),
        })
    }
    fn set_read_timeout(&self, t: Option<Duration>) -> std::io::Result<()> {
        match self {
            Sock::Unix(s) => s.set_read_timeout(t),
            Sock::Tcp(s) => s.set_read_timeout(t),
        }
    }
    fn set_write_timeout(&self, t: Option<Duration>) -> std::io::Result<()> {
        match self {
            Sock::Unix(s) => s.set_write_timeout(t),
            Sock::Tcp(s) => s.set_write_timeout(t),
        }
    }
    fn shutdown(&self) {
        let _ = match self {
            Sock::Unix(s) => s.shutdown(std::net::Shutdown::Both),
            Sock::Tcp(s) => s.shutdown(std::net::Shutdown::Both),
        };
    }
}

impl Read for Sock {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Sock::Unix(s) => s.read(b),
            Sock::Tcp(s) => s.read(b),
        }
    }
}

impl Write for Sock {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        match self {
            Sock::Unix(s) => s.write(b),
            Sock::Tcp(s) => s.write(b),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Sock::Unix(s) => s.flush(),
            Sock::Tcp(s) => s.flush(),
        }
    }
}

fn write_packet(s: &mut Sock, kind: u32, payload: &[u8]) -> std::io::Result<()> {
    let mut p = Vec::with_capacity(8 + payload.len());
    p.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    p.extend_from_slice(&kind.to_be_bytes());
    p.extend_from_slice(payload);
    s.write_all(&p)
}

fn read_packet(s: &mut Sock) -> std::io::Result<(u32, Vec<u8>)> {
    let mut head = [0u8; 8];
    s.read_exact(&mut head)?;
    let size = u32::from_be_bytes(head[0..4].try_into().unwrap()) as usize;
    let kind = u32::from_be_bytes(head[4..8].try_into().unwrap());
    if size > MAX_PACKET {
        return Err(std::io::Error::other(janus_core::i18n::tr(
            "BrlAPI-Paket zu groß",
            "BrlAPI packet too big",
        )));
    }
    let mut body = vec![0u8; size];
    s.read_exact(&mut body)?;
    Ok((kind, body))
}

fn be32(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        b.get(i * 4..i * 4 + 4)?.try_into().ok()?,
    ))
}

/// Fehlernummern aus brlapi_error.h, als verständlicher Text.
fn error_text(code: u32) -> String {
    match code {
        2 => janus_core::i18n::tr(
            "die Konsole ist schon belegt",
            "the console is already taken",
        )
        .into(),
        3 => janus_core::i18n::tr("die Braillezeile ist belegt", "the braille display is busy")
            .into(),
        8 => janus_core::i18n::tr("Verbindung abgelehnt", "connection refused").into(),
        12 => janus_core::i18n::tr("unbekannte Konsole", "unknown console").into(),
        13 => janus_core::i18n::tr("andere Protokollversion", "different protocol version").into(),
        16 => janus_core::i18n::tr(
            "Fehler im Treiber der Braillezeile",
            "error in the braille display driver",
        )
        .into(),
        17 => janus_core::i18n::tr(
            "Anmeldung abgelehnt (Gruppe brlapi? /etc/brlapi.key lesbar?)",
            "login refused (group brlapi? /etc/brlapi.key readable?)",
        )
        .into(),
        n => janus_core::trf!("BrlAPI-Fehler {n}", "BrlAPI error {n}"),
    }
}

/// Wartet auf ein bestimmtes Paket; Fehlerpakete werden zu Fehlern.
/// Tasten, die dazwischen kommen, landen in `keys` (nicht verwerfen).
fn expect_keeping(s: &mut Sock, kind: u32, keys: &mut Vec<u64>) -> Result<Vec<u8>, BoxError> {
    loop {
        let (k, body) = read_packet(s)?;
        if k == kind {
            return Ok(body);
        }
        match k {
            P_ERROR | P_EXCEPTION => {
                return Err(error_text(be32(&body, 0).unwrap_or(0)).into());
            }
            P_KEY => keys.extend(key_code(&body)),
            _ => continue,
        }
    }
}

fn expect(s: &mut Sock, kind: u32) -> Result<Vec<u8>, BoxError> {
    expect_keeping(s, kind, &mut Vec::new())
}

/// Tastenbereiche als Paket: je Bereich erster und letzter Code, jeweils
/// als zwei u32 (oberer Teil zuerst), wie in brlapi_client.c.
fn ranges_payload(ranges: &[(u64, u64)]) -> Vec<u8> {
    let mut p = Vec::with_capacity(ranges.len() * 16);
    for (first, last) in ranges {
        for v in [*first, *last] {
            p.extend_from_slice(&((v >> 32) as u32).to_be_bytes());
            p.extend_from_slice(&(v as u32).to_be_bytes());
        }
    }
    p
}

/// Die Tasten, mit denen Janus etwas anfängt (siehe [`map_key`]); alle
/// Zusatzschalter eingeschlossen. Alle anderen Tasten behält BRLTTY selbst
/// (z. B. sein Einstellungsmenü), statt sie an Janus zu geben, wo sie
/// verschluckt würden.
fn janus_key_ranges() -> Vec<(u64, u64)> {
    let mut r: Vec<(u64, u64)> = JANUS_COMMANDS
        .iter()
        .map(|c| {
            let code = KEY_TYPE_CMD | c;
            (code, code | KEY_FLAGS_MASK)
        })
        .collect();
    let route = KEY_TYPE_CMD | CMD_BLK_ROUTE;
    r.push((route, route | KEY_CMD_ARG_MASK | KEY_FLAGS_MASK));
    // Alle Tastensymbole: Zeichen und Sondertasten von der Braille-Tastatur.
    r.push((0, KEY_CODE_MASK | KEY_FLAGS_MASK));
    r
}

/// Wo und wie verbunden wird.
#[derive(Debug, Clone)]
pub struct Settings {
    /// Unix-Sockets, die der Reihe nach probiert werden.
    pub sockets: Vec<PathBuf>,
    /// Oder TCP: (Rechner, Port).
    pub tcp: Option<(String, u16)>,
    /// Schlüsseldatei für die Anmeldung `K`.
    pub key_file: PathBuf,
    /// Pfad der Konsolen (tty-Baum), für den Janus die Zeile übernimmt.
    pub tty_path: Vec<u32>,
}

impl Settings {
    /// Wie libbrlapi: BRLAPI_HOST, BRLAPI_AUTH, sonst die Standardwerte.
    pub fn from_env() -> Settings {
        let host = std::env::var("BRLAPI_HOST").unwrap_or_default();
        let (sockets, tcp) = parse_host(&host, std::env::var("XDG_RUNTIME_DIR").ok());
        let auth = std::env::var("BRLAPI_AUTH").unwrap_or_default();
        Settings {
            sockets,
            tcp,
            key_file: key_file(&auth),
            tty_path: session_tty_path(),
        }
    }
}

/// `""`/`":0"` → lokale Sockets, `":1"` → Socket 1, `"rechner:1"` → TCP 4102.
fn parse_host(host: &str, runtime: Option<String>) -> (Vec<PathBuf>, Option<(String, u16)>) {
    let (name, port) = match host.rsplit_once(':') {
        Some((h, p)) => (h, p),
        None if host.is_empty() => ("", "0"),
        None => (host, "0"),
    };
    let port = if port.is_empty() { "0" } else { port };
    if name.is_empty() {
        let mut v = Vec::new();
        if let Some(r) = runtime {
            v.push(Path::new(&r).join("brltty").join("BrlAPI").join(port));
        }
        v.push(Path::new("/run/brltty/BrlAPI").join(port));
        v.push(Path::new("/var/lib/BrlAPI").join(port));
        return (v, None);
    }
    let n: u16 = port.parse().unwrap_or(0);
    (
        Vec::new(),
        Some((name.to_string(), TCP_PORT_BASE.saturating_add(n))),
    )
}

/// `keyfile:/pfad`, `…+keyfile:/pfad`, ein bloßer Pfad oder leer (Standard).
fn key_file(auth: &str) -> PathBuf {
    let path = if let Some(p) = auth.strip_prefix("keyfile:") {
        p
    } else if let Some(i) = auth.find("+keyfile:") {
        &auth[i + 9..]
    } else if auth.is_empty() || auth == "none" || auth.starts_with("polkit") {
        "/etc/brlapi.key"
    } else {
        auth
    };
    PathBuf::from(path.split('+').next().unwrap_or(path))
}

/// Die Konsole der grafischen Sitzung: WINDOWPATH (z. B. "7"), sonst
/// XDG_VTNR, sonst die Textkonsole, an der Janus läuft.
///
/// Absichtlich nicht WINDOWID: Die setzt jedes Terminal auf sein eigenes
/// Fenster, und BRLTTY zeigte Janus dann nur, solange dieses Terminal vorne ist.
fn session_tty_path() -> Vec<u32> {
    if let Ok(wp) = std::env::var("WINDOWPATH") {
        let v: Vec<u32> = wp
            .split(':')
            .filter_map(|s| s.trim().parse().ok())
            .collect();
        if !v.is_empty() {
            return v;
        }
    }
    if let Some(vt) = std::env::var("XDG_VTNR")
        .ok()
        .and_then(|v| v.trim().parse().ok())
    {
        return vec![vt];
    }
    if let Some(vt) = std::env::var("CONTROLVT")
        .ok()
        .and_then(|v| v.trim().parse().ok())
    {
        return vec![vt];
    }
    controlling_vt().map(|vt| vec![vt]).unwrap_or_default()
}

/// Nummer der virtuellen Konsole aus /proc/self/stat (Gerät 4:n, n = 1…63).
fn controlling_vt() -> Option<u32> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let rest = stat.rsplit_once(')')?.1;
    let tty_nr: u32 = rest.split_whitespace().nth(4)?.parse().ok()?;
    let major = (tty_nr >> 8) & 0xfff;
    let minor = (tty_nr & 0xff) | ((tty_nr >> 12) & 0xfff00);
    (major == 4 && (1..64).contains(&minor)).then_some(minor)
}

/// Öffnet die Verbindung, meldet sich an, übernimmt die Zeile.
/// Gibt den Socket und die Zahl der Zellen zurück.
fn open(cfg: &Settings) -> Result<(Sock, usize, Vec<u64>), BoxError> {
    let mut sock = None;
    let mut last_err: Option<String> = None;
    for path in &cfg.sockets {
        match std::os::unix::net::UnixStream::connect(path) {
            Ok(s) => {
                sock = Some(Sock::Unix(s));
                break;
            }
            Err(e) => last_err = Some(format!("{}: {e}", path.display())),
        }
    }
    if sock.is_none() {
        if let Some((host, port)) = &cfg.tcp {
            let s = std::net::TcpStream::connect((host.as_str(), *port))?;
            s.set_nodelay(true)?;
            sock = Some(Sock::Tcp(s));
        }
    }
    let Some(mut s) = sock else {
        return Err(janus_core::trf!(
            "BRLTTY nicht erreichbar (läuft brltty? {})",
            "BRLTTY not reachable (is brltty running? {})",
            last_err.unwrap_or_default()
        )
        .into());
    };
    s.set_read_timeout(Some(Duration::from_secs(5)))?;

    // 1. Version
    let v = expect(&mut s, P_VERSION)?;
    let server = be32(&v, 0).unwrap_or(0);
    if server < PROTOCOL_VERSION {
        return Err(janus_core::trf!(
            "BRLTTY zu alt (Protokoll {server}, Janus braucht 8)",
            "BRLTTY too old (protocol {server}, Janus needs 8)"
        )
        .into());
    }
    write_packet(&mut s, P_VERSION, &PROTOCOL_VERSION.to_be_bytes())?;

    // 2. Anmeldung
    let a = expect(&mut s, P_AUTH)?;
    let kinds: Vec<u32> = (0..a.len() / 4).filter_map(|i| be32(&a, i)).collect();
    let mut authed = false;
    let mut why = String::from(janus_core::i18n::tr(
        "keine passende Anmeldeart",
        "no suitable login method",
    ));
    for k in kinds {
        match k {
            AUTH_NONE => {
                authed = true;
                break;
            }
            AUTH_KEY => match std::fs::read(&cfg.key_file) {
                Ok(key) if !key.is_empty() => {
                    let mut p = AUTH_KEY.to_be_bytes().to_vec();
                    p.extend_from_slice(&key[..key.len().min(MAX_PACKET - 8)]);
                    write_packet(&mut s, P_AUTH, &p)?;
                    match expect(&mut s, P_ACK) {
                        Ok(_) => {
                            authed = true;
                            break;
                        }
                        Err(e) => why = e.to_string(),
                    }
                }
                Ok(_) => {
                    why = janus_core::trf!("{} ist leer", "{} is empty", cfg.key_file.display())
                }
                Err(e) => {
                    why = janus_core::trf!(
                        "{} nicht lesbar ({e}); bist du in der Gruppe brlapi?",
                        "{} not readable ({e}); are you in the group brlapi?",
                        cfg.key_file.display()
                    )
                }
            },
            _ => {}
        }
    }
    if !authed {
        return Err(janus_core::trf!(
            "Anmeldung bei BRLTTY fehlgeschlagen: {why}",
            "Login to BRLTTY failed: {why}"
        )
        .into());
    }

    // 3. Größe der Zeile
    write_packet(&mut s, P_DISPLAYSIZE, &[])?;
    let size = expect(&mut s, P_DISPLAYSIZE)?;
    let (x, y) = (be32(&size, 0).unwrap_or(0), be32(&size, 1).unwrap_or(0));
    if x == 0 {
        return Err(janus_core::i18n::tr(
            "BRLTTY läuft, aber keine Braillezeile angeschlossen",
            "BRLTTY is running, but no braille display is connected",
        )
        .into());
    }
    let cells = (x * y.max(1)) as usize;

    // 4. tty-Modus für die Sitzung, ohne bestimmten Treiber (Befehlstasten).
    if cfg.tty_path.is_empty() {
        return Err(janus_core::i18n::tr(
            "Konsole der Sitzung unbekannt (weder WINDOWPATH noch XDG_VTNR)",
            "console of the session unknown (neither WINDOWPATH nor XDG_VTNR)",
        )
        .into());
    }
    let mut p = (cfg.tty_path.len() as u32).to_be_bytes().to_vec();
    for t in &cfg.tty_path {
        p.extend_from_slice(&t.to_be_bytes());
    }
    p.push(0); // Länge des Treibernamens: keiner
    write_packet(&mut s, P_ENTERTTY, &p)?;
    let mut early = Vec::new();
    expect_keeping(&mut s, P_ACK, &mut early)?;

    // 5. Nur die Tasten annehmen, die Janus versteht; den Rest erledigt BRLTTY.
    write_packet(&mut s, P_IGNOREKEYRANGES, &ranges_payload(&[(0, u64::MAX)]))?;
    expect_keeping(&mut s, P_ACK, &mut early)?;
    write_packet(
        &mut s,
        P_ACCEPTKEYRANGES,
        &ranges_payload(&janus_key_ranges()),
    )?;
    expect_keeping(&mut s, P_ACK, &mut early)?;

    // Lesen blockiert ab jetzt im eigenen Thread (ohne Zeitgrenze, jedes Paket
    // wird sofort weitergereicht). Schreiben bekommt eine Zeitgrenze, damit ein
    // hängendes BRLTTY nie die Hauptschleife (und damit die Sprache) aufhält.
    s.set_read_timeout(None)?;
    s.set_write_timeout(Some(Duration::from_secs(2)))?;
    Ok((s, cells, early))
}

/// WRITE-Paket: ganze Zeile ab Zelle 1, Text in UTF-8, Cursor (0 = aus).
fn write_payload(text: &str, cells: usize, cursor: Option<usize>) -> Vec<u8> {
    let padded: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .chain(std::iter::repeat(' '))
        .take(cells)
        .collect();
    let cur = cursor.filter(|c| *c < cells).map_or(0, |c| c as u32 + 1);
    let mut p = Vec::with_capacity(32 + padded.len());
    p.extend_from_slice(&(WF_REGION | WF_TEXT | WF_CURSOR | WF_CHARSET).to_be_bytes());
    // Erste Zelle 1; negative Größe wie libbrlapi: "bis zu so viele Zellen".
    p.extend_from_slice(&1u32.to_be_bytes());
    p.extend_from_slice(&(-(cells as i32)).to_be_bytes());
    p.extend_from_slice(&(padded.len() as u32).to_be_bytes());
    p.extend_from_slice(padded.as_bytes());
    p.extend_from_slice(&cur.to_be_bytes());
    p.push(5);
    p.extend_from_slice(b"UTF-8");
    p
}

/// BrlAPI-Tastencode aus einem KEY-Paket (zwei u32, das hohe zuerst).
fn key_code(body: &[u8]) -> Option<u64> {
    Some(((be32(body, 0)? as u64) << 32) | be32(body, 1)? as u64)
}

// ───────────────────────── Ausgabe ─────────────────────────

/// Zustand der Verbindung, von Schreiben und Tasten-Thread geteilt.
struct Link {
    /// Schreibende Seite; `None` = gerade nicht verbunden.
    sock: Option<Sock>,
    cells: usize,
    /// Lesende Seite für den Tasten-Thread (nach jedem Verbinden neu).
    reader: Option<Sock>,
    /// Tasten, die schon beim Verbindungsaufbau kamen (werden zuerst gemeldet).
    early_keys: Vec<u64>,
}

pub struct BrlApi {
    link: Arc<Mutex<Link>>,
    cfg: Settings,
}

/// Läuft BRLTTY auf diesem Rechner (oder ist es wenigstens installiert)?
pub fn available() -> bool {
    let cfg = Settings::from_env();
    cfg.tcp.is_some()
        || cfg
            .sockets
            .iter()
            .any(|p| p.parent().is_some_and(Path::exists))
        || ["/usr/bin/brltty", "/bin/brltty", "/usr/local/bin/brltty"]
            .iter()
            .any(|p| Path::new(p).exists())
}

impl BrlApi {
    /// Verbindet sofort, falls BRLTTY schon läuft. Sonst (und nach jedem
    /// Abbruch) versucht Janus es alle drei Sekunden erneut.
    pub fn new() -> Self {
        Self::with_settings(Settings::from_env())
    }

    pub fn with_settings(cfg: Settings) -> Self {
        let link = match open(&cfg) {
            Ok((s, cells, early_keys)) => Link {
                reader: s.try_clone().ok(),
                sock: Some(s),
                cells,
                early_keys,
            },
            Err(e) => {
                janus_core::eprintln_tr!(
                    "BRLTTY: {e}. Janus versucht es weiter.",
                    "BRLTTY: {e}. Janus keeps trying."
                );
                Link {
                    sock: None,
                    cells: 0,
                    reader: None,
                    early_keys: Vec::new(),
                }
            }
        };
        BrlApi {
            link: Arc::new(Mutex::new(link)),
            cfg,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Link> {
        self.link.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Default for BrlApi {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for BrlApi {
    fn drop(&mut self) {
        let mut l = self.lock();
        if let Some(mut s) = l.sock.take() {
            let _ = write_packet(&mut s, P_LEAVETTY, &[]);
            s.shutdown();
        }
    }
}

/// Übersetzt einen BrlAPI-Tastencode in eine Eingabe für Janus:
/// Befehle der Zeile (Navigation, Routing) oder Getipptes von der
/// Braille-Tastatur (Zeichen, Sondertasten mit Umschalt/Strg/Alt).
pub fn map_key(code: u64) -> Option<Input> {
    let flags = code >> 32;
    let low = code & 0xFFFF_FFFF;
    if low & KEY_TYPE_MASK == KEY_TYPE_CMD {
        let blk = low & KEY_CMD_BLK_MASK;
        let arg = low & KEY_CMD_ARG_MASK;
        let cmd = match (blk, arg) {
            (0, CMD_FWINLT | CMD_HWINLT) => Command::BrailleScrollBack,
            (0, CMD_FWINRT | CMD_HWINRT) => Command::BrailleScrollForward,
            (0, CMD_LNUP) => Command::BrailleLineUp,
            (0, CMD_LNDN) => Command::BrailleLineDown,
            (0, CMD_TOP) => Command::BrailleTop,
            (0, CMD_BOT) => Command::BrailleBottom,
            (0, CMD_HOME | CMD_RETURN) => Command::NavigatorToFocus,
            (CMD_BLK_ROUTE, n) => Command::Route(n as usize),
            _ => return None,
        };
        return Some(Input::Command(cmd));
    }
    if low & KEY_TYPE_MASK != 0 {
        return None;
    }
    let sym = low & KEY_CODE_MASK;
    let (shift, ctrl, alt, meta) = (
        flags & FLG_SHIFT != 0,
        flags & FLG_CONTROL != 0,
        flags & FLG_MOD1 != 0,
        flags & FLG_MOD4 != 0,
    );
    // Zeichen: Unicode-Symbol oder Latin-1 (Keysyms 0x20–0xFF = Latin-1).
    let ch = if sym & 0xFF00_0000 == KEY_SYM_UNICODE {
        char::from_u32((sym & 0x00FF_FFFF) as u32)
    } else if (0x20..=0xFF).contains(&sym) {
        char::from_u32(sym as u32)
    } else {
        None
    };
    if let Some(c) = ch {
        if c == ' ' && !(ctrl || alt || meta) {
            return Some(Input::BrailleText(" ".into()));
        }
        // Strg/Alt + Zeichen hängt von der Tastaturbelegung ab und wird
        // (noch) als reines Zeichen eingegeben.
        return Some(Input::BrailleText(c.to_string()));
    }
    let key: u16 = match sym {
        0xFF08 => 14,                                    // Rücktaste
        0xFF09 => 15,                                    // Tab
        0xFF0D => 28,                                    // Eingabe
        0xFF1B => 1,                                     // Escape
        0xFF50 => 102,                                   // Pos1
        0xFF51 => 105,                                   // links
        0xFF52 => 103,                                   // hoch
        0xFF53 => 106,                                   // rechts
        0xFF54 => 108,                                   // runter
        0xFF55 => 104,                                   // Bild auf
        0xFF56 => 109,                                   // Bild ab
        0xFF57 => 107,                                   // Ende
        0xFF63 => 110,                                   // Einfügen
        0xFFFF => 111,                                   // Entf
        f @ 0xFFBE..=0xFFC7 => 59 + (f - 0xFFBE) as u16, // F1–F10
        0xFFC8 => 87,                                    // F11
        0xFFC9 => 88,                                    // F12
        _ => return None,
    };
    Some(Input::BrailleKey {
        code: key,
        shift,
        ctrl,
        alt,
        meta,
    })
}

impl BrailleOutput for BrlApi {
    fn name(&self) -> &str {
        "BRLTTY"
    }

    fn cells(&self) -> usize {
        let l = self.lock();
        if l.sock.is_some() {
            l.cells
        } else {
            0
        }
    }

    fn write(&mut self, text: &str, cursor: Option<usize>) -> Result<(), BoxError> {
        let mut l = self.lock();
        let cells = l.cells;
        let Some(s) = l.sock.as_mut() else {
            return Ok(()); // wartet auf Neuverbindung
        };
        // Schreiben wird (wie bei libbrlapi) nicht bestätigt.
        if write_packet(s, P_WRITE, &write_payload(text, cells, cursor)).is_err() {
            if let Some(s) = l.sock.take() {
                s.shutdown();
            }
            return Err("Verbindung zu BRLTTY verloren, verbinde neu".into());
        }
        Ok(())
    }

    fn start_keys(&mut self, tx: Sender<Input>) -> Result<(), BoxError> {
        let link = self.link.clone();
        let cfg = self.cfg.clone();
        std::thread::Builder::new()
            .name("brlapi".into())
            .spawn(move || keys_loop(link, cfg, tx))?;
        Ok(())
    }
}

/// Liest Tasten, bis die Verbindung abbricht; verbindet dann alle drei
/// Sekunden neu. Fehlermeldung nur einmal pro Abbruch.
fn keys_loop(link: Arc<Mutex<Link>>, cfg: Settings, tx: Sender<Input>) {
    let lock = || link.lock().unwrap_or_else(|e| e.into_inner());
    let mut reported = false;
    loop {
        let (reader, early) = {
            let mut l = lock();
            (l.reader.take(), std::mem::take(&mut l.early_keys))
        };
        for code in early {
            if let Some(input) = map_key(code) {
                if tx.send(input).is_err() {
                    return;
                }
            }
        }
        if let Some(mut r) = reader {
            loop {
                match read_packet(&mut r) {
                    Ok((P_KEY, body)) => {
                        if let Some(input) = key_code(&body).and_then(map_key) {
                            if tx.send(input).is_err() {
                                return;
                            }
                        }
                    }
                    Ok((P_ERROR | P_EXCEPTION, body)) => {
                        let msg = error_text(be32(&body, 0).unwrap_or(0));
                        let _ = tx.send(Input::BackendError(format!("BRLTTY: {msg}")));
                    }
                    Ok(_) => {} // Bestätigungen u. a.
                    Err(_) => break,
                }
            }
            // Verbindung weg (BRLTTY neu gestartet, Zeile abgesteckt …).
            if let Some(s) = lock().sock.take() {
                s.shutdown();
            }
            if tx.send(Input::BrailleDisplayReady { cells: 0 }).is_err() {
                return;
            }
            if !reported {
                reported = true;
                let _ = tx.send(Input::BackendError(
                    janus_core::i18n::tr(
                        "Braillezeile getrennt, Janus verbindet neu",
                        "Braille display disconnected, Janus is reconnecting",
                    )
                    .into(),
                ));
            }
        }
        std::thread::sleep(Duration::from_secs(3));
        if let Ok((s, cells, early_keys)) = open(&cfg) {
            let mut l = lock();
            l.reader = s.try_clone().ok();
            l.sock = Some(s);
            l.cells = cells;
            l.early_keys = early_keys;
            drop(l);
            reported = false;
            if tx.send(Input::BrailleDisplayReady { cells }).is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        let cmd = |c| Some(Input::Command(c));
        assert_eq!(
            map_key(KEY_TYPE_CMD | CMD_FWINRT),
            cmd(Command::BrailleScrollForward)
        );
        assert_eq!(
            map_key(KEY_TYPE_CMD | CMD_HWINLT),
            cmd(Command::BrailleScrollBack)
        );
        assert_eq!(
            map_key(KEY_TYPE_CMD | CMD_LNDN),
            cmd(Command::BrailleLineDown)
        );
        assert_eq!(map_key(KEY_TYPE_CMD | CMD_TOP), cmd(Command::BrailleTop));
        assert_eq!(
            map_key(KEY_TYPE_CMD | CMD_BLK_ROUTE | 5),
            cmd(Command::Route(5))
        );
        // Mit Zusatzschalter (z. B. lange gedrückt) bleibt es derselbe Befehl.
        assert_eq!(
            map_key(KEY_TYPE_CMD | CMD_LNUP | (1u64 << 40)),
            cmd(Command::BrailleLineUp)
        );
        // Getippt: Buchstabe (Latin-1), Umlaut und Euro (Unicode).
        assert_eq!(map_key(0x61), Some(Input::BrailleText("a".into())));
        assert_eq!(map_key(0xFC), Some(Input::BrailleText("ü".into())));
        assert_eq!(
            map_key(KEY_SYM_UNICODE | 0x20AC),
            Some(Input::BrailleText("€".into()))
        );
        // Sondertasten: Eingabe, Strg+Pos1, F12.
        let key = |code, shift, ctrl| {
            Some(Input::BrailleKey {
                code,
                shift,
                ctrl,
                alt: false,
                meta: false,
            })
        };
        assert_eq!(map_key(0xFF0D), key(28, false, false));
        assert_eq!(map_key(0xFF50 | (FLG_CONTROL << 32)), key(102, false, true));
        assert_eq!(map_key(0xFFC9), key(88, false, false));
        assert_eq!(map_key(0xFF09 | (FLG_SHIFT << 32)), key(15, true, false));
        // Unbekannt: Einstellungsmenü von BRLTTY (52) bleibt bei BRLTTY.
        assert_eq!(map_key(KEY_TYPE_CMD | 52), None);
    }

    #[test]
    fn hosts() {
        let (s, t) = parse_host("", Some("/run/user/1000".into()));
        assert_eq!(s[0], PathBuf::from("/run/user/1000/brltty/BrlAPI/0"));
        assert_eq!(s[1], PathBuf::from("/run/brltty/BrlAPI/0"));
        assert_eq!(s[2], PathBuf::from("/var/lib/BrlAPI/0"));
        assert!(t.is_none());
        assert_eq!(
            parse_host(":1", None).0[0],
            PathBuf::from("/run/brltty/BrlAPI/1")
        );
        assert_eq!(parse_host("pi:1", None).1, Some(("pi".into(), 4102)));
    }

    #[test]
    fn auth_strings() {
        assert_eq!(key_file(""), PathBuf::from("/etc/brlapi.key"));
        assert_eq!(key_file("keyfile:/x/k+polkit"), PathBuf::from("/x/k"));
        assert_eq!(key_file("polkit+keyfile:/y"), PathBuf::from("/y"));
        assert_eq!(key_file("/z"), PathBuf::from("/z"));
    }

    /// Wie BRLTTY einen Bereich prüft (brlapi_keyranges.c): Wert (untere
    /// 32 Bit) im Intervall, Zusatzschalter zwischen UND und ODER der Enden.
    fn in_range((first, last): (u64, u64), code: u64) -> bool {
        let (val, flags) = (code & 0xFFFF_FFFF, code >> 32);
        let (lo, hi) = (first & 0xFFFF_FFFF, last & 0xFFFF_FFFF);
        let (min_f, max_f) = ((first >> 32) & (last >> 32), (first >> 32) | (last >> 32));
        lo.min(hi) <= val && val <= lo.max(hi) && flags & min_f == min_f && flags & !max_f == 0
    }

    #[test]
    fn key_ranges() {
        let p = ranges_payload(&[(0, u64::MAX)]);
        assert_eq!(
            p,
            [0, 0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255]
        );
        let r = janus_key_ranges();
        let accepted = |code| r.iter().any(|x| in_range(*x, code));
        // Jede verstandene Taste (auch mit Zusatzschaltern) wird angenommen …
        for code in [
            KEY_TYPE_CMD | CMD_FWINRT,
            KEY_TYPE_CMD | CMD_FWINRT | (1u64 << 40),
            KEY_TYPE_CMD | CMD_BLK_ROUTE | 39,
            0x61,
            0xFF0D | (FLG_CONTROL << 32),
        ] {
            assert!(map_key(code).is_some(), "{code:#x}");
            assert!(accepted(code), "{code:#x}");
        }
        // … fremde Befehle bleiben bei BRLTTY (Einstellungsmenü = 52,
        // nächster Absatz = 14), auch mit Zusatzschaltern.
        for code in [
            KEY_TYPE_CMD | 52,
            KEY_TYPE_CMD | 14,
            KEY_TYPE_CMD | 52 | (1u64 << 33),
        ] {
            assert!(map_key(code).is_none());
            assert!(!accepted(code), "{code:#x}");
        }
    }

    #[test]
    fn write_packet_layout() {
        let p = write_payload("Hallo", 8, Some(2));
        assert_eq!(
            be32(&p, 0),
            Some(WF_REGION | WF_TEXT | WF_CURSOR | WF_CHARSET)
        );
        assert_eq!(be32(&p, 1), Some(1));
        assert_eq!(be32(&p, 2), Some((-8i32) as u32));
        assert_eq!(be32(&p, 3), Some(8));
        assert_eq!(&p[16..24], b"Hallo   ");
        assert_eq!(be32(&p[24..], 0), Some(3)); // Zelle 3 (1-basiert)
        assert_eq!(&p[28..], b"\x05UTF-8");
        // Umlaute zählen als ein Zeichen, Länge in Bytes.
        let p = write_payload("Grüße", 5, None);
        assert_eq!(be32(&p, 3), Some(7));
        assert_eq!(be32(&p[16 + 7..], 0), Some(0)); // Cursor aus
    }
}

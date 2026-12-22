//! Linux-Seite der Wine-Brücke.
//!
//! * [`BridgeServer`] wartet auf `127.0.0.1` auf Brückenprogramme, prüft ihren
//!   Zugangsschlüssel und gibt ihre Meldungen als Janus-Ereignisse weiter.
//!   Jede Verbindung bekommt einen eigenen Namensraum (`wine:1:…`), weil
//!   mehrere Wine-Umgebungen gleiche Fensterhandles haben können.
//! * [`BridgeLauncher`] startet `janus-wine-bridge.exe` automatisch in der
//!   richtigen Wine-Umgebung (`WINEPREFIX`), sobald ein Wine-Programm nach
//!   vorne kommt – eine Brücke pro Umgebung.
//!
//! Sicherheit: Der Server hört nur auf `127.0.0.1`. Der Schlüssel steht in
//! `$XDG_RUNTIME_DIR/janus/bridge` (nur für den eigenen Benutzer lesbar) und
//! wird dem Brückenprogramm über die Umgebungsvariable `JANUS_BRIDGE`
//! mitgegeben. Ohne Schlüssel kann kein anderes Programm Janus Ereignisse
//! unterschieben.

use janus_core::bridge::{is_wine_id, BridgeCmd, BridgeMsg};
use janus_core::platform::BoxError;
use janus_core::{Action, Event, Input, NodeId};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Port und Schlüssel, wie sie das Brückenprogramm braucht.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeInfo {
    pub port: u16,
    pub token: String,
}

impl BridgeInfo {
    pub fn line(&self) -> String {
        format!("{} {}", self.port, self.token)
    }
}

fn random_token() -> String {
    let mut buf = [0u8; 16];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut buf);
    }
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("janus")
}

type Conns = Arc<Mutex<HashMap<u32, TcpStream>>>;

pub struct BridgeServer {
    pub info: BridgeInfo,
    conns: Conns,
    file: PathBuf,
    tx: Sender<Input>,
}

impl BridgeServer {
    /// Startet den Server und schreibt die Verbindungsdaten in eine Datei.
    pub fn start(tx: Sender<Input>) -> Result<Arc<BridgeServer>, BoxError> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let info = BridgeInfo {
            port: listener.local_addr()?.port(),
            token: random_token(),
        };
        let dir = runtime_dir();
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)?;
        let file = dir.join("bridge");
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&file)?;
        writeln!(f, "{}", info.line())?;

        let conns: Conns = Arc::new(Mutex::new(HashMap::new()));
        let server = Arc::new(BridgeServer {
            info: info.clone(),
            conns: conns.clone(),
            file,
            tx: tx.clone(),
        });
        let next = Arc::new(AtomicU32::new(1));
        std::thread::Builder::new()
            .name("wine-bruecke".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let (tx, conns, token, next) =
                        (tx.clone(), conns.clone(), info.token.clone(), next.clone());
                    std::thread::spawn(move || handle(stream, tx, conns, token, next));
                }
            })?;
        Ok(server)
    }

    /// Führt eine Aktion für ein Objekt aus der Brücke aus.
    pub fn perform(&self, action: &Action) -> Result<(), BoxError> {
        let (id, make): (&NodeId, fn(String) -> BridgeCmd) = match action {
            Action::Activate(id) => (id, BridgeCmd::Activate),
            Action::Focus(id) => (id, BridgeCmd::Focus),
            // Die Brücke schickt ihren ganzen Baum selbst; für den Lesemodus
            // ist er also schon geladen.
            Action::LoadSubtree(id) | Action::ReloadSubtree(id) => {
                let _ = self.tx.send(Input::Event(Event::SubtreeLoaded(id.clone())));
                return Ok(());
            }
            Action::LoadChildren(_) => return Ok(()),
            // Rechtecke liefert die Brücke (noch) nicht: kein Rahmen in Wine.
            Action::GetExtents(_) => return Ok(()),
            // Noch nicht in der Brücke: Cursor setzen. Text geht über X11 an
            // jedes Fenster, also auch an Wine (siehe AT-SPI-Backend).
            Action::SetCaret(..) | Action::TypeText(_) => return Ok(()),
        };
        let (conn, local) =
            split_wine_id(id).ok_or(janus_core::i18n::tr("keine Wine-ID", "no Wine ID"))?;
        let mut conns = self.conns.lock().map_err(|_| "Sperre vergiftet")?;
        let stream = conns.get_mut(&conn).ok_or(janus_core::i18n::tr(
            "Wine-Brücke nicht mehr verbunden",
            "Wine bridge no longer connected",
        ))?;
        writeln!(stream, "{}", make(local.to_string()).encode())?;
        // Listeneintrag (h123.4): die Brücke wählt ihn aus und gibt der Liste
        // den Fokus; "aktivieren" heißt dann wie bei Linux-Programmen
        // Eingabetaste – nie ein Mausklick.
        if matches!(action, Action::Activate(_)) && local.contains('.') {
            let _ = self.tx.send(Input::Event(Event::PressEnter(id.clone())));
        }
        Ok(())
    }
}

impl Drop for BridgeServer {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
    }
}

/// `wine:3:h1a2b` → (3, "h1a2b")
pub fn split_wine_id(id: &NodeId) -> Option<(u32, &str)> {
    if !is_wine_id(id) {
        return None;
    }
    let rest = &id.0["wine:".len()..];
    let (n, local) = rest.split_once(':')?;
    Some((n.parse().ok()?, local))
}

fn handle(stream: TcpStream, tx: Sender<Input>, conns: Conns, token: String, next: Arc<AtomicU32>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let Ok(writer) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    if reader.read_line(&mut first).is_err() {
        return;
    }
    // Nur Brücken mit dem richtigen Schlüssel annehmen.
    match BridgeMsg::decode(&first) {
        Some(BridgeMsg::Hello { token: t, .. }) if t == token => {}
        _ => return,
    }
    let _ = reader.get_ref().set_read_timeout(None);
    let n = next.fetch_add(1, Ordering::SeqCst);
    let ns = format!("wine:{n}:");
    if let Ok(mut c) = conns.lock() {
        c.insert(n, writer);
    }
    let _ = tx.send(Input::Event(Event::BridgeConnected(true)));

    let mut roots: Vec<NodeId> = Vec::new();
    for line in reader.lines() {
        let Ok(line) = line else { break };
        let Some(msg) = BridgeMsg::decode(&line) else {
            continue;
        };
        if let BridgeMsg::Node { node, parent: None } = &msg {
            let id = NodeId(format!("{ns}{}", node.id.0));
            if !roots.contains(&id) {
                roots.push(id);
            }
        }
        if let Some(ev) = msg.into_event(&ns) {
            if tx.send(Input::Event(ev)).is_err() {
                return;
            }
        }
    }
    // Brücke weg: ihre Anwendungen aus dem Baum nehmen.
    for r in roots {
        let _ = tx.send(Input::Event(Event::NodeRemoved(r)));
    }
    let empty = conns
        .lock()
        .map(|mut c| {
            c.remove(&n);
            c.is_empty()
        })
        .unwrap_or(true);
    if empty {
        let _ = tx.send(Input::Event(Event::BridgeConnected(false)));
    }
}

/// Startet das Brückenprogramm in Wine, eines pro Wine-Umgebung.
pub struct BridgeLauncher {
    info: BridgeInfo,
    exe: Option<PathBuf>,
    running: HashMap<String, Child>,
    warned: bool,
}

/// Wo das Brückenprogramm liegen kann.
pub fn find_bridge_exe() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(p) = std::env::var_os("JANUS_WINE_BRIDGE") {
        candidates.push(PathBuf::from(p));
    }
    candidates.push(PathBuf::from("/usr/local/lib/janus/janus-wine-bridge.exe"));
    candidates.push(PathBuf::from("/usr/lib/janus/janus-wine-bridge.exe"));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            candidates.push(d.join("janus-wine-bridge.exe"));
            // target/release/janus → target/x86_64-pc-windows-gnu/release/
            if let Some(t) = d.parent() {
                for profile in ["release", "debug"] {
                    candidates.push(
                        t.join("x86_64-pc-windows-gnu")
                            .join(profile)
                            .join("janus-wine-bridge.exe"),
                    );
                }
            }
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// Liest Umgebungsvariablen eines Prozesses aus `/proc/<pid>/environ`.
pub fn process_env(pid: u32) -> HashMap<String, String> {
    std::fs::read(format!("/proc/{pid}/environ"))
        .map(|b| parse_environ(&b))
        .unwrap_or_default()
}

pub fn parse_environ(data: &[u8]) -> HashMap<String, String> {
    data.split(|b| *b == 0)
        .filter_map(|kv| {
            let s = String::from_utf8_lossy(kv);
            let (k, v) = s.split_once('=')?;
            Some((k.to_string(), v.to_string()))
        })
        .collect()
}

impl BridgeLauncher {
    pub fn new(info: BridgeInfo) -> Self {
        BridgeLauncher {
            info,
            exe: find_bridge_exe(),
            running: HashMap::new(),
            warned: false,
        }
    }

    pub fn exe(&self) -> Option<&PathBuf> {
        self.exe.as_ref()
    }

    /// Sorgt dafür, dass für die Wine-Umgebung dieses Prozesses eine Brücke
    /// läuft. `true` = die Brücke fehlt, und das zum ersten Mal in diesem
    /// Lauf von Janus (dann bietet Janus an, sie zu installieren).
    pub fn ensure_for_pid(&mut self, pid: u32) -> bool {
        // Wurde die Brücke inzwischen nachinstalliert, ohne Neustart von Janus?
        if self.exe.is_none() {
            self.exe = find_bridge_exe();
        }
        let settings = janus_core::Settings::load().wine;
        let own = std::path::PathBuf::from(settings.bridge_file.trim());
        let exe = if !settings.bridge_file.trim().is_empty() && own.is_file() {
            Some(own)
        } else {
            self.exe.clone()
        };
        let Some(exe) = exe else {
            if !self.warned {
                self.warned = true;
                eprintln!(
                    "Wine-Brücke nicht gefunden (janus-wine-bridge.exe). \
                     Nachinstallieren mit scripts/install-wine-bridge.sh."
                );
                return true;
            }
            return false;
        };
        let env = process_env(pid);
        let home = std::env::var("HOME").unwrap_or_default();
        let prefix = env
            .get("WINEPREFIX")
            .cloned()
            .unwrap_or_else(|| format!("{home}/.wine"));
        if let Some(child) = self.running.get_mut(&prefix) {
            if matches!(child.try_wait(), Ok(None)) {
                return false; // läuft schon
            }
        }
        // Dasselbe Wine wie das Programm nehmen (wichtig z. B. bei Proton).
        let wine = Some(settings.program.trim().to_string())
            .filter(|p| !p.is_empty())
            .or_else(|| env.get("WINELOADER").cloned())
            .or_else(|| std::env::var("JANUS_WINE").ok())
            .unwrap_or_else(|| "wine".into());
        let stderr = if settings.log {
            let log = runtime_dir().join(format!("bridge-{}.log", prefix.replace('/', "_")));
            std::fs::File::create(&log)
                .map(Stdio::from)
                .unwrap_or_else(|_| Stdio::null())
        } else {
            Stdio::null()
        };
        match Command::new(&wine)
            .arg(&exe)
            .env("WINEPREFIX", &prefix)
            .env("JANUS_BRIDGE", self.info.line())
            .env("WINEDEBUG", "-all")
            .env(
                "JANUS_LANGUAGE",
                if janus_core::i18n::language() == janus_core::i18n::Lang::De {
                    "de"
                } else {
                    "en"
                },
            )
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(stderr)
            .spawn()
        {
            Ok(child) => {
                janus_core::eprintln_tr!(
                    "Wine-Brücke gestartet für {prefix}",
                    "Wine bridge started for {prefix}"
                );
                self.running.insert(prefix, child);
            }
            Err(e) => janus_core::eprintln_tr!(
                "Wine-Brücke konnte nicht starten ({wine}): {e}",
                "Wine bridge could not start ({wine}): {e}"
            ),
        }
        false
    }
}

impl Drop for BridgeLauncher {
    fn drop(&mut self) {
        for child in self.running.values_mut() {
            let _ = child.kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn ids_and_environ() {
        assert_eq!(
            split_wine_id(&NodeId::new("wine:3:h1a2b")),
            Some((3, "h1a2b"))
        );
        assert_eq!(split_wine_id(&NodeId::new(":1.4/org/a11y")), None);
        let env = parse_environ(b"HOME=/home/w\0WINEPREFIX=/home/w/.wine-spiele\0LEER=\0");
        assert_eq!(env["WINEPREFIX"], "/home/w/.wine-spiele");
        assert_eq!(env["LEER"], "");
    }

    /// Echte TCP-Verbindung: falscher Schlüssel wird abgewiesen, richtiger
    /// angenommen; Meldungen kommen mit Namensraum an, Befehle gehen zurück.
    #[test]
    fn server_roundtrip() {
        std::env::set_var(
            "XDG_RUNTIME_DIR",
            std::env::temp_dir().join(format!("janus-br-{}", std::process::id())),
        );
        let (tx, rx) = mpsc::channel();
        let server = BridgeServer::start(tx).unwrap();
        let port = server.info.port;

        // Falscher Schlüssel
        let mut bad = TcpStream::connect(("127.0.0.1", port)).unwrap();
        writeln!(bad, "HELLO\t9.0\tfalsch").unwrap();
        writeln!(bad, "FOCUS\th1").unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert!(
            rx.try_recv().is_err(),
            "falscher Schlüssel darf nichts auslösen"
        );

        // Richtiger Schlüssel
        let mut good = TcpStream::connect(("127.0.0.1", port)).unwrap();
        writeln!(good, "HELLO\t9.0\t{}", server.info.token).unwrap();
        writeln!(good, "NODE\tp1\t-\tapplication\t0\tnotepad (Windows)\t\t").unwrap();
        writeln!(good, "NODE\th10\tp1\tbutton\t1\tOK\t\t").unwrap();
        writeln!(good, "FOCUS\th10").unwrap();
        let mut got = Vec::new();
        while let Ok(i) = rx.recv_timeout(Duration::from_secs(2)) {
            got.push(i);
            if got.len() == 4 {
                break;
            }
        }
        assert_eq!(got[0], Input::Event(Event::BridgeConnected(true)));
        assert!(
            matches!(&got[2], Input::Event(Event::NodeAdded { node, .. }) if node.id.0 == "wine:1:h10")
        );
        assert_eq!(
            got[3],
            Input::Event(Event::FocusChanged(NodeId::new("wine:1:h10")))
        );

        // Befehl zurück an die Brücke
        server
            .perform(&Action::Activate(NodeId::new("wine:1:h10")))
            .unwrap();
        let mut line = String::new();
        BufReader::new(good.try_clone().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert_eq!(line.trim_end(), "ACTIVATE\th10");

        // Brücke trennt sich: Anwendung verschwindet, Brücke getrennt
        drop(good);
        drop(bad);
        let mut rest = Vec::new();
        while let Ok(i) = rx.recv_timeout(Duration::from_secs(2)) {
            rest.push(i);
            if rest.len() == 2 {
                break;
            }
        }
        assert_eq!(
            rest[0],
            Input::Event(Event::NodeRemoved(NodeId::new("wine:1:p1")))
        );
        assert_eq!(rest[1], Input::Event(Event::BridgeConnected(false)));
    }
}

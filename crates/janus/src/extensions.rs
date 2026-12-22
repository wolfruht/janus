//! Erweiterungen starten und mit ihnen sprechen (Protokoll API 1).
//!
//! Jede eingeschaltete Erweiterung läuft als eigener Prozess. Janus schreibt
//! JSON-Zeilen auf ihre Standardeingabe und liest ihre Antworten von der
//! Standardausgabe; Meldungen auf der Fehlerausgabe landen im Protokoll.
//!
//! * Befehle und Tasten kommen aus `extension.ini` (und eigenen Tasten in
//!   `extensions.ini`), nicht aus dem Programm: Eine Erweiterung kann sich
//!   keine fremden Tasten nehmen.
//! * Ereignisse (Fokus, Fenster) bekommt sie nur, wenn sie sie in
//!   `extension.ini` wünscht UND der Benutzer sie beim Einschalten erlaubt hat.
//! * Stürzt sie ab, startet Janus sie neu (nach 1, 5, 30 Sekunden); nach dem
//!   dritten Absturz in 10 Minuten bleibt sie aus.
//! * Mehr als 50 Nachrichten pro Sekunde oder Zeilen über 64 KiB verwirft
//!   Janus, damit keine Erweiterung die Sprache überflutet.
//! * Janus wartet nie auf eine Erweiterung.

use janus_core::extension::{self, ExtChoices, ExtInput, ExtOut, Manifest};
use janus_core::i18n::{language, Lang};
use janus_core::json::Json;
use janus_core::Input;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_LINE: u64 = 64 * 1024;
const MAX_PER_SECOND: u32 = 50;
const MAX_SPEAK: usize = 4000;

struct Running {
    id: String,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    child: Arc<Mutex<Option<Child>>>,
    stop: Arc<AtomicBool>,
}

pub struct Host {
    tx: Sender<Input>,
    running: Vec<Running>,
}

fn lang_code() -> &'static str {
    match language() {
        Lang::De => "de",
        Lang::En => "en",
    }
}

fn notice(tx: &Sender<Input>, de: String, en: String) {
    let text = match language() {
        Lang::De => de,
        Lang::En => en,
    };
    let _ = tx.send(Input::Extension(ExtInput::Notice(text)));
}

impl Host {
    pub fn new(tx: Sender<Input>) -> Host {
        Host {
            tx,
            running: Vec::new(),
        }
    }

    /// Alle eingeschalteten Erweiterungen starten.
    pub fn start_all(&mut self) {
        let choices = extension::load_choices();
        for (dir, m) in extension::discover() {
            match m {
                Ok(m) => {
                    let Some(choice) = choices.get(&m.id).filter(|c| c.enabled) else {
                        continue;
                    };
                    self.start(dir, m, choice.granted.clone(), choice.keys.clone());
                }
                Err(e) => janus_core::eprintln_tr!(
                    "Erweiterung in {}: {e}",
                    "Extension in {}: {e}",
                    dir.display()
                ),
            }
        }
    }

    fn start(
        &mut self,
        dir: PathBuf,
        m: Manifest,
        granted: Vec<String>,
        keys: Vec<(String, String)>,
    ) {
        let r = Running {
            id: m.id.clone(),
            stdin: Arc::new(Mutex::new(None)),
            child: Arc::new(Mutex::new(None)),
            stop: Arc::new(AtomicBool::new(false)),
        };
        let (stdin, child, stop, tx) = (
            r.stdin.clone(),
            r.child.clone(),
            r.stop.clone(),
            self.tx.clone(),
        );
        let name = format!("ext-{}", m.id);
        let spawned = std::thread::Builder::new()
            .name(name)
            .spawn(move || supervise(dir, m, granted, keys, stdin, child, stop, tx));
        if let Err(e) = spawned {
            janus_core::eprintln_tr!("Erweiterung {}: {e}", "Extension {}: {e}", r.id);
            return;
        }
        self.running.push(r);
    }

    /// Nachricht an eine Erweiterung (wenn sie gerade läuft).
    pub fn send(&self, ext: &str, msg: &ExtOut) {
        if let Some(r) = self.running.iter().find(|r| r.id == ext) {
            write_line(&r.stdin, &msg.to_json());
        }
    }

    /// Allen sagen, dass sich die Sprache geändert hat.
    pub fn language_changed(&self) {
        let msg = Json::obj([
            ("type", Json::str("language")),
            ("ui_language", Json::str(lang_code())),
        ]);
        for r in &self.running {
            write_line(&r.stdin, &msg);
        }
    }

    /// Alle beenden: "shutdown" schicken, nach 2 Sekunden hart beenden.
    pub fn shutdown(&mut self) {
        let msg = Json::obj([("type", Json::str("shutdown"))]);
        for r in &self.running {
            r.stop.store(true, Ordering::SeqCst);
            write_line(&r.stdin, &msg);
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        for r in self.running.drain(..) {
            loop {
                let done = matches!(
                    r.child
                        .lock()
                        .ok()
                        .and_then(|mut c| c.as_mut().map(|c| c.try_wait())),
                    Some(Ok(Some(_))) | None
                );
                if done || Instant::now() >= deadline {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            if let Ok(mut c) = r.child.lock() {
                if let Some(c) = c.as_mut() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
            }
            let _ = self
                .tx
                .send(Input::Extension(ExtInput::Removed { ext: r.id }));
        }
    }

    /// Neu laden (nach `janus-ext install`, ein/aus, neu gebaut).
    pub fn reload(&mut self) {
        self.shutdown();
        self.start_all();
        let n = self.running.len();
        notice(
            &self.tx,
            match n {
                0 => "Erweiterungen neu geladen: keine eingeschaltet.".into(),
                1 => "Erweiterungen neu geladen: eine läuft.".into(),
                n => format!("Erweiterungen neu geladen: {n} laufen."),
            },
            match n {
                0 => "Extensions reloaded: none switched on.".into(),
                1 => "Extensions reloaded: one is running.".into(),
                n => format!("Extensions reloaded: {n} are running."),
            },
        );
    }
}

fn write_line(stdin: &Arc<Mutex<Option<ChildStdin>>>, msg: &Json) {
    if let Ok(mut guard) = stdin.lock() {
        if let Some(s) = guard.as_mut() {
            let mut line = msg.to_line();
            line.push('\n');
            if s.write_all(line.as_bytes())
                .and_then(|_| s.flush())
                .is_err()
            {
                *guard = None;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn supervise(
    dir: PathBuf,
    m: Manifest,
    granted: Vec<String>,
    keys: Vec<(String, String)>,
    stdin_slot: Arc<Mutex<Option<ChildStdin>>>,
    child_slot: Arc<Mutex<Option<Child>>>,
    stop: Arc<AtomicBool>,
    tx: Sender<Input>,
) {
    let events: Vec<String> = m
        .events
        .iter()
        .filter(|e| granted.contains(e))
        .cloned()
        .collect();
    let program = extension::program(&dir, &m);
    let mut crashes: Vec<Instant> = Vec::new();
    loop {
        let spawned = Command::new(&program)
            .current_dir(&dir)
            .env("JANUS_EXTENSION_ID", &m.id)
            .env("JANUS_EXTENSION_DIR", &dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        let mut child = match spawned {
            Ok(c) => c,
            Err(e) => {
                notice(
                    &tx,
                    format!("Erweiterung {} startet nicht: {e}", m.name()),
                    format!("Extension {} does not start: {e}", m.name()),
                );
                return;
            }
        };
        let out = child.stdout.take().expect("piped");
        let err = child.stderr.take().expect("piped");
        *stdin_slot.lock().expect("stdin") = child.stdin.take();
        *child_slot.lock().expect("child") = Some(child);

        // Fehlerausgabe ins Protokoll von Janus.
        let id = m.id.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                eprintln!("[{id}] {line}");
            }
        });

        // Befehle und Tasten aus extension.ini anmelden.
        let _ = tx.send(Input::Extension(ExtInput::Registered {
            ext: m.id.clone(),
            ext_name: m.name().to_string(),
            commands: m.ext_commands(&keys),
            events: events.clone(),
        }));
        write_line(
            &stdin_slot,
            &Json::obj([
                ("type", Json::str("hello")),
                ("api", Json::Num(1.0)),
                ("janus", Json::str(env!("CARGO_PKG_VERSION"))),
                ("ui_language", Json::str(lang_code())),
                ("speech_language", Json::str(lang_code())),
                (
                    "granted",
                    Json::Arr(
                        events
                            .iter()
                            .map(|e| Json::str(format!("events:{e}")))
                            .collect(),
                    ),
                ),
            ]),
        );

        read_messages(out, &m, &tx);

        // Prozess ist fertig (oder hat die Ausgabe geschlossen).
        *stdin_slot.lock().expect("stdin") = None;
        if let Some(mut c) = child_slot.lock().expect("child").take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        let _ = tx.send(Input::Extension(ExtInput::Removed { ext: m.id.clone() }));
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let now = Instant::now();
        crashes.retain(|t| now.duration_since(*t) < Duration::from_secs(600));
        crashes.push(now);
        if crashes.len() >= 3 {
            notice(
                &tx,
                format!(
                    "Erweiterung {} wurde wegen wiederholter Abstürze abgeschaltet.",
                    m.name()
                ),
                format!(
                    "Extension {} was switched off because of repeated crashes.",
                    m.name()
                ),
            );
            return;
        }
        let wait = [1, 5, 30][crashes.len() - 1];
        janus_core::eprintln_tr!(
            "Erweiterung {} beendet, Neustart in {wait} s",
            "Extension {} ended, restart in {wait} s",
            m.id
        );
        for _ in 0..wait * 10 {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

fn read_messages(out: impl Read, m: &Manifest, tx: &Sender<Input>) {
    let mut reader = BufReader::new(out);
    let mut window = Instant::now();
    let mut count = 0u32;
    let mut warned = false;
    loop {
        let mut buf = Vec::new();
        match reader
            .by_ref()
            .take(MAX_LINE + 1)
            .read_until(b'\n', &mut buf)
        {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        if buf.len() as u64 > MAX_LINE && !buf.ends_with(b"\n") {
            // Überlange Zeile: Rest bis zum Zeilenende verwerfen.
            janus_core::eprintln_tr!(
                "[{}] Zeile über 64 KiB verworfen",
                "[{}] line over 64 KiB dropped",
                m.id
            );
            let mut rest = Vec::new();
            if reader.read_until(b'\n', &mut rest).unwrap_or(0) == 0 {
                return;
            }
            continue;
        }
        if window.elapsed() >= Duration::from_secs(1) {
            window = Instant::now();
            count = 0;
            warned = false;
        }
        count += 1;
        if count > MAX_PER_SECOND {
            if !warned {
                eprintln!(
                    "[{}] mehr als {MAX_PER_SECOND} Nachrichten pro Sekunde, Rest verworfen",
                    m.id
                );
                warned = true;
            }
            continue;
        }
        let line = String::from_utf8_lossy(&buf);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(msg) = Json::parse(line) else {
            janus_core::eprintln_tr!(
                "[{}] kein JSON: {}",
                "[{}] not JSON: {}",
                m.id,
                line.chars().take(80).collect::<String>()
            );
            continue;
        };
        if let Some(input) = to_input(&msg, m) {
            if tx.send(input).is_err() {
                return;
            }
        }
    }
}

/// Eine Nachricht der Erweiterung in eine Eingabe für den Kern übersetzen.
fn to_input(msg: &Json, m: &Manifest) -> Option<Input> {
    let short = |s: &str| s.chars().take(MAX_SPEAK).collect::<String>();
    let x = match msg.text("type") {
        "speak" => {
            let text = short(msg.text("text"));
            if text.trim().is_empty() {
                return None;
            }
            ExtInput::Speak {
                text,
                interrupt: msg.text("priority") == "interrupt",
            }
        }
        "braille" => ExtInput::Braille {
            text: short(msg.text("text")),
        },
        "sound" => ExtInput::Sound {
            name: msg.text("name").to_string(),
        },
        "log" => {
            eprintln!("[{}] {}", m.id, short(msg.text("text")));
            return None;
        }
        // Befehle kommen aus extension.ini; "register" ist nur die Bestätigung.
        "register" => return None,
        other => {
            janus_core::eprintln_tr!(
                "[{}] unbekannte Nachricht: {other}",
                "[{}] unknown message: {other}",
                m.id
            );
            return None;
        }
    };
    Some(Input::Extension(x))
}

/// Ist die Erweiterung eingeschaltet? (für Tests und `janus-ext`)
#[allow(dead_code)]
pub fn enabled(choices: &ExtChoices, id: &str) -> bool {
    choices.get(id).is_some_and(|c| c.enabled)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use janus_core::extension::ExtChoice;
    use std::sync::mpsc;

    /// Eine Erweiterung als kleines Shell-Skript: antwortet auf "command".
    fn fake_extension(root: &std::path::Path, script: &str) {
        use std::os::unix::fs::PermissionsExt;
        let d = root.join("janus/extensions/echo");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("extension.ini"),
            "[extension]\nid = echo\napi = 1\nrun = run.sh\n[name]\nde = Echo\nen = Echo\n\
             [permissions]\nevents = focus\n[keys]\nsay_hi = janus+f11\n[commands]\nsay_hi.de = Hallo sagen\n",
        )
        .unwrap();
        let p = d.join("run.sh");
        std::fs::write(&p, script).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn runs_talks_restarts_and_gives_up() {
        let root = std::env::temp_dir().join(format!("janus-ext-host-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // Antwortet auf hello mit register, auf command mit speak, stirbt bei "die".
        fake_extension(
            &root,
            "#!/bin/sh\nwhile read -r line; do\n  case \"$line\" in\n    *'\"hello\"'*) echo '{\"type\":\"register\"}' ;;\n    *'\"say_hi\"'*) echo '{\"type\":\"speak\",\"text\":\"Hallo\",\"priority\":\"interrupt\"}' ;;\n    *'\"focus\"'*) echo '{\"type\":\"speak\",\"text\":\"Fokus\"}' ;;\n    *'\"die\"'*) exit 3 ;;\n  esac\ndone\n",
        );
        let choices = {
            let mut c = ExtChoices::default();
            *c.get_mut("echo") = ExtChoice {
                id: "echo".into(),
                enabled: true,
                granted: vec!["focus".into()],
                keys: vec![],
            };
            c
        };
        let m = Manifest::parse(
            &std::fs::read_to_string(root.join("janus/extensions/echo/extension.ini")).unwrap(),
        )
        .unwrap();
        let (tx, rx) = mpsc::channel();
        let mut host = Host::new(tx);
        host.start(
            root.join("janus/extensions/echo"),
            m,
            choices.get("echo").unwrap().granted.clone(),
            vec![],
        );
        let next = |rx: &mpsc::Receiver<Input>| rx.recv_timeout(Duration::from_secs(5)).unwrap();
        // Anmeldung mit Taste und erlaubtem Ereignis.
        match next(&rx) {
            Input::Extension(ExtInput::Registered {
                commands, events, ..
            }) => {
                assert_eq!(commands[0].name, "say_hi");
                assert!(commands[0].key.is_some());
                assert_eq!(events, vec!["focus".to_string()]);
            }
            other => panic!("{other:?}"),
        }
        std::thread::sleep(Duration::from_millis(200));
        host.send("echo", &ExtOut::Command("say_hi".into()));
        assert_eq!(
            next(&rx),
            Input::Extension(ExtInput::Speak {
                text: "Hallo".into(),
                interrupt: true
            })
        );
        // Absturz: Janus meldet sie ab und startet sie nach 1 s neu.
        host.send("echo", &ExtOut::Command("die".into()));
        assert_eq!(
            next(&rx),
            Input::Extension(ExtInput::Removed { ext: "echo".into() })
        );
        assert!(matches!(
            next(&rx),
            Input::Extension(ExtInput::Registered { .. })
        ));
        std::thread::sleep(Duration::from_millis(200));
        host.send(
            "echo",
            &ExtOut::Focus {
                name: "OK".into(),
                role: "button".into(),
                value: None,
            },
        );
        assert_eq!(
            next(&rx),
            Input::Extension(ExtInput::Speak {
                text: "Fokus".into(),
                interrupt: false
            })
        );
        host.shutdown();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn messages_are_checked() {
        let m = Manifest::parse("[extension]\nid = x\napi = 1\nrun = x\n").unwrap();
        let long = "a".repeat(10_000);
        let msg = Json::obj([("type", Json::str("speak")), ("text", Json::str(long))]);
        match to_input(&msg, &m) {
            Some(Input::Extension(ExtInput::Speak { text, .. })) => {
                assert_eq!(text.len(), MAX_SPEAK)
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(
            to_input(
                &Json::obj([("type", Json::str("speak")), ("text", Json::str(" "))]),
                &m
            ),
            None
        );
        assert_eq!(
            to_input(&Json::obj([("type", Json::str("hack"))]), &m),
            None
        );
        // Flut: höchstens 50 pro Sekunde kommen durch.
        let lines: String = (0..200)
            .map(|i| format!("{{\"type\":\"speak\",\"text\":\"{i}\"}}\n"))
            .collect();
        let (tx, rx) = mpsc::channel();
        read_messages(lines.as_bytes(), &m, &tx);
        assert_eq!(rx.try_iter().count(), MAX_PER_SECOND as usize);
        // Überlange Zeile wird verworfen, die nächste gilt.
        let big = format!(
            "{}\n{{\"type\":\"speak\",\"text\":\"ok\"}}\n",
            "x".repeat(70_000)
        );
        let (tx, rx) = mpsc::channel();
        read_messages(big.as_bytes(), &m, &tx);
        assert_eq!(rx.try_iter().count(), 1);
    }
}

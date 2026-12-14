//! Hilfspaket für Erweiterungen von Janus (Protokoll API 1).
//! Helper crate for Janus extensions (protocol API 1).
//!
//! Eine Erweiterung ist ein kleines Rust-Programm. Es beschreibt in
//! `extension.ini` seine Befehle und Tasten und schreibt hier nur, was bei
//! einem Befehl passieren soll:
//!
//! ```no_run
//! use janus_extension::{Context, Extension};
//!
//! struct Hello;
//!
//! impl Extension for Hello {
//!     fn command(&mut self, cx: &mut Context, name: &str) {
//!         if name == "say_hello" {
//!             let text = cx.tr("Hallo!", "Hello!");
//!             cx.speak_now(text);
//!         }
//!     }
//! }
//!
//! fn main() {
//!     janus_extension::run(Hello);
//! }
//! ```
//!
//! Janus startet das Programm selbst und spricht mit ihm über JSON-Zeilen
//! auf Standardeingabe und -ausgabe; darum nie selbst etwas mit `println!`
//! ausgeben – für eigene Meldungen gibt es [`Context::log`] (landet im
//! Protokoll von Janus). Ohne fremde Pakete.

pub use janus_core::json::Json;
use std::io::{BufRead, Write};
use std::path::PathBuf;

/// Der neue Fokus (nur wenn die Erweiterung `events = focus` hat und der
/// Benutzer es erlaubt hat). Bei Kennwortfeldern fehlt `value` immer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Focus {
    pub name: String,
    /// Rolle als englisches Wort, z. B. "button", "edit", "link".
    pub role: String,
    pub value: Option<String>,
}

/// Was eine Erweiterung tun kann. Alles außer [`Extension::command`] ist
/// freiwillig.
pub trait Extension {
    /// Janus hat Hallo gesagt; die Sprache ist bekannt.
    fn start(&mut self, _cx: &mut Context) {}
    /// Eine Taste der Erweiterung wurde gedrückt (Name aus extension.ini).
    fn command(&mut self, cx: &mut Context, name: &str);
    /// Der Fokus hat gewechselt (`events = focus`).
    fn focus(&mut self, _cx: &mut Context, _focus: &Focus) {}
    /// Ein anderes Fenster ist vorne (`events = foreground`).
    fn foreground(&mut self, _cx: &mut Context, _title: &str, _app: &str) {}
    /// Die Sprache von Janus hat sich geändert.
    fn language_changed(&mut self, _cx: &mut Context) {}
    /// Janus beendet die Erweiterung gleich.
    fn shutdown(&mut self, _cx: &mut Context) {}
}

/// Der Draht zu Janus.
pub struct Context {
    ui_language: String,
    out: Box<dyn Write>,
}

impl Context {
    fn new(out: Box<dyn Write>) -> Context {
        Context {
            ui_language: "en".into(),
            out,
        }
    }

    fn send(&mut self, msg: Json) {
        let mut line = msg.to_line();
        line.push('\n');
        // Ist Janus weg, gibt es niemanden mehr zum Reden: still beenden.
        if self
            .out
            .write_all(line.as_bytes())
            .and_then(|_| self.out.flush())
            .is_err()
        {
            std::process::exit(0);
        }
    }

    /// Text sprechen, nach dem, was Janus gerade sagt.
    pub fn speak(&mut self, text: &str) {
        self.send(Json::obj([
            ("type", Json::str("speak")),
            ("text", Json::str(text)),
            ("priority", Json::str("normal")),
        ]));
    }

    /// Text sofort sprechen (unterbricht Janus) – für Antworten auf Tasten.
    pub fn speak_now(&mut self, text: &str) {
        self.send(Json::obj([
            ("type", Json::str("speak")),
            ("text", Json::str(text)),
            ("priority", Json::str("interrupt")),
        ]));
    }

    /// Kurz auf der Braillezeile zeigen.
    pub fn braille(&mut self, text: &str) {
        self.send(Json::obj([
            ("type", Json::str("braille")),
            ("text", Json::str(text)),
        ]));
    }

    /// Einen Ton aus dem Klangthema spielen, z. B. "error" oder "edge".
    pub fn sound(&mut self, name: &str) {
        self.send(Json::obj([
            ("type", Json::str("sound")),
            ("name", Json::str(name)),
        ]));
    }

    /// Meldung für das Protokoll von Janus (`janus -d`), nicht gesprochen.
    pub fn log(&mut self, text: &str) {
        self.send(Json::obj([
            ("type", Json::str("log")),
            ("text", Json::str(text)),
        ]));
    }

    /// Sprache der Oberfläche von Janus: "de" oder "en".
    pub fn ui_language(&self) -> &str {
        &self.ui_language
    }

    /// Deutsch oder Englisch, je nach Sprache von Janus.
    pub fn tr<'a>(&self, de: &'a str, en: &'a str) -> &'a str {
        if self.ui_language.starts_with("de") {
            de
        } else {
            en
        }
    }

    /// Der Ordner der Erweiterung (für eigene Dateien).
    pub fn dir(&self) -> PathBuf {
        std::env::var_os("JANUS_EXTENSION_DIR")
            .map(PathBuf::from)
            .or_else(|| std::env::current_exe().ok()?.parent().map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."))
    }

    /// Einen Befehl im Terminal ausführen (`sh -c`) und seine Ausgabe
    /// zurückgeben, ohne Leerzeilen am Ende. Bei einem Fehler: die
    /// Fehlermeldung des Befehls.
    pub fn run_command(&self, command: &str) -> String {
        match std::process::Command::new("sh")
            .arg("-c")
            .arg(command)
            .stdin(std::process::Stdio::null())
            .output()
        {
            Ok(o) => {
                let text = if o.stdout.is_empty() {
                    o.stderr
                } else {
                    o.stdout
                };
                String::from_utf8_lossy(&text).trim_end().to_string()
            }
            Err(e) => e.to_string(),
        }
    }

    /// Ortszeit.
    pub fn local_time(&self) -> LocalTime {
        LocalTime::now()
    }
}

/// Ortszeit mit allem, was man zum Ansagen braucht.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    /// 1 bis 12
    pub month: u32,
    pub day: u32,
    /// 0 = Sonntag
    pub weekday: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    /// Tag im Jahr, 1 bis 366
    pub day_of_year: u32,
}

impl LocalTime {
    #[cfg(unix)]
    pub fn now() -> LocalTime {
        use std::os::raw::{c_char, c_int, c_long};
        #[repr(C)]
        struct Tm {
            sec: c_int,
            min: c_int,
            hour: c_int,
            mday: c_int,
            mon: c_int,
            year: c_int,
            wday: c_int,
            yday: c_int,
            isdst: c_int,
            gmtoff: c_long,
            zone: *const c_char,
        }
        extern "C" {
            fn time(t: *mut i64) -> i64;
            fn localtime_r(t: *const i64, tm: *mut Tm) -> *mut Tm;
        }
        // SAFETY: Tm wie in glibc; localtime_r füllt es.
        unsafe {
            let t = time(std::ptr::null_mut());
            let mut tm: Tm = std::mem::zeroed();
            localtime_r(&t, &mut tm);
            LocalTime {
                year: tm.year + 1900,
                month: (tm.mon + 1) as u32,
                day: tm.mday as u32,
                weekday: tm.wday as u32,
                hour: tm.hour as u32,
                minute: tm.min as u32,
                second: tm.sec as u32,
                day_of_year: (tm.yday + 1) as u32,
            }
        }
    }

    #[cfg(not(unix))]
    pub fn now() -> LocalTime {
        LocalTime {
            year: 1970,
            month: 1,
            day: 1,
            weekday: 4,
            hour: 0,
            minute: 0,
            second: 0,
            day_of_year: 1,
        }
    }

    /// Kalenderwoche nach ISO 8601 (Woche beginnt Montag; Woche 1 enthält
    /// den ersten Donnerstag).
    pub fn iso_week(&self) -> u32 {
        let leap = |y: i32| (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        // Wochentage nach ISO: Montag = 1 … Sonntag = 7.
        let iso_wd = if self.weekday == 0 {
            7
        } else {
            self.weekday as i32
        };
        let doy = self.day_of_year as i32;
        let jan1 = (iso_wd - 1 - (doy - 1)).rem_euclid(7) + 1;
        let prev = self.year - 1;
        let jan1_prev = (jan1 - 1 - if leap(prev) { 366 } else { 365 }).rem_euclid(7) + 1;
        // 53 Wochen: Jahr beginnt mit Donnerstag, oder Schaltjahr mit Mittwoch.
        let weeks = |y: i32, j: i32| -> i32 {
            if j == 4 || (leap(y) && j == 3) {
                53
            } else {
                52
            }
        };
        let w = (doy - iso_wd + 10) / 7;
        if w < 1 {
            weeks(prev, jan1_prev) as u32
        } else if w > weeks(self.year, jan1) {
            1
        } else {
            w as u32
        }
    }
}

fn dispatch<E: Extension>(ext: &mut E, cx: &mut Context, msg: &Json) -> bool {
    match msg.text("type") {
        "hello" => {
            let l = msg.text("ui_language");
            if !l.is_empty() {
                cx.ui_language = l.to_string();
            }
            cx.send(Json::obj([("type", Json::str("register"))]));
            ext.start(cx);
        }
        "command" => ext.command(cx, msg.text("name")),
        "event" => match msg.text("event") {
            "focus" => {
                let f = Focus {
                    name: msg.text("name").to_string(),
                    role: msg.text("role").to_string(),
                    value: msg.get("value").and_then(Json::as_str).map(String::from),
                };
                ext.focus(cx, &f);
            }
            "foreground" => ext.foreground(cx, msg.text("title"), msg.text("app")),
            _ => {}
        },
        "language" => {
            cx.ui_language = msg.text("ui_language").to_string();
            ext.language_changed(cx);
        }
        "shutdown" => {
            ext.shutdown(cx);
            return false;
        }
        _ => {}
    }
    true
}

/// Die Erweiterung laufen lassen, bis Janus sie beendet.
pub fn run<E: Extension>(mut ext: E) {
    let mut cx = Context::new(Box::new(std::io::stdout()));
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let Ok(msg) = Json::parse(line.trim()) else {
            continue;
        };
        if !dispatch(&mut ext, &mut cx, &msg) {
            break;
        }
    }
}

/// Zum Ausprobieren ohne Janus (in Tests oder `janus-ext try`): schickt
/// Hallo und die Nachrichten und gibt zurück, was die Erweiterung sagt.
pub fn simulate<E: Extension>(ext: &mut E, ui_language: &str, messages: &[Json]) -> Vec<Json> {
    use std::sync::{Arc, Mutex};
    #[derive(Clone)]
    struct Buf(Arc<Mutex<Vec<u8>>>);
    impl Write for Buf {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().expect("buf").extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let buf = Buf(Arc::new(Mutex::new(Vec::new())));
    let mut cx = Context::new(Box::new(buf.clone()));
    let hello = Json::obj([
        ("type", Json::str("hello")),
        ("api", Json::Num(1.0)),
        ("ui_language", Json::str(ui_language)),
    ]);
    dispatch(ext, &mut cx, &hello);
    for m in messages {
        if !dispatch(ext, &mut cx, m) {
            break;
        }
    }
    let text = String::from_utf8_lossy(&buf.0.lock().expect("buf")).into_owned();
    text.lines()
        .filter_map(|l| Json::parse(l).ok())
        .filter(|m| m.text("type") != "register")
        .collect()
}

/// Nachricht "Befehl" für [`simulate`].
pub fn command(name: &str) -> Json {
    Json::obj([("type", Json::str("command")), ("name", Json::str(name))])
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Hello;
    impl Extension for Hello {
        fn command(&mut self, cx: &mut Context, name: &str) {
            if name == "hi" {
                let t = cx.tr("Hallo", "Hello");
                cx.speak_now(t);
            }
        }
        fn focus(&mut self, cx: &mut Context, f: &Focus) {
            cx.speak(&format!("{} {}", f.role, f.value.as_deref().unwrap_or("-")));
        }
    }

    #[test]
    fn talks_like_janus_expects() {
        let out = simulate(&mut Hello, "de", &[command("hi"), command("unknown")]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].text("type"), "speak");
        assert_eq!(out[0].text("text"), "Hallo");
        assert_eq!(out[0].text("priority"), "interrupt");
        let out = simulate(&mut Hello, "en", &[command("hi")]);
        assert_eq!(out[0].text("text"), "Hello");
        let focus = Json::parse(
            r#"{"type":"event","event":"focus","name":"PW","role":"edit","value":null}"#,
        )
        .unwrap();
        let out = simulate(&mut Hello, "en", &[focus]);
        assert_eq!(out[0].text("text"), "edit -");
    }

    fn t(year: i32, day_of_year: u32, weekday: u32) -> LocalTime {
        LocalTime {
            year,
            month: 1,
            day: 1,
            weekday,
            hour: 0,
            minute: 0,
            second: 0,
            day_of_year,
        }
    }

    #[test]
    fn iso_weeks() {
        // 13.12.2026: Sonntag, Tag 347 → KW 50
        assert_eq!(t(2026, 347, 0).iso_week(), 50);
        // 1.1.2026: Donnerstag → KW 1
        assert_eq!(t(2026, 1, 4).iso_week(), 1);
        // 1.1.2027: Freitag → KW 53 von 2026 (2026 beginnt mit Donnerstag)
        assert_eq!(t(2027, 1, 5).iso_week(), 53);
        // 31.12.2024: Dienstag → KW 1 von 2025
        assert_eq!(t(2024, 366, 2).iso_week(), 1);
        // 1.1.2023: Sonntag → KW 52 von 2022
        assert_eq!(t(2023, 1, 0).iso_week(), 52);
        // 28.12.2020: Montag → KW 53 (2020 ist Schaltjahr, beginnt Mittwoch)
        assert_eq!(t(2020, 363, 1).iso_week(), 53);
    }
}

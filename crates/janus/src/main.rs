//! Janus – Screenreader-Prototyp für Linux und Windows.
//!
//! Dies ist die "imperative Shell": Sie startet die Backends, sammelt alle
//! Eingaben in einem Kanal, gibt sie an den reinen Reducer aus `janus-core`
//! und führt die zurückgegebenen Effekte aus.

mod extensions;
mod keys;
mod sim;
#[cfg(unix)]
mod update;
#[cfg(unix)]
mod voice;

use janus_core::i18n::tr;
use janus_core::platform::{
    AccessibilityBackend, BrailleOutput, InputSource, KeySink, SpeechOutput,
};
use janus_core::{reduce, Effect, Input, KeyEvent, Priority, State};
use std::sync::mpsc;

struct Outputs {
    speech: Box<dyn SpeechOutput>,
    braille: Option<Box<dyn BrailleOutput>>,
    /// Wohin durchgereichte Tasten gehen (uinput oder Simulation).
    keys: Option<Box<dyn KeySink>>,
    /// Klangthema, falls eines geladen ist.
    sounds: Option<janus_sound::Sounds>,
    /// Klänge zusätzlich als Text zeigen (bei `--console`).
    print_sounds: bool,
    /// Eigener Alt+Tab-Umschalter und der Weg zurück zum Reducer.
    switcher: Option<Box<dyn janus_core::WindowSwitcher>>,
    tx: Option<mpsc::Sender<Input>>,
    quit: bool,
    /// Fokusrahmen (X11), wird beim ersten Gebrauch angelegt.
    #[cfg(unix)]
    frame: Option<janus_linux::focus_frame::FocusFrame>,
    frame_failed: bool,
    /// Großschrift-Fenster: Kindprozess mit Größe und Farben.
    large_print: Option<LargePrint>,
    /// Übungsfenster (`janus-settings --exercises`) für Trainer und Lehrer.
    exercise: Option<ExerciseWindow>,
    /// Spracheingabe (Aufnahme und Erkennung im Hintergrund).
    #[cfg(unix)]
    voice: Option<voice::Voice>,
    /// Weg zurück zum Reducer für die Spracheingabe.
    voice_tx: Option<mpsc::Sender<Input>>,
    /// Laufende Erweiterungen (None mit --no-extensions).
    extensions: Option<extensions::Host>,
}

/// Das laufende Übungsfenster.
struct ExerciseWindow {
    child: std::process::Child,
}

impl Drop for ExerciseWindow {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Das laufende Großschrift-Fenster (`janus-settings --grossschrift`).
struct LargePrint {
    child: std::process::Child,
    size: i32,
    colors: janus_core::settings::PrintColors,
}

impl Drop for LargePrint {
    fn drop(&mut self) {
        // stdin schließen beendet das Fenster; zur Sicherheit auch beenden.
        drop(self.child.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Outputs {
    fn run(&mut self, fx: Effect, backend: &mut dyn AccessibilityBackend) {
        let res = match &fx {
            Effect::ForwardKey { code, value } => match &mut self.keys {
                Some(k) => k.forward(*code, *value),
                None => Ok(()),
            },
            Effect::Quit => {
                self.quit = true;
                if let Some(h) = &mut self.extensions {
                    h.shutdown();
                }
                Ok(())
            }
            Effect::ToExtension { ext, message } => {
                if let Some(h) = &self.extensions {
                    h.send(ext, message);
                }
                Ok(())
            }
            Effect::ReloadExtensions => {
                match &mut self.extensions {
                    Some(h) => h.reload(),
                    None => {
                        let msg = janus_core::i18n::tr(
                            "Erweiterungen sind abgeschaltet (janus --no-extensions).",
                            "Extensions are switched off (janus --no-extensions).",
                        );
                        control::mirror(msg);
                        let _ = self.speech.speak(msg, false);
                    }
                }
                Ok(())
            }
            Effect::Speak { text, priority } => {
                control::mirror(text);
                self.speech.speak(text, *priority == Priority::Interrupt)
            }
            Effect::StopSpeech => self.speech.stop(),
            Effect::Braille { text, cursor } => match &mut self.braille {
                Some(b) => b.write(text, *cursor),
                None => Ok(()),
            },
            Effect::Sound(name) => {
                if self.print_sounds {
                    println!("[{}] {name}", janus_core::i18n::tr("Klang   ", "Sound   "));
                }
                match &self.sounds {
                    Some(s) => s.play(name),
                    None => Ok(()),
                }
            }
            Effect::Platform(action) => backend.perform(action),
            Effect::Switcher(req) => self.switch(req),
            Effect::OpenSettings => open_settings_window(),
            Effect::Highlight(frame) => self.highlight(frame.as_ref()),
            Effect::LargePrint { text, size, colors } => self.large_print(text, *size, *colors),
            Effect::LargePrintClose => {
                self.large_print = None;
                Ok(())
            }
            Effect::Exercise(view) => self.exercise_window(view),
            Effect::ExerciseClose => {
                self.exercise = None;
                Ok(())
            }
            Effect::SaveSettings(s) => s.save().map(|_| ()).map_err(Into::into),
            Effect::Listen(req) => {
                self.listen((**req).clone());
                Ok(())
            }
            Effect::ListenStop => {
                #[cfg(unix)]
                if let Some(v) = &mut self.voice {
                    v.stop();
                }
                Ok(())
            }
            Effect::AnnounceClock { date } => {
                let text = janus_core::voice::clock_text(&clock::now(), *date);
                control::mirror(&text);
                self.speech.speak(&text, true)
            }
        };
        if let Err(e) = res {
            if let Effect::Platform(janus_core::Action::TypeText(_)) = &fx {
                // Nie den Text ausgeben (Diktat, Braille-Tastatur); den
                // Grund aber ansagen, sonst wartet man vergeblich.
                janus_core::eprintln_tr!("Fehler bei TypeText: {e}", "Error with TypeText: {e}");
                let msg = e.to_string();
                control::mirror(&msg);
                let _ = self.speech.speak(&msg, false);
            } else {
                janus_core::eprintln_tr!("Fehler bei {fx:?}: {e}", "Error with {fx:?}: {e}");
            }
        }
    }
}

impl Outputs {
    #[cfg(unix)]
    fn listen(&mut self, req: janus_core::voice::ListenRequest) {
        if self.voice.is_none() {
            self.voice = self.voice_tx.clone().map(voice::Voice::new);
        }
        if let Some(v) = &mut self.voice {
            v.listen(req);
        }
    }

    #[cfg(not(unix))]
    fn listen(&mut self, _req: janus_core::voice::ListenRequest) {
        if let Some(tx) = &self.voice_tx {
            let _ = tx.send(Input::Voice(janus_core::voice::VoiceEvent::Failed(
                janus_core::i18n::tr(
                    "Die Spracheingabe gibt es derzeit nur unter Linux.",
                    "Voice input is currently only available on Linux.",
                )
                .into(),
            )));
        }
    }

    #[cfg(unix)]
    fn highlight(
        &mut self,
        frame: Option<&janus_core::HighlightFrame>,
    ) -> Result<(), janus_core::platform::BoxError> {
        if self.frame.is_none() {
            if frame.is_none() || self.frame_failed {
                return Ok(());
            }
            match janus_linux::focus_frame::FocusFrame::new() {
                Ok(f) => self.frame = Some(f),
                Err(e) => {
                    self.frame_failed = true; // nur einmal melden
                    return Err(e);
                }
            }
        }
        let f = self.frame.as_mut().expect("eben angelegt");
        match frame {
            Some(fr) => f.show(fr),
            None => f.hide(),
        }
    }

    #[cfg(not(unix))]
    fn highlight(
        &mut self,
        _frame: Option<&janus_core::HighlightFrame>,
    ) -> Result<(), janus_core::platform::BoxError> {
        Ok(())
    }

    /// Übungsfenster zeigen bzw. auffrischen; startet es bei Bedarf.
    fn exercise_window(
        &mut self,
        view: &janus_core::effect::ExerciseView,
    ) -> Result<(), janus_core::platform::BoxError> {
        use std::io::Write;
        let alive = self
            .exercise
            .as_mut()
            .is_some_and(|w| matches!(w.child.try_wait(), Ok(None)));
        if !alive {
            self.exercise = None;
            let child = std::process::Command::new(helper_exe("janus-settings"))
                .arg("--exercises")
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .spawn()
                .map_err(|e| {
                    janus_core::trf!(
                        "Übungsfenster nicht gestartet ({e})",
                        "Exercise window not started ({e})"
                    )
                })?;
            self.exercise = Some(ExerciseWindow { child });
        }
        let w = self.exercise.as_mut().expect("eben gestartet");
        let res = match w.child.stdin.as_mut() {
            Some(pipe) => pipe.write_all(format!("{}\n", view.to_line()).as_bytes()),
            None => Ok(()),
        };
        if res.is_err() {
            self.exercise = None;
        }
        res.map_err(Into::into)
    }

    /// Text ins Großschrift-Fenster schreiben; startet es bei Bedarf neu,
    /// auch wenn sich Größe oder Farben geändert haben.
    fn large_print(
        &mut self,
        text: &str,
        size: i32,
        colors: janus_core::settings::PrintColors,
    ) -> Result<(), janus_core::platform::BoxError> {
        use std::io::Write;
        let alive = self.large_print.as_mut().is_some_and(|lp| {
            lp.size == size && lp.colors == colors && matches!(lp.child.try_wait(), Ok(None))
        });
        if !alive {
            self.large_print = None;
            let (fg, bg) = colors.css();
            let child = std::process::Command::new(helper_exe("janus-settings"))
                .args(["--large-print", &size.to_string(), fg, bg])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .spawn()
                .map_err(|e| {
                    janus_core::trf!(
                        "Großschrift-Fenster nicht gestartet ({e})",
                        "Large print window not started ({e})"
                    )
                })?;
            self.large_print = Some(LargePrint {
                child,
                size,
                colors,
            });
        }
        let lp = self.large_print.as_mut().expect("eben gestartet");
        let line = text.replace(['\n', '\r'], " ");
        let res = lp
            .child
            .stdin
            .as_mut()
            .ok_or(janus_core::i18n::tr(
                "Großschrift-Fenster ohne Eingabe",
                "large print window without input",
            ))?
            .write_all(format!("{line}\n").as_bytes());
        if res.is_err() {
            self.large_print = None; // beim nächsten Text neu starten
        }
        res.map_err(Into::into)
    }

    fn switch(
        &mut self,
        req: &janus_core::SwitcherRequest,
    ) -> Result<(), janus_core::platform::BoxError> {
        let Some(sw) = &mut self.switcher else {
            return Ok(());
        };
        match req {
            janus_core::SwitcherRequest::List => {
                // Bei einem Fehler eine leere Liste schicken, damit der
                // Umschalter nicht hängen bleibt.
                let list = sw.list().unwrap_or_else(|e| {
                    janus_core::eprintln_tr!("Fensterliste: {e}", "Window list: {e}");
                    Vec::new()
                });
                if let Some(tx) = &self.tx {
                    let _ = tx.send(Input::Event(janus_core::Event::WindowList(list)));
                }
                Ok(())
            }
            janus_core::SwitcherRequest::Activate(id) => sw.activate(id),
        }
    }
}

/// Startet das Einstellungsfenster (liegt neben `janus` oder im PATH).
/// Hilfsprogramm neben janus (sonst über PATH). Für janus-settings gilt
/// auch der frühere deutsche Name janus-einstellungen.
fn helper_exe(name: &str) -> std::path::PathBuf {
    let dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    let mut names = vec![name];
    if name == "janus-settings" {
        names.push("janus-einstellungen");
    }
    for n in &names {
        if let Some(p) = dir.as_ref().map(|d| d.join(n)).filter(|p| p.exists()) {
            return p;
        }
    }
    let in_path = |n: &str| {
        std::env::var_os("PATH")
            .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(n).is_file()))
    };
    names
        .iter()
        .find(|n| in_path(n))
        .map_or_else(|| name.into(), |n| (*n).into())
}

fn open_settings_window() -> Result<(), janus_core::platform::BoxError> {
    let exe = helper_exe("janus-settings");
    std::process::Command::new(exe)
        .stdin(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| {
            janus_core::trf!(
                "Einstellungsfenster nicht gefunden ({e})",
                "Settings window not found ({e})"
            )
            .into()
        })
}

/// Steuerung eines laufenden Janus von außen: "Janus Übungen" aus dem
/// Startmenü (`janus --exercises`) und die Fernsteuerung aus einem Terminal,
/// auch über SSH (`janus --send BEFEHL`, `janus --remote`).
///
/// Nur für den eigenen Benutzer: Der Ordner liegt in `$XDG_RUNTIME_DIR`
/// (über SSH ohne diese Variable in /run/user/UID, sonst /tmp) mit Rechten
/// 0700, alle Dateien darin mit 0600. Befehle sind Zeilen der festen Sprache
/// aus [`keys::parse_remote`]; alles andere wird verworfen. Was Janus
/// spricht, geht nur dann in eine Datei, solange eine Fernsteuerung
/// zuhört, und diese Datei verschwindet mit ihr.
#[cfg(unix)]
mod control {
    use crate::keys::{parse_remote, remote_help, Remote};
    use janus_core::i18n::tr;
    use janus_core::{Event, Input, KeyEvent};
    use std::io::{BufRead, Read, Seek, SeekFrom, Write};
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    fn uid() -> u32 {
        std::fs::metadata("/proc/self")
            .map(|m| m.uid())
            .unwrap_or(0)
    }

    pub fn dir() -> PathBuf {
        if let Some(run) = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from) {
            if run.is_dir() {
                return run.join("janus");
            }
        }
        // SSH-Sitzung ohne XDG_RUNTIME_DIR: derselbe Ordner wie am Desktop.
        let run = PathBuf::from(format!("/run/user/{}", uid()));
        if run.is_dir() {
            return run.join("janus");
        }
        PathBuf::from(format!("/tmp/janus-{}", uid()))
    }

    fn pid_alive(pid: u32) -> bool {
        Path::new(&format!("/proc/{pid}")).exists()
    }

    fn running_pid() -> Option<u32> {
        let pid: u32 = std::fs::read_to_string(dir().join("janus.pid"))
            .ok()?
            .trim()
            .parse()
            .ok()?;
        let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
        (comm.trim() == "janus" && pid != std::process::id()).then_some(pid)
    }

    fn private_file(path: &Path) -> std::io::Result<std::fs::File> {
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
    }

    /// Eine Zeile an das laufende Janus schicken (als eigene Datei, damit
    /// mehrere Befehle schnell hintereinander nicht verloren gehen).
    pub fn send_line(line: &str) -> std::io::Result<()> {
        static SEQ: AtomicU32 = AtomicU32::new(0);
        let d = dir();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |t| t.as_nanos());
        let name = format!(
            "cmd-{nanos:024}-{}-{:04}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::SeqCst)
        );
        let tmp = d.join(format!(".{name}"));
        private_file(&tmp)?.write_all(line.as_bytes())?;
        std::fs::rename(&tmp, d.join(name))
    }

    /// Läuft schon ein Janus? Dann den Befehl dorthin geben.
    pub fn ask_running(word: &str) -> bool {
        running_pid().is_some()
            && matches!(parse_remote(word), Remote::Command(_))
            && send_line(word).is_ok()
    }

    /// Gesprochenes an alle verbundenen Fernsteuerungen weitergeben.
    pub fn mirror(text: &str) {
        let Ok(rd) = std::fs::read_dir(dir()) else {
            return;
        };
        for e in rd.flatten() {
            let name = e.file_name();
            let Some(pid) = name
                .to_str()
                .and_then(|n| n.strip_prefix("spoken-"))
                .and_then(|p| p.parse::<u32>().ok())
            else {
                continue;
            };
            if !pid_alive(pid) {
                // Fernsteuerung ohne Aufräumen beendet (Strg+C, Verbindung weg).
                let _ = std::fs::remove_file(e.path());
                continue;
            }
            if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(e.path()) {
                let _ = writeln!(f, "{}", text.replace('\n', " "));
            }
        }
    }

    fn handle(line: &str, tx: &mpsc::Sender<Input>, start: Instant) -> bool {
        let input: Vec<Input> = match parse_remote(line) {
            Remote::Command(c) => vec![Input::Command(c)],
            Remote::Say(text) => vec![Input::Event(Event::Announcement {
                text,
                important: false,
            })],
            Remote::Keys(seq) => {
                let t0 = start.elapsed().as_millis() as u64;
                seq.into_iter()
                    .enumerate()
                    .map(|(i, (code, value))| {
                        Input::Key(KeyEvent {
                            code,
                            value,
                            time_ms: t0 + i as u64,
                        })
                    })
                    .collect()
            }
            Remote::Help | Remote::Unknown => vec![],
        };
        input.into_iter().all(|i| tx.send(i).is_ok())
    }

    /// Im laufenden Janus: PID ablegen und auf Befehle warten.
    pub fn serve(tx: mpsc::Sender<Input>) {
        let d = dir();
        if std::fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(&d)
            .is_err()
        {
            return;
        }
        let _ = std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700));
        let _ = std::fs::write(d.join("janus.pid"), std::process::id().to_string());
        // Alte Befehle von früher nicht ausführen.
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if n == "command" || n.starts_with("cmd-") || n.starts_with(".cmd-") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        let me = uid();
        let start = Instant::now();
        std::thread::Builder::new()
            .name("steuerung".into())
            .spawn(move || loop {
                std::thread::sleep(Duration::from_millis(100));
                let Ok(rd) = std::fs::read_dir(&d) else {
                    continue;
                };
                let mut files: Vec<PathBuf> = rd
                    .flatten()
                    .filter(|e| {
                        let n = e.file_name().to_string_lossy().into_owned();
                        n == "command" || n.starts_with("cmd-")
                    })
                    .map(|e| e.path())
                    .collect();
                files.sort();
                for f in files {
                    let ok = std::fs::metadata(&f)
                        .is_ok_and(|m| m.uid() == me && m.is_file() && m.len() <= 65_536);
                    let text = if ok {
                        std::fs::read_to_string(&f).unwrap_or_default()
                    } else {
                        String::new()
                    };
                    let _ = std::fs::remove_file(&f);
                    for line in text.lines() {
                        if !handle(line, &tx, start) {
                            return;
                        }
                    }
                }
            })
            .ok();
    }

    // ───────────── Seite der Fernsteuerung (im Terminal, auch über SSH) ─────────────

    /// Datei, in die Janus spricht, solange diese Fernsteuerung läuft.
    struct Listening(PathBuf);

    impl Listening {
        fn start() -> std::io::Result<Listening> {
            let p = dir().join(format!("spoken-{}", std::process::id()));
            private_file(&p)?;
            Ok(Listening(p))
        }

        fn read_new(&self, offset: &mut u64) -> String {
            read_new(&self.0, offset)
        }
    }

    /// Was seit dem letzten Aufruf dazugekommen ist.
    fn read_new(path: &Path, offset: &mut u64) -> String {
        let mut out = String::new();
        if let Ok(mut f) = std::fs::File::open(path) {
            if f.seek(SeekFrom::Start(*offset)).is_ok() {
                let _ = f.read_to_string(&mut out);
                *offset += out.len() as u64;
            }
        }
        out
    }

    impl Drop for Listening {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn not_running() -> i32 {
        eprintln!(
            "{}",
            tr(
                "Janus läuft nicht (für diesen Benutzer auf diesem Rechner).",
                "Janus is not running (for this user on this computer).",
            )
        );
        1
    }

    /// Befehlszeilen aus den Argumenten von `--send`: alles nach `say` ist
    /// Text; sonst trennt `;` mehrere Befehle, einzelne Wörter gehen auch.
    pub fn lines_from_args(args: &[String]) -> Vec<String> {
        let joined = args.join(" ");
        let lower = joined.trim_start().to_lowercase();
        if ["say ", "sag ", "sage "]
            .iter()
            .any(|p| lower.starts_with(p))
        {
            return vec![joined.trim().to_string()];
        }
        let lines: Vec<String> = joined
            .split(';')
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        let all_known = lines.iter().all(|l| parse_remote(l) != Remote::Unknown);
        if !all_known && args.len() > 1 && args.iter().all(|a| parse_remote(a) != Remote::Unknown) {
            return args.to_vec();
        }
        lines
    }

    /// `janus --send BEFEHL`: schicken, kurz zuhören, Antwort ausgeben.
    pub fn send_once(args: &[String]) -> i32 {
        let lines = lines_from_args(args);
        if lines.is_empty() || lines.iter().any(|l| parse_remote(l) == Remote::Help) {
            println!("{}", remote_help());
            return 0;
        }
        if let Some(bad) = lines.iter().find(|l| parse_remote(l) == Remote::Unknown) {
            eprintln!(
                "{} {bad}\n{}",
                tr("Unbekannter Befehl:", "Unknown command:"),
                tr(
                    "janus --send hilfe zeigt die Befehle.",
                    "janus --send help shows the commands."
                )
            );
            return 2;
        }
        if running_pid().is_none() {
            return not_running();
        }
        let listen = Listening::start().ok();
        for l in &lines {
            if let Err(e) = send_line(l) {
                eprintln!("{}: {e}", dir().display());
                return 1;
            }
        }
        // Antwort abwarten: bis 0,8 s nach der letzten Ansage, höchstens 4 s.
        let Some(listen) = listen else { return 0 };
        let mut offset = 0;
        let begin = Instant::now();
        let mut last = None::<Instant>;
        let mut out = std::io::stdout();
        while begin.elapsed() < Duration::from_secs(4) {
            std::thread::sleep(Duration::from_millis(100));
            let new = listen.read_new(&mut offset);
            if !new.is_empty() {
                let _ = out.write_all(new.as_bytes());
                let _ = out.flush();
                last = Some(Instant::now());
            }
            match last {
                Some(t) if t.elapsed() > Duration::from_millis(800) => break,
                None if begin.elapsed() > Duration::from_millis(1500) => break,
                _ => {}
            }
        }
        0
    }

    /// `janus --remote`: Befehle Zeile für Zeile, Gesprochenes erscheint im
    /// Terminal.
    pub fn session() -> i32 {
        if running_pid().is_none() {
            return not_running();
        }
        let listen = match Listening::start() {
            Ok(l) => l,
            Err(e) => {
                eprintln!("{}: {e}", dir().display());
                return 1;
            }
        };
        println!(
            "{}",
            tr(
                "Fernsteuerung für Janus. Was Janus sagt, steht hier. hilfe zeigt die Befehle, q beendet.",
                "Remote control for Janus. What Janus says appears here. help shows the commands, q ends.",
            )
        );
        let path = listen.0.clone();
        std::thread::spawn(move || {
            let mut offset = 0;
            let mut out = std::io::stdout();
            while path.exists() {
                std::thread::sleep(Duration::from_millis(100));
                let new = read_new(&path, &mut offset);
                if !new.is_empty() {
                    let _ = out.write_all(new.as_bytes());
                    let _ = out.flush();
                }
            }
        });
        let mut last_send: Option<Instant> = None;
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            let t = line.trim();
            if t.is_empty() {
                continue;
            }
            if matches!(t.to_lowercase().as_str(), "q" | "quit" | "exit" | "ende") {
                break;
            }
            match parse_remote(t) {
                Remote::Help => println!("{}", remote_help()),
                Remote::Unknown => println!(
                    "{} {t}. {}",
                    tr("Unbekannt:", "Unknown:"),
                    tr("hilfe zeigt die Befehle.", "help shows the commands.")
                ),
                _ => {
                    if running_pid().is_none() {
                        println!(
                            "{}",
                            tr("Janus läuft nicht mehr.", "Janus is no longer running.")
                        );
                        break;
                    }
                    if let Err(e) = send_line(t) {
                        println!("{}: {e}", dir().display());
                    }
                    last_send = Some(Instant::now());
                }
            }
        }
        // Antworten auf die letzten Befehle noch abwarten.
        if last_send.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            std::thread::sleep(Duration::from_millis(1500));
        }
        drop(listen);
        0
    }
}

#[cfg(not(unix))]
mod control {
    pub fn ask_running(_word: &str) -> bool {
        false
    }
    pub fn serve(_tx: std::sync::mpsc::Sender<janus_core::Input>) {}
    pub fn mirror(_text: &str) {}
    pub fn send_once(_args: &[String]) -> i32 {
        janus_core::eprintln_tr!(
            "Fernsteuerung gibt es derzeit nur unter Linux.",
            "Remote control is currently only available on Linux."
        );
        1
    }
    pub fn session() -> i32 {
        send_once(&[])
    }
}

/// Beobachtet die Einstellungsdatei und meldet jede Änderung.
fn watch_settings(tx: mpsc::Sender<Input>) {
    let Some(path) = janus_core::settings::path() else {
        return;
    };
    let stamp = move || std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    std::thread::Builder::new()
        .name("einstellungen".into())
        .spawn(move || {
            let mut last = stamp();
            loop {
                std::thread::sleep(std::time::Duration::from_millis(700));
                let now = stamp();
                if now != last {
                    last = now;
                    let s = janus_core::Settings::load();
                    if tx.send(Input::Settings(Box::new(s))).is_err() {
                        return;
                    }
                }
            }
        })
        .ok();
}

/// Frühere deutsche Namen der langen Optionen; sie gehen weiter.
const GERMAN_OPTIONS: &[(&str, &str)] = &[
    ("--protokoll", "--log"),
    ("--keine-tastatur", "--no-keyboard"),
    ("--nicht-abfangen", "--no-grab"),
    ("--keine-fenstererkennung", "--no-window-tracking"),
    ("--kein-alt-tab", "--no-alt-tab"),
    ("--keine-wine-bruecke", "--no-wine-bridge"),
    ("--keine-erweiterungen", "--no-extensions"),
    ("--klangthemen", "--sound-themes"),
    ("--klangtest", "--sound-test"),
    ("--abspielprogramm", "--player"),
    ("--klangthema", "--sound-theme"),
    ("--rollentoene", "--role-sounds"),
    ("--keine-klaenge", "--no-sounds"),
    ("--konsole", "--console"),
    ("--anmeldebildschirm", "--login-screen"),
    ("--solange", "--while-pid"),
    ("--uebungen", "--exercises"),
    ("--spracheingabe-status", "--voice-status"),
    ("--hilfe", "--help"),
];

/// Kurzoptionen: Buchstabe, lange Option, nimmt einen Wert?
const SHORT: &[(char, &str, bool)] = &[
    ('h', "--help", false),
    ('V', "--version", false),
    ('v', "--version", false),
    ('d', "--log", false), // Wert (Datei) ist freiwillig
    ('b', "--braille", true),
    ('s', "--sim", false),
    ('D', "--demo", false),
    ('B', "--backend", true),
    ('t', "--no-keyboard", false),
    ('n', "--no-grab", false),
    ('f', "--no-window-tracking", false),
    ('a', "--no-alt-tab", false),
    ('w', "--no-wine-bridge", false),
    ('E', "--no-extensions", false),
    ('k', "--sound-theme", true),
    ('r', "--role-sounds", true),
    ('q', "--no-sounds", false),
    ('K', "--sound-themes", false),
    ('c', "--console", false),
    ('g', "--login-screen", false),
    ('p', "--while-pid", true),
    ('u', "--exercises", false),
];

/// Übersetzt Kurzoptionen in die langen Namen, damit der Rest des Programms
/// nur eine Schreibweise kennt. `-dq` = `-d -q`; eine Option mit Wert darf
/// nur am Ende einer Gruppe stehen (`-qk standard`) oder den Wert direkt
/// tragen (`-b40`).
fn expand_short(args: Vec<String>) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for a in args {
        // Deutsche lange Optionen auf die englischen abbilden.
        let a = GERMAN_OPTIONS
            .iter()
            .find(|(de, _)| *de == a)
            .map_or(a, |(_, en)| en.to_string());
        let Some(letters) = a
            .strip_prefix('-')
            .filter(|l| !l.starts_with('-') && !l.is_empty())
        else {
            out.push(a);
            continue;
        };
        // Negative Zahlen sind Werte, keine Optionen.
        if letters.chars().all(|c| c.is_ascii_digit()) {
            out.push(a);
            continue;
        }
        let chars: Vec<char> = letters.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            let Some((_, long, takes_value)) = SHORT.iter().find(|(s, _, _)| *s == c) else {
                return Err(janus_core::trf!(
                    "Unbekannte Option -{c} (Hilfe mit -h)",
                    "Unknown option -{c} (help with -h)"
                ));
            };
            out.push(long.to_string());
            let rest: String = chars[i + 1..].iter().collect();
            if *takes_value && !rest.is_empty() {
                out.push(rest); // -b40, -kmein-thema
                break;
            }
            i += 1;
        }
    }
    Ok(out)
}

fn usage() {
    let lang = janus_core::Settings::load().general.language.resolve();
    janus_core::i18n::set_language(lang);
    if janus_core::i18n::language() == janus_core::i18n::Lang::En {
        println!(
            "Usage: janus [options]

Without options Janus sets itself up: on Linux it reads programs through
AT-SPI, uses the global keyboard (Janus key = Caps Lock or Insert), plays the
sound theme \"standard\" and notices by itself when a Windows program in Wine
is in front. Settings: Janus+J or ~/.config/janus/settings.ini.

Options, if you want something different (short or long):
  -d, --log [FILE]          log everything for troubleshooting
                            (default ~/janus-log.txt)
  -b, --braille N           simulated braille display with N cells (0 = off)
  -s, --sim                 interactive simulation (Wine, GTK, Firefox app)
  -D, --demo                plays a fixed sequence in the simulation
  -B, --backend NAME        atspi (Linux desktop), console (Linux text
                            console without a desktop), uia (Windows) or sim
  -t, --no-keyboard         do not use the global keyboard
  -n, --no-grab             only listen to the keyboard, do not grab it
  -f, --no-window-tracking  do not watch the active window (Wine)
  -a, --no-alt-tab          leave Alt+Tab to the desktop
  -w, --no-wine-bridge      do not read Windows programs in Wine
  -E, --no-extensions       start without extensions (if one causes trouble)
  -k, --sound-theme NAME    sound theme (name or folder)
  -r, --role-sounds MODE    replace | additional | off
  -q, --no-sounds           without sounds
  -K, --sound-themes        list the sound themes found
      --sound-test          play a sound with every player (aplay, pw-play, paplay)
      --player NAME         player for sounds: automatic | aplay | pw-play | paplay
  -c, --console             speech only on the console, no Speech Dispatcher
  -g, --login-screen        run on the login screen (without Wine)
  -p, --while-pid PID       quit as soon as this process ends
  -u, --exercises           start the exercises (introduction); if Janus is
                            already running, they start there
      --voice-status        show what voice input finds (Vosk, Whisper,
                            models, recording program)
  -x, --send COMMAND        send a command to the running Janus (also over
                            SSH) and show what Janus says, e.g.
                            janus --send title, janus --send say Hello
  -U, --update              update Janus: newer version from the Downloads
                            folder or from GitHub (--check only looks)
  -R, --remote              remote control session: one command per line,
                            real keys with #, everything Janus says appears
                            in the terminal (janus --send help lists them)
  -V, --version             show the version
  -h, --help                this help

Short options without a value can be combined: janus -dq
Values can be attached directly: janus -b40
The earlier German long options (--protokoll, --console …) still work."
        );
        return;
    }
    println!(
        "Aufruf: janus [Optionen]

Ohne Optionen richtet sich Janus selbst ein: Unter Linux liest es die
Programme über AT-SPI, nutzt die globale Tastatur (Janus-Taste =
Feststelltaste oder Einfügen), spielt das Klangthema \"standard\" und erkennt
von selbst, wenn ein Windows-Programm unter Wine vorne ist.
Einstellungen: Janus+J oder ~/.config/janus/settings.ini.

Optionen, falls man etwas anders haben will (kurz oder lang):
  -d, --log [DATEI]         alles mitschreiben zur Fehlersuche
                            (Standard ~/janus-log.txt)
  -b, --braille N           simulierte Braillezeile mit N Zellen (0 = aus)
  -s, --sim                 interaktive Simulation (Wine-, GTK-, Firefox-Anwendung)
  -D, --demo                spielt einen festen Ablauf in der Simulation ab
  -B, --backend NAME        atspi (Linux-Desktop), console (Linux-Textkonsole
                            ohne Desktop, auch konsole), uia (Windows)
                            oder sim
  -t, --no-keyboard         globale Tastatur nicht verwenden
  -n, --no-grab             Tastatur nur mitlesen, nicht abfangen
  -f, --no-window-tracking  aktives Fenster (Wine) nicht beobachten
  -a, --no-alt-tab          Alt+Tab dem Desktop überlassen
  -w, --no-wine-bridge      Windows-Programme in Wine nicht auslesen
  -E, --no-extensions       ohne Erweiterungen starten (wenn eine stört)
  -k, --sound-theme NAME    Klangthema (Name oder Ordner)
  -r, --role-sounds MODUS   ersetzen | zusaetzlich | aus
  -q, --no-sounds           ohne Töne
  -K, --sound-themes        gefundene Klangthemen auflisten
      --sound-test          mit jedem Abspielprogramm einen Ton spielen (--klangtest)
      --player NAME         Abspielprogramm: automatisch | aplay | pw-play | paplay
  -c, --console             Sprache nur auf der Konsole, kein Speech Dispatcher
  -g, --login-screen        Betrieb im Anmeldebildschirm (ohne Wine)
  -p, --while-pid PID       beenden, sobald dieser Prozess endet
  -u, --exercises           Übungen (Einführung) starten; läuft Janus schon,
                            startet es sie dort
      --voice-status        zeigen, was die Spracheingabe findet (Vosk,
                            Whisper, Modelle, Aufnahmeprogramm)
  -x, --send BEFEHL         Befehl an das laufende Janus schicken (auch über
                            SSH) und zeigen, was Janus sagt, z. B.
                            janus --send titel, janus --send sag Hallo
  -U, --update              Janus aktualisieren: neuere Version aus dem
                            Ordner Downloads oder von GitHub (--check schaut nur)
  -R, --remote              Fernsteuerung: ein Befehl pro Zeile, echte
                            Tasten mit #, alles Gesprochene steht im Terminal
                            (janus --send hilfe zeigt die Befehle)
  -V, --version             Version anzeigen
  -h, --help                diese Hilfe

Kurzoptionen ohne Wert lassen sich zusammenfassen: janus -dq
Werte direkt anhängen geht auch: janus -b40
Die früheren deutschen langen Optionen (--protokoll, --console …) gehen weiter."
    );
}

fn main() {
    // Fernsteuerung zuerst: was nach --send kommt, ist ein Befehl, keine Option.
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let remote_lang = || {
        let s = janus_core::Settings::load();
        janus_core::i18n::set_language(s.general.language.resolve());
    };
    if let Some(i) = raw
        .iter()
        .position(|a| matches!(a.as_str(), "--send" | "--senden" | "-x"))
    {
        remote_lang();
        std::process::exit(control::send_once(&raw[i + 1..]));
    }
    #[cfg(unix)]
    if raw
        .iter()
        .any(|a| matches!(a.as_str(), "--update" | "--aktualisieren" | "-U"))
    {
        remote_lang();
        std::process::exit(update::run(&raw));
    }
    if raw
        .iter()
        .any(|a| matches!(a.as_str(), "--remote" | "--fernsteuerung" | "-R"))
    {
        remote_lang();
        std::process::exit(control::session());
    }
    let args = match expand_short(raw) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    if args.iter().any(|a| a == "--help") {
        usage();
        return;
    }
    if args.iter().any(|a| a == "--version") {
        println!("janus {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    #[cfg(unix)]
    if args.iter().any(|a| a == "--voice-status") {
        let s = janus_core::Settings::load();
        janus_core::i18n::set_language(s.general.language.resolve());
        let lang = janus_core::voice::recognition_language(&s.voice);
        println!("{}", voice::status(&s.voice, &lang));
        return;
    }
    if args.iter().any(|a| a == "--sound-themes") {
        list_sound_themes();
        return;
    }
    if args.iter().any(|a| a == "--sound-test") {
        let s = janus_core::Settings::load();
        janus_core::i18n::set_language(s.general.language.resolve());
        sound_test(&s);
        return;
    }
    let exercises = args.iter().any(|a| a == "--exercises");
    if exercises && control::ask_running("exercises") {
        janus_core::println_tr!(
            "Janus läuft schon; die Übungen starten dort.",
            "Janus is running; the exercises start there."
        );
        return;
    }
    let demo = args.iter().any(|a| a == "--demo");
    let console_only = args.iter().any(|a| a == "--console");
    let has = |name: &str| args.iter().any(|a| a == name);

    // Backend selbst wählen, wenn nichts angegeben ist.
    let backend_name = match arg_value(&args, "--backend") {
        Some(b) => b.to_string(),
        None if demo || has("--sim") => "sim".into(),
        None => auto_backend().into(),
    };
    let simulated = backend_name == "sim";
    // Die simulierte Braillezeile nur dort, wo man auf die Konsole schaut.
    let cells: usize = arg_value(&args, "--braille")
        .and_then(|n| n.parse().ok())
        .unwrap_or(if simulated || console_only { 40 } else { 0 });

    // Einstellungen aus ~/.config/janus/settings.ini (Janus+J).
    let settings = janus_core::Settings::load();
    janus_core::i18n::set_language(settings.general.language.resolve());
    let mut speech: Box<dyn SpeechOutput> = if console_only {
        Box::new(janus_speech::ConsoleSpeech)
    } else {
        janus_speech::best_available()
    };
    if let Err(e) = speech.configure(&settings.effective_speech()) {
        janus_core::eprintln_tr!("Sprachausgabe-Einstellungen: {e}", "Speech settings: {e}");
    }
    let braille = if settings.braille.enabled || cells > 0 {
        janus_braille::best_available(cells)
    } else {
        None
    };
    janus_core::eprintln_tr!(
        "Janus {} – Sprache: {}, Braille: {}",
        "Janus {} – speech: {}, braille: {}",
        env!("CARGO_PKG_VERSION"),
        speech.name(),
        braille
            .as_ref()
            .map_or(janus_core::i18n::tr("keine", "none"), |b| b.name())
    );

    let (tx, rx) = mpsc::channel::<Input>();
    let mut state = State::new();
    reduce(&mut state, Input::Settings(Box::new(settings.clone())));
    let sounds = load_sounds(&args, &settings, &mut state);
    let mut out = Outputs {
        speech,
        braille,
        keys: None,
        sounds,
        print_sounds: console_only,
        switcher: None,
        tx: None,
        quit: false,
        #[cfg(unix)]
        frame: None,
        frame_failed: false,
        large_print: None,
        exercise: None,
        #[cfg(unix)]
        voice: None,
        voice_tx: Some(tx.clone()),
        extensions: None,
    };
    // Neuere Version da? Nach ein paar Sekunden still nachsehen und ansagen.
    #[cfg(unix)]
    if !has("--login-screen") && !simulated && settings.update.check_on_start {
        let tx = tx.clone();
        let repo = settings.update.repository.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(8));
            if let Some(c) = update::check_quietly(&repo) {
                let _ = tx.send(Input::Event(janus_core::Event::Announcement {
                    text: update::start_message(&c),
                    important: false,
                }));
            }
        });
    }
    // Erweiterungen (nicht am Anmeldebildschirm, nicht mit -E).
    if !has("--login-screen") && !has("--no-extensions") {
        let mut host = extensions::Host::new(tx.clone());
        host.start_all();
        out.extensions = Some(host);
    }
    if let Some(s) = &out.sounds {
        let _ = s.play("start");
        if s.backends.is_empty() {
            let _ = tx.send(Input::Event(janus_core::Event::Announcement {
                text: tr(
                    "Töne sind stumm: kein Abspielprogramm installiert. Abhilfe: sudo apt install alsa-utils",
                    "Sounds are silent: no player installed. Fix: sudo apt install alsa-utils",
                )
                .into(),
                important: false,
            }));
        }
    }

    if let Some(b) = &mut out.braille {
        let _ = tx.send(Input::BrailleDisplayReady { cells: b.cells() });
        if let Err(e) = b.start_keys(tx.clone()) {
            janus_core::eprintln_tr!(
                "Braille-Tasten nicht verfügbar: {e}",
                "Braille keys not available: {e}"
            );
        }
    }

    if demo && !simulated {
        janus_core::eprintln_tr!(
            "--demo gibt es nur mit der Simulation.",
            "--demo only exists with the simulation."
        );
        std::process::exit(2);
    }
    let sim = sim::SimBackend::new();
    let mut backend: Box<dyn AccessibilityBackend> = match backend_name.as_str() {
        "sim" => Box::new(sim.clone()),
        "atspi" => Box::new(janus_linux::AtspiBackend::new()),
        #[cfg(target_os = "linux")]
        "console" | "konsole" => Box::new(janus_linux::ConsoleBackend::new()),
        "uia" => Box::new(janus_windows::UiaBackend),
        other => {
            janus_core::eprintln_tr!("Unbekanntes Backend: {other}", "Unknown backend: {other}");
            std::process::exit(2);
        }
    };
    let greeter = has("--login-screen");
    // Im Anmeldebildschirm kommt der Accessibility-Bus oft erst ein paar
    // Sekunden nach Janus; dann geduldig warten.
    let mut started = backend.start(tx.clone());
    if greeter {
        for _ in 0..20 {
            if started.is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
            started = backend.start(tx.clone());
        }
    }
    if let Err(e) = started {
        janus_core::eprintln_tr!(
            "Backend {} konnte nicht starten: {e}",
            "Backend {} could not start: {e}",
            backend.name()
        );
        if !simulated {
            janus_core::eprintln_tr!(
                "Zum Ausprobieren ohne Desktop: janus --sim oder janus --demo",
                "To try it without a desktop: janus --sim or janus --demo"
            );
            if backend_name == "atspi" {
                janus_core::eprintln_tr!(
                    "Auf der Textkonsole (ohne Desktop): janus --backend console",
                    "On the text console (no desktop): janus --backend console"
                );
            }
        }
        std::process::exit(1);
    }

    // Wine-Brücke: Windows-Programme in Wine lesbar machen.
    // --solange PID: mit diesem Prozess beenden (Anmeldebildschirm: mit dem
    // Greeter, damit Janus nach der Anmeldung nicht die Tastatur festhält).
    if let Some(pid) = arg_value(&args, "--while-pid").and_then(|p| p.parse::<u32>().ok()) {
        let tx = tx.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_millis(500));
            if !std::path::Path::new(&format!("/proc/{pid}")).exists() {
                let _ = tx.send(Input::Quit);
                return;
            }
        });
    }
    if greeter {
        let _ = tx.send(Input::Event(janus_core::Event::Announcement {
            text: janus_core::i18n::tr("Janus im Anmeldebildschirm", "Janus on the login screen")
                .into(),
            important: false,
        }));
    }

    // Textkonsole: kein Desktop, also keine Wine-Brücke, keine Fenster.
    let text_console = matches!(backend_name.as_str(), "console" | "konsole");
    let wine = if simulated
        || greeter
        || text_console
        || has("--no-wine-bridge")
        || !settings.general.wine_bridge
    {
        None
    } else {
        start_wine_bridge(&tx)
    };
    if let Some(w) = &wine {
        backend = Box::new(WithWine {
            primary: backend,
            wine: w.clone(),
        });
    }

    if demo {
        drop(tx);
        out.keys = Some(Box::new(sim::SimKeySink::new(sim.clone())));
        run_demo(&mut state, &mut out, backend.as_mut(), &rx, &sim);
        return;
    }

    if simulated {
        out.keys = Some(Box::new(sim::SimKeySink::new(sim.clone())));
        println!("{}", keys::help());
    } else {
        // Echter Betrieb: globale Tastatur und Fenstererkennung von selbst.
        if !has("--no-keyboard") {
            start_global_keyboard(&args, &tx, &mut out);
        }
        if !greeter && !text_console && !has("--no-window-tracking") {
            start_window_watcher(&tx, wine.as_ref());
        }
        // Eigenes Alt+Tab, wenn Janus die Tastatur abfängt und die Sitzung
        // eine Fensterliste liefert.
        if out.keys.is_some() && !text_console && !has("--no-alt-tab") {
            match janus_linux::window_switcher() {
                Ok(sw) => {
                    eprintln!("Alt+Tab: Janus ({})", sw.name());
                    let _ = tx.send(Input::Event(janus_core::Event::SwitcherReady {
                        name: sw.name().to_string(),
                    }));
                    out.switcher = Some(sw);
                    out.tx = Some(tx.clone());
                }
                Err(e) => janus_core::eprintln_tr!(
                    "Alt+Tab: Umschalter des Desktops ({e})",
                    "Alt+Tab: switcher of the desktop ({e})"
                ),
            }
        }
        if text_console {
            janus_core::eprintln_tr!(
                "Janus läuft auf der Textkonsole. Beenden: Janus+Q. Fernsteuerung: janus --remote.",
                "Janus is running on the text console. Quit: Janus+Q. Remote control: janus --remote."
            );
        } else {
            janus_core::eprintln_tr!(
                "Janus läuft. Beenden: Janus+Q oder Strg+C. Befehle im Terminal: h für Hilfe.",
                "Janus is running. Quit: Janus+Q or Ctrl+C. Commands in the terminal: h for help."
            );
        }
    }

    // Befehle aus dem Terminal gehen zusätzlich – nicht auf der Textkonsole
    // (dort tippt man in die Shell) und nicht, wenn Janus im Hintergrund
    // läuft (sonst hielte das System Janus beim Lesen an).
    if !text_console && stdin_in_foreground() {
        let mut keyboard = keys::ConsoleKeys::new(simulated.then_some(sim));
        if let Err(e) = keyboard.start(tx.clone()) {
            janus_core::eprintln_tr!(
                "Tastatur {} konnte nicht starten: {e}",
                "Keyboard {} could not start: {e}",
                keyboard.name()
            );
        }
    }
    // Fernsteuerung (janus --send, janus --remote) geht auch in der Simulation.
    control::serve(tx.clone());
    if !simulated {
        watch_settings(tx.clone());
        if exercises {
            // Kurz warten, bis Sprachausgabe und Fokus da sind.
            let tx = tx.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(1500));
                let _ = tx.send(Input::Command(janus_core::Command::Tutorial));
            });
        }
    }
    drop(tx);
    let mut log = Protokoll::open(&args);
    while let Ok(input) = rx.recv() {
        if input == Input::Quit {
            break;
        }
        if let Input::Settings(s) = &input {
            let before = janus_core::i18n::language();
            janus_core::i18n::set_language(s.general.language.resolve());
            if before != janus_core::i18n::language() {
                if let Some(h) = &out.extensions {
                    h.language_changed();
                }
            }
            if let Err(e) = out.speech.configure(&s.effective_speech()) {
                janus_core::eprintln_tr!(
                    "Sprachausgabe-Einstellungen: {e}",
                    "Speech settings: {e}"
                );
            }
        }
        log.input(&input);
        for fx in reduce(&mut state, input) {
            log.effect(&fx);
            out.run(fx, backend.as_mut());
        }
        if out.quit {
            break;
        }
    }
}

/// Protokoll zur Fehlersuche (`--protokoll [DATEI]` oder `JANUS_PROTOKOLL`):
/// alle Ereignisse der Programme und alles, was Janus daraufhin tut.
/// Tastendrücke werden bewusst nicht mitgeschrieben.
struct Protokoll {
    file: Option<std::fs::File>,
    start: std::time::Instant,
}

impl Protokoll {
    fn open(args: &[String]) -> Protokoll {
        let path = match args.iter().position(|a| a == "--log") {
            Some(i) => Some(
                args.get(i + 1)
                    .filter(|p| !p.starts_with("--"))
                    .cloned()
                    .unwrap_or_else(|| {
                        let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
                        format!("{home}/janus-log.txt")
                    }),
            ),
            None => std::env::var("JANUS_PROTOKOLL").ok(),
        };
        let file = path.and_then(|p| match std::fs::File::create(&p) {
            Ok(f) => {
                janus_core::eprintln_tr!("Protokoll wird geschrieben nach {p} (Tastendrücke werden nicht mitgeschrieben).", "Log is written to {p} (key presses are not logged).");
                Some(f)
            }
            Err(e) => {
                janus_core::eprintln_tr!("Protokoll {p} konnte nicht angelegt werden: {e}", "Log {p} could not be created: {e}");
                None
            }
        });
        Protokoll {
            file,
            start: std::time::Instant::now(),
        }
    }

    fn write(&mut self, kind: &str, text: String) {
        use std::io::Write;
        if let Some(f) = &mut self.file {
            let mut t: String = text.chars().take(600).collect();
            if t.len() < text.len() {
                t.push('…');
            }
            let _ = writeln!(f, "{:>8.3} {kind} {t}", self.start.elapsed().as_secs_f32());
        }
    }

    fn input(&mut self, input: &Input) {
        // Tasten und Getipptes (Braille-Tastatur) nie; Gehörtes zeigt Debug
        // nur als Länge.
        if self.file.is_none() || matches!(input, Input::Key(_) | Input::BrailleText(_)) {
            return;
        }
        self.write("<-", format!("{input:?}"));
    }

    fn effect(&mut self, fx: &Effect) {
        if self.file.is_none()
            || matches!(
                fx,
                Effect::ForwardKey { .. } | Effect::Platform(janus_core::Action::TypeText(_))
            )
        {
            return;
        }
        self.write("->", format!("{fx:?}"));
    }
}

/// Welches Backend passt zu diesem System?
fn auto_backend() -> &'static str {
    if cfg!(target_os = "linux") {
        if text_console() {
            "console"
        } else {
            "atspi"
        }
    } else if cfg!(windows) {
        if let Some(v) = janus_windows::wine_version() {
            janus_core::eprintln_tr!(
                "Janus läuft unter Wine {v}.",
                "Janus is running under Wine {v}."
            );
            janus_core::eprintln_tr!(
                "Tipp: Starte Janus besser unter Linux. Es erkennt Wine-Programme dort von selbst.",
                "Tip: better start Janus under Linux. There it recognizes Wine programs by itself."
            );
        }
        "uia"
    } else {
        "sim"
    }
}

/// Darf Janus von der Standardeingabe lesen? Nicht, wenn sie ein Terminal
/// ist, in dessen Vordergrund gerade ein anderer Prozess steht
/// (`janus &`): Lesen würde Janus mit SIGTTIN anhalten.
fn stdin_in_foreground() -> bool {
    #[cfg(unix)]
    {
        extern "C" {
            fn isatty(fd: i32) -> i32;
            fn tcgetpgrp(fd: i32) -> i32;
            fn getpgrp() -> i32;
        }
        // SAFETY: einfache Abfragen ohne Zeiger.
        unsafe { isatty(0) == 0 || tcgetpgrp(0) == getpgrp() }
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Läuft Janus ohne grafische Sitzung auf einer Textkonsole (Strg+Alt+F3,
/// Anmeldung ohne Desktop)? Dann liest es die Konsole statt AT-SPI.
fn text_console() -> bool {
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    let graphical = !env("DISPLAY").is_empty()
        || !env("WAYLAND_DISPLAY").is_empty()
        || matches!(env("XDG_SESSION_TYPE").as_str(), "x11" | "wayland" | "mir");
    if graphical {
        return false;
    }
    #[cfg(target_os = "linux")]
    {
        janus_linux::ConsoleBackend::available().is_ok()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Leitet Aktionen für Objekte aus der Wine-Brücke an die Brücke, alles
/// andere an das eigentliche Backend (AT-SPI).
struct WithWine {
    primary: Box<dyn AccessibilityBackend>,
    wine: WineServer,
}

impl AccessibilityBackend for WithWine {
    fn name(&self) -> &str {
        self.primary.name()
    }
    fn start(&mut self, tx: mpsc::Sender<Input>) -> Result<(), janus_core::platform::BoxError> {
        self.primary.start(tx)
    }
    fn perform(
        &mut self,
        action: &janus_core::Action,
    ) -> Result<(), janus_core::platform::BoxError> {
        let id = match action {
            janus_core::Action::Activate(id)
            | janus_core::Action::Focus(id)
            | janus_core::Action::LoadSubtree(id)
            | janus_core::Action::ReloadSubtree(id)
            | janus_core::Action::LoadChildren(id)
            | janus_core::Action::GetExtents(id)
            | janus_core::Action::SetCaret(id, _) => id,
            // Eingabe geht über X11 an das Fenster vorne, auch an Wine.
            janus_core::Action::TypeText(_) => return self.primary.perform(action),
        };
        if janus_core::bridge::is_wine_id(id) {
            wine_perform(&self.wine, action)
        } else {
            self.primary.perform(action)
        }
    }
}

#[cfg(unix)]
type WineServer = std::sync::Arc<janus_linux::wine_bridge::BridgeServer>;
#[cfg(not(unix))]
type WineServer = ();

#[cfg(unix)]
fn wine_perform(
    w: &WineServer,
    action: &janus_core::Action,
) -> Result<(), janus_core::platform::BoxError> {
    w.perform(action)
}
#[cfg(not(unix))]
fn wine_perform(
    _w: &WineServer,
    _action: &janus_core::Action,
) -> Result<(), janus_core::platform::BoxError> {
    Ok(())
}

#[cfg(unix)]
fn start_wine_bridge(tx: &mpsc::Sender<Input>) -> Option<WineServer> {
    match janus_linux::wine_bridge::BridgeServer::start(tx.clone()) {
        Ok(s) => {
            match janus_linux::wine_bridge::find_bridge_exe() {
                Some(p) => janus_core::eprintln_tr!("Wine-Brücke bereit ({}).", "Wine bridge ready ({}).", p.display()),
                None => janus_core::eprintln_tr!(
                    "Wine-Brücke bereit, aber janus-wine-bridge.exe fehlt noch (scripts/install.sh baut sie).",
                    "Wine bridge ready, but janus-wine-bridge.exe is still missing (scripts/install.sh builds it)."
                ),
            }
            Some(s)
        }
        Err(e) => {
            janus_core::eprintln_tr!(
                "Wine-Brücke nicht verfügbar: {e}",
                "Wine bridge not available: {e}"
            );
            None
        }
    }
}
#[cfg(not(unix))]
fn start_wine_bridge(_tx: &mpsc::Sender<Input>) -> Option<WineServer> {
    None
}

/// Ein Windows-Programm ist vorne, aber die Wine-Brücke fehlt (z. B. nach
/// der .deb-Installation): ansagen und fragen, ob sie installiert werden
/// soll. "Jetzt installieren" öffnet ein Terminal mit install-wine-bridge.sh
/// – niemand muss das Skript suchen.
#[cfg(unix)]
fn offer_bridge_install(tx: &mpsc::Sender<Input>) {
    if !janus_core::Settings::load().wine.offer_install {
        return;
    }
    let _ = tx.send(Input::Event(janus_core::Event::Announcement {
        text: janus_core::i18n::tr(
            "Windows-Programm erkannt. Die Wine-Brücke fehlt noch, darum kann Janus es nicht vorlesen. Gleich kommt die Frage, ob sie installiert werden soll.",
            "Windows program detected. The Wine bridge is still missing, so Janus cannot read it. A question follows whether it should be installed.",
        )
        .into(),
        important: true,
    }));
    // Erst ausreden lassen, dann den Dialog öffnen (er bekommt den Fokus).
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(4));
        let exe = helper_exe("janus-settings");
        if let Err(e) = std::process::Command::new(&exe)
            .arg("--offer-bridge")
            .stdin(std::process::Stdio::null())
            .spawn()
        {
            eprintln!("{}: {e}", exe.display());
        }
    });
}

#[cfg(unix)]
fn start_window_watcher(tx: &mpsc::Sender<Input>, wine: Option<&WineServer>) {
    // Kommt ein Wine-Programm nach vorne, die Brücke in seiner Wine-Umgebung starten.
    let on_wine: Option<Box<dyn FnMut(u32) + Send>> = wine.map(|w| {
        let mut launcher = janus_linux::wine_bridge::BridgeLauncher::new(w.info.clone());
        let tx = tx.clone();
        Box::new(move |pid| {
            if launcher.ensure_for_pid(pid) {
                offer_bridge_install(&tx);
            }
        }) as Box<dyn FnMut(u32) + Send>
    });
    match janus_linux::x11::start_watcher(tx.clone(), on_wine) {
        Ok(()) => janus_core::eprintln_tr!(
            "Fenstererkennung aktiv: Wine-Programme werden erkannt.",
            "Window detection active: Wine programs are recognized."
        ),
        Err(e) => {
            let wayland = std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland");
            janus_core::eprintln_tr!(
                "Fenstererkennung nicht verfügbar ({e}){}",
                "Window detection not available ({e}){}",
                if wayland {
                    janus_core::i18n::tr(
                        "; unter Wayland nur für Programme über XWayland.",
                        "; under Wayland only for programs through XWayland.",
                    )
                } else {
                    "."
                }
            );
        }
    }
}

#[cfg(not(unix))]
fn start_window_watcher(_tx: &mpsc::Sender<Input>, _wine: Option<&WineServer>) {}

fn arg_value<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

/// Lädt das Klangthema und teilt dem Kern mit, welche Töne es gibt.
fn load_sounds(
    args: &[String],
    settings: &janus_core::Settings,
    state: &mut State,
) -> Option<janus_sound::Sounds> {
    if args.iter().any(|a| a == "--no-sounds") {
        return None;
    }
    let name = arg_value(args, "--sound-theme").unwrap_or(settings.sound.theme.as_str());
    if name.trim().is_empty() {
        return None; // in den Einstellungen abgeschaltet
    }
    let mut theme = match janus_sound::Theme::find(name) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{e}");
            return None;
        }
    };
    theme.roles = match arg_value(args, "--role-sounds") {
        Some("ersetzen") => janus_core::RoleSounds::Instead,
        Some("aus") => janus_core::RoleSounds::Off,
        Some(_) => janus_core::RoleSounds::Additional,
        None => settings.sound.roles,
    };
    state.sounds = theme.config();
    let player = arg_value(args, "--player").unwrap_or(settings.sound.player.as_str());
    let sounds =
        janus_sound::Sounds::with_player(theme, &janus_core::settings::parse_player(player));
    let order: Vec<&str> = sounds.backends.iter().map(|b| b.name()).collect();
    eprintln!(
        "{} {} ({} {}), {} {}",
        tr("Klangthema:", "Sound theme:"),
        sounds.theme.name,
        state.sounds.available.len(),
        tr("Töne", "sounds"),
        tr("abspielen mit:", "played with:"),
        if order.is_empty() {
            tr("keins", "none").to_string()
        } else {
            order.join(tr(", sonst ", ", else "))
        }
    );
    if sounds.backends.is_empty() {
        eprintln!(
            "{}",
            tr(
                "Kein Abspielprogramm gefunden (aplay, pw-play oder paplay). Töne bleiben stumm. Nachinstallieren: sudo apt install alsa-utils",
                "No player found (aplay, pw-play or paplay). Sounds stay silent. Install one: sudo apt install alsa-utils",
            )
        );
    }
    Some(sounds)
}

/// `janus --sound-test`: jedes Abspielprogramm spielt den Startton; zeigt,
/// was geht, und welches Janus nimmt.
fn sound_test(settings: &janus_core::Settings) {
    let theme = janus_sound::Theme::find(if settings.sound.theme.trim().is_empty() {
        "standard"
    } else {
        &settings.sound.theme
    });
    let theme = match theme {
        Ok(t) => t,
        Err(e) => {
            println!(
                "{} {e}",
                tr("Kein Klangthema gefunden:", "No sound theme found:")
            );
            return;
        }
    };
    let Some(file) = theme.files.get("start").cloned() else {
        println!(
            "{}",
            tr(
                "Im Klangthema fehlt der Startton.",
                "The sound theme lacks the start sound."
            )
        );
        return;
    };
    println!(
        "{} {}",
        tr("Klangthema:", "Sound theme:"),
        theme.dir.display()
    );
    println!(
        "{}",
        tr(
            "Jedes Abspielprogramm spielt jetzt den Startton. Hör hin:",
            "Each player now plays the start sound. Listen:",
        )
    );
    let mut working = Vec::new();
    for r in janus_sound::test_players(&file, theme.volume) {
        let name = r.backend.name().to_string();
        let line = if !r.installed {
            tr("nicht installiert", "not installed").to_string()
        } else if r.ok {
            working.push(name.clone());
            tr("abgespielt", "played").to_string()
        } else if r.message.is_empty() {
            tr("Fehler", "error").to_string()
        } else {
            format!("{}: {}", tr("Fehler", "error"), r.message)
        };
        println!("  {name}: {line}");
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
    let wanted = janus_core::settings::parse_player(&settings.sound.player);
    let sounds = janus_sound::Sounds::with_player(theme, &wanted);
    println!(
        "{} {}",
        tr("Eingestellt:", "Set:"),
        if wanted == "auto" {
            tr("automatisch", "automatic")
        } else {
            wanted.as_str()
        }
    );
    let first_working = sounds.backends.iter().find(|b| {
        working.iter().any(|w| w == b.name()) || matches!(b, janus_sound::Backend::Custom(_))
    });
    match first_working.or(sounds.backends.first()) {
        Some(b) => println!("{} {}", tr("Janus nimmt:", "Janus uses:"), b.name()),
        None => println!(
            "{}",
            tr(
                "Janus nimmt: keins – Töne bleiben stumm.",
                "Janus uses: none – sounds stay silent."
            )
        ),
    }
    if working.is_empty() {
        println!(
            "{}",
            tr(
                "Kein Programm konnte abspielen. Nachinstallieren: sudo apt install alsa-utils pulseaudio-utils pipewire-bin",
                "No program could play. Install: sudo apt install alsa-utils pulseaudio-utils pipewire-bin",
            )
        );
    } else {
        println!(
            "{}",
            tr(
                "Welches du nimmst, stellst du in den Einstellungen ein (Register Klang, Abspielprogramm).",
                "Choose which one in the settings (tab Sounds, Playback program).",
            )
        );
    }
}

fn list_sound_themes() {
    let themes = janus_sound::list_themes();
    if themes.is_empty() {
        janus_core::println_tr!(
            "Keine Klangthemen gefunden. Gesucht in:",
            "No sound themes found. Searched in:"
        );
        for d in janus_sound::search_dirs() {
            println!("  {}", d.display());
        }
        return;
    }
    for (dir_name, path) in themes {
        match janus_sound::Theme::load(&path) {
            Ok(t) => {
                let missing = t.missing();
                println!("{dir_name}: {} – {}", t.name, t.description);
                janus_core::println_tr!("  Ordner: {}", "  folder: {}", path.display());
                if missing.is_empty() {
                    janus_core::println_tr!("  vollständig", "  complete");
                } else {
                    janus_core::println_tr!("  fehlt: {}", "  missing: {}", missing.join(", "));
                }
            }
            Err(e) => janus_core::println_tr!(
                "{dir_name}: Fehler beim Laden: {e}",
                "{dir_name}: error loading: {e}"
            ),
        }
    }
}

#[cfg(target_os = "linux")]
fn start_global_keyboard(args: &[String], tx: &mpsc::Sender<Input>, out: &mut Outputs) {
    let grab = !args.iter().any(|a| a == "--no-grab");
    let mut kb = janus_linux::evdev::EvdevKeyboard::new(grab);
    match kb.start(tx.clone()) {
        Ok(()) => {
            if !kb.status.is_empty() {
                eprintln!("{}", kb.status);
            }
            if let Some(sink) = kb.key_sink() {
                out.keys = Some(sink);
                janus_core::eprintln_tr!("Globale Tastatur aktiv. Janus-Taste: Feststelltaste oder Einfügen. Beenden: Janus+Q.", "Global keyboard active. Janus key: Caps Lock or Insert. Quit: Janus+Q.");
            } else {
                janus_core::eprintln_tr!(
                    "Globale Tastatur liest mit (nicht abgefangen).",
                    "Global keyboard is listening (not grabbed)."
                );
            }
        }
        Err(e) => janus_core::eprintln_tr!(
            "Globale Tastatur nicht verfügbar: {e}",
            "Global keyboard not available: {e}"
        ),
    }
}

#[cfg(not(target_os = "linux"))]
fn start_global_keyboard(_args: &[String], _tx: &mpsc::Sender<Input>, _out: &mut Outputs) {
    janus_core::eprintln_tr!(
        "Die globale Tastatur gibt es bisher nur unter Linux.",
        "The global keyboard is only available on Linux so far."
    );
}

/// Fester Ablauf, um zu zeigen, was der Prototyp kann.
fn run_demo(
    state: &mut State,
    out: &mut Outputs,
    backend: &mut dyn AccessibilityBackend,
    rx: &mpsc::Receiver<Input>,
    sim: &sim::SimBackend,
) {
    use janus_core::Command::*;
    use sim::AppKey::*;

    enum Step {
        C(janus_core::Command),
        K(sim::AppKey),
        /// Echte Taste(n) wie von der Tastatur, z. B. "janus+space".
        T(&'static str),
    }
    use Step::*;

    let steps = [
        (
            None,
            janus_core::i18n::tr(
                "Start: Fokus im Wine-Dialog",
                "Start: focus in the Wine dialog",
            ),
        ),
        (Some(K(Tab)), "Tab"),
        (
            Some(K(Space)),
            janus_core::i18n::tr(
                "Leertaste schaltet das Kontrollfeld um",
                "Space toggles the check box",
            ),
        ),
        (
            Some(C(ReadTitle)),
            janus_core::i18n::tr("Fenstertitel lesen", "Read the window title"),
        ),
        (
            Some(C(NextObject)),
            janus_core::i18n::tr("Objektnavigation: nächstes", "Object navigation: next"),
        ),
        (
            Some(C(BrailleScrollForward)),
            janus_core::i18n::tr("Braille weiterblättern", "Scroll braille forward"),
        ),
        (
            Some(C(ParentObject)),
            janus_core::i18n::tr("Objektnavigation: Eltern", "Object navigation: parent"),
        ),
        (
            Some(K(AltTab)),
            janus_core::i18n::tr(
                "Alt+Tab zur Linux-Anwendung",
                "Alt+Tab to the Linux application",
            ),
        ),
        (Some(K(Tab)), "Tab"),
        (
            Some(K(Space)),
            janus_core::i18n::tr("Ordner aufklappen", "Expand the folder"),
        ),
        (
            Some(K(SwitchTo(0))),
            janus_core::i18n::tr("Zurück zur Wine-Anwendung", "Back to the Wine application"),
        ),
        (
            Some(K(Tab)),
            janus_core::i18n::tr("Tab auf Speichern", "Tab to Save"),
        ),
        (
            Some(C(Activate)),
            janus_core::i18n::tr(
                "Navigator aktivieren = Speichern klicken",
                "Activate navigator = click Save",
            ),
        ),
        (
            Some(K(SwitchTo(2))),
            janus_core::i18n::tr(
                "Zu Firefox: Seite wird geladen, Lesemodus",
                "To Firefox: page loads, browse mode",
            ),
        ),
        (
            Some(T("down")),
            janus_core::i18n::tr("Pfeil runter", "Down arrow"),
        ),
        (
            Some(T("k")),
            janus_core::i18n::tr("K: nächster Link", "K: next link"),
        ),
        (
            Some(T("k")),
            janus_core::i18n::tr("K: nächster Link", "K: next link"),
        ),
        (
            Some(T("enter")),
            janus_core::i18n::tr("Eingabe öffnet den Link", "Enter opens the link"),
        ),
        (
            Some(T("l")),
            janus_core::i18n::tr("L: nächste Liste", "L: next list"),
        ),
        (
            Some(T("down")),
            janus_core::i18n::tr("Pfeil runter", "Down arrow"),
        ),
        (
            Some(T("2")),
            janus_core::i18n::tr("2: nächste Überschrift Ebene 2", "2: next heading level 2"),
        ),
        (
            Some(T("shift+h")),
            janus_core::i18n::tr(
                "Umschalt+H: vorige Überschrift",
                "Shift+H: previous heading",
            ),
        ),
        (
            Some(T("e")),
            janus_core::i18n::tr("E: nächstes Eingabefeld", "E: next edit field"),
        ),
        (
            Some(T("enter")),
            janus_core::i18n::tr(
                "Eingabe: ins Feld, Fokusmodus",
                "Enter: into the field, focus mode",
            ),
        ),
        (
            Some(T("h")),
            janus_core::i18n::tr(
                "H geht jetzt an die Seite (Fokusmodus)",
                "H now goes to the page (focus mode)",
            ),
        ),
        (
            Some(T("esc")),
            janus_core::i18n::tr(
                "Escape: zurück in den Lesemodus",
                "Escape: back to browse mode",
            ),
        ),
        (
            Some(T("b")),
            janus_core::i18n::tr("B: nächster Schalter", "B: next button"),
        ),
        (
            Some(T("space")),
            janus_core::i18n::tr("Leertaste klickt", "Space clicks"),
        ),
        (
            Some(T("janus+space")),
            janus_core::i18n::tr(
                "Janus+Leertaste: Fokusmodus von Hand",
                "Janus+Space: focus mode by hand",
            ),
        ),
    ];

    for (step, label) in steps {
        println!("\n── {label}");
        match step {
            Some(C(c)) => {
                for fx in reduce(state, c.into()) {
                    out.run(fx, backend);
                }
            }
            Some(K(k)) => sim.app_key(k),
            Some(T(spec)) => {
                for (code, value) in keys::parse_combo(spec).expect("gültige Taste") {
                    let ev = KeyEvent {
                        code,
                        value,
                        time_ms: 0,
                    };
                    for fx in reduce(state, Input::Key(ev)) {
                        out.run(fx, backend);
                    }
                }
            }
            None => {}
        }
        // Alles abarbeiten, was das Backend inzwischen geschickt hat.
        while let Ok(input) = rx.try_recv() {
            for fx in reduce(state, input) {
                out.run(fx, backend);
            }
        }
        // Aktionen können neue Ereignisse auslösen.
        while let Ok(input) = rx.try_recv() {
            for fx in reduce(state, input) {
                out.run(fx, backend);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::keys::{parse, Key};
    use super::{expand_short, SHORT};
    use janus_core::Command;

    #[test]
    fn parse_keys() {
        assert_eq!(parse(" F "), Key::Janus(Command::ReadFocus));
        assert_eq!(parse("tab"), Key::App(super::sim::AppKey::Tab));
        assert_eq!(parse("xyz"), Key::Unknown);
    }

    #[test]
    fn short_options() {
        let v = |a: &[&str]| expand_short(a.iter().map(|s| s.to_string()).collect());
        assert_eq!(v(&["-d"]).unwrap(), vec!["--log"]);
        assert_eq!(v(&["-d", "log.txt"]).unwrap(), vec!["--log", "log.txt"]);
        assert_eq!(v(&["-dq"]).unwrap(), vec!["--log", "--no-sounds"]);
        assert_eq!(v(&["-b40"]).unwrap(), vec!["--braille", "40"]);
        assert_eq!(
            v(&["-qb", "20"]).unwrap(),
            vec!["--no-sounds", "--braille", "20"]
        );
        assert_eq!(v(&["--sim", "-a"]).unwrap(), vec!["--sim", "--no-alt-tab"]);
        assert_eq!(v(&["-r", "aus"]).unwrap(), vec!["--role-sounds", "aus"]);
        assert!(v(&["-x"]).is_err());
        // Jeder Buchstabe nur einmal vergeben (außer v/V für die Version).
        let mut seen = std::collections::HashSet::new();
        for (c, _, _) in SHORT {
            assert!(seen.insert(*c), "-{c} doppelt");
        }
    }

    #[cfg(unix)]
    #[test]
    fn control_starts_exercises_in_the_running_janus() {
        use janus_core::{Command, Input};
        let dir = std::env::temp_dir().join(format!("janus-steuerung-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("XDG_RUNTIME_DIR", &dir);
        let (tx, rx) = std::sync::mpsc::channel();
        super::control::serve(tx);
        let ctl = dir.join("janus");
        // PID liegt da, Ordner nur für den eigenen Benutzer.
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&ctl).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            std::fs::read_to_string(ctl.join("janus.pid")).unwrap(),
            std::process::id().to_string()
        );
        // Unbekannte Befehle werden verworfen, "uebungen" startet die Übungen.
        std::fs::write(ctl.join("command"), "rm -rf /").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(700));
        assert!(rx.try_recv().is_err());
        std::fs::write(ctl.join("command"), "exercises\n").unwrap();
        let got = rx.recv_timeout(std::time::Duration::from_secs(3)).unwrap();
        assert_eq!(got, Input::Command(Command::Tutorial));
        // Der eigene Prozess heißt nicht "janus": kein laufender Janus.
        assert!(!super::control::ask_running("exercises"));

        // Fernsteuerung: mehrere Befehle kommen in ihrer Reihenfolge an.
        super::control::send_line("titel").unwrap();
        super::control::send_line("sag Hallo Welt").unwrap();
        super::control::send_line("#tab").unwrap();
        let mut got = Vec::new();
        while got.len() < 4 {
            got.push(rx.recv_timeout(std::time::Duration::from_secs(3)).unwrap());
        }
        assert_eq!(got[0], Input::Command(Command::ReadTitle));
        assert_eq!(
            got[1],
            Input::Event(janus_core::Event::Announcement {
                text: "Hallo Welt".into(),
                important: false
            })
        );
        assert!(
            matches!(got[2], Input::Key(k) if k.code == janus_core::keys::code::TAB && k.value == 1)
        );
        assert!(
            matches!(got[3], Input::Key(k) if k.code == janus_core::keys::code::TAB && k.value == 0)
        );
        // Befehlsdateien sind danach weg, mit Rechten 0600 angelegt worden.
        let left: Vec<_> = std::fs::read_dir(&ctl)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains("cmd-"))
            .collect();
        assert!(left.is_empty());

        // Gesprochenes geht nur an lebende Fernsteuerungen.
        let mine = ctl.join(format!("spoken-{}", std::process::id()));
        let dead = ctl.join("spoken-999999999");
        std::fs::write(&mine, "").unwrap();
        std::fs::write(&dead, "").unwrap();
        super::control::mirror("Fenster\nTitel");
        assert_eq!(std::fs::read_to_string(&mine).unwrap(), "Fenster Titel\n");
        assert!(!dead.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn send_arguments() {
        use super::control::lines_from_args;
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(lines_from_args(&a(&["titel"])), a(&["titel"]));
        assert_eq!(lines_from_args(&a(&["read", "all"])), a(&["read all"]));
        assert_eq!(
            lines_from_args(&a(&["titel;", "uhrzeit"])),
            a(&["titel", "uhrzeit"])
        );
        assert_eq!(
            lines_from_args(&a(&["title", "time"])),
            a(&["title", "time"])
        );
        assert_eq!(
            lines_from_args(&a(&["sag", "Hallo;", "Welt"])),
            a(&["sag Hallo; Welt"])
        );
    }

    #[test]
    fn german_long_options_still_work() {
        let v = |a: &[&str]| expand_short(a.iter().map(|s| s.to_string()).collect()).unwrap();
        assert_eq!(
            v(&["--konsole", "--keine-tastatur", "--klangthema", "leise"]),
            vec!["--console", "--no-keyboard", "--sound-theme", "leise"]
        );
        assert_eq!(v(&["--uebungen"]), vec!["--exercises"]);
        assert_eq!(
            v(&["--anmeldebildschirm", "--solange", "42"]),
            vec!["--login-screen", "--while-pid", "42"]
        );
        assert_eq!(v(&["-u", "-c"]), vec!["--exercises", "--console"]);
    }
}

/// Ortszeit für Janus+F12 (ohne fremde Pakete: die C-Bibliothek bzw. Windows).
mod clock {
    use janus_core::voice::LocalTime;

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
        // SAFETY: Tm ist wie in glibc aufgebaut; localtime_r füllt es.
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
            }
        }
    }

    #[cfg(windows)]
    pub fn now() -> LocalTime {
        #[repr(C)]
        struct SystemTime {
            year: u16,
            month: u16,
            weekday: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            ms: u16,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetLocalTime(t: *mut SystemTime);
        }
        // SAFETY: GetLocalTime füllt die Struktur.
        let t = unsafe {
            let mut t: SystemTime = std::mem::zeroed();
            GetLocalTime(&mut t);
            t
        };
        LocalTime {
            year: t.year as i32,
            month: t.month as u32,
            day: t.day as u32,
            weekday: t.weekday as u32,
            hour: t.hour as u32,
            minute: t.minute as u32,
        }
    }
}

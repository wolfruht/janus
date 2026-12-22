//! Minimaler Client für Speech Dispatcher (SSIP-Protokoll).
//!
//! SSIP ist ein einfaches Textprotokoll: Befehlszeilen enden mit `\r\n`,
//! Antworten beginnen mit einem dreistelligen Code. `NNN-...` bedeutet
//! "es kommt noch eine Zeile", `NNN ...` ist die letzte Zeile.
//! Codes 2xx sind Erfolg, 3xx/4xx/5xx Fehler.

use janus_core::platform::{BoxError, SpeechOutput};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

pub struct SsipSpeech {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

/// Ermittelt den Socket wie libspeechd: `SPEECHD_ADDRESS` oder
/// `$XDG_RUNTIME_DIR/speech-dispatcher/speechd.sock`.
pub fn default_socket_path() -> Option<PathBuf> {
    if let Ok(addr) = std::env::var("SPEECHD_ADDRESS") {
        if let Some(p) = addr.strip_prefix("unix_socket:") {
            return Some(PathBuf::from(p));
        }
    }
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;
    Some(PathBuf::from(runtime).join("speech-dispatcher/speechd.sock"))
}

impl SsipSpeech {
    /// Verbindet mit Speech Dispatcher; läuft er noch nicht (z. B. im
    /// Anmeldebildschirm), wird er mit `speech-dispatcher --spawn` gestartet.
    pub fn connect_default() -> Result<Self, BoxError> {
        let path = default_socket_path().ok_or(janus_core::i18n::tr(
            "XDG_RUNTIME_DIR ist nicht gesetzt",
            "XDG_RUNTIME_DIR is not set",
        ))?;
        match Self::connect(&path) {
            Ok(s) => Ok(s),
            Err(first) => {
                let spawned = std::process::Command::new("speech-dispatcher")
                    .arg("--spawn")
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .is_ok();
                if !spawned {
                    return Err(first);
                }
                for _ in 0..25 {
                    std::thread::sleep(Duration::from_millis(200));
                    if let Ok(s) = Self::connect(&path) {
                        return Ok(s);
                    }
                }
                Err(first)
            }
        }
    }

    pub fn connect(path: &std::path::Path) -> Result<Self, BoxError> {
        let stream = UnixStream::connect(path)?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        let writer = stream.try_clone()?;
        let mut s = SsipSpeech {
            reader: BufReader::new(stream),
            writer,
        };
        let user = std::env::var("USER").unwrap_or_else(|_| "user".into());
        s.command(&format!("SET self CLIENT_NAME {user}:janus:main"))?;
        // Sprache wie die Systemsprache, Standard Deutsch.
        let lang = std::env::var("LANG")
            .ok()
            .and_then(|l| l.get(0..2).map(str::to_owned))
            .unwrap_or_else(|| "de".into());
        s.command(&format!("SET self LANGUAGE {lang}"))?;
        // Satzzeichen nur teilweise sprechen, wie bei Orca üblich.
        s.command("SET self PUNCTUATION some")?;
        Ok(s)
    }

    /// Liest eine (ggf. mehrzeilige) Antwort und gibt Code und letzte Zeile zurück.
    fn read_reply(&mut self) -> Result<(u16, String), BoxError> {
        loop {
            let mut line = String::new();
            if self.reader.read_line(&mut line)? == 0 {
                return Err(janus_core::i18n::tr(
                    "Speech Dispatcher hat die Verbindung geschlossen",
                    "Speech Dispatcher closed the connection",
                )
                .into());
            }
            let line = line.trim_end().to_string();
            if line.len() < 4 {
                return Err(format!("unerwartete SSIP-Antwort: {line:?}").into());
            }
            let code: u16 = line[0..3].parse()?;
            if line.as_bytes()[3] == b' ' {
                return Ok((code, line[4..].to_string()));
            }
            // '-' = Fortsetzungszeile, weiterlesen
        }
    }

    fn command(&mut self, cmd: &str) -> Result<String, BoxError> {
        self.writer.write_all(cmd.as_bytes())?;
        self.writer.write_all(b"\r\n")?;
        let (code, msg) = self.read_reply()?;
        if (200..300).contains(&code) {
            Ok(msg)
        } else {
            Err(janus_core::trf!(
                "SSIP-Fehler {code} bei {cmd:?}: {msg}",
                "SSIP error {code} with {cmd:?}: {msg}"
            )
            .into())
        }
    }
}

/// Bereitet Text für den SSIP-Datenblock vor: Zeilen, die mit `.` beginnen,
/// bekommen einen zweiten Punkt, damit sie nicht als Ende gelten.
pub fn escape_data(text: &str) -> String {
    text.lines()
        .map(|l| {
            if l.starts_with('.') {
                format!(".{l}")
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\r\n")
}

impl SpeechOutput for SsipSpeech {
    fn name(&self) -> &str {
        "Speech Dispatcher"
    }

    fn speak(&mut self, text: &str, interrupt: bool) -> Result<(), BoxError> {
        if text.trim().is_empty() {
            return Ok(());
        }
        if interrupt {
            self.command("CANCEL self")?;
        }
        let (code, msg) = {
            self.writer.write_all(b"SPEAK\r\n")?;
            self.read_reply()?
        };
        if code != 230 {
            return Err(format!("SSIP SPEAK abgelehnt: {code} {msg}").into());
        }
        let data = escape_data(text);
        self.writer.write_all(data.as_bytes())?;
        self.writer.write_all(b"\r\n.\r\n")?;
        let (code, msg) = self.read_reply()?;
        if code != 225 {
            return Err(janus_core::trf!(
                "SSIP-Nachricht nicht angenommen: {code} {msg}",
                "SSIP message not accepted: {code} {msg}"
            )
            .into());
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<(), BoxError> {
        self.command("CANCEL self").map(|_| ())
    }

    fn configure(&mut self, s: &janus_core::settings::SpeechSettings) -> Result<(), BoxError> {
        apply(self, s)
    }
}

/// Einstellungen als SSIP-Befehle. Ein abgelehnter Wert (z. B. eine Stimme,
/// die das Modul nicht kennt) hält die übrigen nicht auf.
fn apply(c: &mut SsipSpeech, s: &janus_core::settings::SpeechSettings) -> Result<(), BoxError> {
    use janus_core::settings::Punctuation;
    let mut errors = Vec::new();
    let clean = |v: &str| v.replace(['\r', '\n'], " ").trim().to_string();
    let mut run = |c: &mut SsipSpeech, cmd: String| {
        if let Err(e) = c.command(&cmd) {
            errors.push(e.to_string());
        }
    };
    if !s.module.trim().is_empty() {
        run(c, format!("SET self OUTPUT_MODULE {}", clean(&s.module)));
    }
    let lang = if s.language.trim().is_empty() {
        system_language()
    } else {
        clean(&s.language)
    };
    run(c, format!("SET self LANGUAGE {lang}"));
    if !s.voice.trim().is_empty() {
        run(c, format!("SET self SYNTHESIS_VOICE {}", clean(&s.voice)));
    }
    run(c, format!("SET self RATE {}", s.rate.clamp(-100, 100)));
    run(c, format!("SET self PITCH {}", s.pitch.clamp(-100, 100)));
    run(c, format!("SET self VOLUME {}", s.volume.clamp(-100, 100)));
    let p = match s.punctuation {
        Punctuation::None => "none",
        Punctuation::Some => "some",
        Punctuation::All => "all",
    };
    run(c, format!("SET self PUNCTUATION {p}"));
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; ").into())
    }
}

fn system_language() -> String {
    std::env::var("LANG")
        .ok()
        .and_then(|l| l.get(0..2).map(str::to_owned))
        .filter(|l| l.chars().all(|c| c.is_ascii_alphabetic()))
        .unwrap_or_else(|| "de".into())
}

/// Eine Stimme, wie Speech Dispatcher sie auflistet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Voice {
    pub name: String,
    pub language: String,
    pub variant: String,
}

impl SsipSpeech {
    /// Mehrzeilige Antwort: alle Zeilen vor der letzten (die nur "OK" sagt).
    fn list(&mut self, cmd: &str) -> Result<Vec<String>, BoxError> {
        self.writer.write_all(cmd.as_bytes())?;
        self.writer.write_all(b"\r\n")?;
        let mut lines = Vec::new();
        loop {
            let mut line = String::new();
            if self.reader.read_line(&mut line)? == 0 {
                return Err(janus_core::i18n::tr(
                    "Speech Dispatcher hat die Verbindung geschlossen",
                    "Speech Dispatcher closed the connection",
                )
                .into());
            }
            let line = line.trim_end();
            if line.len() < 4 {
                continue;
            }
            let code: u16 = line[0..3].parse()?;
            if !(200..300).contains(&code) {
                return Err(janus_core::trf!(
                    "SSIP-Fehler {code} bei {cmd:?}",
                    "SSIP error {code} with {cmd:?}"
                )
                .into());
            }
            if line.as_bytes()[3] == b' ' {
                return Ok(lines);
            }
            lines.push(line[4..].to_string());
        }
    }

    /// Ausgabemodule, z. B. `espeak-ng`, `pico`, `rhvoice`.
    pub fn output_modules(&mut self) -> Result<Vec<String>, BoxError> {
        self.list("LIST OUTPUT_MODULES")
    }

    /// Stimmen eines Moduls (leer = aktuelles Modul).
    pub fn voices(&mut self, module: &str) -> Result<Vec<Voice>, BoxError> {
        if !module.trim().is_empty() {
            self.command(&format!("SET self OUTPUT_MODULE {}", module.trim()))?;
        }
        Ok(self
            .list("LIST SYNTHESIS_VOICES")?
            .into_iter()
            .filter_map(|l| {
                let mut f = l.split('\t');
                let name = f.next()?.trim().to_string();
                (!name.is_empty()).then(|| Voice {
                    name,
                    language: f.next().unwrap_or("").trim().to_string(),
                    variant: f.next().unwrap_or("").trim().to_string(),
                })
            })
            .collect())
    }

    /// Einstellungen übernehmen (für das Einstellungsfenster: "Testen").
    pub fn apply_settings(
        &mut self,
        s: &janus_core::settings::SpeechSettings,
    ) -> Result<(), BoxError> {
        apply(self, s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    #[test]
    fn escape() {
        assert_eq!(escape_data("hallo\n.punkt"), "hallo\r\n..punkt");
    }

    /// Spielt einen Speech Dispatcher nach und prüft das Gespräch.
    #[test]
    fn talks_ssip() {
        let dir = std::env::temp_dir().join(format!("janus-ssip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("speechd.sock");
        let _ = std::fs::remove_file(&sock);
        let listener = UnixListener::bind(&sock).unwrap();

        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut r = BufReader::new(stream.try_clone().unwrap());
            let mut w = stream;
            let mut seen = Vec::new();
            let mut line = String::new();
            loop {
                line.clear();
                if r.read_line(&mut line).unwrap() == 0 {
                    break;
                }
                let l = line.trim_end().to_string();
                seen.push(l.clone());
                let reply = if l.starts_with("SET") {
                    "208 OK SET\r\n".to_string()
                } else if l == "SPEAK" {
                    "230 OK RECEIVING DATA\r\n".to_string()
                } else if l == "." {
                    "225-1\r\n225 OK MESSAGE QUEUED\r\n".to_string()
                } else if l.starts_with("CANCEL") {
                    "210 OK CANCELED\r\n".to_string()
                } else {
                    continue; // Datenzeile
                };
                w.write_all(reply.as_bytes()).unwrap();
            }
            seen
        });

        {
            let mut s = SsipSpeech::connect(&sock).unwrap();
            s.speak("Speichern, Schalter", true).unwrap();
        }
        let seen = server.join().unwrap();
        assert!(seen[0].starts_with("SET self CLIENT_NAME"));
        assert!(seen.contains(&"CANCEL self".to_string()));
        assert!(seen.contains(&"Speichern, Schalter".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

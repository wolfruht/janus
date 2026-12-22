//! Sprachausgaben für Janus.
//!
//! * [`ConsoleSpeech`] – schreibt den Text auf die Konsole (zum Testen, überall).
//! * [`ssip::SsipSpeech`] – Speech Dispatcher unter Linux, direkt über das
//!   SSIP-Protokoll und einen Unix-Socket, ganz ohne externe Crates.
//!
//! Für Windows kommen später OneCore/SAPI (über das `windows`-Crate) und
//! eSpeak NG dazu; sie implementieren einfach ebenfalls [`SpeechOutput`].

use janus_core::platform::{BoxError, SpeechOutput};
use std::io::Write;

#[cfg(unix)]
pub mod ssip;

/// Gibt Sprache als Text auf der Konsole aus.
#[derive(Default)]
pub struct ConsoleSpeech;

impl SpeechOutput for ConsoleSpeech {
    fn name(&self) -> &str {
        janus_core::i18n::tr("Konsole", "console")
    }
    fn speak(&mut self, text: &str, interrupt: bool) -> Result<(), BoxError> {
        let mark = if interrupt { "!" } else { " " };
        let mut out = std::io::stdout().lock();
        let label = janus_core::i18n::tr("Sprache", "Speech ");
        writeln!(out, "[{label}{mark}] {text}")?;
        Ok(())
    }
    fn stop(&mut self) -> Result<(), BoxError> {
        Ok(())
    }
}

/// Wählt die beste verfügbare Sprachausgabe: Speech Dispatcher, sonst Konsole.
pub fn best_available() -> Box<dyn SpeechOutput> {
    #[cfg(unix)]
    {
        match ssip::SsipSpeech::connect_default() {
            Ok(s) => return Box::new(s),
            Err(e) => janus_core::eprintln_tr!(
                "Speech Dispatcher nicht erreichbar ({e}), nutze Konsole.",
                "Speech Dispatcher not reachable ({e}), using the console."
            ),
        }
    }
    Box::new(ConsoleSpeech)
}

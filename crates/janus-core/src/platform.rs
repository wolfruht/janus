//! Die vier Plattform-Schnittstellen. Jede Plattform liefert eine Umsetzung:
//!
//! | Trait                   | Linux                         | Windows                  |
//! |-------------------------|-------------------------------|--------------------------|
//! | [`AccessibilityBackend`]| AT-SPI über D-Bus (Odilia)    | UI Automation / MSAA     |
//! | [`SpeechOutput`]        | Speech Dispatcher (SSIP)      | OneCore / SAPI / eSpeak  |
//! | [`BrailleOutput`]       | BrlAPI → BRLTTY               | BrlAPI → BRLTTY          |
//! | [`InputSource`]         | evdev (Wayland) / AT-SPI-Keys | Low-Level-Keyboard-Hook  |
//!
//! Backends laufen in eigenen Threads und schicken ihre Ereignisse über einen
//! `Sender<Input>` an die Hauptschleife. So kann eine hängende Anwendung nie
//! den Screenreader blockieren (Verbatims "Outposts").

use std::sync::mpsc::Sender;

use crate::effect::Action;
use crate::event::Input;

pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// Liefert den Barrierefreiheitsbaum und führt Aktionen aus.
pub trait AccessibilityBackend: Send {
    fn name(&self) -> &str;
    /// Startet das Backend. Es schickt zuerst den aktuellen Baum (als
    /// `NodeAdded`-Ereignisse) und danach laufend Änderungen.
    fn start(&mut self, tx: Sender<Input>) -> Result<(), BoxError>;
    /// Führt eine Aktion aus, die der Reducer verlangt hat.
    fn perform(&mut self, action: &Action) -> Result<(), BoxError>;
}

pub trait SpeechOutput: Send {
    fn name(&self) -> &str;
    fn speak(&mut self, text: &str, interrupt: bool) -> Result<(), BoxError>;
    fn stop(&mut self) -> Result<(), BoxError>;
    /// Stimme, Tempo usw. aus den Einstellungen übernehmen.
    fn configure(&mut self, _s: &crate::settings::SpeechSettings) -> Result<(), BoxError> {
        Ok(())
    }
}

pub trait BrailleOutput: Send {
    fn name(&self) -> &str;
    /// Anzahl der Zellen, `0` wenn keine Zeile angeschlossen ist.
    fn cells(&self) -> usize;
    fn write(&mut self, text: &str, cursor: Option<usize>) -> Result<(), BoxError>;
    /// Startet das Lesen der Zeilentasten; sie kommen als `Input::Command` an.
    fn start_keys(&mut self, _tx: Sender<Input>) -> Result<(), BoxError> {
        Ok(())
    }
}

/// Tastatur (oder andere Eingabegeräte), die Befehle erzeugt.
pub trait InputSource: Send {
    fn name(&self) -> &str;
    fn start(&mut self, tx: Sender<Input>) -> Result<(), BoxError>;
    /// Wenn die Tastatur abgefangen wird: der Weg, Tasten an die Anwendung
    /// weiterzureichen.
    fn key_sink(&mut self) -> Option<Box<dyn KeySink>> {
        None
    }
}

/// Fensterliste und Aktivieren für den eigenen Alt+Tab-Umschalter
/// (X11: EWMH, Wayland: wlr-foreign-toplevel, Windows: EnumWindows).
pub trait WindowSwitcher: Send {
    fn name(&self) -> &str;
    /// Fenster, das zuletzt benutzte zuerst.
    fn list(&mut self) -> Result<Vec<crate::switcher::WindowEntry>, BoxError>;
    fn activate(&mut self, id: &str) -> Result<(), BoxError>;
}

/// Reicht Tasten, die Janus nicht selbst braucht, an die Anwendung weiter.
pub trait KeySink: Send {
    /// `value`: 0 = losgelassen, 1 = gedrückt, 2 = Wiederholung.
    fn forward(&mut self, code: u16, value: i32) -> Result<(), BoxError>;
}

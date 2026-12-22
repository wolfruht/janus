//! Braille-Ausgabe für Janus.
//!
//! * [`ConsoleBraille`] – zeigt den Zeileninhalt auf der Konsole an (zum Testen).
//! * [`brlapi::BrlApi`] – echte Braillezeile über BRLTTY. Janus spricht das
//!   BrlAPI-Protokoll selbst (reines Rust, keine C-Bibliothek nötig).
//!
//! BRLTTY gibt es für Linux und Windows, deshalb nutzt Janus auf beiden
//! Plattformen dieselbe Braille-Schnittstelle.

use janus_core::platform::{BoxError, BrailleOutput};
use std::io::Write;

#[cfg(unix)]
pub mod brlapi;

/// Simulierte Braillezeile mit fester Breite.
pub struct ConsoleBraille {
    cells: usize,
}

impl ConsoleBraille {
    pub fn new(cells: usize) -> Self {
        ConsoleBraille { cells }
    }
}

impl BrailleOutput for ConsoleBraille {
    fn name(&self) -> &str {
        janus_core::i18n::tr("Konsole", "console")
    }
    fn cells(&self) -> usize {
        self.cells
    }
    fn write(&mut self, text: &str, _cursor: Option<usize>) -> Result<(), BoxError> {
        let padded: String = text
            .chars()
            .chain(std::iter::repeat(' '))
            .take(self.cells)
            .collect();
        writeln!(std::io::stdout().lock(), "[Braille ] |{padded}|")?;
        Ok(())
    }
}

/// Wählt die Braille-Ausgabe: eine simulierte Zeile, wenn `sim_cells > 0`
/// (Simulation, Konsole), sonst BRLTTY, sofern es installiert ist. Läuft
/// BRLTTY gerade nicht, verbindet sich Janus, sobald es da ist, und nach jedem
/// Neustart von BRLTTY wieder.
pub fn best_available(sim_cells: usize) -> Option<Box<dyn BrailleOutput>> {
    if sim_cells > 0 {
        return Some(Box::new(ConsoleBraille::new(sim_cells)));
    }
    #[cfg(unix)]
    {
        if brlapi::available() {
            return Some(Box::new(brlapi::BrlApi::new()));
        }
        janus_core::eprintln_tr!(
            "Braille: BRLTTY ist nicht installiert. Abhilfe: sudo apt install brltty",
            "Braille: BRLTTY is not installed. Fix: sudo apt install brltty"
        );
    }
    None
}

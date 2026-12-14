//! Kleiner Synthesizer für das Standard-Klangthema.
//!
//! Erzeugt kurze, gut unterscheidbare Töne als WAV (22 050 Hz, 16 Bit, mono).
//! Mit `cargo run -p janus-sound --example standard-theme` werden alle Töne
//! nach `sounds/standard/` geschrieben. Eigene Themen können einfach andere
//! Dateien mit denselben Namen mitbringen.

use std::f32::consts::TAU;
use std::io::Write;
use std::path::Path;

pub const RATE: u32 = 22_050;

#[derive(Clone, Copy)]
pub enum Wave {
    Sine,
    /// Weicher Rechteck (wenige Obertöne), klingt "elektronischer".
    Square,
    /// Dreieck: zwischen Sinus und Rechteck.
    Triangle,
}

/// Ein Abschnitt: eine oder mehrere Stimmen, jede mit Start- und Endfrequenz.
#[derive(Clone)]
pub enum Seg {
    Tone {
        voices: Vec<(f32, f32)>,
        ms: u32,
        wave: Wave,
        amp: f32,
    },
    Pause(u32),
}

fn tone(from: f32, to: f32, ms: u32, wave: Wave, amp: f32) -> Seg {
    Seg::Tone {
        voices: vec![(from, to)],
        ms,
        wave,
        amp,
    }
}

fn chord(freqs: &[f32], ms: u32, wave: Wave, amp: f32) -> Seg {
    Seg::Tone {
        voices: freqs.iter().map(|&f| (f, f)).collect(),
        ms,
        wave,
        amp,
    }
}

fn sample(wave: Wave, phase: f32) -> f32 {
    match wave {
        Wave::Sine => phase.sin(),
        Wave::Square => {
            // Nur ungerade Obertöne 1, 3, 5 → nicht so hart wie ein echtes Rechteck.
            phase.sin() + (3.0 * phase).sin() / 3.0 + (5.0 * phase).sin() / 5.0
        }
        Wave::Triangle => {
            let x = (phase / TAU).fract();
            4.0 * (x - 0.5).abs() - 1.0
        }
    }
}

/// Rechnet die Abschnitte in Samples um.
pub fn render(segs: &[Seg]) -> Vec<i16> {
    let mut out: Vec<i16> = Vec::new();
    for seg in segs {
        match seg {
            Seg::Pause(ms) => out.extend(std::iter::repeat(0).take((RATE * ms / 1000) as usize)),
            Seg::Tone {
                voices,
                ms,
                wave,
                amp,
            } => {
                let n = (RATE * ms / 1000) as usize;
                let attack = (RATE as usize * 4 / 1000).min(n / 3).max(1);
                let release = (RATE as usize * 12 / 1000).min(n / 2).max(1);
                let mut phases = vec![0f32; voices.len()];
                for i in 0..n {
                    let t = i as f32 / n as f32;
                    let mut v = 0.0;
                    for (k, (f0, f1)) in voices.iter().enumerate() {
                        let f = f0 + (f1 - f0) * t;
                        phases[k] += TAU * f / RATE as f32;
                        v += sample(*wave, phases[k]);
                    }
                    v /= voices.len() as f32;
                    let env = if i < attack {
                        i as f32 / attack as f32
                    } else if i + release > n {
                        (n - i) as f32 / release as f32
                    } else {
                        1.0
                    };
                    out.push((v * env * amp * 0.8 * i16::MAX as f32) as i16);
                }
            }
        }
    }
    out
}

/// Schreibt Samples als WAV-Datei.
pub fn write_wav(path: &Path, samples: &[i16]) -> std::io::Result<()> {
    let data_len = (samples.len() * 2) as u32;
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + data_len).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?; // Größe des fmt-Blocks
    f.write_all(&1u16.to_le_bytes())?; // PCM
    f.write_all(&1u16.to_le_bytes())?; // mono
    f.write_all(&RATE.to_le_bytes())?;
    f.write_all(&(RATE * 2).to_le_bytes())?; // Bytes pro Sekunde
    f.write_all(&2u16.to_le_bytes())?; // Bytes pro Sample
    f.write_all(&16u16.to_le_bytes())?; // Bits
    f.write_all(b"data")?;
    f.write_all(&data_len.to_le_bytes())?;
    for s in samples {
        f.write_all(&s.to_le_bytes())?;
    }
    f.flush()
}

// Noten
const C4: f32 = 261.6;
const E4: f32 = 329.6;
const G4: f32 = 392.0;
const A4: f32 = 440.0;
const C5: f32 = 523.3;
const D5: f32 = 587.3;
const E5: f32 = 659.3;
const G5: f32 = 784.0;
const D6: f32 = 1175.0;
const A5: f32 = 880.0;
const C6: f32 = 1046.5;
const E6: f32 = 1318.5;

/// Die Töne des Standard-Themas. Gedanke dahinter:
/// * Bedienelemente: kurz und "klickig", Text-Elemente: weich.
/// * Hoch/aufwärts = an, erweitert, rein; tief/abwärts = aus, reduziert, raus.
/// * Container (Fenster, Dialog, Dokument): Akkorde, etwas länger.
pub fn recipe(key: &str) -> Option<Vec<Seg>> {
    use Wave::*;
    Some(match key {
        // Ereignisse
        "start" => vec![
            tone(C5, C5, 70, Sine, 0.6),
            tone(E5, E5, 70, Sine, 0.6),
            tone(G5, G5, 120, Sine, 0.6),
        ],
        "quit" => vec![
            tone(G5, G5, 70, Sine, 0.6),
            tone(E5, E5, 70, Sine, 0.6),
            tone(C5, C5, 120, Sine, 0.6),
        ],
        "focus-mode" => vec![tone(A4, A5, 120, Triangle, 0.6)],
        "browse-mode" => vec![tone(A5, A4, 120, Triangle, 0.6)],
        "edge" => vec![tone(200.0, 180.0, 90, Square, 0.5)],
        "error" => vec![
            tone(150.0, 150.0, 60, Square, 0.5),
            Seg::Pause(30),
            tone(150.0, 150.0, 60, Square, 0.5),
        ],
        "page-loaded" => vec![
            chord(&[E5, G5], 60, Sine, 0.5),
            Seg::Pause(20),
            chord(&[G5, C6], 110, Sine, 0.5),
        ],
        // Wechsel in ein Windows-Programm unter Wine: zwei Glockentöne abwärts.
        "switch-wine" => vec![
            chord(&[E6, C6], 80, Sine, 0.45),
            Seg::Pause(20),
            chord(&[G5, E5], 120, Sine, 0.45),
        ],
        // Spracheingabe: zwei Töne aufwärts = Mikrofon an, abwärts = aus.
        "voice-on" => vec![tone(G5, G5, 50, Sine, 0.5), tone(D6, D6, 70, Sine, 0.5)],
        "voice-off" => vec![tone(D6, D6, 50, Sine, 0.5), tone(G5, G5, 70, Sine, 0.5)],
        // Zustände
        "state-checked" => vec![tone(E6, E6, 45, Sine, 0.55)],
        "state-unchecked" => vec![tone(E5, E5, 45, Sine, 0.55)],
        "state-expanded" => vec![tone(700.0, 1050.0, 70, Sine, 0.55)],
        "state-collapsed" => vec![tone(1050.0, 700.0, 70, Sine, 0.55)],
        "state-unavailable" => vec![tone(300.0, 300.0, 70, Triangle, 0.4)],
        // Rollen: Container
        "role-application" => vec![chord(&[C4, G4], 120, Sine, 0.45)],
        "role-window" => vec![tone(A4, E5, 100, Sine, 0.45)],
        "role-dialog" => vec![tone(D5, D5, 60, Sine, 0.5), tone(A5, A5, 90, Sine, 0.5)],
        "role-document" => vec![chord(&[C4, E4, G4], 150, Sine, 0.45)],
        "role-terminal" => vec![tone(220.0, 220.0, 80, Square, 0.4)],
        // Bedienelemente
        "role-button" => vec![
            tone(1200.0, 1200.0, 22, Square, 0.45),
            Seg::Pause(25),
            tone(1200.0, 1200.0, 22, Square, 0.45),
        ],
        "role-check-box" => vec![tone(A5, A5, 55, Square, 0.4)],
        "role-radio-button" => {
            vec![tone(E5, E5, 35, Square, 0.4), tone(C6, C6, 35, Square, 0.4)]
        }
        "role-edit" => vec![tone(A4, A4, 90, Triangle, 0.35)],
        "role-combo-box" => vec![tone(750.0, 480.0, 90, Triangle, 0.45)],
        "role-slider" => vec![
            tone(400.0, 800.0, 60, Sine, 0.45),
            tone(800.0, 400.0, 60, Sine, 0.45),
        ],
        "role-progress-bar" => vec![
            tone(1000.0, 1000.0, 18, Sine, 0.45),
            Seg::Pause(18),
            tone(1000.0, 1000.0, 18, Sine, 0.45),
            Seg::Pause(18),
            tone(1000.0, 1000.0, 18, Sine, 0.45),
        ],
        // Menüs und Register
        "role-menu-bar" => vec![tone(G4, G4, 60, Triangle, 0.45)],
        "role-menu" => vec![
            tone(C5, C5, 50, Triangle, 0.45),
            tone(E5, E5, 50, Triangle, 0.45),
        ],
        "role-menu-item" => vec![tone(G5, G5, 35, Triangle, 0.4)],
        "role-tab-list" => vec![chord(&[A4, E5], 70, Triangle, 0.4)],
        "role-tab" => vec![
            tone(1000.0, 1000.0, 35, Triangle, 0.4),
            tone(1300.0, 1300.0, 35, Triangle, 0.4),
        ],
        // Listen, Bäume, Tabellen
        "role-list" => vec![
            tone(C6, C6, 25, Sine, 0.4),
            Seg::Pause(10),
            tone(A5, A5, 25, Sine, 0.4),
            Seg::Pause(10),
            tone(E5, E5, 25, Sine, 0.4),
        ],
        "role-list-item" => vec![tone(1500.0, 1500.0, 15, Sine, 0.4)],
        "role-tree" => vec![chord(&[E5, A5], 70, Sine, 0.4)],
        "role-tree-item" => vec![tone(950.0, 950.0, 28, Sine, 0.4)],
        "role-table" => vec![chord(&[330.0, 415.0], 100, Triangle, 0.45)],
        "role-cell" => vec![tone(1800.0, 1800.0, 12, Sine, 0.35)],
        // Text-Elemente
        "role-link" => vec![tone(600.0, 1200.0, 80, Sine, 0.5)],
        "role-heading" => vec![chord(&[C5, E5, G5], 110, Sine, 0.5)],
        // Symbolleiste: drei kurze Klicks nebeneinander, wie eine Reihe Schalter.
        "role-tool-bar" => vec![
            tone(1100.0, 1100.0, 15, Square, 0.4),
            Seg::Pause(15),
            tone(1250.0, 1250.0, 15, Square, 0.4),
            Seg::Pause(15),
            tone(1400.0, 1400.0, 15, Square, 0.4),
        ],
        "role-image" => vec![chord(&[1600.0, 2000.0], 60, Sine, 0.35)],
        _ => return None,
    })
}

/// Schreibt das ganze Standard-Thema in einen Ordner.
pub fn write_standard_theme(dir: &Path) -> std::io::Result<usize> {
    std::fs::create_dir_all(dir)?;
    let mut n = 0;
    for key in janus_core::sounds::ALL_KEYS {
        if let Some(segs) = recipe(key) {
            write_wav(&dir.join(format!("{key}.wav")), &render(&segs))?;
            n += 1;
        }
    }
    std::fs::write(
        dir.join("theme.ini"),
        "# Standard sound theme of Janus (generated with\n\
         # cargo run -p janus-sound --example standard-theme)\n\
         name = Standard\n\
         description = Short synthetic sounds for all roles, states and events\n\
         # instead = sound instead of the role name, additional = sound and role name, off = no role sounds\n\
         roles = additional\n\
         volume = 80\n",
    )?;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_has_a_recipe() {
        for key in janus_core::sounds::ALL_KEYS {
            assert!(recipe(key).is_some(), "kein Rezept für {key}");
        }
    }

    #[test]
    fn wav_header() {
        let d = std::env::temp_dir().join(format!("janus-synth-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("t.wav");
        let s = render(&recipe("role-button").unwrap());
        assert!(!s.is_empty() && s.iter().all(|x| x.unsigned_abs() < i16::MAX as u16));
        write_wav(&p, &s).unwrap();
        let b = std::fs::read(&p).unwrap();
        assert_eq!(&b[0..4], b"RIFF");
        assert_eq!(&b[8..16], b"WAVEfmt ");
        assert_eq!(b.len(), 44 + s.len() * 2);
        let _ = std::fs::remove_dir_all(&d);
    }
}

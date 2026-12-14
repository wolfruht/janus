//! Klangthemen für Janus.
//!
//! Ein Klangthema ist ein Ordner mit Tondateien (WAV, OGG, OGA oder FLAC).
//! Der Dateiname ohne Endung ist der Tonname, z. B. `role-button.ogg`
//! oder `focus-mode.wav` (englische Namen; die früheren deutschen wie
//! `rolle-schalter.ogg` gehen weiter). Eine optionale `theme.ini` gibt dem Thema einen
//! Namen, legt Einstellungen fest und kann Tönen andere Dateien zuordnen:
//!
//! ```ini
//! name = Mein Thema
//! beschreibung = Weiche Töne, leise
//! # ersetzen | zusaetzlich | aus
//! rollen = ersetzen
//! lautstaerke = 70
//!
//! # eigene Dateinamen
//! role-button = klick.ogg
//! role-link = glas.wav
//! ```
//!
//! Fehlt ein Ton im Thema, spricht Janus einfach den Rollennamen – ein Thema
//! muss also nicht vollständig sein.
//!
//! Abgespielt wird über `pw-play` (PipeWire), `paplay` (PulseAudio) oder
//! `aplay` (nur WAV). Mit der Umgebungsvariable `JANUS_PLAYER` lässt sich ein
//! anderes Programm einstellen; die Datei wird als letztes Argument angehängt.

pub mod synth;

use janus_core::sounds::{RoleSounds, ALL_KEYS, GERMAN_NAMES};
use janus_core::SoundConfig;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

const EXTENSIONS: &[&str] = &["ogg", "oga", "wav", "flac"];

/// Ein geladenes Klangthema.
#[derive(Debug, Clone)]
pub struct Theme {
    pub name: String,
    pub description: String,
    pub dir: PathBuf,
    /// Tonname → Datei.
    pub files: HashMap<String, PathBuf>,
    pub roles: RoleSounds,
    /// Lautstärke in Prozent (0–100).
    pub volume: u8,
}

/// Ordner, in denen Janus nach Klangthemen sucht (in dieser Reihenfolge).
pub fn search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for var in ["JANUS_SOUND_THEMES", "JANUS_KLANGTHEMEN"] {
        if let Some(list) = std::env::var_os(var) {
            dirs.extend(std::env::split_paths(&list));
        }
    }
    // Englischer Ordnername; der frühere deutsche ("klangthemen") geht weiter.
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("APPDATA"))
                .map(|h| PathBuf::from(h).join(".local/share"))
        });
    if let Some(data) = data {
        dirs.push(data.join("janus/sound-themes"));
        dirs.push(data.join("janus/klangthemen"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            dirs.push(d.join("sounds"));
            // target/release/janus → Projektordner/sounds
            if let Some(p) = d.parent().and_then(Path::parent) {
                dirs.push(p.join("sounds"));
            }
        }
    }
    dirs.push(PathBuf::from("sounds"));
    for prefix in ["/usr/local/share/janus", "/usr/share/janus"] {
        dirs.push(PathBuf::from(prefix).join("sound-themes"));
        dirs.push(PathBuf::from(prefix).join("klangthemen"));
    }
    dirs
}

/// Alle gefundenen Themen als (Name des Ordners, Pfad), ohne Doppelte.
pub fn list_themes() -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    for d in search_dirs() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        let mut found: Vec<_> = entries
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
            .collect();
        found.sort();
        for (name, path) in found {
            if !out.iter().any(|(n, _)| *n == name) {
                out.push((name, path));
            }
        }
    }
    out
}

/// Früheren deutschen Tonnamen (`rolle-schalter`) auf den englischen
/// (`role-button`) abbilden; englische Namen bleiben, wie sie sind.
fn english_name(name: &str) -> String {
    GERMAN_NAMES
        .iter()
        .find(|(de, _)| *de == name)
        .map_or(name, |(_, en)| en)
        .to_string()
}

fn parse_roles(v: &str) -> Option<RoleSounds> {
    match v.trim().to_lowercase().as_str() {
        "ersetzen" | "statt" | "instead" => Some(RoleSounds::Instead),
        "zusaetzlich" | "zusätzlich" | "beides" | "additional" => Some(RoleSounds::Additional),
        "aus" | "nein" | "off" => Some(RoleSounds::Off),
        _ => None,
    }
}

impl Theme {
    /// Sucht ein Thema nach Name oder Pfad.
    pub fn find(name_or_path: &str) -> Result<Theme, BoxError> {
        let p = Path::new(name_or_path);
        if p.is_dir() {
            return Theme::load(p);
        }
        for d in search_dirs() {
            let candidate = d.join(name_or_path);
            if candidate.is_dir() {
                return Theme::load(&candidate);
            }
        }
        Err(format!(
            "Klangthema '{name_or_path}' nicht gefunden. Gesucht in: {}",
            search_dirs()
                .iter()
                .map(|d| d.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        )
        .into())
    }

    /// Lädt ein Thema aus einem Ordner.
    pub fn load(dir: &Path) -> Result<Theme, BoxError> {
        let mut theme = Theme {
            name: dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Thema".into()),
            description: String::new(),
            dir: dir.to_path_buf(),
            files: HashMap::new(),
            roles: RoleSounds::Additional,
            volume: 100,
        };
        // Erst alle Dateien nach ihrem Namen …
        for entry in std::fs::read_dir(dir)?.flatten() {
            let path = entry.path();
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if !EXTENSIONS.contains(&ext.as_str()) {
                continue;
            }
            if let Some(stem) = path.file_stem() {
                let stem = english_name(&stem.to_string_lossy());
                // Englischer Dateiname gewinnt vor dem früheren deutschen.
                let english_file = !GERMAN_NAMES
                    .iter()
                    .any(|(de, _)| path.file_stem().is_some_and(|s| s.to_string_lossy() == *de));
                if english_file || !theme.files.contains_key(&stem) {
                    theme.files.insert(stem, path);
                }
            }
        }
        // … dann die theme.ini, die Vorrang hat.
        let ini = dir.join("theme.ini");
        if ini.is_file() {
            theme.apply_ini(&std::fs::read_to_string(&ini)?);
        }
        Ok(theme)
    }

    fn apply_ini(&mut self, text: &str) {
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty()
                || line.starts_with('#')
                || line.starts_with(';')
                || line.starts_with('[')
            {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let (k, v) = (k.trim(), v.trim());
            match k {
                "name" => self.name = v.to_string(),
                "beschreibung" | "description" => self.description = v.to_string(),
                "rollen" | "roles" => {
                    if let Some(r) = parse_roles(v) {
                        self.roles = r;
                    }
                }
                "lautstaerke" | "lautstärke" | "volume" => {
                    if let Ok(n) = v.parse::<u8>() {
                        self.volume = n.min(100);
                    }
                }
                _ => {
                    let path = self.dir.join(v);
                    if path.is_file() {
                        self.files.insert(english_name(k), path);
                    }
                }
            }
        }
    }

    /// Welche bekannten Töne das Thema hat, für den Kern.
    pub fn config(&self) -> SoundConfig {
        SoundConfig {
            available: ALL_KEYS
                .iter()
                .copied()
                .filter(|k| self.files.contains_key(*k))
                .collect(),
            roles: self.roles,
        }
    }

    /// Töne, die im Thema fehlen (hilfreich beim Erstellen eigener Themen).
    pub fn missing(&self) -> Vec<&'static str> {
        ALL_KEYS
            .iter()
            .copied()
            .filter(|k| !self.files.contains_key(*k))
            .collect()
    }
}

/// Programm, mit dem Töne abgespielt werden.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Backend {
    PwPlay,
    Paplay,
    /// Nur WAV.
    Aplay,
    /// Eigenes Programm aus `JANUS_PLAYER`.
    Custom(String),
    /// Nichts gefunden: stumm.
    None,
}

fn in_path(prog: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join(prog).is_file()))
        .unwrap_or(false)
}

impl Backend {
    pub fn detect() -> Backend {
        if let Ok(cmd) = std::env::var("JANUS_PLAYER") {
            if !cmd.trim().is_empty() {
                return Backend::Custom(cmd);
            }
        }
        if in_path("pw-play") {
            Backend::PwPlay
        } else if in_path("paplay") {
            Backend::Paplay
        } else if in_path("aplay") {
            Backend::Aplay
        } else {
            Backend::None
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Backend::PwPlay => "pw-play",
            Backend::Paplay => "paplay",
            Backend::Aplay => "aplay",
            Backend::Custom(c) => c,
            Backend::None => "keins",
        }
    }

    /// Befehl zum Abspielen einer Datei, `None` wenn das Format nicht geht.
    pub fn command(&self, file: &Path, volume: u8) -> Option<Command> {
        let mut cmd = match self {
            Backend::PwPlay => {
                let mut c = Command::new("pw-play");
                c.arg(format!("--volume={:.2}", volume as f32 / 100.0));
                c
            }
            Backend::Paplay => {
                let mut c = Command::new("paplay");
                c.arg(format!("--volume={}", volume as u32 * 65536 / 100));
                c
            }
            Backend::Aplay => {
                let wav = file
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("wav"));
                if !wav {
                    return None;
                }
                let mut c = Command::new("aplay");
                c.arg("-q");
                c
            }
            Backend::Custom(line) => {
                let mut parts = line.split_whitespace();
                let mut c = Command::new(parts.next()?);
                c.args(parts);
                c
            }
            Backend::None => return None,
        };
        cmd.arg(file);
        Some(cmd)
    }
}

/// Spielt Töne eines Themas ab.
pub struct Sounds {
    pub theme: Theme,
    pub backend: Backend,
}

impl Sounds {
    pub fn new(theme: Theme) -> Self {
        Sounds {
            theme,
            backend: Backend::detect(),
        }
    }

    /// Spielt einen Ton, ohne zu warten. Fehlende Töne werden still übergangen.
    pub fn play(&self, key: &str) -> Result<(), BoxError> {
        let Some(file) = self.theme.files.get(key) else {
            return Ok(());
        };
        let Some(mut cmd) = self.backend.command(file, self.theme.volume) else {
            return Ok(());
        };
        let mut child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        // Den Prozess im Hintergrund einsammeln, damit keine Zombies bleiben.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("janus-sound-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn german_file_names_still_work() {
        let d = temp_dir("deutsch");
        std::fs::write(d.join("rolle-schalter.wav"), b"RIFF").unwrap();
        std::fs::write(d.join("fokusmodus.wav"), b"RIFF").unwrap();
        std::fs::write(d.join("focus-mode.ogg"), b"OggS").unwrap();
        let t = Theme::load(&d).unwrap();
        assert!(t.files["role-button"].ends_with("rolle-schalter.wav"));
        // Gibt es beide, gewinnt der englische Name.
        assert!(t.files["focus-mode"].ends_with("focus-mode.ogg"));
        assert!(!t.files.contains_key("rolle-schalter"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn loads_files_and_ini() {
        let d = temp_dir("ini");
        std::fs::write(d.join("role-button.wav"), b"RIFF").unwrap();
        std::fs::write(d.join("klick.ogg"), b"OggS").unwrap();
        std::fs::write(d.join("liesmich.txt"), b"x").unwrap();
        std::fs::write(
            d.join("theme.ini"),
            "name = Test\n# Kommentar\nrollen = ersetzen\nlautstaerke = 150\nrolle-link = klick.ogg\nrolle-dialog = fehlt.ogg\n",
        )
        .unwrap();
        let t = Theme::load(&d).unwrap();
        assert_eq!(t.name, "Test");
        assert_eq!(t.roles, RoleSounds::Instead);
        assert_eq!(t.volume, 100);
        assert_eq!(t.files["role-link"], d.join("klick.ogg"));
        assert!(!t.files.contains_key("role-dialog"));
        let c = t.config();
        assert!(c.has("role-button") && c.has("role-link"));
        assert!(!c.has("klick"));
        assert!(t.missing().contains(&"role-dialog"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn commands() {
        let f = Path::new("/x/rolle-schalter.ogg");
        assert!(Backend::Aplay.command(f, 100).is_none());
        let c = Backend::PwPlay.command(f, 70).unwrap();
        let args: Vec<_> = c
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args, vec!["--volume=0.70", "/x/rolle-schalter.ogg"]);
        let c = Backend::Custom("echo spiele".into())
            .command(f, 100)
            .unwrap();
        assert_eq!(c.get_program(), "echo");
    }
}

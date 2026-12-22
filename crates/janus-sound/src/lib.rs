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
//! Abgespielt wird über `aplay` (ALSA, nur WAV), `pw-play` (PipeWire) oder
//! `paplay` (PulseAudio) – wählbar in den Einstellungen, "automatisch" nimmt
//! das erste installierte in dieser Reihenfolge. Geht eins nicht, nimmt Janus
//! von selbst das nächste. Mit der Umgebungsvariable `JANUS_PLAYER` lässt sich
//! ein anderes Programm einstellen; die Datei wird als letztes Argument
//! angehängt.

pub mod synth;

use janus_core::sounds::{RoleSounds, ALL_KEYS, GERMAN_NAMES};
use janus_core::SoundConfig;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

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
        Err(janus_core::trf!(
            "Klangthema '{name_or_path}' nicht gefunden. Gesucht in: {}",
            "Sound theme '{name_or_path}' not found. Searched in: {}",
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
    /// ALSA; spielt WAV. Die Lautstärke rechnet Janus selbst in die Daten ein.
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
    /// Backend zu einem Namen ("aplay", "paplay", "pw-play").
    pub fn from_name(name: &str) -> Backend {
        match name {
            "aplay" => Backend::Aplay,
            "paplay" => Backend::Paplay,
            "pw-play" => Backend::PwPlay,
            _ => Backend::None,
        }
    }

    /// Ist das Programm installiert?
    pub fn installed(&self) -> bool {
        match self {
            Backend::Custom(_) => true,
            Backend::None => false,
            b => in_path(b.name()),
        }
    }

    /// Reihenfolge der Abspielprogramme: zuerst `JANUS_PLAYER`, dann das
    /// gewünschte ("aplay", "paplay", "pw-play"; "auto" = keins), dann die
    /// übrigen installierten in der Reihenfolge aplay, pw-play, paplay.
    pub fn order(preferred: &str) -> Vec<Backend> {
        let mut list = Vec::new();
        if let Ok(cmd) = std::env::var("JANUS_PLAYER") {
            if !cmd.trim().is_empty() {
                list.push(Backend::Custom(cmd));
            }
        }
        let wanted = Backend::from_name(preferred);
        if wanted.installed() {
            list.push(wanted.clone());
        }
        for name in janus_core::settings::SOUND_PLAYERS {
            let b = Backend::from_name(name);
            if b != wanted && b.installed() {
                list.push(b);
            }
        }
        list
    }

    /// Das erste installierte Programm (wie "automatisch").
    pub fn detect() -> Backend {
        Backend::order("auto")
            .into_iter()
            .next()
            .unwrap_or(Backend::None)
    }

    pub fn name(&self) -> &str {
        match self {
            Backend::PwPlay => "pw-play",
            Backend::Paplay => "paplay",
            Backend::Aplay => "aplay",
            Backend::Custom(c) => c,
            Backend::None => janus_core::i18n::tr("keins", "none"),
        }
    }

    /// Befehl zum Abspielen einer Datei, `None` wenn das Format nicht geht.
    /// Bei aplay mit weniger als 100 % kommt die Datei über stdin (siehe
    /// [`scaled_wav`]); dann steht statt der Datei "-" am Ende.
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
                if !is_wav(file) {
                    return None;
                }
                let mut c = Command::new("aplay");
                c.arg("-q");
                if volume < 100 {
                    c.arg("-");
                    return Some(c);
                }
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

fn is_wav(file: &Path) -> bool {
    file.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
}

/// WAV mit 16-Bit-PCM leiser rechnen (für aplay, das keine Lautstärke kennt).
/// Andere WAV-Arten kommen unverändert zurück.
pub fn scaled_wav(data: &[u8], volume: u8) -> Vec<u8> {
    let mut out = data.to_vec();
    if data.len() < 12 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" || volume >= 100 {
        return out;
    }
    let mut pos = 12;
    let mut pcm16 = false;
    while pos + 8 <= data.len() {
        let id = &data[pos..pos + 4];
        let len = u32::from_le_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]])
            as usize;
        let body = pos + 8;
        let end = (body + len).min(data.len());
        if id == b"fmt " && end >= body + 16 {
            let format = u16::from_le_bytes([data[body], data[body + 1]]);
            let bits = u16::from_le_bytes([data[body + 14], data[body + 15]]);
            pcm16 = format == 1 && bits == 16;
        } else if id == b"data" {
            if !pcm16 {
                return out;
            }
            let mut i = body;
            while i + 1 < end {
                let v = i16::from_le_bytes([data[i], data[i + 1]]) as i32 * volume as i32 / 100;
                out[i..i + 2].copy_from_slice(&(v as i16).to_le_bytes());
                i += 2;
            }
            return out;
        }
        pos = body + len + (len & 1);
    }
    out
}

/// Spielt Töne eines Themas ab. Geht ein Abspielprogramm nicht (fehlt,
/// bricht mit Fehler ab), nimmt Janus von selbst das nächste und spielt den
/// Ton damit noch einmal.
pub struct Sounds {
    pub theme: Theme,
    /// Abspielprogramme in der Reihenfolge, in der sie versucht werden.
    pub backends: Vec<Backend>,
    current: Arc<AtomicUsize>,
    scaled: Mutex<HashMap<PathBuf, Arc<Vec<u8>>>>,
}

impl Sounds {
    /// Mit automatischer Wahl (aplay, sonst pw-play, sonst paplay).
    pub fn new(theme: Theme) -> Self {
        Sounds::with_player(theme, "auto")
    }

    /// Mit gewünschtem Abspielprogramm ("auto", "aplay", "paplay", "pw-play").
    pub fn with_player(theme: Theme, player: &str) -> Self {
        Sounds {
            theme,
            backends: Backend::order(player),
            current: Arc::new(AtomicUsize::new(0)),
            scaled: Mutex::new(HashMap::new()),
        }
    }

    /// Das Programm, das gerade benutzt wird.
    pub fn backend(&self) -> Backend {
        self.backends
            .get(self.current.load(Ordering::Relaxed))
            .cloned()
            .unwrap_or(Backend::None)
    }

    /// Spielt einen Ton, ohne zu warten. Fehlende Töne werden still übergangen.
    pub fn play(&self, key: &str) -> Result<(), BoxError> {
        let Some(file) = self.theme.files.get(key).cloned() else {
            return Ok(());
        };
        let start = self.current.load(Ordering::Relaxed);
        let jobs: Vec<PlayJob> = self
            .backends
            .iter()
            .enumerate()
            .skip(start)
            .map(|(i, b)| {
                let stdin = (*b == Backend::Aplay && self.theme.volume < 100 && is_wav(&file))
                    .then(|| self.scaled(&file))
                    .flatten();
                (i, b.clone(), stdin)
            })
            .collect();
        let volume = self.theme.volume;
        let current = Arc::clone(&self.current);
        // Im Hintergrund: abspielen, und wenn es nicht geht, das nächste
        // Programm nehmen (und es für alle weiteren Töne behalten).
        std::thread::spawn(move || {
            for (i, backend, stdin) in jobs {
                let Some(mut cmd) = backend.command(&file, volume) else {
                    continue; // Format geht damit nicht (aplay und OGG)
                };
                let ok = run_player(&mut cmd, stdin.as_deref().map(Vec::as_slice));
                if ok {
                    return;
                }
                if current
                    .compare_exchange(i, i + 1, Ordering::Relaxed, Ordering::Relaxed)
                    .is_ok()
                {
                    eprintln!(
                        "{} {} – {}",
                        janus_core::i18n::tr(
                            "Töne: Abspielprogramm geht nicht:",
                            "Sounds: player does not work:"
                        ),
                        backend.name(),
                        janus_core::i18n::tr("nehme das nächste.", "taking the next one.")
                    );
                }
            }
        });
        Ok(())
    }

    fn scaled(&self, file: &Path) -> Option<Arc<Vec<u8>>> {
        let mut cache = self.scaled.lock().ok()?;
        if let Some(d) = cache.get(file) {
            return Some(Arc::clone(d));
        }
        let data = Arc::new(scaled_wav(&std::fs::read(file).ok()?, self.theme.volume));
        cache.insert(file.to_path_buf(), Arc::clone(&data));
        Some(data)
    }
}

/// Ein Versuch: Nummer des Programms, Programm, Daten für stdin (aplay leiser).
type PlayJob = (usize, Backend, Option<Arc<Vec<u8>>>);

/// Ein Abspielprogramm laufen lassen; `true`, wenn es geklappt hat.
fn run_player(cmd: &mut Command, stdin: Option<&[u8]>) -> bool {
    use std::io::Write;
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    cmd.stdin(if stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    if let (Some(data), Some(mut pipe)) = (stdin, child.stdin.take()) {
        let _ = pipe.write_all(data);
    }
    child.wait().map(|s| s.success()).unwrap_or(false)
}

/// Ergebnis eines Probetons (für `janus --sound-test`).
pub struct PlayerTest {
    pub backend: Backend,
    pub installed: bool,
    pub ok: bool,
    /// Fehlermeldung des Programms (gekürzt).
    pub message: String,
}

/// Jedes bekannte Abspielprogramm einen Ton spielen lassen und warten.
pub fn test_players(file: &Path, volume: u8) -> Vec<PlayerTest> {
    janus_core::settings::SOUND_PLAYERS
        .iter()
        .map(|name| {
            let backend = Backend::from_name(name);
            let installed = backend.installed();
            let mut result = PlayerTest {
                backend: backend.clone(),
                installed,
                ok: false,
                message: String::new(),
            };
            if !installed {
                return result;
            }
            // Immer mit voller Datei, damit die Meldung des Programms echt ist.
            let Some(mut cmd) = backend.command(file, 100) else {
                result.message = "Format".into();
                return result;
            };
            let _ = volume;
            match cmd.stdin(Stdio::null()).stdout(Stdio::null()).output() {
                Ok(out) => {
                    result.ok = out.status.success();
                    result.message = String::from_utf8_lossy(&out.stderr)
                        .lines()
                        .next()
                        .unwrap_or("")
                        .chars()
                        .take(160)
                        .collect();
                }
                Err(e) => result.message = e.to_string(),
            }
            result
        })
        .collect()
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
        let c = Backend::Aplay.command(Path::new("/x/a.wav"), 80).unwrap();
        let args: Vec<_> = c
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args, vec!["-q", "-"]);
        let c = Backend::Custom("echo spiele".into())
            .command(f, 100)
            .unwrap();
        assert_eq!(c.get_program(), "echo");
    }

    #[test]
    fn scales_pcm16() {
        let mut wav = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        wav.extend(16u32.to_le_bytes());
        wav.extend(1u16.to_le_bytes()); // PCM
        wav.extend(1u16.to_le_bytes()); // mono
        wav.extend(8000u32.to_le_bytes());
        wav.extend(16000u32.to_le_bytes());
        wav.extend(2u16.to_le_bytes());
        wav.extend(16u16.to_le_bytes());
        wav.extend(b"data");
        wav.extend(4u32.to_le_bytes());
        wav.extend(1000i16.to_le_bytes());
        wav.extend((-2000i16).to_le_bytes());
        let out = scaled_wav(&wav, 50);
        let n = out.len();
        assert_eq!(i16::from_le_bytes([out[n - 4], out[n - 3]]), 500);
        assert_eq!(i16::from_le_bytes([out[n - 2], out[n - 1]]), -1000);
        assert_eq!(&out[..n - 4], &wav[..n - 4]);
        assert_eq!(scaled_wav(b"OggS", 50), b"OggS");
    }

    #[test]
    fn falls_back_to_the_next_player() {
        // Ein Programm, das immer scheitert, und eins, das klappt.
        let d = temp_dir("fallback");
        std::fs::write(d.join("start.wav"), b"RIFF").unwrap();
        let theme = Theme::load(&d).unwrap();
        let mut s = Sounds::with_player(theme, "auto");
        s.backends = vec![
            Backend::Custom("false".into()),
            Backend::Custom("touch".into()),
        ];
        s.play("start").unwrap();
        for _ in 0..50 {
            if s.backend() == Backend::Custom("touch".into()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(s.backend(), Backend::Custom("touch".into()));
        let _ = std::fs::remove_dir_all(&d);
    }
}

//! Einstellungen von Janus und ihre Datei `~/.config/janus/settings.ini`.
//!
//! Das Format ist absichtlich einfach und von Hand lesbar. Abschnitte,
//! Schlüssel und Werte gehen auf Deutsch und auf Englisch; geschrieben wird
//! in der Sprache der Oberfläche:
//!
//! ```ini
//! [Sprache]            ; [Speech]
//! tempo = 20           ; rate = 20
//! satzzeichen = einige ; punctuation = some
//! ```
//!
//! Unbekannte Schlüssel und Kommentare (`#`, `;`) werden ignoriert, fehlende
//! bekommen den Standardwert. So bleibt eine ältere Datei immer gültig.
//! Die frühere Datei `einstellungen.ini` wird gelesen, solange es noch keine
//! `settings.ini` gibt. Das Einstellungsfenster und Janus benutzen denselben Code.

use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeechSettings {
    /// Ausgabemodul von Speech Dispatcher (z. B. `espeak-ng`), leer = Standard.
    pub module: String,
    /// Sprache, z. B. `de`; leer = wie das System.
    pub language: String,
    /// Stimme des Moduls, leer = Standard.
    pub voice: String,
    /// -100 … 100
    pub rate: i32,
    /// -100 … 100
    pub pitch: i32,
    /// -100 … 100
    pub volume: i32,
    pub punctuation: Punctuation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Punctuation {
    None,
    Some,
    All,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrailleSettings {
    pub enabled: bool,
    /// Textcursor auf der Zeile zeigen.
    pub cursor: bool,
    /// Beschriftung vor dem Text eines Eingabefelds ("Name: Text").
    pub labels: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JanusKey {
    CapsLock,
    Insert,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Echo {
    Off,
    Chars,
    Words,
    Both,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyboardSettings {
    pub janus_key: JanusKey,
    /// Eigener Alt+Tab-Umschalter.
    pub alt_tab: bool,
    pub echo: Echo,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundSettings {
    /// Klangthema, leer = keine Klänge.
    pub theme: String,
    pub roles: crate::RoleSounds,
    /// Abspielprogramm: "auto", "aplay", "paplay" oder "pw-play".
    pub player: String,
}

/// Die Abspielprogramme für Töne, in der Reihenfolge von "automatisch".
pub const SOUND_PLAYERS: [&str; 3] = ["aplay", "pw-play", "paplay"];

/// Wert für das Abspielprogramm lesen: "auto", "aplay", "paplay", "pw-play".
pub fn parse_player(v: &str) -> String {
    match v.trim().to_lowercase().as_str() {
        "aplay" | "alsa" => "aplay",
        "paplay" | "pulseaudio" | "pulse" => "paplay",
        "pw-play" | "pwplay" | "pipewire" => "pw-play",
        _ => "auto",
    }
    .to_string()
}

fn player_text(player: &str, german: bool) -> &str {
    match player {
        "auto" | "" => {
            if german {
                "automatisch"
            } else {
                "automatic"
            }
        }
        p => p,
    }
}

/// Sprache von Janus selbst (Ansagen, Fenster, Datei).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiLanguage {
    /// Wie das System (LANG).
    Auto,
    German,
    English,
}

impl UiLanguage {
    pub fn resolve(self) -> crate::i18n::Lang {
        match self {
            UiLanguage::Auto => crate::i18n::system_language(),
            UiLanguage::German => crate::i18n::Lang::De,
            UiLanguage::English => crate::i18n::Lang::En,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneralSettings {
    /// Fenstertitel ansagen, wenn ein Programm beim Wechsel nichts meldet.
    pub window_titles: bool,
    pub wine_bridge: bool,
    /// Jedes Programm beim Öffnen gleich im Lesemodus (ganzes Fenster).
    pub browse_on_open: bool,
    /// Im Lesemodus geht der Systemfokus mit dem Lesecursor auf fokussierbare
    /// Elemente (Dateien, Tabellenzellen, Schalter), wie bei NVDA.
    pub focus_follows_browse: bool,
    pub language: UiLanguage,
}

/// Farben des Großschrift-Fensters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrintColors {
    YellowOnBlack,
    WhiteOnBlack,
    BlackOnWhite,
}

impl PrintColors {
    /// (Schrift, Hintergrund) als `#rrggbb`.
    pub fn css(self) -> (&'static str, &'static str) {
        match self {
            PrintColors::YellowOnBlack => ("#ffff00", "#000000"),
            PrintColors::WhiteOnBlack => ("#ffffff", "#000000"),
            PrintColors::BlackOnWhite => ("#000000", "#ffffff"),
        }
    }
}

/// Für Sehbehinderte: Fokusrahmen und Großschrift-Fenster.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisionSettings {
    /// Rahmen um das Element mit dem Fokus (bzw. das aktuelle Element im Lesemodus).
    pub focus_frame: bool,
    /// Farbe des Rahmens: Name (orange, gelb, rot, gruen, blau, pink) oder `#rrggbb`.
    pub frame_color: String,
    /// Breite des Rahmens in Pixeln (2 … 20).
    pub frame_width: i32,
    /// Fenster, das alles Gesprochene groß und kontrastreich zeigt.
    pub large_print: bool,
    /// Schriftgröße in Punkt (12 … 120).
    pub font_size: i32,
    pub colors: PrintColors,
}

impl VisionSettings {
    /// Rahmenfarbe als 0xRRGGBB.
    pub fn frame_rgb(&self) -> u32 {
        let c = self.frame_color.trim().to_lowercase();
        if let Some(hex) = c.strip_prefix('#') {
            if let Ok(v) = u32::from_str_radix(hex, 16) {
                if hex.len() == 6 {
                    return v;
                }
            }
        }
        match c.as_str() {
            "gelb" | "yellow" => 0xFFE000,
            "rot" | "red" => 0xFF2020,
            "gruen" | "grün" | "green" => 0x20E020,
            "blau" | "blue" => 0x2080FF,
            "pink" | "magenta" => 0xFF20C0,
            "weiss" | "weiß" | "white" => 0xFFFFFF,
            _ => 0xFF8000, // orange
        }
    }
}

/// Wine-Brücke: womit sie startet und ob sie mitschreibt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WineSettings {
    /// Wine-Programm; leer = das Wine des Programms (WINELOADER), sonst `wine`.
    pub program: String,
    /// Eigene janus-wine-bridge.exe; leer = die installierte.
    pub bridge_file: String,
    /// Meldungen der Brücke in eine Protokolldatei schreiben (zur Fehlersuche).
    pub log: bool,
    /// Fehlt die Brücke, beim ersten Windows-Programm anbieten, sie zu
    /// installieren.
    pub offer_install: bool,
}

/// Welche Spracherkennung die Spracheingabe nutzt (Janus+Strg+V schaltet um).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceEngine {
    /// Vosk: schnell und sparsam, erkennt beim Sprechen mit.
    Vosk,
    /// Whisper (whisper.cpp): genauer, braucht mehr Rechenleistung.
    Whisper,
}

impl VoiceEngine {
    pub fn name(self) -> &'static str {
        match self {
            VoiceEngine::Vosk => "Vosk",
            VoiceEngine::Whisper => "Whisper",
        }
    }

    pub fn other(self) -> VoiceEngine {
        match self {
            VoiceEngine::Vosk => VoiceEngine::Whisper,
            VoiceEngine::Whisper => VoiceEngine::Vosk,
        }
    }
}

/// Spracheingabe: Sprachbefehle (Janus+V) und Diktieren (Janus+Umschalt+V).
/// Leere Pfade = Janus sucht selbst in `~/.local/share/janus/voice`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceSettings {
    pub engine: VoiceEngine,
    /// Sprache der Erkennung ("de", "en"); leer = wie die Oberfläche.
    pub language: String,
    /// Ordner eines Vosk-Modells.
    pub vosk_model: String,
    /// libvosk.so; leer = suchen (auch im pip-Paket "vosk").
    pub vosk_library: String,
    /// whisper.cpp-Programm (whisper-cli); leer = suchen.
    pub whisper_program: String,
    /// Whisper-Modell (ggml-….bin).
    pub whisper_model: String,
    /// Aufnahme-Befehl, der rohe 16-kHz-Mono-Daten (s16le) ausgibt; leer =
    /// parec, pw-record oder arecord.
    pub recorder: String,
    /// Nach einer Sprechpause von selbst aufhören zuzuhören.
    pub stop_on_silence: bool,
    /// Höchstens so viele Sekunden zuhören (5 bis 120).
    pub max_seconds: u32,
}

/// Repository with the official Janus releases.
pub const DEFAULT_REPOSITORY: &str = "wolfruht/janus";

/// Words meaning "no repository, only look in Downloads".
const NO_REPOSITORY: [&str; 4] = ["none", "keins", "kein", "-"];

/// Reads a repository value: empty = the official one, "none"/"keins" =
/// none, otherwise "owner/name" (a github.com prefix is removed). Anything
/// else falls back to the official repository.
pub fn parse_repository(v: &str) -> String {
    let v = v.trim();
    if v.is_empty() {
        return DEFAULT_REPOSITORY.to_string();
    }
    if NO_REPOSITORY.iter().any(|w| v.eq_ignore_ascii_case(w)) {
        return String::new();
    }
    let r = v
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_start_matches("github.com/")
        .trim_end_matches('/')
        .trim_end_matches(".git");
    let ok = r.split('/').count() == 2
        && !r.starts_with('/')
        && !r.ends_with('/')
        && r.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c))
        && !r.contains("..");
    if ok {
        r.to_string()
    } else {
        DEFAULT_REPOSITORY.to_string()
    }
}

/// The text written for a repository: "none"/"keins" when there is none.
pub fn repository_text(repository: &str, german: bool) -> String {
    if repository.is_empty() {
        if german { "keins" } else { "none" }.to_string()
    } else {
        repository.to_string()
    }
}

/// Aktualisierung (`janus --update`, Startmenü „Janus aktualisieren“).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateSettings {
    /// GitHub-Repository mit den Releases, "besitzer/name"; leer = nur im
    /// Ordner Downloads suchen.
    pub repository: String,
    /// Beim Start von Janus nachsehen und eine neuere Version ansagen.
    pub check_on_start: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub speech: SpeechSettings,
    pub braille: BrailleSettings,
    pub keyboard: KeyboardSettings,
    pub sound: SoundSettings,
    pub general: GeneralSettings,
    pub vision: VisionSettings,
    pub wine: WineSettings,
    pub voice: VoiceSettings,
    pub update: UpdateSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            speech: SpeechSettings {
                module: String::new(),
                language: String::new(),
                voice: String::new(),
                rate: 0,
                pitch: 0,
                volume: 100,
                punctuation: Punctuation::Some,
            },
            braille: BrailleSettings {
                enabled: true,
                cursor: true,
                labels: true,
            },
            keyboard: KeyboardSettings {
                janus_key: JanusKey::Both,
                alt_tab: true,
                echo: Echo::Chars,
            },
            sound: SoundSettings {
                theme: "standard".into(),
                roles: crate::RoleSounds::Additional,
                player: "auto".into(),
            },
            general: GeneralSettings {
                window_titles: true,
                wine_bridge: true,
                browse_on_open: true,
                focus_follows_browse: true,
                language: UiLanguage::Auto,
            },
            vision: VisionSettings {
                focus_frame: false,
                frame_color: "orange".into(),
                frame_width: 6,
                large_print: false,
                font_size: 36,
                colors: PrintColors::YellowOnBlack,
            },
            wine: WineSettings {
                program: String::new(),
                bridge_file: String::new(),
                log: true,
                offer_install: true,
            },
            voice: VoiceSettings {
                engine: VoiceEngine::Vosk,
                language: String::new(),
                vosk_model: String::new(),
                vosk_library: String::new(),
                whisper_program: String::new(),
                whisper_model: String::new(),
                recorder: String::new(),
                stop_on_silence: true,
                max_seconds: 30,
            },
            update: UpdateSettings {
                repository: DEFAULT_REPOSITORY.to_string(),
                check_on_start: true,
            },
        }
    }
}

pub fn config_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("janus"))
}

/// Wo die Datei liegt: `$XDG_CONFIG_HOME/janus/settings.ini`, sonst
/// `~/.config/janus/settings.ini`.
pub fn path() -> Option<PathBuf> {
    Some(config_dir()?.join("settings.ini"))
}

/// Die frühere Datei (bis Janus 0.9.7).
pub fn old_path() -> Option<PathBuf> {
    Some(config_dir()?.join("einstellungen.ini"))
}

fn yes(v: &str) -> Option<bool> {
    match v.to_lowercase().as_str() {
        "ja" | "an" | "1" | "true" | "yes" | "on" => Some(true),
        "nein" | "aus" | "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn yn(b: bool) -> &'static str {
    if b {
        "ja"
    } else {
        "nein"
    }
}

fn number(v: &str, lo: i32, hi: i32) -> Option<i32> {
    v.parse::<i32>().ok().map(|n| n.clamp(lo, hi))
}

impl Settings {
    /// Spracheinstellungen, wie sie an die Sprachausgabe gehen: Ist keine
    /// Sprache fest eingestellt, spricht Janus in der Sprache der Oberfläche.
    pub fn effective_speech(&self) -> SpeechSettings {
        let mut s = self.speech.clone();
        if s.language.trim().is_empty() {
            s.language = match self.general.language.resolve() {
                crate::i18n::Lang::De => "de".into(),
                crate::i18n::Lang::En => "en".into(),
            };
        }
        s
    }

    /// Liest die Datei; fehlt sie oder ist sie unlesbar: Standardwerte.
    pub fn load() -> Settings {
        path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .or_else(|| old_path().and_then(|p| std::fs::read_to_string(p).ok()))
            .map(|t| Settings::parse(&t))
            .unwrap_or_default()
    }

    /// Schreibt die Datei (legt den Ordner an).
    pub fn save(&self) -> std::io::Result<PathBuf> {
        let p = path().ok_or_else(|| std::io::Error::other("HOME ist nicht gesetzt"))?;
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Erst in eine Nebendatei, dann umbenennen: Janus liest nie eine halbe Datei.
        let tmp = p.with_extension("ini.neu");
        std::fs::write(&tmp, self.to_text())?;
        std::fs::rename(&tmp, &p)?;
        // Die alte Datei ist jetzt übernommen.
        if let Some(old) = old_path() {
            let _ = std::fs::remove_file(old);
        }
        Ok(p)
    }

    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        let mut section = "";
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = match name.trim().to_lowercase().as_str() {
                    "sprache" | "speech" => "speech",
                    "braille" => "braille",
                    "tastatur" | "keyboard" => "keyboard",
                    "klang" | "sound" | "sounds" => "sound",
                    "allgemein" | "general" => "general",
                    "sehen" | "vision" => "vision",
                    "wine" => "wine",
                    "spracheingabe" | "voice" | "voice input" => "voice",
                    "aktualisierung" | "update" => "update",
                    _ => "",
                };
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let k = k.trim().to_lowercase();
            // Kommentar am Zeilenende erlauben: "tempo = 20 ; schnell"
            let v = v.split(" ;").next().unwrap_or(v).trim();
            let low = v.to_lowercase();
            match (section, k.as_str()) {
                ("speech", "modul" | "module") => s.speech.module = v.into(),
                ("speech", "sprache" | "language") => s.speech.language = v.into(),
                ("speech", "stimme" | "voice") => s.speech.voice = v.into(),
                ("speech", "tempo" | "rate") => {
                    s.speech.rate = number(v, -100, 100).unwrap_or(s.speech.rate)
                }
                ("speech", "tonhoehe" | "tonhöhe" | "pitch") => {
                    s.speech.pitch = number(v, -100, 100).unwrap_or(s.speech.pitch)
                }
                ("speech", "lautstaerke" | "lautstärke" | "volume") => {
                    s.speech.volume = number(v, -100, 100).unwrap_or(s.speech.volume)
                }
                ("speech", "satzzeichen" | "punctuation") => {
                    s.speech.punctuation = match low.as_str() {
                        "keine" | "none" => Punctuation::None,
                        "alle" | "all" => Punctuation::All,
                        _ => Punctuation::Some,
                    }
                }
                ("braille", "aktiv" | "enabled") => s.braille.enabled = yes(v).unwrap_or(true),
                ("braille", "cursor") => s.braille.cursor = yes(v).unwrap_or(true),
                ("braille", "beschriftung" | "labels") => s.braille.labels = yes(v).unwrap_or(true),
                ("keyboard", "janus_taste" | "janus_key") => {
                    s.keyboard.janus_key = match low.as_str() {
                        "feststell" | "feststelltaste" | "capslock" | "caps_lock" => {
                            JanusKey::CapsLock
                        }
                        "einfuegen" | "einfügen" | "insert" => JanusKey::Insert,
                        _ => JanusKey::Both,
                    }
                }
                ("keyboard", "alt_tab") => s.keyboard.alt_tab = yes(v).unwrap_or(true),
                ("keyboard", "echo") => {
                    s.keyboard.echo = match low.as_str() {
                        "nichts" | "aus" | "off" | "none" => Echo::Off,
                        "woerter" | "wörter" | "words" => Echo::Words,
                        "beides" | "both" => Echo::Both,
                        _ => Echo::Chars,
                    }
                }
                ("sound", "thema" | "theme") => s.sound.theme = v.into(),
                ("sound", "abspielprogramm" | "player") => s.sound.player = parse_player(v),
                ("sound", "rollentoene" | "rollentöne" | "role_sounds") => {
                    s.sound.roles = match low.as_str() {
                        "aus" | "off" => crate::RoleSounds::Off,
                        "statt" | "ersetzen" | "instead" => crate::RoleSounds::Instead,
                        _ => crate::RoleSounds::Additional,
                    }
                }
                ("general", "fenstertitel" | "window_titles") => {
                    s.general.window_titles = yes(v).unwrap_or(true)
                }
                ("general", "wine_bruecke" | "wine_brücke" | "wine_bridge") => {
                    s.general.wine_bridge = yes(v).unwrap_or(true)
                }
                (
                    "general",
                    "lesemodus_beim_oeffnen" | "lesemodus_beim_öffnen" | "browse_on_open",
                ) => s.general.browse_on_open = yes(v).unwrap_or(true),
                ("general", "fokus_folgt_lesecursor" | "focus_follows_browse") => {
                    s.general.focus_follows_browse = yes(v).unwrap_or(true)
                }
                ("general", "oberflaeche" | "oberfläche" | "interface_language") => {
                    s.general.language = match low.as_str() {
                        "deutsch" | "german" | "de" => UiLanguage::German,
                        "englisch" | "english" | "en" => UiLanguage::English,
                        _ => UiLanguage::Auto,
                    }
                }
                ("vision", "fokusrahmen" | "focus_frame") => {
                    s.vision.focus_frame = yes(v).unwrap_or(false)
                }
                ("vision", "rahmenfarbe" | "frame_color") => s.vision.frame_color = v.into(),
                ("vision", "rahmenbreite" | "frame_width") => {
                    s.vision.frame_width = number(v, 2, 20).unwrap_or(s.vision.frame_width)
                }
                ("vision", "grossschrift" | "großschrift" | "large_print") => {
                    s.vision.large_print = yes(v).unwrap_or(false)
                }
                ("vision", "schriftgroesse" | "schriftgröße" | "font_size") => {
                    s.vision.font_size = number(v, 12, 120).unwrap_or(s.vision.font_size)
                }
                ("vision", "farben" | "colors") => {
                    s.vision.colors = match low.as_str() {
                        "weiss-auf-schwarz" | "weiß-auf-schwarz" | "white-on-black" => {
                            PrintColors::WhiteOnBlack
                        }
                        "schwarz-auf-weiss" | "schwarz-auf-weiß" | "black-on-white" => {
                            PrintColors::BlackOnWhite
                        }
                        _ => PrintColors::YellowOnBlack,
                    }
                }
                ("wine", "programm" | "program") => s.wine.program = v.into(),
                ("wine", "bruecken_datei" | "brücken_datei" | "bridge_file") => {
                    s.wine.bridge_file = v.into()
                }
                ("wine", "protokoll" | "log") => s.wine.log = yes(v).unwrap_or(true),
                ("wine", "installation_anbieten" | "offer_install") => {
                    s.wine.offer_install = yes(v).unwrap_or(true)
                }
                ("update", "repository" | "repositorium") => {
                    s.update.repository = parse_repository(v);
                }
                ("update", "beim_start_pruefen" | "beim_start_prüfen" | "check_on_start") => {
                    s.update.check_on_start = yes(v).unwrap_or(true)
                }
                ("voice", "erkennung" | "engine") => {
                    s.voice.engine = match low.as_str() {
                        "whisper" => VoiceEngine::Whisper,
                        _ => VoiceEngine::Vosk,
                    }
                }
                ("voice", "sprache" | "language") => s.voice.language = low.clone(),
                ("voice", "vosk_modell" | "vosk_model") => s.voice.vosk_model = v.into(),
                ("voice", "vosk_bibliothek" | "vosk_library") => s.voice.vosk_library = v.into(),
                ("voice", "whisper_programm" | "whisper_program") => {
                    s.voice.whisper_program = v.into()
                }
                ("voice", "whisper_modell" | "whisper_model") => s.voice.whisper_model = v.into(),
                ("voice", "aufnahme" | "recorder") => s.voice.recorder = v.into(),
                ("voice", "bei_stille_aufhoeren" | "bei_stille_aufhören" | "stop_on_silence") => {
                    s.voice.stop_on_silence = yes(v).unwrap_or(true)
                }
                ("voice", "hoechstdauer" | "höchstdauer" | "max_seconds") => {
                    if let Ok(n) = v.parse::<u32>() {
                        s.voice.max_seconds = n.clamp(5, 120);
                    }
                }
                _ => {} // unbekannt: ignorieren
            }
        }
        s
    }

    /// Datei-Text in der aktuellen Sprache der Oberfläche.
    pub fn to_text(&self) -> String {
        match crate::i18n::language() {
            crate::i18n::Lang::De => self.to_text_de(),
            crate::i18n::Lang::En => self.to_text_en(),
        }
    }

    fn to_text_en(&self) -> String {
        let p = &self.speech;
        let yn = |b: bool| if b { "yes" } else { "no" };
        let punct = match p.punctuation {
            Punctuation::None => "none",
            Punctuation::Some => "some",
            Punctuation::All => "all",
        };
        let key = match self.keyboard.janus_key {
            JanusKey::CapsLock => "capslock",
            JanusKey::Insert => "insert",
            JanusKey::Both => "both",
        };
        let echo = match self.keyboard.echo {
            Echo::Off => "off",
            Echo::Chars => "chars",
            Echo::Words => "words",
            Echo::Both => "both",
        };
        let roles = match self.sound.roles {
            crate::RoleSounds::Off => "off",
            crate::RoleSounds::Additional => "additional",
            crate::RoleSounds::Instead => "instead",
        };
        let player = player_text(&self.sound.player, false);
        let lang = match self.general.language {
            UiLanguage::Auto => "auto",
            UiLanguage::German => "german",
            UiLanguage::English => "english",
        };
        let text = format!(
            "# Janus settings. Janus applies changes immediately.\n\
             # Edit with the settings window (Janus+J) or by hand.\n\
             \n\
             [Speech]\n\
             # Speech Dispatcher output module, e.g. espeak-ng; empty = default\n\
             module = {}\n\
             # e.g. en, de; empty = same as the system\n\
             language = {}\n\
             # empty = default voice of the module\n\
             voice = {}\n\
             # rate, pitch, volume: -100 to 100\n\
             rate = {}\n\
             pitch = {}\n\
             volume = {}\n\
             # none, some, all\n\
             punctuation = {punct}\n\
             \n\
             [Braille]\n\
             enabled = {}\n\
             # show the text cursor on the display\n\
             cursor = {}\n\
             # show the label before the text of an edit field\n\
             labels = {}\n\
             \n\
             [Keyboard]\n\
             # capslock, insert, both\n\
             janus_key = {key}\n\
             # own window switcher with announcements\n\
             alt_tab = {}\n\
             # typing echo: off, chars, words, both\n\
             echo = {echo}\n\
             \n\
             [Sound]\n\
             # name of the sound theme; empty = no sounds\n\
             theme = {}\n\
             # off, additional, instead (sound instead of role name)\n\
             role_sounds = {roles}\n\
             # program that plays the sounds: automatic (aplay, else pw-play, else paplay),\n\
             # aplay (ALSA), pw-play (PipeWire), paplay (PulseAudio)\n\
             player = {player}\n\
             \n\
             [General]\n\
             # announce the window title when a program reports nothing on switching\n\
             window_titles = {}\n\
             # read Windows programs in Wine\n\
             wine_bridge = {}\n\
             # start every program in browse mode (whole window)\n\
             browse_on_open = {}\n\
             # browse mode: the system focus follows the browse cursor\n\
             focus_follows_browse = {}\n\
             # language of Janus: auto, german, english\n\
             interface_language = {lang}\n",
            p.module,
            p.language,
            p.voice,
            p.rate,
            p.pitch,
            p.volume,
            yn(self.braille.enabled),
            yn(self.braille.cursor),
            yn(self.braille.labels),
            yn(self.keyboard.alt_tab),
            self.sound.theme,
            yn(self.general.window_titles),
            yn(self.general.wine_bridge),
            yn(self.general.browse_on_open),
            yn(self.general.focus_follows_browse),
        );
        let v = &self.vision;
        let colors = match v.colors {
            PrintColors::YellowOnBlack => "yellow-on-black",
            PrintColors::WhiteOnBlack => "white-on-black",
            PrintColors::BlackOnWhite => "black-on-white",
        };
        text + &format!(
            "\n\
             [Vision]\n\
             # frame around the focused element\n\
             focus_frame = {}\n\
             # orange, yellow, red, green, blue, pink, white or #rrggbb\n\
             frame_color = {}\n\
             # width in pixels, 2 to 20\n\
             frame_width = {}\n\
             # window showing everything spoken in large print\n\
             large_print = {}\n\
             # font size in points, 12 to 120\n\
             font_size = {}\n\
             # yellow-on-black, white-on-black, black-on-white\n\
             colors = {colors}\n\
             \n\
             [Wine]\n\
             # Wine program; empty = the program's own Wine, otherwise wine\n\
             program = {}\n\
             # own janus-wine-bridge.exe; empty = the installed one\n\
             bridge_file = {}\n\
             # write a log of the bridge (for troubleshooting)\n\
             log = {}\n\
             # bridge missing: offer to install it when a Windows program opens\n\
             offer_install = {}\n\
             \n\
             [Voice]\n\
             # vosk (fast) or whisper (more accurate); Janus+Ctrl+V switches\n\
             engine = {}\n\
             # language of the recognition, e.g. de or en; empty = like Janus\n\
             language = {}\n\
             # folder of a Vosk model; empty = search in ~/.local/share/janus/voice\n\
             vosk_model = {}\n\
             # libvosk.so; empty = search\n\
             vosk_library = {}\n\
             # whisper.cpp program (whisper-cli); empty = search\n\
             whisper_program = {}\n\
             # Whisper model (ggml-....bin); empty = search\n\
             whisper_model = {}\n\
             # recording command (raw 16 kHz mono s16le); empty = parec, pw-record or arecord\n\
             recorder = {}\n\
             # stop listening by itself after a pause in speaking\n\
             stop_on_silence = {}\n\
             # listen at most this many seconds, 5 to 120\n\
             max_seconds = {}\n\
             \n\
             [Update]\n\
             # GitHub repository with the releases (owner/name); none = only look in Downloads\n\
             repository = {}\n\
             # check for a newer version when Janus starts\n\
             check_on_start = {}\n",
            yn(v.focus_frame),
            v.frame_color,
            v.frame_width,
            yn(v.large_print),
            v.font_size,
            self.wine.program,
            self.wine.bridge_file,
            yn(self.wine.log),
            yn(self.wine.offer_install),
            self.voice.engine.name().to_lowercase(),
            self.voice.language,
            self.voice.vosk_model,
            self.voice.vosk_library,
            self.voice.whisper_program,
            self.voice.whisper_model,
            self.voice.recorder,
            yn(self.voice.stop_on_silence),
            self.voice.max_seconds,
            repository_text(&self.update.repository, false),
            yn(self.update.check_on_start),
        )
    }

    fn to_text_de(&self) -> String {
        let p = &self.speech;
        let punct = match p.punctuation {
            Punctuation::None => "keine",
            Punctuation::Some => "einige",
            Punctuation::All => "alle",
        };
        let key = match self.keyboard.janus_key {
            JanusKey::CapsLock => "feststell",
            JanusKey::Insert => "einfuegen",
            JanusKey::Both => "beide",
        };
        let echo = match self.keyboard.echo {
            Echo::Off => "nichts",
            Echo::Chars => "zeichen",
            Echo::Words => "woerter",
            Echo::Both => "beides",
        };
        let roles = match self.sound.roles {
            crate::RoleSounds::Off => "aus",
            crate::RoleSounds::Additional => "zusaetzlich",
            crate::RoleSounds::Instead => "statt",
        };
        let player = player_text(&self.sound.player, true);
        let lang = match self.general.language {
            UiLanguage::Auto => "automatisch",
            UiLanguage::German => "deutsch",
            UiLanguage::English => "englisch",
        };
        let text = format!(
            "# Einstellungen von Janus. Janus übernimmt Änderungen sofort.\n\
             # Bearbeiten mit dem Einstellungsfenster (Janus+J) oder von Hand.\n\
             \n\
             [Sprache]\n\
             # Ausgabemodul von Speech Dispatcher, z. B. espeak-ng; leer = Standard\n\
             modul = {}\n\
             # z. B. de, en; leer = wie das System\n\
             sprache = {}\n\
             # leer = Standardstimme des Moduls\n\
             stimme = {}\n\
             # Tempo, Tonhöhe, Lautstärke: -100 bis 100\n\
             tempo = {}\n\
             tonhoehe = {}\n\
             lautstaerke = {}\n\
             # keine, einige, alle\n\
             satzzeichen = {punct}\n\
             \n\
             [Braille]\n\
             aktiv = {}\n\
             # Textcursor auf der Zeile zeigen\n\
             cursor = {}\n\
             # Beschriftung vor dem Text eines Eingabefelds\n\
             beschriftung = {}\n\
             \n\
             [Tastatur]\n\
             # feststell, einfuegen, beide\n\
             janus_taste = {key}\n\
             # eigener Fensterumschalter mit Ansage\n\
             alt_tab = {}\n\
             # Tastaturecho: nichts, zeichen, woerter, beides\n\
             echo = {echo}\n\
             \n\
             [Klang]\n\
             # Name des Klangthemas; leer = keine Klänge\n\
             thema = {}\n\
             # aus, zusaetzlich, statt (Ton statt Rollenname)\n\
             rollentoene = {roles}\n\
             # Abspielprogramm für die Töne: automatisch (aplay, sonst pw-play, sonst paplay),\n\
             # aplay (ALSA), pw-play (PipeWire), paplay (PulseAudio)\n\
             abspielprogramm = {player}\n\
             \n\
             [Allgemein]\n\
             # Fenstertitel ansagen, wenn ein Programm beim Wechsel nichts meldet\n\
             fenstertitel = {}\n\
             # Windows-Programme in Wine lesen\n\
             wine_bruecke = {}\n\
             # jedes Programm gleich im Lesemodus öffnen (ganzes Fenster)\n\
             lesemodus_beim_oeffnen = {}\n\
             # Lesemodus: der Systemfokus folgt dem Lesecursor\n\
             fokus_folgt_lesecursor = {}\n\
             # Sprache von Janus: automatisch, deutsch, englisch\n\
             oberflaeche = {lang}\n",
            p.module,
            p.language,
            p.voice,
            p.rate,
            p.pitch,
            p.volume,
            yn(self.braille.enabled),
            yn(self.braille.cursor),
            yn(self.braille.labels),
            yn(self.keyboard.alt_tab),
            self.sound.theme,
            yn(self.general.window_titles),
            yn(self.general.wine_bridge),
            yn(self.general.browse_on_open),
            yn(self.general.focus_follows_browse),
        );
        let v = &self.vision;
        let colors = match v.colors {
            PrintColors::YellowOnBlack => "gelb-auf-schwarz",
            PrintColors::WhiteOnBlack => "weiss-auf-schwarz",
            PrintColors::BlackOnWhite => "schwarz-auf-weiss",
        };
        text + &format!(
            "\n\
             [Sehen]\n\
             # Rahmen um das Element mit dem Fokus\n\
             fokusrahmen = {}\n\
             # orange, gelb, rot, gruen, blau, pink, weiss oder #rrggbb\n\
             rahmenfarbe = {}\n\
             # Breite in Pixeln, 2 bis 20\n\
             rahmenbreite = {}\n\
             # Fenster, das alles Gesprochene groß zeigt\n\
             grossschrift = {}\n\
             # Schriftgröße in Punkt, 12 bis 120\n\
             schriftgroesse = {}\n\
             # gelb-auf-schwarz, weiss-auf-schwarz, schwarz-auf-weiss\n\
             farben = {colors}\n\
             \n\
             [Wine]\n\
             # Wine-Programm; leer = das Wine des Programms, sonst wine\n\
             programm = {}\n\
             # eigene janus-wine-bridge.exe; leer = die installierte\n\
             bruecken_datei = {}\n\
             # Protokoll der Brücke schreiben (zur Fehlersuche)\n\
             protokoll = {}\n\
             # Brücke fehlt: beim ersten Windows-Programm anbieten, sie zu installieren\n\
             installation_anbieten = {}\n\
             \n\
             [Spracheingabe]\n\
             # vosk (schnell) oder whisper (genauer); Janus+Strg+V schaltet um\n\
             erkennung = {}\n\
             # Sprache der Erkennung, z. B. de oder en; leer = wie Janus\n\
             sprache = {}\n\
             # Ordner eines Vosk-Modells; leer = in ~/.local/share/janus/voice suchen\n\
             vosk_modell = {}\n\
             # libvosk.so; leer = suchen\n\
             vosk_bibliothek = {}\n\
             # whisper.cpp-Programm (whisper-cli); leer = suchen\n\
             whisper_programm = {}\n\
             # Whisper-Modell (ggml-....bin); leer = suchen\n\
             whisper_modell = {}\n\
             # Aufnahme-Befehl (roh, 16 kHz, mono, s16le); leer = parec, pw-record oder arecord\n\
             aufnahme = {}\n\
             # nach einer Sprechpause von selbst aufhören zuzuhören\n\
             bei_stille_aufhoeren = {}\n\
             # höchstens so viele Sekunden zuhören, 5 bis 120\n\
             hoechstdauer = {}\n\
             \n\
             [Aktualisierung]\n\
             # GitHub-Repository mit den Releases (besitzer/name); keins = nur in Downloads suchen\n\
             repository = {}\n\
             # beim Start von Janus nach einer neueren Version sehen\n\
             beim_start_pruefen = {}\n",
            yn(v.focus_frame),
            v.frame_color,
            v.frame_width,
            yn(v.large_print),
            v.font_size,
            self.wine.program,
            self.wine.bridge_file,
            yn(self.wine.log),
            yn(self.wine.offer_install),
            self.voice.engine.name().to_lowercase(),
            self.voice.language,
            self.voice.vosk_model,
            self.voice.vosk_library,
            self.voice.whisper_program,
            self.voice.whisper_model,
            self.voice.recorder,
            yn(self.voice.stop_on_silence),
            self.voice.max_seconds,
            repository_text(&self.update.repository, true),
            yn(self.update.check_on_start),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repository_values() {
        assert_eq!(parse_repository(""), "wolfruht/janus");
        assert_eq!(parse_repository("keins"), "");
        assert_eq!(parse_repository("None"), "");
        assert_eq!(
            parse_repository("https://github.com/anna/janus/"),
            "anna/janus"
        );
        assert_eq!(parse_repository("github.com/anna/janus.git"), "anna/janus");
        assert_eq!(parse_repository("a/b/c"), "wolfruht/janus");
        assert_eq!(parse_repository("../x"), "wolfruht/janus");
        assert_eq!(repository_text("", true), "keins");
        assert_eq!(repository_text("", false), "none");
        // no repository survives saving and loading
        let mut s = Settings::default();
        s.update.repository.clear();
        for german in [true, false] {
            let text = if german {
                s.to_text_de()
            } else {
                s.to_text_en()
            };
            assert_eq!(Settings::parse(&text).update.repository, "");
        }
        assert_eq!(Settings::parse("").update.repository, "wolfruht/janus");
    }

    #[test]
    fn round_trip() {
        let mut s = Settings::default();
        s.speech.module = "espeak-ng".into();
        s.speech.rate = 35;
        s.speech.punctuation = Punctuation::All;
        s.braille.labels = false;
        s.keyboard.janus_key = JanusKey::Insert;
        s.keyboard.echo = Echo::Words;
        s.sound.roles = crate::RoleSounds::Instead;
        s.sound.player = "aplay".into();
        s.general.window_titles = false;
        s.general.browse_on_open = true;
        s.general.focus_follows_browse = false;
        s.vision.focus_frame = true;
        s.vision.frame_color = "#00ff00".into();
        s.vision.frame_width = 9;
        s.vision.large_print = true;
        s.vision.font_size = 48;
        s.vision.colors = PrintColors::BlackOnWhite;
        s.wine.program = "/opt/wine-staging/bin/wine".into();
        s.wine.bridge_file = "/home/w/janus-wine-bridge.exe".into();
        s.wine.log = false;
        s.general.language = UiLanguage::English;
        s.wine.offer_install = false;
        s.update.repository = "wolfram/janus".into();
        s.update.check_on_start = false;
        s.voice.engine = VoiceEngine::Whisper;
        s.voice.language = "de".into();
        s.voice.vosk_model = "/home/w/vosk-model-small-de-0.15".into();
        s.voice.whisper_model = "/home/w/ggml-base.bin".into();
        s.voice.recorder = "arecord -q -f S16_LE -r 16000 -c 1 -t raw".into();
        s.voice.stop_on_silence = false;
        s.voice.max_seconds = 60;
        assert_eq!(Settings::parse(&s.to_text_de()), s);
        assert_eq!(Settings::parse(&s.to_text_en()), s);
        let (en, de) = (s.to_text_en(), s.to_text_de());
        assert!(en.contains("[Speech]") && en.contains("\nmodule = espeak-ng\n"));
        assert!(de.contains("[Sprache]") && de.contains("\nmodul = espeak-ng\n"));
    }

    #[test]
    fn tolerant() {
        let s = Settings::parse(
            "# Kommentar\n[sprache]\nTempo = 500\nunbekannt = x\nkaputt\n[Braille]\naktiv = nein\n",
        );
        assert_eq!(s.speech.rate, 100); // begrenzt
        assert!(!s.braille.enabled);
        assert_eq!(s.speech.volume, 100); // Standard
        assert_eq!(Settings::parse(""), Settings::default());
    }
}

//! Tastatureingabe über die Konsole: Befehle werden als Zeilen eingegeben.
//! Die echte globale Tastatur ist `janus_linux::evdev` (Option `--tastatur`).
//!
//! Mit `#` davor lassen sich auch echte Tasten nachspielen, genau so, als
//! kämen sie von der Tastatur, z. B. `#h`, `#shift+h`, `#janus+space`,
//! `#down`, `#enter`, `#esc`. `janus` steht für die Feststelltaste.

use crate::sim::{AppKey, SimBackend};
use janus_core::keys::code;
use janus_core::platform::{BoxError, InputSource};
use janus_core::{Command, Input, KeyEvent};
use std::io::BufRead;
use std::sync::mpsc::Sender;

pub const HELP: &str = "\
Janus-Befehle (Eingabe + Enter):
  f   Fokus vorlesen            (NVDA: Einfg+Tab)
  t   Fenstertitel vorlesen      (NVDA: Einfg+T)
  n   nächstes Objekt            (NVDA: Einfg+Num6)
  v   voriges Objekt             (NVDA: Einfg+Num4)
  e   Elternobjekt               (NVDA: Einfg+Num8)
  k   erstes Kindobjekt          (NVDA: Einfg+Num2)
  z   Navigator zum Fokus
  a   Navigatorobjekt aktivieren (NVDA: Einfg+Num-Enter)
  s   Sprache stoppen            (Strg)
  <   >   Braillezeile zurück/weiter blättern
Tasten an die Anwendung (nur Simulation):
  tab, stab (Umschalt+Tab), leer (Leertaste), alttab
Echte Tasten nachspielen (wie von der Tastatur, auch für den Lesemodus):
  #down  #up  #h  #shift+h  #k  #f  #e  #2  #enter  #tab  #esc
  #janus+space (Lese-/Fokusmodus)   #janus+tab   #janus+h (Hilfe)
  q   beenden,  h  Hilfe";

/// Hilfe für die Befehle im Terminal, englisch.
pub const HELP_EN: &str = "\
Janus commands (type + Enter):
  f   read focus                (NVDA: Insert+Tab)
  t   read window title          (NVDA: Insert+T)
  n   next object                (NVDA: Insert+Num6)
  v   previous object            (NVDA: Insert+Num4)
  e   parent object              (NVDA: Insert+Num8)
  k   first child object         (NVDA: Insert+Num2)
  z   navigator to the focus
  a   activate navigator object  (NVDA: Insert+Num-Enter)
  s   stop speech                (Ctrl)
  <   >   scroll the braille display back/forward
Keys to the application (simulation only):
  tab, stab (Shift+Tab), space, alttab
Replay real keys (like from the keyboard, also for browse mode):
  #down  #up  #h  #shift+h  #k  #f  #e  #2  #enter  #tab  #esc
  #janus+space (browse/focus mode)   #janus+tab   #janus+h (help)
  q   quit,  h  help";

/// Hilfe in der Sprache von Janus.
pub fn help() -> &'static str {
    janus_core::i18n::tr(HELP, HELP_EN)
}

/// Eine Zeile der Fernsteuerung (`janus --remote`, `janus --send`): ein
/// Befehl als Wort, echte Tasten mit `#` oder `say Text`.
#[derive(Debug, PartialEq, Eq)]
pub enum Remote {
    Command(Command),
    Keys(Vec<(u16, i32)>),
    Say(String),
    Help,
    Unknown,
}

/// Befehle der Fernsteuerung: englisch und deutsch (mit und ohne Umlaut).
const REMOTE_WORDS: &[(&[&str], Command)] = &[
    (&["title", "titel"], Command::ReadTitle),
    (&["focus", "fokus"], Command::ReadFocus),
    (&["line", "zeile"], Command::ReadLine),
    (
        &["next", "weiter", "nächstes", "naechstes"],
        Command::NextObject,
    ),
    (
        &["previous", "prev", "back", "zurück", "zurueck", "voriges"],
        Command::PrevObject,
    ),
    (&["parent", "eltern"], Command::ParentObject),
    (&["child", "kind"], Command::FirstChildObject),
    (
        &["navigator", "to-focus", "zum-fokus"],
        Command::NavigatorToFocus,
    ),
    (
        &["click", "activate", "klicken", "aktivieren"],
        Command::Activate,
    ),
    (&["stop", "stopp", "ruhe"], Command::StopSpeech),
    (&["time", "uhrzeit", "zeit"], Command::AnnounceTime),
    (&["date", "datum"], Command::AnnounceDate),
    (&["where", "position", "wo"], Command::ReportLocation),
    (
        &["browse", "browse-mode", "lesemodus"],
        Command::ToggleBrowseMode,
    ),
    (
        &[
            "read-all",
            "say-all",
            "alles",
            "alles-lesen",
            "alles-vorlesen",
        ],
        Command::ForceBrowseMode,
    ),
    (&["region", "bereich"], Command::RegionBrowseMode),
    (&["refresh", "aktualisieren"], Command::RefreshBuffer),
    (
        &["keys", "tasten", "janus-help", "janus-hilfe"],
        Command::Help,
    ),
    (&["keyboard-help", "tastaturhilfe"], Command::ToggleKeyHelp),
    (
        &["context-help", "kontexthilfe", "what", "was"],
        Command::ContextHelp,
    ),
    (&["settings", "einstellungen"], Command::OpenSettings),
    (&["exercises", "übungen", "uebungen"], Command::Tutorial),
    (
        &[
            "browse-on-open",
            "lesemodus-beim-öffnen",
            "lesemodus-beim-oeffnen",
        ],
        Command::ToggleBrowseOnOpen,
    ),
    (&["voice", "sprachbefehl"], Command::VoiceCommand),
    (&["dictate", "diktieren"], Command::Dictate),
    (
        &["switch-voice", "erkennung", "erkennung-wechseln"],
        Command::SwitchVoiceEngine,
    ),
    (
        &["braille-forward", "braille-weiter"],
        Command::BrailleScrollForward,
    ),
    (
        &["braille-back", "braille-zurück", "braille-zurueck"],
        Command::BrailleScrollBack,
    ),
    (&["quit-janus", "janus-beenden"], Command::QuitJanus),
    (
        &["reload-extensions", "erweiterungen-neu-laden"],
        Command::ReloadExtensions,
    ),
];

/// Längster erlaubter Text für `say`.
pub const SAY_MAX: usize = 2000;

pub fn parse_remote(line: &str) -> Remote {
    let t = line.trim();
    if t.is_empty() {
        return Remote::Unknown;
    }
    if let Some(spec) = t.strip_prefix('#') {
        return parse_combo(spec).map_or(Remote::Unknown, Remote::Keys);
    }
    let lower = t.to_lowercase();
    for prefix in ["say ", "sag ", "sage "] {
        if lower.starts_with(prefix) {
            let text: String = t[prefix.len()..].trim().chars().take(SAY_MAX).collect();
            return if text.is_empty() {
                Remote::Unknown
            } else {
                Remote::Say(text)
            };
        }
    }
    // "read all" = "read-all"
    let word = lower.split_whitespace().collect::<Vec<_>>().join("-");
    if matches!(word.as_str(), "help" | "hilfe" | "?" | "h") {
        return Remote::Help;
    }
    if let Some((_, c)) = REMOTE_WORDS
        .iter()
        .find(|(w, _)| w.contains(&word.as_str()))
    {
        return Remote::Command(*c);
    }
    // Die kurzen Buchstaben der Konsole gehen auch (f, t, n, v …).
    match parse(&word) {
        Key::Janus(c) => Remote::Command(c),
        _ => Remote::Unknown,
    }
}

/// Hilfe der Fernsteuerung in der Sprache der Oberfläche.
pub fn remote_help() -> &'static str {
    janus_core::i18n::tr(
        "Fernsteuerung von Janus. Ein Befehl pro Zeile:
  titel, fokus, zeile, weiter, zurück, eltern, kind, klicken, stopp
  uhrzeit, datum, wo (Position), lesemodus, alles (alles vorlesen),
  bereich, aktualisieren, tasten (Tastenhilfe), tastaturhilfe,
  kontexthilfe, einstellungen, übungen, lesemodus beim öffnen,
  sprachbefehl, diktieren, erkennung (Vosk/Whisper wechseln),
  braille weiter, braille zurück, janus beenden
  sag TEXT          Janus spricht den Text
  #TASTEN           echte Tasten drücken, z. B. #tab, #enter, #alt+f4,
                    #ctrl+l, #janus+t, #janus+space, #down
  Englische Wörter gehen auch (title, focus, time, read all …).
  hilfe             diese Hilfe;  q oder Strg+D beendet die Fernsteuerung",
        "Remote control for Janus. One command per line:
  title, focus, line, next, previous, parent, child, click, stop
  time, date, where (position), browse, read all, region, refresh,
  keys (key help), keyboard help, context help, settings, exercises,
  browse on open, voice, dictate, switch voice (Vosk/Whisper),
  braille forward, braille back, quit janus
  say TEXT          Janus speaks the text
  #KEYS             press real keys, e.g. #tab, #enter, #alt+f4,
                    #ctrl+l, #janus+t, #janus+space, #down
  German words work too (titel, fokus, uhrzeit, alles vorlesen …).
  help              this help;  q or Ctrl+D ends the remote control",
    )
}

/// Ergebnis der Übersetzung einer Eingabezeile.
#[derive(Debug, PartialEq, Eq)]
pub enum Key {
    Janus(Command),
    /// Tastenfolge (Code, gedrückt/losgelassen).
    Raw(Vec<(u16, i32)>),
    App(AppKey),
    Help,
    Quit,
    Unknown,
}

/// `janus+shift+h` → Modifier drücken, Taste drücken und loslassen, Modifier loslassen.
pub fn parse_combo(spec: &str) -> Option<Vec<(u16, i32)>> {
    let parts: Vec<&str> = spec
        .split('+')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let (last, mods) = parts.split_last()?;
    let mut codes = Vec::new();
    for m in mods {
        codes.push(match m.to_lowercase().as_str() {
            "janus" => code::CAPSLOCK,
            other => code::from_name(other)?,
        });
    }
    let key = code::from_name(last)?;
    let mut seq: Vec<(u16, i32)> = codes.iter().map(|&c| (c, 1)).collect();
    seq.push((key, 1));
    seq.push((key, 0));
    seq.extend(codes.iter().rev().map(|&c| (c, 0)));
    Some(seq)
}

pub fn parse(line: &str) -> Key {
    let t = line.trim();
    if let Some(spec) = t.strip_prefix('#') {
        return parse_combo(spec).map_or(Key::Unknown, Key::Raw);
    }
    match t.to_lowercase().as_str() {
        "f" => Key::Janus(Command::ReadFocus),
        "t" => Key::Janus(Command::ReadTitle),
        "n" => Key::Janus(Command::NextObject),
        "v" => Key::Janus(Command::PrevObject),
        "e" => Key::Janus(Command::ParentObject),
        "k" => Key::Janus(Command::FirstChildObject),
        "z" => Key::Janus(Command::NavigatorToFocus),
        "a" => Key::Janus(Command::Activate),
        "s" => Key::Janus(Command::StopSpeech),
        ">" => Key::Janus(Command::BrailleScrollForward),
        "<" => Key::Janus(Command::BrailleScrollBack),
        "tab" => Key::App(AppKey::Tab),
        "stab" => Key::App(AppKey::ShiftTab),
        "leer" | "space" | " " => Key::App(AppKey::Space),
        "alttab" => Key::App(AppKey::AltTab),
        "h" | "?" => Key::Help,
        "q" => Key::Quit,
        _ => Key::Unknown,
    }
}

/// Liest Befehle von der Standardeingabe.
pub struct ConsoleKeys {
    /// Nur in der Simulation gehen Tasten wie `tab` an eine Anwendung.
    sim: Option<SimBackend>,
}

impl ConsoleKeys {
    pub fn new(sim: Option<SimBackend>) -> Self {
        ConsoleKeys { sim }
    }
}

impl InputSource for ConsoleKeys {
    fn name(&self) -> &str {
        janus_core::i18n::tr("Konsole", "console")
    }

    fn start(&mut self, tx: Sender<Input>) -> Result<(), BoxError> {
        let sim = self.sim.clone();
        std::thread::Builder::new()
            .name("konsole-tasten".into())
            .spawn(move || {
                let start = std::time::Instant::now();
                for line in std::io::stdin().lock().lines() {
                    let Ok(line) = line else { break };
                    match parse(&line) {
                        Key::Janus(c) => {
                            if tx.send(Input::Command(c)).is_err() {
                                break;
                            }
                        }
                        Key::Raw(seq) => {
                            let t0 = start.elapsed().as_millis() as u64;
                            for (i, (code, value)) in seq.into_iter().enumerate() {
                                let ev = KeyEvent { code, value, time_ms: t0 + i as u64 };
                                if tx.send(Input::Key(ev)).is_err() {
                                    return;
                                }
                            }
                        }
                        Key::App(k) => match &sim {
                            Some(s) => s.app_key(k),
                            None => janus_core::println_tr!(
                                "Diese Taste gibt es nur in der Simulation. Bitte die echte Tastatur benutzen.",
                                "This key only exists in the simulation. Please use the real keyboard."
                            ),
                        },
                        Key::Help => println!("{}", help()),
                        Key::Quit => {
                            let _ = tx.send(Input::Quit);
                            return;
                        }
                        Key::Unknown => janus_core::println_tr!("Unbekannt. 'h' zeigt die Hilfe.", "Unknown. 'h' shows the help."),
                    }
                }
                // Eingabe zu Ende (z. B. Start aus dem Menü ohne Terminal):
                // Janus läuft weiter, beendet wird mit Janus+Q oder q.
            })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_lines() {
        assert_eq!(parse_remote("titel"), Remote::Command(Command::ReadTitle));
        assert_eq!(parse_remote("Title"), Remote::Command(Command::ReadTitle));
        assert_eq!(
            parse_remote("alles vorlesen"),
            Remote::Command(Command::ForceBrowseMode)
        );
        assert_eq!(
            parse_remote("read all"),
            Remote::Command(Command::ForceBrowseMode)
        );
        assert_eq!(parse_remote("Übungen"), Remote::Command(Command::Tutorial));
        assert_eq!(
            parse_remote("janus beenden"),
            Remote::Command(Command::QuitJanus)
        );
        // "beenden" allein beendet Janus nicht.
        assert_eq!(parse_remote("beenden"), Remote::Unknown);
        assert_eq!(parse_remote("t"), Remote::Command(Command::ReadTitle));
        assert_eq!(
            parse_remote("sag Hallo Welt"),
            Remote::Say("Hallo Welt".into())
        );
        assert_eq!(parse_remote("say  "), Remote::Unknown);
        assert_eq!(parse_remote("hilfe"), Remote::Help);
        assert_eq!(
            parse_remote("#alt+f4"),
            Remote::Keys(vec![
                (code::LEFTALT, 1),
                (62, 1),
                (62, 0),
                (code::LEFTALT, 0)
            ])
        );
        assert_eq!(
            parse_remote("#janus+f12"),
            Remote::Keys(vec![
                (code::CAPSLOCK, 1),
                (code::F12, 1),
                (code::F12, 0),
                (code::CAPSLOCK, 0)
            ])
        );
        assert_eq!(parse_remote("#nichtda"), Remote::Unknown);
        let long = format!("say {}", "x".repeat(5000));
        assert!(matches!(parse_remote(&long), Remote::Say(t) if t.len() == SAY_MAX));
    }
}

//! Spracheingabe: Sprachbefehle (Janus+V) und Diktieren (Janus+Umschalt+V).
//!
//! Der Kern entscheidet nur, *was* passiert: wann zugehört wird, welcher
//! Befehl zu einem gesprochenen Satz gehört und wie diktierter Text aussieht.
//! Aufnahme und Erkennung (Vosk oder Whisper) laufen in der Shell; sie meldet
//! sich mit [`VoiceEvent`] zurück.
//!
//! Datenschutz: Gehörter Text erscheint nie im Protokoll. `Debug` von
//! [`VoiceEvent::Text`] zeigt nur die Länge.

use crate::effect::{Action, Effect, Priority};
use crate::event::Command;
use crate::i18n::{language, tr, Lang};
use crate::reducer::State;
use crate::settings::VoiceSettings;
use crate::tree::StateSet;

/// Wofür zugehört wird.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceMode {
    /// Ein Befehl für Janus ("Wie spät ist es?", "Lesemodus" …).
    Command,
    /// Text, der in das Eingabefeld mit dem Fokus geschrieben wird.
    Dictation,
}

/// Wo die Spracheingabe gerade steht.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Mikrofon offen.
    Listening,
    /// Aufnahme fertig, die Erkennung arbeitet.
    Recognizing,
}

/// Auftrag an die Shell: zuhören und erkennen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListenRequest {
    pub mode: VoiceMode,
    pub settings: VoiceSettings,
    /// Sprache der Erkennung, z. B. "de" oder "en".
    pub language: String,
}

/// Rückmeldung der Shell.
#[derive(Clone, PartialEq, Eq)]
pub enum VoiceEvent {
    /// Aufnahme beendet (Sprechpause, Höchstdauer); jetzt wird erkannt.
    Recognizing,
    /// Erkannter Text (kann leer sein, wenn nichts verstanden wurde).
    Text(String),
    /// Etwas fehlt oder ging schief; der Text ist schon übersetzt.
    Failed(String),
}

impl std::fmt::Debug for VoiceEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VoiceEvent::Recognizing => write!(f, "Recognizing"),
            // Nie den Inhalt: Diktiertes kann vertraulich sein.
            VoiceEvent::Text(t) => write!(f, "Text(<{} Zeichen>)", t.chars().count()),
            VoiceEvent::Failed(m) => write!(f, "Failed({m:?})"),
        }
    }
}

/// Sprache der Erkennung: aus den Einstellungen, sonst wie die Oberfläche.
pub fn recognition_language(settings: &VoiceSettings) -> String {
    let l = settings.language.trim().to_lowercase();
    if !l.is_empty() {
        return l;
    }
    match language() {
        Lang::De => "de".into(),
        Lang::En => "en".into(),
    }
}

fn say(text: &str) -> Vec<Effect> {
    vec![Effect::Speak {
        text: text.into(),
        priority: Priority::Interrupt,
    }]
}

fn focus_is_protected(state: &State) -> bool {
    let mut cur = state.focus.as_ref();
    while let Some(c) = cur {
        if state
            .tree
            .get(c)
            .is_some_and(|n| n.states.contains(StateSet::PROTECTED))
        {
            return true;
        }
        cur = state.tree.parent(c);
    }
    false
}

fn password_blocked() -> Vec<Effect> {
    let mut fx = vec![Effect::Sound("error")];
    fx.extend(say(tr(
        "Diktieren ist in Kennwortfeldern gesperrt",
        "Dictation is blocked in password fields",
    )));
    fx
}

/// Janus+V bzw. Janus+Umschalt+V: zuhören – oder, wenn schon zugehört wird,
/// jetzt aufhören und erkennen.
pub fn listen(state: &mut State, mode: VoiceMode) -> Vec<Effect> {
    match state.voice {
        Some((m, Phase::Listening)) => {
            state.voice = Some((m, Phase::Recognizing));
            vec![Effect::ListenStop, Effect::Sound("voice-off")]
        }
        Some((_, Phase::Recognizing)) => say(tr("Erkenne noch", "Still recognizing")),
        None => {
            if mode == VoiceMode::Dictation && focus_is_protected(state) {
                return password_blocked();
            }
            state.voice = Some((mode, Phase::Listening));
            let request = ListenRequest {
                mode,
                settings: state.settings.voice.clone(),
                language: recognition_language(&state.settings.voice),
            };
            // Keine Ansage: Sie käme mit aufs Mikrofon. Der Ton reicht.
            vec![
                Effect::StopSpeech,
                Effect::Sound("voice-on"),
                Effect::Listen(Box::new(request)),
            ]
        }
    }
}

/// Janus+Strg+V: zwischen Vosk und Whisper umschalten.
pub fn switch_engine(state: &mut State) -> Vec<Effect> {
    let e = state.settings.voice.engine.other();
    state.settings.voice.engine = e;
    let text = match language() {
        Lang::De => format!("Spracherkennung {}", e.name()),
        Lang::En => format!("Speech recognition {}", e.name()),
    };
    vec![
        Effect::Speak {
            text,
            priority: Priority::Interrupt,
        },
        Effect::SaveSettings(Box::new(state.settings.clone())),
    ]
}

/// Rückmeldung der Shell verarbeiten.
pub fn on_voice(state: &mut State, ev: VoiceEvent) -> Vec<Effect> {
    match ev {
        VoiceEvent::Recognizing => match state.voice {
            Some((m, Phase::Listening)) => {
                state.voice = Some((m, Phase::Recognizing));
                vec![Effect::Sound("voice-off")]
            }
            _ => vec![],
        },
        VoiceEvent::Failed(msg) => {
            state.voice = None;
            let mut fx = vec![Effect::Sound("error")];
            fx.extend(say(&msg));
            fx
        }
        VoiceEvent::Text(text) => {
            let mode = state.voice.take().map_or(VoiceMode::Command, |v| v.0);
            let text = text.trim();
            if text.is_empty() {
                return say(tr("Nichts verstanden", "Nothing recognized"));
            }
            match mode {
                VoiceMode::Command => match match_command(text) {
                    Some(Command::Dictate) => listen(state, VoiceMode::Dictation),
                    Some(Command::VoiceCommand) => listen(state, VoiceMode::Command),
                    Some(c) => crate::reducer::on_command(state, c),
                    None => {
                        let t = match language() {
                            Lang::De => format!("Nicht verstanden: {text}"),
                            Lang::En => format!("Not understood: {text}"),
                        };
                        let mut fx = vec![Effect::Sound("error")];
                        fx.extend(say(&t));
                        fx
                    }
                },
                VoiceMode::Dictation => dictate(state, text),
            }
        }
    }
}

fn dictate(state: &mut State, text: &str) -> Vec<Effect> {
    // Der Fokus kann sich während der Erkennung bewegt haben.
    if focus_is_protected(state) {
        return password_blocked();
    }
    let out = format_dictation(text, !state.dictation_mid_sentence);
    if out.trim().is_empty() {
        return say(tr("Nichts verstanden", "Nothing recognized"));
    }
    state.dictation_mid_sentence = !ends_sentence(&out);
    vec![
        Effect::Platform(Action::TypeText(out.clone())),
        // Vorlesen, was geschrieben wurde (ohne Satzzeichen-Namen).
        Effect::Speak {
            text: out.trim().to_string(),
            priority: Priority::Normal,
        },
    ]
}

fn ends_sentence(text: &str) -> bool {
    let t = text.trim_end_matches(' ');
    t.is_empty() || t.ends_with(['.', '?', '!', '\n'])
}

// ---------------------------------------------------------------------------
// Sprachbefehle

/// Gesprochene Wendungen (deutsch und englisch) und ihr Befehl. Gewinnt die
/// längste passende Wendung, bei gleicher Länge die erste.
const PHRASES: &[(&str, Command)] = &[
    ("janus beenden", Command::QuitJanus),
    ("quit janus", Command::QuitJanus),
    ("exit janus", Command::QuitJanus),
    ("lesemodus beim öffnen", Command::ToggleBrowseOnOpen),
    ("browse mode on open", Command::ToggleBrowseOnOpen),
    ("tastaturhilfe", Command::ToggleKeyHelp),
    ("keyboard help", Command::ToggleKeyHelp),
    ("was kann ich hier", Command::ContextHelp),
    ("what can i do", Command::ContextHelp),
    ("kontexthilfe", Command::ContextHelp),
    ("context help", Command::ContextHelp),
    ("hilfe", Command::Help),
    ("help", Command::Help),
    ("wie spät", Command::AnnounceTime),
    ("wie viel uhr", Command::AnnounceTime),
    ("uhrzeit", Command::AnnounceTime),
    ("what time", Command::AnnounceTime),
    ("time", Command::AnnounceTime),
    ("datum", Command::AnnounceDate),
    ("welcher tag", Command::AnnounceDate),
    ("welches datum", Command::AnnounceDate),
    ("what day", Command::AnnounceDate),
    ("date", Command::AnnounceDate),
    ("alles lesen", Command::ForceBrowseMode),
    ("alles vorlesen", Command::ForceBrowseMode),
    ("ganzes fenster", Command::ForceBrowseMode),
    ("ganzes dokument", Command::ForceBrowseMode),
    ("read all", Command::ForceBrowseMode),
    ("say all", Command::ForceBrowseMode),
    ("whole window", Command::ForceBrowseMode),
    ("whole document", Command::ForceBrowseMode),
    ("kleinerer bereich", Command::SmallerRegion),
    ("bereich zurück", Command::SmallerRegion),
    ("smaller region", Command::SmallerRegion),
    ("größerer bereich", Command::ToggleBrowseMode),
    ("nächster bereich", Command::ToggleBrowseMode),
    ("larger region", Command::ToggleBrowseMode),
    ("lesemodus", Command::ToggleBrowseMode),
    ("fokusmodus", Command::ToggleBrowseMode),
    ("browse mode", Command::ToggleBrowseMode),
    ("focus mode", Command::ToggleBrowseMode),
    ("titel", Command::ReadTitle),
    ("title", Command::ReadTitle),
    ("wo bin ich", Command::ReportLocation),
    ("where am i", Command::ReportLocation),
    ("position", Command::ReportLocation),
    ("fokus", Command::ReadFocus),
    ("focus", Command::ReadFocus),
    ("einstellungen", Command::OpenSettings),
    ("settings", Command::OpenSettings),
    ("übungen", Command::Tutorial),
    ("einführung", Command::Tutorial),
    ("exercises", Command::Tutorial),
    ("tutorial", Command::Tutorial),
    ("neu laden", Command::RefreshBuffer),
    ("aktualisieren", Command::RefreshBuffer),
    ("refresh", Command::RefreshBuffer),
    ("nächstes objekt", Command::NextObject),
    ("next object", Command::NextObject),
    ("voriges objekt", Command::PrevObject),
    ("vorheriges objekt", Command::PrevObject),
    ("previous object", Command::PrevObject),
    ("klicken", Command::Activate),
    ("aktivieren", Command::Activate),
    ("click", Command::Activate),
    ("activate", Command::Activate),
    ("erkennung wechseln", Command::SwitchVoiceEngine),
    ("erkennung umschalten", Command::SwitchVoiceEngine),
    ("switch recognition", Command::SwitchVoiceEngine),
    ("switch engine", Command::SwitchVoiceEngine),
    ("diktieren", Command::Dictate),
    ("diktat", Command::Dictate),
    ("dictate", Command::Dictate),
    ("dictation", Command::Dictate),
    ("stopp", Command::StopSpeech),
    ("stop", Command::StopSpeech),
    ("ruhe", Command::StopSpeech),
    ("be quiet", Command::StopSpeech),
];

/// Kleinbuchstaben, nur Wörter (Satzzeichen weg).
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Welcher Befehl gehört zu diesem Satz? Die Wörter einer Wendung müssen
/// in dieser Reihenfolge direkt hintereinander vorkommen.
pub fn match_command(text: &str) -> Option<Command> {
    let said = words(text);
    let mut best: Option<(usize, Command)> = None;
    for (phrase, cmd) in PHRASES {
        let p = words(phrase);
        let found = said.windows(p.len()).any(|w| w == p.as_slice());
        if found && best.map_or(true, |(n, _)| p.len() > n) {
            best = Some((p.len(), *cmd));
        }
    }
    best.map(|(_, c)| c)
}

// ---------------------------------------------------------------------------
// Diktieren

/// Gesprochene Satzzeichen. `true` = hängt am Wort davor.
const PUNCTUATION: &[(&str, &str, bool)] = &[
    ("neuer absatz", "\n\n", false),
    ("new paragraph", "\n\n", false),
    ("neue zeile", "\n", false),
    ("new line", "\n", false),
    ("question mark", "?", true),
    ("exclamation mark", "!", true),
    ("exclamation point", "!", true),
    ("full stop", ".", true),
    ("komma", ",", true),
    ("comma", ",", true),
    ("punkt", ".", true),
    ("period", ".", true),
    ("fragezeichen", "?", true),
    ("ausrufezeichen", "!", true),
    ("doppelpunkt", ":", true),
    ("colon", ":", true),
    ("strichpunkt", ";", true),
    ("semikolon", ";", true),
    ("semicolon", ";", true),
];

fn bare(word: &str) -> String {
    word.trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

fn capitalize(word: &str) -> String {
    let mut c = word.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// Erkannten Text zum Schreiben aufbereiten: gesprochene Satzzeichen
/// ("Komma", "neue Zeile") werden zu Zeichen, nach einem Satzende (und am
/// Anfang, wenn `capitalize_first`) beginnt das Wort groß. Am Ende steht ein
/// Leerzeichen, damit das nächste Diktat anschließt.
pub fn format_dictation(text: &str, capitalize_first: bool) -> String {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let mut out = String::new();
    let mut cap = capitalize_first;
    let mut i = 0;
    while i < raw.len() {
        // Zwei Wörter zuerst ("neue Zeile"), dann eines.
        let mut hit = None;
        for (phrase, sym, attach) in PUNCTUATION {
            let n = phrase.split(' ').count();
            if i + n <= raw.len() {
                let said: Vec<String> = raw[i..i + n].iter().map(|w| bare(w)).collect();
                let want: Vec<&str> = phrase.split(' ').collect();
                if said.iter().map(String::as_str).eq(want.iter().copied()) {
                    hit = Some((n, *sym, *attach));
                    break;
                }
            }
        }
        if let Some((n, sym, attach)) = hit {
            if attach {
                // Whisper setzt manchmal schon ein Zeichen: nicht doppeln.
                while out.ends_with(' ') {
                    out.pop();
                }
                if !out.ends_with(sym) {
                    out.push_str(sym);
                }
                out.push(' ');
            } else {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push_str(sym);
            }
            if matches!(sym, "." | "?" | "!") || sym.starts_with('\n') {
                cap = true;
            }
            i += n;
            continue;
        }
        let w = raw[i];
        if !out.is_empty() && !out.ends_with(' ') && !out.ends_with('\n') {
            out.push(' ');
        }
        out.push_str(&if cap { capitalize(w) } else { w.to_string() });
        cap = w.ends_with(['.', '?', '!']);
        i += 1;
    }
    if !out.is_empty() && !out.ends_with(' ') && !out.ends_with('\n') {
        out.push(' ');
    }
    out
}

// ---------------------------------------------------------------------------
// Uhrzeit und Datum

/// Ortszeit, wie die Shell sie aus der Systemuhr liest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    /// 1 bis 12.
    pub month: u32,
    pub day: u32,
    /// 0 = Sonntag.
    pub weekday: u32,
    pub hour: u32,
    pub minute: u32,
}

const WEEKDAYS_DE: [&str; 7] = [
    "Sonntag",
    "Montag",
    "Dienstag",
    "Mittwoch",
    "Donnerstag",
    "Freitag",
    "Samstag",
];
const WEEKDAYS_EN: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const MONTHS_DE: [&str; 12] = [
    "Januar",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];
const MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Uhrzeit oder Datum als Ansage in der Sprache der Oberfläche.
pub fn clock_text(t: &LocalTime, date: bool) -> String {
    let wd = (t.weekday % 7) as usize;
    let m = (t.month.clamp(1, 12) - 1) as usize;
    match (language(), date) {
        (Lang::De, false) => format!("{}:{:02} Uhr", t.hour, t.minute),
        (Lang::En, false) => {
            let h = match t.hour % 12 {
                0 => 12,
                h => h,
            };
            let ampm = if t.hour < 12 { "AM" } else { "PM" };
            format!("{h}:{:02} {ampm}", t.minute)
        }
        (Lang::De, true) => format!(
            "{}, {}. {} {}",
            WEEKDAYS_DE[wd], t.day, MONTHS_DE[m], t.year
        ),
        (Lang::En, true) => format!(
            "{}, {} {}, {}",
            WEEKDAYS_EN[wd], MONTHS_EN[m], t.day, t.year
        ),
    }
}

// ---------------------------------------------------------------------------
// Hilfen für die Shell

/// Den Wert von `"text"` aus einem Vosk-Ergebnis lesen (`{"text" : "…"}`).
pub fn json_text(json: &str) -> Option<String> {
    let start = json.find("\"text\"")? + 6;
    let rest = json[start..].trim_start().strip_prefix(':')?.trim_start();
    let mut chars = rest.strip_prefix('"')?.chars();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'b' | 'f' => {}
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    let mut code = u32::from_str_radix(&hex, 16).ok()?;
                    if (0xD800..0xDC00).contains(&code) {
                        // Ersatzpaar: 😀
                        let low: String = chars.by_ref().skip(2).take(4).collect();
                        let low = u32::from_str_radix(&low, 16).ok()?;
                        code = 0x10000 + ((code - 0xD800) << 10) + (low.wrapping_sub(0xDC00));
                    }
                    out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                }
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
}

/// Merkt, wann jemand aufgehört hat zu sprechen. Gefüttert wird mit Stücken
/// zu 16 kHz Mono; [`SilenceDetector::feed`] sagt, ob die Aufnahme enden soll.
#[derive(Debug, Clone)]
pub struct SilenceDetector {
    /// Grundrauschen (mittlerer Betrag), aus den ersten Stücken geschätzt.
    noise: Option<u32>,
    calibrate: Vec<u32>,
    heard_speech: bool,
    silent_ms: u32,
    total_ms: u32,
    /// Nach so viel Stille hinter der Sprache aufhören.
    pub pause_ms: u32,
    /// Wenn gar nicht gesprochen wird, nach dieser Zeit aufgeben.
    pub give_up_ms: u32,
}

impl Default for SilenceDetector {
    fn default() -> Self {
        SilenceDetector {
            noise: None,
            calibrate: Vec::new(),
            heard_speech: false,
            silent_ms: 0,
            total_ms: 0,
            pause_ms: 1500,
            give_up_ms: 8000,
        }
    }
}

impl SilenceDetector {
    pub fn heard_speech(&self) -> bool {
        self.heard_speech
    }

    /// Ein Stück Aufnahme (16 kHz Mono). `true` = jetzt aufhören.
    pub fn feed(&mut self, samples: &[i16]) -> bool {
        if samples.is_empty() {
            return false;
        }
        let ms = (samples.len() as u32 * 1000) / 16_000;
        self.total_ms += ms;
        let level = (samples.iter().map(|s| s.unsigned_abs() as u64).sum::<u64>()
            / samples.len() as u64) as u32;
        let noise = match self.noise {
            Some(n) => n,
            None => {
                self.calibrate.push(level);
                if self.total_ms < 300 {
                    return false;
                }
                // Das leiseste Stück zählt, falls schon gesprochen wurde.
                let n = self.calibrate.iter().copied().min().unwrap_or(0);
                self.noise = Some(n);
                n
            }
        };
        let threshold = (noise * 3).max(400);
        if level > threshold {
            self.heard_speech = true;
            self.silent_ms = 0;
        } else {
            self.silent_ms += ms;
        }
        if self.heard_speech {
            self.silent_ms >= self.pause_ms
        } else {
            self.total_ms >= self.give_up_ms
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::set_thread_language;
    use crate::tree::{Node, NodeId, Role};
    use crate::{reduce, Input};

    #[test]
    fn commands_in_both_languages() {
        for (said, cmd) in [
            ("Wie spät ist es?", Command::AnnounceTime),
            ("what time is it", Command::AnnounceTime),
            ("Welches Datum haben wir", Command::AnnounceDate),
            ("Lesemodus", Command::ToggleBrowseMode),
            ("browse mode", Command::ToggleBrowseMode),
            ("Lesemodus beim Öffnen", Command::ToggleBrowseOnOpen),
            ("Tastaturhilfe", Command::ToggleKeyHelp),
            ("Hilfe", Command::Help),
            ("titel vorlesen", Command::ReadTitle),
            ("Wo bin ich?", Command::ReportLocation),
            ("focus mode", Command::ToggleBrowseMode),
            ("where is the focus", Command::ReadFocus),
            ("alles vorlesen", Command::ForceBrowseMode),
            ("Erkennung wechseln", Command::SwitchVoiceEngine),
            ("diktieren", Command::Dictate),
            ("Janus beenden", Command::QuitJanus),
        ] {
            assert_eq!(match_command(said), Some(cmd), "{said}");
        }
        // "beenden" allein beendet Janus nicht.
        assert_eq!(match_command("beenden"), None);
        assert_eq!(match_command("Pizza bestellen"), None);
        // Ganze Wörter: "sometimes" ist nicht "time".
        assert_eq!(match_command("sometimes"), None);
    }

    #[test]
    fn dictation_punctuation_and_capitals() {
        assert_eq!(
            format_dictation("hallo komma wie geht es dir fragezeichen", true),
            "Hallo, wie geht es dir? "
        );
        assert_eq!(
            format_dictation("liebe grüße neue zeile wolfram", false),
            "liebe grüße\nWolfram "
        );
        assert_eq!(
            format_dictation("hello period how are you question mark", true),
            "Hello. How are you? "
        );
        // Whisper liefert schon Satzzeichen: nichts doppelt.
        assert_eq!(format_dictation("Ja, komma gern", false), "Ja, gern ");
        assert_eq!(format_dictation("Ja, gern.", false), "Ja, gern. ");
    }

    #[test]
    fn clock_in_both_languages() {
        let t = LocalTime {
            year: 2026,
            month: 12,
            day: 12,
            weekday: 6,
            hour: 14,
            minute: 5,
        };
        set_thread_language(Some(Lang::De));
        assert_eq!(clock_text(&t, false), "14:05 Uhr");
        assert_eq!(clock_text(&t, true), "Samstag, 12. Dezember 2026");
        set_thread_language(Some(Lang::En));
        assert_eq!(clock_text(&t, false), "2:05 PM");
        assert_eq!(clock_text(&t, true), "Saturday, December 12, 2026");
        let midnight = LocalTime { hour: 0, ..t };
        assert_eq!(clock_text(&midnight, false), "12:05 AM");
        set_thread_language(None);
    }

    #[test]
    fn vosk_json() {
        assert_eq!(
            json_text("{\n  \"text\" : \"wie spät ist es\"\n}"),
            Some("wie spät ist es".into())
        );
        assert_eq!(json_text("{\"text\":\"\"}"), Some(String::new()));
        assert_eq!(
            json_text(r#"{"text":"a \"b\" ü 😀"}"#),
            Some("a \"b\" ü 😀".into())
        );
        assert_eq!(json_text("{\"partial\":\"x\"}"), None);
    }

    #[test]
    fn silence_ends_recording() {
        let quiet = vec![20i16; 1600]; // 100 ms
        let loud = vec![3000i16; 1600];
        let mut d = SilenceDetector::default();
        for _ in 0..3 {
            assert!(!d.feed(&quiet));
        }
        for _ in 0..10 {
            assert!(!d.feed(&loud));
        }
        assert!(d.heard_speech());
        let mut stopped = false;
        for _ in 0..15 {
            stopped = d.feed(&quiet);
        }
        assert!(stopped, "nach 1,5 s Stille hört Janus auf");
        // Niemand spricht: nach 8 s aufgeben.
        let mut d = SilenceDetector::default();
        let n = (0..100).take_while(|_| !d.feed(&quiet)).count();
        assert_eq!(n, 79);
        assert!(!d.heard_speech());
    }

    #[test]
    fn privacy_in_debug() {
        let ev = VoiceEvent::Text("mein geheimes Kennwort".into());
        let dbg = format!("{:?}", Input::Voice(ev));
        assert!(!dbg.contains("geheim"), "{dbg}");
        assert!(dbg.contains("22 Zeichen"));
    }

    fn listening(fx: &[Effect]) -> Option<VoiceMode> {
        fx.iter().find_map(|e| match e {
            Effect::Listen(r) => Some(r.mode),
            _ => None,
        })
    }

    #[test]
    fn janus_v_listens_and_runs_the_command() {
        set_thread_language(Some(Lang::De));
        let mut s = State::new();
        let fx = reduce(&mut s, Command::VoiceCommand.into());
        assert_eq!(listening(&fx), Some(VoiceMode::Command));
        assert!(fx.contains(&Effect::Sound("voice-on")));
        // Nochmal Janus+V: aufhören und erkennen.
        let fx = reduce(&mut s, Command::VoiceCommand.into());
        assert!(fx.contains(&Effect::ListenStop));
        assert_eq!(s.voice, Some((VoiceMode::Command, Phase::Recognizing)));
        let fx = reduce(
            &mut s,
            Input::Voice(VoiceEvent::Text("Wie spät ist es".into())),
        );
        assert_eq!(fx, vec![Effect::AnnounceClock { date: false }]);
        assert_eq!(s.voice, None);
        // Unbekannt: sagen, was verstanden wurde.
        reduce(&mut s, Command::VoiceCommand.into());
        let fx = reduce(&mut s, Input::Voice(VoiceEvent::Text("Pizza".into())));
        assert!(fx
            .iter()
            .any(|e| matches!(e, Effect::Speak { text, .. } if text == "Nicht verstanden: Pizza")));
        set_thread_language(None);
    }

    #[test]
    fn dictation_types_text_but_not_into_passwords() {
        set_thread_language(Some(Lang::De));
        let mut s = State::new();
        let field = Node::new("feld", Role::Edit, "Betreff");
        reduce(
            &mut s,
            crate::Event::NodeAdded {
                node: field,
                parent: None,
            }
            .into(),
        );
        reduce(
            &mut s,
            crate::Event::FocusChanged(NodeId::new("feld")).into(),
        );
        let fx = reduce(&mut s, Command::Dictate.into());
        assert_eq!(listening(&fx), Some(VoiceMode::Dictation));
        reduce(&mut s, Input::Voice(VoiceEvent::Recognizing));
        let fx = reduce(
            &mut s,
            Input::Voice(VoiceEvent::Text("treffen am montag punkt".into())),
        );
        assert!(fx.contains(&Effect::Platform(Action::TypeText(
            "Treffen am montag. ".into()
        ))));
        // Kennwortfeld: kein Mikrofon, kein Text.
        let pw = Node::new("pw", Role::Edit, "Kennwort").with_states(StateSet::PROTECTED);
        reduce(
            &mut s,
            crate::Event::NodeAdded {
                node: pw,
                parent: None,
            }
            .into(),
        );
        reduce(&mut s, crate::Event::FocusChanged(NodeId::new("pw")).into());
        let fx = reduce(&mut s, Command::Dictate.into());
        assert_eq!(listening(&fx), None);
        assert!(fx.contains(&Effect::Sound("error")));
        set_thread_language(None);
    }

    #[test]
    fn ctrl_v_switches_engine() {
        set_thread_language(Some(Lang::En));
        let mut s = State::new();
        let fx = reduce(&mut s, Command::SwitchVoiceEngine.into());
        assert_eq!(
            s.settings.voice.engine,
            crate::settings::VoiceEngine::Whisper
        );
        assert!(fx.iter().any(
            |e| matches!(e, Effect::Speak { text, .. } if text == "Speech recognition Whisper")
        ));
        assert!(fx.iter().any(|e| matches!(e, Effect::SaveSettings(_))));
        reduce(&mut s, Command::SwitchVoiceEngine.into());
        assert_eq!(s.settings.voice.engine, crate::settings::VoiceEngine::Vosk);
        set_thread_language(None);
    }
}

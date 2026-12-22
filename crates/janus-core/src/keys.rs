//! Tastenlogik: Janus-Taste, Kombinationen, Weiterreichen an die Anwendung.
//!
//! Als gemeinsame Tastencodes nimmt Janus die Linux-evdev-Codes (sie
//! beschreiben die physische Taste, unabhängig vom Layout). Das
//! Windows-Backend übersetzt später seine Scancodes darauf.
//!
//! Regeln:
//! * **Janus-Taste** ist die Feststelltaste oder Einfügen. Allein gedrückt
//!   tut sie nichts; zweimal schnell hintereinander schaltet sie wie gewohnt
//!   (Großschreibung bzw. Einfügen).
//! * **Janus + Taste** ist ein Janus-Befehl und geht nie an die Anwendung.
//! * Im **Lesemodus** fängt Janus Pfeiltasten und Buchstaben ab
//!   (Schnellnavigation). Tasten mit Strg/Alt/Super gehen trotzdem durch.
//! * Alles andere geht unverändert an die Anwendung.
//! * Was gedrückt durchgereicht wurde, wird auch losgelassen durchgereicht –
//!   so bleibt nie eine Taste "hängen".

use crate::browse;
use crate::effect::Effect;
use crate::event::Command;
use crate::reducer::{on_command, State};
use std::collections::HashSet;

/// Ein Tastenereignis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent {
    /// evdev-Tastencode (siehe Konstanten unten).
    pub code: u16,
    /// 0 = losgelassen, 1 = gedrückt, 2 = Wiederholung.
    pub value: i32,
    /// Zeit in Millisekunden (für Doppeltipp).
    pub time_ms: u64,
}

impl KeyEvent {
    pub fn down(code: u16, time_ms: u64) -> Self {
        KeyEvent {
            code,
            value: 1,
            time_ms,
        }
    }
    pub fn up(code: u16, time_ms: u64) -> Self {
        KeyEvent {
            code,
            value: 0,
            time_ms,
        }
    }
}

/// Tastencodes aus `linux/input-event-codes.h`.
pub mod code {
    pub const ESC: u16 = 1;
    pub const N1: u16 = 2;
    pub const N2: u16 = 3;
    pub const N6: u16 = 7;
    pub const BACKSPACE: u16 = 14;
    pub const TAB: u16 = 15;
    pub const Q: u16 = 16;
    pub const E: u16 = 18;
    pub const R: u16 = 19;
    pub const T: u16 = 20;
    pub const I: u16 = 23;
    pub const ENTER: u16 = 28;
    pub const LEFTCTRL: u16 = 29;
    pub const F: u16 = 33;
    pub const G: u16 = 34;
    pub const H: u16 = 35;
    pub const J: u16 = 36;
    pub const K: u16 = 37;
    pub const L: u16 = 38;
    pub const LEFTSHIFT: u16 = 42;
    pub const X: u16 = 45;
    pub const C: u16 = 46;
    pub const V: u16 = 47;
    pub const B: u16 = 48;
    pub const P: u16 = 25;
    pub const RIGHTSHIFT: u16 = 54;
    pub const LEFTALT: u16 = 56;
    pub const SPACE: u16 = 57;
    pub const CAPSLOCK: u16 = 58;
    pub const F1: u16 = 59;
    pub const F5: u16 = 63;
    pub const F12: u16 = 88;
    pub const KP0: u16 = 82;
    pub const RIGHTCTRL: u16 = 97;
    pub const RIGHTALT: u16 = 100;
    pub const HOME: u16 = 102;
    pub const UP: u16 = 103;
    pub const PAGEUP: u16 = 104;
    pub const LEFT: u16 = 105;
    pub const RIGHT: u16 = 106;
    pub const END: u16 = 107;
    pub const DOWN: u16 = 108;
    pub const PAGEDOWN: u16 = 109;
    pub const INSERT: u16 = 110;
    pub const LEFTMETA: u16 = 125;
    pub const RIGHTMETA: u16 = 126;
    /// Gibt es auf kaum einer Tastatur; Janus tippt sie nach Alt+Tab an,
    /// damit Programme das Loslassen von Alt nicht als "Menüleiste öffnen" deuten.
    pub const F24: u16 = 194;

    /// Tasten der Buchstaben- und Ziffernreihen (alles, was man "tippt").
    pub fn is_typing_key(c: u16) -> bool {
        matches!(c, 2..=13 | 16..=27 | 30..=41 | 43..=53)
    }

    /// Name für die Konsole, z. B. `h`, `down`, `enter`.
    pub fn from_name(name: &str) -> Option<u16> {
        const LETTERS: [(char, u16); 26] = [
            ('q', 16),
            ('w', 17),
            ('e', 18),
            ('r', 19),
            ('t', 20),
            ('y', 21),
            ('u', 22),
            ('i', 23),
            ('o', 24),
            ('p', 25),
            ('a', 30),
            ('s', 31),
            ('d', 32),
            ('f', 33),
            ('g', 34),
            ('h', 35),
            ('j', 36),
            ('k', 37),
            ('l', 38),
            ('z', 44),
            ('x', 45),
            ('c', 46),
            ('v', 47),
            ('b', 48),
            ('n', 49),
            ('m', 50),
        ];
        let n = name.to_lowercase();
        if n.chars().count() == 1 {
            let c = n.chars().next()?;
            if let Some((_, code)) = LETTERS.iter().find(|(l, _)| *l == c) {
                return Some(*code);
            }
            if let Some(d) = c.to_digit(10) {
                return Some(if d == 0 { 11 } else { 1 + d as u16 });
            }
        }
        // F1 bis F12
        if let Some(n) = n.strip_prefix('f').and_then(|d| d.parse::<u16>().ok()) {
            return match n {
                1..=10 => Some(58 + n),
                11 => Some(87),
                12 => Some(F12),
                _ => None,
            };
        }
        Some(match n.as_str() {
            "esc" | "escape" => ESC,
            "tab" => TAB,
            "enter" | "eingabe" => ENTER,
            "space" | "leer" | "leertaste" => SPACE,
            "backspace" | "rück" => BACKSPACE,
            "up" | "hoch" | "oben" => UP,
            "down" | "runter" | "unten" => DOWN,
            "left" | "links" => LEFT,
            "right" | "rechts" => RIGHT,
            "home" | "pos1" => HOME,
            "end" | "ende" => END,
            "pageup" | "bildauf" => PAGEUP,
            "pagedown" | "bildab" => PAGEDOWN,
            "insert" | "einfg" => INSERT,
            "f5" => F5,
            "caps" | "capslock" => CAPSLOCK,
            "ctrl" | "strg" => LEFTCTRL,
            "shift" | "umschalt" => LEFTSHIFT,
            "alt" => LEFTALT,
            "altgr" => RIGHTALT,
            "delete" | "del" | "entf" => 111,
            "win" | "super" | "meta" | "windows" => LEFTMETA,
            "menu" | "kontextmenü" | "kontextmenue" => 127,
            _ => return None,
        })
    }
}

/// Zustand der Tastatur.
#[derive(Debug, Default)]
pub struct KeyState {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
    /// Welche Janus-Taste gerade gehalten wird.
    janus: Option<u16>,
    /// Wurde während des Haltens eine andere Taste gedrückt?
    janus_used: bool,
    /// Letzter alleiniger Tipp auf eine Janus-Taste (für Doppeltipp).
    last_tap: Option<(u16, u64)>,
    /// Tasten, deren Drücken weitergereicht wurde.
    forwarded: HashSet<u16>,
    /// Hat Janus Tasten geschluckt, während Alt gehalten wurde (Umschalter)?
    alt_swallowed: bool,
}

const DOUBLE_TAP_MS: u64 = 400;

fn forward(code: u16, value: i32) -> Effect {
    Effect::ForwardKey { code, value }
}

fn is_janus_key(state: &State, c: u16) -> bool {
    use crate::settings::JanusKey;
    match state.settings.keyboard.janus_key {
        JanusKey::CapsLock => c == code::CAPSLOCK,
        JanusKey::Insert => matches!(c, code::INSERT | code::KP0),
        JanusKey::Both => matches!(c, code::CAPSLOCK | code::INSERT | code::KP0),
    }
}

/// Verarbeitet einen Tastendruck.
pub fn on_key(state: &mut State, ev: KeyEvent) -> Vec<Effect> {
    let c = ev.code;
    let down = ev.value != 0;
    // Ein Fokuswechsel nach dieser Taste kommt vom Programm, nicht vom
    // Nachführen im Lesemodus (das setzt es gleich wieder).
    if down && !(crate::browse::is_reading(state) && crate::browse::is_nav_key(c)) {
        state.browse_focus.clear();
    }

    // Loslassen: nur weiterreichen, was gedrückt weitergereicht wurde.
    if ev.value == 0 {
        update_modifier(&mut state.keys, c, false);
        if Some(c) == state.keys.janus {
            return janus_released(state, ev);
        }
        if matches!(c, code::LEFTALT | code::RIGHTALT) {
            return alt_released(state, c);
        }
        return if state.keys.forwarded.remove(&c) {
            vec![forward(c, 0)]
        } else {
            vec![]
        };
    }

    // Modifier gehen immer durch und werden mitverfolgt.
    if update_modifier(&mut state.keys, c, true) {
        if state.key_help {
            // Tastaturhilfe: Zusatztasten nur ansagen, nicht weitergeben.
            if ev.value != 1 {
                return vec![];
            }
            let mut fx = crate::learn::describe_modifier(c);
            if matches!(c, code::LEFTCTRL | code::RIGHTCTRL) {
                fx.insert(0, Effect::StopSpeech);
            }
            return fx;
        }
        if state.keys.janus.is_some() {
            // Janus+Umschalt usw.: nicht weiterreichen, gehört zur Kombination.
            return vec![];
        }
        state.keys.forwarded.insert(c);
        let mut fx = vec![forward(c, ev.value)];
        if matches!(c, code::LEFTCTRL | code::RIGHTCTRL) && ev.value == 1 {
            fx.insert(0, Effect::StopSpeech);
        }
        return fx;
    }

    // Janus-Taste gedrückt.
    if is_janus_key(state, c) && state.keys.janus.is_none() {
        state.keys.janus = Some(c);
        state.keys.janus_used = false;
        return vec![];
    }
    if Some(c) == state.keys.janus {
        return vec![]; // Wiederholung der gehaltenen Janus-Taste
    }

    // Janus + Taste.
    if state.keys.janus.is_some() {
        state.keys.janus_used = true;
        if ev.value == 2 && !matches!(c, code::UP | code::DOWN | code::LEFT | code::RIGHT) {
            return vec![];
        }
        // Tastaturhilfe: nur beschreiben; Janus+K schaltet sie aus.
        if state.key_help && command_for(state, c) != Some(Command::ToggleKeyHelp) {
            return if ev.value == 1 {
                crate::learn::describe_key(state, c, true)
            } else {
                vec![]
            };
        }
        return janus_combo(state, c);
    }

    // Tastaturhilfe: jede andere Taste nur beschreiben.
    if state.key_help {
        return if ev.value == 1 {
            crate::learn::describe_key(state, c, false)
        } else {
            vec![]
        };
    }

    // Einführung: Escape beendet sie.
    if state.tutorial.is_some()
        && c == code::ESC
        && ev.value == 1
        && !state.keys.ctrl
        && !state.keys.alt
        && !state.keys.shift
        && !state.keys.meta
    {
        return crate::learn::end_tutorial(state);
    }

    // Eigener Fensterumschalter: Alt+Tab, solange Alt gehalten wird.
    if state.switcher.available
        && state.settings.keyboard.alt_tab
        && state.keys.alt
        && !state.keys.ctrl
        && !state.keys.meta
    {
        let dir = if state.keys.shift { -1 } else { 1 };
        if c == code::TAB {
            state.keys.alt_swallowed = true;
            return crate::switcher::step(state, dir);
        }
        if state.switcher.active {
            state.keys.alt_swallowed = true;
            return match c {
                code::ESC if ev.value == 1 => crate::switcher::cancel(state),
                code::RIGHT | code::DOWN => crate::switcher::step(state, 1),
                code::LEFT | code::UP => crate::switcher::step(state, -1),
                code::ENTER if ev.value == 1 => crate::switcher::commit(state),
                _ => vec![], // andere Tasten während des Umschaltens schlucken
            };
        }
    }

    // Im Lesemodus: Navigationstasten selbst verwenden.
    let plain = !state.keys.ctrl && !state.keys.alt && !state.keys.meta;
    let ctrl_only = state.keys.ctrl && !state.keys.alt && !state.keys.meta;
    if browse::is_reading(state) {
        let handled = if plain {
            browse::on_key(state, c, state.keys.shift)
        } else if ctrl_only && matches!(c, code::HOME | code::END) {
            browse::on_ctrl_key(state, c)
        } else {
            None
        };
        if let Some(fx) = handled {
            return fx;
        }
        // Buchstaben ohne Bedeutung im Lesemodus schlucken (wie NVDA).
        if plain && code::is_typing_key(c) {
            return vec![Effect::Sound("error")];
        }
    } else if browse::is_focus_mode(state) && plain && c == code::ESC && down {
        return browse::to_reading(state);
    }

    if ev.value == 1 {
        state.keys.forwarded.insert(c);
    } else if !state.keys.forwarded.contains(&c) {
        // Wiederholung einer Taste, deren Drücken nicht durchging.
        return vec![];
    }
    vec![forward(c, ev.value)]
}

/// Alt losgelassen: Umschalter abschließen, Alt an die Anwendung zurückgeben.
fn alt_released(state: &mut State, c: u16) -> Vec<Effect> {
    let mut fx = Vec::new();
    if state.switcher.active {
        fx.extend(crate::switcher::commit(state));
    }
    let forwarded = state.keys.forwarded.remove(&c);
    if std::mem::take(&mut state.keys.alt_swallowed) && forwarded {
        fx.push(forward(code::F24, 1));
        fx.push(forward(code::F24, 0));
    }
    if forwarded {
        fx.push(forward(c, 0));
    }
    fx
}

fn update_modifier(k: &mut KeyState, c: u16, down: bool) -> bool {
    match c {
        code::LEFTCTRL | code::RIGHTCTRL => k.ctrl = down,
        code::LEFTSHIFT | code::RIGHTSHIFT => k.shift = down,
        code::LEFTALT | code::RIGHTALT => k.alt = down,
        code::LEFTMETA | code::RIGHTMETA => k.meta = down,
        _ => return false,
    }
    true
}

fn janus_released(state: &mut State, ev: KeyEvent) -> Vec<Effect> {
    let k = &mut state.keys;
    let c = ev.code;
    k.janus = None;
    if k.janus_used {
        return vec![];
    }
    // Allein getippt: beim zweiten Tipp die normale Funktion auslösen.
    match k.last_tap {
        Some((last, t)) if last == c && ev.time_ms.saturating_sub(t) <= DOUBLE_TAP_MS => {
            k.last_tap = None;
            vec![forward(c, 1), forward(c, 0)]
        }
        _ => {
            k.last_tap = Some((c, ev.time_ms));
            vec![]
        }
    }
}

/// Welcher Janus-Befehl liegt auf Janus + Taste? (Auch für die Tastaturhilfe.)
pub fn janus_command(state: &State, c: u16) -> Option<Command> {
    let shift = state.keys.shift;
    let ctrl = state.keys.ctrl;
    Some(match c {
        code::TAB => Command::ReadFocus,
        code::T => Command::ReadTitle,
        code::RIGHT => Command::NextObject,
        code::LEFT => Command::PrevObject,
        code::UP if shift => Command::StopInteract,
        code::DOWN if shift => Command::Interact,
        code::UP => Command::ReadLine,
        code::DOWN => Command::FirstChildObject,
        code::ENTER => Command::Activate,
        code::BACKSPACE => Command::NavigatorToFocus,
        // Janus+Leertaste geht Bereich für Bereich vor (bis zum ganzen
        // Dokument und Fenster), Janus+Umschalt+Leertaste einen zurück;
        // Janus+Strg+Leertaste nimmt sofort das ganze Dokument bzw. Fenster.
        code::SPACE if ctrl => Command::ForceBrowseMode,
        code::SPACE if shift => Command::SmallerRegion,
        code::SPACE => Command::ToggleBrowseMode,
        code::F5 => Command::RefreshBuffer,
        code::PAGEUP => Command::BrailleScrollBack,
        code::PAGEDOWN => Command::BrailleScrollForward,
        code::H | code::N1 => Command::Help,
        code::J => Command::OpenSettings,
        // Kleine Buchstaben (ohne Umschalt und Strg).
        // B wie "Beim Öffnen" bzw. englisch "Browse mode on open".
        code::B if !shift && !ctrl => Command::ToggleBrowseOnOpen,
        code::K if !shift && !ctrl => Command::ToggleKeyHelp,
        code::E if !shift && !ctrl => Command::Tutorial,
        code::F1 => Command::ContextHelp,
        code::P => Command::ReportLocation,
        // V wie „Voice“: Sprachbefehl; mit Umschalt diktieren, mit Strg die
        // Spracherkennung wechseln (Vosk/Whisper).
        code::V if shift => Command::Dictate,
        code::V if ctrl => Command::SwitchVoiceEngine,
        code::V => Command::VoiceCommand,
        // Uhrzeit und Datum wie bei NVDA.
        code::F12 if shift => Command::AnnounceDate,
        code::F12 => Command::AnnounceTime,
        code::Q => Command::QuitJanus,
        _ => return None,
    })
}

/// Janus+Taste → Befehl: erst Janus selbst, dann die Erweiterungen. Eine
/// Erweiterung darf Umschalt/Strg-Varianten belegen, die bei Janus nur auf
/// die Taste ohne Umschalt zurückfallen.
pub fn command_for(state: &State, c: u16) -> Option<Command> {
    let own = janus_command(state, c);
    let exact = crate::extension::janus_owns(&crate::extension::KeyCombo {
        code: c,
        shift: state.keys.shift,
        ctrl: state.keys.ctrl,
    });
    if exact.is_none() {
        if let Some(i) = crate::extension::find_key(state, c) {
            return Some(Command::Extension(i as u16));
        }
    }
    own
}

fn janus_combo(state: &mut State, c: u16) -> Vec<Effect> {
    let Some(cmd) = command_for(state, c) else {
        return vec![Effect::Sound("error")];
    };
    if let Some(fx) = crate::learn::tutorial_command(state, cmd) {
        return fx;
    }
    on_command(state, cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(state: &mut State, c: u16, t: u64) -> Vec<Effect> {
        let mut fx = on_key(state, KeyEvent::down(c, t));
        fx.extend(on_key(state, KeyEvent::up(c, t + 10)));
        fx
    }

    fn forwards(fx: &[Effect]) -> Vec<(u16, i32)> {
        fx.iter()
            .filter_map(|e| match e {
                Effect::ForwardKey { code, value } => Some((*code, *value)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn plain_keys_pass_through() {
        let mut s = State::new();
        assert_eq!(
            forwards(&press(&mut s, code::H, 0)),
            vec![(code::H, 1), (code::H, 0)]
        );
    }

    #[test]
    fn janus_combo_is_swallowed() {
        let mut s = State::new();
        let mut fx = on_key(&mut s, KeyEvent::down(code::CAPSLOCK, 0));
        fx.extend(press(&mut s, code::T, 5));
        fx.extend(on_key(&mut s, KeyEvent::up(code::CAPSLOCK, 30)));
        assert!(forwards(&fx).is_empty());
        assert!(fx
            .iter()
            .any(|e| matches!(e, Effect::Speak { text, .. } if text == "Kein Fenster")));
    }

    #[test]
    fn double_tap_toggles_capslock() {
        let mut s = State::new();
        assert!(forwards(&press(&mut s, code::CAPSLOCK, 0)).is_empty());
        assert_eq!(
            forwards(&press(&mut s, code::CAPSLOCK, 200)),
            vec![(code::CAPSLOCK, 1), (code::CAPSLOCK, 0)]
        );
        // Zu langsam: kein Umschalten.
        assert!(forwards(&press(&mut s, code::CAPSLOCK, 2000)).is_empty());
        assert!(forwards(&press(&mut s, code::CAPSLOCK, 3000)).is_empty());
    }

    #[test]
    fn ctrl_stops_speech_and_passes() {
        let mut s = State::new();
        let fx = on_key(&mut s, KeyEvent::down(code::LEFTCTRL, 0));
        assert_eq!(fx[0], Effect::StopSpeech);
        assert_eq!(forwards(&fx), vec![(code::LEFTCTRL, 1)]);
        let fx = on_key(&mut s, KeyEvent::up(code::LEFTCTRL, 5));
        assert_eq!(forwards(&fx), vec![(code::LEFTCTRL, 0)]);
    }

    #[test]
    fn quit_combo() {
        let mut s = State::new();
        on_key(&mut s, KeyEvent::down(code::INSERT, 0));
        let fx = on_key(&mut s, KeyEvent::down(code::Q, 1));
        assert!(fx.contains(&Effect::Quit));
    }

    #[test]
    fn names() {
        assert_eq!(code::from_name("h"), Some(code::H));
        assert_eq!(code::from_name("1"), Some(code::N1));
        assert_eq!(code::from_name("runter"), Some(code::DOWN));
    }
}

/// Die Janus-Tasten sind in jeder Sprache dieselben: Die Oberflächensprache
/// ändert nur, was Janus sagt, nie, welche Taste was tut. Und jede
/// Tastenkombination hat genau eine Bedeutung.
#[cfg(test)]
mod bindings {
    use super::*;
    use crate::i18n::{set_thread_language, Lang};

    fn all_bindings() -> Vec<((u16, bool, bool), Command)> {
        let mut s = State::new();
        let mut out = Vec::new();
        for c in 1..=200u16 {
            for (shift, ctrl) in [(false, false), (true, false), (false, true)] {
                s.keys.shift = shift;
                s.keys.ctrl = ctrl;
                if let Some(cmd) = janus_command(&s, c) {
                    out.push(((c, shift, ctrl), cmd));
                }
            }
        }
        out
    }

    #[test]
    fn same_keys_in_german_and_english() {
        set_thread_language(Some(Lang::De));
        let de = all_bindings();
        set_thread_language(Some(Lang::En));
        let en = all_bindings();
        set_thread_language(None);
        assert_eq!(de, en);
    }

    #[test]
    fn every_command_has_one_key() {
        let b = all_bindings();
        // Befehle, die absichtlich mehrere Tasten haben: Hilfe auf H und 1
        // (wie bei NVDA), Pfeile mit und ohne Umschalt sind verschiedene Befehle.
        let allowed: &[Command] = &[Command::Help];
        type Key = (u16, bool, bool);
        let mut seen: Vec<(Command, Vec<Key>)> = Vec::new();
        for (key, cmd) in &b {
            match seen.iter_mut().find(|(c, _)| c == cmd) {
                Some((_, keys)) => keys.push(*key),
                None => seen.push((*cmd, vec![*key])),
            }
        }
        for (cmd, keys) in seen {
            // Umschalt/Strg ohne eigene Bedeutung fallen auf dieselbe Taste
            // zurück; das zählt nicht als zweite Taste.
            let mut codes: Vec<u16> = keys.iter().map(|k| k.0).collect();
            codes.dedup();
            if !allowed.contains(&cmd) {
                assert_eq!(
                    codes.len(),
                    1,
                    "{cmd:?} liegt auf mehreren Tasten: {keys:?}"
                );
            }
        }
    }

    #[test]
    fn letters_follow_english_names() {
        // Buchstaben nach dem englischen Wort (deutsch oft auch passend).
        let s = State::new();
        for (c, cmd) in [
            (code::T, Command::ReadTitle),          // Title / Titel
            (code::H, Command::Help),               // Help / Hilfe
            (code::K, Command::ToggleKeyHelp),      // Keyboard help
            (code::E, Command::Tutorial),           // Exercises
            (code::P, Command::ReportLocation),     // Position
            (code::B, Command::ToggleBrowseOnOpen), // Browse mode on open / Beim Öffnen
            (code::Q, Command::QuitJanus),          // Quit
            (code::J, Command::OpenSettings),       // wie JAWS
            (code::V, Command::VoiceCommand),       // Voice
        ] {
            assert_eq!(janus_command(&s, c), Some(cmd));
        }
    }
}

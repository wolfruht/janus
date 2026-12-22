//! Hilfen zum Lernen: Tastaturhilfe (Janus+K), kontextbezogene Hilfe
//! (Janus+F1) und die Einführung mit Übungen (Janus+E, wie bei VoiceOver).
//!
//! * **Tastaturhilfe:** Solange sie an ist, sagt Janus zu jeder Taste, was
//!   sie tun würde, und führt nichts aus. Janus+K schaltet sie wieder aus.
//! * **Kontextbezogene Hilfe:** sagt, was man gerade tun kann – je nach Modus
//!   (Lesemodus, Fokusmodus) und dem Element mit dem Fokus.
//! * **Einführung:** Janus erklärt Schritt für Schritt die wichtigsten
//!   Tasten. Jeder Schritt ist eine Übung: Janus wartet, bis die gesuchte
//!   Tastenkombination kommt, lobt und geht weiter. Escape beendet sie.

use crate::browse;
use crate::effect::{Effect, Priority};
use crate::event::Command;
use crate::i18n::tr;
use crate::keys::code;
use crate::reducer::{on_command, State};
use crate::tree::Role;

fn speak(text: impl Into<String>, priority: Priority) -> Effect {
    Effect::Speak {
        text: text.into(),
        priority,
    }
}

// ───────────────────────── Tastennamen ─────────────────────────

const LETTERS: [(u16, char); 26] = [
    (16, 'Q'),
    (17, 'W'),
    (18, 'E'),
    (19, 'R'),
    (20, 'T'),
    (21, 'Z'),
    (22, 'U'),
    (23, 'I'),
    (24, 'O'),
    (25, 'P'),
    (30, 'A'),
    (31, 'S'),
    (32, 'D'),
    (33, 'F'),
    (34, 'G'),
    (35, 'H'),
    (36, 'J'),
    (37, 'K'),
    (38, 'L'),
    (44, 'Y'),
    (45, 'X'),
    (46, 'C'),
    (47, 'V'),
    (48, 'B'),
    (49, 'N'),
    (50, 'M'),
];

/// Gesprochener Name einer Taste (deutsche Tastatur, evdev-Code).
pub fn key_name(c: u16) -> String {
    if let Some((_, l)) = LETTERS.iter().find(|(k, _)| *k == c) {
        return l.to_string();
    }
    if (2..=11).contains(&c) {
        return ((c - 1) % 10).to_string();
    }
    if (59..=68).contains(&c) {
        return format!("F{}", c - 58);
    }
    let (de, en) = match c {
        code::ESC => ("Escape", "Escape"),
        code::TAB => ("Tab", "Tab"),
        code::ENTER => ("Eingabe", "Enter"),
        code::SPACE => ("Leertaste", "Space"),
        code::BACKSPACE => ("Rücktaste", "Backspace"),
        code::UP => ("Pfeil hoch", "Up arrow"),
        code::DOWN => ("Pfeil runter", "Down arrow"),
        code::LEFT => ("Pfeil links", "Left arrow"),
        code::RIGHT => ("Pfeil rechts", "Right arrow"),
        code::HOME => ("Pos1", "Home"),
        code::END => ("Ende", "End"),
        code::PAGEUP => ("Bild auf", "Page up"),
        code::PAGEDOWN => ("Bild ab", "Page down"),
        code::INSERT => ("Einfügen", "Insert"),
        111 => ("Entfernen", "Delete"),
        87 => ("F11", "F11"),
        88 => ("F12", "F12"),
        code::CAPSLOCK => ("Feststelltaste", "Caps Lock"),
        code::LEFTCTRL | code::RIGHTCTRL => ("Steuerung", "Control"),
        code::LEFTSHIFT | code::RIGHTSHIFT => ("Umschalt", "Shift"),
        code::LEFTALT => ("Alt", "Alt"),
        code::RIGHTALT => ("Alt Gr", "Alt Gr"),
        code::LEFTMETA | code::RIGHTMETA => ("Windows-Taste", "Windows key"),
        12 => ("ß", "ß"),
        13 => ("Akzent", "Accent"),
        26 => ("Ü", "Ü"),
        27 => ("Plus", "Plus"),
        39 => ("Ö", "Ö"),
        40 => ("Ä", "Ä"),
        41 => ("Zirkumflex", "Circumflex"),
        43 => ("Raute", "Hash"),
        51 => ("Komma", "Comma"),
        52 => ("Punkt", "Period"),
        53 => ("Minus", "Minus"),
        86 => ("Kleiner als", "Less than"),
        _ => return format!("{} {c}", tr("Taste", "Key")),
    };
    tr(de, en).to_string()
}

/// Name mit gehaltenen Zusatztasten, z. B. "Steuerung plus Umschalt plus T".
fn combo_name(state: &State, c: u16, janus: bool) -> String {
    let k = &state.keys;
    let plus = tr(" plus ", " plus ");
    let mut parts: Vec<String> = Vec::new();
    if janus {
        parts.push("Janus".into());
    }
    if k.ctrl {
        parts.push(tr("Steuerung", "Control").into());
    }
    if k.alt {
        parts.push("Alt".into());
    }
    if k.shift {
        parts.push(tr("Umschalt", "Shift").into());
    }
    if k.meta {
        parts.push(tr("Windows-Taste", "Windows key").into());
    }
    parts.push(key_name(c));
    parts.join(plus)
}

// ───────────────────────── Was tut ein Befehl? ─────────────────────────

/// Kurze Beschreibung eines Janus-Befehls für Tastaturhilfe und Einführung.
pub fn command_description(cmd: &Command) -> &'static str {
    match cmd {
        Command::ReadFocus => tr("Fokus vorlesen", "read the focus"),
        Command::ReadTitle => tr("Fenstertitel vorlesen", "read the window title"),
        Command::NextObject => tr("nächstes Objekt", "next object"),
        Command::PrevObject => tr("voriges Objekt", "previous object"),
        Command::FirstChildObject => tr("erstes Kindobjekt", "first child object"),
        Command::Interact => tr("in eine Gruppe hinein", "enter a group"),
        Command::StopInteract => tr("aus der Gruppe heraus", "leave the group"),
        Command::ReadLine => tr(
            "aktuelle Zeile bzw. Fokus vorlesen",
            "read the current line or focus",
        ),
        Command::Activate => tr("Navigatorobjekt aktivieren", "activate the navigator object"),
        Command::NavigatorToFocus => tr("Navigator zum Fokus", "navigator to focus"),
        Command::ToggleBrowseMode => tr(
            "aus dem Lesemodus in den Fokusmodus; aus dem Fokusmodus Bereich für Bereich bis zum ganzen Dokument und Fenster",
            "from browse mode to focus mode; from focus mode region by region up to the whole document and window",
        ),
        Command::SmallerRegion => tr(
            "zurück zum nächstkleineren Bereich",
            "back to the next smaller region",
        ),
        Command::ForceBrowseMode => tr(
            "Lesemodus für das ganze Dokument oder Fenster und alles vorlesen",
            "browse mode for the whole document or window and read it all",
        ),
        Command::RefreshBuffer => tr("Puffer neu aufbauen", "rebuild the buffer"),
        Command::BrailleScrollBack => tr("Braillezeile zurück", "scroll braille back"),
        Command::BrailleScrollForward => tr("Braillezeile weiter", "scroll braille forward"),
        Command::Help => tr("alle Tasten vorlesen", "read all keys"),
        Command::OpenSettings => tr("Einstellungen öffnen", "open settings"),
        Command::ToggleBrowseOnOpen => tr(
            "Lesemodus beim Öffnen an oder aus",
            "browse mode on open on or off",
        ),
        Command::ToggleKeyHelp => tr("Tastaturhilfe an oder aus", "keyboard help on or off"),
        Command::ContextHelp => tr(
            "sagen, was du gerade tun kannst",
            "say what you can do right now",
        ),
        Command::Tutorial => tr("Einführung mit Übungen", "introduction with exercises"),
        Command::QuitJanus => tr("Janus beenden", "quit Janus"),
        Command::ReportLocation => tr(
            "sagen, wo das Element im Fenster liegt",
            "say where the element is in the window",
        ),
        Command::VoiceCommand => tr(
            "Sprachbefehl sprechen, nochmal drücken beendet das Zuhören",
            "speak a voice command, press again to stop listening",
        ),
        Command::Dictate => tr(
            "Text in das Eingabefeld diktieren",
            "dictate text into the edit field",
        ),
        Command::SwitchVoiceEngine => tr(
            "Spracherkennung zwischen Vosk und Whisper wechseln",
            "switch speech recognition between Vosk and Whisper",
        ),
        Command::AnnounceTime => tr("Uhrzeit ansagen", "announce the time"),
        Command::AnnounceDate => tr("Datum ansagen", "announce the date"),
        _ => tr("Janus-Befehl", "Janus command"),
    }
}

/// Was tut eine Taste im Lesemodus? `None` = keine eigene Bedeutung.
fn browse_key_description(c: u16, shift: bool) -> Option<String> {
    let back = |what: &str| {
        if shift {
            format!("{} {what}", tr("vorige", "previous"))
        } else {
            format!("{} {what}", tr("nächste", "next"))
        }
    };
    Some(match c {
        code::DOWN => tr("nächste Zeile", "next line").into(),
        code::UP => tr("vorige Zeile", "previous line").into(),
        code::RIGHT => tr("nächstes Zeichen", "next character").into(),
        code::LEFT => tr("voriges Zeichen", "previous character").into(),
        code::PAGEDOWN => tr("25 Zeilen weiter", "25 lines down").into(),
        code::PAGEUP => tr("25 Zeilen zurück", "25 lines up").into(),
        code::HOME => tr("Zeilenanfang", "start of line").into(),
        code::END => tr("Zeilenende", "end of line").into(),
        code::ENTER | code::SPACE => tr(
            "aktivieren: Link öffnen, Schalter drücken, ins Feld gehen",
            "activate: open link, press button, enter field",
        )
        .into(),
        code::H => back(tr("Überschrift", "heading")),
        n @ code::N1..=code::N6 => format!(
            "{} {}",
            back(tr("Überschrift Ebene", "heading level")),
            n - code::N1 + 1
        ),
        code::K => back(tr("Link", "link")),
        code::F => back(tr("Formularfeld", "form field")),
        code::B => back(tr("Schalter", "button")),
        code::E => back(tr("Eingabefeld", "edit field")),
        code::X => back(tr("Kontrollfeld", "check box")),
        code::R => back(tr("Auswahlschalter", "radio button")),
        code::C => back(tr("Ausklappliste", "combo box")),
        code::G => back(tr("Grafik", "graphic")),
        code::I => back(tr("Listeneintrag", "list item")),
        code::L => back(tr("Liste", "list")),
        code::T => back(tr("Tabelle", "table")),
        _ => return None,
    })
}

/// Tastaturhilfe: Beschreibung für eine Taste ohne Janus-Taste.
fn describe_plain_key(state: &State, c: u16) -> String {
    let k = &state.keys;
    let plain = !k.ctrl && !k.alt && !k.meta;
    let name = combo_name(state, c, false);
    if k.alt && !k.ctrl && c == code::TAB {
        return format!("{name}: {}", tr("Fenster wechseln", "switch windows"));
    }
    if browse::is_reading(state) {
        if plain {
            if let Some(d) = browse_key_description(c, k.shift) {
                return format!("{name}: {d}");
            }
            if code::is_typing_key(c) {
                return format!(
                    "{name}: {}",
                    tr("im Lesemodus ohne Bedeutung", "no meaning in browse mode")
                );
            }
        } else if k.ctrl && !k.alt && matches!(c, code::HOME | code::END) {
            let d = if c == code::HOME {
                tr("an den Anfang", "to the top")
            } else {
                tr("ans Ende", "to the bottom")
            };
            return format!("{name}: {d}");
        }
    } else if browse::is_focus_mode(state) && plain && c == code::ESC {
        return format!(
            "{name}: {}",
            tr("zurück in den Lesemodus", "back to browse mode")
        );
    }
    if state.tutorial.is_some() && plain && c == code::ESC {
        return format!(
            "{name}: {}",
            tr("Einführung beenden", "end the introduction")
        );
    }
    format!(
        "{name}: {}",
        tr("geht an das Programm", "goes to the program")
    )
}

/// Tastaturhilfe (Janus+K an): eine gedrückte Taste beschreiben, nichts
/// ausführen. `janus` = mit gehaltener Janus-Taste.
pub fn describe_key(state: &State, c: u16, janus: bool) -> Vec<Effect> {
    let text = if janus {
        let name = combo_name(state, c, true);
        match crate::keys::command_for(state, c) {
            Some(Command::Extension(i)) => match state.extensions.get(i as usize) {
                Some(e) => format!(
                    "{name}: {} ({} {})",
                    e.description,
                    tr("Erweiterung", "extension"),
                    e.ext_name
                ),
                None => format!("{name}: {}", tr("nicht belegt", "not assigned")),
            },
            Some(cmd) => format!("{name}: {}", command_description(&cmd)),
            None => format!("{name}: {}", tr("nicht belegt", "not assigned")),
        }
    } else {
        describe_plain_key(state, c)
    };
    vec![Effect::StopSpeech, speak(text, Priority::Interrupt)]
}

/// Zusatztaste allein in der Tastaturhilfe: nur ihren Namen sagen.
pub fn describe_modifier(c: u16) -> Vec<Effect> {
    vec![speak(key_name(c), Priority::Interrupt)]
}

/// Janus+K.
pub fn toggle_key_help(state: &mut State) -> Vec<Effect> {
    state.key_help = !state.key_help;
    let text = if state.key_help {
        tr(
            "Tastaturhilfe an. Drück eine Taste, Janus sagt, was sie tut. Janus plus K beendet.",
            "Keyboard help on. Press a key and Janus says what it does. Janus plus K ends.",
        )
    } else {
        tr("Tastaturhilfe aus", "Keyboard help off")
    };
    vec![Effect::StopSpeech, speak(text, Priority::Interrupt)]
}

// ───────────────────────── Kontextbezogene Hilfe ─────────────────────────

/// Janus+F1: was kann ich hier gerade tun?
pub fn context_help(state: &State) -> Vec<Effect> {
    let mut parts: Vec<String> = Vec::new();
    if state.key_help {
        parts.push(
            tr(
                "Die Tastaturhilfe ist an: Tasten werden nur beschrieben. Janus plus K beendet sie.",
                "Keyboard help is on: keys are only described. Janus plus K ends it.",
            )
            .into(),
        );
    }
    if let Some(step) = state.tutorial {
        parts.push(format!(
            "{} {}",
            tr("Du bist in der Einführung.", "You are in the introduction."),
            STEPS.get(step).map_or("", |s| tr(s.de, s.en))
        ));
        parts.push(tr("Escape beendet sie.", "Escape ends it.").into());
        return say_all(parts);
    }
    if let Some((mode, phase)) = state.voice {
        use crate::voice::{Phase, VoiceMode};
        parts.push(
            match (mode, phase) {
                (_, Phase::Recognizing) => tr(
                    "Janus erkennt gerade, was du gesagt hast.",
                    "Janus is recognizing what you said.",
                ),
                (VoiceMode::Command, Phase::Listening) => tr(
                    "Janus hört auf einen Sprachbefehl. Sprich, zum Beispiel: Wie spät ist es? Janus plus V beendet das Zuhören.",
                    "Janus is listening for a voice command. Speak, for example: What time is it? Janus plus V stops listening.",
                ),
                (VoiceMode::Dictation, Phase::Listening) => tr(
                    "Janus hört zu und schreibt dann in das Eingabefeld. Satzzeichen sprichst du aus, etwa Komma oder neue Zeile. Janus plus Umschalt plus V beendet das Zuhören.",
                    "Janus is listening and will then write into the edit field. Speak punctuation, such as comma or new line. Janus plus Shift plus V stops listening.",
                ),
            }
            .into(),
        );
        return say_all(parts);
    }
    if state.switcher.active {
        parts.push(
            tr(
                "Fensterwechsel: Tab oder Pfeile zum nächsten Fenster, Alt loslassen wechselt, Escape bricht ab.",
                "Switching windows: Tab or arrows for the next window, release Alt to switch, Escape cancels.",
            )
            .into(),
        );
        return say_all(parts);
    }
    match state.browse.as_ref() {
        Some(b) if !b.focus_mode => {
            let where_ = if b.region {
                tr(
                    "Du bist im Lesemodus für einen Bereich.",
                    "You are in browse mode for a region.",
                )
            } else if b.forced {
                tr(
                    "Du bist im Lesemodus für das ganze Fenster.",
                    "You are in browse mode for the whole window.",
                )
            } else {
                tr("Du bist im Lesemodus.", "You are in browse mode.")
            };
            parts.push(where_.into());
            parts.push(tr(
                "Pfeil hoch und runter: von Element zu Element. Pfeil links und rechts: Zeichen. \
                 H Überschrift, K Link, F Formularfeld, B Schalter, E Eingabefeld, T Tabelle, L Liste, mit Umschalt rückwärts. \
                 Eingabe aktiviert. Janus plus P sagt, wo das Element im Fenster liegt.",
                "Up and down arrow: element by element. Left and right arrow: characters. \
                 H heading, K link, F form field, B button, E edit field, T table, L list, with Shift backwards. \
                 Enter activates. Janus plus P says where the element is in the window.",
            ).into());
            parts.push(if b.region {
                tr(
                    "Janus plus Leertaste nimmt den nächstgrößeren Bereich, nach dem ganzen Fenster kommt der Fokusmodus.",
                    "Janus plus Space takes the next larger region, after the whole window comes focus mode.",
                )
                .into()
            } else {
                tr(
                    "Janus plus Leertaste schaltet in den Fokusmodus.",
                    "Janus plus Space switches to focus mode.",
                )
                .into()
            });
        }
        Some(_) => {
            parts.push(
                tr(
                    "Du bist im Fokusmodus: Die Tasten gehen an das Programm. Escape führt zurück in den Lesemodus, Janus plus Leertaste liest Bereich für Bereich.",
                    "You are in focus mode: keys go to the program. Escape returns to browse mode, Janus plus Space reads region by region.",
                )
                .into(),
            );
            if let Some(t) = focus_tip(state) {
                parts.push(t.into());
            }
        }
        None => {
            if let Some(t) = focus_tip(state) {
                parts.push(t.into());
            }
            parts.push(
                tr(
                    "Janus plus Leertaste: Lesemodus Bereich für Bereich. Janus plus Strg plus Leertaste: ganzes Fenster lesen.",
                    "Janus plus Space: browse mode region by region. Janus plus Control plus Space: read the whole window.",
                )
                .into(),
            );
        }
    }
    parts.push(
        tr(
            "Janus plus H: alle Tasten. Janus plus K: Tastaturhilfe. Janus plus E: Einführung.",
            "Janus plus H: all keys. Janus plus K: keyboard help. Janus plus E: introduction.",
        )
        .into(),
    );
    say_all(parts)
}

fn say_all(parts: Vec<String>) -> Vec<Effect> {
    vec![
        Effect::StopSpeech,
        speak(parts.join(" "), Priority::Interrupt),
    ]
}

/// Tipp für das Element mit dem Fokus.
fn focus_tip(state: &State) -> Option<&'static str> {
    let n = state.tree.get(state.focus.as_ref()?)?;
    Some(match n.role {
        Role::Edit | Role::Terminal => tr(
            "Eingabefeld: tippen schreibt, Pfeile bewegen den Cursor. Janus plus Umschalt plus V diktiert.",
            "Edit field: typing writes, arrows move the cursor. Janus plus Shift plus V dictates.",
        ),
        Role::Button => tr(
            "Schalter: Leertaste oder Eingabe drückt ihn.",
            "Button: Space or Enter presses it.",
        ),
        Role::CheckBox => tr(
            "Kontrollfeld: Leertaste schaltet es um.",
            "Check box: Space toggles it.",
        ),
        Role::RadioButton => tr(
            "Auswahlschalter: Pfeile wählen in der Gruppe.",
            "Radio button: arrows choose within the group.",
        ),
        Role::ComboBox => tr(
            "Ausklappliste: Pfeile wählen, Alt plus Pfeil runter klappt auf.",
            "Combo box: arrows choose, Alt plus Down arrow opens it.",
        ),
        Role::List | Role::ListItem => tr(
            "Liste: Pfeile wählen aus, Eingabe öffnet, Anfangsbuchstaben springen.",
            "List: arrows select, Enter opens, first letters jump.",
        ),
        Role::Table | Role::Cell => tr(
            "Tabelle: Pfeile bewegen sich durch Zeilen und Spalten, Eingabe öffnet.",
            "Table: arrows move through rows and columns, Enter opens.",
        ),
        Role::Tree | Role::TreeItem => tr(
            "Baum: Pfeil hoch und runter wählt, rechts klappt auf, links klappt zu.",
            "Tree: up and down select, right expands, left collapses.",
        ),
        Role::Menu | Role::MenuItem | Role::MenuBar => tr(
            "Menü: Pfeile wählen, Eingabe führt aus, Escape schließt.",
            "Menu: arrows select, Enter runs, Escape closes.",
        ),
        Role::Tab | Role::TabList => tr(
            "Register: Pfeil links und rechts wechselt, Tab geht in den Inhalt.",
            "Tab: left and right arrow switch, Tab moves into the content.",
        ),
        Role::Slider => tr(
            "Schieberegler: Pfeile ändern den Wert.",
            "Slider: arrows change the value.",
        ),
        Role::Link => tr("Link: Eingabe öffnet ihn.", "Link: Enter opens it."),
        _ => return None,
    })
}

// ───────────────────────── Einführung mit Übungen ─────────────────────────

struct Step {
    de: &'static str,
    en: &'static str,
    /// Die gesuchten Tasten fürs Übungsfenster (deutsch, englisch).
    keys: (&'static str, &'static str),
    /// Gesuchter Befehl; `None` = letzter Schritt, nur Ansage.
    expect: Option<Command>,
}

const STEPS: &[Step] = &[
    Step {
        de: "Willkommen bei Janus. Die Janus-Taste ist die Feststelltaste oder Einfügen. \
             Du hältst sie fest und drückst dazu eine weitere Taste. Escape beendet die Einführung jederzeit. \
             Erste Übung: Drück Janus plus T, dann hörst du den Fenstertitel.",
        en: "Welcome to Janus. The Janus key is Caps Lock or Insert. \
             You hold it and press another key. Escape ends the introduction at any time. \
             First exercise: press Janus plus T to hear the window title.",
        keys: ("Janus + T", "Janus + T"),
        expect: Some(Command::ReadTitle),
    },
    Step {
        de: "Drück Janus plus Tab. Janus sagt dir, wo der Fokus gerade ist.",
        en: "Press Janus plus Tab. Janus tells you where the focus is.",
        keys: ("Janus + Tab", "Janus + Tab"),
        expect: Some(Command::ReadFocus),
    },
    Step {
        de: "Mit Janus plus Pfeil rechts gehst du zum nächsten Objekt im Fenster, auch zu Dingen, die Tab nicht erreicht. Probier es.",
        en: "Janus plus Right arrow moves to the next object in the window, even to things Tab cannot reach. Try it.",
        keys: ("Janus + Pfeil rechts", "Janus + Right arrow"),
        expect: Some(Command::NextObject),
    },
    Step {
        de: "Janus plus P sagt dir, wo das aktuelle Element im Fenster liegt, zum Beispiel oben links. P wie Position. Probier es.",
        en: "Janus plus P tells you where the current element is in the window, for example top left. P for position. Try it.",
        keys: ("Janus + P", "Janus + P"),
        expect: Some(Command::ReportLocation),
    },
    Step {
        de: "Janus plus Leertaste schaltet den Lesemodus: Dann liest du mit den Pfeilen Element für Element. Drück Janus plus Leertaste.",
        en: "Janus plus Space switches browse mode: then you read element by element with the arrows. Press Janus plus Space.",
        keys: ("Janus + Leertaste", "Janus + Space"),
        expect: Some(Command::ToggleBrowseMode),
    },
    Step {
        de: "Janus plus Strg plus Leertaste liest gleich das ganze Fenster und alles vor. Steuerung hält das Vorlesen an. Probier es.",
        en: "Janus plus Control plus Space reads the whole window and everything in it. Control stops reading. Try it.",
        keys: ("Janus + Strg + Leertaste", "Janus + Ctrl + Space"),
        expect: Some(Command::ForceBrowseMode),
    },
    Step {
        de: "Janus plus K schaltet die Tastaturhilfe ein. Dann sagt Janus zu jeder Taste, was sie tut, ohne sie auszuführen. Drück Janus plus K.",
        en: "Janus plus K turns on keyboard help. Janus then says what each key does without running it. Press Janus plus K.",
        keys: ("Janus + K", "Janus + K"),
        expect: Some(Command::ToggleKeyHelp),
    },
    Step {
        de: "Drück ein paar Tasten und hör zu. Wenn du fertig bist, schalte die Tastaturhilfe mit Janus plus K wieder aus.",
        en: "Press a few keys and listen. When you are done, turn keyboard help off again with Janus plus K.",
        keys: ("Janus + K", "Janus + K"),
        expect: Some(Command::ToggleKeyHelp),
    },
    Step {
        de: "Janus plus F1 sagt dir jederzeit, was du gerade tun kannst. Probier es.",
        en: "Janus plus F1 tells you at any time what you can do right now. Try it.",
        keys: ("Janus + F1", "Janus + F1"),
        expect: Some(Command::ContextHelp),
    },
    Step {
        de: "Geschafft! Zum Merken: Janus plus H liest alle Tasten vor, Janus plus J öffnet die Einstellungen, \
             Janus plus B schaltet den Lesemodus beim Öffnen von Programmen ein und aus, \
             Janus plus V nimmt einen Sprachbefehl an, \
             Janus plus Q beendet Janus. Janus plus E startet diese Übungen wieder, \
             du findest sie auch im Startmenü unter Janus Übungen.",
        en: "Done! To remember: Janus plus H reads all keys, Janus plus J opens the settings, \
             Janus plus B turns browse mode on opening programs on and off, \
             Janus plus V takes a voice command, \
             Janus plus Q quits Janus. Janus plus E starts these exercises again, \
             you also find them in the start menu as Janus Exercises.",
        keys: ("", ""),
        expect: None,
    },
];

const PRAISE: [(&str, &str); 4] = [
    ("Richtig.", "Right."),
    ("Gut gemacht.", "Well done."),
    ("Prima.", "Great."),
    ("Genau.", "Exactly."),
];

/// Anzahl der Übungen (Schritte mit gesuchtem Befehl).
fn exercise_count() -> usize {
    STEPS.iter().filter(|s| s.expect.is_some()).count()
}

/// Was das Übungsfenster für diesen Schritt zeigt.
fn exercise_view(step: usize, feedback: &str, ok: Option<bool>) -> Effect {
    let s = STEPS.get(step);
    let done = s.map_or(true, |s| s.expect.is_none());
    Effect::Exercise(Box::new(crate::effect::ExerciseView {
        step: if done { 0 } else { step + 1 },
        total: exercise_count(),
        keys: s.map_or("", |s| tr(s.keys.0, s.keys.1)).to_string(),
        instruction: s.map_or("", |s| tr(s.de, s.en)).to_string(),
        feedback: feedback.to_string(),
        ok,
    }))
}

/// Janus+E: Einführung starten (oder von vorn beginnen).
pub fn start_tutorial(state: &mut State) -> Vec<Effect> {
    state.tutorial = Some(0);
    vec![
        Effect::StopSpeech,
        exercise_view(0, "", None),
        speak(tr(STEPS[0].de, STEPS[0].en), Priority::Interrupt),
    ]
}

/// Escape während der Einführung.
pub fn end_tutorial(state: &mut State) -> Vec<Effect> {
    state.tutorial = None;
    vec![
        Effect::StopSpeech,
        Effect::ExerciseClose,
        speak(
            tr(
                "Einführung beendet. Janus plus E startet sie wieder.",
                "Introduction ended. Janus plus E starts it again.",
            ),
            Priority::Interrupt,
        ),
    ]
}

/// Ein Janus-Befehl während der Einführung. `None` = normal ausführen.
pub fn tutorial_command(state: &mut State, cmd: Command) -> Option<Vec<Effect>> {
    let step = state.tutorial?;
    match cmd {
        Command::Tutorial => return Some(start_tutorial(state)),
        Command::QuitJanus => return None,
        _ => {}
    }
    let expected = STEPS.get(step).and_then(|s| s.expect);
    // Hilfen gehen immer, auch wenn sie gerade nicht gesucht sind.
    if expected != Some(cmd) && matches!(cmd, Command::ContextHelp | Command::Help) {
        return None;
    }
    if expected != Some(cmd) {
        let hint = STEPS.get(step).map_or("", |s| tr(s.de, s.en));
        let wrong = format!(
            "{} {}",
            tr("Nicht ganz, das war:", "Not quite, that was:"),
            command_description(&cmd)
        );
        return Some(vec![
            Effect::StopSpeech,
            Effect::Sound("error"),
            exercise_view(step, &wrong, Some(false)),
            speak(format!("{wrong} {hint}"), Priority::Interrupt),
        ]);
    }
    // Richtig: Befehl ausführen, damit man das Ergebnis hört, dann loben
    // und den nächsten Schritt ansagen (ohne das Ergebnis zu unterbrechen).
    let mut fx = on_command(state, cmd);
    let next = step + 1;
    let (pde, pen) = PRAISE[step % PRAISE.len()];
    let next_text = STEPS.get(next).map_or("", |s| tr(s.de, s.en));
    fx.push(Effect::Sound("page-loaded"));
    fx.push(exercise_view(next, tr(pde, pen), Some(true)));
    fx.push(speak(
        format!("{} {next_text}", tr(pde, pen)),
        Priority::Normal,
    ));
    if STEPS.get(next).is_some_and(|s| s.expect.is_some()) {
        state.tutorial = Some(next);
    } else {
        state.tutorial = None;
    }
    Some(fx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::Effect;
    use crate::keys::{on_key, KeyEvent};

    fn spoken(fx: &[Effect]) -> String {
        fx.iter()
            .filter_map(|e| match e {
                Effect::Speak { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" | ")
    }

    fn janus(s: &mut State, c: u16, t: u64) -> Vec<Effect> {
        let mut fx = on_key(s, KeyEvent::down(code::CAPSLOCK, t));
        fx.extend(on_key(s, KeyEvent::down(c, t + 1)));
        fx.extend(on_key(s, KeyEvent::up(c, t + 2)));
        fx.extend(on_key(s, KeyEvent::up(code::CAPSLOCK, t + 3)));
        fx
    }

    fn tap(s: &mut State, c: u16, t: u64) -> Vec<Effect> {
        let mut fx = on_key(s, KeyEvent::down(c, t));
        fx.extend(on_key(s, KeyEvent::up(c, t + 1)));
        fx
    }

    fn forwarded(fx: &[Effect]) -> bool {
        fx.iter().any(|e| matches!(e, Effect::ForwardKey { .. }))
    }

    fn exercise(fx: &[Effect]) -> Option<crate::effect::ExerciseView> {
        fx.iter().find_map(|e| match e {
            Effect::Exercise(v) => Some((**v).clone()),
            _ => None,
        })
    }

    #[test]
    fn exercise_window_follows_the_steps() {
        crate::i18n::set_thread_language(Some(crate::i18n::Lang::De));
        let mut s = State::new();
        let v = exercise(&janus(&mut s, code::E, 0)).expect("Fenster");
        assert_eq!(
            (v.step, v.total, v.keys.as_str(), v.ok),
            (1, 9, "Janus + T", None)
        );
        // Falsch: rot, gleiche Übung.
        let v = exercise(&janus(&mut s, code::P, 10)).expect("Fenster");
        assert_eq!((v.step, v.ok), (1, Some(false)));
        assert!(v.feedback.starts_with("Nicht ganz"), "{}", v.feedback);
        // Richtig: nächste Übung, grün.
        let v = exercise(&janus(&mut s, code::T, 20)).expect("Fenster");
        assert_eq!(
            (v.step, v.keys.as_str(), v.ok),
            (2, "Janus + Tab", Some(true))
        );
        // Escape schließt das Fenster.
        let fx = tap(&mut s, code::ESC, 30);
        assert!(fx.contains(&Effect::ExerciseClose), "{fx:?}");
    }

    #[test]
    fn key_help_describes_without_running() {
        let mut s = State::new();
        let t = spoken(&janus(&mut s, code::K, 0));
        assert!(t.starts_with("Tastaturhilfe an"), "{t}");
        // Janus+T wird nur beschrieben, nicht ausgeführt.
        let fx = janus(&mut s, code::T, 10);
        assert_eq!(spoken(&fx), "Janus plus T: Fenstertitel vorlesen");
        // Normale Taste: beschrieben, nicht ans Programm.
        let fx = tap(&mut s, code::TAB, 20);
        assert_eq!(spoken(&fx), "Tab: geht an das Programm");
        assert!(!forwarded(&fx));
        // Zusatztaste allein: nur der Name, nicht weitergereicht.
        let fx = on_key(&mut s, KeyEvent::down(code::LEFTALT, 30));
        assert_eq!(spoken(&fx), "Alt");
        assert!(!forwarded(&fx));
        let fx = tap(&mut s, code::TAB, 31);
        assert_eq!(spoken(&fx), "Alt plus Tab: Fenster wechseln");
        let fx = on_key(&mut s, KeyEvent::up(code::LEFTALT, 32));
        assert!(!forwarded(&fx));
        // Unbelegt.
        assert_eq!(
            spoken(&janus(&mut s, code::X, 40)),
            "Janus plus X: nicht belegt"
        );
        // Janus+K beendet.
        assert_eq!(spoken(&janus(&mut s, code::K, 50)), "Tastaturhilfe aus");
        assert!(forwarded(&tap(&mut s, code::TAB, 60)));
    }

    #[test]
    fn context_help_depends_on_mode() {
        use crate::event::Event;
        use crate::tree::{Node, NodeId};
        let mut s = State::new();
        s.settings.general.browse_on_open = false;
        for (n, p) in [
            (Node::new("app", Role::Application, "Dateien"), None),
            (Node::new("win", Role::Window, "Home"), Some("app")),
            (Node::new("list", Role::List, "Dateien"), Some("win")),
        ] {
            crate::reducer::reduce(
                &mut s,
                Event::NodeAdded {
                    node: n,
                    parent: p.map(NodeId::new),
                }
                .into(),
            );
        }
        crate::reducer::reduce(&mut s, Event::FocusChanged(NodeId::new("list")).into());
        let t = spoken(&janus(&mut s, 59, 0));
        assert!(t.starts_with("Liste: Pfeile wählen aus"), "{t}");
        assert!(t.contains("Janus plus K: Tastaturhilfe"), "{t}");
        // Im Lesemodus (Bereich): Lesetasten.
        crate::reducer::reduce(&mut s, Command::RegionBrowseMode.into());
        crate::reducer::reduce(&mut s, Event::SubtreeLoaded(NodeId::new("list")).into());
        let t = spoken(&janus(&mut s, 59, 10));
        assert!(
            t.starts_with("Du bist im Lesemodus für einen Bereich."),
            "{t}"
        );
        assert!(t.contains("H Überschrift"), "{t}");
        // Fokusmodus.
        janus(&mut s, code::SPACE, 20); // Bereich → Fenster
        crate::reducer::reduce(&mut s, Event::SubtreeLoaded(NodeId::new("win")).into());
        janus(&mut s, code::SPACE, 30); // → Fokusmodus (Lesemodus weg)
        let t = spoken(&janus(&mut s, 59, 40));
        assert!(!t.contains("H Überschrift"), "{t}");
    }

    #[test]
    fn tutorial_waits_for_the_right_keys() {
        let mut s = State::new();
        let t = spoken(&janus(&mut s, code::E, 0));
        assert!(t.starts_with("Willkommen bei Janus"), "{t}");
        // Falsche Kombination: Hinweis, nichts ausgeführt, Schritt bleibt.
        let fx = janus(&mut s, code::TAB, 10);
        assert!(fx.contains(&Effect::Sound("error")));
        assert!(spoken(&fx).starts_with("Nicht ganz, das war: Fokus vorlesen"));
        assert_eq!(s.tutorial, Some(0));
        // Richtig: Ergebnis, Lob, nächster Schritt.
        let t = spoken(&janus(&mut s, code::T, 20));
        assert!(t.contains("Richtig. Drück Janus plus Tab"), "{t}");
        assert_eq!(s.tutorial, Some(1));
        // Normale Tasten gehen weiter ans Programm.
        assert!(forwarded(&tap(&mut s, code::DOWN, 30)));
        // Janus+F1 sagt den aktuellen Schritt.
        let t = spoken(&janus(&mut s, 59, 35));
        assert!(
            t.contains("Du bist in der Einführung. Drück Janus plus Tab"),
            "{t}"
        );
        // Escape beendet.
        let fx = tap(&mut s, code::ESC, 40);
        assert!(spoken(&fx).starts_with("Einführung beendet"));
        assert!(!forwarded(&fx));
        assert_eq!(s.tutorial, None);
    }

    #[test]
    fn tutorial_runs_to_the_end() {
        let mut s = State::new();
        janus(&mut s, code::E, 0);
        let mut t = 10;
        for c in [code::T, code::TAB, code::RIGHT, code::P, code::SPACE] {
            janus(&mut s, c, t);
            t += 10;
        }
        // Janus+Strg+Leertaste
        on_key(&mut s, KeyEvent::down(code::CAPSLOCK, t));
        on_key(&mut s, KeyEvent::down(code::LEFTCTRL, t + 1));
        on_key(&mut s, KeyEvent::down(code::SPACE, t + 2));
        on_key(&mut s, KeyEvent::up(code::SPACE, t + 3));
        on_key(&mut s, KeyEvent::up(code::LEFTCTRL, t + 4));
        on_key(&mut s, KeyEvent::up(code::CAPSLOCK, t + 5));
        assert_eq!(s.tutorial, Some(6));
        janus(&mut s, code::K, 200);
        assert!(s.key_help);
        assert_eq!(
            spoken(&tap(&mut s, code::H, 210)),
            "H: geht an das Programm"
        );
        janus(&mut s, code::K, 220);
        assert!(!s.key_help);
        let last = spoken(&janus(&mut s, 59, 230));
        assert!(last.contains("Geschafft!"), "{last}");
        assert_eq!(s.tutorial, None);
    }
}

/// Alle neuen Funktionen müssen auch auf Englisch vollständig sein: Hier
/// läuft einmal alles in englischer Oberfläche, und nichts Gesprochene darf
/// deutsch sein.
#[cfg(test)]
mod english {
    use super::*;
    use crate::effect::{Action, Rect};
    use crate::event::Event;
    use crate::i18n::{set_thread_language, Lang};
    use crate::keys::{on_key, KeyEvent};
    use crate::reducer::reduce;
    use crate::tree::{Node, NodeId};

    const GERMAN: [&str; 16] = [
        "ä",
        "ö",
        "ü",
        "ß",
        "Ä",
        "Ö",
        "Ü",
        " und ",
        "nicht",
        "Bereich",
        "Fenster",
        "Taste",
        "Schalter",
        "Lesemodus",
        "Fokusmodus",
        "Einführung",
    ];

    fn check(fx: &[Effect], what: &str) {
        for e in fx {
            let t = match e {
                Effect::Speak { text, .. } => text,
                Effect::LargePrint { text, .. } => text,
                _ => continue,
            };
            for g in GERMAN {
                assert!(!t.contains(g), "{what}: deutsch ({g:?}) in {t:?}");
            }
        }
    }

    fn janus(s: &mut State, c: u16, t: u64, mods: &[u16]) -> Vec<Effect> {
        let mut fx = on_key(s, KeyEvent::down(code::CAPSLOCK, t));
        for m in mods {
            fx.extend(on_key(s, KeyEvent::down(*m, t)));
        }
        fx.extend(on_key(s, KeyEvent::down(c, t + 1)));
        fx.extend(on_key(s, KeyEvent::up(c, t + 2)));
        for m in mods {
            fx.extend(on_key(s, KeyEvent::up(*m, t + 3)));
        }
        fx.extend(on_key(s, KeyEvent::up(code::CAPSLOCK, t + 4)));
        fx
    }

    #[test]
    fn everything_new_speaks_english() {
        set_thread_language(Some(Lang::En));
        let mut s = State::new();
        s.settings.vision.large_print = true;
        s.settings.vision.focus_frame = true;
        for (n, p) in [
            (Node::new("app", Role::Application, "Files"), None),
            (Node::new("win", Role::Window, "Home"), Some("app")),
            (Node::new("tb", Role::ToolBar, "Format"), Some("win")),
            (Node::new("ok", Role::Button, "OK"), Some("tb")),
            (Node::new("list", Role::List, "Files"), Some("win")),
        ] {
            reduce(
                &mut s,
                Event::NodeAdded {
                    node: n,
                    parent: p.map(NodeId::new),
                }
                .into(),
            );
        }
        let mut all = Vec::new();
        all.extend(reduce(
            &mut s,
            Event::FocusChanged(NodeId::new("ok")).into(),
        ));
        all.extend(reduce(
            &mut s,
            Event::SubtreeLoaded(NodeId::new("win")).into(),
        ));
        let mut t = 0;
        let mut step = |s: &mut State, c: u16, mods: &[u16], all: &mut Vec<Effect>| {
            t += 10;
            all.extend(janus(s, c, t, mods));
        };
        for c in [
            code::F1,
            code::H,
            code::SPACE,
            code::SPACE,
            code::SPACE,
            code::SPACE,
        ] {
            step(&mut s, c, &[], &mut all);
            all.extend(reduce(
                &mut s,
                Event::SubtreeLoaded(NodeId::new("tb")).into(),
            ));
            all.extend(reduce(
                &mut s,
                Event::SubtreeLoaded(NodeId::new("win")).into(),
            ));
        }
        step(&mut s, code::SPACE, &[code::LEFTCTRL], &mut all);
        all.extend(reduce(
            &mut s,
            Event::SubtreeLoaded(NodeId::new("win")).into(),
        ));
        step(&mut s, code::F1, &[], &mut all);
        step(&mut s, code::B, &[], &mut all);
        step(&mut s, code::B, &[], &mut all);
        // Position
        step(&mut s, code::P, &[], &mut all);
        if let Some(q) = s.location.clone() {
            for (id, r) in [(q.target, (700, 10, 50, 20)), (q.window, (0, 0, 800, 600))] {
                all.extend(reduce(
                    &mut s,
                    Event::Extents {
                        id,
                        rect: Rect {
                            x: r.0,
                            y: r.1,
                            w: r.2,
                            h: r.3,
                        },
                    }
                    .into(),
                ));
            }
        }
        // Tastaturhilfe
        step(&mut s, code::K, &[], &mut all);
        for c in [code::TAB, code::H, code::ESC] {
            all.extend(on_key(&mut s, KeyEvent::down(c, 900)));
            all.extend(on_key(&mut s, KeyEvent::up(c, 901)));
        }
        step(&mut s, code::T, &[], &mut all);
        step(&mut s, code::B, &[], &mut all);
        step(&mut s, code::K, &[], &mut all);
        // Einführung: einmal falsch, einmal richtig, Hilfe, Escape
        step(&mut s, code::E, &[], &mut all);
        step(&mut s, code::TAB, &[], &mut all);
        step(&mut s, code::T, &[], &mut all);
        step(&mut s, code::F1, &[], &mut all);
        all.extend(on_key(&mut s, KeyEvent::down(code::ESC, 2000)));
        check(&all, "English UI");
        let spoken: Vec<&Effect> = all
            .iter()
            .filter(|e| matches!(e, Effect::Speak { .. }))
            .collect();
        assert!(spoken.len() > 20, "zu wenig geprüft: {}", spoken.len());
        assert!(all
            .iter()
            .any(|e| matches!(e, Effect::Platform(Action::GetExtents(_)))));
        set_thread_language(None);
    }
}

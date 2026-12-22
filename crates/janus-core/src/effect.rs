//! Alles, was aus dem Reducer herauskommt. Die "Shell" führt die Effekte aus.

use crate::tree::NodeId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    /// Normale Ansage, wird hinten angestellt.
    Normal,
    /// Unterbricht alles, was gerade gesprochen wird (Fokuswechsel).
    Interrupt,
}

/// Aktionen, die zurück an die Plattform gehen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Standardaktion (AT-SPI `Action.DoAction(0)`, UIA `InvokePattern.Invoke`).
    Activate(NodeId),
    /// Fokus setzen (AT-SPI `Component.GrabFocus`, UIA `SetFocus`).
    Focus(NodeId),
    /// Ganzen Teilbaum laden (Webseite für den Lesemodus). Das Backend
    /// meldet sich danach mit `Event::SubtreeLoaded`.
    LoadSubtree(NodeId),
    /// Wie `LoadSubtree`, liest aber auch schon bekannte Objekte frisch
    /// (Janus+F5, erzwungener Lesemodus).
    ReloadSubtree(NodeId),
    /// Nur die Kinder eines Knotens laden (für die Objektnavigation). Das
    /// Backend antwortet mit `Event::ChildrenChanged`.
    LoadChildren(NodeId),
    /// Textcursor setzen (AT-SPI `Text.SetCaretOffset`), z. B. per Routing-Taste.
    SetCaret(NodeId, usize),
    /// Text eingeben, als hätte man ihn getippt (Braille-Tastatur).
    /// AT-SPI: `DeviceEventController.GenerateKeyboardEvent` mit KEY_STRING.
    TypeText(String),
    /// Bildschirmrechteck eines Objekts holen (AT-SPI `Component.GetExtents`)
    /// für den Fokusrahmen. Antwort kommt als `Event::Extents`.
    GetExtents(NodeId),
}

/// Fokusrahmen: Rechteck, Farbe (0xRRGGBB) und Breite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighlightFrame {
    pub rect: Rect,
    pub color: u32,
    pub width: i32,
}

/// Rechteck auf dem Bildschirm (Pixel).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Anfragen an den Fensterumschalter der Plattform (siehe [`crate::switcher`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwitcherRequest {
    /// Fensterliste holen, Antwort kommt als `Event::WindowList`.
    List,
    /// Dieses Fenster nach vorne holen.
    Activate(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Speak {
        text: String,
        priority: Priority,
    },
    StopSpeech,
    /// Text auf die Braillezeile schreiben, `cursor` ist die Zelle des Cursors.
    Braille {
        text: String,
        cursor: Option<usize>,
    },
    /// Kurzer Ton, z. B. für "Ende erreicht" (Name der Klangdatei).
    Sound(&'static str),
    Platform(Action),
    /// Taste an die Anwendung weiterreichen (über uinput bzw. SendInput).
    ForwardKey {
        code: u16,
        value: i32,
    },
    /// Fensterumschalter der Plattform (Alt+Tab).
    Switcher(SwitcherRequest),
    /// Einstellungsfenster öffnen.
    OpenSettings,
    /// Fokusrahmen zeichnen (`None` = ausblenden).
    Highlight(Option<HighlightFrame>),
    /// Text im Großschrift-Fenster zeigen (öffnet es bei Bedarf).
    LargePrint {
        text: String,
        size: i32,
        colors: crate::settings::PrintColors,
    },
    /// Großschrift-Fenster schließen.
    LargePrintClose,
    /// Übungsfenster zeigen oder auffrischen (für Trainer und Lehrer, die
    /// mitsehen): welche Übung, welche Tasten, Anleitung, Rückmeldung.
    Exercise(Box<ExerciseView>),
    /// Übungsfenster schließen.
    ExerciseClose,
    /// Geänderte Einstellungen in settings.ini speichern (z. B. nach einer
    /// Tastenkombination, die eine Einstellung umschaltet).
    SaveSettings(Box<crate::settings::Settings>),
    /// Spracheingabe: Mikrofon öffnen und zuhören. Das Ergebnis kommt als
    /// `Input::Voice` zurück.
    Listen(Box<crate::voice::ListenRequest>),
    /// Spracheingabe: jetzt aufhören zuzuhören und das Gehörte erkennen.
    ListenStop,
    /// Uhrzeit (`date: false`) oder Datum ansagen; die Shell kennt die Uhr und
    /// formuliert mit [`crate::voice::clock_text`].
    AnnounceClock {
        date: bool,
    },
    /// Nachricht an eine Erweiterung (Taste gedrückt, Fokus, Fenster).
    ToExtension {
        ext: String,
        message: crate::extension::ExtOut,
    },
    /// Erweiterungen neu suchen und starten.
    ReloadExtensions,
    /// Janus beenden.
    Quit,
}

/// Was das Übungsfenster zeigt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExerciseView {
    /// Nummer der Übung, ab 1; 0 = fertig.
    pub step: usize,
    pub total: usize,
    /// Die gesuchten Tasten, zum Beispiel „Janus + T“.
    pub keys: String,
    /// Die Anleitung, wie Janus sie vorliest.
    pub instruction: String,
    /// Rückmeldung zum letzten Versuch („Richtig.“ / „Nicht ganz …“).
    pub feedback: String,
    /// `Some(true)` richtig, `Some(false)` falsch, `None` noch kein Versuch.
    pub ok: Option<bool>,
}

impl ExerciseView {
    /// Eine Zeile für das Fenster (Tabulator-getrennt, ohne Zeilenumbrüche).
    pub fn to_line(&self) -> String {
        let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
        format!(
            "{}\t{}\t{}\t{}\t{}\t{}",
            self.step,
            self.total,
            clean(&self.keys),
            clean(&self.instruction),
            clean(&self.feedback),
            match self.ok {
                Some(true) => "1",
                Some(false) => "0",
                None => "-",
            }
        )
    }
}

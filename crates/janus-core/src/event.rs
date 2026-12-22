//! Alles, was in den Reducer hineingeht.

use crate::keys::KeyEvent;
use crate::tree::{Node, NodeId, StateSet};

/// Ereignisse aus der Plattform (AT-SPI-Signale bzw. UIA-Events).
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Das Backend konnte ein Objekt nicht direkt aktivieren, hat ihm aber
    /// den Fokus gegeben: Janus drückt jetzt die Eingabetaste dafür.
    PressEnter(NodeId),
    /// Antwort auf `Action::GetExtents`: wo das Objekt auf dem Bildschirm ist.
    Extents {
        id: NodeId,
        rect: crate::effect::Rect,
    },
    /// Ein Knoten ist neu oder wurde aktualisiert.
    NodeAdded {
        node: Node,
        parent: Option<NodeId>,
    },
    /// Eigenschaften eines bekannten Knotens haben sich geändert (Name, Text,
    /// Zustände …). Elternknoten und Kinder bleiben, wie sie sind.
    NodeUpdated(Node),
    /// Ein Teilbaum (z. B. eine ganze Webseite) ist fertig geladen.
    SubtreeLoaded(NodeId),
    /// Ein Knoten (samt Unterbaum) ist verschwunden.
    NodeRemoved(NodeId),
    /// Reihenfolge der Kinder eines Knotens (nach dem Nachladen).
    ChildrenChanged {
        parent: NodeId,
        children: Vec<NodeId>,
    },
    /// Der Tastaturfokus ist auf diesen Knoten gewandert.
    FocusChanged(NodeId),
    NameChanged {
        id: NodeId,
        name: String,
    },
    ValueChanged {
        id: NodeId,
        value: String,
    },
    StateChanged {
        id: NodeId,
        state: StateSet,
        enabled: bool,
    },
    /// Text wurde eingefügt, z. B. neue Zeilen in einem Terminal.
    TextInserted {
        id: NodeId,
        text: String,
    },
    /// Ein Eintrag wurde ausgewählt (Liste, Baum, Tabelle, Register), während
    /// der Fokus auf dem Behälter bleibt.
    Selected(NodeId),
    /// Der Textcursor hat sich bewegt; das Backend hat schon bestimmt, was
    /// vorzulesen ist (Zeichen, Wort oder Zeile).
    Caret {
        id: NodeId,
        unit: CaretUnit,
        text: String,
    },
    /// Text wurde getippt oder gelöscht (Tastaturecho).
    Echo {
        id: NodeId,
        text: String,
    },
    /// Die Wine-Brücke hat sich verbunden (`true`) oder getrennt (`false`).
    BridgeConnected(bool),
    /// Ein anderes Fenster ist nach vorne gekommen (vom Fenstermanager).
    /// `wine` sagt, ob es zu einem Windows-Programm unter Wine gehört.
    ForegroundChanged {
        title: String,
        app: String,
        wine: bool,
    },
    /// Eine Anwendung möchte etwas ansagen (UIA Notification, AT-SPI Announcement).
    Announcement {
        text: String,
        important: bool,
    },
    /// Eine ganze Tabellenzeile ist ausgewählt; `id` ist ihre erste Zelle,
    /// `text` alle Spalten (z. B. "brief.txt, Text, 2 KiB, gestern").
    RowSelected {
        id: NodeId,
        text: String,
    },
    /// Aktuelle Textzeile am Cursor (für die Braillezeile). `cursor` ist die
    /// Spalte in Zeichen.
    BrailleLine {
        id: NodeId,
        line: String,
        cursor: usize,
        /// Position des Zeilenanfangs im ganzen Text (für Routing-Tasten).
        start: usize,
    },
    /// Etwa eine halbe Sekunde nach einem Fensterwechsel (kein Wine). Hat das
    /// Programm bis dahin keinen Fokus gemeldet, sagt Janus den Titel an.
    ForegroundSettled {
        title: String,
    },
    /// Die Plattform kann Fenster auflisten und nach vorne holen: Janus
    /// übernimmt Alt+Tab. `name` sagt, wie (z. B. "X11", "Wayland").
    SwitcherReady {
        name: String,
    },
    /// Antwort auf [`SwitcherRequest::List`](crate::effect::SwitcherRequest).
    WindowList(Vec<crate::switcher::WindowEntry>),
}

/// Was nach einer Cursorbewegung gelesen wird.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaretUnit {
    Char,
    Word,
    Line,
}

/// Befehle des Benutzers, unabhängig davon, ob sie von der Tastatur oder
/// von einer Braillezeile kommen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Aktuellen Fokus vorlesen (NVDA: Einfg+Tab).
    ReadFocus,
    /// Fenstertitel vorlesen (NVDA: Einfg+T).
    ReadTitle,
    /// Objektnavigation: nächstes, voriges, Eltern, erstes Kind.
    NextObject,
    PrevObject,
    ParentObject,
    FirstChildObject,
    /// Navigator wieder auf den Fokus setzen.
    NavigatorToFocus,
    /// Standardaktion am Navigatorobjekt ausführen (klicken).
    Activate,
    /// Sprache sofort anhalten.
    StopSpeech,
    /// Braillezeile weiterblättern.
    BrailleScrollForward,
    BrailleScrollBack,
    /// Janus+Leertaste: im Lesemodus des ganzen Dokuments in den Fokusmodus,
    /// sonst Bereich für Bereich bis zum ganzen Fenster, dann Fokusmodus.
    ToggleBrowseMode,
    /// Lesemodus für das aktuelle Fenster erzwingen, auch wenn Janus es nicht
    /// als Dokument erkennt (Janus+Strg+Leertaste).
    ForceBrowseMode,
    /// Bereichsweiser Lesemodus: nur der Bereich um den Fokus, z. B. eine
    /// Symbolleiste oder ein Dialog. Wiederholt: nächstgrößerer Bereich
    /// (Janus+Leertaste außerhalb von Dokumenten).
    RegionBrowseMode,
    /// Zurück zum nächstkleineren Bereich (Janus+Umschalt+Leertaste).
    SmallerRegion,
    /// Puffer des Lesemodus neu aufbauen (NVDA: Einfg+F5).
    RefreshBuffer,
    /// Wie VoiceOver: mit dem Objekt interagieren (in Symbolleiste, Liste,
    /// Gruppe hineingehen) bzw. die Interaktion beenden – je nachdem, ob das
    /// Objekt etwas enthält (derzeit ohne eigene Taste).
    ToggleInteraction,
    /// Mit dem Objekt interagieren (Janus+Umschalt+Pfeil runter).
    Interact,
    /// Interaktion beenden (Janus+Umschalt+Pfeil hoch).
    StopInteract,
    /// Aktuelle Zeile vorlesen (im Lesemodus) bzw. den Fokus.
    ReadLine,
    /// Kurze Hilfe zu den Tasten ansagen.
    Help,
    /// Braillezeile: Zeile hoch/runter (im Lesemodus zeilenweise, sonst
    /// Objekt für Objekt).
    BrailleLineUp,
    BrailleLineDown,
    /// Braillezeile: an den Anfang/ans Ende (Lesemodus).
    BrailleTop,
    BrailleBottom,
    /// Routing-Taste über Zelle n (ab 0): Cursor dorthin bzw. aktivieren.
    Route(usize),
    /// Einstellungsfenster öffnen (Janus+J, wie bei JAWS).
    OpenSettings,
    /// "Lesemodus beim Öffnen" ein- und ausschalten (Janus+B).
    ToggleBrowseOnOpen,
    /// Tastaturhilfe an/aus: Tasten nur beschreiben (Janus+K).
    ToggleKeyHelp,
    /// Kontextbezogene Hilfe: was kann ich hier tun? (Janus+F1)
    ContextHelp,
    /// Einführung mit Übungen (Janus+E).
    Tutorial,
    /// Janus beenden (Janus+Q).
    QuitJanus,
    /// Wo im Fenster ist das aktuelle Element? (Janus+P, „Position“ – deutsch wie englisch)
    ReportLocation,
    /// Spracheingabe: Sprachbefehl sprechen (Janus+V, „Voice“). Nochmal
    /// gedrückt: aufhören zuzuhören und erkennen.
    VoiceCommand,
    /// Spracheingabe: Text in das Eingabefeld diktieren (Janus+Umschalt+V).
    Dictate,
    /// Spracherkennung zwischen Vosk und Whisper umschalten (Janus+Strg+V).
    SwitchVoiceEngine,
    /// Uhrzeit ansagen (Janus+F12, wie bei NVDA).
    AnnounceTime,
    /// Datum ansagen (Janus+Umschalt+F12).
    AnnounceDate,
    /// Befehl einer Erweiterung (Platz in `State::extensions`).
    Extension(u16),
    /// Erweiterungen neu laden (`janus-ext`, Fernsteuerung), ohne Taste.
    ReloadExtensions,
}

/// Eingabe für den Reducer.
#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Event(Event),
    Command(Command),
    /// Die Braillezeile hat sich gemeldet und ihre Breite mitgeteilt.
    BrailleDisplayReady {
        cells: usize,
    },
    /// Ein Tastendruck von der globalen Tastatur (evdev, Keyboard-Hook) oder
    /// aus der Konsole. Der Kern entscheidet, ob er ihn selbst verwendet oder
    /// an die Anwendung weiterreicht ([`crate::Effect::ForwardKey`]).
    Key(KeyEvent),
    /// Ein Backend ist ausgefallen oder hat ein Problem.
    BackendError(String),
    /// Die Einstellungsdatei hat sich geändert.
    Settings(Box<crate::settings::Settings>),
    /// Auf der Braillezeile getippter Text (Braille-Tastatur).
    BrailleText(String),
    /// Sondertaste von der Braillezeile (Eingabe, Pfeile …) als
    /// evdev-Tastencode, mit Umschalt/Strg/Alt/Super.
    BrailleKey {
        code: u16,
        shift: bool,
        ctrl: bool,
        alt: bool,
        meta: bool,
    },
    /// Nachricht von oder über Erweiterungen (aus der Shell).
    Extension(crate::extension::ExtInput),
    /// Nachricht der Spracheingabe (Aufnahme und Erkennung laufen in der Shell).
    Voice(crate::voice::VoiceEvent),
    /// Janus soll sich beenden.
    Quit,
}

impl From<Event> for Input {
    fn from(e: Event) -> Self {
        Input::Event(e)
    }
}

impl From<Command> for Input {
    fn from(c: Command) -> Self {
        Input::Command(c)
    }
}

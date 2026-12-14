//! # janus-core
//!
//! Der plattformunabhängige Kern von Janus. Die Idee stammt aus Verbatim
//! ("functional core, imperative shell"):
//!
//! ```text
//!   Plattform (AT-SPI / UIA)  ──Event──┐
//!   Tastatur / Braillezeile   ──Command┤──► reduce(state, input) ──► Vec<Effect>
//!                                       │                               │
//!                                       └──── State (Baum im Speicher) ◄┘
//! ```
//!
//! `reduce` ist eine reine Funktion: Sie verändert nur den [`State`] und gibt
//! Effekte zurück (Sprechen, Braille schreiben, Aktion ausführen). Sie ruft
//! selbst nie eine Plattform-API auf. Dadurch lässt sich die ganze Logik ohne
//! Windows, ohne Linux-Desktop und ohne Sprachausgabe testen.
//!
//! Alles Plattformabhängige steckt hinter den Traits in [`platform`].

pub mod bridge;
pub mod browse;
pub mod effect;
pub mod event;
pub mod extension;
pub mod i18n;
pub mod json;
pub mod keys;
pub mod learn;
pub mod platform;
pub mod reducer;
pub mod settings;
pub mod sounds;
pub mod switcher;
pub mod tree;
pub mod version;
pub mod vision;
pub mod voice;

pub use effect::{Action, Effect, HighlightFrame, Priority, Rect, SwitcherRequest};
pub use event::{CaretUnit, Command, Event, Input};
pub use keys::KeyEvent;
pub use platform::{
    AccessibilityBackend, BrailleOutput, InputSource, KeySink, SpeechOutput, WindowSwitcher,
};
pub use reducer::{reduce, State};
pub use settings::Settings;
pub use sounds::{RoleSounds, SoundConfig};
pub use switcher::WindowEntry;
pub use tree::{Node, NodeId, Role, StateSet, Tree};

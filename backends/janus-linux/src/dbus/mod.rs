//! Ein kleiner D-Bus-Client in reinem Rust, ohne externe Crates.
//!
//! Er kann genau das, was ein Screenreader braucht: Methoden aufrufen,
//! Eigenschaften lesen, Signale empfangen – und für Tests auch selbst
//! Objekte anbieten. Für mehr (z. B. Datei-Deskriptoren) später `zbus` nehmen.

pub mod conn;
pub mod wire;

pub use conn::{Connection, Error, Message, MsgType};
pub use wire::Value;

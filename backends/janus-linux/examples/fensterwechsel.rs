//! Prüft die Fenstererkennung mit einem echten X-Server (z. B. Xvfb):
//!
//! ```sh
//! xvfb-run -a cargo run -p janus-linux --example fensterwechsel
//! ```
//!
//! Legt zwei Fenster an (ein Linux-Terminal und einen Wine-Editor), setzt
//! nacheinander das aktive Fenster wie ein Fenstermanager und zeigt, was
//! Janus daraus erkennt.

use janus_core::{Event, Input};
use janus_linux::x11::{make_window_for_test, set_active_for_test, start_watcher, X11};
use std::time::Duration;

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let mut x = X11::connect()?;
    let term = make_window_for_test(
        &mut x,
        "werwoelfchen@rechner: ~",
        "gnome-terminal-server\0Gnome-terminal\0",
    )?;
    let note = make_window_for_test(&mut x, "Unbenannt - Editor", "notepad.exe\0notepad.exe\0")?;
    set_active_for_test(&mut x, term)?;
    // Rundreise, damit alles beim Server angekommen ist.
    x.intern_atom("_NET_ACTIVE_WINDOW")?;
    start_watcher(tx, None)?;
    for w in [note, term, note] {
        std::thread::sleep(Duration::from_millis(200));
        set_active_for_test(&mut x, w)?;
        x.intern_atom("_NET_ACTIVE_WINDOW")?;
    }
    let mut seen = 0;
    while let Ok(Input::Event(Event::ForegroundChanged { title, app, wine })) =
        rx.recv_timeout(Duration::from_secs(2))
    {
        println!(
            "Fenster vorne: {title:?}, Programm {app:?}, Wine: {}",
            if wine { "ja" } else { "nein" }
        );
        seen += 1;
    }
    if seen < 4 {
        return Err(format!("nur {seen} von 4 Wechseln erkannt").into());
    }
    println!("Fenstererkennung funktioniert.");
    Ok(())
}

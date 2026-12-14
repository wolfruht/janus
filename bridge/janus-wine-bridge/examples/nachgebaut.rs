//! Führt die Wine-Brücke mit nachgebauten Windows-Fenstern vor – ganz ohne
//! Wine. Janus muss laufen; die Verbindungsdaten kommen aus
//! `$XDG_RUNTIME_DIR/janus/bridge` (oder `JANUS_BRIDGE`).
//!
//! ```sh
//! cargo run -p janus-wine-bridge --example nachgebaut
//! ```
//!
//! Spielt den Dialog "Speichern unter" von Notepad vor: Fokus im Feld
//! Dateiname, nach 1,5 s auf dem Kontrollfeld, nach 4 s in der Liste.
//! Befehle von Janus (Aktivieren, Fokus) werden ausgeführt.

use janus_core::bridge::{BridgeCmd, BridgeMsg};
use janus_wine_bridge::fake::FakeApi;
use janus_wine_bridge::{Bridge, ConnInfo};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::time::Duration;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let info = ConnInfo::find().ok_or("Janus läuft nicht (keine Verbindungsdaten)")?;
    let stream = TcpStream::connect(("127.0.0.1", info.port))?;
    let mut w = stream.try_clone()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stream).lines().map_while(Result::ok) {
            if let Some(c) = BridgeCmd::decode(&line) {
                let _ = tx.send(c);
            }
        }
    });
    writeln!(
        w,
        "{}",
        BridgeMsg::Hello {
            version: "nachgebaut".into(),
            token: info.token
        }
        .encode()
    )?;
    let mut b = Bridge::new(FakeApi::save_dialog());
    for tick in 0..60 {
        while let Ok(c) = rx.try_recv() {
            println!(
                "[Brücke] Befehl von Janus: {}",
                c.encode().replace('\t', " ")
            );
            b.command(&c);
        }
        match tick {
            15 => b.api.set_focus_for_test(0x103),
            40 => b.api.set_focus_for_test(0x105),
            _ => {}
        }
        for m in b.tick() {
            writeln!(w, "{}", m.encode())?;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

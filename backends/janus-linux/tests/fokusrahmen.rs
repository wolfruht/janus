//! Fokusrahmen gegen einen echten (virtuellen) X-Server.
//! Läuft nur, wenn `Xvfb` installiert ist; sonst wird der Test übersprungen.

use janus_core::{HighlightFrame, Rect};
use janus_linux::focus_frame::FocusFrame;
use std::process::{Child, Command, Stdio};

struct Xvfb(Child);
impl Drop for Xvfb {
    fn drop(&mut self) {
        let _ = Command::new("kill")
            .args(["-TERM", &self.0.id().to_string()])
            .status();
        let _ = self.0.wait();
    }
}

fn free_display(from: u32) -> u32 {
    (from..from + 50)
        .find(|n| !std::path::Path::new(&format!("/tmp/.X{n}-lock")).exists())
        .unwrap_or(from)
}

fn start_xvfb(n: u32) -> Option<Xvfb> {
    let child = Command::new("Xvfb")
        .arg(format!(":{n}"))
        .args(["-nolisten", "tcp"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    for _ in 0..50 {
        if std::path::Path::new(&format!("/tmp/.X11-unix/X{n}")).exists() {
            std::thread::sleep(std::time::Duration::from_millis(100));
            return Some(Xvfb(child));
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    None
}

#[test]
fn rahmen_zeigen_umfaerben_ausblenden() {
    let n = free_display(140);
    let Some(_xvfb) = start_xvfb(n) else {
        eprintln!("Xvfb fehlt, Test übersprungen");
        return;
    };
    std::env::set_var("DISPLAY", format!(":{n}"));
    std::env::remove_var("XAUTHORITY");
    std::env::remove_var("XDG_SESSION_TYPE");
    let mut f = FocusFrame::new().expect("Rahmen anlegen");
    let frame = |color| HighlightFrame {
        rect: Rect {
            x: 100,
            y: 80,
            w: 300,
            h: 60,
        },
        color,
        width: 6,
    };
    f.show(&frame(0xFF8000)).expect("zeigen");
    f.show(&frame(0x20E020)).expect("umfärben");
    f.hide().expect("ausblenden");
    f.hide().expect("zweimal ausblenden schadet nicht");
}

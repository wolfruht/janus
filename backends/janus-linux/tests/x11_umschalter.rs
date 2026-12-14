//! Fensterumschalter gegen einen echten (virtuellen) X-Server.
//! Läuft nur, wenn `Xvfb` installiert ist; sonst wird der Test übersprungen.

use janus_linux::x11::{make_window_for_test, set_active_for_test, X11Switcher, X11};
use std::process::{Child, Command, Stdio};

struct Xvfb(Child);
impl Drop for Xvfb {
    fn drop(&mut self) {
        // Sanft beenden, damit Xvfb Sperrdatei und Socket aufräumt.
        let _ = Command::new("kill")
            .args(["-TERM", &self.0.id().to_string()])
            .status();
        let _ = self.0.wait();
    }
}

/// Erste Bildschirmnummer ab `from`, für die es keine Sperrdatei gibt.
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

fn atom(x: &mut X11, n: &str) -> u32 {
    x.intern_atom(n).unwrap()
}

#[test]
fn liste_und_aktivieren() {
    let n = free_display(87);
    let Some(_xvfb) = start_xvfb(n) else {
        eprintln!("Xvfb fehlt, Test übersprungen");
        return;
    };
    std::env::set_var("DISPLAY", format!(":{n}"));
    std::env::remove_var("XAUTHORITY");

    // Ohne Fenstermanager: kein Umschalter (Janus lässt Alt+Tab dann durch).
    assert!(X11Switcher::connect().is_err());

    // Schein-Fenstermanager: Fenster anlegen und EWMH-Listen setzen.
    let mut wm = X11::connect().unwrap();
    let root = wm.root();
    let term = make_window_for_test(&mut wm, "Terminal", "mate-terminal\0Mate-terminal").unwrap();
    let fox = make_window_for_test(&mut wm, "Mozilla Firefox", "Navigator\0firefox").unwrap();
    let panel = make_window_for_test(&mut wm, "Untere Leiste", "mate-panel\0Mate-panel").unwrap();
    let other = make_window_for_test(&mut wm, "Anderer Arbeitsbereich", "x\0X").unwrap();
    let note =
        make_window_for_test(&mut wm, "Editor - notepad", "notepad.exe\0notepad.exe").unwrap();
    let (t_type, t_dock) = (
        atom(&mut wm, "_NET_WM_WINDOW_TYPE"),
        atom(&mut wm, "_NET_WM_WINDOW_TYPE_DOCK"),
    );
    wm.set_property(panel, t_type, 4, 32, &t_dock.to_le_bytes())
        .unwrap();
    let (desk, cur) = (
        atom(&mut wm, "_NET_WM_DESKTOP"),
        atom(&mut wm, "_NET_CURRENT_DESKTOP"),
    );
    wm.set_property(root, cur, 6, 32, &0u32.to_le_bytes())
        .unwrap();
    wm.set_property(other, desk, 6, 32, &1u32.to_le_bytes())
        .unwrap();
    wm.set_property(note, desk, 6, 32, &u32::MAX.to_le_bytes())
        .unwrap();
    let stacking = atom(&mut wm, "_NET_CLIENT_LIST_STACKING");
    let list: Vec<u8> = [note, fox, panel, other, term]
        .iter()
        .flat_map(|w| w.to_le_bytes())
        .collect();
    wm.set_property(root, stacking, 33, 32, &list).unwrap();
    set_active_for_test(&mut wm, term).unwrap();
    // Wie ein Fenstermanager: Anfragen an das Wurzelfenster abfangen.
    wm.select_events(root, 0x0010_0000).unwrap(); // SubstructureRedirect

    let mut sw = X11Switcher::connect().expect("Umschalter");
    let got: Vec<(u32, String, String)> = sw.list().unwrap();
    let titles: Vec<&str> = got.iter().map(|g| g.1.as_str()).collect();
    // Aktives zuerst, dann von oben nach unten; Leiste und andere Arbeitsfläche fehlen.
    assert_eq!(
        titles,
        vec!["Terminal", "Mozilla Firefox", "Editor - notepad"]
    );
    assert_eq!(got[1].2, "firefox");
    assert_eq!(got[2].2, "notepad");

    sw.activate(fox).unwrap();
    let active = atom(&mut wm, "_NET_ACTIVE_WINDOW");
    loop {
        let ev = wm.next_event().unwrap();
        if ev[0] & 0x7f == 33 {
            let win = u32::from_le_bytes(ev[4..8].try_into().unwrap());
            let kind = u32::from_le_bytes(ev[8..12].try_into().unwrap());
            let source = u32::from_le_bytes(ev[12..16].try_into().unwrap());
            assert_eq!((win, kind, source), (fox, active, 2));
            break;
        }
    }
}

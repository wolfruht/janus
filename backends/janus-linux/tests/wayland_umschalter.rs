//! Wayland-Fensterliste gegen einen nachgebauten Compositor, der genau die
//! Nachrichten von zwlr_foreign_toplevel_manager_v1 spricht.

use janus_linux::wayland::WaylandSwitcher;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::Duration;

fn u32b(b: &mut Vec<u8>, v: u32) {
    b.extend_from_slice(&v.to_ne_bytes());
}
fn strb(b: &mut Vec<u8>, s: &str) {
    u32b(b, s.len() as u32 + 1);
    b.extend_from_slice(s.as_bytes());
    b.push(0);
    while b.len() % 4 != 0 {
        b.push(0);
    }
}
fn msg(obj: u32, op: u16, args: &[u8]) -> Vec<u8> {
    let mut m = Vec::new();
    u32b(&mut m, obj);
    u32b(&mut m, (((8 + args.len()) as u32) << 16) | op as u32);
    m.extend_from_slice(args);
    m
}
fn read(s: &mut UnixStream) -> (u32, u16, Vec<u8>) {
    let mut h = [0u8; 8];
    s.read_exact(&mut h).unwrap();
    let obj = u32::from_ne_bytes(h[0..4].try_into().unwrap());
    let w = u32::from_ne_bytes(h[4..8].try_into().unwrap());
    let mut body = vec![0u8; (w >> 16) as usize - 8];
    s.read_exact(&mut body).unwrap();
    (obj, (w & 0xffff) as u16, body)
}
fn word(b: &[u8], i: usize) -> u32 {
    u32::from_ne_bytes(b[i * 4..i * 4 + 4].try_into().unwrap())
}

fn toplevel(c: &mut UnixStream, id: u32, title: &str, app: &str, active: bool) {
    let mut out = Vec::new();
    let mut a = Vec::new();
    u32b(&mut a, id);
    out.extend(msg(4, 0, &a)); // manager.toplevel(new_id)
    out.extend(state(id, title, app, active));
    c.write_all(&out).unwrap();
}
fn state(id: u32, title: &str, app: &str, active: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut a = Vec::new();
    strb(&mut a, title);
    out.extend(msg(id, 0, &a));
    let mut a = Vec::new();
    strb(&mut a, app);
    out.extend(msg(id, 1, &a));
    let mut a = Vec::new();
    if active {
        u32b(&mut a, 4);
        u32b(&mut a, 2);
    } else {
        u32b(&mut a, 0);
    }
    out.extend(msg(id, 4, &a));
    out.extend(msg(id, 5, &[]));
    out
}

fn wait_for(sw: &WaylandSwitcher, want: &[&str]) {
    for _ in 0..100 {
        let titles: Vec<String> = sw.list().unwrap().into_iter().map(|t| t.1).collect();
        if titles == want {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("erwartet {want:?}, bekommen {:?}", sw.list().unwrap());
}

#[test]
fn fensterliste_reihenfolge_und_aktivieren() {
    let dir = std::env::temp_dir().join(format!("janus-wl-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let sock = dir.join("wayland-test");
    let _ = std::fs::remove_file(&sock);
    let listener = UnixListener::bind(&sock).unwrap();

    let server = std::thread::spawn(move || {
        let (mut c, _) = listener.accept().unwrap();
        // get_registry(2) und sync(3)
        assert_eq!(read(&mut c).0, 1);
        assert_eq!(read(&mut c).0, 1);
        let mut out = Vec::new();
        for (name, iface, ver) in [
            (1, "wl_compositor", 4),
            (2, "wl_seat", 7),
            (3, "zwlr_foreign_toplevel_manager_v1", 3),
        ] {
            let mut a = Vec::new();
            u32b(&mut a, name);
            strb(&mut a, iface);
            u32b(&mut a, ver);
            out.extend(msg(2, 0, &a));
        }
        let mut a = Vec::new();
        u32b(&mut a, 0);
        out.extend(msg(3, 0, &a)); // callback.done
        c.write_all(&out).unwrap();
        // Zwei bind-Anfragen: Manager (name 3, id 4) und Sitz (name 2, id 5)
        let (o, op, b) = read(&mut c);
        assert_eq!((o, op, word(&b, 0)), (2, 0, 3));
        let (o, op, b) = read(&mut c);
        assert_eq!((o, op, word(&b, 0)), (2, 0, 2));

        toplevel(&mut c, 0xff00_0001, "Terminal", "foot", true);
        toplevel(&mut c, 0xff00_0002, "Mozilla Firefox", "firefox", false);
        toplevel(&mut c, 0xff00_0003, "Editor", "notepad.exe", false);
        std::thread::sleep(Duration::from_millis(200));
        // Firefox wird aktiv (z. B. per Maus), Terminal nicht mehr.
        let mut out = state(0xff00_0002, "Mozilla Firefox", "firefox", true);
        out.extend(state(0xff00_0001, "Terminal", "foot", false));
        c.write_all(&out).unwrap();
        // Janus soll das Terminal aktivieren: activate(seat = 5)
        let (o, op, b) = read(&mut c);
        assert_eq!((o, op, word(&b, 0)), (0xff00_0001, 4, 5));
        // Editor wird geschlossen; Janus gibt das Objekt frei (destroy = 7).
        c.write_all(&msg(0xff00_0003, 6, &[])).unwrap();
        let (o, op, _) = read(&mut c);
        assert_eq!((o, op), (0xff00_0003, 7));
        std::thread::sleep(Duration::from_millis(300));
    });

    let sw = WaylandSwitcher::connect_to(&sock).expect("verbinden");
    wait_for(&sw, &["Terminal", "Mozilla Firefox", "Editor"]);
    wait_for(&sw, &["Mozilla Firefox", "Terminal", "Editor"]);
    sw.activate(0xff00_0001).unwrap();
    wait_for(&sw, &["Mozilla Firefox", "Terminal"]);
    server.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ohne_protokoll_kein_umschalter() {
    let dir = std::env::temp_dir().join(format!("janus-wl2-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let sock = dir.join("wayland-gnome");
    let _ = std::fs::remove_file(&sock);
    let listener = UnixListener::bind(&sock).unwrap();
    let server = std::thread::spawn(move || {
        let (mut c, _) = listener.accept().unwrap();
        read(&mut c);
        read(&mut c);
        let mut out = Vec::new();
        let mut a = Vec::new();
        u32b(&mut a, 1);
        strb(&mut a, "wl_seat");
        u32b(&mut a, 7);
        out.extend(msg(2, 0, &a));
        let mut a = Vec::new();
        u32b(&mut a, 0);
        out.extend(msg(3, 0, &a));
        c.write_all(&out).unwrap();
    });
    let r = WaylandSwitcher::connect_to(&sock);
    assert!(r.is_err());
    server.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

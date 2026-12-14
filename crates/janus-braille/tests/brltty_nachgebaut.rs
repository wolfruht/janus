//! BrlAPI-Client gegen einen nachgebauten BRLTTY-Server (Unix-Socket).

use janus_braille::brlapi::{BrlApi, Settings};
use janus_core::platform::BrailleOutput;
use janus_core::{Command, Input};
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

fn send(s: &mut UnixStream, kind: u8, payload: &[u8]) {
    let mut p = (payload.len() as u32).to_be_bytes().to_vec();
    p.extend_from_slice(&(kind as u32).to_be_bytes());
    p.extend_from_slice(payload);
    s.write_all(&p).unwrap();
}

fn recv(s: &mut UnixStream) -> (u8, Vec<u8>) {
    let mut h = [0u8; 8];
    s.read_exact(&mut h).unwrap();
    let n = u32::from_be_bytes(h[0..4].try_into().unwrap()) as usize;
    let k = u32::from_be_bytes(h[4..8].try_into().unwrap()) as u8;
    let mut b = vec![0u8; n];
    s.read_exact(&mut b).unwrap();
    (k, b)
}

fn be(b: &[u8], i: usize) -> u32 {
    u32::from_be_bytes(b[i * 4..i * 4 + 4].try_into().unwrap())
}

/// Handshake wie BRLTTY 6.x: Version, Anmeldung mit Schlüssel, Größe, tty.
fn handshake(c: &mut UnixStream, auth_key: &[u8], auth: &[u8]) {
    send(c, b'v', &8u32.to_be_bytes());
    let (k, b) = recv(c);
    assert_eq!((k, be(&b, 0)), (b'v', 8));
    let kinds: Vec<u8> = auth
        .iter()
        .flat_map(|a| (*a as u32).to_be_bytes())
        .collect();
    send(c, b'a', &kinds);
    if auth.contains(&b'K') && !auth.contains(&b'N') {
        let (k, b) = recv(c);
        assert_eq!(k, b'a');
        assert_eq!(be(&b, 0), b'K' as u32);
        assert_eq!(&b[4..], auth_key, "falscher Schlüssel");
        send(c, b'A', &[]);
    }
    let (k, _) = recv(c);
    assert_eq!(k, b's');
    let mut size = 40u32.to_be_bytes().to_vec();
    size.extend_from_slice(&1u32.to_be_bytes());
    send(c, b's', &size);
    let (k, b) = recv(c);
    assert_eq!(k, b't');
    // Ein tty (7, aus WINDOWPATH), kein Treibername.
    assert_eq!(be(&b, 0), 1);
    assert_eq!(be(&b, 1), 7);
    assert_eq!(b[8..], [0]);
    send(c, b'A', &[]);
    // Tastenfilter: erst alles ignorieren …
    let (k, b) = recv(c);
    assert_eq!(k, b'm');
    assert_eq!(
        b,
        [0, 0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255]
    );
    // Eine Taste mitten im Verbindungsaufbau darf nicht verloren gehen.
    send(c, b'k', &key(0x2000_0000 | 1)); // Zeile hoch
    send(c, b'A', &[]);
    // … dann die von Janus verstandenen annehmen (Bereiche zu je 16 Byte).
    let (k, b) = recv(c);
    assert_eq!(k, b'u');
    assert_eq!(b.len() % 16, 0);
    assert!(b.len() >= 16 * 3);
    send(c, b'A', &[]);
}

fn key(code: u64) -> Vec<u8> {
    let mut k = ((code >> 32) as u32).to_be_bytes().to_vec();
    k.extend_from_slice(&(code as u32).to_be_bytes());
    k
}

fn settings(dir: &std::path::Path) -> Settings {
    Settings {
        sockets: vec![dir.join("gibts-nicht"), dir.join("0")],
        tcp: None,
        key_file: dir.join("brlapi.key"),
        tty_path: vec![7],
    }
}

#[test]
fn schreiben_tasten_und_neu_verbinden() {
    let dir = std::env::temp_dir().join(format!("janus-brl-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("brlapi.key"), b"geheimer-schluessel").unwrap();
    let listener = UnixListener::bind(dir.join("0")).unwrap();

    let server = std::thread::spawn(move || {
        // Erste Verbindung: Schlüssel-Anmeldung.
        let (mut c, _) = listener.accept().unwrap();
        handshake(&mut c, b"geheimer-schluessel", b"K");
        // Janus schreibt "Schalter OK" mit Cursor in Zelle 3.
        let (k, b) = recv(&mut c);
        assert_eq!(k, b'w');
        assert_eq!(be(&b, 0), 0x02 | 0x04 | 0x20 | 0x40);
        assert_eq!(be(&b, 1), 1);
        assert_eq!(be(&b, 2) as i32, -40);
        let n = be(&b, 3) as usize;
        let text = String::from_utf8(b[16..16 + n].to_vec()).unwrap();
        assert_eq!(text.trim_end(), "Schalter OK – größer");
        assert_eq!(text.chars().count(), 40);
        assert_eq!(be(&b[16 + n..], 0), 3);
        assert_eq!(&b[16 + n + 4..], b"\x05UTF-8");
        // Taste: Zeile vorwärts blättern (Befehl FWINRT = 24) …
        send(&mut c, b'k', &key(0x2000_0000 | 24));
        // … und auf der Braille-Tastatur getippt: "ä", dann Eingabe.
        send(&mut c, b'k', &key(0xE4));
        send(&mut c, b'k', &key(0xFF0D));
        std::thread::sleep(Duration::from_millis(200));
        drop(c); // BRLTTY "startet neu"

        // Zweite Verbindung: Polkit/implizit (N), Janus soll sich neu verbinden.
        let (mut c, _) = listener.accept().unwrap();
        handshake(&mut c, b"", b"N");
        let (k, _) = recv(&mut c);
        assert_eq!(k, b'w');
    });

    let mut brl = BrlApi::with_settings(settings(&dir));
    assert_eq!(brl.cells(), 40);
    let (tx, rx) = mpsc::channel();
    brl.start_keys(tx).unwrap();
    brl.write("Schalter OK – größer", Some(2)).unwrap();

    // Zuerst die Taste aus dem Verbindungsaufbau, dann die übrigen in Reihenfolge.
    let next = || rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(next(), Input::Command(Command::BrailleLineUp));
    assert_eq!(next(), Input::Command(Command::BrailleScrollForward));
    assert_eq!(next(), Input::BrailleText("ä".into()));
    assert_eq!(
        next(),
        Input::BrailleKey {
            code: 28,
            shift: false,
            ctrl: false,
            alt: false,
            meta: false
        }
    );
    // Verbindung bricht ab …
    let got = rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(got, Input::BrailleDisplayReady { cells: 0 });
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(3)).unwrap(),
        Input::BackendError(_)
    ));
    assert_eq!(brl.cells(), 0);
    // … und kommt nach ein paar Sekunden zurück.
    let got = rx.recv_timeout(Duration::from_secs(6)).unwrap();
    assert_eq!(got, Input::BrailleDisplayReady { cells: 40 });
    brl.write("wieder da", None).unwrap();
    server.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn falscher_schluessel_wird_gemeldet() {
    let dir: PathBuf = std::env::temp_dir().join(format!("janus-brl2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // Keine Schlüsseldatei (wie ohne Gruppe brlapi).
    let listener = UnixListener::bind(dir.join("0")).unwrap();
    let server = std::thread::spawn(move || {
        let (mut c, _) = listener.accept().unwrap();
        send(&mut c, b'v', &8u32.to_be_bytes());
        recv(&mut c);
        send(&mut c, b'a', &(b'K' as u32).to_be_bytes());
        std::thread::sleep(Duration::from_millis(100));
    });
    let brl = BrlApi::with_settings(settings(&dir));
    assert_eq!(brl.cells(), 0, "ohne Anmeldung keine Zeile");
    server.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

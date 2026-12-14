//! Nachgebaute AT-SPI-Anwendung zum Testen ohne Desktop.
//!
//! Spielt auf einem D-Bus-Bus die AT-SPI-Registry und eine kleine
//! GTK-ähnliche Anwendung ("Suchen"-Fenster) nach. Damit lässt sich das
//! AT-SPI-Backend mit einem echten `dbus-daemon` prüfen:
//!
//! ```sh
//! eval $(dbus-launch --sh-syntax)          # oder dbus-daemon --session --fork
//! export AT_SPI_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS
//! cargo run -p janus-linux --example mock_app &
//! cargo run -p janus -- --backend atspi --console
//! ```
//!
//! Nach einer Sekunde wandert der Fokus ins Suchfeld, dann aufs Kontrollfeld.
//! `DoAction` auf dem Kontrollfeld schaltet es um.

use janus_linux::dbus::{Connection, Message, MsgType, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const ACC: &str = "org.a11y.atspi.Accessible";
const ROOT: &str = "/org/a11y/atspi/accessible/root";

struct Obj {
    path: &'static str,
    role: &'static str,
    name: &'static str,
    parent: &'static str,
    children: &'static [&'static str],
    text: Option<&'static str>,
}

const OBJS: &[Obj] = &[
    Obj {
        path: ROOT,
        role: "application",
        name: "Texteditor (Test)",
        parent: "",
        children: &["/w", "/f"],
        text: None,
    },
    Obj {
        path: "/w",
        role: "frame",
        name: "Suchen und Ersetzen",
        parent: ROOT,
        children: &["/w/e", "/w/c", "/w/b", "/w/l", "/w/tabs"],
        text: None,
    },
    Obj {
        path: "/w/e",
        role: "text",
        name: "Suchbegriff",
        parent: "/w",
        children: &[],
        text: Some("Augsburg ist schön"),
    },
    Obj {
        path: "/w/c",
        role: "check box",
        name: "Groß- und Kleinschreibung beachten",
        parent: "/w",
        children: &[],
        text: None,
    },
    Obj {
        path: "/w/b",
        role: "push button",
        name: "Suchen",
        parent: "/w",
        children: &[],
        text: None,
    },
    // --- Dateiliste wie in Caja (Tabelle, Zellen ohne Namen, mit Text) ---
    Obj {
        path: "/w/l",
        role: "table",
        name: "Dateien",
        parent: "/w",
        children: &["/w/l/0", "/w/l/1"],
        text: None,
    },
    Obj {
        path: "/w/l/0",
        role: "table cell",
        name: "",
        parent: "/w/l",
        children: &[],
        text: Some("brief.odt"),
    },
    Obj {
        path: "/w/l/1",
        role: "table cell",
        name: "",
        parent: "/w/l",
        children: &[],
        text: Some("foto.jpg"),
    },
    // --- Registerkarten ---
    Obj {
        path: "/w/tabs",
        role: "page tab list",
        name: "",
        parent: "/w",
        children: &["/w/t1", "/w/t2"],
        text: None,
    },
    Obj {
        path: "/w/t1",
        role: "page tab",
        name: "Allgemein",
        parent: "/w/tabs",
        children: &[],
        text: None,
    },
    Obj {
        path: "/w/t2",
        role: "page tab",
        name: "Erweitert",
        parent: "/w/tabs",
        children: &[],
        text: None,
    },
    // --- Eine kleine Webseite wie aus Firefox ---
    Obj {
        path: "/f",
        role: "frame",
        name: "Testseite – Mozilla Firefox",
        parent: ROOT,
        children: &["/f/doc"],
        text: None,
    },
    Obj {
        path: "/f/doc",
        role: "document web",
        name: "Testseite",
        parent: "/f",
        children: &["/f/h", "/f/p", "/f/b"],
        text: Some("\u{FFFC}\u{FFFC}\u{FFFC}"),
    },
    Obj {
        path: "/f/h",
        role: "heading",
        name: "",
        parent: "/f/doc",
        children: &[],
        text: Some("Willkommen bei Janus"),
    },
    Obj {
        path: "/f/p",
        role: "paragraph",
        name: "",
        parent: "/f/doc",
        children: &["/f/a"],
        text: Some("Mehr Infos gibt es bei \u{FFFC} auf GitHub."),
    },
    Obj {
        path: "/f/a",
        role: "link",
        name: "",
        parent: "/f/p",
        children: &[],
        text: Some("Odilia"),
    },
    Obj {
        path: "/f/b",
        role: "push button",
        name: "Absenden",
        parent: "/f/doc",
        children: &[],
        text: None,
    },
];

// AT-SPI-Zustandsbits
const ENABLED: u32 = 1 << 8;
const FOCUSABLE: u32 = 1 << 11;
const FOCUSED: u32 = 1 << 12;
const SENSITIVE: u32 = 1 << 24;
const SHOWING: u32 = 1 << 25;
const VISIBLE: u32 = 1 << 30;
const CHECKED: u32 = 1 << 4;

#[derive(Default)]
struct AppState {
    focus: &'static str,
    checked: bool,
}

fn obj_ref(bus: &str, path: &str) -> Value {
    Value::Struct(vec![Value::str(bus), Value::ObjPath(path.into())])
}

fn event_body(kind: &str, d1: i32, any: Value) -> Vec<Value> {
    vec![
        Value::str(kind),
        Value::I32(d1),
        Value::I32(0),
        Value::Variant(Box::new(any)),
        Value::Array("{sv}".into(), vec![]),
    ]
}

fn handle_app(
    conn: &mut Connection,
    me: &str,
    m: &Message,
    st: &Arc<Mutex<AppState>>,
) -> Option<Message> {
    let path = m.path.as_deref()?;
    let obj = OBJS.iter().find(|o| o.path == path)?;
    let iface = m.interface.as_deref().unwrap_or("");
    let member = m.member.as_deref().unwrap_or("");
    let mut s = st.lock().unwrap();
    let body = match (iface, member) {
        (ACC, "GetRoleName") => vec![Value::str(obj.role)],
        (ACC, "GetChildren") => vec![Value::Array(
            "(so)".into(),
            obj.children.iter().map(|c| obj_ref(me, c)).collect(),
        )],
        (ACC, "GetState") => {
            let mut lo = ENABLED | SENSITIVE | SHOWING | VISIBLE;
            if obj.path.starts_with("/w/") || matches!(obj.path, "/f/doc" | "/f/a" | "/f/b") {
                lo |= FOCUSABLE;
            }
            if s.focus == obj.path {
                lo |= FOCUSED;
            }
            if obj.path == "/w/c" && s.checked {
                lo |= CHECKED;
            }
            vec![Value::Array(
                "u".into(),
                vec![Value::U32(lo), Value::U32(0)],
            )]
        }
        ("org.freedesktop.DBus.Properties", "Get") => {
            let prop = m.body.get(1).and_then(Value::as_str).unwrap_or("");
            let piface = m.body.first().and_then(Value::as_str).unwrap_or("");
            let v = match (piface, prop) {
                (ACC, "Name") => Value::str(obj.name),
                (ACC, "Description") => Value::str(""),
                (ACC, "ChildCount") => Value::I32(obj.children.len() as i32),
                (ACC, "Parent") => {
                    if obj.parent.is_empty() {
                        obj_ref("org.a11y.atspi.Registry", ROOT)
                    } else {
                        obj_ref(me, obj.parent)
                    }
                }
                ("org.a11y.atspi.Text", "CharacterCount") if obj.text.is_some() => {
                    Value::I32(obj.text.unwrap().chars().count() as i32)
                }
                _ => {
                    return Some(Message::error_to(
                        m,
                        "org.freedesktop.DBus.Error.UnknownProperty",
                        "unbekannt",
                    ))
                }
            };
            vec![Value::Variant(Box::new(v))]
        }
        (ACC, "GetAttributes") => {
            let mut attrs = Vec::new();
            if obj.role == "heading" {
                attrs.push(Value::DictEntry(
                    Box::new(Value::str("level")),
                    Box::new(Value::str("1")),
                ));
            }
            vec![Value::Array("{ss}".into(), attrs)]
        }
        ("org.a11y.atspi.Text", "GetText") if obj.text.is_some() => {
            let chars: Vec<char> = obj.text.unwrap().chars().collect();
            let n = chars.len() as i32;
            let a = m
                .body
                .first()
                .and_then(Value::as_i32)
                .unwrap_or(0)
                .clamp(0, n);
            let b = m.body.get(1).and_then(Value::as_i32).unwrap_or(-1);
            let b = if b < 0 || b > n { n } else { b.max(a) };
            vec![Value::str(
                chars[a as usize..b as usize].iter().collect::<String>(),
            )]
        }
        ("org.a11y.atspi.Text", "GetStringAtOffset") if obj.text.is_some() => {
            // Einzeilig: Zeile = ganzer Text; Wort = Leerzeichen-getrennt.
            let chars: Vec<char> = obj.text.unwrap().chars().collect();
            let n = chars.len() as i32;
            let off = m
                .body
                .first()
                .and_then(Value::as_i32)
                .unwrap_or(0)
                .clamp(0, n);
            let gran = m.body.get(1).and_then(Value::as_u32).unwrap_or(3);
            let (a, b) = match gran {
                0 => (off, (off + 1).min(n)),
                1 => {
                    let mut a = off;
                    while a > 0 && chars[a as usize - 1] != ' ' {
                        a -= 1;
                    }
                    let mut b = off;
                    while b < n && chars[b as usize] != ' ' {
                        b += 1;
                    }
                    (a, b)
                }
                _ => (0, n),
            };
            let s: String = chars[a as usize..b as usize].iter().collect();
            vec![Value::str(s), Value::I32(a), Value::I32(b)]
        }
        ("org.a11y.atspi.Action", "DoAction") => {
            if obj.path == "/w/c" {
                s.checked = !s.checked;
                let sig = Message::signal(
                    obj.path,
                    "org.a11y.atspi.Event.Object",
                    "StateChanged",
                    event_body("checked", s.checked as i32, Value::I32(0)),
                );
                let _ = conn.send(&sig);
            }
            println!(
                "[Test-App] DoAction auf {}",
                if obj.name.is_empty() {
                    obj.text.unwrap_or("")
                } else {
                    obj.name
                }
            );
            vec![Value::Bool(true)]
        }
        ("org.a11y.atspi.Component", "GrabFocus") => {
            println!(
                "[Test-App] Fokus auf {}",
                if obj.name.is_empty() {
                    obj.text.unwrap_or(obj.path)
                } else {
                    obj.name
                }
            );
            s.focus = obj.path;
            vec![Value::Bool(true)]
        }
        _ => {
            return Some(Message::error_to(
                m,
                "org.freedesktop.DBus.Error.UnknownMethod",
                &format!("{iface}.{member} gibt es hier nicht"),
            ))
        }
    };
    Some(Message::reply_to(m, body))
}

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let addr = std::env::var("AT_SPI_BUS_ADDRESS")
        .or_else(|_| std::env::var("DBUS_SESSION_BUS_ADDRESS"))?;

    // --- Anwendung ---
    let mut app = Connection::open(&addr)?;
    let me = app.unique_name.clone();
    println!("[Test-App] Anwendung auf {me}");

    // --- Registry: listet die Anwendung auf ---
    let mut reg = Connection::open(&addr)?;
    reg.request_name("org.a11y.atspi.Registry")?;
    let app_name = me.clone();
    std::thread::spawn(move || loop {
        let Ok(Some(m)) = reg.next_message(None) else {
            break;
        };
        if m.kind != Some(MsgType::MethodCall) {
            continue;
        }
        let reply = match (m.path.as_deref(), m.member.as_deref()) {
            (Some(ROOT), Some("GetChildren")) => Message::reply_to(
                &m,
                vec![Value::Array("(so)".into(), vec![obj_ref(&app_name, ROOT)])],
            ),
            (_, Some("RegisterEvent")) => Message::reply_to(&m, vec![]),
            _ => Message::error_to(&m, "org.freedesktop.DBus.Error.UnknownMethod", "nein"),
        };
        let _ = reg.send(&reply);
    });

    let st = Arc::new(Mutex::new(AppState::default()));

    // Fokus-Ablauf: nach 1 s ins Suchfeld, nach 2 s aufs Kontrollfeld,
    // nach 5 s auf die Webseite.
    let script_st = st.clone();
    // Ablauf: (Pfad, Signal, Art, detail1, Zusatzwert)
    type Step = (&'static str, &'static str, &'static str, i32, Value);
    let focus = |p: &'static str| -> Step { (p, "StateChanged", "focused", 1, Value::I32(0)) };
    let (tx, rx) = std::sync::mpsc::channel::<Step>();
    let me2 = me.clone();
    std::thread::spawn(move || {
        let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
        wait(1000);
        let _ = tx.send(focus("/w/e"));
        wait(1000);
        let _ = tx.send(focus("/w/c"));
        // JANUS_MOCK_EXTRA: Textcursor, Echo, Dateiliste, Register.
        if std::env::var_os("JANUS_MOCK_EXTRA").is_some() {
            wait(1000);
            let _ = tx.send(focus("/w/e"));
            wait(500);
            let _ = tx.send(("/w/e", "TextCaretMoved", "", 1, Value::I32(0)));
            wait(200);
            let _ = tx.send(("/w/e", "TextCaretMoved", "", 9, Value::I32(0)));
            wait(200);
            let _ = tx.send(("/w/e", "TextChanged", "insert", 9, Value::str("x")));
            let _ = tx.send(("/w/e", "TextCaretMoved", "", 10, Value::I32(0)));
            wait(200);
            let _ = tx.send(("/w/e", "TextCaretMoved", "", 11, Value::I32(0)));
            wait(400);
            let _ = tx.send(focus("/w/l"));
            wait(300);
            let child = Value::Struct(vec![
                Value::str(me2.clone()),
                Value::ObjPath("/w/l/1".into()),
            ]);
            let _ = tx.send(("/w/l", "ActiveDescendantChanged", "", 0, child));
            wait(400);
            let _ = tx.send(("/w/t2", "StateChanged", "selected", 1, Value::I32(0)));
            return;
        }
        // JANUS_MOCK_KURZ: ohne Webseite (für den Test der Wine-Brücke).
        if std::env::var_os("JANUS_MOCK_KURZ").is_none() {
            std::thread::sleep(Duration::from_millis(3000));
            let _ = tx.send(focus("/f/doc"));
        }
    });

    loop {
        while let Ok((path, member, kind, d1, any)) = rx.try_recv() {
            if kind == "focused" {
                script_st.lock().unwrap().focus = path;
                println!("[Test-App] Fokus → {path}");
            }
            app.send(&Message::signal(
                path,
                "org.a11y.atspi.Event.Object",
                member,
                event_body(kind, d1, any),
            ))?;
        }
        match app.next_message(Some(Duration::from_millis(100)))? {
            Some(m) if m.kind == Some(MsgType::MethodCall) => {
                if let Some(reply) = handle_app(&mut app, &me, &m, &st) {
                    app.send(&reply)?;
                }
            }
            _ => {}
        }
    }
}

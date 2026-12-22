//! D-Bus-Verbindung über einen Unix-Socket.
//!
//! * Anmeldung mit `AUTH EXTERNAL` (der Kernel bestätigt die Benutzer-ID).
//! * Methodenaufrufe mit Zeitlimit: Eine hängende Anwendung blockiert Janus
//!   höchstens so lange wie das Limit.
//! * Gelesene Bytes gehen nie verloren, auch nicht bei einem Zeitlimit:
//!   Sie bleiben im Puffer, bis eine ganze Nachricht da ist.

use super::wire::{Decoder, Encoder, Value, WireError};
use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

pub type Error = Box<dyn std::error::Error + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MsgType {
    MethodCall = 1,
    MethodReturn = 2,
    Error = 3,
    Signal = 4,
}

/// Eine D-Bus-Nachricht.
#[derive(Debug, Clone, Default)]
pub struct Message {
    pub kind: Option<MsgType>,
    pub flags: u8,
    pub serial: u32,
    pub path: Option<String>,
    pub interface: Option<String>,
    pub member: Option<String>,
    pub error_name: Option<String>,
    pub reply_serial: Option<u32>,
    pub destination: Option<String>,
    pub sender: Option<String>,
    pub signature: String,
    pub body: Vec<Value>,
}

const NO_REPLY_EXPECTED: u8 = 0x1;

impl Message {
    pub fn method_call(
        dest: &str,
        path: &str,
        iface: &str,
        member: &str,
        body: Vec<Value>,
    ) -> Self {
        Message {
            kind: Some(MsgType::MethodCall),
            destination: Some(dest.into()),
            path: Some(path.into()),
            interface: Some(iface.into()),
            member: Some(member.into()),
            body,
            ..Default::default()
        }
    }

    pub fn signal(path: &str, iface: &str, member: &str, body: Vec<Value>) -> Self {
        Message {
            kind: Some(MsgType::Signal),
            path: Some(path.into()),
            interface: Some(iface.into()),
            member: Some(member.into()),
            body,
            ..Default::default()
        }
    }

    /// Antwort auf einen Methodenaufruf (für die Test-Anwendung).
    pub fn reply_to(call: &Message, body: Vec<Value>) -> Self {
        Message {
            kind: Some(MsgType::MethodReturn),
            reply_serial: Some(call.serial),
            destination: call.sender.clone(),
            flags: NO_REPLY_EXPECTED,
            body,
            ..Default::default()
        }
    }

    pub fn error_to(call: &Message, name: &str, text: &str) -> Self {
        Message {
            kind: Some(MsgType::Error),
            reply_serial: Some(call.serial),
            destination: call.sender.clone(),
            error_name: Some(name.into()),
            flags: NO_REPLY_EXPECTED,
            body: vec![Value::str(text)],
            ..Default::default()
        }
    }

    pub fn is_signal(&self, iface: &str, member: &str) -> bool {
        self.kind == Some(MsgType::Signal)
            && self.interface.as_deref() == Some(iface)
            && self.member.as_deref() == Some(member)
    }

    /// Nachricht in Bytes umwandeln.
    pub fn encode(&self, serial: u32) -> Vec<u8> {
        let sig: String = self.body.iter().map(Value::signature).collect();
        let mut body = Encoder::new();
        for v in &self.body {
            body.write(v);
        }

        let mut fields = Vec::new();
        let mut field = |code: u8, v: Value| {
            fields.push(Value::Struct(vec![
                Value::Byte(code),
                Value::Variant(Box::new(v)),
            ]));
        };
        if let Some(p) = &self.path {
            field(1, Value::ObjPath(p.clone()));
        }
        if let Some(i) = &self.interface {
            field(2, Value::str(i.clone()));
        }
        if let Some(m) = &self.member {
            field(3, Value::str(m.clone()));
        }
        if let Some(e) = &self.error_name {
            field(4, Value::str(e.clone()));
        }
        if let Some(r) = self.reply_serial {
            field(5, Value::U32(r));
        }
        if let Some(d) = &self.destination {
            field(6, Value::str(d.clone()));
        }
        if !sig.is_empty() {
            field(8, Value::Sig(sig));
        }

        let mut e = Encoder::new();
        e.buf
            .extend_from_slice(&[b'l', self.kind.map_or(0, |k| k as u8), self.flags, 1]);
        e.buf
            .extend_from_slice(&(body.buf.len() as u32).to_le_bytes());
        e.buf.extend_from_slice(&serial.to_le_bytes());
        e.write(&Value::Array("(yv)".into(), fields));
        e.pad(8);
        e.buf.extend_from_slice(&body.buf);
        e.buf
    }

    /// Prüft, ob `buf` eine vollständige Nachricht enthält, und gibt ihre Länge zurück.
    pub fn complete_len(buf: &[u8]) -> Result<Option<usize>, WireError> {
        if buf.len() < 16 {
            return Ok(None);
        }
        if buf[0] != b'l' {
            return Err(WireError(
                janus_core::i18n::tr(
                    "nur Little-Endian-Nachrichten werden unterstützt",
                    "only little-endian messages are supported",
                )
                .into(),
            ));
        }
        let body_len = u32::from_le_bytes(buf[4..8].try_into().unwrap()) as usize;
        let fields_len = u32::from_le_bytes(buf[12..16].try_into().unwrap()) as usize;
        let header = (16 + fields_len).div_ceil(8) * 8;
        let total = header + body_len;
        if total > 128 * 1024 * 1024 {
            return Err(WireError(
                janus_core::i18n::tr("Nachricht zu groß", "message too big").into(),
            ));
        }
        Ok((buf.len() >= total).then_some(total))
    }

    /// Bytes in eine Nachricht umwandeln (`buf` muss vollständig sein).
    pub fn decode(buf: &[u8]) -> Result<Message, WireError> {
        let kind = match buf[1] {
            1 => Some(MsgType::MethodCall),
            2 => Some(MsgType::MethodReturn),
            3 => Some(MsgType::Error),
            4 => Some(MsgType::Signal),
            _ => None,
        };
        let mut m = Message {
            kind,
            flags: buf[2],
            serial: u32::from_le_bytes(buf[8..12].try_into().unwrap()),
            ..Default::default()
        };
        let mut d = Decoder::at(buf, 12);
        let fields = d.read(b"a(yv)")?;
        for f in fields.as_array().unwrap_or(&[]) {
            let Some([Value::Byte(code), v]) = f.as_struct() else {
                continue;
            };
            let v = v.unwrap_variant();
            match code {
                1 => m.path = v.as_str().map(String::from),
                2 => m.interface = v.as_str().map(String::from),
                3 => m.member = v.as_str().map(String::from),
                4 => m.error_name = v.as_str().map(String::from),
                5 => m.reply_serial = v.as_u32(),
                6 => m.destination = v.as_str().map(String::from),
                7 => m.sender = v.as_str().map(String::from),
                8 => m.signature = v.as_str().unwrap_or("").to_string(),
                _ => {}
            }
        }
        let header_end = d.pos.div_ceil(8) * 8;
        let mut bd = Decoder::at(buf, header_end);
        // Die Ausrichtung im Körper ist relativ zum Nachrichtenanfang; da der
        // Körper bei einem Vielfachen von 8 beginnt, stimmt sie automatisch.
        m.body = bd.read_all(&m.signature)?;
        Ok(m)
    }
}

extern "C" {
    fn getuid() -> u32;
}

/// Eine Verbindung zu einem D-Bus-Bus.
pub struct Connection {
    stream: UnixStream,
    inbuf: Vec<u8>,
    serial: u32,
    /// Nachrichten, die beim Warten auf eine Antwort hereinkamen.
    pending: VecDeque<Message>,
    pub unique_name: String,
}

/// Öffnet einen Socket aus einer D-Bus-Adresse wie
/// `unix:path=/run/user/1000/bus` oder `unix:abstract=/tmp/dbus-xyz,guid=...`.
pub fn connect_address(address: &str) -> Result<UnixStream, Error> {
    let mut last_err: Error = janus_core::trf!(
        "keine nutzbare Adresse in {address:?}",
        "no usable address in {address:?}"
    )
    .into();
    // Mehrere Adressen sind mit ';' getrennt.
    for addr in address.split(';') {
        let Some(params) = addr.strip_prefix("unix:") else {
            continue;
        };
        for kv in params.split(',') {
            let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
            let v = unescape(v);
            let res = match k {
                "path" => UnixStream::connect(&v),
                #[cfg(any(target_os = "linux", target_os = "android"))]
                "abstract" => {
                    use std::os::linux::net::SocketAddrExt;
                    std::os::unix::net::SocketAddr::from_abstract_name(v.as_bytes())
                        .and_then(|a| UnixStream::connect_addr(&a))
                }
                _ => continue,
            };
            match res {
                Ok(s) => return Ok(s),
                Err(e) => last_err = format!("{addr}: {e}").into(),
            }
        }
    }
    Err(last_err)
}

/// D-Bus-Adressen kodieren Sonderzeichen als `%xx`.
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(x) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(x);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl Connection {
    /// Verbindet mit dem Session-Bus (`DBUS_SESSION_BUS_ADDRESS`).
    pub fn session() -> Result<Self, Error> {
        let addr = std::env::var("DBUS_SESSION_BUS_ADDRESS")
            .or_else(|_| std::env::var("XDG_RUNTIME_DIR").map(|d| format!("unix:path={d}/bus")))?;
        Self::open(&addr)
    }

    pub fn open(address: &str) -> Result<Self, Error> {
        let stream = connect_address(address)?;
        let mut c = Connection {
            stream,
            inbuf: Vec::new(),
            serial: 0,
            pending: VecDeque::new(),
            unique_name: String::new(),
        };
        c.authenticate()?;
        let reply = c.call(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "Hello",
            vec![],
        )?;
        c.unique_name = reply
            .first()
            .and_then(Value::as_str)
            .ok_or("Hello ohne Namen")?
            .to_string();
        Ok(c)
    }

    fn authenticate(&mut self) -> Result<(), Error> {
        // SAFETY: getuid hat keine Vorbedingungen.
        let uid = unsafe { getuid() }.to_string();
        let hex: String = uid.bytes().map(|b| format!("{b:02x}")).collect();
        self.stream.write_all(b"\0")?;
        self.stream
            .write_all(format!("AUTH EXTERNAL {hex}\r\n").as_bytes())?;
        let line = self.read_auth_line()?;
        if !line.starts_with("OK ") {
            return Err(format!("D-Bus-Anmeldung abgelehnt: {line}").into());
        }
        self.stream.write_all(b"BEGIN\r\n")?;
        Ok(())
    }

    fn read_auth_line(&mut self) -> Result<String, Error> {
        self.stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut line = Vec::new();
        let mut byte = [0u8; 1];
        loop {
            if self.stream.read(&mut byte)? == 0 {
                return Err(janus_core::i18n::tr(
                    "Verbindung bei der Anmeldung geschlossen",
                    "connection closed during login",
                )
                .into());
            }
            line.push(byte[0]);
            if line.ends_with(b"\r\n") {
                line.truncate(line.len() - 2);
                return Ok(String::from_utf8_lossy(&line).into_owned());
            }
        }
    }

    /// Schickt eine Nachricht und gibt ihre Seriennummer zurück.
    pub fn send(&mut self, msg: &Message) -> Result<u32, Error> {
        self.serial = self.serial.wrapping_add(1).max(1);
        let bytes = msg.encode(self.serial);
        self.stream.write_all(&bytes)?;
        Ok(self.serial)
    }

    /// Liest die nächste Nachricht. `Ok(None)` heißt: Zeitlimit erreicht.
    fn read_raw(&mut self, deadline: Option<Instant>) -> Result<Option<Message>, Error> {
        loop {
            if let Some(n) = Message::complete_len(&self.inbuf)? {
                let msg = Message::decode(&self.inbuf[..n]);
                self.inbuf.drain(..n);
                return Ok(Some(msg?));
            }
            let timeout = match deadline {
                Some(d) => {
                    let now = Instant::now();
                    if now >= d {
                        return Ok(None);
                    }
                    Some(d - now)
                }
                None => None,
            };
            self.stream.set_read_timeout(timeout)?;
            let mut chunk = [0u8; 8192];
            match self.stream.read(&mut chunk) {
                Ok(0) => return Err("D-Bus-Verbindung geschlossen".into()),
                Ok(n) => self.inbuf.extend_from_slice(&chunk[..n]),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    return Ok(None)
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e.into()),
            }
        }
    }

    /// Nächste eingehende Nachricht (Signal oder Methodenaufruf).
    pub fn next_message(&mut self, timeout: Option<Duration>) -> Result<Option<Message>, Error> {
        if let Some(m) = self.pending.pop_front() {
            return Ok(Some(m));
        }
        self.read_raw(timeout.map(|t| Instant::now() + t))
    }

    /// Methodenaufruf mit 3 Sekunden Zeitlimit.
    pub fn call(
        &mut self,
        dest: &str,
        path: &str,
        iface: &str,
        member: &str,
        body: Vec<Value>,
    ) -> Result<Vec<Value>, Error> {
        self.call_timeout(dest, path, iface, member, body, Duration::from_secs(3))
    }

    pub fn call_timeout(
        &mut self,
        dest: &str,
        path: &str,
        iface: &str,
        member: &str,
        body: Vec<Value>,
        timeout: Duration,
    ) -> Result<Vec<Value>, Error> {
        let serial = self.send(&Message::method_call(dest, path, iface, member, body))?;
        let deadline = Instant::now() + timeout;
        loop {
            let Some(msg) = self.read_raw(Some(deadline))? else {
                return Err(janus_core::trf!(
                    "Zeitlimit bei {dest} {path} {iface}.{member}",
                    "timeout with {dest} {path} {iface}.{member}"
                )
                .into());
            };
            if msg.reply_serial == Some(serial) {
                return match msg.kind {
                    Some(MsgType::Error) => Err(format!(
                        "{}: {}",
                        msg.error_name.unwrap_or_default(),
                        msg.body.first().and_then(Value::as_str).unwrap_or("")
                    )
                    .into()),
                    _ => Ok(msg.body),
                };
            }
            // Antworten auf längst abgelaufene Aufrufe verwerfen.
            if matches!(msg.kind, Some(MsgType::Signal) | Some(MsgType::MethodCall)) {
                self.pending.push_back(msg);
            }
        }
    }

    /// Viele Aufrufe auf einmal ("Pipelining"): erst alle abschicken, dann
    /// alle Antworten einsammeln. Das spart bei großen Bäumen (Webseiten) ein
    /// Vielfaches an Wartezeit gegenüber einzelnen Aufrufen.
    pub fn call_many(
        &mut self,
        calls: Vec<Message>,
        timeout: Duration,
    ) -> Vec<Result<Vec<Value>, Error>> {
        let n = calls.len();
        let mut results: Vec<Option<Result<Vec<Value>, Error>>> = (0..n).map(|_| None).collect();
        let mut serials = std::collections::HashMap::with_capacity(n);
        for (i, m) in calls.iter().enumerate() {
            match self.send(m) {
                Ok(s) => {
                    serials.insert(s, i);
                }
                Err(e) => results[i] = Some(Err(e.to_string().into())),
            }
        }
        let deadline = Instant::now() + timeout;
        while !serials.is_empty() {
            let msg = match self.read_raw(Some(deadline)) {
                Ok(Some(m)) => m,
                Ok(None) => break,
                Err(e) => {
                    let text = e.to_string();
                    for (_, i) in serials.drain() {
                        results[i] = Some(Err(text.clone().into()));
                    }
                    break;
                }
            };
            if let Some(i) = msg.reply_serial.and_then(|s| serials.remove(&s)) {
                results[i] = Some(match msg.kind {
                    Some(MsgType::Error) => Err(msg.error_name.unwrap_or_default().into()),
                    _ => Ok(msg.body),
                });
            } else if matches!(msg.kind, Some(MsgType::Signal) | Some(MsgType::MethodCall)) {
                self.pending.push_back(msg);
            }
        }
        results
            .into_iter()
            .map(|r| r.unwrap_or_else(|| Err("Zeitlimit".into())))
            .collect()
    }

    /// Eigenschaft lesen (`org.freedesktop.DBus.Properties.Get`).
    pub fn get_property(
        &mut self,
        dest: &str,
        path: &str,
        iface: &str,
        prop: &str,
    ) -> Result<Value, Error> {
        let body = self.call(
            dest,
            path,
            "org.freedesktop.DBus.Properties",
            "Get",
            vec![Value::str(iface), Value::str(prop)],
        )?;
        body.into_iter()
            .next()
            .map(|v| v.unwrap_variant().clone())
            .ok_or_else(|| {
                janus_core::i18n::tr(
                    "leere Antwort auf Properties.Get",
                    "empty answer to Properties.Get",
                )
                .into()
            })
    }

    pub fn set_property(
        &mut self,
        dest: &str,
        path: &str,
        iface: &str,
        prop: &str,
        v: Value,
    ) -> Result<(), Error> {
        self.call(
            dest,
            path,
            "org.freedesktop.DBus.Properties",
            "Set",
            vec![
                Value::str(iface),
                Value::str(prop),
                Value::Variant(Box::new(v)),
            ],
        )
        .map(|_| ())
    }

    /// Signale abonnieren (`org.freedesktop.DBus.AddMatch`).
    pub fn add_match(&mut self, rule: &str) -> Result<(), Error> {
        self.call(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "AddMatch",
            vec![Value::str(rule)],
        )
        .map(|_| ())
    }

    /// Wohlbekannten Namen beanspruchen (für die Test-Anwendung).
    pub fn request_name(&mut self, name: &str) -> Result<(), Error> {
        self.call(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "RequestName",
            vec![Value::str(name), Value::U32(4)], // DO_NOT_QUEUE
        )
        .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_roundtrip() {
        let m = Message::method_call(
            "org.a11y.atspi.Registry",
            "/org/a11y/atspi/accessible/root",
            "org.a11y.atspi.Accessible",
            "GetChildAtIndex",
            vec![Value::I32(3)],
        );
        let bytes = m.encode(42);
        assert_eq!(Message::complete_len(&bytes).unwrap(), Some(bytes.len()));
        assert_eq!(
            Message::complete_len(&bytes[..bytes.len() - 1]).unwrap(),
            None
        );
        let d = Message::decode(&bytes).unwrap();
        assert_eq!(d.serial, 42);
        assert_eq!(d.member.as_deref(), Some("GetChildAtIndex"));
        assert_eq!(d.signature, "i");
        assert_eq!(d.body, vec![Value::I32(3)]);
    }

    #[test]
    fn address_unescape() {
        assert_eq!(unescape("/tmp/a%2cb"), "/tmp/a,b");
        assert_eq!(unescape("/run/user/1000/bus"), "/run/user/1000/bus");
    }
}

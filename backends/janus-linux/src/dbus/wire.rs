//! D-Bus-Datenformat (Marshalling), nur Little Endian.
//!
//! Spezifikation: https://dbus.freedesktop.org/doc/dbus-specification.html
//! Jeder Typ hat eine Ausrichtung (Alignment), auf die vor dem Schreiben mit
//! Nullbytes aufgefüllt wird. Arrays beginnen mit ihrer Länge in Bytes.

use std::fmt;

/// Ein D-Bus-Wert.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Byte(u8),
    Bool(bool),
    I16(i16),
    U16(u16),
    I32(i32),
    U32(u32),
    I64(i64),
    U64(u64),
    Double(f64),
    Str(String),
    ObjPath(String),
    Sig(String),
    /// Variant: Wert mit eigener Signatur.
    Variant(Box<Value>),
    /// Array mit Signatur der Elemente (nötig für leere Arrays).
    Array(String, Vec<Value>),
    Struct(Vec<Value>),
    DictEntry(Box<Value>, Box<Value>),
    Fd(u32),
}

impl Value {
    pub fn str(s: impl Into<String>) -> Value {
        Value::Str(s.into())
    }

    /// Die Signatur dieses Werts, z. B. `a(so)`.
    pub fn signature(&self) -> String {
        match self {
            Value::Byte(_) => "y".into(),
            Value::Bool(_) => "b".into(),
            Value::I16(_) => "n".into(),
            Value::U16(_) => "q".into(),
            Value::I32(_) => "i".into(),
            Value::U32(_) => "u".into(),
            Value::I64(_) => "x".into(),
            Value::U64(_) => "t".into(),
            Value::Double(_) => "d".into(),
            Value::Str(_) => "s".into(),
            Value::ObjPath(_) => "o".into(),
            Value::Sig(_) => "g".into(),
            Value::Variant(_) => "v".into(),
            Value::Array(el, _) => format!("a{el}"),
            Value::Struct(fields) => {
                let inner: String = fields.iter().map(Value::signature).collect();
                format!("({inner})")
            }
            Value::DictEntry(k, v) => format!("{{{}{}}}", k.signature(), v.signature()),
            Value::Fd(_) => "h".into(),
        }
    }

    // Bequeme Zugriffe für die AT-SPI-Schicht.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) | Value::ObjPath(s) | Value::Sig(s) => Some(s),
            Value::Variant(v) => v.as_str(),
            _ => None,
        }
    }
    pub fn as_u32(&self) -> Option<u32> {
        match self {
            Value::U32(x) => Some(*x),
            Value::Variant(v) => v.as_u32(),
            _ => None,
        }
    }
    pub fn as_i32(&self) -> Option<i32> {
        match self {
            Value::I32(x) => Some(*x),
            Value::Variant(v) => v.as_i32(),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Double(x) => Some(*x),
            Value::I32(x) => Some(*x as f64),
            Value::U32(x) => Some(*x as f64),
            Value::Variant(v) => v.as_f64(),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(x) => Some(*x),
            Value::Variant(v) => v.as_bool(),
            _ => None,
        }
    }
    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(_, items) => Some(items),
            Value::Variant(v) => v.as_array(),
            _ => None,
        }
    }
    pub fn as_struct(&self) -> Option<&[Value]> {
        match self {
            Value::Struct(f) => Some(f),
            Value::Variant(v) => v.as_struct(),
            _ => None,
        }
    }
    /// Variant auspacken (auch mehrfach verschachtelt).
    pub fn unwrap_variant(&self) -> &Value {
        match self {
            Value::Variant(v) => v.unwrap_variant(),
            other => other,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireError(pub String);

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "D-Bus-Format: {}", self.0)
    }
}
impl std::error::Error for WireError {}

fn err<T>(msg: impl Into<String>) -> Result<T, WireError> {
    Err(WireError(msg.into()))
}

/// Ausrichtung eines Typs anhand seines ersten Signaturzeichens.
pub fn alignment(sig_char: u8) -> usize {
    match sig_char {
        b'y' | b'g' | b'v' => 1,
        b'n' | b'q' => 2,
        b'b' | b'i' | b'u' | b's' | b'o' | b'a' | b'h' => 4,
        b'x' | b't' | b'd' | b'(' | b'{' => 8,
        _ => 1,
    }
}

/// Länge des ersten vollständigen Typs in einer Signatur.
pub fn single_type_len(sig: &[u8]) -> Result<usize, WireError> {
    match sig.first() {
        None => err("leere Signatur"),
        Some(b'a') => Ok(1 + single_type_len(&sig[1..])?),
        Some(&open @ (b'(' | b'{')) => {
            let close = if open == b'(' { b')' } else { b'}' };
            let mut i = 1;
            while i < sig.len() && sig[i] != close {
                i += single_type_len(&sig[i..])?;
            }
            if i >= sig.len() {
                return err("Klammer nicht geschlossen");
            }
            Ok(i + 1)
        }
        Some(c) if b"ybnqiuxtdsogvh".contains(c) => Ok(1),
        Some(c) => err(format!("unbekannter Typ {:?}", *c as char)),
    }
}

/// Teilt eine Signatur in einzelne vollständige Typen, `sa(so)` → `s`, `a(so)`.
pub fn split_signature(sig: &str) -> Result<Vec<String>, WireError> {
    let b = sig.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let n = single_type_len(&b[i..])?;
        out.push(sig[i..i + n].to_string());
        i += n;
    }
    Ok(out)
}

// ───────────────────────── Schreiben ─────────────────────────

#[derive(Default)]
pub struct Encoder {
    pub buf: Vec<u8>,
}

impl Encoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Startet bei einem Versatz, damit die Ausrichtung im Gesamtpuffer stimmt.
    pub fn pad(&mut self, align: usize) {
        while self.buf.len() % align != 0 {
            self.buf.push(0);
        }
    }

    fn u32(&mut self, x: u32) {
        self.pad(4);
        self.buf.extend_from_slice(&x.to_le_bytes());
    }

    fn string(&mut self, s: &str) {
        self.u32(s.len() as u32);
        self.buf.extend_from_slice(s.as_bytes());
        self.buf.push(0);
    }

    fn sig(&mut self, s: &str) {
        self.buf.push(s.len() as u8);
        self.buf.extend_from_slice(s.as_bytes());
        self.buf.push(0);
    }

    pub fn write(&mut self, v: &Value) {
        match v {
            Value::Byte(x) => self.buf.push(*x),
            Value::Bool(x) => self.u32(*x as u32),
            Value::I16(x) => {
                self.pad(2);
                self.buf.extend_from_slice(&x.to_le_bytes())
            }
            Value::U16(x) => {
                self.pad(2);
                self.buf.extend_from_slice(&x.to_le_bytes())
            }
            Value::I32(x) => {
                self.pad(4);
                self.buf.extend_from_slice(&x.to_le_bytes())
            }
            Value::U32(x) | Value::Fd(x) => self.u32(*x),
            Value::I64(x) => {
                self.pad(8);
                self.buf.extend_from_slice(&x.to_le_bytes())
            }
            Value::U64(x) => {
                self.pad(8);
                self.buf.extend_from_slice(&x.to_le_bytes())
            }
            Value::Double(x) => {
                self.pad(8);
                self.buf.extend_from_slice(&x.to_le_bytes())
            }
            Value::Str(s) | Value::ObjPath(s) => self.string(s),
            Value::Sig(s) => self.sig(s),
            Value::Variant(inner) => {
                self.sig(&inner.signature());
                self.write(inner);
            }
            Value::Array(el, items) => {
                self.pad(4);
                let len_pos = self.buf.len();
                self.buf.extend_from_slice(&[0; 4]);
                self.pad(alignment(el.as_bytes()[0]));
                let start = self.buf.len();
                for it in items {
                    self.write(it);
                }
                let len = (self.buf.len() - start) as u32;
                self.buf[len_pos..len_pos + 4].copy_from_slice(&len.to_le_bytes());
            }
            Value::Struct(fields) => {
                self.pad(8);
                for f in fields {
                    self.write(f);
                }
            }
            Value::DictEntry(k, val) => {
                self.pad(8);
                self.write(k);
                self.write(val);
            }
        }
    }
}

// ───────────────────────── Lesen ─────────────────────────

pub struct Decoder<'a> {
    buf: &'a [u8],
    pub pos: usize,
}

impl<'a> Decoder<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Decoder { buf, pos: 0 }
    }

    pub fn at(buf: &'a [u8], pos: usize) -> Self {
        Decoder { buf, pos }
    }

    fn align(&mut self, a: usize) -> Result<(), WireError> {
        let new = self.pos.div_ceil(a) * a;
        if new > self.buf.len() {
            return err("Ende beim Auffüllen");
        }
        self.pos = new;
        Ok(())
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], WireError> {
        if self.pos + n > self.buf.len() {
            return err("Nachricht zu kurz");
        }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    fn u32(&mut self) -> Result<u32, WireError> {
        self.align(4)?;
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn string(&mut self) -> Result<String, WireError> {
        let len = self.u32()? as usize;
        let s = self.take(len)?;
        self.take(1)?; // Nullbyte
        String::from_utf8(s.to_vec()).map_err(|_| WireError("kein UTF-8".into()))
    }

    fn sig(&mut self) -> Result<String, WireError> {
        let len = self.take(1)?[0] as usize;
        let s = self.take(len)?;
        self.take(1)?;
        String::from_utf8(s.to_vec()).map_err(|_| WireError("kein UTF-8".into()))
    }

    /// Liest alle Werte einer Signatur, z. B. den Körper einer Nachricht.
    pub fn read_all(&mut self, sig: &str) -> Result<Vec<Value>, WireError> {
        split_signature(sig)?
            .iter()
            .map(|t| self.read(t.as_bytes()))
            .collect()
    }

    /// Liest genau einen vollständigen Typ.
    pub fn read(&mut self, sig: &[u8]) -> Result<Value, WireError> {
        let c = *sig.first().ok_or(WireError("leere Signatur".into()))?;
        Ok(match c {
            b'y' => Value::Byte(self.take(1)?[0]),
            b'b' => Value::Bool(self.u32()? != 0),
            b'n' => {
                self.align(2)?;
                Value::I16(i16::from_le_bytes(self.take(2)?.try_into().unwrap()))
            }
            b'q' => {
                self.align(2)?;
                Value::U16(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
            }
            b'i' => {
                self.align(4)?;
                Value::I32(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
            }
            b'u' => Value::U32(self.u32()?),
            b'h' => Value::Fd(self.u32()?),
            b'x' => {
                self.align(8)?;
                Value::I64(i64::from_le_bytes(self.take(8)?.try_into().unwrap()))
            }
            b't' => {
                self.align(8)?;
                Value::U64(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
            }
            b'd' => {
                self.align(8)?;
                Value::Double(f64::from_le_bytes(self.take(8)?.try_into().unwrap()))
            }
            b's' => Value::Str(self.string()?),
            b'o' => Value::ObjPath(self.string()?),
            b'g' => Value::Sig(self.sig()?),
            b'v' => {
                let s = self.sig()?;
                if split_signature(&s)?.len() != 1 {
                    return err("Variant mit mehreren Typen");
                }
                Value::Variant(Box::new(self.read(s.as_bytes())?))
            }
            b'a' => {
                let el_len = single_type_len(&sig[1..])?;
                let el = &sig[1..1 + el_len];
                let len = self.u32()? as usize;
                if len > 64 * 1024 * 1024 {
                    return err("Array zu groß");
                }
                self.align(alignment(el[0]))?;
                let end = self.pos + len;
                if end > self.buf.len() {
                    return err("Array länger als Nachricht");
                }
                let mut items = Vec::new();
                while self.pos < end {
                    items.push(self.read(el)?);
                }
                Value::Array(String::from_utf8_lossy(el).into_owned(), items)
            }
            b'(' => {
                self.align(8)?;
                let n = single_type_len(sig)?;
                let inner = std::str::from_utf8(&sig[1..n - 1]).unwrap_or("");
                Value::Struct(self.read_all(inner)?)
            }
            b'{' => {
                self.align(8)?;
                let n = single_type_len(sig)?;
                let inner = &sig[1..n - 1];
                let kl = single_type_len(inner)?;
                let k = self.read(&inner[..kl])?;
                let v = self.read(&inner[kl..])?;
                Value::DictEntry(Box::new(k), Box::new(v))
            }
            other => return err(format!("unbekannter Typ {:?}", other as char)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(v: Value) {
        let mut e = Encoder::new();
        e.write(&v);
        let sig = v.signature();
        let mut d = Decoder::new(&e.buf);
        assert_eq!(d.read(sig.as_bytes()).unwrap(), v, "Signatur {sig}");
        assert_eq!(d.pos, e.buf.len());
    }

    #[test]
    fn roundtrips() {
        roundtrip(Value::str("Hallo"));
        roundtrip(Value::U32(7));
        roundtrip(Value::Double(0.5));
        roundtrip(Value::Array(
            "(so)".into(),
            vec![
                Value::Struct(vec![Value::str(":1.5"), Value::ObjPath("/a/b".into())]),
                Value::Struct(vec![Value::str(":1.6"), Value::ObjPath("/c".into())]),
            ],
        ));
        roundtrip(Value::Array("(so)".into(), vec![]));
        roundtrip(Value::Struct(vec![
            Value::str("focused"),
            Value::I32(1),
            Value::I32(0),
            Value::Variant(Box::new(Value::I32(0))),
            Value::Array(
                "{sv}".into(),
                vec![Value::DictEntry(
                    Box::new(Value::str("k")),
                    Box::new(Value::Variant(Box::new(Value::U64(9)))),
                )],
            ),
        ]));
    }

    #[test]
    fn signatures() {
        assert_eq!(
            split_signature("siiva{sv}").unwrap(),
            ["s", "i", "i", "v", "a{sv}"]
        );
        assert_eq!(split_signature("a(so)u").unwrap(), ["a(so)", "u"]);
        assert!(split_signature("(s").is_err());
    }
}

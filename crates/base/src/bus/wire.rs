//! What goes through the bus: values with their types, and messages.

use super::{Answer, Error};
use std::os::fd::OwnedFd;
use std::sync::Arc;

/// An open file that goes to another program. Two are the same one if they
/// come from the same [`Value::file`].
#[derive(Clone, Debug)]
pub struct Handle(pub(super) Arc<OwnedFd>);

impl PartialEq for Handle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// A value; those with others inside know what types they can be, also when
/// they have none.
#[derive(Clone, PartialEq, Debug)]
pub enum Value {
    Byte(u8),
    Bool(bool),
    I16(i16),
    U16(u16),
    I32(i32),
    U32(u32),
    I64(i64),
    U64(u64),
    F64(f64),
    Text(String),
    Path(String),
    Signature(String),
    /// A list of bytes, which would be big as the others are.
    Bytes(Vec<u8>),
    /// The type of each one, and them.
    List(String, Vec<Value>),
    /// The types of a name and its value, and them.
    Map(String, Vec<(Value, Value)>),
    Struct(Vec<Value>),
    Variant(Box<Value>),
    /// Only to be sent: one that comes is let go of, and its number is left.
    File(Handle),
}

macro_rules! from {
    ($($t:ty => $v:ident),*) => { $(impl From<$t> for Value { fn from(v: $t) -> Self { Self::$v(v.into()) } })* };
}
from!(u8 => Byte, bool => Bool, i32 => I32, u32 => U32, i64 => I64, u64 => U64, f64 => F64, &str => Text, String => Text);

impl Value {
    pub fn path(text: &str) -> Self {
        Self::Path(text.to_owned())
    }
    /// A variant with it.
    pub fn any(v: impl Into<Self>) -> Self {
        Self::Variant(Box::new(v.into()))
    }
    pub fn file(f: impl Into<OwnedFd>) -> Self {
        Self::File(Handle(Arc::new(f.into())))
    }
    pub fn texts<T: Into<String>>(all: impl IntoIterator<Item = T>) -> Self {
        Self::List("s".into(), all.into_iter().map(|t| Self::Text(t.into())).collect())
    }
    /// Things by their name, each of its type.
    pub fn map<'a>(all: impl IntoIterator<Item = (&'a str, Self)>) -> Self {
        Self::Map("sv".into(), all.into_iter().map(|(k, v)| (k.into(), Self::Variant(Box::new(v)))).collect())
    }

    /// Out of its variants.
    pub fn plain(self) -> Self {
        match self {
            Self::Variant(v) => v.plain(),
            v => v,
        }
    }
    fn inside(&self) -> &Self {
        match self {
            Self::Variant(v) => v.inside(),
            v => v,
        }
    }
    pub fn text(&self) -> Option<&str> {
        match self.inside() {
            Self::Text(t) | Self::Path(t) | Self::Signature(t) => Some(t),
            _ => None,
        }
    }
    pub fn bool(&self) -> Option<bool> {
        if let Self::Bool(v) = self.inside() { Some(*v) } else { None }
    }
    /// Any whole number.
    pub fn int(&self) -> Option<i64> {
        Some(match *self.inside() {
            Self::Byte(v) => v.into(),
            Self::I16(v) => v.into(),
            Self::U16(v) => v.into(),
            Self::I32(v) => v.into(),
            Self::U32(v) => v.into(),
            Self::I64(v) => v,
            Self::U64(v) => v.try_into().ok()?,
            _ => return None,
        })
    }
    pub fn float(&self) -> Option<f64> {
        if let Self::F64(v) = self.inside() { Some(*v) } else { self.int().map(|v| v as f64) }
    }
    /// The ones in a list or a struct.
    pub fn all(&self) -> &[Self] {
        match self.inside() {
            Self::List(_, all) | Self::Struct(all) => all,
            _ => &[],
        }
    }
    /// One of a map, by its name.
    pub fn get(&self, name: &str) -> Option<&Self> {
        let Self::Map(_, all) = self.inside() else { return None };
        all.iter().find(|(k, _)| k.text() == Some(name)).map(|(_, v)| v.inside())
    }

    pub fn signature(&self) -> String {
        let one = match self {
            Self::Byte(_) => "y",
            Self::Bool(_) => "b",
            Self::I16(_) => "n",
            Self::U16(_) => "q",
            Self::I32(_) => "i",
            Self::U32(_) => "u",
            Self::I64(_) => "x",
            Self::U64(_) => "t",
            Self::F64(_) => "d",
            Self::Text(_) => "s",
            Self::Path(_) => "o",
            Self::Signature(_) => "g",
            Self::Variant(_) => "v",
            Self::File(_) => "h",
            Self::Bytes(_) => "ay",
            Self::List(of, _) => return format!("a{of}"),
            Self::Map(of, _) => return format!("a{{{of}}}"),
            Self::Struct(all) => return format!("({})", all.iter().map(Self::signature).collect::<String>()),
        };
        one.to_owned()
    }

    fn write(&self, w: &mut Writer) -> Option<()> {
        match self {
            Self::Byte(v) => w.0.push(*v),
            Self::Bool(v) => w.number((*v as u32).to_le_bytes()),
            Self::I16(v) => w.number(v.to_le_bytes()),
            Self::U16(v) => w.number(v.to_le_bytes()),
            Self::I32(v) => w.number(v.to_le_bytes()),
            Self::U32(v) => w.number(v.to_le_bytes()),
            Self::I64(v) => w.number(v.to_le_bytes()),
            Self::U64(v) => w.number(v.to_le_bytes()),
            Self::F64(v) => w.number(v.to_le_bytes()),
            Self::Text(t) | Self::Path(t) => {
                w.number(u32::try_from(t.len()).ok()?.to_le_bytes());
                w.text(t)?;
            }
            Self::Signature(t) => {
                w.0.push(t.len().try_into().ok()?);
                w.text(t)?;
            }
            Self::File(f) => {
                w.number((w.1.len() as u32).to_le_bytes());
                w.1.push(f.clone());
            }
            Self::Variant(v) => {
                Self::Signature(v.signature()).write(w)?;
                v.write(w)?;
            }
            Self::Bytes(all) => w.list(1, |w| {
                w.0.extend_from_slice(all);
                Some(())
            })?,
            Self::List(of, all) => w.list(alignment(*of.as_bytes().first()?), |w| {
                all.iter().try_for_each(|v| if v.signature() == *of { v.write(w) } else { None })
            })?,
            Self::Map(of, all) => w.list(8, |w| {
                all.iter().try_for_each(|(k, v)| {
                    w.align(8);
                    if k.signature() + &v.signature() != *of {
                        return None;
                    }
                    k.write(w)?;
                    v.write(w)
                })
            })?,
            Self::Struct(all) => {
                w.align(8);
                all.iter().try_for_each(|v| v.write(w))?;
            }
        }
        Some(())
    }
}

/// How many bytes the place of a type is a multiple of.
fn alignment(kind: u8) -> usize {
    match kind {
        b'y' | b'g' | b'v' => 1,
        b'n' | b'q' => 2,
        b'x' | b't' | b'd' | b'(' | b'{' => 8,
        _ => 4,
    }
}

/// The bytes, and the files that go with them.
#[derive(Default)]
struct Writer(Vec<u8>, Vec<Handle>);

impl Writer {
    fn align(&mut self, to: usize) {
        self.0.resize(self.0.len().next_multiple_of(to), 0);
    }
    fn number<const N: usize>(&mut self, bytes: [u8; N]) {
        self.align(N);
        self.0.extend(bytes);
    }
    fn text(&mut self, t: &str) -> Option<()> {
        if t.contains('\0') {
            return None;
        }
        self.0.extend(t.as_bytes());
        self.0.push(0);
        Some(())
    }
    fn list(&mut self, to: usize, f: impl FnOnce(&mut Self) -> Option<()>) -> Option<()> {
        self.number([0; 4]);
        let at = self.0.len();
        self.align(to);
        let from = self.0.len();
        f(self)?;
        let long = u32::try_from(self.0.len() - from).ok()?;
        self.0[at - 4..at].copy_from_slice(&long.to_le_bytes());
        Some(())
    }
}

/// Things inside of others only so far, as the bus says.
const DEEP: u32 = 64;
/// No message is written longer, nor read: a bus takes up to four times this.
pub(super) const MOST: usize = 32 << 20;
/// What a message can take once it is read. A few bytes are enough to say that
/// there are many things inside of others, and each of them is far larger here.
const ROOM: usize = 64 << 20;

/// How many bytes of a signature its first type is.
fn first_type(s: &[u8], deep: u32) -> Option<usize> {
    match s.first()? {
        _ if deep > DEEP => None,
        b'y' | b'b' | b'n' | b'q' | b'i' | b'u' | b'x' | b't' | b'd' | b's' | b'o' | b'g' | b'h' | b'v' => Some(1),
        b'a' if s.get(1) == Some(&b'{') => {
            let name = first_type(&s[2..], deep + 1).filter(|_| !matches!(s[2], b'a' | b'(' | b'v'))?;
            let value = first_type(&s[2 + name..], deep + 1)?;
            (s.get(2 + name + value) == Some(&b'}')).then_some(3 + name + value)
        }
        b'a' => Some(1 + first_type(&s[1..], deep + 1)?),
        b'(' => {
            let mut at = 1;
            while s.get(at) != Some(&b')') {
                at += first_type(&s[at..], deep + 1)?;
            }
            (at > 1).then_some(at + 1)
        }
        _ => None,
    }
}

/// The types of a signature, one by one, up to one that is wrong.
pub fn types(mut s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    while let Some(n) = first_type(s.as_bytes(), 0) {
        let (one, rest) = s.split_at(n);
        out.push(one);
        s = rest;
    }
    out
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    /// The first byte of a number is the big one.
    big: bool,
    /// How many bytes what is read can still take.
    room: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8], at: usize) -> Option<Self> {
        let big = match bytes.first()? {
            b'l' => false,
            b'B' => true,
            _ => return None,
        };
        Some(Self { bytes, at, big, room: ROOM })
    }
    /// Counts what is going to be kept, before it is.
    fn keep(&mut self, bytes: usize) -> Option<()> {
        self.room = self.room.checked_sub(bytes)?;
        Some(())
    }
    fn align(&mut self, to: usize) {
        self.at = self.at.next_multiple_of(to);
    }
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let out = self.bytes.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(out)
    }
    fn number<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.align(N);
        let mut out: [u8; N] = self.take(N)?.try_into().ok()?;
        if self.big {
            out.reverse();
        }
        Some(out)
    }
    fn u32(&mut self) -> Option<u32> {
        self.number().map(u32::from_le_bytes)
    }
    fn text(&mut self, long: usize) -> Option<String> {
        let t = self.take(long)?;
        self.keep(long)?;
        (self.take(1)? == [0]).then(|| String::from_utf8(t.to_vec()).ok())?
    }
    fn signature(&mut self) -> Option<String> {
        let long = self.take(1)?[0] as usize;
        self.text(long)
    }

    fn value(&mut self, kind: &str, deep: u32) -> Option<Value> {
        if deep > DEEP {
            return None;
        }
        // The first one of a list takes the room of four, and a list that
        // grows has for a while its old room too.
        self.keep(4 * size_of::<Value>())?;
        Some(match *kind.as_bytes().first()? {
            b'y' => Value::Byte(self.take(1)?[0]),
            b'b' => Value::Bool(self.u32()? != 0),
            b'n' => Value::I16(i16::from_le_bytes(self.number()?)),
            b'q' => Value::U16(u16::from_le_bytes(self.number()?)),
            b'i' => Value::I32(i32::from_le_bytes(self.number()?)),
            // (A file that comes along is only its number.)
            b'u' | b'h' => Value::U32(self.u32()?),
            b'x' => Value::I64(i64::from_le_bytes(self.number()?)),
            b't' => Value::U64(u64::from_le_bytes(self.number()?)),
            b'd' => Value::F64(f64::from_le_bytes(self.number()?)),
            c @ (b's' | b'o') => {
                let long = self.u32()? as usize;
                let text = self.text(long)?;
                if c == b's' { Value::Text(text) } else { Value::Path(text) }
            }
            b'g' => Value::Signature(self.signature()?),
            b'v' => {
                let kind = self.signature()?;
                if first_type(kind.as_bytes(), deep)? != kind.len() {
                    return None;
                }
                Value::Variant(Box::new(self.value(&kind, deep + 1)?))
            }
            b'a' => {
                let long = self.u32()? as usize;
                let of = &kind[1..];
                self.align(alignment(of.as_bytes()[0]));
                let end = self.at.checked_add(long).filter(|e| *e <= self.bytes.len())?;
                self.keep(of.len())?;
                let out = match of.as_bytes()[0] {
                    b'y' => {
                        self.keep(long)?;
                        Value::Bytes(self.take(long)?.to_vec())
                    }
                    b'{' => {
                        let of = &of[1..of.len() - 1];
                        let (name, value) = of.split_at(first_type(of.as_bytes(), deep)?);
                        let mut all = Vec::new();
                        while self.at < end {
                            self.align(8);
                            all.push((self.value(name, deep + 1)?, self.value(value, deep + 1)?));
                        }
                        Value::Map(of.to_owned(), all)
                    }
                    _ => {
                        let mut all = Vec::new();
                        while self.at < end {
                            all.push(self.value(of, deep + 1)?);
                        }
                        Value::List(of.to_owned(), all)
                    }
                };
                if self.at != end {
                    return None;
                }
                out
            }
            b'(' => {
                self.align(8);
                let all = types(&kind[1..kind.len() - 1]);
                Value::Struct(all.into_iter().map(|t| self.value(t, deep + 1)).collect::<Option<_>>()?)
            }
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Call = 1,
    Return = 2,
    Error = 3,
    Signal = 4,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Message {
    pub kind: Kind,
    pub no_answer: bool,
    pub serial: u32,
    /// The one it is the answer of.
    pub answers: u32,
    pub path: String,
    pub interface: String,
    pub member: String,
    pub error: String,
    pub to: String,
    pub sender: String,
    pub signature: String,
    pub body: Vec<Value>,
}

/// The bytes of a message that begins with these 16. None for what no bus
/// lets through: there is no telling where the next one begins.
pub fn length(head: &[u8]) -> Option<usize> {
    let mut r = Reader::new(head, 4)?;
    let body = r.u32()? as usize;
    r.at = 12;
    let fields = r.u32()? as usize;
    let all = (16 + fields).next_multiple_of(8).checked_add(body)?;
    (all <= 4 * MOST).then_some(all)
}

impl Message {
    fn new(kind: Kind, body: Vec<Value>) -> Self {
        let text = String::new;
        Self {
            kind,
            no_answer: kind != Kind::Call,
            serial: 0,
            answers: 0,
            path: text(),
            interface: text(),
            member: text(),
            error: text(),
            to: text(),
            sender: text(),
            signature: text(),
            body,
        }
    }
    pub(super) fn call(to: &str, path: &str, interface: &str, member: &str, body: Vec<Value>) -> Self {
        Self {
            to: to.into(),
            ..Self { kind: Kind::Call, no_answer: false, ..Self::signal(path, interface, member, body) }
        }
    }
    pub(super) fn signal(path: &str, interface: &str, member: &str, body: Vec<Value>) -> Self {
        let new = Self::new(Kind::Signal, body);
        Self { path: path.into(), interface: interface.into(), member: member.into(), ..new }
    }
    pub(super) fn answer(&self, answer: Answer) -> Self {
        let new = match answer {
            Ok(body) => Self::new(Kind::Return, body),
            Err(Error { name, text }) => Self { error: name, ..Self::new(Kind::Error, vec![text.into()]) },
        };
        Self { answers: self.serial, to: self.sender.clone(), ..new }
    }

    /// One of the values it brings, as a text or a number: "" or 0 when it is
    /// not there.
    pub fn text(&self, i: usize) -> &str {
        self.body.get(i).and_then(Value::text).unwrap_or("")
    }
    pub fn int(&self, i: usize) -> i64 {
        self.body.get(i).and_then(Value::int).unwrap_or(0)
    }

    /// Its bytes and the files that go with them. None when something of it
    /// cannot be written.
    pub(super) fn write(&self, serial: u32) -> Option<(Vec<u8>, Vec<Handle>)> {
        let mut body = Writer::default();
        self.body.iter().try_for_each(|v| v.write(&mut body))?;
        let signature: String = self.body.iter().map(Value::signature).collect();
        let fields = [
            (1, Value::path(&self.path)),
            (2, self.interface.as_str().into()),
            (3, self.member.as_str().into()),
            (4, self.error.as_str().into()),
            (5, self.answers.into()),
            (6, self.to.as_str().into()),
            (8, Value::Signature(signature)),
            (9, (body.1.len() as u32).into()),
        ];
        let said = fields.into_iter().filter(|(_, v)| v.text() != Some("") && *v != Value::U32(0));
        let fields =
            said.map(|(code, v)| Value::Struct(vec![Value::Byte(code), Value::Variant(Box::new(v))])).collect();
        let mut w = Writer(vec![b'l', self.kind as u8, self.no_answer as u8, 1], Vec::new());
        w.number(u32::try_from(body.0.len()).ok()?.to_le_bytes());
        w.number(serial.to_le_bytes());
        Value::List("(yv)".into(), fields).write(&mut w)?;
        w.align(8);
        w.0.extend(body.0);
        (w.0.len() < MOST).then_some((w.0, body.1))
    }

    /// None if it is wrong, or if it would take more than any should.
    pub(super) fn read(bytes: &[u8]) -> Option<Self> {
        if length(bytes.get(..16)?)? != bytes.len() {
            return None;
        }
        let kind = match bytes[1] {
            1 => Kind::Call,
            2 => Kind::Return,
            3 => Kind::Error,
            4 => Kind::Signal,
            _ => return None,
        };
        let mut r = Reader::new(bytes, 8)?;
        let mut m = Self { no_answer: bytes[2] & 1 == 1, serial: r.u32()?, ..Self::new(kind, Vec::new()) };
        for field in r.value("a(yv)", 0)?.all() {
            let [Value::Byte(code), v] = field.all() else { continue };
            let text = || v.text().unwrap_or("").to_owned();
            match code {
                1 => m.path = text(),
                2 => m.interface = text(),
                3 => m.member = text(),
                4 => m.error = text(),
                5 => m.answers = v.int()?.try_into().ok()?,
                6 => m.to = text(),
                7 => m.sender = text(),
                8 => m.signature = text(),
                _ => {}
            }
        }
        r.align(8);
        let all = types(&m.signature);
        if all.iter().map(|t| t.len()).sum::<usize>() != m.signature.len() {
            return None;
        }
        m.body = all.into_iter().map(|t| r.value(t, 0)).collect::<Option<_>>()?;
        Some(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_kinds() -> Vec<Value> {
        let map = Value::map([("a", true.into()), ("b", Value::texts(["x", "y"])), ("c", Value::I16(-3))]);
        let none = Value::List("(iay)".into(), vec![]);
        let row = Value::Struct(vec![1.into(), Value::Bytes(vec![1, 2, 3])]);
        let deep = Value::Struct(vec![Value::Byte(7), Value::Struct(vec![Value::U64(1 << 40), "ñ".into()])]);
        vec![
            Value::Byte(1),
            map,
            none,
            Value::List("(iay)".into(), vec![row.clone(), row]),
            Value::any(deep),
            Value::path("/a/b"),
            Value::Signature("a{sv}".into()),
            1.5.into(),
            Value::I64(-9),
            Value::U16(60_000),
        ]
    }

    #[test]
    fn there_and_back() {
        let m = Message { no_answer: true, ..Message::call(":1.2", "/a", "x.Y", "Do", all_kinds()) };
        let bytes = m.write(77).unwrap().0;
        assert_eq!(length(&bytes[..16]), Some(bytes.len()));
        let got = Message::read(&bytes).unwrap();
        assert_eq!(got.signature, "ya{sv}a(iay)a(iay)vogdxq");
        assert_eq!(got, Message { serial: 77, signature: got.signature.clone(), ..m });
        assert_eq!(got.body[1].get("b").map(|b| b.all().len()), Some(2));
        // As the bus writes it: little numbers first, its fields to eight.
        let hello = Message::call("a.b", "/", "", "Hi", vec![]).write(1).unwrap().0;
        assert_eq!(hello[..24], *b"l\x01\x00\x01\0\0\0\0\x01\0\0\0\x2c\0\0\0\x01\x01o\0\x01\0\0\0");
    }

    #[test]
    fn what_is_wrong_is_refused() {
        for s in ["a", "(", "()", "a{sv", "a{vs}", "a{s}", "{sv}", "z", "a{(i)s}", "(i"] {
            assert!(types(s).is_empty(), "{s}");
        }
        assert_eq!(types("ia{sv}(i(s))aas"), ["i", "a{sv}", "(i(s))", "aas"]);
        assert!(types(&"a".repeat(200)).is_empty());
        let wrong = [Value::List("i".into(), vec!["a".into()]), "a\0b".into()];
        assert!(wrong.into_iter().all(|v| Message::signal("/", "a.b", "C", vec![v]).write(1).is_none()));
        // Anything at all, and no panic.
        let whole = Message::call(":1.2", "/a", "x.Y", "Do", all_kinds()).write(1).unwrap().0;
        for at in 0..whole.len() {
            assert!(Message::read(&whole[..at]).is_none());
            for v in [0, 1, 7, 40, 97, 118, 127, 128, 255] {
                let mut other = whole.clone();
                other[at] = v;
                Message::read(&other);
            }
        }
    }

    /// One of a list of lists, with each thing inside of sixty others: from a
    /// byte or two came thousands.
    #[test]
    fn what_would_take_too_much_is_refused() {
        let nested = |n: usize| {
            let row = (0..60).fold(Value::Byte(0), |v, _| Value::Struct(vec![v]));
            Message::signal("/", "a.b", "C", vec![Value::List(row.signature(), vec![row; n])]).write(1).unwrap().0
        };
        let some = Message::read(&nested(1000)).unwrap();
        assert_eq!(some.body[0].all().len(), 1000);
        let large = nested(20_000);
        assert!(large.len() < 200 << 10);
        assert!(Message::read(&large).is_none());
        // What is only long goes through, up to what a message can be.
        let long = Message::signal("/", "a.b", "C", vec![Value::Bytes(vec![7; 30 << 20])]).write(1).unwrap().0;
        assert!(Message::read(&long).is_some());
        let names = Value::texts((0..100_000).map(|i| format!("file:///home/one/Music/{i}.flac")));
        assert!(Message::read(&Message::signal("/", "a.b", "C", vec![names]).write(1).unwrap().0).is_some());
    }
}

//! The admin contract's messages in protocol buffers' wire format.
//!
//! Written by hand: the contract is a handful of small messages, which is less
//! machinery than a code generator and a build script. The field numbers and
//! types below are the contract.

/// Wire types used here: varint, length-delimited, 64-bit, 32-bit.
const VARINT: u8 = 0;
const LEN: u8 = 2;
const FIXED_64: u8 = 1;
const FIXED_32: u8 = 5;

/// One message, encoded field by field.
pub trait Message: Sized {
    fn encode(&self) -> Vec<u8>;
    fn decode(bytes: &[u8]) -> Result<Self, String>;
}

pub struct Writer(Vec<u8>);

impl Writer {
    pub fn new() -> Self {
        Self(Vec::new())
    }

    pub fn varint(&mut self, mut value: u64) {
        while value >= 0x80 {
            self.0.push(value as u8 | 0x80);
            value >>= 7;
        }
        self.0.push(value as u8);
    }

    fn tag(&mut self, field: u32, wire: u8) {
        self.varint(u64::from(field) << 3 | u64::from(wire));
    }

    pub fn uint(&mut self, field: u32, value: u64) {
        self.tag(field, VARINT);
        self.varint(value);
    }

    pub fn bool(&mut self, field: u32, value: bool) {
        self.uint(field, u64::from(value));
    }

    pub fn string(&mut self, field: u32, value: &str) {
        self.tag(field, LEN);
        self.varint(value.len() as u64);
        self.0.extend_from_slice(value.as_bytes());
    }

    pub fn message(&mut self, field: u32, message: &[u8]) {
        self.tag(field, LEN);
        self.varint(message.len() as u64);
        self.0.extend_from_slice(message);
    }

    pub fn finish(self) -> Vec<u8> {
        self.0
    }
}

pub struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    pub fn varint(&mut self) -> Result<u64, String> {
        let mut value = 0_u64;
        for shift in (0..64).step_by(7) {
            let byte = *self.bytes.get(self.at).ok_or("a varint ends early")?;
            self.at += 1;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err("a varint is longer than 64 bits".into())
    }

    /// The next field's number and wire type, or `None` at the end.
    pub fn field(&mut self) -> Result<Option<(u32, u8)>, String> {
        if self.at == self.bytes.len() {
            return Ok(None);
        }
        let tag = self.varint()?;
        Ok(Some(((tag >> 3) as u32, (tag & 7) as u8)))
    }

    fn length(&mut self) -> Result<usize, String> {
        let length = usize::try_from(self.varint()?).map_err(|_| "a length is too large")?;
        if self.at + length > self.bytes.len() {
            return Err("a field ends past the message".into());
        }
        Ok(length)
    }

    pub fn bytes(&mut self) -> Result<&'a [u8], String> {
        let length = self.length()?;
        let bytes = &self.bytes[self.at..self.at + length];
        self.at += length;
        Ok(bytes)
    }

    pub fn string(&mut self) -> Result<String, String> {
        String::from_utf8(self.bytes()?.to_vec()).map_err(|_| "a string is not UTF-8".into())
    }

    pub fn uint(&mut self) -> Result<u64, String> {
        self.varint()
    }

    pub fn bool(&mut self) -> Result<bool, String> {
        Ok(self.varint()? != 0)
    }

    /// Steps over a field this build does not know about (a newer server).
    pub fn skip(&mut self, wire: u8) -> Result<(), String> {
        match wire {
            VARINT => {
                self.varint()?;
                Ok(())
            }
            LEN => self.bytes().map(|_| ()),
            FIXED_64 => self.skip_bytes(8),
            FIXED_32 => self.skip_bytes(4),
            other => Err(format!("wire type {other} is not known")),
        }
    }

    fn skip_bytes(&mut self, count: usize) -> Result<(), String> {
        if self.at + count > self.bytes.len() {
            return Err("a field ends past the message".into());
        }
        self.at += count;
        Ok(())
    }
}

/// `Health`: what the server is running and whether it is set up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Health {
    pub version: String,
    pub has_superuser: bool,
    pub message: String,
}

impl Message for Health {
    fn encode(&self) -> Vec<u8> {
        let mut w = Writer::new();
        w.string(1, &self.version);
        w.bool(2, self.has_superuser);
        w.string(3, &self.message);
        w.finish()
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut out = Self::default();
        let mut r = Reader::new(bytes);
        while let Some((field, wire)) = r.field()? {
            match (field, wire) {
                (1, LEN) => out.version = r.string()?,
                (2, VARINT) => out.has_superuser = r.bool()?,
                (3, LEN) => out.message = r.string()?,
                _ => r.skip(wire)?,
            }
        }
        Ok(out)
    }
}

/// `Credentials`: what the superuser signs in with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Credentials {
    pub email: String,
    pub password: String,
}

impl Message for Credentials {
    fn encode(&self) -> Vec<u8> {
        let mut w = Writer::new();
        w.string(1, &self.email);
        w.string(2, &self.password);
        w.finish()
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut out = Self::default();
        let mut r = Reader::new(bytes);
        while let Some((field, wire)) = r.field()? {
            match (field, wire) {
                (1, LEN) => out.email = r.string()?,
                (2, LEN) => out.password = r.string()?,
                _ => r.skip(wire)?,
            }
        }
        Ok(out)
    }
}

/// `Token`: the session the server hands back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Token {
    pub token: String,
}

impl Message for Token {
    fn encode(&self) -> Vec<u8> {
        let mut w = Writer::new();
        w.string(1, &self.token);
        w.finish()
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut out = Self::default();
        let mut r = Reader::new(bytes);
        while let Some((field, wire)) = r.field()? {
            match (field, wire) {
                (1, LEN) => out.token = r.string()?,
                _ => r.skip(wire)?,
            }
        }
        Ok(out)
    }
}

/// `Field`: one column of a collection.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Field {
    pub name: String,
    pub kind: String,
    pub required: bool,
}

impl Message for Field {
    fn encode(&self) -> Vec<u8> {
        let mut w = Writer::new();
        w.string(1, &self.name);
        w.string(2, &self.kind);
        w.bool(3, self.required);
        w.finish()
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut out = Self::default();
        let mut r = Reader::new(bytes);
        while let Some((field, wire)) = r.field()? {
            match (field, wire) {
                (1, LEN) => out.name = r.string()?,
                (2, LEN) => out.kind = r.string()?,
                (3, VARINT) => out.required = r.bool()?,
                _ => r.skip(wire)?,
            }
        }
        Ok(out)
    }
}

/// `Collection`: a schema the server serves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Collection {
    pub name: String,
    pub fields: Vec<Field>,
}

impl Message for Collection {
    fn encode(&self) -> Vec<u8> {
        let mut w = Writer::new();
        w.string(1, &self.name);
        for field in &self.fields {
            w.message(2, &field.encode());
        }
        w.finish()
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut out = Self::default();
        let mut r = Reader::new(bytes);
        while let Some((field, wire)) = r.field()? {
            match (field, wire) {
                (1, LEN) => out.name = r.string()?,
                (2, LEN) => out.fields.push(Field::decode(r.bytes()?)?),
                _ => r.skip(wire)?,
            }
        }
        Ok(out)
    }
}

/// `CollectionList`: every collection the server serves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CollectionList {
    pub collections: Vec<Collection>,
}

impl Message for CollectionList {
    fn encode(&self) -> Vec<u8> {
        let mut w = Writer::new();
        for collection in &self.collections {
            w.message(1, &collection.encode());
        }
        w.finish()
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut out = Self::default();
        let mut r = Reader::new(bytes);
        while let Some((field, wire)) = r.field()? {
            match (field, wire) {
                (1, LEN) => out.collections.push(Collection::decode(r.bytes()?)?),
                _ => r.skip(wire)?,
            }
        }
        Ok(out)
    }
}

/// `Log`: one request the server handled.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Log {
    /// When it happened, in Unix milliseconds.
    pub at_ms: u64,
    pub level: String,
    pub method: String,
    pub path: String,
    pub status: u32,
    pub duration_ms: u32,
    pub message: String,
}

impl Message for Log {
    fn encode(&self) -> Vec<u8> {
        let mut w = Writer::new();
        w.uint(1, self.at_ms);
        w.string(2, &self.level);
        w.string(3, &self.method);
        w.string(4, &self.path);
        w.uint(5, u64::from(self.status));
        w.uint(6, u64::from(self.duration_ms));
        w.string(7, &self.message);
        w.finish()
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut out = Self::default();
        let mut r = Reader::new(bytes);
        while let Some((field, wire)) = r.field()? {
            match (field, wire) {
                (1, VARINT) => out.at_ms = r.uint()?,
                (2, LEN) => out.level = r.string()?,
                (3, LEN) => out.method = r.string()?,
                (4, LEN) => out.path = r.string()?,
                (5, VARINT) => out.status = r.uint()? as u32,
                (6, VARINT) => out.duration_ms = r.uint()? as u32,
                (7, LEN) => out.message = r.string()?,
                _ => r.skip(wire)?,
            }
        }
        Ok(out)
    }
}

/// `LogList`: the recent log lines, newest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LogList {
    pub logs: Vec<Log>,
}

impl Message for LogList {
    fn encode(&self) -> Vec<u8> {
        let mut w = Writer::new();
        for log in &self.logs {
            w.message(1, &log.encode());
        }
        w.finish()
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut out = Self::default();
        let mut r = Reader::new(bytes);
        while let Some((field, wire)) = r.field()? {
            match (field, wire) {
                (1, LEN) => out.logs.push(Log::decode(r.bytes()?)?),
                _ => r.skip(wire)?,
            }
        }
        Ok(out)
    }
}

/// `Empty`: the requests that carry nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Empty;

impl Message for Empty {
    fn encode(&self) -> Vec<u8> {
        Vec::new()
    }

    fn decode(_bytes: &[u8]) -> Result<Self, String> {
        Ok(Self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints_follow_the_spec() {
        let mut w = Writer::new();
        w.varint(300);
        assert_eq!(w.finish(), vec![0xac, 0x02]);
        assert_eq!(Reader::new(&[0xac, 0x02]).varint().unwrap(), 300);
    }

    #[test]
    fn health_round_trips() {
        let health = Health {
            version: "0.30.0".into(),
            has_superuser: true,
            message: "OK".into(),
        };
        assert_eq!(Health::decode(&health.encode()).unwrap(), health);
    }

    #[test]
    fn fields_this_build_does_not_know_are_skipped() {
        let mut w = Writer::new();
        w.string(1, "0.30.0");
        w.uint(99, 7);
        w.string(98, "a newer server");
        w.bool(2, true);
        let health = Health::decode(&w.finish()).unwrap();
        assert_eq!(health.version, "0.30.0");
        assert!(health.has_superuser);
    }

    #[test]
    fn a_truncated_message_is_an_error_not_a_panic() {
        assert!(Health::decode(&[0x0a, 0x05, b'a']).is_err());
        assert!(Reader::new(&[0x80]).varint().is_err());
    }

    #[test]
    fn nested_collections_round_trip_in_order() {
        let list = CollectionList {
            collections: vec![
                Collection {
                    name: "posts".into(),
                    fields: vec![
                        Field { name: "title".into(), kind: "text".into(), required: true },
                        Field { name: "published".into(), kind: "bool".into(), required: false },
                    ],
                },
                Collection { name: "profiles".into(), fields: Vec::new() },
            ],
        };
        assert_eq!(CollectionList::decode(&list.encode()).unwrap(), list);
    }

    #[test]
    fn logs_keep_their_numbers() {
        let list = LogList {
            logs: vec![Log {
                at_ms: 1_700_000_000_000,
                level: "warn".into(),
                method: "GET".into(),
                path: "/api/posts".into(),
                status: 429,
                duration_ms: 12,
                message: "slow down".into(),
            }],
        };
        assert_eq!(LogList::decode(&list.encode()).unwrap(), list);
    }
}
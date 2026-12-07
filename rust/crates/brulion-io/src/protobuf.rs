//! The protocol buffers wire format (<https://protobuf.dev/programming-guides/encoding/>), read
//! without a schema: a message as its fields in order. For Apple Notes' note data. Bounded and
//! checked: malformed input gives `None` (`protobuf.cpp`, `protobuf_p.h`).

/// One field of a message.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProtoField<'a> {
    pub number: i32,
    /// 0 varint, 1 fixed64, 2 length-delimited, 5 fixed32.
    pub wire: i32,
    /// Varint / fixed values.
    pub value: u64,
    /// Length-delimited contents (a view into the message).
    pub bytes: &'a [u8],
}

impl ProtoField<'_> {
    pub fn as_int(&self) -> i64 {
        self.value as i64
    }

    pub fn as_float(&self) -> f32 {
        f32::from_bits(self.value as u32)
    }

    pub fn as_string(&self) -> String {
        brulion_qt::from_utf8(self.bytes)
    }
}

/// A varint at `at`: (its value, the bytes it takes), `None` when it runs past the end or takes
/// more than 10 bytes.
fn read_varint(d: &[u8], at: usize) -> Option<(u64, usize)> {
    let mut v: u64 = 0;
    for i in 0..10 {
        let b = *d.get(at + i)?;
        v |= u64::from(b & 0x7F) << (7 * i);
        if b & 0x80 == 0 {
            return Some((v, i + 1));
        }
    }
    None
}

/// The default of `maxFields`.
pub const MAX_PROTO_FIELDS: usize = 1_000_000;

/// The fields of `message` in order; `None` when it is malformed (a truncated varint or length, a
/// group, an unknown wire type) or has more than `max_fields` fields.
pub fn proto_fields(message: &[u8], max_fields: usize) -> Option<Vec<ProtoField<'_>>> {
    let mut out: Vec<ProtoField> = Vec::new();
    let mut pos = 0usize;
    while pos < message.len() {
        let (key, n) = read_varint(message, pos)?;
        if key == 0 || key > (1u64 << 32) {
            return None;
        }
        pos += n;
        let mut f = ProtoField {
            number: (key >> 3) as i32,
            wire: (key & 7) as i32,
            ..ProtoField::default()
        };
        match f.wire {
            0 => {
                let (value, n) = read_varint(message, pos)?;
                f.value = value;
                pos += n;
            }
            1 | 5 => {
                let size = if f.wire == 1 { 8 } else { 4 };
                if pos + size > message.len() {
                    return None;
                }
                // Little-endian.
                f.value = message[pos..pos + size]
                    .iter()
                    .rev()
                    .fold(0u64, |v, &b| (v << 8) | u64::from(b));
                pos += size;
            }
            2 => {
                let (length, n) = read_varint(message, pos)?;
                if length > (message.len() - pos - n) as u64 {
                    return None;
                }
                pos += n;
                f.bytes = &message[pos..pos + length as usize];
                pos += length as usize;
            }
            // Groups (3, 4) and unknown wire types.
            _ => return None,
        }
        out.push(f);
        if out.len() > max_fields {
            return None;
        }
    }
    Some(out)
}

/// A message's fields by number (empty when malformed).
#[derive(Debug, Clone, Default)]
pub struct ProtoMessage<'a> {
    fields: Vec<ProtoField<'a>>,
    valid: bool,
}

impl<'a> ProtoMessage<'a> {
    pub fn new(message: &'a [u8]) -> ProtoMessage<'a> {
        match proto_fields(message, MAX_PROTO_FIELDS) {
            Some(fields) => ProtoMessage {
                fields,
                valid: true,
            },
            None => ProtoMessage::default(),
        }
    }

    pub fn valid(&self) -> bool {
        self.valid
    }

    pub fn fields(&self) -> &[ProtoField<'a>] {
        &self.fields
    }

    /// The last field with `number` (protobuf: the last one wins), `None` when absent.
    pub fn field(&self, number: i32) -> Option<&ProtoField<'a>> {
        self.fields.iter().rev().find(|f| f.number == number)
    }

    /// The fields with `number` in order.
    pub fn repeated(&self, number: i32) -> Vec<ProtoField<'a>> {
        self.fields
            .iter()
            .filter(|f| f.number == number)
            .copied()
            .collect()
    }

    pub fn integer(&self, number: i32, fallback: i64) -> i64 {
        match self.field(number) {
            Some(f) if f.wire != 2 => f.as_int(),
            _ => fallback,
        }
    }

    pub fn string(&self, number: i32) -> String {
        match self.field(number) {
            Some(f) if f.wire == 2 => f.as_string(),
            _ => String::new(),
        }
    }

    pub fn bytes(&self, number: i32) -> &'a [u8] {
        match self.field(number) {
            Some(f) if f.wire == 2 => f.bytes,
            _ => &[],
        }
    }

    pub fn message(&self, number: i32) -> ProtoMessage<'a> {
        match self.field(number) {
            Some(f) if f.wire == 2 => ProtoMessage::new(f.bytes),
            _ => ProtoMessage::default(),
        }
    }

    /// The first field with `number` as a message (a repeated field's first element).
    pub fn first(&self, number: i32) -> ProtoMessage<'a> {
        self.fields
            .iter()
            .find(|f| f.number == number && f.wire == 2)
            .map_or_else(ProtoMessage::default, |f| ProtoMessage::new(f.bytes))
    }

    pub fn has(&self, number: i32) -> bool {
        self.field(number).is_some()
    }
}

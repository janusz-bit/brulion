//! `QVariant` in a `QDataStream` of version Qt 4.0 (what `@Variant(…)` holds): big endian, no
//! "is null" byte (that came with 4.2), strings as UTF-16.
//!
//! Types handled: `QVariant()` (0), bool (1), int (2), uint (3), qlonglong (4), qulonglong (5),
//! double (6), `QVariantMap` (8), `QVariantList` (9), `QString` (10), `QStringList` (11),
//! `QByteArray` (12). Any other type, a short or a malformed stream: `None` (the caller keeps the
//! text as [`Value::Raw`]).

use crate::value::Value;

/// Qt's type ids (`QMetaType`).
mod ty {
    pub const INVALID: u32 = 0;
    pub const BOOL: u32 = 1;
    pub const INT: u32 = 2;
    pub const UINT: u32 = 3;
    pub const LONG_LONG: u32 = 4;
    pub const U_LONG_LONG: u32 = 5;
    pub const DOUBLE: u32 = 6;
    pub const MAP: u32 = 8;
    pub const LIST: u32 = 9;
    pub const STRING: u32 = 10;
    pub const STRING_LIST: u32 = 11;
    pub const BYTE_ARRAY: u32 = 12;
}

/// Nested lists and maps deeper than this are refused (a malformed stream must not overflow the
/// stack).
const MAX_DEPTH: usize = 64;

/// The stream `QDataStream(&a, WriteOnly)` with `setVersion(Qt_4_0)` writes for `s << value`.
pub fn write_variant(value: &Value, out: &mut Vec<u8>) {
    match value {
        Value::Invalid => out.extend_from_slice(&ty::INVALID.to_be_bytes()),
        Value::Bool(b) => {
            out.extend_from_slice(&ty::BOOL.to_be_bytes());
            out.push(u8::from(*b));
        }
        Value::Int(n) => {
            out.extend_from_slice(&ty::INT.to_be_bytes());
            out.extend_from_slice(&n.to_be_bytes());
        }
        Value::UInt(n) => {
            out.extend_from_slice(&ty::UINT.to_be_bytes());
            out.extend_from_slice(&n.to_be_bytes());
        }
        Value::LongLong(n) => {
            out.extend_from_slice(&ty::LONG_LONG.to_be_bytes());
            out.extend_from_slice(&n.to_be_bytes());
        }
        Value::ULongLong(n) => {
            out.extend_from_slice(&ty::U_LONG_LONG.to_be_bytes());
            out.extend_from_slice(&n.to_be_bytes());
        }
        Value::Double(d) => {
            out.extend_from_slice(&ty::DOUBLE.to_be_bytes());
            out.extend_from_slice(&d.to_bits().to_be_bytes());
        }
        Value::NullString => {
            out.extend_from_slice(&ty::STRING.to_be_bytes());
            out.extend_from_slice(&u32::MAX.to_be_bytes());
        }
        Value::String(s) | Value::Raw(s) => {
            out.extend_from_slice(&ty::STRING.to_be_bytes());
            write_string(s, out);
        }
        Value::ByteArray(b) => {
            out.extend_from_slice(&ty::BYTE_ARRAY.to_be_bytes());
            write_count(b.len(), out);
            out.extend_from_slice(b);
        }
        Value::StringList(l) => {
            out.extend_from_slice(&ty::STRING_LIST.to_be_bytes());
            write_count(l.len(), out);
            for s in l {
                write_string(s, out);
            }
        }
        Value::List(l) => {
            out.extend_from_slice(&ty::LIST.to_be_bytes());
            write_count(l.len(), out);
            for v in l {
                write_variant(v, out);
            }
        }
        Value::Map(m) => {
            out.extend_from_slice(&ty::MAP.to_be_bytes());
            write_count(m.len(), out);
            for (k, v) in m {
                write_string(k, out);
                write_variant(v, out);
            }
        }
    }
}

fn write_count(n: usize, out: &mut Vec<u8>) {
    out.extend_from_slice(&u32::try_from(n).unwrap_or(u32::MAX).to_be_bytes());
}

/// A `QString`: the byte length of its UTF-16, then the units.
fn write_string(s: &str, out: &mut Vec<u8>) {
    let units: Vec<u16> = s.encode_utf16().collect();
    write_count(units.len() * 2, out);
    for u in units {
        out.extend_from_slice(&u.to_be_bytes());
    }
}

/// The value a stream holds (what follows it is ignored, as Qt ignores it).
pub fn read_variant(data: &[u8]) -> Option<Value> {
    let mut r = Reader { data, pos: 0 };
    r.variant(0)
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let end = self.pos.checked_add(n)?;
        let bytes = self.data.get(self.pos..end)?;
        self.pos = end;
        Some(bytes)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    fn u32(&mut self) -> Option<u32> {
        let b = self.take(4)?;
        Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64(&mut self) -> Option<u64> {
        let b = self.take(8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Some(u64::from_be_bytes(a))
    }

    /// A count that cannot be more than the bytes left (every item takes at least one).
    fn count(&mut self) -> Option<usize> {
        let n = usize::try_from(self.u32()?).ok()?;
        (n <= self.data.len() - self.pos).then_some(n)
    }

    /// A `QString`: `None` for a broken one, `Some(None)` for a null one.
    fn string(&mut self) -> Option<Option<String>> {
        let len = self.u32()?;
        if len == u32::MAX {
            return Some(None);
        }
        let len = usize::try_from(len).ok()?;
        if len % 2 != 0 {
            return None;
        }
        let bytes = self.take(len)?;
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        Some(Some(String::from_utf16_lossy(&units)))
    }

    fn variant(&mut self, depth: usize) -> Option<Value> {
        if depth > MAX_DEPTH {
            return None;
        }
        Some(match self.u32()? {
            ty::INVALID => Value::Invalid,
            ty::BOOL => Value::Bool(self.u8()? != 0),
            ty::INT => Value::Int(i32::from_be_bytes(self.u32()?.to_be_bytes())),
            ty::UINT => Value::UInt(self.u32()?),
            ty::LONG_LONG => Value::LongLong(i64::from_be_bytes(self.u64()?.to_be_bytes())),
            ty::U_LONG_LONG => Value::ULongLong(self.u64()?),
            ty::DOUBLE => Value::Double(f64::from_bits(self.u64()?)),
            ty::STRING => match self.string()? {
                Some(s) => Value::String(s),
                None => Value::NullString,
            },
            ty::BYTE_ARRAY => {
                let len = self.u32()?;
                if len == u32::MAX {
                    Value::ByteArray(Vec::new())
                } else {
                    Value::ByteArray(self.take(usize::try_from(len).ok()?)?.to_vec())
                }
            }
            ty::STRING_LIST => {
                let n = self.count()?;
                let mut list = Vec::new();
                for _ in 0..n {
                    list.push(self.string()?.unwrap_or_default());
                }
                Value::StringList(list)
            }
            ty::LIST => {
                let n = self.count()?;
                let mut list = Vec::new();
                for _ in 0..n {
                    list.push(self.variant(depth + 1)?);
                }
                Value::List(list)
            }
            ty::MAP => {
                let n = self.count()?;
                let mut pairs = Vec::new();
                for _ in 0..n {
                    let key = self.string()?.unwrap_or_default();
                    pairs.push((key, self.variant(depth + 1)?));
                }
                // A `QMap` holds a key once; a stream cannot say otherwise, but a hand-made one can.
                Value::map(pairs)
            }
            _ => return None,
        })
    }
}

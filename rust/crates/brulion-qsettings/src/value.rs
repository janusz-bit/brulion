//! The values a settings file holds: the part of `QVariant` that `QSettings` writes as text.

use brulion_util::strings::utf16_cmp;

/// A value of a settings file (`QVariant`).
///
/// What is read is only [`Value::String`] (numbers and booleans come back as the text that was
/// written: Qt reads `5` as the string "5" and the caller converts, [`Value::to_int`]),
/// [`Value::StringList`] and [`Value::List`] (a comma separated value), [`Value::ByteArray`],
/// [`Value::Invalid`], and what an `@Variant(…)` holds (typed: [`Value::Int`], [`Value::Map`] …).
/// What is written can be any of them.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Value {
    /// `QVariant()`; written `@Invalid()`.
    #[default]
    Invalid,
    /// A null `QString` (inside an `@Variant(…)`'s stream; as text it is empty).
    NullString,
    String(String),
    Bool(bool),
    Int(i32),
    UInt(u32),
    LongLong(i64),
    ULongLong(u64),
    Double(f64),
    /// `QByteArray`; written `@ByteArray(…)`.
    ByteArray(Vec<u8>),
    /// `QStringList`: a comma separated value (an empty one `@Invalid()`, a single one the plain
    /// string, which reads back as a [`Value::String`]).
    StringList(Vec<String>),
    /// `QVariantList`: written as a list when it does not hold exactly one value (the strings of
    /// its values; `@`-prefixed ones as variants), else as an `@Variant(…)`.
    List(Vec<Value>),
    /// `QVariantMap`: only inside an `@Variant(…)`; the pairs in `QMap`'s order (see
    /// [`Value::map`]).
    Map(Vec<(String, Value)>),
    /// The text of a value this crate does not decode (`@Rect(…)`, `@Size(…)`, `@Point(…)`,
    /// `@DateTime(…)`, an `@Variant(…)` of another type or a broken one), kept as it is read
    /// (after unescaping) and written as it is: what `variantToString` gave.
    Raw(String),
}

impl Value {
    /// A `QVariantMap`: the pairs in `QMap`'s order (keys by UTF-16 code units; of a key given
    /// twice the last wins).
    pub fn map<I, K>(pairs: I) -> Value
    where
        I: IntoIterator<Item = (K, Value)>,
        K: Into<String>,
    {
        let mut out: Vec<(String, Value)> = Vec::new();
        for (k, v) in pairs {
            let k = k.into();
            match out.iter_mut().find(|(x, _)| *x == k) {
                Some(slot) => slot.1 = v,
                None => out.push((k, v)),
            }
        }
        out.sort_by(|a, b| utf16_cmp(&a.0, &b.0));
        Value::Map(out)
    }

    /// `QVariant::toString()`: a string as it is, numbers and booleans as Qt writes them,
    /// a byte array as UTF-8, a list of one string that string; "" for the rest.
    pub fn to_qstring(&self) -> String {
        match self {
            Value::String(s) => s.clone(),
            Value::Bool(b) => b.to_string(),
            Value::Int(n) => n.to_string(),
            Value::UInt(n) => n.to_string(),
            Value::LongLong(n) => n.to_string(),
            Value::ULongLong(n) => n.to_string(),
            Value::Double(d) => double_text(*d),
            Value::ByteArray(b) => brulion_qt::from_utf8(b),
            Value::StringList(l) if l.len() == 1 => l[0].clone(),
            Value::List(l) if l.len() == 1 => match &l[0] {
                Value::String(s) => s.clone(),
                _ => String::new(),
            },
            _ => String::new(),
        }
    }

    /// `QVariant::toBool()`: a string is false when it is empty, "0" or "false" (any case);
    /// numbers when 0.
    pub fn to_bool(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            Value::String(s) => !(s.is_empty() || s == "0" || s.eq_ignore_ascii_case("false")),
            Value::ByteArray(b) => !(b.is_empty() || b == b"0" || b.eq_ignore_ascii_case(b"false")),
            Value::Int(n) => *n != 0,
            Value::UInt(n) => *n != 0,
            Value::LongLong(n) => *n != 0,
            Value::ULongLong(n) => *n != 0,
            Value::Double(d) => *d != 0.0,
            _ => false,
        }
    }

    /// `QVariant::toInt(&ok)`: `None` when `ok` would be false.
    pub fn to_int(&self) -> Option<i32> {
        match self {
            Value::String(s) => brulion_qt::string_to_i32(s),
            Value::Bool(b) => Some(i32::from(*b)),
            Value::Int(n) => Some(*n),
            Value::UInt(n) => i32::try_from(*n).ok(),
            Value::LongLong(n) => i32::try_from(*n).ok(),
            Value::ULongLong(n) => i32::try_from(*n).ok(),
            Value::Double(d) => whole_in_range(*d).and_then(|n| i32::try_from(n).ok()),
            Value::ByteArray(b) => brulion_qt::bytes_to_i32(b),
            _ => None,
        }
    }

    /// `QVariant::toLongLong(&ok)`.
    pub fn to_i64(&self) -> Option<i64> {
        match self {
            Value::String(s) => brulion_qt::string_to_i64(s),
            Value::Bool(b) => Some(i64::from(*b)),
            Value::Int(n) => Some(i64::from(*n)),
            Value::UInt(n) => Some(i64::from(*n)),
            Value::LongLong(n) => Some(*n),
            Value::ULongLong(n) => i64::try_from(*n).ok(),
            Value::Double(d) => whole_in_range(*d),
            Value::ByteArray(b) => brulion_qt::bytes_to_i64(b),
            _ => None,
        }
    }

    /// `QVariant::toDouble(&ok)` / `toReal(&ok)`.
    pub fn to_double(&self) -> Option<f64> {
        match self {
            Value::String(s) => brulion_qt::to_double(s),
            Value::Bool(b) => Some(f64::from(u8::from(*b))),
            Value::Int(n) => Some(f64::from(*n)),
            Value::UInt(n) => Some(f64::from(*n)),
            Value::LongLong(n) => Some(*n as f64),
            Value::ULongLong(n) => Some(*n as f64),
            Value::Double(d) => Some(*d),
            Value::ByteArray(b) => brulion_qt::to_double(&brulion_qt::from_latin1(b)),
            _ => None,
        }
    }

    /// `QVariant::toStringList()`: a list's strings, a lone string as a list of one (also the
    /// empty one: callers that want none test for it, as Brulion's `storedList` does).
    pub fn to_string_list(&self) -> Vec<String> {
        match self {
            Value::StringList(l) => l.clone(),
            Value::List(l) => l.iter().map(Value::to_qstring).collect(),
            Value::String(s) => vec![s.clone()],
            _ => Vec::new(),
        }
    }

    /// `QVariant::toList()`: a list's values, a string list's strings; empty for the rest (a
    /// lone string too: Qt's own comment in `writeIniFile` says so).
    pub fn to_list(&self) -> Vec<Value> {
        match self {
            Value::List(l) => l.clone(),
            Value::StringList(l) => l.iter().cloned().map(Value::String).collect(),
            _ => Vec::new(),
        }
    }

    /// `QVariant::toMap()`: the pairs of a map; empty for any other value.
    pub fn to_map(&self) -> Vec<(String, Value)> {
        match self {
            Value::Map(m) => m.clone(),
            _ => Vec::new(),
        }
    }

    /// `QVariant::isValid()`.
    pub fn is_valid(&self) -> bool {
        !matches!(self, Value::Invalid)
    }
}

/// A double that holds a whole number in `i64`'s range, as that number.
fn whole_in_range(d: f64) -> Option<i64> {
    let limit = -(i64::MIN as f64);
    if d.is_finite() && d.fract() == 0.0 && d >= -limit && d < limit {
        Some(d as i64)
    } else {
        None
    }
}

/// `QString::number(d, 'g', QLocale::FloatingPointShortest)` (what `QVariant(double).toString()`
/// gives): "-0" for a negative zero, "nan", "inf", "-inf".
pub fn double_text(d: f64) -> String {
    if d == 0.0 && d.is_sign_negative() {
        return "-0".to_owned();
    }
    brulion_qtjson::format_double(d)
}

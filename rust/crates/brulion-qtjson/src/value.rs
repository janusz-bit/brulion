//! The values of a document (`QJsonValue`, `QJsonObject`, `QJsonArray`).

use std::cmp::Ordering;

/// A string as Qt holds it: its text, and its UTF-16 when the text cannot say it (a lone
/// surrogate from a `\uD800` escape, which a Rust `String` cannot hold).
#[derive(Clone, Debug, Default)]
pub struct JsonString {
    text: String,
    /// The exact UTF-16, only when it holds a lone surrogate (`text` then has U+FFFD there).
    utf16: Option<Box<[u16]>>,
    /// Qt stored it as UTF-16 (it was read with escapes): the order of two such keys is UTF-16's.
    escaped: bool,
    /// Read without escapes and starting with U+FEFF: Qt keeps the UTF-8 with its byte order
    /// mark (keys sort and compare with it) but `QString::fromUtf8()` drops a leading one, so the
    /// text read or written lacks it.
    hidden_bom: bool,
}

impl JsonString {
    /// A string of `text`.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            utf16: None,
            escaped: false,
            hidden_bom: false,
        }
    }

    /// A string of UTF-16 code units, lone surrogates kept for writing (Qt's `QString`).
    pub fn from_utf16(units: &[u16]) -> Self {
        match String::from_utf16(units) {
            Ok(text) => Self {
                text,
                utf16: None,
                escaped: true,
                hidden_bom: false,
            },
            Err(_) => Self {
                text: String::from_utf16_lossy(units),
                utf16: Some(units.into()),
                escaped: true,
                hidden_bom: false,
            },
        }
    }

    /// The text (a lone surrogate as U+FFFD, as a facade converting the `QString` would give).
    pub fn as_str(&self) -> &str {
        if self.hidden_bom {
            &self.text['\u{feff}'.len_utf8()..]
        } else {
            &self.text
        }
    }

    /// The text as Qt stores it (keys are looked up and sorted by it).
    fn stored(&self) -> &str {
        &self.text
    }

    /// The exact UTF-16 when the text holds a lone surrogate.
    pub fn lone_surrogates(&self) -> Option<&[u16]> {
        self.utf16.as_deref()
    }

    /// A string read without escapes: UTF-8 in Qt's storage.
    pub(crate) fn unescaped(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            utf16: None,
            escaped: false,
            hidden_bom: text.starts_with('\u{feff}'),
        }
    }

    fn utf16_units(&self) -> Vec<u16> {
        match &self.utf16 {
            Some(units) => units.to_vec(),
            None => self.text.encode_utf16().collect(),
        }
    }

    /// Qt's order of two keys read from a document: UTF-16 code units when both were stored as
    /// UTF-16, code points (UTF-8's byte order) otherwise.
    pub(crate) fn parsed_key_order(&self, other: &Self) -> Ordering {
        if self.escaped && other.escaped {
            self.utf16_units().cmp(&other.utf16_units())
        } else {
            self.text.as_bytes().cmp(other.text.as_bytes())
        }
    }

    /// `QString`'s order (UTF-16 code units): keys inserted by a program.
    pub(crate) fn utf16_order(&self, other: &Self) -> Ordering {
        match (&self.utf16, &other.utf16) {
            // (Without copying the units: objects of thousands of keys compare them often.)
            (None, None) => self.text.encode_utf16().cmp(other.text.encode_utf16()),
            _ => self.utf16_units().cmp(&other.utf16_units()),
        }
    }
}

impl PartialEq for JsonString {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str() && self.utf16 == other.utf16
    }
}

impl Eq for JsonString {}

impl From<&str> for JsonString {
    fn from(text: &str) -> Self {
        Self::new(text)
    }
}

impl From<String> for JsonString {
    fn from(text: String) -> Self {
        Self::new(text)
    }
}

/// A JSON value (`QJsonValue`). Numbers are Qt's two kinds: a whole number that fits 64 bits is
/// an [`Value::Integer`], any other a [`Value::Double`].
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Value {
    Null,
    Bool(bool),
    Integer(i64),
    Double(f64),
    String(JsonString),
    Array(Vec<Value>),
    Object(Object),
    /// What a missing key gives (`QJsonValue::Undefined`); written as `null`.
    #[default]
    Undefined,
}

/// The undefined value a missing key or index gives.
static UNDEFINED: Value = Value::Undefined;

impl Value {
    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    pub fn is_undefined(&self) -> bool {
        matches!(self, Value::Undefined)
    }

    pub fn is_bool(&self) -> bool {
        matches!(self, Value::Bool(_))
    }

    pub fn is_double(&self) -> bool {
        matches!(self, Value::Integer(_) | Value::Double(_))
    }

    pub fn is_string(&self) -> bool {
        matches!(self, Value::String(_))
    }

    pub fn is_array(&self) -> bool {
        matches!(self, Value::Array(_))
    }

    pub fn is_object(&self) -> bool {
        matches!(self, Value::Object(_))
    }

    /// `QJsonValue::toBool()`: true only for JSON `true`.
    pub fn to_bool(&self) -> bool {
        self.to_bool_or(false)
    }

    /// `QJsonValue::toBool(default)`.
    pub fn to_bool_or(&self, default: bool) -> bool {
        match self {
            Value::Bool(b) => *b,
            _ => default,
        }
    }

    /// `QJsonValue::toDouble()`: a number's value, else 0.
    pub fn to_double(&self) -> f64 {
        self.to_double_or(0.0)
    }

    /// `QJsonValue::toDouble(default)`.
    pub fn to_double_or(&self, default: f64) -> f64 {
        match self {
            Value::Integer(i) => *i as f64,
            Value::Double(d) => *d,
            _ => default,
        }
    }

    /// `QJsonValue::toInteger(default)`: an integer, or a double that is a whole number in
    /// range; else `default`.
    pub fn to_integer_or(&self, default: i64) -> i64 {
        match self {
            Value::Integer(i) => *i,
            Value::Double(d) => whole_i64(*d).unwrap_or(default),
            _ => default,
        }
    }

    /// `QJsonValue::toInteger()`.
    pub fn to_integer(&self) -> i64 {
        self.to_integer_or(0)
    }

    /// `QJsonValue::toInt(default)`: as [`Self::to_integer_or`], within `int`'s range.
    pub fn to_int_or(&self, default: i32) -> i32 {
        match self {
            Value::Integer(i) => i32::try_from(*i).unwrap_or(default),
            Value::Double(d) => whole_i64(*d)
                .and_then(|i| i32::try_from(i).ok())
                .unwrap_or(default),
            _ => default,
        }
    }

    /// `QJsonValue::toInt()`.
    pub fn to_int(&self) -> i32 {
        self.to_int_or(0)
    }

    /// The string's text, `None` for any other value.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// `QJsonValue::toString()`: the string's text, else "".
    pub fn to_qstring(&self) -> String {
        self.as_str().unwrap_or_default().to_owned()
    }

    pub fn as_array(&self) -> Option<&Vec<Value>> {
        match self {
            Value::Array(a) => Some(a),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&Object> {
        match self {
            Value::Object(o) => Some(o),
            _ => None,
        }
    }

    /// `value[key]` of an object (`QJsonValue::operator[]`): undefined when it is no object or
    /// has no such key.
    pub fn get(&self, key: &str) -> &Value {
        match self {
            Value::Object(o) => o.value(key),
            _ => &UNDEFINED,
        }
    }

    /// `value[i]` of an array: undefined when it is no array or `i` is out of range.
    pub fn at(&self, i: usize) -> &Value {
        match self {
            Value::Array(a) => a.get(i).unwrap_or(&UNDEFINED),
            _ => &UNDEFINED,
        }
    }
}

/// The 64-bit integer a double holds exactly (Qt's `convertDoubleTo<qint64>`).
pub(crate) fn whole_i64(d: f64) -> Option<i64> {
    const LIMIT: f64 = 9_223_372_036_854_775_808.0; // 2^63
    (d.fract() == 0.0 && (-LIMIT..LIMIT).contains(&d)).then_some(d as i64)
}

impl From<bool> for Value {
    fn from(b: bool) -> Self {
        Value::Bool(b)
    }
}

impl From<i64> for Value {
    fn from(i: i64) -> Self {
        Value::Integer(i)
    }
}

impl From<i32> for Value {
    fn from(i: i32) -> Self {
        Value::Integer(i64::from(i))
    }
}

/// `QJsonValue(double)`: stored as a double (written in the `'g'` shortest form).
impl From<f64> for Value {
    fn from(d: f64) -> Self {
        Value::Double(d)
    }
}

impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Value::String(JsonString::new(s))
    }
}

impl From<String> for Value {
    fn from(s: String) -> Self {
        Value::String(JsonString::new(s))
    }
}

impl From<Vec<Value>> for Value {
    fn from(a: Vec<Value>) -> Self {
        Value::Array(a)
    }
}

impl From<Object> for Value {
    fn from(o: Object) -> Self {
        Value::Object(o)
    }
}

/// An object (`QJsonObject`): its members in Qt's order — sorted by key, each key once.
///
/// A document read keeps Qt's parser's order (keys compared by code point, or by UTF-16 code
/// unit when both were written with escapes); [`Object::insert`] keeps `QJsonObject::insert`'s
/// (by UTF-16 code unit, `QString`'s order). The two differ only for keys mixing characters
/// above U+FFFF with ones in U+E000…U+FFFF.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Object {
    entries: Vec<(JsonString, Value)>,
}

impl Object {
    pub fn new() -> Self {
        Self::default()
    }

    /// Members as Qt's parser leaves them: stable-sorted, of equal keys the last kept.
    pub(crate) fn from_parsed(mut entries: Vec<(JsonString, Value)>) -> Self {
        entries.sort_by(|a, b| a.0.parsed_key_order(&b.0));
        let mut out: Vec<(JsonString, Value)> = Vec::with_capacity(entries.len());
        for entry in entries {
            match out.last_mut() {
                Some(last) if last.0.parsed_key_order(&entry.0) == Ordering::Equal => *last = entry,
                _ => out.push(entry),
            }
        }
        Self { entries: out }
    }

    /// The object [`Object::insert`] builds from `members` inserted one by one in this order.
    /// Members already in strictly increasing UTF-16 order (`QString`'s; a sorted map's, as
    /// `LocalStore` saves) are taken as they are after one comparison each, without a search:
    /// a store of thousands of keys is saved often. Any other order is inserted one by one.
    pub fn from_members(members: Vec<(JsonString, Value)>) -> Self {
        let in_order = members
            .windows(2)
            .all(|pair| pair[0].0.utf16_order(&pair[1].0) == Ordering::Less);
        if in_order {
            return Self { entries: members };
        }
        let mut out = Self::new();
        for (key, value) in members {
            out.insert(key, value);
        }
        out
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The value of `key`, `None` when there is none.
    pub fn get(&self, key: &str) -> Option<&Value> {
        // (Compared with the stored key, as Qt does: a key read with a leading byte order mark is
        // not found by its text without one.)
        self.entries
            .iter()
            .find(|(k, _)| k.stored() == key && k.lone_surrogates().is_none())
            .map(|(_, v)| v)
    }

    /// `QJsonObject::value(key)`: undefined when there is none.
    pub fn value(&self, key: &str) -> &Value {
        self.get(key).unwrap_or(&UNDEFINED)
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// Sets `key` to `value` (`QJsonObject::insert`), in `QString`'s order of keys.
    pub fn insert(&mut self, key: impl Into<JsonString>, value: impl Into<Value>) {
        let key: JsonString = key.into();
        let value = value.into();
        match self.entries.binary_search_by(|(k, _)| k.utf16_order(&key)) {
            Ok(at) => self.entries[at].1 = value,
            Err(at) => self.entries.insert(at, (key, value)),
        }
    }

    /// Removes `key`, giving its value back.
    pub fn remove(&mut self, key: &str) -> Option<Value> {
        let at = self.entries.iter().position(|(k, _)| k.stored() == key)?;
        Some(self.entries.remove(at).1)
    }

    /// The members in order.
    pub fn iter(&self) -> impl Iterator<Item = (&JsonString, &Value)> {
        self.entries.iter().map(|(k, v)| (k, v))
    }

    /// The members in order, as a slice (the writer walks them without recursion).
    pub(crate) fn entries(&self) -> &[(JsonString, Value)] {
        &self.entries
    }

    /// The keys in order.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(k, _)| k.as_str())
    }
}

impl Drop for Object {
    /// Without recursion: the containers inside are taken apart one by one, so that dropping the
    /// deepest document Qt reads fits any thread's stack (a 256 KiB worker's too).
    fn drop(&mut self) {
        let is_container = |v: &Value| matches!(v, Value::Array(_) | Value::Object(_));
        let mut pending: Vec<Value> = self
            .entries
            .drain(..)
            .map(|(_, v)| v)
            .filter(is_container)
            .collect();
        while let Some(v) = pending.pop() {
            match v {
                Value::Array(mut values) => pending.extend(values.drain(..).filter(is_container)),
                Value::Object(mut o) => {
                    pending.extend(o.entries.drain(..).map(|(_, v)| v).filter(is_container));
                }
                _ => {}
            }
        }
    }
}

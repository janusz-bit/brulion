//! Small helpers over `brulion-qtjson` for the shapes this module reads and writes
//! (`QJsonObject::value(k).toString()` and friends, object literals).

use brulion_qtjson::{JsonFormat, Object, Value, to_json};

/// `o.value(k).toString()`.
pub(crate) fn string(o: &Object, k: &str) -> String {
    o.value(k).to_qstring()
}

/// `o.value(k).toObject()`.
pub(crate) fn object(o: &Object, k: &str) -> Object {
    o.value(k).to_object()
}

/// `o.value(k).toArray()` borrowed.
pub(crate) fn array<'a>(o: &'a Object, k: &str) -> &'a [Value] {
    o.value(k).items()
}

/// An object literal.
pub(crate) fn obj<const N: usize>(items: [(&str, Value); N]) -> Object {
    let mut o = Object::new();
    for (k, v) in items {
        o.insert(k, v);
    }
    o
}

/// `QJsonArray::fromStringList`.
pub(crate) fn strings(list: &[String]) -> Value {
    Value::Array(list.iter().map(|s| Value::from(s.as_str())).collect())
}

/// `QJsonDocument(object).toJson(QJsonDocument::Compact)`.
pub(crate) fn compact(o: &Object) -> String {
    to_json(&Value::Object(o.clone()), JsonFormat::Compact)
}

/// `QJsonDocument(object).toJson(QJsonDocument::Indented)`.
pub(crate) fn indented(o: &Object) -> String {
    to_json(&Value::Object(o.clone()), JsonFormat::Indented)
}

/// `QJsonDocument::fromJson(bytes).object()`: an empty object for anything else.
pub(crate) fn parse_object(bytes: &[u8]) -> Object {
    match brulion_qtjson::parse(bytes) {
        Ok(Value::Object(o)) => o,
        _ => Object::new(),
    }
}

//! What the C++ does with `QJsonValue`, `QJsonObject` and `QJsonArray` beyond reading and writing
//! (`brulion-qtjson` holds those): a double made into a value as `QJsonValue(double)` makes it, and
//! the two equalities Qt has — `QJsonValue::operator==` between two values (an integer and a
//! double compare as numbers) and the one inside arrays and objects, which compares their
//! `QCborValue`s (an integer is never a double; doubles by their bits).

use brulion_qtjson::{Object, Value};

/// `QJsonValue(double)`: a whole number within ±2^53 (−0 too) is stored as an integer, as Qt 6
/// stores it (`doubleValueHelper`); any other as a double.
pub fn num(v: f64) -> Value {
    const LIMIT: f64 = 9_007_199_254_740_992.0; // 2^53
    if v.fract() == 0.0 && (-LIMIT - 1.0..=LIMIT).contains(&v) {
        Value::Integer(v as i64)
    } else {
        Value::Double(v)
    }
}

/// `QJsonValue::operator==`: an integer and a double compare as doubles; containers compare
/// their members as `QCborValue`s ([`cbor_eq`]).
pub fn value_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Integer(_) | Value::Double(_), Value::Integer(_) | Value::Double(_))
            if std::mem::discriminant(a) != std::mem::discriminant(b) =>
        {
            a.to_double() == b.to_double()
        }
        (Value::Double(x), Value::Double(y)) => x == y,
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Array(x), Value::Array(y)) => array_eq(x, y),
        (Value::Object(x), Value::Object(y)) => object_eq(x, y),
        _ => cbor_eq(a, b),
    }
}

/// `QJsonObject::operator==`: the same keys, each value equal as a `QCborValue`.
pub fn object_eq(a: &Object, b: &Object) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|((ka, va), (kb, vb))| ka == kb && cbor_eq(va, vb))
}

/// `QJsonArray::operator==`: the same length, each item equal as a `QCborValue`.
pub fn array_eq(a: &[Value], b: &[Value]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| cbor_eq(x, y))
}

/// `QJsonArray::contains`: an item `==` the value ([`value_eq`]).
pub fn array_contains(a: &[Value], v: &Value) -> bool {
    a.iter().any(|x| value_eq(x, v))
}

/// The equality of two members of a container (`QCborValue`'s): of the same kind, integers by
/// value, doubles by their bits, strings by their text, containers member by member.
pub fn cbor_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) | (Value::Undefined, Value::Undefined) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Integer(x), Value::Integer(y)) => x == y,
        (Value::Double(x), Value::Double(y)) => x.to_bits() == y.to_bits(),
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Array(x), Value::Array(y)) => array_eq(x, y),
        (Value::Object(x), Value::Object(y)) => object_eq(x, y),
        _ => false,
    }
}

/// `QJsonValue::toObject()`: the object, or an empty one.
pub fn to_object(v: &Value) -> Object {
    v.as_object().cloned().unwrap_or_default()
}

/// `QJsonValue::toArray()`: the array, or an empty one.
pub fn to_array(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

/// `QJsonValue::toArray()` borrowed: the array's items, or none.
pub fn items(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}

/// A JSON string value of `text`.
pub fn string(text: &str) -> Value {
    Value::from(text)
}

/// `v` (a string) or null when it is empty (the C++'s `nullOr`).
pub fn string_or_null(text: &str) -> Value {
    if text.is_empty() {
        Value::Null
    } else {
        Value::from(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_qt_stores_them() {
        assert_eq!(num(3.0), Value::Integer(3));
        assert_eq!(num(-0.0), Value::Integer(0));
        assert_eq!(num(2.5), Value::Double(2.5));
        assert_eq!(num(1e20), Value::Double(1e20));
        assert!(matches!(num(f64::NAN), Value::Double(_)));
    }

    #[test]
    fn equalities() {
        assert!(value_eq(&Value::Integer(1), &Value::Double(1.0)));
        assert!(!cbor_eq(&Value::Integer(1), &Value::Double(1.0)));
        assert!(!array_eq(&[Value::Integer(1)], &[Value::Double(1.0)]));
        assert!(!cbor_eq(&Value::Null, &Value::Undefined));
    }
}

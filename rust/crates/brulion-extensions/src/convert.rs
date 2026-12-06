//! Values crossing between the host and a script (`engine.cpp`'s `pushVariant` / `toVariant`):
//! whole numbers go back to the host as integers, a table that is a sequence is a list, any other
//! a map; nothing of it runs script code (no metamethods: raw reads only).

use mlua::{Lua, Table, Value};

use crate::host::{Variant, VariantMap};

/// Nesting of values crossing between the host and a script.
const MAX_DEPTH: usize = 64;

/// `luaL_typename`: the name Luau gives a value's type ("number" for both of mlua's kinds).
pub fn type_name(value: Option<&Value>) -> &'static str {
    match value {
        None => "no value",
        Some(Value::Integer(_) | Value::Number(_)) => "number",
        Some(v) => v.type_name(),
    }
}

/// A script number as the number a host sees: a whole number up to 2^53 is an integer.
pub fn number_to_variant(d: f64) -> Variant {
    if d.is_finite() && d == d.floor() && d.abs() <= 9_007_199_254_740_992.0 {
        Variant::Int(d as i64)
    } else {
        Variant::Double(d)
    }
}

/// A Luau number (mlua keeps two kinds).
pub fn as_number(value: &Value) -> Option<f64> {
    match value {
        Value::Integer(i) => Some(*i as f64),
        Value::Number(n) => Some(*n),
        _ => None,
    }
}

/// A Luau string as text (invalid UTF-8 is replaced, as `QString::fromUtf8` does).
pub fn lua_text(s: &mlua::LuaString) -> String {
    String::from_utf8_lossy(&s.as_bytes()).into_owned()
}

/// The host's value as a script value (what is no value, or nested too deep, is nil).
pub fn push_variant(lua: &Lua, value: &Variant, depth: usize) -> mlua::Result<Value> {
    if depth > MAX_DEPTH {
        return Ok(Value::Nil);
    }
    Ok(match value {
        Variant::Null => Value::Nil,
        Variant::Bool(b) => Value::Boolean(*b),
        Variant::Int(n) => Value::Number(*n as f64), // Luau has one number type
        Variant::Double(d) => Value::Number(*d),
        Variant::String(s) => Value::String(lua.create_string(s)?),
        Variant::StringList(items) => {
            let table = lua.create_table_with_capacity(items.len(), 0)?;
            for (i, item) in items.iter().enumerate() {
                table.raw_set(i + 1, lua.create_string(item)?)?;
            }
            Value::Table(table)
        }
        Variant::List(items) => {
            let table = lua.create_table_with_capacity(items.len(), 0)?;
            for (i, item) in items.iter().enumerate() {
                table.raw_set(i + 1, push_variant(lua, item, depth + 1)?)?;
            }
            Value::Table(table)
        }
        Variant::Map(map) => {
            let table = lua.create_table_with_capacity(0, map.len())?;
            for (key, item) in map {
                table.raw_set(lua.create_string(key)?, push_variant(lua, item, depth + 1)?)?;
            }
            Value::Table(table)
        }
        other => Value::String(lua.create_string(other.to_qstring())?),
    })
}

/// A map as a script table.
pub fn push_map(lua: &Lua, map: &VariantMap) -> mlua::Result<Value> {
    push_variant(lua, &Variant::Map(map.clone()), 0)
}

/// A script value as a host value. Never runs script code. `Err`: why it cannot cross.
pub fn to_variant(value: &Value, depth: usize) -> Result<Variant, String> {
    match value {
        Value::Nil => Ok(Variant::Null),
        Value::Boolean(b) => Ok(Variant::Bool(*b)),
        Value::Integer(_) | Value::Number(_) => {
            Ok(number_to_variant(as_number(value).unwrap_or(0.0)))
        }
        Value::String(s) => Ok(Variant::String(lua_text(s))),
        Value::Table(table) => table_to_variant(table, depth),
        other => Err(format!(
            "cannot pass a value of type {}",
            type_name(Some(other))
        )),
    }
}

fn table_to_variant(table: &Table, depth: usize) -> Result<Variant, String> {
    if depth > MAX_DEPTH {
        return Err("value nested too deeply (a cycle?)".into());
    }
    let len = table.raw_len();
    let mut pairs: Vec<(Value, Value)> = Vec::new();
    let mut sequence = true;
    for pair in table.pairs::<Value, Value>() {
        let (key, item) = pair.map_err(|e| e.to_string())?;
        match as_number(&key) {
            Some(k) => {
                if k != k.floor() || k < 1.0 || k > len as f64 {
                    sequence = false;
                }
            }
            None => sequence = false,
        }
        pairs.push((key, item));
    }
    if !pairs.is_empty() && sequence && pairs.len() == len {
        let mut list = Vec::with_capacity(len);
        for i in 1..=len {
            let item: Value = table.raw_get(i).map_err(|e| e.to_string())?;
            list.push(to_variant(&item, depth + 1)?);
        }
        return Ok(Variant::List(list));
    }
    let mut map = VariantMap::new();
    for (key, item) in pairs {
        let name = match &key {
            Value::String(s) => lua_text(s),
            Value::Integer(_) | Value::Number(_) => {
                number_to_variant(as_number(&key).unwrap_or(0.0)).to_qstring()
            }
            _ => return Err("table keys must be strings or numbers".into()),
        };
        map.insert(name, to_variant(&item, depth + 1)?);
    }
    Ok(Variant::Map(map))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::VariantExt;

    #[test]
    fn whole_numbers_become_integers() {
        assert_eq!(number_to_variant(3.0), Variant::Int(3));
        assert_eq!(number_to_variant(-7.0), Variant::Int(-7));
        assert_eq!(number_to_variant(2.5), Variant::Double(2.5));
        assert_eq!(number_to_variant(1e300), Variant::Double(1e300));
        assert_eq!(
            number_to_variant(f64::INFINITY),
            Variant::Double(f64::INFINITY)
        );
        assert_eq!(
            number_to_variant(9_007_199_254_740_992.0),
            Variant::Int(9_007_199_254_740_992)
        );
    }

    #[test]
    fn tables_cross_both_ways() {
        let lua = Lua::new();
        let value: Value = lua
            .load(r#"return { 1, "dwa", { x = 3, [2] = "b" }, ["ś"] = true }"#)
            .eval()
            .unwrap();
        // a mixed table is a map with the keys as texts
        let variant = to_variant(&value, 0).unwrap();
        let map = variant.to_map();
        assert_eq!(map.get("1"), Some(&Variant::Int(1)));
        assert_eq!(map.get("ś"), Some(&Variant::Bool(true)));
        let list: Value = lua.load(r#"return { "a", "b", "ć" }"#).eval().unwrap();
        assert_eq!(
            to_variant(&list, 0).unwrap(),
            Variant::List(vec!["a".into(), "b".into(), "ć".into()])
        );
        let empty: Value = lua.load("return {}").eval().unwrap();
        assert_eq!(
            to_variant(&empty, 0).unwrap(),
            Variant::Map(VariantMap::new())
        );
        let back =
            push_variant(&lua, &Variant::List(vec![Variant::Int(5), "x".into()]), 0).unwrap();
        let table = back.as_table().unwrap();
        assert_eq!(table.raw_len(), 2);
        let func: Value = lua.load("return function() end").eval().unwrap();
        assert!(to_variant(&func, 0).is_err());
    }
}

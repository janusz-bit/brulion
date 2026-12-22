//! `Object::from_members` takes members already in `QString`'s (UTF-16) order as they are,
//! without a search per key, and must build exactly the object `Object::insert` builds from them
//! one by one. `insert` itself searches by UTF-16 units — also in a document read, which keeps
//! the parser's order (code points; it differs for keys mixing U+E000…U+FFFF with characters
//! above U+FFFF) —, and every caller must keep writing the same bytes: the model below is that
//! `insert`.

use brulion_qtjson::{JsonFormat, JsonString, Object, Value, parse, to_json};
use proptest::prelude::*;

/// Characters around the places where code point order and UTF-16 order differ.
const POOL: &[char] = &[
    '\u{0}',
    '"',
    'Z',
    'a',
    'ż',
    '\u{d7ff}',
    '\u{e000}',
    '\u{ff01}',
    '\u{ff02}',
    '\u{fffd}',
    '\u{10000}',
    '😀',
    '\u{10ffff}',
];

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// The earlier `Object::insert`, `remove` and `get` over plain pairs.
#[derive(Debug, Default)]
struct Model(Vec<(String, Value)>);

impl Model {
    fn insert(&mut self, key: &str, value: Value) {
        match self.0.binary_search_by(|(k, _)| units(k).cmp(&units(key))) {
            Ok(at) => self.0[at].1 = value,
            Err(at) => self.0.insert(at, (key.to_owned(), value)),
        }
    }

    fn remove(&mut self, key: &str) -> Option<Value> {
        let at = self.0.iter().position(|(k, _)| k == key)?;
        Some(self.0.remove(at).1)
    }

    fn get(&self, key: &str) -> Option<&Value> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
}

/// A key as JSON text: literally (`escaped` false; U+0000 and `"` always escaped) or every
/// UTF-16 unit as `\uXXXX`.
fn json_key(key: &str, escaped: bool) -> String {
    let mut out = String::from("\"");
    for c in key.chars() {
        if escaped || c == '\u{0}' || c == '"' {
            let mut buf = [0u16; 2];
            for unit in c.encode_utf16(&mut buf) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        } else {
            out.push(c);
        }
    }
    out.push('"');
    out
}

fn key() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(POOL), 1..=3).prop_map(|cs| cs.into_iter().collect())
}

#[derive(Debug, Clone)]
enum Op {
    Insert(String, i64),
    Remove(String),
    Get(String),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => (key(), any::<i64>()).prop_map(|(k, v)| Op::Insert(k, v)),
        1 => key().prop_map(Op::Remove),
        1 => key().prop_map(Op::Get),
    ]
}

fn assert_same(object: &Object, model: &Model) {
    let got: Vec<(String, Value)> = object
        .iter()
        .map(|(k, v)| (k.as_str().to_owned(), v.clone()))
        .collect();
    assert_eq!(got, model.0);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn insert_remove_and_get_match_the_earlier_object(
        members in prop::collection::vec((key(), any::<bool>(), any::<i64>()), 0..8),
        ops in prop::collection::vec(op(), 0..24),
    ) {
        let text = format!(
            "{{{}}}",
            members
                .iter()
                .map(|(k, escaped, v)| format!("{}:{v}", json_key(k, *escaped)))
                .collect::<Vec<_>>()
                .join(",")
        );
        let Ok(Value::Object(mut object)) = parse(text.as_bytes()) else {
            panic!("{text} parses");
        };
        let mut model = Model(
            object
                .iter()
                .map(|(k, v)| (k.as_str().to_owned(), v.clone()))
                .collect(),
        );
        for op in ops {
            match op {
                Op::Insert(k, v) => {
                    object.insert(k.as_str(), v);
                    model.insert(&k, Value::Integer(v));
                }
                Op::Remove(k) => prop_assert_eq!(object.remove(&k), model.remove(&k)),
                Op::Get(k) => prop_assert_eq!(object.get(&k), model.get(&k)),
            }
            assert_same(&object, &model);
        }
        // The same bytes are written.
        let mut rebuilt = String::from("{");
        for (i, (k, v)) in model.0.iter().enumerate() {
            if i > 0 {
                rebuilt.push(',');
            }
            rebuilt.push_str(&to_json(&Value::String(k.as_str().into()), JsonFormat::Compact));
            rebuilt.push(':');
            rebuilt.push_str(&to_json(v, JsonFormat::Compact));
        }
        rebuilt.push('}');
        prop_assert_eq!(to_json(&Value::Object(object), JsonFormat::Compact), rebuilt);
    }

    /// Built by `insert` alone, an object is in strictly increasing UTF-16 order, each key once;
    /// `from_members` gives the same object from the same members in any order — sorted (taken
    /// as they are), shuffled, with keys twice.
    #[test]
    fn from_members_is_insert_one_by_one(
        keys in prop::collection::vec(key(), 0..40),
        sort_first in any::<bool>(),
    ) {
        let mut members: Vec<(String, i64)> =
            keys.iter().enumerate().map(|(i, k)| (k.clone(), i as i64)).collect();
        if sort_first {
            members.sort_by_key(|m| units(&m.0));
            members.dedup_by(|a, b| a.0 == b.0);
        }
        let mut inserted = Object::new();
        for (k, v) in &members {
            inserted.insert(k.as_str(), *v);
        }
        let got: Vec<Vec<u16>> = inserted.keys().map(units).collect();
        prop_assert!(got.windows(2).all(|w| w[0] < w[1]), "{:?}", inserted.keys().collect::<Vec<_>>());
        let built = Object::from_members(
            members
                .into_iter()
                .map(|(k, v)| (JsonString::from(k.as_str()), Value::Integer(v)))
                .collect(),
        );
        prop_assert_eq!(&built, &inserted);
        prop_assert_eq!(
            to_json(&Value::Object(built), JsonFormat::Compact),
            to_json(&Value::Object(inserted), JsonFormat::Compact)
        );
    }
}

/// The reviewer's case: a document read in code point order, the first key inserted again.
#[test]
fn a_key_read_in_code_point_order_is_replaced_not_added_twice() {
    let Ok(Value::Object(mut object)) =
        parse("{\"\u{ff01}\":1,\"\u{ff02}\":2,\"😀\":3}".as_bytes())
    else {
        panic!("parses");
    };
    assert_eq!(
        object.keys().collect::<Vec<_>>(),
        ["\u{ff01}", "\u{ff02}", "😀"]
    );
    object.insert("\u{ff01}", 9);
    assert_eq!(object.len(), 3);
    assert_eq!(object.value("\u{ff01}"), &Value::Integer(9));
    assert_eq!(
        to_json(&Value::Object(object), JsonFormat::Compact),
        "{\"\u{ff01}\":9,\"\u{ff02}\":2,\"😀\":3}"
    );
}

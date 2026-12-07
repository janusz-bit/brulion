//! PDF objects (ISO 32000-1 §7.3) as the reader holds them: cheap to clone (the strings, arrays
//! and dictionaries are shared), a stream is its dictionary (its data is read by the document).

use std::collections::BTreeMap;
use std::rc::Rc;

/// An indirect reference "num generation R".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Ref {
    pub num: i32,
    pub generation: i32,
}

/// A dictionary: its keys in byte order (`QMap<QByteArray, Object>`'s).
pub(crate) type Dict = BTreeMap<Vec<u8>, Object>;

/// A PDF object: null, a boolean, a number, a string, a name, an array, a dictionary or a
/// reference.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum Object {
    #[default]
    Null,
    Bool(bool),
    Number(f64),
    Str(Rc<[u8]>),
    Name(Rc<[u8]>),
    Array(Rc<Vec<Object>>),
    Dict(Rc<Dict>),
    Ref(Ref),
}

impl Object {
    pub fn dict(&self) -> Option<&Dict> {
        match self {
            Object::Dict(d) => Some(d),
            _ => None,
        }
    }

    pub fn array(&self) -> Option<&[Object]> {
        match self {
            Object::Array(a) => Some(a),
            _ => None,
        }
    }

    pub fn reference(&self) -> Option<Ref> {
        match self {
            Object::Ref(r) => Some(*r),
            _ => None,
        }
    }

    pub fn number(&self) -> Option<f64> {
        match self {
            Object::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub fn name(&self) -> Option<&[u8]> {
        match self {
            Object::Name(n) => Some(n),
            _ => None,
        }
    }

    pub fn string(&self) -> Option<&[u8]> {
        match self {
            Object::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Object::Null)
    }

    pub fn name_of(name: &str) -> Object {
        Object::Name(name.as_bytes().into())
    }

    pub fn array_of(items: Vec<Object>) -> Object {
        Object::Array(Rc::new(items))
    }

    pub fn dict_of(dict: Dict) -> Object {
        Object::Dict(Rc::new(dict))
    }
}

/// `d[key]`, null when there is none (or no dictionary).
pub(crate) fn get(d: Option<&Dict>, key: &str) -> Object {
    d.and_then(|d| d.get(key.as_bytes()))
        .cloned()
        .unwrap_or_default()
}

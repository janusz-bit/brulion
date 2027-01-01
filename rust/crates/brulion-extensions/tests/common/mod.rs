//! Helpers for pure-Rust `brulion-extensions` integration tests.
#![allow(dead_code)]

pub mod nb;

use brulion_extensions::{Status, Variant, VariantMap, vtext};

pub fn first_line(text: &str) -> &str {
    text.split('\n').next().unwrap_or("")
}

pub fn assert_status(r: &brulion_extensions::CallResult, status: Status) {
    assert_eq!(r.status, status, "{}", r.error);
}

pub fn json_text(v: &Variant) -> String {
    let mut out = String::new();
    write_json(v, &mut out);
    out
}

fn write_json(v: &Variant, out: &mut String) {
    match v {
        Variant::Null => out.push_str("null"),
        Variant::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Variant::Int(n) => out.push_str(&n.to_string()),
        Variant::Double(d) => out.push_str(&d.to_string()),
        Variant::String(s) => write_json_text(s, out),
        Variant::StringList(l) => {
            out.push('[');
            for (i, s) in l.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json_text(s, out);
            }
            out.push(']');
        }
        Variant::List(l) => {
            out.push('[');
            for (i, item) in l.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json(item, out);
            }
            out.push(']');
        }
        Variant::Date(_) | Variant::DateTime(_) => write_json_text(&v.to_qstring(), out),
        Variant::Map(m) => {
            out.push('{');
            for (i, (k, item)) in m.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json_text(k, out);
                out.push(':');
                write_json(item, out);
            }
            out.push('}');
        }
    }
}

fn write_json_text(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

pub fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

pub fn vlist<S: AsRef<str>>(items: impl IntoIterator<Item = S>) -> Variant {
    Variant::List(items.into_iter().map(|s| vtext(s.as_ref())).collect())
}

pub fn params<const N: usize>(pairs: [(&str, Variant); N]) -> VariantMap {
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

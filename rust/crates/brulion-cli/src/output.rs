//! What brulion-cli prints: the JSON envelope, text for people, unified diffs (`output.cpp`).

use brulion_qt::{left, number_g, simplified};
use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use brulion_sync::diff::{DIFF_BUDGET, diff_lines};
use brulion_text::split_lines;
use brulion_tr::tr;

use crate::registry::Command;
use crate::types::CommandResult;

/// The command's result as the JSON envelope: `{ok, command, vault, result, warnings}` or
/// `{ok: false, command, vault, error: {code, message, details}, warnings}`. `vault` is the
/// notebook's folder, "" when none was resolved.
pub fn envelope(vault_root: &str, command: Option<&Command>, result: &CommandResult) -> Object {
    let mut o = Object::new();
    o.insert("ok", result.error.is_none());
    o.insert("command", command.map(|c| c.def.id).unwrap_or(""));
    o.insert(
        "vault",
        if vault_root.is_empty() {
            Value::Null
        } else {
            Value::from(vault_root)
        },
    );
    if let Some(error) = &result.error {
        let mut e = Object::new();
        e.insert("code", error.code.as_str());
        e.insert("message", error.message.as_str());
        if !error.details.is_empty() {
            e.insert("details", error.details.clone());
        }
        o.insert("error", e);
    } else {
        o.insert("result", result.value.clone());
    }
    o.insert("warnings", Value::Array(result.warnings.clone()));
    o
}

/// A scalar as people read it.
fn scalar(v: &Value) -> String {
    match v {
        Value::Bool(b) => {
            if *b {
                tr!("brulion::cli", "yes")
            } else {
                tr!("brulion::cli", "no")
            }
        }
        Value::Integer(_) | Value::Double(_) => {
            // A whole number as one; the range check (an i64 holds [-2^63, 2^63)) keeps the
            // conversion defined. (Qt reads an integer through its double, so does this.)
            let d = v.to_double();
            let whole = (-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&d)
                && d == d.trunc();
            if whole {
                (d as i64).to_string()
            } else {
                number_g(d, 6)
            }
        }
        Value::String(s) => s.as_str().to_owned(),
        Value::Null | Value::Undefined => "—".to_owned(),
        Value::Array(_) | Value::Object(_) => to_json(v, JsonFormat::Compact),
    }
}

/// One line for a list item: the fields people look for first.
fn item_line(o: &Object) -> String {
    const ORDER: [&str; 16] = [
        "ref",
        "path",
        "date",
        "time",
        "at",
        "line",
        "kind",
        "status",
        "tag",
        "title",
        "text",
        "excerpt",
        "value",
        "error",
        "count",
        "trashPath",
    ];
    let has_ref = o.contains_key("ref");
    let mut parts: Vec<String> = Vec::new();
    for k in ORDER {
        let v = o.value(k);
        if v.is_undefined() || v.is_null() || v.as_str().is_some_and(str::is_empty) {
            continue;
        }
        if has_ref && (k == "path" || k == "line") {
            continue; // the ref names them
        }
        let mut s = simplified(&scalar(v));
        if s.encode_utf16().count() > 160 {
            s = format!("{}…", left(&s, 159));
        }
        parts.push(
            if matches!(k, "text" | "title" | "excerpt" | "path" | "ref") {
                s
            } else {
                format!("{k}: {s}")
            },
        );
    }
    if o.contains_key("task") {
        let status = o.value("task").get("status").to_qstring();
        parts.insert(0, format!("[{status}]"));
    }
    if parts.is_empty() {
        scalar(&Value::Object(o.clone()))
    } else {
        parts.join("  ")
    }
}

fn render(out: &mut String, key: &str, v: &Value, depth: usize) {
    let indent = "  ".repeat(depth);
    let label = if key.is_empty() {
        String::new()
    } else {
        format!("{key}:")
    };
    if let Value::Object(o) = v {
        if !label.is_empty() {
            out.push_str(&format!("{indent}{label}\n"));
        }
        for (k, value) in o.iter() {
            render(
                out,
                k.as_str(),
                value,
                if key.is_empty() { depth } else { depth + 1 },
            );
        }
        return;
    }
    if let Value::Array(a) = v {
        if !label.is_empty() {
            out.push_str(&format!(
                "{indent}{label}{}",
                if a.is_empty() { " —\n" } else { "\n" }
            ));
        }
        for item in a {
            let text = match item {
                Value::Object(o) => item_line(o),
                other => scalar(other),
            };
            out.push_str(&format!(
                "{indent}{}- {text}\n",
                if key.is_empty() { "" } else { "  " }
            ));
        }
        return;
    }
    // Multi-line strings (page content, diffs) as a block.
    let s = scalar(v);
    if s.contains('\n') {
        out.push_str(&format!("{indent}{label}\n{s}"));
        if !s.ends_with('\n') {
            out.push('\n');
        }
        return;
    }
    if label.is_empty() {
        out.push_str(&format!("{indent}{s}\n"));
    } else {
        out.push_str(&format!("{indent}{label} {s}\n"));
    }
}

/// The text of `--format text`.
pub fn render_text(result: &CommandResult) -> String {
    let mut out = String::new();
    if let Some(error) = &result.error {
        out.push_str(&tr!(
            "brulion::cli",
            "error: %1 (%2)",
            error.message,
            error.code
        ));
        out.push('\n');
        if !error.details.is_empty() {
            render(&mut out, "", &Value::Object(error.details.clone()), 1);
        }
    } else if !result.text.is_empty() {
        out.push_str(&result.text);
        if !out.ends_with('\n') {
            out.push('\n');
        }
    } else {
        render(&mut out, "", &result.value, 0);
    }
    for w in &result.warnings {
        let message = w.get("message").to_qstring();
        out.push_str(&tr!("brulion::cli", "warning: %1", message));
        out.push('\n');
    }
    out
}

/// `text` as a terminal may be shown it: the control characters a note's text or a file's name
/// can carry — escape sequences that move the cursor, set the window's title or write to the
/// clipboard, a lone carriage return that writes over the line — become their symbols
/// (U+2400 …), DEL and the C1 controls the replacement character. Line breaks and tabs stay.
/// Only for a terminal: a pipe or a file gets every byte as it is.
pub fn for_terminal(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let unsafe_at = |i: usize| {
        let c = chars[i];
        match c {
            '\n' | '\t' => false,
            // (alone it writes over the line)
            '\r' => chars.get(i + 1) != Some(&'\n'),
            _ => (c as u32) < 0x20 || ((c as u32) >= 0x7f && (c as u32) < 0xa0),
        }
    };
    if !(0..chars.len()).any(unsafe_at) {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    for (i, &c) in chars.iter().enumerate() {
        if !unsafe_at(i) {
            out.push(c);
        } else if (c as u32) < 0x20 {
            // The control's picture: U+241B for ESC.
            out.push(char::from_u32(0x2400 + c as u32).unwrap_or('\u{fffd}'));
        } else if c == '\u{7f}' {
            out.push('\u{2421}');
        } else {
            out.push('\u{fffd}');
        }
    }
    out
}

/// The lines of a text without their terminators (none for an empty text; no "line" after the
/// final line break).
fn lines_of(content: &str) -> Vec<String> {
    if content.is_empty() {
        return Vec::new();
    }
    let split = split_lines(content);
    let mut out: Vec<String> = split.iter().map(|l| l.text.to_owned()).collect();
    if split.len() > 1
        && let Some(last) = split.last()
        && last.text.is_empty()
        && last.eol.is_none()
    {
        out.pop();
    }
    out
}

/// A unified diff of two texts ("--- a/path", "+++ b/path", "@@ …"), 3 lines of context; "" when
/// equal. `new_path`: the file's path after the change when it moves ("/dev/null": deleted).
pub fn unified_diff(before: &str, after: &str, path: &str, new_path: &str) -> String {
    let a = lines_of(before);
    let b = lines_of(after);
    let hunks = diff_lines(&a, &b, DIFF_BUDGET);
    if hunks.is_empty() {
        return String::new();
    }
    const CONTEXT: usize = 3;
    let range = |from: usize, count: usize| {
        if count == 0 {
            format!("{from},0")
        } else {
            format!("{},{count}", from + 1)
        }
    };
    let to = if new_path.is_empty() {
        format!("b/{path}")
    } else if new_path == "/dev/null" {
        new_path.to_owned()
    } else {
        format!("b/{new_path}")
    };
    let mut out = format!("--- a/{path}\n+++ {to}\n");
    // Hunks closer than 2 × context lines share one block.
    let mut i = 0;
    while i < hunks.len() {
        let mut j = i;
        while j + 1 < hunks.len()
            && hunks[j + 1].a_start <= hunks[j].a_start + hunks[j].a_length + 2 * CONTEXT
        {
            j += 1;
        }
        let a_from = hunks[i].a_start.saturating_sub(CONTEXT);
        let b_from = hunks[i].b_start.saturating_sub(CONTEXT);
        let a_to = a.len().min(hunks[j].a_start + hunks[j].a_length + CONTEXT);
        let b_to = b.len().min(hunks[j].b_start + hunks[j].b_length + CONTEXT);
        out.push_str(&format!(
            "@@ -{} +{} @@\n",
            range(a_from, a_to - a_from),
            range(b_from, b_to - b_from)
        ));
        let mut ai = a_from;
        for h in &hunks[i..=j] {
            while ai < h.a_start {
                out.push_str(&format!(" {}\n", a[ai]));
                ai += 1;
            }
            for x in 0..h.a_length {
                out.push_str(&format!("-{}\n", a[h.a_start + x]));
            }
            for x in 0..h.b_length {
                out.push_str(&format!("+{}\n", b[h.b_start + x]));
            }
            ai = h.a_start + h.a_length;
        }
        while ai < a_to {
            out.push_str(&format!(" {}\n", a[ai]));
            ai += 1;
        }
        i = j + 1;
    }
    out
}

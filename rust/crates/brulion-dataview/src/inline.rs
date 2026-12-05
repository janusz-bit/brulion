//! Inline queries (`` `= this.file.name` ``, inline.cpp) and the cheap test of a CALENDAR query
//! the editor asks for every block.

use brulion_index::VaultIndex;
use brulion_util::unicode;

use crate::context::Options;
use crate::expression::{Evaluator, Syntax, parse_expression};

/// Steps one inline query may take.
const INLINE_MAX_STEPS: i64 = 2_000_000;

/// Is `source` a CALENDAR query (its first word, after blank and `//` comment lines)?
pub fn is_calendar_query(source: &str) -> bool {
    for line in source.split('\n') {
        let line = line.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        let mut chars = line.chars();
        let head: String = chars.by_ref().take(8).collect();
        if !brulion_qt::eq_ignoring_case(&head, "calendar") {
            return false;
        }
        return match chars.next() {
            None => true,
            Some(c) => !(((c as u32) <= 0xFFFF && unicode::is_letter_or_number(c)) || c == '_'),
        };
    }
    false
}

/// What an inline query shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InlineKind {
    /// a value: `markdown`, `text`
    Value,
    /// no value (a missing field, `null`)
    #[default]
    Null,
    /// it could not be evaluated: `text` says why (translated)
    Error,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InlineValue {
    pub kind: InlineKind,
    pub markdown: String,
    pub text: String,
}

/// An inline query (without its `=`) evaluated as one Dataview expression for the page
/// `options.current_path`; None when it is no Dataview expression.
pub fn evaluate_inline(
    expression: &str,
    index: &VaultIndex,
    options: &Options,
) -> Option<InlineValue> {
    let parsed = parse_expression(expression, Syntax::Dataview).ok()?;
    let mut opts = options.clone();
    opts.max_steps = opts.max_steps.min(INLINE_MAX_STEPS);
    let tr = opts.translate.clone();
    let path = opts.current_path.clone();
    let mut evaluator = Evaluator::new(index, opts);
    let row = evaluator.page(&path);
    let error = |text: String| InlineValue {
        kind: InlineKind::Error,
        markdown: String::new(),
        text,
    };
    let value = match evaluator.evaluate(&parsed, &row, &Vec::new()) {
        Ok(v) => v,
        Err(m) => return Some(error(m.text(&*tr))),
    };
    if value.is_null() {
        return Some(InlineValue::default());
    }
    let markdown = match evaluator.to_markdown(&value) {
        Ok(m) => m,
        Err(m) => return Some(error(m.text(&*tr))),
    };
    let text = match evaluator.to_plain_text(&value) {
        Ok(t) => t,
        Err(m) => return Some(error(m.text(&*tr))),
    };
    Some(InlineValue {
        kind: InlineKind::Value,
        markdown,
        text,
    })
}

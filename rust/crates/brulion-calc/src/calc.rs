//! Calc blocks and inline calculations (`calc/calc.h`, `calc.cpp`).

use std::collections::HashSet;

use brulion_text::split_lines;
use brulion_util::unicode::is_letter;

use crate::CalcLocale;
use crate::errors::{CalcError, CalcErrorCode};
use crate::evaluator::{
    AggregateKind, EvalEnv, Evaluator, MAX_EXPRESSION_LENGTH, WorkBudget, aggregate_word, divide,
    run_program, sum,
};
use crate::lexer::{Token, TokenKind, lex, normalize_numbers};
use crate::numbers::NumberFormatOptions;
use crate::parser::{ParseOptions, parse_program};
use crate::util::{to_nfc, utf16_len};
use crate::value::{Scope, Value};

/// The result of one line of a calc block (or of an inline calculation).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CalcLineResult {
    /// The 0-based line within the block source.
    pub line: usize,
    /// The line as written.
    pub input: String,
    /// The formatted result; "" for blank lines, comments, errors.
    pub value: String,
    /// A short, translated error message; "" when none.
    pub error: String,
    /// The variable or function assigned on this line ("ilość").
    pub assigned: String,
    /// The magnitude of a numeric result in its displayed unit.
    pub numeric: Option<f64>,
    /// The text before ':' ("Czynsz: 1800" → "Czynsz").
    pub label: String,
}

impl CalcLineResult {
    pub fn has_value(&self) -> bool {
        !self.value.is_empty()
    }

    pub fn has_error(&self) -> bool {
        !self.error.is_empty()
    }
}

/// `Label: expression` — the text before the first top-level ':' is a label when it starts with
/// a letter and contains no assignment, comparison, '?' or string: the label and the index of the
/// first token after the ':'.
fn split_label(tokens: &[Token], source: &str) -> Option<(String, usize)> {
    let mut depth = 0;
    let mut colon = None;
    for (i, t) in tokens.iter().enumerate() {
        match t.kind {
            TokenKind::LParen | TokenKind::LBracket => depth += 1,
            TokenKind::RParen | TokenKind::RBracket => depth -= 1,
            _ if depth == 0 && t.is_operator(":") => {
                colon = Some(i);
                break;
            }
            _ => {}
        }
    }
    let colon = colon.filter(|&c| c > 0)?;
    let first = &tokens[0];
    if first.kind != TokenKind::Ident || !first.text.chars().next().is_some_and(is_letter) {
        return None;
    }
    let not_label = |t: &Token| {
        t.kind == TokenKind::String
            || (t.kind == TokenKind::Operator && (t.text.contains('=') || t.text == "?"))
    };
    if tokens[..colon].iter().any(not_label) {
        return None;
    }
    Some((source[..tokens[colon].pos].trim().to_string(), colon + 1))
}

/// The sum or average of the results of a group of calc lines. Mixed units fall back to the
/// plain numbers; currencies label the result when they agree. Every value costs one unit of
/// `budget`: a `sum` on every line of a long block is quadratic work.
fn aggregate_group(
    kind: AggregateKind,
    group: &[Value],
    budget: &WorkBudget,
    err: &mut CalcError,
) -> Value {
    if !budget.charge(1 + group.len() as i64) {
        *err = CalcError::code(CalcErrorCode::TooComplex);
        return Value::default();
    }
    let mut values: Vec<&Value> = group
        .iter()
        .filter(|v| v.is_number() && !v.is_percent())
        .collect();
    if values.is_empty() {
        if kind == AggregateKind::Sum {
            return Value::number(0.0);
        }
        *err = CalcError::code(CalcErrorCode::NoValues);
        return Value::default();
    }
    let mut sum_error = CalcError::default();
    let mut total = sum(&values, &mut sum_error);
    if sum_error.is_error() {
        values.retain(|v| !v.has_unit());
        if values.is_empty() {
            *err = sum_error;
            return Value::default();
        }
        total = sum(&values, err);
        if err.is_error() {
            return Value::default();
        }
    }
    if kind == AggregateKind::Sum {
        return total;
    }
    divide(&total, &Value::number(values.len() as f64), err)
}

struct LineState<'a> {
    scope: &'a mut Scope,
    group: Vec<Value>,
    locale: CalcLocale,
    budget: &'a WorkBudget,
    /// The names set in `scope` (for page scopes).
    assigned: Option<&'a mut HashSet<String>>,
}

fn show_value(res: &mut CalcLineResult, value: Value, aggregate: bool, state: &mut LineState<'_>) {
    if value.is_none() {
        return;
    }
    res.value = value.format(state.locale, NumberFormatOptions::default());
    res.numeric = value.numeric_value();
    // Percentages are rates, not results: they neither become `ans` nor join the group.
    if value.is_function() || value.is_percent() {
        return;
    }
    state.scope.set("ans", value.clone());
    if let Some(assigned) = state.assigned.as_deref_mut() {
        assigned.insert("ans".to_string());
    }
    if !aggregate {
        state.group.push(value);
    }
}

/// Evaluates one non-blank, non-comment line into `res`.
fn evaluate_line(line: &str, res: &mut CalcLineResult, state: &mut LineState<'_>) {
    state.budget.start_expression();
    if utf16_len(line) > MAX_EXPRESSION_LENGTH {
        res.error = CalcError::code(CalcErrorCode::TooLong).message(state.locale);
        return;
    }
    let source = to_nfc(line);
    let mut tokens = lex(&source);
    if let Some((label, rest)) = split_label(&tokens, &source) {
        res.label = label;
        tokens.drain(..rest);
    }
    let tokens = normalize_numbers(tokens, &source, state.locale);
    if tokens.is_empty() {
        // "Razem:" — a label that is itself an aggregate word.
        if let Some(kind) = aggregate_word(&res.label)
            && !state.scope.contains(&res.label)
        {
            let mut err = CalcError::default();
            let v = aggregate_group(kind, &state.group, state.budget, &mut err);
            if err.is_error() {
                res.error = err.message(state.locale);
            } else {
                show_value(res, v, true, state);
            }
        }
        return;
    }
    let mut program = parse_program(
        &tokens,
        &source,
        &ParseOptions {
            statements: true,
            ..ParseOptions::default()
        },
    );
    if program.error.is_error() {
        res.error = program.error.message(state.locale);
        return;
    }
    let group = std::mem::take(&mut state.group);
    let budget = state.budget;
    let aggregate =
        |kind: AggregateKind, err: &mut CalcError| aggregate_group(kind, &group, budget, err);
    let run = {
        let mut env = EvalEnv::new(state.locale);
        env.scope = Some(&mut *state.scope);
        env.budget = Some(state.budget);
        env.aggregate = Some(&aggregate);
        env.assigned = state.assigned.as_deref_mut();
        let mut evaluator = Evaluator::new(env);
        run_program(&mut program, &mut evaluator)
    };
    state.group = group;
    if run.error.is_error() {
        res.error = run.error.message(state.locale);
        return;
    }
    res.assigned = run.assigned;
    show_value(res, run.value, run.aggregate, state);
}

/// [`evaluate_calc`] with an externally owned work budget (page scopes share one). When
/// `assigned` is given, the names the block assigned (`ans` too) are added to it.
pub(crate) fn evaluate_calc_into(
    source: &str,
    scope: &mut Scope,
    locale: CalcLocale,
    budget: &WorkBudget,
    assigned: Option<&mut HashSet<String>>,
) -> Vec<CalcLineResult> {
    let mut state = LineState {
        scope,
        group: Vec::new(),
        locale,
        budget,
        assigned,
    };
    let lines = split_lines(source);
    let mut results = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        let mut res = CalcLineResult {
            line: i,
            input: line.text.to_string(),
            ..CalcLineResult::default()
        };
        let trimmed = line.text.trim();
        if trimmed.is_empty() {
            state.group.clear();
        } else if !trimmed.starts_with('#') && !trimmed.starts_with("//") {
            evaluate_line(trimmed, &mut res, &mut state);
        }
        results.push(res);
    }
    results
}

/// The source of a ```calc block evaluated line by line (any line endings; one result per line).
/// Lines share `scope`, which is updated with assignments and `ans`. The results of a group of
/// lines (up to the previous blank line) can be aggregated with `sum`/`total`/`suma`/`razem` and
/// `avg`/`average`/`mean`/`średnia`; percentages, aggregate lines and errors don't join the group,
/// percentages don't replace `ans`. Never panics.
pub fn evaluate_calc(source: &str, scope: &mut Scope, locale: CalcLocale) -> Vec<CalcLineResult> {
    let budget = WorkBudget::default();
    evaluate_calc_into(source, scope, locale, &budget, None)
}

/// An inline calculation: the code of `` `= cena * 2` `` (a leading '=' is optional). `scope` is
/// not modified. An empty expression gives an empty result (no value, no error).
pub fn evaluate_inline(expression: &str, scope: &Scope, locale: CalcLocale) -> CalcLineResult {
    let mut res = CalcLineResult {
        input: expression.to_string(),
        ..CalcLineResult::default()
    };
    let mut text = expression.trim();
    if let Some(rest) = text.strip_prefix('=') {
        text = rest.trim();
    }
    if text.is_empty() {
        return res;
    }
    if utf16_len(text) > MAX_EXPRESSION_LENGTH {
        res.error = CalcError::code(CalcErrorCode::TooLong).message(locale);
        return res;
    }
    let source = to_nfc(text);
    let tokens = normalize_numbers(lex(&source), &source, locale);
    if tokens.is_empty() {
        return res;
    }
    let mut program = parse_program(
        &tokens,
        &source,
        &ParseOptions {
            statements: true,
            ..ParseOptions::default()
        },
    );
    if program.error.is_error() {
        res.error = program.error.message(locale);
        return res;
    }
    let mut local = scope.clone(); // assignments stay local
    let budget = WorkBudget::default();
    let mut env = EvalEnv::new(locale);
    env.scope = Some(&mut local);
    env.budget = Some(&budget);
    let mut evaluator = Evaluator::new(env);
    let run = run_program(&mut program, &mut evaluator);
    if run.error.is_error() {
        res.error = run.error.message(locale);
        return res;
    }
    res.assigned = run.assigned;
    if !run.value.is_none() {
        res.value = run.value.format(locale, NumberFormatOptions::default());
        res.numeric = run.value.numeric_value();
    }
    res
}

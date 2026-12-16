//! The evaluator of calc trees and the arithmetic on values (`calc/evaluator_p.h`,
//! `evaluator.cpp`). Errors never panic: the first error is kept and every further evaluation
//! returns a None value.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use brulion_util::unicode::to_lower;

use crate::CalcLocale;
use crate::errors::{CalcError, CalcErrorCode};
use crate::numbers::{Currency, NumberFormatOptions, currency_code, parse_locale_number};
use crate::parser::{
    CompareOp, FunctionDef, Node, NodeKind, ParsedProgram, StatementKind, is_left_chain,
    is_number_literal,
};
use crate::units::{Dimension, Unit, find_quantity_unit, find_unit};
use crate::value::{Value, ValueType};

/// The longest expression (a calc line, an inline calculation, a table cell), in UTF-16 units.
pub(crate) const MAX_EXPRESSION_LENGTH: usize = 4000;
/// The longest string result.
pub(crate) const MAX_STRING_LENGTH: usize = 100_000;
/// The most items of a list built by an expression.
pub(crate) const MAX_LIST_LENGTH: usize = 20_000;

/// The deepest evaluation recursion (AST depth plus nested user-function calls).
const MAX_EVAL_DEPTH: i32 = 1000;
/// The deepest nesting of user-function calls.
const MAX_CALL_DEPTH: usize = 100;
/// The largest factorial argument (171! overflows a double).
const MAX_FACTORIAL: f64 = 170.0;
/// The largest |exponent| of a unit power and the largest resulting power of a base unit (m^99).
const MAX_UNIT_POWER: f64 = 99.0;

/// A deterministic work budget, so that a note from anywhere cannot freeze the app with one
/// expression: every evaluated node, list element, aggregated line and table dependency costs
/// one unit, and so do every STRING_CHUNK characters copied, compared, parsed or searched.
#[derive(Debug, Default)]
pub(crate) struct WorkBudget {
    expression: Cell<i64>,
    total: Cell<i64>,
}

impl WorkBudget {
    /// Per expression.
    pub const EXPRESSION_LIMIT: i64 = 1_000_000;
    /// Per public call (block, table, page).
    pub const TOTAL_LIMIT: i64 = 5_000_000;
    /// Characters per unit of string work.
    pub const STRING_CHUNK: i64 = 64;
    /// Units per element copied into a new list.
    pub const LIST_ELEMENT: i64 = 50;

    pub fn start_expression(&self) {
        self.expression.set(0);
    }

    /// Accounts for work; false once a budget is exhausted.
    pub fn charge(&self, units: i64) -> bool {
        self.expression
            .set(self.expression.get().saturating_add(units));
        self.total.set(self.total.get().saturating_add(units));
        self.expression.get() <= Self::EXPRESSION_LIMIT && self.total.get() <= Self::TOTAL_LIMIT
    }

    /// Work that belongs to no single expression (table dependency analysis).
    pub fn charge_total(&self, units: i64) -> bool {
        self.total.set(self.total.get().saturating_add(units));
        self.total.get() <= Self::TOTAL_LIMIT
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AggregateKind {
    Sum,
    Average,
}

/// sum/total/suma/razem → Sum, avg/average/mean/średnia/srednia → Average (case-insensitive;
/// every language's words).
pub(crate) fn aggregate_word(word: &str) -> Option<AggregateKind> {
    match to_lower(word).as_str() {
        "sum" | "total" | "suma" | "razem" | "summe" | "gesamt" => Some(AggregateKind::Sum),
        "avg" | "average" | "mean" | "średnia" | "srednia" | "durchschnitt" | "mittelwert" => {
            Some(AggregateKind::Average)
        }
        _ => None,
    }
}

/// What an identifier stands for, in resolution order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IdentKind {
    Variable,
    Aggregate,
    Constant,
    Unit,
    Currency,
    Unknown,
}

pub(crate) type AggregateFn<'a> = &'a dyn Fn(AggregateKind, &mut CalcError) -> Value;
pub(crate) type ReferenceFn<'a> = &'a dyn Fn(usize, &mut CalcError) -> Value;

pub(crate) struct EvalEnv<'a> {
    pub locale: CalcLocale,
    pub scope: Option<&'a mut crate::value::Scope>,
    pub budget: Option<&'a WorkBudget>,
    /// The running aggregate of a calc block (`suma`, `avg`).
    pub aggregate: Option<AggregateFn<'a>>,
    /// The value of a table reference (an index into ParsedProgram::refs).
    pub reference: Option<ReferenceFn<'a>>,
    /// When set, collects the names assigned in `scope`.
    pub assigned: Option<&'a mut HashSet<String>>,
}

impl<'a> EvalEnv<'a> {
    pub fn new(locale: CalcLocale) -> Self {
        EvalEnv {
            locale,
            scope: None,
            budget: None,
            aggregate: None,
            reference: None,
            assigned: None,
        }
    }
}

/// Charges the work of reading a string (parsing it, looking for a non-blank character).
fn charge_string(v: &Value, budget: Option<&WorkBudget>) -> bool {
    !v.is_string()
        || budget.is_none_or(|b| b.charge(v.text_units() as i64 / WorkBudget::STRING_CHUNK))
}

fn nearly_equal(a: f64, b: f64) -> bool {
    if a == b {
        return true;
    }
    if !a.is_finite() || !b.is_finite() {
        return false;
    }
    let diff = (a - b).abs();
    diff < f64::EPSILON || diff <= a.abs().max(b.abs()) * 1e-12
}

/// Finite operands that produced a non-finite result.
fn overflowed(result: f64, a: f64, b: f64) -> bool {
    !result.is_finite() && a.is_finite() && b.is_finite()
}

fn fail_with(err: &mut CalcError, code: CalcErrorCode, arg: &str) -> Value {
    *err = CalcError::new(code, arg);
    Value::default()
}

fn combine_currency(result: &mut Value, a: &Value, b: &Value) {
    if a.is_mixed_currency() || b.is_mixed_currency() {
        result.set_mixed_currency();
    } else if a.has_currency() && b.has_currency() {
        if a.currency().code == b.currency().code {
            result.set_currency(a.currency().clone());
        } else {
            result.set_mixed_currency();
        }
    } else if a.has_currency() {
        result.set_currency(a.currency().clone());
    } else if b.has_currency() {
        result.set_currency(b.currency().clone());
    }
}

fn add_or_subtract(
    a: &Value,
    b: &Value,
    err: &mut CalcError,
    percent_sugar: bool,
    sign: f64,
) -> Value {
    if percent_sugar && b.is_percent() && !a.is_percent() && !b.has_unit() {
        // x + 10% = x · 1.1 (keeps x's unit and currency)
        let mut r = a.clone();
        r.set_si(a.si() * (1.0 + sign * b.si()));
        if overflowed(r.si(), a.si(), b.si()) {
            *err = CalcError::code(CalcErrorCode::TooBig);
        }
        return r;
    }
    if a.unit().dimension() != b.unit().dimension() {
        return fail_with(err, CalcErrorCode::UnitsMismatch, "");
    }
    let si = a.si() + sign * b.si();
    let mut r = Value::quantity(
        si,
        if a.has_unit() {
            a.unit().clone()
        } else {
            b.unit().clone()
        },
    );
    r.set_percent(a.is_percent() && b.is_percent());
    combine_currency(&mut r, a, b);
    if overflowed(si, a.si(), b.si()) {
        *err = CalcError::code(CalcErrorCode::TooBig);
    }
    r
}

fn modulo(a: &Value, b: &Value, err: &mut CalcError) -> Value {
    if b.si() == 0.0 {
        return a.clone();
    }
    let mut r = a.clone();
    r.set_percent(false);
    if b.has_unit() {
        if a.unit().dimension() != b.unit().dimension() {
            return fail_with(err, CalcErrorCode::UnitsMismatch, "");
        }
        r.set_si(a.si() - b.si() * (a.si() / b.si()).floor());
    } else {
        let m = a.magnitude();
        let rest = m - b.si() * (m / b.si()).floor();
        r.set_si(if a.has_unit() {
            rest * a.unit().scale()
        } else {
            rest
        });
    }
    r
}

/// `unit` can be raised to `e`: an integer of at most MAX_UNIT_POWER keeping every base-unit
/// power within ±MAX_UNIT_POWER.
fn unit_power_fits(unit: &Unit, e: f64) -> bool {
    if e != e.trunc() || e.abs() > MAX_UNIT_POWER {
        return false;
    }
    unit.factors()
        .iter()
        .all(|f| (f64::from(f.power) * f64::from(f.def.power) * e).abs() <= MAX_UNIT_POWER)
}

fn power(a: &Value, b: &Value, err: &mut CalcError) -> Value {
    if b.has_unit() {
        return fail_with(err, CalcErrorCode::UnitsMismatch, "");
    }
    let e = b.si();
    let mut unit = Unit::default();
    if a.has_unit() {
        if !unit_power_fits(a.unit(), e) {
            return fail_with(err, CalcErrorCode::UnitsMismatch, "");
        }
        unit = a.unit().power(e as i32);
    }
    let si = a.si().powf(e);
    if si.is_nan() && !a.si().is_nan() && !e.is_nan() {
        return fail_with(err, CalcErrorCode::Domain, "^");
    }
    if overflowed(si, a.si(), e) && a.si() != 0.0 {
        return fail_with(err, CalcErrorCode::TooBig, "");
    }
    let mut r = Value::quantity(si, unit);
    if e == 1.0 {
        r.copy_currency(a);
        r.set_percent(a.is_percent());
    }
    r
}

/// The value with `f` applied to its displayed magnitude (percentages: to the percentage).
fn map_magnitude(v: &Value, f: impl Fn(f64) -> f64) -> Value {
    let mut m = v.magnitude();
    if v.is_percent() {
        m *= 100.0;
    }
    let mut r = f(m);
    if v.is_percent() {
        r /= 100.0;
    }
    let mut out = v.clone();
    out.set_si(if v.has_unit() {
        r * v.unit().scale()
    } else {
        r
    });
    out
}

/// `magnitude` (finite, above zero) rounded half up to `digits` decimals on its shortest decimal
/// digits, the fewest that read back; `None` when they end before that place (nothing to round).
fn round_shortest(magnitude: f64, digits: i32) -> Option<f64> {
    let s = format!("{magnitude:e}"); // "2.345e0"
    let (mantissa, exp) = s.split_once('e').unwrap_or((&s, "0"));
    let mantissa: Vec<u8> = mantissa.bytes().filter(|&b| b != b'.').collect();
    let exponent: i64 = exp.parse().unwrap_or(0);
    let point_pos = exponent + 1; // digits before the decimal point
    let keep = point_pos + i64::from(digits);
    if keep >= mantissa.len() as i64 {
        return None;
    }
    if keep < 0 {
        return Some(0.0);
    }
    let keep = keep as usize;
    let mut kept = mantissa[..keep].to_vec();
    if mantissa[keep] >= b'5' {
        let mut i = kept.len();
        loop {
            if i == 0 {
                kept.insert(0, b'1');
                break;
            }
            i -= 1;
            if kept[i] == b'9' {
                kept[i] = b'0';
            } else {
                kept[i] += 1;
                break;
            }
        }
    }
    if kept.is_empty() {
        return Some(0.0);
    }
    let shift = point_pos - keep as i64;
    format!("{}e{shift}", String::from_utf8_lossy(&kept))
        .parse()
        .ok()
}

/// Decimal rounding, half away from zero, on the decimal digits of `value` — its 15 significant
/// ones, what a double holds for sure: round(2.345, 2) is 2.35 although 2.345 is stored as
/// 2.34499…, and a result a unit in the last place off its decimal value (0.75 · 0.3 =
/// 0.22499999999999998, shown as 0,225) rounds as the number shown does. Where those 15 digits
/// end before the place asked for, the shortest digits that read back are rounded
/// (0.1 + 0.2 = 0.30000000000000004 at 2 decimals is 0.3).
pub(crate) fn round_decimal(value: f64, digits: i32) -> f64 {
    if !value.is_finite() || value == 0.0 {
        return value;
    }
    let magnitude = value.abs();
    let decimal = format!("{magnitude:.14e}")
        .parse::<f64>()
        .ok()
        .filter(|d| d.is_finite())
        .unwrap_or(magnitude);
    let rounded = round_shortest(decimal, digits).or_else(|| round_shortest(magnitude, digits));
    match rounded {
        None => value,
        // (What rounds to nothing is 0, never -0.)
        Some(r) if value < 0.0 && r != 0.0 => -r,
        Some(r) => r,
    }
}

// --- builtin functions ----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Builtin {
    Sum,
    Avg,
    Min,
    Max,
    Count,
    Median,
    Round,
    Floor,
    Ceil,
    Trunc,
    Abs,
    Sign,
    Sqrt,
    Cbrt,
    Pow,
    Exp,
    Ln,
    Log,
    Log10,
    Log2,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Atan2,
    Mod,
    If,
    Concat,
    Factorial,
}

#[derive(Debug, Clone, Copy)]
struct BuiltinInfo {
    id: Builtin,
    min_args: i32,
    /// -1: unlimited.
    max_args: i32,
}

/// The builtin called `name` (case-insensitive).
#[inline(never)]
fn find_builtin(name: &str) -> Option<BuiltinInfo> {
    use Builtin::*;
    let (id, min_args, max_args) = match to_lower(name).as_str() {
        "sum" | "suma" | "summe" => (Sum, 0, -1),
        "avg" | "average" | "mean" | "średnia" | "srednia" | "durchschnitt" | "mittelwert" => {
            (Avg, 0, -1)
        }
        "min" => (Min, 0, -1),
        "max" => (Max, 0, -1),
        "count" | "ile" | "anzahl" => (Count, 0, -1),
        "median" | "mediana" => (Median, 0, -1),
        "round" | "zaokr" | "zaokrąglij" | "runden" => (Round, 1, 2),
        "floor" => (Floor, 1, 1),
        "ceil" => (Ceil, 1, 1),
        "trunc" => (Trunc, 1, 1),
        "abs" => (Abs, 1, 1),
        "sign" => (Sign, 1, 1),
        "sqrt" | "pierwiastek" | "wurzel" => (Sqrt, 1, 1),
        "cbrt" => (Cbrt, 1, 1),
        "pow" | "potęga" | "potenz" => (Pow, 2, 2),
        "exp" => (Exp, 1, 1),
        "ln" => (Ln, 1, 1),
        "log" => (Log, 1, 2),
        "log10" => (Log10, 1, 1),
        "log2" => (Log2, 1, 1),
        "sin" => (Sin, 1, 1),
        "cos" => (Cos, 1, 1),
        "tan" => (Tan, 1, 1),
        "asin" => (Asin, 1, 1),
        "acos" => (Acos, 1, 1),
        "atan" => (Atan, 1, 1),
        "atan2" => (Atan2, 2, 2),
        "mod" => (Mod, 2, 2),
        "if" | "jeżeli" | "jezeli" | "jeśli" | "jesli" | "wenn" => (If, 2, 3),
        "concat" => (Concat, 1, -1),
        "factorial" | "silnia" | "fakultät" | "fakultat" => (Factorial, 1, 1),
        _ => return None,
    };
    Some(BuiltinInfo {
        id,
        min_args,
        max_args,
    })
}

/// The numbers of arguments {min, max (-1 = any)} of the builtin function `name`.
pub(crate) fn builtin_arity(name: &str) -> Option<(i32, i32)> {
    find_builtin(name).map(|info| (info.min_args, info.max_args))
}

/// The number of values in the arguments, lists flattened.
fn flattened_count(args: &[Value]) -> i64 {
    args.iter()
        .map(|a| {
            if a.is_list() {
                a.items().len() as i64
            } else {
                1
            }
        })
        .sum()
}

/// The numbers among the arguments, lists flattened; text, booleans and empty values skipped.
fn numeric_arguments(args: &[Value]) -> Vec<&Value> {
    let mut out = Vec::new();
    for a in args {
        if a.is_list() {
            out.extend(a.items().iter().filter(|i| i.is_number()));
        } else if a.is_number() {
            out.push(a);
        }
    }
    out
}

fn constant_value(name: &str) -> Option<f64> {
    match name {
        "pi" | "π" => Some(std::f64::consts::PI),
        "e" => Some(std::f64::consts::E),
        "∞" => Some(f64::INFINITY),
        _ => None,
    }
}

fn boolean_constant(name: &str) -> Option<bool> {
    match name {
        "true" | "prawda" | "wahr" => Some(true),
        "false" | "fałsz" | "falsch" => Some(false),
        _ => None,
    }
}

fn currency_for(symbol: &str, prefix: bool) -> Currency {
    Currency {
        code: currency_code(symbol).to_string(),
        symbol: symbol.to_string(),
        prefix,
    }
}

/// `x!` / factorial(x) of a non-negative integer without a unit; `name` for errors.
fn factorial_of(x: &Value, name: &str, err: &mut CalcError) -> Value {
    let n = x.si();
    if x.has_unit() || n < 0.0 || n != n.trunc() {
        return fail_with(err, CalcErrorCode::Domain, name);
    }
    if n > MAX_FACTORIAL {
        return fail_with(err, CalcErrorCode::TooBig, "");
    }
    let mut r = 1.0;
    for i in 2..=(n as i32) {
        r *= f64::from(i);
    }
    Value::number(r)
}

/// The square root (`√x`, sqrt) or cube root (cbrt) of a value and of its unit (m² → m).
fn root_of(x: &Value, square: bool, name: &str, err: &mut CalcError) -> Value {
    if square && x.si() < 0.0 {
        return fail_with(err, CalcErrorCode::Domain, name);
    }
    let Some(root_unit) = x.unit().root(if square { 2 } else { 3 }) else {
        return fail_with(err, CalcErrorCode::UnitsMismatch, "");
    };
    Value::quantity(
        if square { x.si().sqrt() } else { x.si().cbrt() },
        root_unit,
    )
}

// --- ops -------------------------------------------------------------------------------------

/// The number view of a value: Bool → 0/1, numeric strings parsed in `locale` (charged to
/// `budget`); None + `err` otherwise.
pub(crate) fn to_number(
    v: &Value,
    locale: CalcLocale,
    budget: Option<&WorkBudget>,
    err: &mut CalcError,
) -> Option<Value> {
    match v.value_type() {
        ValueType::Number => Some(v.clone()),
        ValueType::Bool => Some(Value::number(if v.bool_value() { 1.0 } else { 0.0 })),
        ValueType::String => {
            if !charge_string(v, budget) {
                *err = CalcError::code(CalcErrorCode::TooComplex);
                return None;
            }
            let Some(parsed) = parse_locale_number(v.text(), locale) else {
                *err = CalcError::new(CalcErrorCode::NotANumber, v.text());
                return None;
            };
            let mut r = if parsed.percent {
                Value::percent(parsed.value)
            } else {
                Value::number(parsed.value)
            };
            if parsed.currency.is_valid() {
                r.set_currency(parsed.currency);
            }
            Some(r)
        }
        ValueType::List => {
            *err = CalcError::code(CalcErrorCode::ListNotAllowed);
            None
        }
        ValueType::Function => {
            *err = CalcError::new(
                CalcErrorCode::WrongType,
                v.function_signature().map_or("", |(name, _)| name),
            );
            None
        }
        ValueType::None => {
            *err = CalcError::code(CalcErrorCode::ValueExpected);
            None
        }
    }
}

/// a + b; with `percent_sugar`, `x + 10%` means x · 1.1 (and `10% + 5%` = 15%).
pub(crate) fn add(a: &Value, b: &Value, err: &mut CalcError, percent_sugar: bool) -> Value {
    add_or_subtract(a, b, err, percent_sugar, 1.0)
}

pub(crate) fn subtract(a: &Value, b: &Value, err: &mut CalcError, percent_sugar: bool) -> Value {
    add_or_subtract(a, b, err, percent_sugar, -1.0)
}

pub(crate) fn multiply(a: &Value, b: &Value, err: &mut CalcError) -> Value {
    let si = a.si() * b.si();
    let mut r = Value::quantity(si, Unit::product(a.unit(), b.unit()));
    combine_currency(&mut r, a, b);
    if overflowed(si, a.si(), b.si()) {
        *err = CalcError::code(CalcErrorCode::TooBig);
    }
    r
}

pub(crate) fn divide(a: &Value, b: &Value, err: &mut CalcError) -> Value {
    let si = a.si() / b.si();
    let mut r = Value::quantity(si, Unit::quotient(a.unit(), b.unit()));
    // zł / zł is a ratio; a number per currency has no representation: no tag either way.
    if !b.has_currency() && !b.is_mixed_currency() {
        r.copy_currency(a);
    }
    if b.si() != 0.0 && overflowed(si, a.si(), b.si()) {
        *err = CalcError::code(CalcErrorCode::TooBig);
    }
    r
}

/// The sum of numeric values (no percent sugar); 0 for none.
pub(crate) fn sum(values: &[&Value], err: &mut CalcError) -> Value {
    let Some((first, rest)) = values.split_first() else {
        return Value::number(0.0);
    };
    let mut acc = (*first).clone();
    for v in rest {
        if err.is_error() {
            break;
        }
        acc = add(&acc, v, err, false);
    }
    acc
}

pub(crate) fn truthy(v: &Value) -> bool {
    match v.value_type() {
        ValueType::Bool => v.bool_value(),
        ValueType::Number => v.si() != 0.0 && !v.si().is_nan(),
        ValueType::String => !v.text().trim().is_empty(),
        ValueType::List => !v.items().is_empty(),
        ValueType::Function => true,
        ValueType::None => false,
    }
}

/// A unary operator applied to its evaluated operand.
#[inline(never)]
fn apply_unary(kind: NodeKind, operand: &Value, env: &EvalEnv<'_>, err: &mut CalcError) -> Value {
    if kind == NodeKind::Not {
        if !charge_string(operand, env.budget) {
            return fail_with(err, CalcErrorCode::TooComplex, "");
        }
        return Value::boolean(!truthy(operand));
    }
    let Some(mut n) = to_number(operand, env.locale, env.budget, err) else {
        return Value::default();
    };
    match kind {
        NodeKind::Negate => {
            n.set_si(-n.si());
            n
        }
        NodeKind::Plus => n,
        NodeKind::Percent if n.has_unit() => fail_with(err, CalcErrorCode::UnitsMismatch, ""),
        NodeKind::Percent => Value::percent(n.magnitude() / 100.0),
        NodeKind::Factorial => factorial_of(&n, "!", err),
        NodeKind::Sqrt => root_of(&n, true, "√", err),
        _ => fail_with(err, CalcErrorCode::Generic, ""),
    }
}

/// A binary operator applied to evaluated operands.
#[inline(never)]
fn combine_binary(
    kind: NodeKind,
    left: &Value,
    right: &Value,
    env: &EvalEnv<'_>,
    err: &mut CalcError,
) -> Value {
    let Some(a) = to_number(left, env.locale, env.budget, err) else {
        return Value::default();
    };
    let Some(b) = to_number(right, env.locale, env.budget, err) else {
        return Value::default();
    };
    match kind {
        NodeKind::Add => add(&a, &b, err, true),
        NodeKind::Sub => subtract(&a, &b, err, true),
        NodeKind::Mul | NodeKind::ImplicitMul => multiply(&a, &b, err),
        NodeKind::Div => divide(&a, &b, err),
        NodeKind::Mod => modulo(&a, &b, err),
        NodeKind::Pow => power(&a, &b, err),
        NodeKind::AsPercentOf => {
            let r = divide(&a, &b, err);
            if !err.is_error() && r.has_unit() {
                return fail_with(err, CalcErrorCode::UnitsMismatch, "");
            }
            Value::percent(r.si())
        }
        _ => fail_with(err, CalcErrorCode::Generic, ""),
    }
}

/// One comparison of a (chained) comparison: strings as text (by UTF-16 units), numbers with a
/// relative tolerance, two temperatures as absolute temperatures.
#[inline(never)]
fn compare_values(
    op: CompareOp,
    left: &Value,
    right: &Value,
    env: &EvalEnv<'_>,
    err: &mut CalcError,
) -> Option<bool> {
    if left.is_string() && right.is_string() {
        let c = crate::util::utf16_cmp(left.text(), right.text());
        return Some(match op {
            CompareOp::Equal => c.is_eq(),
            CompareOp::NotEqual => c.is_ne(),
            CompareOp::Less => c.is_lt(),
            CompareOp::LessEqual => c.is_le(),
            CompareOp::Greater => c.is_gt(),
            CompareOp::GreaterEqual => c.is_ge(),
        });
    }
    let a = to_number(left, env.locale, env.budget, err)?;
    let b = to_number(right, env.locale, env.budget, err)?;
    if a.unit().dimension() != b.unit().dimension() {
        *err = CalcError::code(CalcErrorCode::UnitsMismatch);
        return None;
    }
    let (mut x, mut y) = (a.si(), b.si());
    if let (Some(ua), Some(ub)) = (a.unit().single(), b.unit().single())
        && ua.is_temperature()
        && ub.is_temperature()
    {
        // absolute temperatures
        x += ua.offset;
        y += ub.offset;
    }
    let equal = nearly_equal(x, y);
    Some(match op {
        CompareOp::Equal => equal,
        CompareOp::NotEqual => !equal,
        CompareOp::Less => x < y && !equal,
        CompareOp::LessEqual => x < y || equal,
        CompareOp::Greater => x > y && !equal,
        CompareOp::GreaterEqual => x > y || equal,
    })
}

/// `value to <unit>` / `value to <currency>`; affine only between two temperatures.
#[inline(never)]
fn convert_value(
    value: &Value,
    unit: &Unit,
    currency: &Currency,
    env: &EvalEnv<'_>,
    err: &mut CalcError,
) -> Value {
    let Some(n) = to_number(value, env.locale, env.budget, err) else {
        return Value::default();
    };
    let mut r = n.clone();
    r.set_percent(false);
    if currency.is_valid() {
        if n.is_mixed_currency() || (n.has_currency() && n.currency().code != currency.code) {
            return fail_with(err, CalcErrorCode::CurrencyConversion, "");
        }
        r.set_currency(currency.clone());
    } else if n.has_currency() && unit.is_empty() {
        return fail_with(err, CalcErrorCode::CurrencyConversion, "");
    }
    if !unit.is_empty() || n.has_unit() {
        if n.unit().dimension() != unit.dimension() {
            return fail_with(err, CalcErrorCode::UnitsMismatch, "");
        }
        let mut si = n.si();
        if let (Some(from), Some(to)) = (n.unit().single(), unit.single())
            && from.is_temperature()
            && to.is_temperature()
        {
            si += from.offset - to.offset; // affine: 20°C → 68°F
        }
        r.set_si(si);
        r.set_unit(unit.clone());
    }
    r
}

/// `20% of x`: x scaled by the percentage, keeping x's unit and currency. Only a percentage may
/// precede the word: "5 z 10" is not 50.
#[inline(never)]
fn percent_of(
    percentage: &Value,
    base_value: &Value,
    word: &str,
    env: &EvalEnv<'_>,
    err: &mut CalcError,
) -> Value {
    if !percentage.is_percent() {
        return fail_with(err, CalcErrorCode::UnexpectedPart, word);
    }
    let Some(p) = to_number(percentage, env.locale, env.budget, err) else {
        return Value::default();
    };
    let Some(base) = to_number(base_value, env.locale, env.budget, err) else {
        return Value::default();
    };
    let mut r = base.clone();
    r.set_percent(false);
    r.set_si(base.si() * p.si());
    if overflowed(r.si(), base.si(), p.si()) {
        *err = CalcError::code(CalcErrorCode::TooBig);
    }
    r
}

/// `$12` / `PLN 12`; `rate` is the variable named like a written currency code (`EUR = 4,30`
/// makes `EUR 100` an exchange).
#[inline(never)]
fn currency_prefixed(
    operand: &Value,
    symbol: &str,
    code_form: bool,
    rate: Option<&Value>,
    env: &EvalEnv<'_>,
    err: &mut CalcError,
) -> Value {
    let Some(n) = to_number(operand, env.locale, env.budget, err) else {
        return Value::default();
    };
    let mut tag = Value::money(1.0, currency_for(symbol, !code_form));
    if let Some(rate) = rate {
        let Some(number) = to_number(rate, env.locale, env.budget, err) else {
            return Value::default();
        };
        tag = number;
    }
    multiply(&tag, &n, err)
}

// --- builtin implementations ----------------------------------------------------------------

/// `total` / `count`, a percentage when `total` is one.
fn mean_of(total: &Value, count: f64, err: &mut CalcError) -> Value {
    let mut r = divide(total, &Value::number(count), err);
    r.set_percent(total.is_percent());
    r
}

/// sum avg min max count median over the numeric arguments (lists flattened, text skipped).
fn aggregate_builtin(
    id: Builtin,
    args: &[Value],
    budget: Option<&WorkBudget>,
    err: &mut CalcError,
) -> Value {
    if budget.is_some_and(|b| !b.charge(flattened_count(args))) {
        return fail_with(err, CalcErrorCode::TooComplex, "");
    }
    let mut values = numeric_arguments(args);
    match id {
        Builtin::Count => return Value::number(values.len() as f64),
        Builtin::Sum => return sum(&values, err),
        _ => {}
    }
    let Some(first) = values.first() else {
        return fail_with(err, CalcErrorCode::NoValues, "");
    };
    let dim: Dimension = first.unit().dimension();
    if values.iter().any(|v| v.unit().dimension() != dim) {
        return fail_with(err, CalcErrorCode::UnitsMismatch, "");
    }
    match id {
        Builtin::Avg => {
            let total = sum(&values, err);
            mean_of(&total, values.len() as f64, err)
        }
        // NaN anywhere makes the result NaN, wherever it stands among the arguments.
        _ if values.iter().any(|v| v.si().is_nan()) => values
            .iter()
            .find(|v| v.si().is_nan())
            .map(|v| (*v).clone())
            .unwrap_or_default(),
        Builtin::Median => {
            // A total order (no NaN is left here): sort_by never panics, -0 sorts before 0.
            values.sort_by(|a, b| a.si().total_cmp(&b.si()));
            let mid = values.len() / 2;
            if values.len() % 2 == 1 {
                return values[mid].clone();
            }
            let pair = add(values[mid - 1], values[mid], err, false);
            mean_of(&pair, 2.0, err)
        }
        // (The first of equal extremes, as std::ranges::max_element / min_element.)
        Builtin::Max => values
            .iter()
            .copied()
            .reduce(|best, v| if v.si() > best.si() { v } else { best })
            .cloned()
            .unwrap_or_default(),
        _ => values
            .iter()
            .copied()
            .reduce(|best, v| if v.si() < best.si() { v } else { best })
            .cloned()
            .unwrap_or_default(),
    }
}

fn concat_builtin(
    args: &[Value],
    locale: CalcLocale,
    budget: Option<&WorkBudget>,
    err: &mut CalcError,
) -> Value {
    let mut text = String::new();
    let mut units = 0;
    for a in args {
        if a.is_string() {
            units += a.text_units();
            text.push_str(a.text());
        } else {
            let piece = a.format(locale, NumberFormatOptions::default());
            units += crate::util::utf16_len(&piece);
            text.push_str(&piece);
        }
        if units > MAX_STRING_LENGTH {
            return fail_with(err, CalcErrorCode::TooLarge, &MAX_STRING_LENGTH.to_string());
        }
    }
    if budget.is_some_and(|b| !b.charge(units as i64 / WorkBudget::STRING_CHUNK)) {
        return fail_with(err, CalcErrorCode::TooComplex, "");
    }
    Value::string_with_units(text, units)
}

/// A plain number from a math function: NaN from a finite argument is a domain error, an
/// infinity from a finite argument an overflow.
fn math_result(v: f64, x: f64, name: &str, err: &mut CalcError) -> Value {
    if v.is_nan() && !x.is_nan() {
        return fail_with(err, CalcErrorCode::Domain, name);
    }
    if !v.is_finite() && x.is_finite() {
        return fail_with(err, CalcErrorCode::TooBig, "");
    }
    Value::number(v)
}

fn round_builtin(nums: &[Value], name: &str, err: &mut CalcError) -> Value {
    let mut digits = 0;
    if let Some(d) = nums.get(1) {
        if d.has_unit() {
            return fail_with(err, CalcErrorCode::UnitsMismatch, "");
        }
        if d.si().is_nan() {
            return fail_with(err, CalcErrorCode::Domain, name);
        }
        digits = d.si().trunc().clamp(-15.0, 15.0) as i32;
    }
    map_magnitude(&nums[0], |m| round_decimal(m, digits))
}

fn logarithm_builtin(id: Builtin, nums: &[Value], name: &str, err: &mut CalcError) -> Value {
    let v = nums[0].si();
    if v <= 0.0 {
        return fail_with(err, CalcErrorCode::Domain, name);
    }
    match id {
        Builtin::Ln => math_result(v.ln(), v, name, err),
        Builtin::Log2 => math_result(v.log2(), v, name, err),
        Builtin::Log if nums.len() > 1 => {
            let base = nums[1].si();
            if nums[1].has_unit() || base <= 0.0 || base == 1.0 {
                return fail_with(err, CalcErrorCode::Domain, name);
            }
            math_result(v.ln() / base.ln(), v, name, err)
        }
        _ => math_result(v.log10(), v, name, err),
    }
}

fn trigonometry_builtin(id: Builtin, x: &Value, name: &str, err: &mut CalcError) -> Value {
    let v = x.si(); // radians for sin/cos/tan
    match id {
        Builtin::Sin => math_result(v.sin(), v, name, err),
        Builtin::Cos => math_result(v.cos(), v, name, err),
        Builtin::Tan => math_result(v.tan(), v, name, err),
        Builtin::Asin | Builtin::Acos if v.abs() > 1.0 => {
            fail_with(err, CalcErrorCode::Domain, name)
        }
        Builtin::Asin => math_result(v.asin(), v, name, err),
        Builtin::Acos => math_result(v.acos(), v, name, err),
        _ => math_result(v.atan(), v, name, err),
    }
}

/// Functions of numbers (arguments already converted with to_number()).
fn numeric_builtin(id: Builtin, nums: &[Value], name: &str, err: &mut CalcError) -> Value {
    let x = &nums[0];
    const ANGLE: Dimension = [0, 0, 0, 0, 0, 1];
    match id {
        Builtin::Round => return round_builtin(nums, name, err),
        Builtin::Floor => return map_magnitude(x, f64::floor),
        Builtin::Ceil => return map_magnitude(x, f64::ceil),
        Builtin::Trunc => return map_magnitude(x, f64::trunc),
        Builtin::Abs => return map_magnitude(x, f64::abs),
        Builtin::Sign => {
            return Value::number(if x.si() > 0.0 {
                1.0
            } else if x.si() < 0.0 {
                -1.0
            } else {
                0.0
            });
        }
        Builtin::Sqrt | Builtin::Cbrt => return root_of(x, id == Builtin::Sqrt, name, err),
        Builtin::Pow => return power(x, &nums[1], err),
        Builtin::Mod => {
            if nums[1].has_unit() && x.unit().dimension() != nums[1].unit().dimension() {
                return fail_with(err, CalcErrorCode::UnitsMismatch, "");
            }
            return modulo(x, &nums[1], err);
        }
        Builtin::Factorial => return factorial_of(x, name, err),
        Builtin::Atan2 => {
            if x.unit().dimension() != nums[1].unit().dimension() {
                return fail_with(err, CalcErrorCode::UnitsMismatch, "");
            }
            return Value::number(x.si().atan2(nums[1].si()));
        }
        Builtin::Sin | Builtin::Cos | Builtin::Tan => {
            if x.has_unit() && x.unit().dimension() != ANGLE {
                return fail_with(err, CalcErrorCode::UnitsMismatch, "");
            }
            return trigonometry_builtin(id, x, name, err);
        }
        _ => {}
    }
    // The rest take a plain number.
    if x.has_unit() {
        return fail_with(err, CalcErrorCode::UnitsMismatch, "");
    }
    match id {
        Builtin::Exp => math_result(x.si().exp(), x.si(), name, err),
        Builtin::Ln | Builtin::Log10 | Builtin::Log2 | Builtin::Log => {
            logarithm_builtin(id, nums, name, err)
        }
        Builtin::Asin | Builtin::Acos | Builtin::Atan => trigonometry_builtin(id, x, name, err),
        _ => fail_with(err, CalcErrorCode::Generic, ""),
    }
}

/// A builtin other than `if` applied to its evaluated arguments.
#[inline(never)]
fn call_builtin(
    id: Builtin,
    name: &str,
    args: &[Value],
    env: &EvalEnv<'_>,
    err: &mut CalcError,
) -> Value {
    match id {
        Builtin::Sum
        | Builtin::Avg
        | Builtin::Min
        | Builtin::Max
        | Builtin::Count
        | Builtin::Median => {
            return aggregate_builtin(id, args, env.budget, err);
        }
        Builtin::Concat => return concat_builtin(args, env.locale, env.budget, err),
        _ => {}
    }
    let mut nums = Vec::with_capacity(args.len());
    for a in args {
        let Some(n) = to_number(a, env.locale, env.budget, err) else {
            return Value::default();
        };
        nums.push(n);
    }
    numeric_builtin(id, &nums, &to_lower(name), err)
}

// --- the evaluator -------------------------------------------------------------------------

struct UnitTarget {
    unit: Unit,
    currency: Currency,
}

/// Evaluates expression trees.
pub(crate) struct Evaluator<'a> {
    pub env: EvalEnv<'a>,
    error: CalcError,
    depth: i32,
    /// The parameters of active user-function calls.
    frames: Vec<HashMap<String, Value>>,
}

impl<'a> Evaluator<'a> {
    pub fn new(env: EvalEnv<'a>) -> Self {
        Evaluator {
            env,
            error: CalcError::default(),
            depth: 0,
            frames: Vec::new(),
        }
    }

    pub fn evaluate(&mut self, node: &Node) -> Value {
        self.eval(node)
    }

    pub fn error(&self) -> &CalcError {
        &self.error
    }

    pub fn failed(&self) -> bool {
        self.error.is_error()
    }

    fn fail(&mut self, code: CalcErrorCode, arg: &str) -> Value {
        if !self.error.is_error() {
            self.error = CalcError::new(code, arg);
        }
        Value::default()
    }

    fn check(&mut self, v: Value, err: &CalcError) -> Value {
        if err.is_error() {
            return self.fail(err.code, &err.arg);
        }
        v
    }

    /// truthy(), with the work of looking into a string charged to the budget.
    fn truthy(&mut self, v: &Value) -> bool {
        if !charge_string(v, self.env.budget) {
            self.fail(CalcErrorCode::TooComplex, "");
        }
        truthy(v)
    }

    fn lookup_variable(&self, name: &str) -> Option<&Value> {
        if let Some(v) = self.frames.last().and_then(|f| f.get(name)) {
            return Some(v);
        }
        self.env.scope.as_deref().and_then(|s| s.find(name))
    }

    pub fn classify(&self, name: &str) -> IdentKind {
        if self.lookup_variable(name).is_some() {
            return IdentKind::Variable;
        }
        if self.env.aggregate.is_some() && aggregate_word(name).is_some() {
            return IdentKind::Aggregate;
        }
        if constant_value(name).is_some() || boolean_constant(name).is_some() {
            return IdentKind::Constant;
        }
        if find_unit(name).is_some() {
            return IdentKind::Unit;
        }
        if !currency_code(name).is_empty() {
            return IdentKind::Currency;
        }
        IdentKind::Unknown
    }

    fn eval(&mut self, node: &Node) -> Value {
        if self.failed() {
            return Value::default();
        }
        if self.depth >= MAX_EVAL_DEPTH {
            return self.fail(CalcErrorCode::Recursion, "");
        }
        if self.env.budget.is_some_and(|b| !b.charge(1)) {
            return self.fail(CalcErrorCode::TooComplex, "");
        }
        self.depth += 1;
        let v = self.eval_kind(node);
        self.depth -= 1;
        v
    }

    fn eval_kind(&mut self, node: &Node) -> Value {
        match node.kind {
            NodeKind::Number => Value::number(node.number),
            NodeKind::String => Value::string(node.text.as_str()),
            NodeKind::Ident => self.eval_ident(&node.text),
            NodeKind::Negate
            | NodeKind::Plus
            | NodeKind::Not
            | NodeKind::Sqrt
            | NodeKind::Factorial
            | NodeKind::Percent => self.eval_unary(node),
            NodeKind::Add
            | NodeKind::Sub
            | NodeKind::Mul
            | NodeKind::ImplicitMul
            | NodeKind::Div
            | NodeKind::Mod
            | NodeKind::Pow
            | NodeKind::AsPercentOf => self.eval_binary(node),
            NodeKind::And | NodeKind::Or | NodeKind::Xor => self.eval_logical(node),
            NodeKind::Compare => self.eval_compare(node),
            NodeKind::Ternary => self.eval_ternary(node),
            NodeKind::Call => self.eval_call(node),
            NodeKind::List => self.eval_list(node),
            NodeKind::Convert => self.eval_convert(node),
            NodeKind::PercentOf => self.eval_percent_of(node),
            NodeKind::CurrencyPrefix => self.eval_currency_prefix(node),
            NodeKind::CurrencyUnit => Value::money(1.0, currency_for(&node.text, false)),
            NodeKind::Ref => self.eval_ref(node),
        }
    }

    fn eval_ident(&mut self, name: &str) -> Value {
        if let Some(v) = self.lookup_variable(name) {
            return v.clone();
        }
        if let Some(aggregate) = self.env.aggregate
            && let Some(kind) = aggregate_word(name)
        {
            let mut err = CalcError::default();
            let v = aggregate(kind, &mut err);
            return self.check(v, &err);
        }
        if let Some(c) = constant_value(name) {
            return Value::number(c);
        }
        if let Some(b) = boolean_constant(name) {
            return Value::boolean(b);
        }
        if let Some(def) = find_unit(name) {
            return Value::quantity(def.factor, Unit::new(def));
        }
        let code = currency_code(name);
        if !code.is_empty() {
            return Value::money(
                1.0,
                Currency {
                    code: code.to_string(),
                    symbol: name.to_string(),
                    prefix: false,
                },
            );
        }
        self.fail(CalcErrorCode::UndefinedSymbol, name)
    }

    fn eval_ternary(&mut self, node: &Node) -> Value {
        let c = self.eval(&node.children[0]);
        let condition = self.truthy(&c);
        if self.failed() {
            return Value::default();
        }
        self.eval(&node.children[if condition { 1 } else { 2 }])
    }

    fn eval_ref(&mut self, node: &Node) -> Value {
        let Some(reference) = self.env.reference else {
            return self.fail(CalcErrorCode::UndefinedSymbol, &node.text);
        };
        let mut err = CalcError::default();
        let v = reference(node.ref_index, &mut err);
        self.check(v, &err)
    }

    fn eval_unary(&mut self, node: &Node) -> Value {
        let operand = self.eval(&node.children[0]);
        if self.failed() {
            return Value::default();
        }
        let mut err = CalcError::default();
        let result = apply_unary(node.kind, &operand, &self.env, &mut err);
        self.check(result, &err)
    }

    fn eval_binary(&mut self, node: &Node) -> Value {
        // A left-associative chain (`1 + 2 - 3 + …`) is folded in a loop along its left spine.
        let mut spine: Vec<&Node> = vec![node];
        while let Some(last) = spine.last()
            && is_left_chain(last.kind)
            && is_left_chain(last.children[0].kind)
        {
            let next = &last.children[0];
            spine.push(next);
        }
        if self
            .env
            .budget
            .is_some_and(|b| !b.charge(spine.len() as i64 - 1))
        {
            return self.fail(CalcErrorCode::TooComplex, "");
        }
        let Some(innermost) = spine.last() else {
            return Value::default();
        };
        let mut acc = self.eval(&innermost.children[0]);
        for n in spine.iter().rev() {
            if self.failed() {
                break;
            }
            acc = self.apply_binary(n, &acc);
        }
        if self.failed() { Value::default() } else { acc }
    }

    fn apply_binary(&mut self, node: &Node, left: &Value) -> Value {
        let right_node = &node.children[1];
        let mut right = Value::default();
        if node.kind == NodeKind::ImplicitMul
            && is_number_literal(&node.children[0])
            && right_node.kind == NodeKind::Ident
            && self.classify(&right_node.text) == IdentKind::Unknown
        {
            // "5 a": units whose names are common variable names count only after a number.
            if let Some(def) = find_quantity_unit(&right_node.text) {
                right = Value::quantity(def.factor, Unit::new(def));
            }
        }
        if right.is_none() {
            right = self.eval(right_node);
        }
        if self.failed() {
            return Value::default();
        }
        let mut err = CalcError::default();
        let result = combine_binary(node.kind, left, &right, &self.env, &mut err);
        self.check(result, &err)
    }

    fn eval_logical(&mut self, node: &Node) -> Value {
        let l = self.eval(&node.children[0]);
        let left = self.truthy(&l);
        if self.failed() {
            return Value::default();
        }
        if node.kind == NodeKind::And && !left {
            return Value::boolean(false);
        }
        if node.kind == NodeKind::Or && left {
            return Value::boolean(true);
        }
        let r = self.eval(&node.children[1]);
        let right = self.truthy(&r);
        if self.failed() {
            return Value::default();
        }
        Value::boolean(if node.kind == NodeKind::Xor {
            left != right
        } else {
            right
        })
    }

    fn eval_compare(&mut self, node: &Node) -> Value {
        let mut left = self.eval(&node.children[0]);
        if self.failed() {
            return Value::default();
        }
        for (i, op) in node.ops.iter().enumerate() {
            let right = self.eval(&node.children[i + 1]);
            if self.failed() {
                return Value::default();
            }
            if left.is_string() && right.is_string() {
                let units = left.text_units().min(right.text_units()) as i64;
                if self
                    .env
                    .budget
                    .is_some_and(|b| !b.charge(units / WorkBudget::STRING_CHUNK))
                {
                    return self.fail(CalcErrorCode::TooComplex, "");
                }
            }
            let mut err = CalcError::default();
            match compare_values(*op, &left, &right, &self.env, &mut err) {
                None => return self.fail(err.code, &err.arg),
                Some(false) => return Value::boolean(false),
                Some(true) => {}
            }
            left = right;
        }
        Value::boolean(true)
    }

    fn eval_list(&mut self, node: &Node) -> Value {
        // Nested lists are flattened. Every element is checked and charged before it is copied.
        let mut items: Vec<Value> = Vec::with_capacity(node.children.len());
        for child in &node.children {
            let v = self.eval(child);
            if self.failed() {
                return Value::default();
            }
            let count = if v.is_list() { v.items().len() } else { 1 };
            if items.len() + count > MAX_LIST_LENGTH {
                return self.fail(CalcErrorCode::TooLarge, &MAX_LIST_LENGTH.to_string());
            }
            if self
                .env
                .budget
                .is_some_and(|b| !b.charge(count as i64 * WorkBudget::LIST_ELEMENT))
            {
                return self.fail(CalcErrorCode::TooComplex, "");
            }
            if v.is_list() {
                items.extend(v.items().iter().cloned());
            } else {
                items.push(v);
            }
        }
        Value::list(items)
    }

    fn unit_target(&mut self, node: &Node) -> Option<UnitTarget> {
        if self.depth >= MAX_EVAL_DEPTH {
            // `to m*m*m*…`: a long chain is a deep recursion here
            self.fail(CalcErrorCode::Recursion, "");
            return None;
        }
        self.depth += 1;
        let target = self.unit_target_of(node);
        self.depth -= 1;
        target
    }

    fn unit_target_of(&mut self, node: &Node) -> Option<UnitTarget> {
        match node.kind {
            NodeKind::Ident => {
                if let Some(def) = find_quantity_unit(&node.text) {
                    return Some(UnitTarget {
                        unit: Unit::new(def),
                        currency: Currency::default(),
                    });
                }
                if !currency_code(&node.text).is_empty() {
                    return Some(UnitTarget {
                        unit: Unit::default(),
                        currency: currency_for(&node.text, false),
                    });
                }
                self.fail(CalcErrorCode::NotAUnit, &node.text);
                None
            }
            NodeKind::CurrencyUnit => Some(UnitTarget {
                unit: Unit::default(),
                currency: currency_for(&node.text, false),
            }),
            NodeKind::Mul | NodeKind::ImplicitMul | NodeKind::Div => {
                let a = self.unit_target(&node.children[0])?;
                let b = self.unit_target(&node.children[1])?;
                if node.kind == NodeKind::Div {
                    return Some(UnitTarget {
                        unit: Unit::quotient(&a.unit, &b.unit),
                        currency: a.currency,
                    });
                }
                let currency = if a.currency.is_valid() {
                    a.currency
                } else {
                    b.currency
                };
                Some(UnitTarget {
                    unit: Unit::product(&a.unit, &b.unit),
                    currency,
                })
            }
            NodeKind::Pow => {
                let base = self.unit_target(&node.children[0])?;
                let exponent = &node.children[1];
                if exponent.kind != NodeKind::Number
                    || !unit_power_fits(&base.unit, exponent.number)
                {
                    self.fail(CalcErrorCode::UnitsMismatch, "");
                    return None;
                }
                Some(UnitTarget {
                    unit: base.unit.power(exponent.number as i32),
                    currency: base.currency,
                })
            }
            NodeKind::Number if node.number == 1.0 => Some(UnitTarget {
                unit: Unit::default(),
                currency: Currency::default(),
            }),
            NodeKind::Number => {
                self.fail(CalcErrorCode::NotAUnit, &node.text);
                None
            }
            _ => {
                self.fail(CalcErrorCode::UnitsMismatch, "");
                None
            }
        }
    }

    fn eval_convert(&mut self, node: &Node) -> Value {
        let value = self.eval(&node.children[0]);
        if self.failed() {
            return Value::default();
        }
        let Some(target) = self.unit_target(&node.children[1]) else {
            return Value::default();
        };
        let mut err = CalcError::default();
        let result = convert_value(&value, &target.unit, &target.currency, &self.env, &mut err);
        self.check(result, &err)
    }

    fn eval_percent_of(&mut self, node: &Node) -> Value {
        let percentage = self.eval(&node.children[0]);
        if self.failed() {
            return Value::default();
        }
        let base = self.eval(&node.children[1]);
        if self.failed() {
            return Value::default();
        }
        let mut err = CalcError::default();
        let result = percent_of(&percentage, &base, &node.text, &self.env, &mut err);
        self.check(result, &err)
    }

    fn eval_currency_prefix(&mut self, node: &Node) -> Value {
        let code_form = node.number == 1.0; // "PLN 12" (a code), not "$12" (a symbol)
        let operand = self.eval(&node.children[0]);
        if self.failed() {
            return Value::default();
        }
        let rate = if code_form {
            self.lookup_variable(&node.text).cloned()
        } else {
            None
        }; // EUR = 4,30
        let mut err = CalcError::default();
        let result = currency_prefixed(
            &operand,
            &node.text,
            code_form,
            rate.as_ref(),
            &self.env,
            &mut err,
        );
        self.check(result, &err)
    }

    fn evaluate_arguments(&mut self, call: &Node) -> Option<Vec<Value>> {
        let mut args = Vec::with_capacity(call.children.len());
        for child in &call.children {
            args.push(self.eval(child));
            if self.failed() {
                return None;
            }
        }
        Some(args)
    }

    /// `if(cond, a[, b])`: only the chosen branch is evaluated.
    fn eval_if(&mut self, call: &Node) -> Value {
        let c = self.eval(&call.children[0]);
        let condition = self.truthy(&c);
        if self.failed() {
            return Value::default();
        }
        if condition {
            return self.eval(&call.children[1]);
        }
        match call.children.get(2) {
            Some(otherwise) => self.eval(otherwise),
            None => Value::boolean(false),
        }
    }

    fn eval_call(&mut self, node: &Node) -> Value {
        let name = &node.text;
        if let Some(variable) = self.lookup_variable(name) {
            let Some(def) = variable.function_def().cloned() else {
                return self.fail(CalcErrorCode::NotAFunction, name);
            };
            let Some(args) = self.evaluate_arguments(node) else {
                return Value::default();
            };
            return self.call_user_function(&def, &args);
        }
        let Some(info) = find_builtin(name) else {
            return self.fail(CalcErrorCode::UndefinedFunction, name);
        };
        if node.ambiguous_comma {
            // `round(2,5)`: 2.5, or 2 rounded to 5 places? Never a guess.
            return self.fail(CalcErrorCode::AmbiguousComma, name);
        }
        let count = node.children.len() as i32;
        if count < info.min_args {
            return self.fail(CalcErrorCode::TooFewArgs, name);
        }
        if info.max_args >= 0 && count > info.max_args {
            return self.fail(CalcErrorCode::TooManyArgs, name);
        }
        if info.id == Builtin::If {
            return self.eval_if(node);
        }
        let Some(args) = self.evaluate_arguments(node) else {
            return Value::default();
        };
        let mut err = CalcError::default();
        let result = call_builtin(info.id, name, &args, &self.env, &mut err);
        self.check(result, &err)
    }

    fn call_user_function(&mut self, def: &Arc<FunctionDef>, args: &[Value]) -> Value {
        if args.len() < def.params.len() {
            return self.fail(CalcErrorCode::TooFewArgs, &def.name);
        }
        if args.len() > def.params.len() {
            return self.fail(CalcErrorCode::TooManyArgs, &def.name);
        }
        if self.frames.len() >= MAX_CALL_DEPTH {
            return self.fail(CalcErrorCode::Recursion, "");
        }
        self.frames.push(
            def.params
                .iter()
                .cloned()
                .zip(args.iter().cloned())
                .collect(),
        );
        let r = self.eval(&def.body);
        self.frames.pop();
        r
    }
}

/// What running the statements of one line gave.
#[derive(Debug, Default)]
pub(crate) struct RunResult {
    /// The value of the last statement (None when there is nothing to show).
    pub value: Value,
    /// The variable or function assigned by the last assignment.
    pub assigned: String,
    /// The line is a bare aggregate keyword (`suma`, `x = sum`).
    pub aggregate: bool,
    pub error: CalcError,
}

/// Executes the statements of a parsed line: assignments go to the evaluator's scope. A bare
/// unit or currency word ("km", "zł") produces no value.
pub(crate) fn run_program(program: &mut ParsedProgram, evaluator: &mut Evaluator<'_>) -> RunResult {
    let mut result = RunResult::default();
    let statements = std::mem::take(&mut program.statements);
    for s in statements {
        result.aggregate = false;
        result.assigned.clear();
        let Some(e) = s.expr else { continue };
        match s.kind {
            StatementKind::Expression => {
                if e.kind == NodeKind::Ident {
                    let kind = evaluator.classify(&e.text);
                    if matches!(kind, IdentKind::Unit | IdentKind::Currency) {
                        result.value = Value::default(); // a bare "km" or "zł" shows nothing
                        continue;
                    }
                    result.aggregate = kind == IdentKind::Aggregate;
                } else if e.kind == NodeKind::CurrencyUnit {
                    result.value = Value::default();
                    continue;
                }
                result.value = evaluator.evaluate(&e);
            }
            StatementKind::Assignment => {
                result.aggregate = e.kind == NodeKind::Ident
                    && evaluator.classify(&e.text) == IdentKind::Aggregate;
                let v = evaluator.evaluate(&e);
                if !evaluator.failed() {
                    if v.is_none() {
                        result.error = CalcError::code(CalcErrorCode::ValueExpected);
                        result.value = Value::default();
                        return result;
                    }
                    assign(evaluator, &mut result, &s.name, v);
                }
            }
            StatementKind::FunctionDefinition => {
                let def = FunctionDef {
                    name: s.name.clone(),
                    params: s.params.clone(),
                    body: e,
                };
                assign(
                    evaluator,
                    &mut result,
                    &s.name,
                    Value::function(Arc::new(def)),
                );
            }
        }
        if evaluator.failed() {
            result.error = evaluator.error().clone();
            result.value = Value::default();
            result.assigned.clear();
            return result;
        }
    }
    result
}

fn assign(evaluator: &mut Evaluator<'_>, result: &mut RunResult, name: &str, value: Value) {
    if let Some(scope) = evaluator.env.scope.as_deref_mut() {
        scope.set(name, value.clone());
    }
    if let Some(assigned) = evaluator.env.assigned.as_deref_mut() {
        assigned.insert(name.to_string());
    }
    result.value = value;
    result.assigned = name.to_string();
}

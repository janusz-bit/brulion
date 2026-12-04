//! Values and variable scopes of the calc engine (`calc/value.h`).

use std::collections::HashMap;
use std::sync::Arc;

use brulion_dates::decimal_comma;

use crate::CalcLocale;
use crate::errors::boolean_word;
use crate::numbers::{
    Currency, NumberFormatOptions, format_money, format_number, format_unit_number,
};
use crate::parser::FunctionDef;
use crate::units::{Unit, superscript};
use crate::util::{to_nfc, utf16_len};

/// The longest text shown for one value (in UTF-16 units); longer output is cut with an ellipsis.
const MAX_DISPLAY_LENGTH: usize = 1000;

/// What a [`Value`] holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ValueType {
    #[default]
    None,
    Number,
    Bool,
    String,
    List,
    Function,
}

/// A calculation result: a number (with an optional unit, currency tag and percent flag), a
/// boolean, a string, a flat list (table ranges, `[1, 2]`) or a user-defined function.
///
/// Numbers are stored in SI base units with the unit they are displayed in. Percentages are
/// fractions with the percent flag ("15%" = 0.15). Currencies are tags, never converted. Copies
/// share their text, list and function.
#[derive(Debug, Clone, Default)]
pub struct Value {
    kind: ValueType,
    si: f64,
    boolean: bool,
    percent: bool,
    mixed_currency: bool,
    unit: Unit,
    currency: Currency,
    text: Arc<str>,
    /// The length of `text` in UTF-16 units, as `QString::size` gives it at no cost: string work
    /// is charged by it.
    text_units: usize,
    items: Option<Arc<Vec<Value>>>,
    function: Option<Arc<FunctionDef>>,
}

impl Value {
    fn numeric(si: f64, unit: Unit, currency: Currency, percent: bool) -> Self {
        Value {
            kind: ValueType::Number,
            si,
            unit,
            currency,
            percent,
            ..Value::default()
        }
    }

    /// A plain (dimensionless) number.
    pub fn number(value: f64) -> Self {
        Value::numeric(value, Unit::default(), Currency::default(), false)
    }

    /// A quantity: `si` in SI base units, displayed in `unit`.
    pub fn quantity(si: f64, unit: Unit) -> Self {
        Value::numeric(si, unit, Currency::default(), false)
    }

    /// A percentage given as a fraction (0.15 for 15%).
    pub fn percent(fraction: f64) -> Self {
        Value::numeric(fraction, Unit::default(), Currency::default(), true)
    }

    /// An amount of money.
    pub fn money(amount: f64, currency: Currency) -> Self {
        Value::numeric(amount, Unit::default(), currency, false)
    }

    pub fn boolean(value: bool) -> Self {
        Value {
            kind: ValueType::Bool,
            si: if value { 1.0 } else { 0.0 },
            boolean: value,
            ..Value::default()
        }
    }

    pub fn string(text: impl Into<Arc<str>>) -> Self {
        let text = text.into();
        let text_units = utf16_len(&text);
        Value {
            kind: ValueType::String,
            text,
            text_units,
            ..Value::default()
        }
    }

    /// A string whose length in UTF-16 units is known already.
    pub(crate) fn string_with_units(text: String, text_units: usize) -> Self {
        debug_assert_eq!(text_units, utf16_len(&text));
        Value {
            kind: ValueType::String,
            text: text.into(),
            text_units,
            ..Value::default()
        }
    }

    pub fn list(items: Vec<Value>) -> Self {
        Value {
            kind: ValueType::List,
            items: Some(Arc::new(items)),
            ..Value::default()
        }
    }

    pub(crate) fn function(def: Arc<FunctionDef>) -> Self {
        Value {
            kind: ValueType::Function,
            function: Some(def),
            ..Value::default()
        }
    }

    pub fn value_type(&self) -> ValueType {
        self.kind
    }
    pub fn is_none(&self) -> bool {
        self.kind == ValueType::None
    }
    pub fn is_number(&self) -> bool {
        self.kind == ValueType::Number
    }
    pub fn is_bool(&self) -> bool {
        self.kind == ValueType::Bool
    }
    pub fn is_string(&self) -> bool {
        self.kind == ValueType::String
    }
    pub fn is_list(&self) -> bool {
        self.kind == ValueType::List
    }
    pub fn is_function(&self) -> bool {
        self.kind == ValueType::Function
    }

    /// The number in SI base units (0 for non-numbers).
    pub fn si(&self) -> f64 {
        self.si
    }

    /// The number in its display unit (the fraction for percentages).
    pub fn magnitude(&self) -> f64 {
        if self.unit.is_empty() {
            self.si
        } else {
            self.si / self.unit.scale()
        }
    }

    pub fn unit(&self) -> &Unit {
        &self.unit
    }
    pub fn has_unit(&self) -> bool {
        !self.unit.is_empty()
    }
    /// The currency tag; invalid when none (or when operands had different currencies).
    pub fn currency(&self) -> &Currency {
        &self.currency
    }
    pub fn has_currency(&self) -> bool {
        self.currency.is_valid()
    }
    /// Operands with different currencies were combined (the result shows no currency).
    pub fn is_mixed_currency(&self) -> bool {
        self.mixed_currency
    }
    pub fn is_percent(&self) -> bool {
        self.percent
    }
    pub fn bool_value(&self) -> bool {
        self.boolean
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    /// The length of [`Value::text`] in UTF-16 units.
    pub fn text_units(&self) -> usize {
        self.text_units
    }
    /// The items of a list (empty for other values).
    pub fn items(&self) -> &[Value] {
        self.items.as_deref().map_or(&[], Vec::as_slice)
    }
    pub(crate) fn function_def(&self) -> Option<&Arc<FunctionDef>> {
        self.function.as_ref()
    }
    /// The name and parameters of a user-defined function.
    pub fn function_signature(&self) -> Option<(&str, &[String])> {
        self.function
            .as_deref()
            .map(|f| (f.name.as_str(), f.params.as_slice()))
    }

    pub fn set_si(&mut self, si: f64) {
        self.si = si;
    }
    pub fn set_unit(&mut self, unit: Unit) {
        self.unit = unit;
    }
    pub fn set_percent(&mut self, percent: bool) {
        self.percent = percent;
    }
    pub fn set_currency(&mut self, currency: Currency) {
        self.currency = currency;
        self.mixed_currency = false;
    }
    /// Marks as combined from different currencies (drops the tag).
    pub fn set_mixed_currency(&mut self) {
        self.currency = Currency::default();
        self.mixed_currency = true;
    }
    /// Copies the currency tag (or the mixed marker) of `other`.
    pub fn copy_currency(&mut self, other: &Value) {
        self.currency = other.currency.clone();
        self.mixed_currency = other.mixed_currency;
    }

    /// The display text: "12,5", "3,11 mi", "17 zł", "15%", "prawda", "[1; 2]", "f(x)"; "" for
    /// None.
    pub fn format(&self, locale: CalcLocale, options: NumberFormatOptions) -> String {
        match self.kind {
            ValueType::None => String::new(),
            ValueType::Number => truncated(format_quantity(self, locale, options)),
            ValueType::Bool => boolean_word(self.boolean, locale).to_string(),
            ValueType::String => truncated(self.text.to_string()),
            ValueType::List => truncated(format_list(self.items(), locale, options)),
            ValueType::Function => match &self.function {
                None => "ƒ".into(),
                Some(f) => format!("{}({})", f.name, f.params.join(", ")),
            },
        }
    }

    /// The numeric magnitude in the display unit (the fraction for percentages).
    pub fn numeric_value(&self) -> Option<f64> {
        self.is_number().then(|| self.magnitude())
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        if self.kind != other.kind {
            return false;
        }
        match self.kind {
            ValueType::None => true,
            ValueType::Number => {
                self.si == other.si
                    && self.unit == other.unit
                    && self.percent == other.percent
                    && self.currency == other.currency
                    && self.mixed_currency == other.mixed_currency
            }
            ValueType::Bool => self.boolean == other.boolean,
            ValueType::String => self.text == other.text,
            ValueType::List => self.items() == other.items(),
            ValueType::Function => match (&self.function, &other.function) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            },
        }
    }
}

fn truncated(s: String) -> String {
    if utf16_len(&s) <= MAX_DISPLAY_LENGTH {
        return s;
    }
    let mut units = 0;
    let mut out: String = s
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units < MAX_DISPLAY_LENGTH
        })
        .collect();
    out.push('\u{2026}');
    out
}

fn format_quantity(v: &Value, locale: CalcLocale, options: NumberFormatOptions) -> String {
    let magnitude = v.magnitude();
    let unit = v.unit();
    if v.is_percent() && unit.is_empty() {
        return format_number(magnitude * 100.0, locale, options) + "%";
    }
    if v.has_currency() && magnitude.is_finite() {
        let money = format_money(magnitude, v.currency(), locale, options);
        if unit.is_empty() {
            return money;
        }
        if let [f] = unit.factors()
            && f.power < 0
        {
            // 12 zł/kg
            let mut per = f.def.display_symbol(locale).to_string();
            if f.power != -1 {
                per.push_str(&superscript(-f.power));
            }
            return format!("{money}/{per}");
        }
        return format!("{money} {}", unit.to_string(locale));
    }
    if unit.is_empty() {
        return format_number(magnitude, locale, options);
    }
    // Quantities: at most two decimals ("3,11 mi"); the value keeps full precision.
    let number = format_unit_number(magnitude, locale, options);
    let unit_text = unit.to_string(locale);
    if unit_text.starts_with('°') {
        format!("{number}{unit_text}")
    } else {
        format!("{number} {unit_text}")
    }
}

fn format_list(items: &[Value], locale: CalcLocale, options: NumberFormatOptions) -> String {
    // English lists use ',' between items, so numbers inside are not grouped ("1000, 2500.5").
    let separator = if decimal_comma(locale) { "; " } else { ", " };
    let inner = NumberFormatOptions {
        grouping: locale != CalcLocale::English && options.grouping,
    };
    let mut out = String::from("[");
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push_str(separator);
        }
        out.push_str(&item.format(locale, inner));
        if utf16_len(&out) > MAX_DISPLAY_LENGTH {
            return out;
        }
    }
    out.push(']');
    out
}

/// The variables of a calculation (a calc block, a page, an inline expression). Names are
/// NFC-normalised Unicode identifiers ("ilość", "cena_netto"); `ans` is an ordinary variable.
/// Copies are cheap where the values share their text and lists.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scope {
    values: HashMap<String, Value>,
}

impl Scope {
    pub fn contains(&self, name: &str) -> bool {
        self.values.contains_key(to_nfc(name).as_ref())
    }

    /// The variable's value; `name` must already be NFC (no normalisation).
    pub fn find(&self, name: &str) -> Option<&Value> {
        self.values.get(name)
    }

    /// The variable's value, or a None value.
    pub fn value(&self, name: &str) -> Value {
        self.values
            .get(to_nfc(name).as_ref())
            .cloned()
            .unwrap_or_default()
    }

    pub fn set(&mut self, name: &str, value: Value) {
        self.values.insert(to_nfc(name).into_owned(), value);
    }

    pub fn remove(&mut self, name: &str) -> bool {
        self.values.remove(to_nfc(name).as_ref()).is_some()
    }

    pub fn clear(&mut self) {
        self.values.clear();
    }

    /// The variable names, sorted (by UTF-16 units, as `QStringList::sort`).
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.values.keys().cloned().collect();
        names.sort_by(|a, b| crate::util::utf16_cmp(a, b));
        names
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// The magnitude of a numeric variable in its display unit (the fraction for percentages).
    pub fn number(&self, name: &str) -> Option<f64> {
        self.values.get(to_nfc(name).as_ref())?.numeric_value()
    }

    /// The variable's display text ("" when unknown).
    pub fn formatted(&self, name: &str, locale: CalcLocale) -> String {
        self.value(name)
            .format(locale, NumberFormatOptions::default())
    }

    /// The previous result (`ans`), when there is one.
    pub fn ans(&self) -> Option<Value> {
        self.find("ans").cloned()
    }
}

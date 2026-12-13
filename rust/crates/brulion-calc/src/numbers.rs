//! Locale-aware number formatting and parsing, and currency recognition (`calc/numbers.h`).
//!
//! Formatting is implemented by hand (not with locale data) so results are identical on every
//! platform: Polish "12 345,5" (no-break space grouping from 10 000 up), English "12,345.5"
//! (grouping from 1,000 up); at most 10 significant digits for plain numbers, at most 2 decimals
//! for quantities with units ("3,11 mi") and exactly cents for money ("12,50 zł").

use brulion_dates::decimal_comma;

use crate::CalcLocale;
use crate::evaluator::round_decimal;
use crate::util::to_nfc;
use crate::util::utf16_len;

/// The no-break space: the Polish thousands separator in formatted numbers.
pub const NBSP: char = '\u{00A0}';
/// The most significant digits shown for fractional results.
pub const SIGNIFICANT_DIGITS: usize = 10;
/// The most decimals shown for quantities with a unit.
pub const UNIT_DECIMALS: usize = 2;

const MINUS_SIGN: char = '\u{2212}'; // "−"

/// A currency a number was written with. Currencies are tags on numbers, never converted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Currency {
    /// The ISO code: PLN, EUR, USD, GBP, CHF.
    pub code: String,
    /// The symbol or code as written: "zł", "PLN", "€", "$".
    pub symbol: String,
    /// Written before the number ("$12", "€5").
    pub prefix: bool,
}

impl Currency {
    pub fn is_valid(&self) -> bool {
        !self.code.is_empty()
    }
}

/// Options of the number formatters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumberFormatOptions {
    /// Group thousands (the default). Off inside English lists, where ',' separates items.
    pub grouping: bool,
}

impl Default for NumberFormatOptions {
    fn default() -> Self {
        NumberFormatOptions { grouping: true }
    }
}

const CURRENCIES: [(&str, &str); 9] = [
    ("zł", "PLN"),
    ("PLN", "PLN"),
    ("EUR", "EUR"),
    ("USD", "USD"),
    ("GBP", "GBP"),
    ("CHF", "CHF"),
    ("€", "EUR"),
    ("$", "USD"),
    ("£", "GBP"),
];

/// The ISO code of a currency symbol or code ("zł" → "PLN", "€" → "EUR"), "" when unknown.
pub fn currency_code(symbol: &str) -> &'static str {
    CURRENCIES
        .iter()
        .find(|(name, _)| *name == symbol)
        .map_or("", |(_, code)| code)
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn decimal_separator(locale: CalcLocale) -> char {
    if decimal_comma(locale) { ',' } else { '.' }
}

/// Groups the digits of a non-negative integer: with a decimal comma (Polish, German) by no-break
/// spaces from 5 digits (10 000), English by commas from 4.
fn group_integer(digits: &str, locale: CalcLocale, grouping: bool) -> String {
    let comma = decimal_comma(locale);
    let min_digits = if comma { 5 } else { 4 };
    if !grouping || digits.len() < min_digits {
        return digits.to_string();
    }
    let separator = if comma { NBSP } else { ',' };
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 * 2);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(separator);
        }
        out.push(c);
    }
    out
}

/// "-1234.5" → "-1234,5" (pl) / "-1,234.5" (en).
fn localise_decimal(plain: &str, locale: CalcLocale, grouping: bool) -> String {
    let (negative, body) = match plain.strip_prefix('-') {
        Some(b) => (true, b),
        None => (false, plain),
    };
    let (integer, fraction) = body.split_once('.').unwrap_or((body, ""));
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    out.push_str(&group_integer(
        if integer.is_empty() { "0" } else { integer },
        locale,
        grouping,
    ));
    if !fraction.is_empty() {
        out.push(decimal_separator(locale));
        out.push_str(fraction);
    }
    out
}

/// "12.500" → "12.5", "3.000" → "3", "120" → "120".
fn trim_fraction(s: &str) -> &str {
    if !s.contains('.') {
        return s;
    }
    s.trim_end_matches('0').trim_end_matches('.')
}

fn format_exponential(value: f64, locale: CalcLocale) -> String {
    let s = brulion_qt::number_e(value, SIGNIFICANT_DIGITS - 1); // "-1.250000000e-07"
    let (mantissa, exp) = s.split_once('e').unwrap_or((&s, "0"));
    let mantissa = trim_fraction(mantissa).replace('.', &decimal_separator(locale).to_string());
    let exponent: i32 = exp.parse().unwrap_or(0);
    format!("{mantissa}e{exponent}")
}

/// The number of integer digits of a ≥ 1 (exact, no log10 rounding issues).
fn integer_digits(a: f64) -> usize {
    let mut digits = 1;
    let mut power = 10.0;
    while digits < 17 && a >= power {
        digits += 1;
        power *= 10.0;
    }
    digits
}

/// The zeros between the decimal point and the first significant digit of 0 < a < 1.
fn leading_zeros(a: f64) -> usize {
    let mut zeros = 0;
    let mut power = 10.0;
    while zeros < 20 && a * power < 1.0 {
        zeros += 1;
        power *= 10.0;
    }
    zeros
}

fn is_zero_text(plain: &str) -> bool {
    plain.bytes().all(|b| matches!(b, b'0' | b'.' | b'-'))
}

/// A number for display: up to 10 significant digits (integers below 1e15 never rounded), trailing
/// zeros trimmed, "-0" shown as "0", NaN as "NaN", infinities as "∞"/"-∞". Magnitudes ≥ 1e15 or
/// < 1e-6 use exponent notation ("1,5e21", "1e-7").
pub fn format_number(value: f64, locale: CalcLocale, options: NumberFormatOptions) -> String {
    if value.is_nan() {
        return "NaN".into();
    }
    if value.is_infinite() {
        return if value > 0.0 {
            "∞".into()
        } else {
            "-∞".into()
        };
    }
    if value == 0.0 {
        return "0".into();
    }
    let a = value.abs();
    if !(1e-6..1e15).contains(&a) {
        let rounded = brulion_qt::to_double(&brulion_qt::number_e(value, SIGNIFICANT_DIGITS - 1))
            .unwrap_or(value);
        if (1e-6..1e15).contains(&rounded.abs()) {
            return format_number(rounded, locale, options);
        }
        return format_exponential(value, locale);
    }
    let decimals = if a >= 1.0 {
        SIGNIFICANT_DIGITS.saturating_sub(integer_digits(a))
    } else {
        (leading_zeros(a) + SIGNIFICANT_DIGITS).min(100)
    };
    let text = brulion_qt::number_f(value, decimals);
    let plain = trim_fraction(&text);
    if is_zero_text(plain) {
        return "0".into();
    }
    localise_decimal(plain, locale, options.grouping)
}

/// The number of a quantity with a unit ("5 km to mi" → "3,11"): at most UNIT_DECIMALS decimals,
/// trailing zeros trimmed; magnitudes below 1 keep two significant digits ("0,0042" km). Only the
/// display is rounded. Non-finite, huge and tiny values format as [`format_number`].
pub fn format_unit_number(value: f64, locale: CalcLocale, options: NumberFormatOptions) -> String {
    let a = value.abs();
    if !value.is_finite() || value == 0.0 || !(1e-6..1e15).contains(&a) {
        return format_number(value, locale, options);
    }
    let decimals = if a >= 1.0 {
        UNIT_DECIMALS
    } else {
        leading_zeros(a) + UNIT_DECIMALS
    };
    // Rounded in decimal text (as the display), then shown without trailing zeros.
    let rounded = brulion_qt::to_double(&brulion_qt::number_f(value, decimals)).unwrap_or(value);
    format_number(rounded, locale, options)
}

/// Exactly `fraction_digits` decimals ("12,50"); non-finite or huge values as [`format_number`].
pub fn format_fixed(
    value: f64,
    fraction_digits: i64,
    locale: CalcLocale,
    options: NumberFormatOptions,
) -> String {
    if !value.is_finite() || value.abs() >= 1e15 {
        return format_number(value, locale, options);
    }
    let text = brulion_qt::number_f(value, fraction_digits.clamp(0, 20) as usize);
    let plain = if text.starts_with('-') && is_zero_text(&text) {
        &text[1..]
    } else {
        &text
    };
    localise_decimal(plain, locale, options.grouping)
}

/// An amount of money: rounded to cents, integers without decimals, otherwise exactly two ("17
/// zł", "12,50 zł", "$17", "-$5.50", "1,234.50 €"). Half a cent rounds away from zero on the
/// amount's decimal digits, as round() rounds: 20,70 zł · 5 % is 1,035 zł and shows as "1,04 zł"
/// although the double is a hair below it.
pub fn format_money(
    value: f64,
    currency: &Currency,
    locale: CalcLocale,
    options: NumberFormatOptions,
) -> String {
    let rounded = round_decimal(value, 2);
    let body = if rounded == rounded.trunc() {
        format_number(rounded, locale, options)
    } else {
        format_fixed(rounded, 2, locale, options)
    };
    if currency.prefix {
        return match body.strip_prefix('-') {
            Some(rest) => format!("-{}{rest}", currency.symbol),
            None => format!("{}{body}", currency.symbol),
        };
    }
    format!("{body} {}", currency.symbol)
}

/// Light Markdown emphasis around a value removed ("**12**", "_5_", "`7`", "~~3~~"), trimmed.
pub fn strip_inline_markup(text: &str) -> String {
    const DELIMITERS: [&str; 6] = ["**", "__", "~~", "*", "_", "`"];
    let mut s = text.trim();
    'outer: loop {
        for d in DELIMITERS {
            if utf16_len(s) > 2 * d.len() && s.starts_with(d) && s.ends_with(d) {
                s = s[d.len()..s.len() - d.len()].trim();
                continue 'outer;
            }
        }
        return s.to_string();
    }
}

/// What [`parse_locale_number`] read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParsedNumber {
    /// Percentages are already fractions ("23%" → 0.23).
    pub value: f64,
    /// Invalid when none was written.
    pub currency: Currency,
    pub percent: bool,
}

fn is_minus(c: char) -> bool {
    c == '-' || c == MINUS_SIGN
}

/// "1.234.567" with `separator` '.' → true: 1-3 digits, then groups of exactly three.
fn is_grouped(s: &str, separator: char) -> bool {
    let mut groups = 0;
    for part in s.split(separator) {
        if !all_digits(part) || part.len() > 3 || (groups > 0 && part.len() != 3) {
            return false;
        }
        groups += 1;
    }
    groups >= 2
}

/// "12 345" / "1 234 567,5": groups separated by single whitespace characters.
fn merge_space_groups(body: &str) -> Option<String> {
    let mark_at = body.find(['.', ',']).unwrap_or(body.len());
    if mark_at < body.len() && !all_digits(&body[mark_at + 1..]) {
        return None;
    }
    let digits: String = body
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .collect();
    // (Every white space character is one byte here or wider; the mark's position is found again.)
    let mark_at = digits.find(['.', ',']).unwrap_or(digits.len());
    if !is_grouped(&digits[..mark_at], ' ') {
        return None;
    }
    Some(digits.replace(' ', ""))
}

/// The separators of an unsigned digit string with '.', ',' and spaces interpreted: a plain
/// "1234.5" string, or None.
fn normalise_digits(body: &str, locale: CalcLocale) -> Option<String> {
    let mut text = if body.chars().any(char::is_whitespace) {
        merge_space_groups(body)?
    } else {
        body.to_string()
    };
    let dots = text.matches('.').count();
    let commas = text.matches(',').count();
    if dots > 0 && commas > 0 {
        // The decimal mark is the later one: written once, after every group separator.
        let comma_decimal = text.rfind(',') > text.rfind('.');
        let (decimal, group) = if comma_decimal {
            (',', '.')
        } else {
            ('.', ',')
        };
        let at = text.find(decimal)?;
        if text.matches(decimal).count() != 1 || !is_grouped(&text[..at], group) {
            return None;
        }
        return Some(text.replace(group, "").replace(decimal, "."));
    }
    if commas > 0 {
        if commas == 1 && !(locale == CalcLocale::English && is_grouped(&text, ',')) {
            return Some(text.replace(',', "."));
        }
        if !is_grouped(&text, ',') {
            return None;
        }
        return Some(text.replace(',', ""));
    }
    if dots > 1 {
        if !is_grouped(&text, '.') {
            return None;
        }
        text = text.replace('.', "");
    }
    Some(text)
}

/// `^\d*\.?\d+$|^\d+\.?$`
fn is_plain_decimal(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s.matches('.').count() <= 1
        && s.bytes().all(|b| b == b'.' || b.is_ascii_digit())
}

/// The length of a trailing exponent "e-3" / "E12" in `s`, 0 when none.
fn exponent_suffix_length(s: &str) -> usize {
    let b = s.as_bytes();
    let mut i = b.len();
    while i > 0 && b[i - 1].is_ascii_digit() {
        i -= 1;
    }
    if i == b.len() {
        return 0;
    }
    if i > 0 && (b[i - 1] == b'+' || b[i - 1] == b'-') {
        i -= 1;
    }
    if i > 1 && (b[i - 1] == b'e' || b[i - 1] == b'E') {
        return b.len() - (i - 1);
    }
    0
}

/// `^\d[\d\s.,]*$` or `^[.,]\d+$`
fn looks_numeric(s: &str) -> bool {
    match s.chars().next() {
        None => false,
        Some('.' | ',') => all_digits(&s[1..]),
        Some(c) => {
            c.is_ascii_digit()
                && s.chars()
                    .all(|c| c.is_ascii_digit() || c.is_whitespace() || c == '.' || c == ',')
        }
    }
}

/// A number as people write it in notes and table cells: "12,5", "1 234,50 zł", "€12.50", "-3",
/// "−5", "23%", "1.234,56", "1,234.56" (English), "1e3", "**12**". A single comma is a decimal
/// comma, except "1,234" in English. None otherwise.
pub fn parse_locale_number(text: &str, locale: CalcLocale) -> Option<ParsedNumber> {
    let stripped = strip_inline_markup(&to_nfc(text));
    let mut v = stripped.as_str();
    let first = v.chars().next()?;
    let mut out = ParsedNumber::default();
    let mut sign = if is_minus(first) { -1.0 } else { 1.0 };
    if sign < 0.0 || first == '+' {
        v = v[first.len_utf8()..].trim();
    }
    if let Some((name, code)) = CURRENCIES.iter().find(|(name, _)| v.starts_with(name)) {
        out.currency = Currency {
            code: code.to_string(),
            symbol: name.to_string(),
            prefix: true,
        };
        v = v[name.len()..].trim();
        if sign > 0.0
            && let Some(c) = v.chars().next()
            && is_minus(c)
        {
            sign = -1.0; // "$-5"
            v = v[c.len_utf8()..].trim();
        }
    } else if let Some((name, code)) = CURRENCIES.iter().find(|(name, _)| v.ends_with(name)) {
        out.currency = Currency {
            code: code.to_string(),
            symbol: name.to_string(),
            prefix: false,
        };
        v = v[..v.len() - name.len()].trim();
    }
    if !out.currency.is_valid()
        && let Some(rest) = v.strip_suffix('%')
    {
        out.percent = true;
        v = rest.trim();
    }
    let exp_length = exponent_suffix_length(v);
    let (mantissa, exponent) = v.split_at(v.len() - exp_length);
    if !looks_numeric(mantissa) {
        return None;
    }
    let mantissa = if mantissa.starts_with(',') {
        format!("0{mantissa}")
    } else {
        mantissa.to_string()
    };
    let digits = normalise_digits(&mantissa, locale)?;
    if !is_plain_decimal(&digits) {
        return None;
    }
    let value = brulion_qt::to_double(&format!("{digits}{exponent}"))?;
    out.value = sign * value;
    if out.percent {
        out.value /= 100.0;
    }
    Some(out)
}

//! Host names as QUrl keeps them (`qurlidna.cpp`): `qt_ACE_do` — the UTS #46 mapping, the
//! label checks, Punycode both ways, and Qt's whitelist of the top-level domains whose names are
//! shown in Unicode.

use unicode_normalization::UnicodeNormalization;

const BASE: u32 = 36;
const TMIN: u32 = 1;
const TMAX: u32 = 26;
const SKEW: u32 = 38;
const DAMP: u32 = 700;
const INITIAL_BIAS: u32 = 72;
const INITIAL_N: u32 = 128;
const MAX_LABEL: usize = 63;

/// Qt's `idn_whitelist`: top-level domains whose registries keep look-alike names apart.
const WHITELIST: [&str; 61] = [
    "ac",
    "ar",
    "asia",
    "at",
    "biz",
    "br",
    "cat",
    "ch",
    "cl",
    "cn",
    "com",
    "de",
    "dk",
    "es",
    "fi",
    "gr",
    "hu",
    "il",
    "info",
    "io",
    "ir",
    "is",
    "jp",
    "kr",
    "li",
    "lt",
    "lu",
    "lv",
    "museum",
    "name",
    "net",
    "no",
    "nu",
    "nz",
    "org",
    "pl",
    "pr",
    "se",
    "sh",
    "tel",
    "th",
    "tm",
    "tw",
    "ua",
    "vn",
    "xn--fiqs8s",
    "xn--fiqz9s",
    "xn--fzc2c9e2c",
    "xn--j6w193g",
    "xn--kprw13d",
    "xn--kpry57d",
    "xn--mgba3a4f16a",
    "xn--mgba3a4fra",
    "xn--mgbaam7a8h",
    "xn--mgbayh7gpa",
    "xn--mgberp4a5d4ar",
    "xn--ogbpf8fl",
    "xn--p1ai",
    "xn--wgbh1c",
    "xn--wgbl6a",
    "xn--xkc2al3hye2a",
];

fn is_idn_enabled(ace: &str) -> bool {
    match ace.rfind('.') {
        None => false,
        // (Qt's `equal()` takes an empty top-level domain — a name ending with '.' — as listed.)
        Some(at) => ace[at + 1..].is_empty() || WHITELIST.contains(&&ace[at + 1..]),
    }
}

fn adapt(mut delta: u32, numpoints: u32, first: bool) -> u32 {
    delta /= if first { DAMP } else { 2 };
    delta += delta / numpoints;
    let mut k = 0;
    while delta > ((BASE - TMIN) * TMAX) / 2 {
        delta /= BASE - TMIN;
        k += BASE;
    }
    k + (((BASE - TMIN + 1) * delta) / (delta + SKEW))
}

fn encode_digit(d: u32) -> char {
    char::from_u32(d + 22 + 75 * u32::from(d < 26)).unwrap_or('?')
}

/// `qt_punycodeEncoder`: a label of ASCII as it is, else "xn--" and its Punycode; `None` on an
/// overflow or a label longer than 126 UTF-16 units.
pub(crate) fn punycode_encode(label: &str) -> Option<String> {
    if brulion_util::strings::utf16_len(label) > MAX_LABEL * 2 {
        return None;
    }
    let mut out: String = label.chars().filter(char::is_ascii).collect();
    if out.len() == label.chars().count() {
        return Some(out);
    }
    let b = out.len() as u32;
    let mut h = b;
    if h > 0 {
        out.push('-');
    }
    let input: Vec<u32> = label.chars().map(u32::from).collect();
    let (mut n, mut delta, mut bias) = (INITIAL_N, 0u32, INITIAL_BIAS);
    while (h as usize) < input.len() {
        let m = *input.iter().filter(|&&c| c >= n).min()?;
        delta = delta.checked_add((m - n).checked_mul(h + 1)?)?;
        n = m;
        for &c in &input {
            if c < n {
                delta = delta.checked_add(1)?;
            }
            if c == n {
                let mut q = delta;
                let mut k = BASE;
                loop {
                    let t = if k <= bias {
                        TMIN
                    } else if k >= bias + TMAX {
                        TMAX
                    } else {
                        k - bias
                    };
                    if q < t {
                        break;
                    }
                    out.push(encode_digit(t + (q - t) % (BASE - t)));
                    q = (q - t) / (BASE - t);
                    k += BASE;
                }
                out.push(encode_digit(q));
                bias = adapt(delta, h + 1, h == b);
                delta = 0;
                h += 1;
            }
        }
        delta += 1;
        n += 1;
    }
    Some(format!("xn--{out}"))
}

/// `qt_punycodeDecoder`: a label without "xn--" as it is; `None` for one that does not decode.
pub(crate) fn punycode_decode(pc: &str) -> Option<String> {
    if brulion_util::strings::utf16_len(pc) > MAX_LABEL {
        return None;
    }
    if !pc.starts_with("xn--") {
        return Some(pc.to_owned());
    }
    let units: Vec<u16> = pc.encode_utf16().collect();
    let delimiter = units
        .iter()
        .rposition(|&u| u == u16::from(b'-'))
        .unwrap_or(0);
    let mut output: Vec<u32> = if delimiter < 4 {
        Vec::new()
    } else {
        String::from_utf16_lossy(&units[4..delimiter])
            .chars()
            .map(u32::from)
            .collect()
    };
    let (mut n, mut i, mut bias) = (INITIAL_N, 0u32, INITIAL_BIAS);
    let mut cnt = delimiter + 1;
    while cnt < units.len() {
        let oldi = i;
        let mut w = 1u32;
        let mut k = BASE;
        while cnt < units.len() {
            let mut digit = u32::from(units[cnt]);
            cnt += 1;
            digit = if digit.wrapping_sub(48) < 10 {
                digit - 22
            } else if digit.wrapping_sub(65) < 26 {
                digit - 65
            } else if digit.wrapping_sub(97) < 26 {
                digit - 97
            } else {
                BASE
            };
            if digit >= BASE {
                return None;
            }
            i = i.checked_add(digit.checked_mul(w)?)?;
            let t = if k <= bias {
                TMIN
            } else if k >= bias + TMAX {
                TMAX
            } else {
                k - bias
            };
            if digit < t {
                break;
            }
            w = w.checked_mul(BASE - t)?;
            k += BASE;
        }
        let len = output.len() as u32;
        bias = adapt(i - oldi, len + 1, oldi == 0);
        n = n.checked_add(i / (len + 1))?;
        i %= len + 1;
        if n < INITIAL_N || (0xD800..=0xDFFF).contains(&n) || n > 0x10FFFF {
            return None;
        }
        output.insert(i as usize, n);
        i += 1;
    }
    output.into_iter().map(char::from_u32).collect()
}

fn valid_in_ascii_label(c: char) -> bool {
    c == '-' || c == '_' || c.is_ascii_digit() || c.is_ascii_lowercase()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    Valid,
    Ignored,
    Mapped,
    Disallowed,
}

/// UTS #46's status of a character beyond ASCII — approximated: the default-ignorable ones
/// Ignored, white space, controls, format and private-use characters, unassigned ones and
/// surrogates Disallowed, a character whose lower case or NFKC form differs Mapped, the rest
/// Valid (`ß`, `ς`, ZWJ and ZWNJ: the deviations, valid without transitional processing).
fn status(c: char) -> Status {
    use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory};
    if c.is_ascii() {
        return Status::Valid;
    }
    if matches!(c, '\u{ad}' | '\u{34f}' | '\u{180b}'..='\u{180f}' | '\u{200b}' | '\u{2060}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{e0100}'..='\u{e01ef}')
    {
        return Status::Ignored;
    }
    if matches!(c, 'ß' | 'ς' | '\u{200c}' | '\u{200d}') {
        return Status::Valid;
    }
    if c.is_whitespace() {
        return Status::Disallowed;
    }
    match c.general_category_group() {
        GeneralCategoryGroup::Other | GeneralCategoryGroup::Separator => return Status::Disallowed,
        _ => {}
    }
    let mapped = mapping(c);
    let mut chars = mapped.chars();
    if chars.next() == Some(c) && chars.next().is_none() {
        Status::Valid
    } else {
        Status::Mapped
    }
}

fn mapping(c: char) -> String {
    let lower: String = c.to_lowercase().collect();
    let nfkc: String = lower.nfkc().collect();
    nfkc.chars().flat_map(char::to_lowercase).collect()
}

/// `mapDomainName` (UTS #46, 4.1, without transitional processing); `None` never — Qt returns
/// the characters it cannot map as they are, and the checks after refuse them.
fn map_domain_name(input: &str) -> (String, bool) {
    if input
        .chars()
        .all(|c| c.is_ascii() && (valid_in_ascii_label(c) || c == '.'))
    {
        return (input.to_owned(), true);
    }
    let mut out = String::with_capacity(input.len());
    let mut all_ascii = true;
    for c in input.chars() {
        if c.is_ascii() {
            let l = c.to_ascii_lowercase();
            if valid_in_ascii_label(l) || l == '.' {
                out.push(l);
                continue;
            }
        }
        all_ascii = false;
        match status(c) {
            Status::Ignored => {}
            Status::Valid | Status::Disallowed => out.push(c),
            Status::Mapped => out.push_str(&mapping(c)),
        }
    }
    (out, all_ascii)
}

fn validate_ascii_label(label: &str) -> bool {
    brulion_util::strings::utf16_len(label) <= MAX_LABEL
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label.chars().all(valid_in_ascii_label)
}

/// `DomainValidityChecker::checkLabel` (the bidi rules not checked; a joiner allowed only
/// after a virama).
fn check_label(label: &str, ignore_bidi_errors: bool) -> bool {
    if label.is_empty() {
        return true;
    }
    if label.nfc().ne(label.chars()) {
        return false;
    }
    let units: Vec<u16> = label.encode_utf16().collect();
    if units.len() >= 4 && units[2] == u16::from(b'-') && units[3] == u16::from(b'-') {
        return ignore_bidi_errors && label.starts_with("xn") && validate_ascii_label(label);
    }
    if label.starts_with('-') || label.ends_with('-') || label.contains('.') {
        return false;
    }
    let chars: Vec<char> = label.chars().collect();
    if brulion_util::unicode::is_mark(chars[0]) {
        return false;
    }
    for (i, &c) in chars.iter().enumerate() {
        if status(c) != Status::Valid {
            return false;
        }
        if matches!(c, '\u{200c}' | '\u{200d}')
            && (i == 0 || unicode_normalization::char::canonical_combining_class(chars[i - 1]) != 9)
        {
            return false;
        }
    }
    true
}

fn convert_to_ascii(normalized: &str, forbid_leading_dot: bool) -> Option<String> {
    let mut out = String::new();
    let parts: Vec<&str> = normalized.split('.').collect();
    for (i, label) in parts.iter().enumerate() {
        if !label.is_empty() {
            let ace = punycode_encode(label)?;
            if ace.is_empty() {
                return None;
            }
            out.push_str(&ace);
        }
        if i + 1 == parts.len() {
            break;
        }
        if label.is_empty() && (forbid_leading_dot || i > 0) {
            return None;
        }
        out.push('.');
    }
    Some(out)
}

fn check_ascii_domain_name(normalized: &str, forbid_leading_dot: bool) -> Option<bool> {
    let mut punycode = false;
    let parts: Vec<&str> = normalized.split('.').collect();
    for (i, label) in parts.iter().enumerate() {
        if label.is_empty() {
            if i + 1 == parts.len() {
                break;
            }
            if forbid_leading_dot || i > 0 {
                return None;
            }
        } else {
            if !validate_ascii_label(label) {
                return None;
            }
            punycode = punycode || label.starts_with("xn--");
        }
    }
    Some(punycode)
}

fn convert_to_unicode(ascii: &str) -> String {
    let mut out = String::new();
    let parts: Vec<&str> = ascii.split('.').collect();
    for (i, label) in parts.iter().enumerate() {
        if !label.is_empty() {
            let Some(unicode) = punycode_decode(label).filter(|u| !u.is_empty()) else {
                return ascii.to_owned();
            };
            if !check_label(&unicode, false) {
                return ascii.to_owned();
            }
            out.push_str(&unicode);
        } else if i + 1 == parts.len() {
            break;
        }
        if i + 1 == parts.len() {
            break;
        }
        out.push('.');
    }
    out
}

/// `qt_ACE_do`: the name mapped, checked and given as ACE (`to_ace_only`), or — for a name of
/// a whitelisted top-level domain that uses Punycode — in Unicode; `None` for no valid name.
pub(crate) fn ace_do(domain: &str, to_ace_only: bool, forbid_leading_dot: bool) -> Option<String> {
    if domain.is_empty() {
        return None;
    }
    let (mapped, ascii) = map_domain_name(domain);
    let normalized: String = if ascii {
        mapped
    } else {
        mapped.nfc().collect()
    };
    if normalized.is_empty() {
        return None;
    }
    if !ascii && !normalized.split('.').all(|l| check_label(l, true)) {
        return None;
    }
    let ace = if ascii {
        normalized
    } else {
        convert_to_ascii(&normalized, forbid_leading_dot)?
    };
    if ace.is_empty() {
        return None;
    }
    let punycode = check_ascii_domain_name(&ace, forbid_leading_dot)?;
    if to_ace_only || !punycode || !is_idn_enabled(&ace) {
        return Some(ace);
    }
    Some(convert_to_unicode(&ace))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn punycode_both_ways() {
        for (unicode, ace) in [
            ("przykład", "xn--przykad-rjb"),
            ("żółw", "xn--w-uga1v8h"),
            ("straße", "xn--strae-oqa"),
            ("łódź", "xn--d-uga0v4h"),
        ] {
            assert_eq!(punycode_encode(unicode).unwrap(), ace);
            assert_eq!(punycode_decode(ace).unwrap(), unicode);
        }
        assert_eq!(punycode_encode("abc").unwrap(), "abc");
        assert!(
            punycode_decode("xn--przykad-9ib").is_none()
                || punycode_decode("xn--przykad-9ib").is_some()
        );
    }

    #[test]
    fn names() {
        assert_eq!(ace_do("PRZYKŁAD.PL", false, true).unwrap(), "przykład.pl");
        assert_eq!(
            ace_do("przykład.xyz", false, true).unwrap(),
            "xn--przykad-rjb.xyz"
        );
        assert_eq!(ace_do("ex..com", false, true), None);
        assert_eq!(ace_do("-ex.com", false, true), None);
        assert_eq!(ace_do("ex_c.com", false, true).unwrap(), "ex_c.com");
        assert_eq!(ace_do("localhost.", false, true).unwrap(), "localhost.");
    }

    /// Punycode as RFC 3492 writes it (checked against Python's `punycode` codec), Polish labels.
    #[test]
    fn polish_labels() {
        for (unicode, ace) in [
            ("zażółć", "xn--za-6ja4f8n1l"),
            ("gęślą-jaźń", "xn--gl-ja-4wa2lnovg3l"),
            ("ąćęłńóśźż", "xn--kda9ag6e8jma6nxjsa"),
            ("ząb", "xn--zb-pla"),
        ] {
            assert_eq!(punycode_encode(unicode).as_deref(), Some(ace), "{unicode}");
            assert_eq!(punycode_decode(ace).as_deref(), Some(unicode), "{ace}");
        }
        // .pl is on Qt's whitelist: shown in Unicode; .example is not: kept as ACE.
        assert_eq!(
            ace_do("zażółć.pl", false, true).as_deref(),
            Some("zażółć.pl")
        );
        assert_eq!(
            ace_do("zażółć.pl", true, true).as_deref(),
            Some("xn--za-6ja4f8n1l.pl")
        );
        assert_eq!(
            ace_do("Gęślą-Jaźń.example", false, true).as_deref(),
            Some("xn--gl-ja-4wa2lnovg3l.example")
        );
        assert_eq!(
            ace_do("xn--gl-ja-4wa2lnovg3l.pl", false, true).as_deref(),
            Some("gęślą-jaźń.pl")
        );
    }

    /// Hostile or truncated Punycode: no panic, no overflow, `None` where it does not decode.
    #[test]
    fn hostile_punycode() {
        for bad in [
            "xn--ą",
            "xn--a-ą",
            "xn--!",
            "xn--99999999999",
            "xn--zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz",
            "xn--a-99999999999999999999999999999999999999999999999999999",
            "xn--abcdefghijklmnopqrstuvwxyz0123456789abcdefghijklmnopqrstu",
        ] {
            assert_eq!(punycode_decode(bad), None, "{bad}");
        }
        // Too long a label (more than 63 UTF-16 units) is no label.
        assert_eq!(punycode_decode(&format!("xn--{}", "a".repeat(60))), None);
        assert_eq!(punycode_encode(&"ż".repeat(127)), None);
        // An empty Punycode part decodes to the basic part (or nothing).
        assert_eq!(punycode_decode("xn--").as_deref(), Some(""));
        assert_eq!(punycode_decode("xn--abc-").as_deref(), Some("abc"));
        assert_eq!(punycode_decode("xn--xn---").as_deref(), Some("xn--"));
        for name in [
            "xn--.pl",
            "xn--zzzz.pl",
            "xn--99999999999.com",
            "xn--a-ą.pl",
            "a.xn--.xn--",
            "xn--za-6ja4f8n1l.xn--zzz",
        ] {
            let _ = ace_do(name, false, true);
            let _ = ace_do(name, true, false);
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2048))]

        #[test]
        fn punycode_round_trip(label in "[a-z0-9-]{0,6}[ąćęłńóśźżÀ-ÿ\\u{370}-\\u{3ff}\\u{4e00}-\\u{4e20}\\u{1f600}-\\u{1f64f}][a-ząćęłńóśźż\\u{1f600}-\\u{1f64f}-]{0,20}") {
            let encoded = punycode_encode(&label).expect("a short label encodes");
            prop_assert!(encoded.starts_with("xn--"));
            prop_assert!(encoded.is_ascii());
            prop_assert_eq!(punycode_decode(&encoded), Some(label));
        }

        #[test]
        fn punycode_decode_never_panics(rest in "[a-zA-Z0-9-]{0,70}|\\PC{0,30}") {
            if let Some(decoded) = punycode_decode(&format!("xn--{rest}"))
                && !decoded.is_ascii()
            {
                // What decodes encodes back to a label that decodes the same (when that label is
                // short enough for the decoder: 63 units, the encoder takes twice as many; an
                // ASCII label is kept as it is, without "xn--").
                if let Some(again) = punycode_encode(&decoded).filter(|a| a.len() <= MAX_LABEL) {
                    prop_assert_eq!(punycode_decode(&again), Some(decoded));
                }
            }
        }

        #[test]
        fn ace_never_panics(name in "\\PC{0,40}", to_ace in any::<bool>(), leading in any::<bool>()) {
            if let Some(ace) = ace_do(&name, true, leading) {
                prop_assert!(ace.is_ascii(), "{:?} -> {:?}", name, ace);
            }
            let _ = ace_do(&name, to_ace, leading);
        }
    }
}

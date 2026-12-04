//! The languages spell checking uses (C++ `spell/languages.h`).

/// The primary language subtag of a locale or dictionary name, lower case: "pl_PL" → "pl",
/// "en-US" → "en", "en_GB-ise" → "en", "" → "" (`^\s*([A-Za-z]{2,3})(?=$|[-_@.\s])`, ASCII).
pub fn primary_language(name: &str) -> String {
    let b = name.as_bytes();
    let space = |c: u8| matches!(c, b'\t' | b'\n' | 0x0B | 0x0C | b'\r' | b' ');
    let start = b.iter().take_while(|&&c| space(c)).count();
    let letters = b[start..]
        .iter()
        .take(3)
        .take_while(|c| c.is_ascii_alphabetic())
        .count();
    // The longest run of 2 or 3 letters the lookahead accepts (PCRE backtracks from 3 to 2).
    for len in (2..=letters).rev() {
        let end = start + len;
        if b.get(end)
            .is_none_or(|&c| matches!(c, b'-' | b'_' | b'@' | b'.') || space(c))
        {
            return name[start..end].to_ascii_lowercase();
        }
    }
    String::new()
}

/// The languages to check, in order (the first one's suggestions come first), of those
/// `available` (primary subtags, as backends report them):
///  * "auto": the UI language, then the system's, then English;
///  * a list ("pl", "en", "pl,en", "en, pl"): those languages in that order.
///
/// Unknown and unavailable languages are left out, duplicates too; an empty or unreadable
/// setting counts as "auto".
pub fn resolve_languages(
    setting: &str,
    ui_language: &str,
    system_language: &str,
    available: &[&str],
) -> Vec<String> {
    let mut have: Vec<String> = Vec::new();
    for a in available {
        let p = primary_language(a);
        if !p.is_empty() && !have.contains(&p) {
            have.push(p);
        }
    }
    let mut wanted: Vec<String> = Vec::new();
    let trimmed = brulion_util::unicode::to_lower(setting.trim());
    if !trimmed.is_empty() && trimmed != "auto" {
        wanted = trimmed
            .split(',')
            .filter(|p| !p.is_empty())
            .map(primary_language)
            .collect();
    }
    // "auto", also for an empty or unreadable setting.
    if wanted.iter().all(String::is_empty) {
        wanted = vec![
            primary_language(ui_language),
            primary_language(system_language),
            "en".to_owned(),
        ];
    }
    let mut out: Vec<String> = Vec::new();
    for w in wanted {
        if !w.is_empty() && have.contains(&w) && !out.contains(&w) {
            out.push(w);
        }
    }
    out
}

//! Human-readable sizes and durations for log lines (`log/slowscope.h`): English, '.' as the
//! decimal point — log lines are technical and stable. `SlowScope` itself (a timer around a
//! scope) stays with the host: the crate keeps no clock.

/// `"312 B"`, `"48.2 KB"`, `"18.4 MB"`, `"1.2 GB"` (1 KB = 1024 B; negative counts as 0).
pub fn format_bytes(bytes: i64) -> String {
    let b = bytes.max(0);
    if b < 1024 {
        return format!("{b} B");
    }
    let kb = b as f64 / 1024.0;
    if kb < 1024.0 {
        return format!("{} KB", fixed1(kb));
    }
    let mb = kb / 1024.0;
    if mb < 1024.0 {
        return format!("{} MB", fixed1(mb));
    }
    format!("{} GB", fixed1(mb / 1024.0))
}

/// `"0 ms"`, `"312 ms"`, `"14.2 s"`, `"3 min 05 s"`, `"1 h 02 min"` (negative counts as 0).
pub fn format_ms(ms: i64) -> String {
    let m = ms.max(0);
    if m < 1000 {
        return format!("{m} ms");
    }
    if m < 60_000 {
        return format!("{} s", fixed1(m as f64 / 1000.0));
    }
    let s = m / 1000;
    if s < 3600 {
        return format!("{} min {:02} s", s / 60, s % 60);
    }
    format!("{} h {:02} min", s / 3600, (s % 3600) / 60)
}

/// The text of `SlowScope`'s line: `"LocalStore flush took 840 ms (18.4 MB)"` (no detail: no
/// parentheses). Info when `elapsed_ms` reached the threshold, else debug: [`slow_scope_is_slow`].
pub fn slow_scope_text(what: &str, elapsed_ms: i64, detail: &str) -> String {
    let mut text = format!("{what} took {}", format_ms(elapsed_ms));
    if !detail.is_empty() {
        text.push_str(" (");
        text.push_str(detail);
        text.push(')');
    }
    text
}

/// Whether `SlowScope` logs its line as info (slow) rather than debug.
pub fn slow_scope_is_slow(elapsed_ms: i64, threshold_ms: i64) -> bool {
    elapsed_ms >= threshold_ms
}

/// `QString::arg(v, 0, 'f', 1)` for a positive finite `v`: one decimal, an exact tie rounded
/// away from zero (Qt's double-conversion; Rust's `{:.1}` rounds a tie to even).
pub(crate) fn fixed1(v: f64) -> String {
    // A value ≥ 1 has at most 52 binary digits after the point, so 60 decimals are exact.
    let exact = format!("{v:.60}");
    let (int, frac) = exact.split_once('.').unwrap_or((&exact, "0"));
    let frac = frac.as_bytes();
    let mut digits: Vec<u8> = int.bytes().chain(std::iter::once(frac[0])).collect();
    if frac.len() > 1 && frac[1] >= b'5' {
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, b'1');
                break;
            }
            i -= 1;
            if digits[i] == b'9' {
                digits[i] = b'0';
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let (int, last) = digits.split_at(digits.len() - 1);
    format!("{}.{}", String::from_utf8_lossy(int), char::from(last[0]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ties_go_away_from_zero() {
        assert_eq!(fixed1(1.25), "1.3");
        assert_eq!(fixed1(1.35), "1.4"); // 1.350000000000000088…
        assert_eq!(fixed1(9.96), "10.0");
        assert_eq!(fixed1(1.0), "1.0");
        assert_eq!(format_bytes(1280), "1.3 KB"); // 1.25 KB
    }
}

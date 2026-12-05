//! `QString::arg` on strings (Qt 6.12's `qstring.cpp`: `arg_impl` with `findArgEscapes` /
//! `replaceArgEscapes` for one argument, `QtPrivate::argToQString` for several): what the C++
//! modules do with a translated message's place markers.

/// A place marker at `at` (a `%`): its number and where it ends. `unicode_digits`: `findArgEscapes`
/// (Qt < 7 reads any `QChar::digitValue`; see [`arg`]), else `getEscape` (ASCII digits only).
fn escape_at(s: &str, at: usize) -> Option<(u32, usize)> {
    let bytes = s.as_bytes();
    let mut i = at + 1;
    if bytes.get(i) == Some(&b'L') {
        i += 1;
    }
    let digit = |i: usize| {
        bytes
            .get(i)
            .filter(|b| b.is_ascii_digit())
            .map(|b| u32::from(b - b'0'))
    };
    let mut number = digit(i)?;
    i += 1;
    if let Some(second) = digit(i) {
        number = number * 10 + second;
        i += 1;
    }
    Some((number, i))
}

/// `QString::arg(a)` (one argument: `args.len() == 1`) or `QString::arg(a1, a2, …)` (several),
/// with string arguments, no field width:
///
/// * one argument replaces every occurrence of the lowest-numbered marker (`%1` … `%99`, `%L1`,
///   `%0`); with no marker the text is unchanged (Qt warns);
/// * several replace the markers by increasing number — the lowest gets `args[0]`, the next
///   `args[1]` — in one pass (an argument's own `%1` stays); markers beyond the arguments stay.
///
/// Markers are `%`, an optional `L`, one or two ASCII digits. Qt before 7 also takes any
/// character with a `QChar::digitValue` (`%١`) in the one-argument form; the templates are
/// Brulion's own messages, which never hold such a marker, so that is left out.
pub fn arg(template: &str, args: &[&str]) -> String {
    let mut markers: Vec<(usize, usize, u32)> = Vec::new(); // (start, end, number)
    let mut i = 0;
    let bytes = template.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some((number, end)) = escape_at(template, i)
        {
            markers.push((i, end, number));
            i = end;
            continue;
        }
        i += 1;
    }
    let mut numbers: Vec<u32> = markers.iter().map(|m| m.2).collect();
    numbers.sort_unstable();
    numbers.dedup();
    if args.len() == 1 {
        numbers.truncate(1);
    } else {
        numbers.truncate(args.len());
    }
    let mut out =
        String::with_capacity(template.len() + args.iter().map(|a| a.len()).sum::<usize>());
    let mut last = 0;
    for (start, end, number) in markers {
        if let Some(index) = numbers.iter().position(|&n| n == number) {
            out.push_str(&template[last..start]);
            out.push_str(args[index]);
            last = end;
        }
    }
    out.push_str(&template[last..]);
    out
}

#[cfg(test)]
mod tests {
    use super::arg;

    #[test]
    fn markers() {
        assert_eq!(arg("Linia %1: %2", &["3", "zła"]), "Linia 3: zła");
        assert_eq!(arg("%2 przed %1", &["a", "b"]), "b przed a");
        assert_eq!(arg("%1 i %1", &["ż"]), "ż i ż");
        assert_eq!(arg("%2 %3", &["x"]), "x %3");
        assert_eq!(arg("%1 %2", &["%2", "y"]), "%2 y");
        assert_eq!(arg("%L1%", &["5"]), "5%");
        assert_eq!(arg("%123", &["a"]), "a3");
        assert_eq!(arg("bez", &["a"]), "bez");
        assert_eq!(arg("%%1", &["a"]), "%a");
        assert_eq!(arg("%1", &["a", "b"]), "a");
    }
}

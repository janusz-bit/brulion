//! Texts for the user (query errors, group labels) as their English source text with arguments
//! (R12): the bridge translates [`Tr::source`] in [`Tr::context`] through Qt's catalogs and then
//! fills in the arguments; [`Tr::english`] is the untranslated text, as `QCoreApplication::translate`
//! gives it without a catalog.

/// A message: the source text of a `QCoreApplication::translate(context, source)` call and the
/// arguments of its `.arg()`s (`%1`, `%2`, … in order).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Tr {
    pub context: &'static str,
    pub source: &'static str,
    pub args: Vec<String>,
}

impl Tr {
    pub fn new(context: &'static str, source: &'static str, args: Vec<String>) -> Self {
        Tr {
            context,
            source,
            args,
        }
    }

    /// The English text: [`fill`] of the source with the arguments.
    pub fn english(&self) -> String {
        fill(self.source, &self.args)
    }
}

impl std::fmt::Display for Tr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.english())
    }
}

/// `QString::arg(a1, …, an)` with `n` strings: each `%k` (k = 1…99, the lowest numbers first) is
/// replaced in one pass, so an argument's own `%1` stays as it is.
pub fn fill(source: &str, args: &[String]) -> String {
    if args.is_empty() {
        return source.to_owned();
    }
    // The escapes present, lowest first: the i-th lowest takes args[i] (Qt's multi-arg rule).
    let bytes = source.as_bytes();
    let mut numbers: Vec<u32> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if let Some((n, len)) = escape_at(bytes, i) {
            if !numbers.contains(&n) {
                numbers.push(n);
            }
            i += len;
        } else {
            i += 1;
        }
    }
    numbers.sort_unstable();
    numbers.truncate(args.len());
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    let mut last = 0;
    while i < bytes.len() {
        if let Some((n, len)) = escape_at(bytes, i)
            && let Some(k) = numbers.iter().position(|&m| m == n)
        {
            out.push_str(&source[last..i]);
            out.push_str(&args[k]);
            i += len;
            last = i;
            continue;
        }
        i += 1;
    }
    out.push_str(&source[last..]);
    out
}

fn escape_at(bytes: &[u8], i: usize) -> Option<(u32, usize)> {
    if bytes[i] != b'%' {
        return None;
    }
    let d1 = *bytes.get(i + 1)?;
    if !d1.is_ascii_digit() || d1 == b'0' {
        return None;
    }
    let mut n = u32::from(d1 - b'0');
    let mut len = 2;
    if let Some(&d2) = bytes.get(i + 2)
        && d2.is_ascii_digit()
    {
        n = n * 10 + u32::from(d2 - b'0');
        len = 3;
    }
    Some((n, len))
}

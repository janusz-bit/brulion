//! The change from one text to another, word by word (`writing::diff`).

use std::sync::LazyLock;

use regex::Regex;

/// `Change::Kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Same,
    Removed,
    Added,
}

/// A part of a change, word by word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub kind: ChangeKind,
    pub text: String,
}

/// Two texts whose middles (in words) multiply to more than this are not compared.
const MAX_WORK: usize = 4_000_000;

static TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\w+|\s+|[^\w\s]").expect("a pattern"));

/// The words, the spaces and the punctuation marks of `text`, one each.
fn tokens(text: &str) -> Vec<&str> {
    TOKEN.find_iter(text).map(|m| m.as_str()).collect()
}

fn add(raw: &mut Vec<Change>, kind: ChangeKind, text: &str) {
    if text.is_empty() {
        return;
    }
    match raw.last_mut() {
        Some(last) if last.kind == kind => last.text.push_str(text),
        _ => raw.push(Change {
            kind,
            text: text.to_string(),
        }),
    }
}

/// What changed from `before` to `after`, by words (and the spaces and punctuation between them):
/// runs of the same kind joined, removals before additions; two texts too long to compare word
/// for word are all removed and all added.
pub fn diff(before: &str, after: &str) -> Vec<Change> {
    let a = tokens(before);
    let b = tokens(after);
    // The same start and end need no comparing.
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let n = a.len() - head - tail;
    let m = b.len() - head - tail;
    let mut raw: Vec<Change> = Vec::new();
    for token in &a[..head] {
        add(&mut raw, ChangeKind::Same, token);
    }
    let middle_a = &a[head..head + n];
    let middle_b = &b[head..head + m];
    // (`saturating_mul`: on a 32-bit target — the browser's WASM — a product must not wrap.)
    if n.saturating_mul(m) > MAX_WORK {
        for token in middle_a {
            add(&mut raw, ChangeKind::Removed, token);
        }
        for token in middle_b {
            add(&mut raw, ChangeKind::Added, token);
        }
    } else {
        // The longest common subsequence of the middles, from the end.
        let width = m + 1;
        let mut lcs = vec![0u32; (n + 1) * width];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                lcs[i * width + j] = if middle_a[i] == middle_b[j] {
                    lcs[(i + 1) * width + j + 1] + 1
                } else {
                    lcs[(i + 1) * width + j].max(lcs[i * width + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n || j < m {
            if i < n && j < m && middle_a[i] == middle_b[j] {
                add(&mut raw, ChangeKind::Same, middle_a[i]);
                i += 1;
                j += 1;
            } else if j < m && (i == n || lcs[i * width + j + 1] >= lcs[(i + 1) * width + j]) {
                add(&mut raw, ChangeKind::Added, middle_b[j]);
                j += 1;
            } else {
                add(&mut raw, ChangeKind::Removed, middle_a[i]);
                i += 1;
            }
        }
    }
    for token in &a[a.len() - tail..] {
        add(&mut raw, ChangeKind::Same, token);
    }
    // Whitespace alone kept between two changes is part of the change (a sentence rewritten reads
    // as one removal and one addition, not word against word), and in each run of changes the
    // removed text comes before the added.
    let mut out: Vec<Change> = Vec::new();
    let mut k = 0;
    while k < raw.len() {
        if raw[k].kind == ChangeKind::Same {
            out.push(raw[k].clone());
            k += 1;
            continue;
        }
        let mut removed = String::new();
        let mut added = String::new();
        let mut e = k;
        while e < raw.len() {
            let c = &raw[e];
            if c.kind == ChangeKind::Same {
                let between = e + 1 < raw.len() && raw[e + 1].kind != ChangeKind::Same;
                if !between || !c.text.trim().is_empty() {
                    break;
                }
                removed.push_str(&c.text);
                added.push_str(&c.text);
            } else if c.kind == ChangeKind::Removed {
                removed.push_str(&c.text);
            } else {
                added.push_str(&c.text);
            }
            e += 1;
        }
        if !removed.is_empty() {
            out.push(Change {
                kind: ChangeKind::Removed,
                text: removed,
            });
        }
        if !added.is_empty() {
            out.push(Change {
                kind: ChangeKind::Added,
                text: added,
            });
        }
        k = e;
    }
    out
}

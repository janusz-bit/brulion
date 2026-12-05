//! Flashcards' scheduling state in a three-way merge (`cardmerge.h`; docs/SYNTAX.md
//! "Flashcards", the built-in extension fiszki.luau): a region where the two devices changed only
//! cards' state — the scheduling comment `<!--SR:!…-->` (the Obsidian Spaced Repetition
//! plugin's, which Brulion writes too) or Logseq's `card-*::` properties — merges by itself
//! instead of being a conflict.
//!
//! Rules: the three sides have the same lines but for their state (a line's text without its
//! comment, a property's key), or both sides added only state lines at one place (the first
//! review of one card on two devices). Line by line, a change of one side is taken; a line both
//! changed keeps the later review — in a comment sibling by sibling: a segment's review is its
//! `fsrs` segment's last review, or an SM-2 segment's due minus its interval; for Logseq's
//! properties the later `card-last-reviewed` (else `card-fsrs`'s last review) of their run of
//! property lines. Equal reviews: the local side. Anything else is no card state: `None`, and
//! [`crate::merge::merge3`] goes on with its own rules.

use brulion_qt::{IsoZone, date_from_iso, date_time_from_iso, string_to_i32};

/// Which side's Logseq properties win when a region alone cannot tell (its run of card-*
/// properties goes on beyond it: card-last-reviewed changed in another region).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CardSide {
    #[default]
    Unknown,
    Local,
    Remote,
}

/// A line's scheduling comment: where it starts, its length, its segments (without "!").
struct Comment {
    from: Option<usize>,
    length: usize,
    segments: Vec<String>,
}

fn comment_of(line: &str) -> Comment {
    let none = Comment {
        from: None,
        length: 0,
        segments: Vec::new(),
    };
    let Some(start) = line.find("<!--SR:") else {
        return none;
    };
    let Some(stop) = line[start + 7..].find("-->").map(|s| s + start + 7) else {
        return none;
    };
    Comment {
        from: Some(start),
        length: stop + 3 - start,
        segments: line[start + 7..stop]
            .split('!')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
            .collect(),
    }
}

/// `card-repeats:: 4` → "card-repeats" (lower case); "" for other lines. PCRE's
/// `^[ \t]*(card-[A-Za-z0-9_-]+)::(?:[ \t]|$)`.
fn card_property_key(line: &str) -> String {
    let rest = line.trim_start_matches([' ', '\t']);
    let Some(after) = rest.strip_prefix("card-") else {
        return String::new();
    };
    let name_len = after
        .bytes()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'-')
        .count();
    if name_len == 0 {
        return String::new();
    }
    // The name takes '-' greedily but gives back nothing a "::" could use: it is never ':'.
    let tail = &after[name_len..];
    let Some(value) = tail.strip_prefix("::") else {
        return String::new();
    };
    if value.is_empty() || value == "\n" || value.starts_with([' ', '\t']) {
        format!("card-{}", after[..name_len].to_ascii_lowercase())
    } else {
        String::new()
    }
}

fn property_value(line: &str) -> &str {
    line.find("::").map_or("", |at| line[at + 2..].trim())
}

/// The line is nothing but card state: a comment alone, or a card-* property.
fn state_only(line: &str) -> bool {
    if !card_property_key(line).is_empty() {
        return true;
    }
    let c = comment_of(line);
    c.from.is_some_and(|from| {
        line[..from].trim().is_empty() && line[from + c.length..].trim().is_empty()
    })
}

/// Days from 1970-01-01 to a proleptic Gregorian date.
pub(crate) fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `QDateTime::fromString(text.trimmed(), Qt::ISODateWithMs).toUTC()` in ms since the epoch.
/// A local time (no zone in the text) is read as UTC: the C++ takes the system's zone.
fn iso_time(text: &str) -> Option<i64> {
    let t = date_time_from_iso(text.trim())?;
    let days = days_from_civil(i64::from(t.year), i64::from(t.month), i64::from(t.day));
    let ms = days * 86_400_000
        + i64::from(t.hour) * 3_600_000
        + i64::from(t.minute) * 60_000
        + i64::from(t.second) * 1000
        + i64::from(t.msec);
    Some(match t.zone {
        IsoZone::Local | IsoZone::Utc => ms,
        IsoZone::Offset(s) => ms - i64::from(s) * 1000,
    })
}

/// When a segment's card was last reviewed (`None`: never). `fsrs,<due>,…,<last>` gives its
/// last review; an SM-2 segment `2026-11-24,4,250` its due minus its interval.
fn reviewed_at(segment: &str) -> Option<i64> {
    let f: Vec<&str> = segment.split(',').collect();
    if segment.starts_with("fsrs,") {
        return if f.len() >= 10 { iso_time(f[9]) } else { None };
    }
    let (y, m, d) = date_from_iso(f[0].trim())?;
    if (y, m, d) == (2000, 1, 1) {
        return None;
    }
    let interval = f.get(1).and_then(|s| string_to_i32(s.trim())).unwrap_or(0);
    let days = days_from_civil(i64::from(y), i64::from(m), i64::from(d)) - i64::from(interval);
    Some(days * 86_400_000)
}

/// `b` is later than `a` (an invalid time is never later).
fn later(a: Option<i64>, b: Option<i64>) -> bool {
    b.is_some_and(|b| a.is_none_or(|a| b > a))
}

/// The later of two reviews of one sibling (`base` the segment both started from).
fn later_segment<'a>(base: &'a str, local: &'a str, remote: &'a str) -> &'a str {
    if local == remote || remote == base {
        return local;
    }
    if local == base {
        return remote;
    }
    if later(reviewed_at(local), reviewed_at(remote)) {
        remote
    } else {
        local
    }
}

/// Two versions of a line with a comment merged sibling by sibling; `base` is the line before.
fn merge_comment_line(base: &str, local: &str, remote: &str) -> String {
    let (o, a, b) = (comment_of(base), comment_of(local), comment_of(remote));
    let Some(a_from) = a.from else {
        return remote.to_owned(); // only the other side has a state
    };
    if b.from.is_none() {
        return local.to_owned();
    }
    let n = a.segments.len().max(b.segments.len());
    fn value(s: &[String], i: usize) -> &str {
        s.get(i).map_or("", String::as_str)
    }
    let merged: Vec<&str> = (0..n)
        .map(|i| {
            let (sa, sb, so) = (
                value(&a.segments, i),
                value(&b.segments, i),
                value(&o.segments, i),
            );
            if sa.is_empty() {
                sb
            } else if sb.is_empty() {
                sa
            } else {
                later_segment(so, sa, sb)
            }
        })
        .collect();
    format!(
        "{}<!--SR:!{}-->{}",
        &local[..a_from],
        merged.join("!"),
        &local[a_from + a.length..]
    )
}

/// The review of a run of Logseq property lines: card-last-reviewed, else card-fsrs's last field.
fn run_reviewed_at<S: AsRef<str>>(lines: &[S]) -> Option<i64> {
    let mut fsrs = None;
    for line in lines {
        let line = line.as_ref();
        let key = card_property_key(line);
        if key == "card-last-reviewed" {
            if let Some(t) = iso_time(property_value(line)) {
                return Some(t);
            }
        } else if key == "card-fsrs" {
            let f: Vec<&str> = property_value(line).split(',').collect();
            if f.len() >= 9 {
                fsrs = iso_time(f[8]);
            }
        }
    }
    fsrs
}

/// A Logseq card property line (`card-repeats:: 4`, any `card-…::`).
pub fn is_card_property(line: &str) -> bool {
    !card_property_key(line).is_empty()
}

/// The side of the later review of a run of card-* property lines, as each side has it
/// (card-last-reviewed, else card-fsrs's last review); Unknown when neither tells.
pub fn later_card_side<S: AsRef<str>>(local_run: &[S], remote_run: &[S]) -> CardSide {
    let (a, b) = (run_reviewed_at(local_run), run_reviewed_at(remote_run));
    if a.is_none() && b.is_none() {
        CardSide::Unknown
    } else if later(a, b) {
        CardSide::Remote
    } else {
        CardSide::Local
    }
}

/// The line without its scheduling comment (and the one space before it) and, for a `card-*::`
/// property line, without its value: what must be equal on the three sides.
pub fn card_state_key(line: &str) -> String {
    if !card_property_key(line).is_empty() {
        let at = line.find("::").map_or(0, |a| a + 2);
        return line[..at].to_owned();
    }
    let c = comment_of(line);
    let Some(from) = c.from else {
        return line.to_owned();
    };
    let before = &line[..from];
    let before = before.strip_suffix(' ').unwrap_or(before);
    format!("{before}{}", &line[from + c.length..])
}

/// The region merged as above, or `None` when it is not only cards' state. `side`: what
/// [`later_card_side`] said of the run of properties the region is part of (merge3 looks
/// across regions), used where the region's own lines cannot tell.
pub fn merge_card_state(
    base: &[String],
    local: &[String],
    remote: &[String],
    side: CardSide,
) -> Option<Vec<String>> {
    if local.len() != remote.len() || local.is_empty() {
        return None;
    }
    let added = base.is_empty();
    if !added && base.len() != local.len() {
        return None;
    }
    let mut any_state = false;
    for (i, (l, r)) in local.iter().zip(remote).enumerate() {
        let key = card_state_key(l);
        if key != card_state_key(r) || (!added && key != card_state_key(&base[i])) {
            return None;
        }
        if added && (!state_only(l) || !state_only(r)) {
            return None;
        }
        if key != *l || key != *r || (!added && key != base[i]) {
            any_state = true;
        }
    }
    if !any_state {
        return None;
    }
    // Logseq's property lines both sides changed: by runs of property lines, the side of the
    // later review takes the whole run.
    let base_at = |i: usize| if added { "" } else { base[i].as_str() };
    let mut out = Vec::new();
    let mut i = 0;
    while i < local.len() {
        if card_property_key(&local[i]).is_empty() {
            let (o, a, b) = (base_at(i), local[i].as_str(), remote[i].as_str());
            out.push(if a == b || b == o {
                a.to_owned()
            } else if a == o {
                b.to_owned()
            } else {
                merge_comment_line(o, a, b)
            });
            i += 1;
            continue;
        }
        let mut end = i;
        while end < local.len() && !card_property_key(&local[end]).is_empty() {
            end += 1;
        }
        let (run_a, run_b) = (&local[i..end], &remote[i..end]);
        let both_changed = (i..end).any(|k| {
            let o = base_at(k);
            local[k] != remote[k] && local[k] != o && remote[k] != o
        });
        if !both_changed {
            for k in i..end {
                out.push(if local[k] == base_at(k) {
                    remote[k].clone()
                } else {
                    local[k].clone()
                });
            }
        } else {
            let mut later = later_card_side(run_a, run_b);
            if later == CardSide::Unknown {
                later = side;
            }
            match later {
                CardSide::Unknown => return None, // two changes nobody can order
                CardSide::Remote => out.extend_from_slice(run_b),
                CardSide::Local => out.extend_from_slice(run_a),
            }
        }
        i = end;
    }
    Some(out)
}

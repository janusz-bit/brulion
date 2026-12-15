//! Reading and updating the FSRS state that Obsidian Spaced Repetition's recall fork
//! (open-spaced-repetition/obsidian-spaced-repetition-recall) keeps in `tracked_files.json`
//! (`docs/SYNTAX.md` §15 "The recall fork's `tracked_files.json`").
//!
//! The file is never re-serialised: a review replaces only the bytes of the values Brulion owns
//! (`nextReview`, `timesReviewed`, `timesCorrect`, `errorStreak` and the FSRS fields of `data`),
//! so every other field, entry, key order, number spelling and the indentation stay byte for byte.
//!
//! The same code as `brulion-app-shell`'s `study.rs` (the app's Flashcards view, which finds and
//! writes the file itself); the plugin, which reads only notes, is given the file's text as the
//! option `trackedFiles` and gives the updated text back from `card grade`.

const MAX_DEPTH: usize = 128;
const DAY_MS: i64 = 86_400_000;

/// A JSON value with the byte span it was read from.
#[derive(Debug, Clone)]
pub struct Node {
    pub start: usize,
    pub end: usize,
    pub value: Json,
}

#[derive(Debug, Clone)]
pub enum Json {
    Null,
    Bool,
    Number(f64),
    Text(String),
    Array(Vec<Node>),
    Object(Vec<(String, Node)>),
}

impl Node {
    pub fn get(&self, key: &str) -> Option<&Node> {
        match &self.value {
            Json::Object(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn number(&self) -> Option<f64> {
        match self.value {
            Json::Number(n) => Some(n),
            _ => None,
        }
    }
    pub fn text(&self) -> Option<&str> {
        match &self.value {
            Json::Text(s) => Some(s),
            _ => None,
        }
    }
    pub fn items(&self) -> &[Node] {
        match &self.value {
            Json::Array(items) => items,
            _ => &[],
        }
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn ws(&mut self) {
        while self.at < self.bytes.len()
            && matches!(self.bytes[self.at], b' ' | b'\t' | b'\n' | b'\r')
        {
            self.at += 1;
        }
    }

    fn value(&mut self, depth: usize) -> Option<Node> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.ws();
        let start = self.at;
        let value = match *self.bytes.get(self.at)? {
            b'{' => {
                self.at += 1;
                let mut fields = Vec::new();
                self.ws();
                if self.bytes.get(self.at) == Some(&b'}') {
                    self.at += 1;
                } else {
                    loop {
                        self.ws();
                        let key = self.string()?;
                        self.ws();
                        if self.bytes.get(self.at) != Some(&b':') {
                            return None;
                        }
                        self.at += 1;
                        let v = self.value(depth + 1)?;
                        fields.push((key, v));
                        self.ws();
                        match self.bytes.get(self.at) {
                            Some(b',') => self.at += 1,
                            Some(b'}') => {
                                self.at += 1;
                                break;
                            }
                            _ => return None,
                        }
                    }
                }
                Json::Object(fields)
            }
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                self.ws();
                if self.bytes.get(self.at) == Some(&b']') {
                    self.at += 1;
                } else {
                    loop {
                        items.push(self.value(depth + 1)?);
                        self.ws();
                        match self.bytes.get(self.at) {
                            Some(b',') => self.at += 1,
                            Some(b']') => {
                                self.at += 1;
                                break;
                            }
                            _ => return None,
                        }
                    }
                }
                Json::Array(items)
            }
            b'"' => Json::Text(self.string()?),
            b't' => {
                self.word(b"true")?;
                Json::Bool
            }
            b'f' => {
                self.word(b"false")?;
                Json::Bool
            }
            b'n' => {
                self.word(b"null")?;
                Json::Null
            }
            _ => Json::Number(self.number()?),
        };
        Some(Node {
            start,
            end: self.at,
            value,
        })
    }

    fn word(&mut self, w: &[u8]) -> Option<()> {
        if self.bytes.get(self.at..self.at + w.len())? == w {
            self.at += w.len();
            Some(())
        } else {
            None
        }
    }

    fn number(&mut self) -> Option<f64> {
        let start = self.at;
        while self.at < self.bytes.len()
            && matches!(
                self.bytes[self.at],
                b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E'
            )
        {
            self.at += 1;
        }
        let text = std::str::from_utf8(&self.bytes[start..self.at]).ok()?;
        let n: f64 = text.parse().ok()?;
        n.is_finite().then_some(n)
    }

    fn hex4(&mut self) -> Option<u32> {
        let text = std::str::from_utf8(self.bytes.get(self.at..self.at + 4)?).ok()?;
        self.at += 4;
        u32::from_str_radix(text, 16).ok()
    }

    fn string(&mut self) -> Option<String> {
        if self.bytes.get(self.at) != Some(&b'"') {
            return None;
        }
        self.at += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let b = *self.bytes.get(self.at)?;
            self.at += 1;
            match b {
                b'"' => break,
                b'\\' => {
                    let e = *self.bytes.get(self.at)?;
                    self.at += 1;
                    match e {
                        b'"' => out.push(b'"'),
                        b'\\' => out.push(b'\\'),
                        b'/' => out.push(b'/'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'u' => {
                            let mut c = self.hex4()?;
                            if (0xD800..0xDC00).contains(&c)
                                && self.bytes.get(self.at..self.at + 2) == Some(b"\\u")
                            {
                                self.at += 2;
                                let lo = self.hex4()?;
                                if (0xDC00..0xE000).contains(&lo) {
                                    c = 0x10000 + ((c - 0xD800) << 10) + (lo - 0xDC00);
                                } else {
                                    c = 0xFFFD;
                                }
                            }
                            let ch = char::from_u32(c).unwrap_or('\u{FFFD}');
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                        _ => return None,
                    }
                }
                0..=0x1F => return None,
                _ => out.push(b),
            }
        }
        String::from_utf8(out).ok()
    }
}

/// Parses JSON text, keeping each value's byte span; `None`: not JSON.
pub fn parse(text: &str) -> Option<Node> {
    let bytes = text.as_bytes();
    let skip = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        3
    } else {
        0
    };
    let mut r = Reader { bytes, at: skip };
    let root = r.value(0)?;
    r.ws();
    (r.at == bytes.len()).then_some(root)
}

/// The recall fork's 6-character card text hash (`BlockUtils.getTxtHash`: cyrb53 of the text
/// without its `<!--SR:…-->` comments and trailing white space, in UTF-16 code units).
pub fn text_hash(card_text: &str) -> String {
    let mut cleaned = String::with_capacity(card_text.len());
    // `/<!--SR:.+-->/gm`: per line, greedy from the first `<!--SR:` to the last `-->`.
    let mut first = true;
    for line in card_text.split('\n') {
        if !first {
            cleaned.push('\n');
        }
        first = false;
        match (line.find("<!--SR:"), line.rfind("-->")) {
            (Some(s), Some(e)) if e >= s + 8 => {
                cleaned.push_str(&line[..s]);
                cleaned.push_str(&line[e + 3..]);
            }
            _ => cleaned.push_str(line),
        }
    }
    let trimmed = cleaned.trim_end();
    let hash = cyrb53(trimmed);
    hash.chars().take(6).collect()
}

/// cyrb53 (`src/utils/strings.ts`), seed 0, as lower-case hex.
pub fn cyrb53(text: &str) -> String {
    let mut h1: u32 = 0xdead_beef;
    let mut h2: u32 = 0x41c6_ce57;
    for unit in text.encode_utf16() {
        let ch = u32::from(unit);
        h1 = (h1 ^ ch).wrapping_mul(2_654_435_761);
        h2 = (h2 ^ ch).wrapping_mul(1_597_334_677);
    }
    h1 = (h1 ^ (h1 >> 16)).wrapping_mul(2_246_822_507)
        ^ (h2 ^ (h2 >> 13)).wrapping_mul(3_266_489_909);
    h2 = (h2 ^ (h2 >> 16)).wrapping_mul(2_246_822_507)
        ^ (h1 ^ (h1 >> 13)).wrapping_mul(3_266_489_909);
    let value = 4_294_967_296u64 * u64::from(2_097_151 & h2) + u64::from(h1);
    format!("{value:x}")
}

/// Where a card is written in its note, to find its entry.
#[derive(Debug, Clone, Default)]
pub struct CardKey<'a> {
    /// The note's path in the notebook (`/`-separated).
    pub path: &'a str,
    /// 0-based line of the card's first line (the fork's `firstLineNum`).
    pub line: usize,
    /// The card's text as written (its lines joined with `\n`).
    pub text: &'a str,
    /// A block id ending the card (`^abc123` without `^`), if any.
    pub block_id: Option<&'a str>,
}

/// The state of one card side, read from its item.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemState {
    /// FSRS memory; `None` for an item of another algorithm (SM-2/Anki: `ease`).
    pub stability: Option<f64>,
    pub difficulty: Option<f64>,
    /// SM-2 ease × 100 when the item is not FSRS.
    pub ease: Option<f64>,
    pub interval_days: u32,
    pub reps: u32,
    /// UTC ms of the next review.
    pub due_ms: i64,
    /// UTC ms of the last review.
    pub last_ms: i64,
}

/// A parsed store.
#[derive(Debug, Clone)]
pub struct Store {
    pub text: String,
    pub root: Node,
}

impl Store {
    /// `None`: not the recall fork's store (no `items` and `trackedFiles` arrays) or not JSON.
    pub fn parse(text: &str) -> Option<Store> {
        let root = parse(text)?;
        if !matches!(root.get("items")?.value, Json::Array(_))
            || !matches!(root.get("trackedFiles")?.value, Json::Array(_))
        {
            return None;
        }
        Some(Store {
            text: text.to_string(),
            root,
        })
    }

    fn items(&self) -> &[Node] {
        self.root.get("items").map_or(&[], Node::items)
    }

    /// The indexes in `items` of a card's sides (in the card's sibling order); empty: the fork
    /// does not track the card.
    pub fn card_items(&self, key: &CardKey<'_>) -> Vec<usize> {
        let Some(files) = self.root.get("trackedFiles") else {
            return Vec::new();
        };
        let Some(file) = files
            .items()
            .iter()
            .find(|f| f.get("path").and_then(Node::text) == Some(key.path))
        else {
            return Vec::new();
        };
        let cards = file.get("cardItems").map_or(&[][..], Node::items);
        let hash = text_hash(key.text);
        // `TrackedFile.getCardInfo`: the block id, then the text's hash, then the line.
        let found = key
            .block_id
            .and_then(|id| {
                cards
                    .iter()
                    .find(|c| c.get("blockID").and_then(Node::text) == Some(id))
            })
            .or_else(|| {
                cards.iter().find(|c| {
                    c.get("cardTextHash")
                        .and_then(Node::text)
                        .is_some_and(|h| !hash.is_empty() && h.contains(&hash))
                })
            })
            .or_else(|| {
                cards
                    .iter()
                    .find(|c| c.get("lineNo").and_then(Node::number) == Some(key.line as f64))
            });
        let Some(card) = found else {
            return Vec::new();
        };
        let items = self.items();
        card.get("itemIds")
            .map_or(&[][..], Node::items)
            .iter()
            .filter_map(Node::number)
            .filter_map(|id| {
                items
                    .iter()
                    .position(|it| it.get("ID").and_then(Node::number) == Some(id))
            })
            .collect()
    }

    /// The state of `items[index]`; `None` while it is new (never reviewed) or unreadable.
    pub fn state(&self, index: usize) -> Option<ItemState> {
        let item = self.items().get(index)?;
        let data = item.get("data");
        let num = |n: &str| data.and_then(|d| d.get(n)).and_then(Node::number);
        let time = |names: &[&str]| {
            names.iter().find_map(|n| {
                let v = data?.get(n)?;
                match &v.value {
                    Json::Text(t) => utc_ms_of_iso(t),
                    Json::Number(ms) => Some(*ms as i64),
                    _ => None,
                }
            })
        };
        let next_review = item.get("nextReview").and_then(Node::number).unwrap_or(0.0) as i64;
        let reviewed = item
            .get("timesReviewed")
            .and_then(Node::number)
            .unwrap_or(0.0)
            .max(0.0) as u32;
        if let Some(state) = num("state") {
            // FSRS (ts-fsrs's card: `dueAt`/`lastReviewAt`, before them `due`/`last_review`).
            if state < 1.0 {
                return None;
            }
            let stability = num("stability").filter(|s| *s > 0.0)?;
            let difficulty = num("difficulty").filter(|d| *d > 0.0)?.clamp(1.0, 10.0);
            let due_ms = time(&["dueAt", "due"]).unwrap_or(next_review);
            let interval = num("scheduledDays")
                .or_else(|| num("scheduled_days"))
                .unwrap_or(0.0)
                .max(0.0) as u32;
            let last_ms = time(&["lastReviewAt", "last_review"])
                .unwrap_or(due_ms - i64::from(interval) * DAY_MS);
            let reps = num("reps").map_or(reviewed, |r| r.max(1.0) as u32).max(1);
            return Some(ItemState {
                stability: Some(stability),
                difficulty: Some(difficulty),
                ease: None,
                interval_days: interval,
                reps,
                due_ms,
                last_ms,
            });
        }
        // SM-2 / Anki (`ease`, `lastInterval`, `iteration`).
        if next_review <= 0 || reviewed == 0 && num("iteration").unwrap_or(0.0) <= 0.0 {
            return None;
        }
        let mut ease = num("ease").filter(|e| *e > 0.0).unwrap_or(250.0);
        if ease < 10.0 {
            ease *= 100.0;
        }
        let interval = num("lastInterval").unwrap_or(1.0).max(0.0);
        Some(ItemState {
            stability: None,
            difficulty: None,
            ease: Some(ease),
            interval_days: interval.round() as u32,
            reps: reviewed.max(1),
            due_ms: next_review,
            last_ms: next_review - (interval * DAY_MS as f64) as i64,
        })
    }

    /// The store's text after a review of `items[index]` (an unknown index: unchanged).
    pub fn reviewed(&self, index: usize, review: &Review) -> String {
        let Some(item) = self.items().get(index) else {
            return self.text.clone();
        };
        let mut edits: Vec<(usize, usize, String)> = Vec::new();
        let mut set = |node: Option<&Node>, value: String| {
            if let Some(n) = node {
                edits.push((n.start, n.end, value));
            }
        };
        let count = |n: Option<&Node>| n.and_then(Node::number).unwrap_or(0.0).max(0.0) as u64;
        set(item.get("nextReview"), review.due_ms.to_string());
        set(
            item.get("timesReviewed"),
            (count(item.get("timesReviewed")) + 1).to_string(),
        );
        if review.grade > 1 {
            set(
                item.get("timesCorrect"),
                (count(item.get("timesCorrect")) + 1).to_string(),
            );
            set(item.get("errorStreak"), "0".to_string());
        } else {
            set(
                item.get("errorStreak"),
                (count(item.get("errorStreak")) + 1).to_string(),
            );
        }
        if let Some(data) = item.get("data") {
            let is_fsrs = data.get("state").is_some();
            let iso = |ms: i64| format!("\"{}\"", iso_of_utc_ms(ms));
            if is_fsrs {
                set(data.get("stability"), number(review.stability));
                set(data.get("difficulty"), number(review.difficulty));
                set(data.get("state"), review.state.to_string());
                set(data.get("reps"), (count(data.get("reps")) + 1).to_string());
                if review.grade == 1 && review.was_review {
                    set(
                        data.get("lapses"),
                        (count(data.get("lapses")) + 1).to_string(),
                    );
                }
                for k in ["scheduledDays", "scheduled_days"] {
                    set(data.get(k), review.interval_days.to_string());
                }
                for k in ["elapsedDays", "elapsed_days"] {
                    set(data.get(k), review.elapsed_days.to_string());
                }
                for k in ["learningStep", "learning_steps"] {
                    set(data.get(k), "0".to_string());
                }
                for k in ["dueAt", "due"] {
                    set(data.get(k), iso(review.due_ms));
                }
                for k in ["lastReviewAt", "last_review"] {
                    set(data.get(k), iso(review.now_ms));
                }
                if let Some(status) = data.get("scheduleStatus")
                    && matches!(status.value, Json::Text(_))
                {
                    let word = if review.state == 2 {
                        "review"
                    } else {
                        "learning"
                    };
                    edits.push((status.start, status.end, format!("\"{word}\"")));
                }
            } else {
                set(data.get("lastInterval"), review.interval_days.to_string());
                set(
                    data.get("iteration"),
                    (count(data.get("iteration")) + 1).to_string(),
                );
                if let Some(e) = data.get("ease").and_then(Node::number) {
                    let ease = review.sm2_ease;
                    let v = if e < 10.0 { ease / 100.0 } else { ease };
                    set(data.get("ease"), number((v * 100.0).round() / 100.0));
                }
            }
        }
        edits.sort_by_key(|e| std::cmp::Reverse(e.0));
        let mut out = self.text.clone();
        for (start, end, value) in edits {
            out.replace_range(start..end, &value);
        }
        out
    }
}

/// What a review changes in an item.
#[derive(Debug, Clone, PartialEq)]
pub struct Review {
    /// 1 Again … 4 Easy.
    pub grade: u8,
    pub stability: f64,
    pub difficulty: f64,
    /// ts-fsrs's state after it: 1 learning, 2 review, 3 relearning.
    pub state: u8,
    /// The card was in review before (an Again then counts a lapse).
    pub was_review: bool,
    pub interval_days: u32,
    pub elapsed_days: u32,
    pub now_ms: i64,
    pub due_ms: i64,
    /// The SM-2 ease × 100 for an item of another algorithm.
    pub sm2_ease: f64,
}

/// JavaScript's spelling of a number (integers without a fraction).
pub fn number(v: f64) -> String {
    if !v.is_finite() {
        return "0".to_string();
    }
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `2026-11-23T08:00:00.000Z` (JavaScript's `toISOString`) of UTC ms.
pub fn iso_of_utc_ms(ms: i64) -> String {
    let days = ms.div_euclid(DAY_MS);
    let rest = ms.rem_euclid(DAY_MS);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3_600_000,
        rest / 60_000 % 60,
        rest / 1000 % 60,
        rest % 1000
    )
}

/// UTC ms of `YYYY-MM-DD`, `YYYY-MM-DDTHH:MM[:SS[.fff]]` with `Z` or `±HH:MM` (no zone: UTC).
pub fn utc_ms_of_iso(text: &str) -> Option<i64> {
    let t = text.trim();
    let b = t.as_bytes();
    let num = |r: std::ops::Range<usize>| -> Option<i64> {
        let s = t.get(r)?;
        s.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| s.parse().ok())?
    };
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }
    let mut ms = days_from_civil(y, mo, d) * DAY_MS;
    if b.len() == 10 {
        return Some(ms);
    }
    if b[10] != b'T' && b[10] != b' ' {
        return None;
    }
    let h = num(11..13)?;
    let mi = num(14..16)?;
    if b.get(13) != Some(&b':') {
        return None;
    }
    let mut at = 16;
    let mut sec = 0;
    let mut frac = 0;
    if b.get(at) == Some(&b':') {
        sec = num(at + 1..at + 3)?;
        at += 3;
        if b.get(at) == Some(&b'.') {
            let start = at + 1;
            let mut end = start;
            while end < b.len() && b[end].is_ascii_digit() {
                end += 1;
            }
            let digits = t.get(start..end)?;
            let three: String = digits.chars().chain("000".chars()).take(3).collect();
            frac = three.parse().ok()?;
            at = end;
        }
    }
    ms += ((h * 60 + mi) * 60 + sec) * 1000 + frac;
    match b.get(at) {
        None | Some(b'Z') | Some(b'z') => Some(ms),
        Some(sign @ (b'+' | b'-')) => {
            let oh = num(at + 1..at + 3)?;
            let om = if b.get(at + 3) == Some(&b':') {
                num(at + 4..at + 6)?
            } else {
                num(at + 3..at + 5).unwrap_or(0)
            };
            let off = (oh * 60 + om) * 60_000;
            Some(if *sign == b'+' { ms - off } else { ms + off })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- The recall fork's tracked_files.json ------------------------------------------------

    const STORE: &str = r##"{
  "queues": {"queue": [7], "repeatQueue": [], "cramQueue": []},
  "reviewedCounts": {"2026-12-14": {"new": 1, "due": 2}},
  "items": [
    {"nextReview": 0, "ID": 0, "fileIndex": 0, "itemType": "note", "deckName": "default", "timesReviewed": 0, "timesCorrect": 0, "errorStreak": 0, "data": {}},
    {
      "nextReview": 1797148800000,
      "ID": 7,
      "fileIndex": 0,
      "itemType": "card",
      "deckName": "fiszki/hiszpański",
      "timesReviewed": 3,
      "timesCorrect": 2,
      "errorStreak": 1,
      "data": {"dueAt": "2026-12-12T08:00:00.000Z", "stability": 4.5, "difficulty": 6.25, "state": 2, "scheduledDays": 4, "learningStep": 0, "reps": 3, "lapses": 1, "lastReviewAt": "2026-12-08T08:00:00.000Z", "cardId": "7", "scheduleStatus": "review", "przyszłość": {"klucz": "wartość \u017c\ud83d\udc22"}}
    },
    {"nextReview": 1797400000000, "ID": 8, "fileIndex": 0, "itemType": "card", "deckName": "x", "timesReviewed": 2, "timesCorrect": 2, "errorStreak": 0, "data": {"due": "2026-12-15T09:00:00.000Z", "stability": 9, "difficulty": 4, "elapsed_days": 3, "scheduled_days": 9, "reps": 2, "lapses": 0, "state": 2, "last_review": "2026-12-06T09:00:00.000Z"}},
    {"nextReview": 1797400000000, "ID": 9, "fileIndex": 0, "itemType": "card", "deckName": "x", "timesReviewed": 1, "timesCorrect": 1, "errorStreak": 0, "data": {"ease": 2.5, "lastInterval": 10, "iteration": 1}}
  ],
  "trackedFiles": [
    {"path": "Nauka/Hiszpański — słówka.md", "items": {"file": 0}, "tags": ["#fiszki"], "cardItems": [
      {"lineNo": 4, "cardTextHash": "000000", "itemIds": [7]},
      {"lineNo": 9, "cardTextHash": "14b8d4", "itemIds": [8, 9]},
      {"lineNo": 12, "cardTextHash": "abcdef", "blockID": "ab12", "itemIds": [9]}
    ]}
  ],
  "mtime": 1797000000000,
  "nieznane": [1.50, true, null, "ą"]
}"##;

    #[test]
    fn cyrb53_and_the_card_text_hash_are_the_forks() {
        assert_eq!(cyrb53("a"), "1c2ba782c97901");
        assert_eq!(cyrb53("revenge"), "e64cc3b748385");
        assert_eq!(cyrb53("Zażółć gęślą jaźń 🐢"), "119f69ab31bae3");
        assert_eq!(text_hash("Stolica Peru::Lima"), "14b8d4");
        assert_eq!(
            text_hash("Stolica Peru::Lima <!--SR:!2026-12-10,4,250-->  \n"),
            text_hash("Stolica Peru::Lima ")
        );
    }

    #[test]
    fn a_card_is_found_by_block_id_text_hash_then_line_in_a_polish_path() {
        let store = Store::parse(STORE).unwrap();
        let path = "Nauka/Hiszpański — słówka.md";
        let by_line = CardKey {
            path,
            line: 4,
            text: "el perro::pies",
            block_id: None,
        };
        assert_eq!(store.card_items(&by_line), vec![1]);
        let by_hash = CardKey {
            path,
            line: 30,
            text: "Stolica Peru::Lima",
            block_id: None,
        };
        assert_eq!(store.card_items(&by_hash), vec![2, 3]);
        let by_block = CardKey {
            path,
            line: 4,
            text: "x",
            block_id: Some("ab12"),
        };
        assert_eq!(store.card_items(&by_block), vec![3]);
        // Another note, an untracked card.
        assert!(
            store
                .card_items(&CardKey {
                    path: "Nauka/Hiszpanski — slowka.md",
                    line: 4,
                    text: "el perro::pies",
                    block_id: None
                })
                .is_empty()
        );
        assert!(
            store
                .card_items(&CardKey {
                    path,
                    line: 5,
                    text: "nic",
                    block_id: None
                })
                .is_empty()
        );
    }

    #[test]
    fn items_states_read_fsrs_both_spellings_and_sm2() {
        let store = Store::parse(STORE).unwrap();
        assert_eq!(store.state(0), None);
        let fsrs = store.state(1).unwrap();
        assert_eq!(fsrs.stability, Some(4.5));
        assert_eq!(fsrs.difficulty, Some(6.25));
        assert_eq!(fsrs.interval_days, 4);
        assert_eq!(fsrs.reps, 3);
        assert_eq!(iso_of_utc_ms(fsrs.due_ms), "2026-12-12T08:00:00.000Z");
        assert_eq!(iso_of_utc_ms(fsrs.last_ms), "2026-12-08T08:00:00.000Z");
        let legacy = store.state(2).unwrap();
        assert_eq!((legacy.stability, legacy.interval_days), (Some(9.0), 9));
        assert_eq!(iso_of_utc_ms(legacy.last_ms), "2026-12-06T09:00:00.000Z");
        let sm2 = store.state(3).unwrap();
        assert_eq!(
            (sm2.ease, sm2.stability, sm2.interval_days),
            (Some(250.0), None, 10)
        );
        assert_eq!(store.state(99), None);
    }

    fn review(grade: u8) -> Review {
        Review {
            grade,
            stability: 11.75,
            difficulty: 5.5,
            state: 2,
            was_review: true,
            interval_days: 12,
            elapsed_days: 7,
            now_ms: 1_797_235_200_000,
            due_ms: 1_797_235_200_000 + 12 * 86_400_000,
            sm2_ease: 260.0,
        }
    }

    /// `after` is `before` but for the spans replaced.
    fn changed_spans(before: &str, after: &str) -> (String, String) {
        let prefix = before
            .bytes()
            .zip(after.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        let suffix = before
            .bytes()
            .rev()
            .zip(after.bytes().rev())
            .take_while(|(a, b)| a == b)
            .count()
            .min(before.len() - prefix)
            .min(after.len() - prefix);
        (
            before[prefix..before.len() - suffix].to_string(),
            after[prefix..after.len() - suffix].to_string(),
        )
    }

    #[test]
    fn a_review_changes_only_the_values_brulion_owns_byte_for_byte() {
        let store = Store::parse(STORE).unwrap();
        let out = store.reviewed(1, &review(3));
        let expected = STORE
            .replace("\"nextReview\": 1797148800000", "\"nextReview\": 1798272000000")
            .replace("\"timesReviewed\": 3", "\"timesReviewed\": 4")
            .replace("\"timesCorrect\": 2,\n      \"errorStreak\": 1", "\"timesCorrect\": 3,\n      \"errorStreak\": 0")
            .replace(
                r#""dueAt": "2026-12-12T08:00:00.000Z", "stability": 4.5, "difficulty": 6.25, "state": 2, "scheduledDays": 4, "learningStep": 0, "reps": 3, "lapses": 1, "lastReviewAt": "2026-12-08T08:00:00.000Z""#,
                r#""dueAt": "2026-12-26T08:00:00.000Z", "stability": 11.75, "difficulty": 5.5, "state": 2, "scheduledDays": 12, "learningStep": 0, "reps": 4, "lapses": 1, "lastReviewAt": "2026-12-14T08:00:00.000Z""#,
            );
        assert_eq!(out, expected);
        // Unknown fields, escapes and Polish text are as they were.
        assert!(out.contains(r#""przyszłość": {"klucz": "wartość \u017c\ud83d\udc22"}"#));
        assert!(out.contains(r#""nieznane": [1.50, true, null, "ą"]"#));
        assert!(Store::parse(&out).is_some());
        // The other items are untouched.
        let (b, a) = changed_spans(STORE, &out);
        assert!(!b.contains("\"ID\": 8") && !a.contains("\"ID\": 8"));
    }

    #[test]
    fn again_counts_an_error_and_a_lapse_and_legacy_and_sm2_items_keep_their_spelling() {
        let store = Store::parse(STORE).unwrap();
        let mut again = review(1);
        again.state = 3;
        let out = store.reviewed(2, &again);
        assert!(out.contains(r#""timesReviewed": 3, "timesCorrect": 2, "errorStreak": 1"#));
        assert!(out.contains(r#""due": "2026-12-26T08:00:00.000Z", "stability": 11.75, "difficulty": 5.5, "elapsed_days": 7, "scheduled_days": 12, "reps": 3, "lapses": 1, "state": 3, "last_review": "2026-12-14T08:00:00.000Z""#));
        let sm2 = store.reviewed(3, &review(4));
        assert!(sm2.contains(r#""data": {"ease": 2.6, "lastInterval": 12, "iteration": 2}"#));
        assert_eq!(store.reviewed(42, &review(3)), STORE);
    }

    #[test]
    fn malformed_or_foreign_json_is_no_store() {
        for bad in [
            "",
            "{",
            "[]",
            "{\"items\": [], \"trackedFiles\": {}}",
            "{\"items\": []}",
            "{\"items\": [], \"trackedFiles\": []} x",
            "{\"items\": [1,], \"trackedFiles\": []}",
            "{\"items\": [\"\u{1}\"], \"trackedFiles\": []}",
            "{\"items\": [\"\\x\"], \"trackedFiles\": []}",
        ] {
            assert!(Store::parse(bad).is_none(), "{bad:?}");
        }
        let deep = format!("{}{}", "[".repeat(10_000), "]".repeat(10_000));
        assert!(parse(&deep).is_none());
        let bom = "\u{feff}{\"items\": [], \"trackedFiles\": []}";
        assert!(Store::parse(bom).is_some());
        // A tracked file without cardItems, an item without data.
        let store = Store::parse(
            r#"{"items": [{"ID": 1, "nextReview": 5}], "trackedFiles": [{"path": "a.md"}]}"#,
        )
        .unwrap();
        assert!(
            store
                .card_items(&CardKey {
                    path: "a.md",
                    line: 0,
                    text: "a::b",
                    block_id: None
                })
                .is_empty()
        );
        assert_eq!(store.state(0), None);
        assert!(
            store
                .reviewed(0, &review(3))
                .contains("\"nextReview\": 1798272000000")
        );
    }

    #[test]
    fn times_follow_javascripts_iso_strings() {
        assert_eq!(iso_of_utc_ms(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(
            utc_ms_of_iso("2026-12-12T08:00:00.123Z"),
            Some(1_797_062_400_123)
        );
        assert_eq!(
            utc_ms_of_iso("2026-12-12T10:00:00+02:00"),
            Some(1_797_062_400_000)
        );
        assert_eq!(utc_ms_of_iso("2026-12-12"), Some(1_797_033_600_000));
        assert_eq!(utc_ms_of_iso("jutro"), None);
        assert_eq!(utc_ms_of_iso("2026-13-01"), None);
    }
}

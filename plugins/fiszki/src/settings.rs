use std::rc::Rc;

use brulion_plugin_sdk::{Map, Value};

use crate::fsrs::{FsrsWeights, fnv1a32, value_to_f64};
use crate::i18n::{grade_word, is_lua_space, lower, minutes_of, now_minutes, trim};
use crate::tracked::Store;

#[derive(Debug, Clone)]
pub struct InlineSep {
    pub sep: String,
    pub kind: &'static str,
}

#[derive(Debug, Clone)]
pub struct ClozePattern {
    pub open: String,
    pub close: String,
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub tags: Vec<String>,
    pub new_per_day: i64,
    pub retention: f64,
    pub max_interval: i64,
    pub learning: Vec<f64>,
    pub relearning: Vec<f64>,
    pub fuzz: bool,
    pub type_answer: bool,
    pub clozes_as_inputs: bool,
    pub inline: Vec<InlineSep>,
    pub multi: String,
    pub multi_rev: String,
    pub end_marker: String,
    pub cloze_highlights: bool,
    pub cloze_bold: bool,
    pub cloze_curly: bool,
    pub cloze_patterns: Vec<ClozePattern>,
    pub folders_as_decks: bool,
    pub parse_key: String,
    pub review_tags: Vec<String>,
    pub tags_to_ignore: Vec<String>,
    pub note_tags_to_ignore: Vec<String>,
    pub folders_to_ignore: Vec<String>,
    pub open_random_note: bool,
    pub base_ease: i64,
    pub easy_bonus: f64,
    pub lapses_interval_change: f64,
    pub max_note_interval: i64,
    pub load_balance: bool,
    pub weights: FsrsWeights,
    /// The recall fork's `tracked_files.json` (the option `trackedFiles`: its text), if given and
    /// readable.
    pub tracked: Option<Rc<Store>>,
}

#[derive(Clone, Copy)]
enum SplitMode {
    CommaOrSpace,
    Newline,
    CommaOrNewline,
}

fn word_list(given: Option<&Value>, mode: SplitMode) -> Vec<String> {
    let mut raw: Vec<&str> = Vec::new();
    match given {
        Some(Value::Array(arr)) => {
            for item in arr {
                if let Some(s) = item.as_str() {
                    raw.push(s);
                }
            }
        }
        Some(Value::String(s)) => match mode {
            SplitMode::CommaOrSpace => {
                for p in s.split(|c: char| c == ',' || (c.is_ascii() && is_lua_space(c as u8))) {
                    if !p.is_empty() {
                        raw.push(p);
                    }
                }
            }
            SplitMode::Newline => {
                for p in s.split('\n') {
                    if !p.is_empty() {
                        raw.push(p);
                    }
                }
            }
            SplitMode::CommaOrNewline => {
                for p in s.split([',', '\n']) {
                    if !p.is_empty() {
                        raw.push(p);
                    }
                }
            }
        },
        _ => {}
    }

    let mut out = Vec::new();
    for item in raw {
        let w = trim(item);
        if !w.is_empty() && !out.iter().any(|x| x == w) {
            out.push(w.to_string());
        }
    }
    out
}

fn cloze_patterns_of(given: Option<&Value>) -> Vec<ClozePattern> {
    let mut out = Vec::new();
    for p in word_list(given, SplitMode::Newline) {
        if let Some(at) = p.find("answer") {
            let before = &p[..at];
            let open = before.strip_suffix("[123;;]").unwrap_or(before);
            let after = &p[at + 6..];
            let close = after.strip_prefix("[;;hint]").unwrap_or(after);
            if !open.is_empty() && !close.is_empty() {
                out.push(ClozePattern {
                    open: open.to_string(),
                    close: close.to_string(),
                });
            }
        }
    }
    out
}

fn tag_list(given: Option<&Value>) -> Vec<String> {
    let mut out = Vec::new();
    for t in word_list(given, SplitMode::CommaOrSpace) {
        let stripped = trim(t.strip_prefix('#').unwrap_or(&t));
        let tag = lower(stripped);
        if !tag.is_empty() && !out.contains(&tag) {
            out.push(tag);
        }
    }
    out
}

fn num_setting(args: &Map<String, Value>, key: &str, default: f64, lo: f64, hi: f64) -> f64 {
    match args.get(key).and_then(value_to_f64) {
        Some(x) => x.clamp(lo, hi),
        None => default,
    }
}

fn text_setting(args: &Map<String, Value>, key: &str, default: &str) -> String {
    match args.get(key) {
        Some(Value::String(v)) if v.len() <= 40 && !v.contains(['\r', '\n']) => v.clone(),
        _ => default.to_string(),
    }
}

pub fn flag_setting(args: &Map<String, Value>, key: &str, default: bool) -> bool {
    match args.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) if s == "true" => true,
        Some(Value::String(s)) if s == "false" => false,
        _ => default,
    }
}

pub fn settings_of(args: &Map<String, Value>) -> Settings {
    let mut clean = tag_list(args.get("tags"));
    if clean.is_empty() {
        clean = vec!["flashcards".to_string(), "fiszki".to_string()];
    }

    let weights = FsrsWeights::from_value(args.get("fsrsWeights"));
    let given_ret = args.get("retention").and_then(value_to_f64);
    let retention = match given_ret {
        Some(r) => {
            let r = if r > 1.0 { r / 100.0 } else { r };
            r.clamp(0.7, 0.99)
        }
        None => 0.9,
    };

    let single = text_setting(args, "singleLineSeparator", "::");
    let single_rev = text_setting(args, "singleLineReversedSeparator", ":::");
    let mut inline = Vec::new();
    if !single.is_empty() {
        inline.push(InlineSep {
            sep: single.clone(),
            kind: "basic",
        });
    }
    if !single_rev.is_empty() {
        inline.push(InlineSep {
            sep: single_rev.clone(),
            kind: "reversed",
        });
    }
    inline.sort_by(|x, y| {
        y.sep
            .len()
            .cmp(&x.sep.len())
            .then_with(|| (y.kind == "basic").cmp(&(x.kind == "basic")))
    });

    let multi = trim(&text_setting(args, "multilineSeparator", "?")).to_string();
    let multi_rev = trim(&text_setting(args, "multilineReversedSeparator", "??")).to_string();
    let end_marker = trim(&text_setting(args, "multilineEndMarker", "")).to_string();
    let highlights = flag_setting(args, "clozeHighlights", true);
    let bold = flag_setting(args, "clozeBold", false);
    let curly = flag_setting(args, "clozeCurly", false);
    let folders = flag_setting(args, "foldersAsDecks", false);

    let mut review_tags = tag_list(args.get("reviewTags"));
    if review_tags.is_empty() {
        review_tags.push("review".to_string());
    }

    let tags_to_ignore = tag_list(args.get("tagsToIgnore"));
    let note_tags_to_ignore = tag_list(args.get("noteTagsToIgnore"));
    let folders_to_ignore = word_list(args.get("foldersToIgnore"), SplitMode::CommaOrNewline);
    let raw_cloze_patterns = word_list(args.get("clozePatterns"), SplitMode::Newline);
    let tracked_text = args
        .get("trackedFiles")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let tracked = Store::parse(&tracked_text).map(Rc::new);

    let parse_key = [
        clean.join(","),
        single,
        single_rev,
        multi.clone(),
        multi_rev.clone(),
        end_marker.clone(),
        if highlights { "h" } else { "-" }.to_string(),
        if bold { "b" } else { "-" }.to_string(),
        if curly { "c" } else { "-" }.to_string(),
        if folders { "f" } else { "-" }.to_string(),
        tags_to_ignore.join(","),
        raw_cloze_patterns.join("\t"),
        folders_to_ignore.join(","),
        format!("{:x}", fnv1a32(&tracked_text)),
    ]
    .join("\n");

    let fuzz = match args.get("fuzz") {
        Some(Value::Bool(false)) => false,
        Some(Value::String(s)) if s == "false" => false,
        _ => true,
    };

    Settings {
        tags: clean,
        inline,
        multi,
        multi_rev,
        end_marker,
        cloze_highlights: highlights,
        cloze_bold: bold,
        cloze_curly: curly,
        cloze_patterns: cloze_patterns_of(args.get("clozePatterns")),
        folders_as_decks: folders,
        parse_key,
        review_tags,
        tags_to_ignore,
        note_tags_to_ignore,
        folders_to_ignore,
        open_random_note: flag_setting(args, "openRandomNote", false),
        base_ease: num_setting(args, "baseEase", 250.0, 130.0, 1000.0).floor() as i64,
        easy_bonus: num_setting(args, "easyBonus", 1.3, 1.0, 5.0),
        lapses_interval_change: num_setting(args, "lapsesIntervalChange", 0.5, 0.1, 1.0),
        max_note_interval: num_setting(args, "maxNoteInterval", 36525.0, 1.0, 36525.0).floor()
            as i64,
        load_balance: flag_setting(args, "loadBalance", true),
        new_per_day: num_setting(args, "newPerDay", 20.0, 0.0, 9999.0).floor() as i64,
        retention,
        max_interval: num_setting(args, "maxInterval", 36500.0, 1.0, 36500.0).floor() as i64,
        learning: vec![1.0, 10.0],
        relearning: vec![10.0],
        fuzz,
        type_answer: flag_setting(args, "typeAnswer", false),
        clozes_as_inputs: flag_setting(args, "clozesAsInputs", false),
        weights,
        tracked,
    }
}

pub fn number_param(params: &Map<String, Value>, key: &str) -> i64 {
    match params.get(key).and_then(value_to_f64) {
        Some(x) => (x.floor() as i64).max(0),
        None => 0,
    }
}

pub fn grade_of(word: Option<&Value>) -> Option<i32> {
    let v = word?;
    if let Some(n) = value_to_f64(v) {
        if (1.0..=4.0).contains(&n) && n == n.floor() {
            return Some(n as i32);
        }
        return None;
    }
    let s = v.as_str()?;
    grade_word(&lower(trim(s)))
}

pub fn at_of(args: &Map<String, Value>) -> Result<i64, String> {
    if let Some(s) = args.get("at").and_then(Value::as_str)
        && let Some(m) = minutes_of(s)
    {
        return Ok(m);
    }
    now_minutes()
}

/// Normalizes an optional `language` parameter (`"en"`, `"pl"`, `"de"`, or locale tag like `"pl-PL"`).
pub fn language_of(args: &Map<String, Value>) -> Option<&'static str> {
    let raw = args.get("language").and_then(Value::as_str)?;
    let low = lower(trim(raw));
    let primary = low.split(['-', '_']).next().unwrap_or("");
    match primary {
        "en" => Some("en"),
        "pl" => Some("pl"),
        "de" => Some("de"),
        _ => None,
    }
}

pub fn args_of(params: &Value) -> Map<String, Value> {
    let Some(obj) = params.as_object() else {
        return Map::new();
    };
    if let Some(a) = obj.get("args") {
        return a.as_object().cloned().unwrap_or_default();
    }
    if obj.contains_key("selection") || obj.contains_key("block") {
        return Map::new();
    }
    obj.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_plugin_sdk::json;

    #[test]
    fn language_of_normalizes_supported_codes_and_ignores_unknown() {
        let map = |v: Value| v.as_object().cloned().unwrap_or_default();
        assert_eq!(language_of(&map(json!({"language": "pl"}))), Some("pl"));
        assert_eq!(
            language_of(&map(json!({"language": " PL-pl "}))),
            Some("pl")
        );
        assert_eq!(language_of(&map(json!({"language": "de_DE"}))), Some("de"));
        assert_eq!(language_of(&map(json!({"language": "en"}))), Some("en"));
        assert_eq!(language_of(&map(json!({"language": "fr"}))), None);
        assert_eq!(language_of(&map(json!({"language": ""}))), None);
        assert_eq!(language_of(&map(json!({}))), None);
    }
}

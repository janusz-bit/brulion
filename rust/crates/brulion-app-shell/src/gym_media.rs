//! Exercise photos and videos for `gym.summary`: the free-exercise-db start and end frames of the
//! bundled catalog (`brulion-extensions/builtin/exercises.json`, Unlicense) and the photos, videos
//! and links an exercise note carries — its `video::` / `media::` properties and the attachments
//! embedded in it (`![[przysiad.mp4]]`).
//!
//! Notes come from untrusted sources (imports, sync): a target becomes media only as a notebook
//! attachment the index resolves (never outside the notebook: no `..`, no absolute path) or as an
//! `https://` address; every other scheme (`javascript:`, `data:`, `file:`, `http:`) is dropped.
//! The frontend turns a notebook path into a URL with its vault asset mechanism
//! (`web/src/shell/assetUrls.ts`), never as HTML.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use brulion_extensions::builtin::builtin_extension;
use brulion_index::VaultIndex;
use brulion_markdown::value::Value;
use brulion_text::fold_key;
use serde::Deserialize;

use crate::protocol::{GymExerciseMediaDto, GymMediaDto, GymMediaKind};

/// Properties of an exercise note whose values are media (English, Polish, German).
/// Videos first, then the rest: the order a note's media are shown in.
pub(crate) const MEDIA_KEYS: &[&str] = &[
    "video", "videos", "wideo", "film", "filmy", "nagranie", "media", "medien", "foto", "photo",
    "zdjecie", "bild",
];
/// Properties naming the catalog exercise a note is about (`katalog:: back-squat`).
const CATALOG_KEYS: &[&str] = &["katalog", "catalog"];
/// At most this many media items of one note.
pub(crate) const MAX_NOTE_MEDIA: usize = 12;
/// At most this many exercise notes with media in one summary.
const MAX_MEDIA_NOTES: usize = 500;
/// At most this many catalog frames of one exercise.
const MAX_PICTURES: usize = 8;
const MAX_TARGET_LEN: usize = 1024;

const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "avif", "bmp"];
const VIDEO_EXTENSIONS: &[&str] = &["mp4", "m4v", "webm", "ogv", "mov"];

// ---- The catalog's frames ------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
struct RawSource {
    #[serde(default)]
    pictures: String,
}

#[derive(Debug, Deserialize)]
struct RawExercise {
    #[serde(default)]
    id: String,
    #[serde(default)]
    pl: String,
    #[serde(default)]
    en: String,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    pictures: usize,
}

#[derive(Debug, Default, Deserialize)]
struct RawCatalog {
    #[serde(default)]
    source: RawSource,
    #[serde(default)]
    exercises: Vec<RawExercise>,
}

/// The free-exercise-db frames of the bundled catalog, found by an exercise's id, Polish or
/// English name or alias (any case, any diacritics).
#[derive(Debug, Default)]
pub(crate) struct CatalogPictures {
    entries: Vec<(String, Vec<String>)>,
    by_key: HashMap<String, usize>,
}

impl CatalogPictures {
    /// The bundled catalog's, read once.
    pub(crate) fn bundled() -> &'static CatalogPictures {
        static PICTURES: OnceLock<CatalogPictures> = OnceLock::new();
        PICTURES.get_or_init(|| {
            let gym = builtin_extension("silownia");
            let text = gym
                .data
                .get("exercises")
                .and_then(|d| d.embedded_text())
                .unwrap_or_default();
            CatalogPictures::from_json(&text)
        })
    }

    /// Parses `exercises.json`; malformed text gives an empty table.
    pub(crate) fn from_json(text: &str) -> CatalogPictures {
        let raw: RawCatalog = serde_json::from_str(text).unwrap_or_default();
        let mut out = CatalogPictures::default();
        // Ids and primary names before aliases (an alias never hides an exercise's own name).
        for item in &raw.exercises {
            if item.id.trim().is_empty() {
                continue;
            }
            let urls = match item.source.as_deref() {
                Some(source) => picture_urls(&raw.source.pictures, source, item.pictures),
                None => Vec::new(),
            };
            let at = out.entries.len();
            out.entries.push((item.id.clone(), urls));
            for name in [&item.id, &item.pl, &item.en] {
                let key = fold_key(name.trim());
                if !key.is_empty() {
                    out.by_key.entry(key).or_insert(at);
                }
            }
        }
        for (at, item) in raw
            .exercises
            .iter()
            .filter(|i| !i.id.trim().is_empty())
            .enumerate()
        {
            for alias in &item.aliases {
                let key = fold_key(alias.trim());
                if !key.is_empty() {
                    out.by_key.entry(key).or_insert(at);
                }
            }
        }
        out
    }

    /// The catalog id and frames of the exercise `name` (an id, a name or an alias).
    pub(crate) fn lookup(&self, name: &str) -> Option<(&str, &[String])> {
        let at = *self.by_key.get(&fold_key(name.trim()))?;
        self.entries
            .get(at)
            .map(|(id, urls)| (id.as_str(), urls.as_slice()))
    }
}

/// The catalog frames of an exercise (`<base><source>/<i>.jpg`), empty when the base is not an
/// `https://` folder or the source is not a plain free-exercise-db folder name.
pub fn picture_urls(base: &str, source: &str, count: usize) -> Vec<String> {
    let base = base.trim();
    if !base.starts_with("https://")
        || !base.ends_with('/')
        || base.chars().any(char::is_whitespace)
    {
        return Vec::new();
    }
    let source = source.trim();
    let plain = !source.is_empty()
        && source != "."
        && source != ".."
        && source
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '(' | ')' | ',' | '\''));
    if !plain {
        return Vec::new();
    }
    (0..count.min(MAX_PICTURES))
        .map(|i| format!("{base}{source}/{i}.jpg"))
        .collect()
}

// ---- An exercise note's media ----------------------------------------------------------------------

/// A cleaned target: an `https://` address or a notebook-relative path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    Remote(String),
    Local(String),
}

/// A property value's items: split at commas, semicolons and line ends.
pub(crate) fn split_values(raw: &str) -> Vec<String> {
    raw.split([',', ';', '\n', '\r'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn hex_value(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// `%20`-style escapes decoded; `None` when the result is not UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    if !text.contains('%') {
        return Some(text.to_string());
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex_value(bytes[i + 1]), hex_value(bytes[i + 2]))
        {
            out.push(h * 16 + l);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).ok()
}

/// Does `text` start with a URL scheme (`javascript:`, `data:`, `C:`)?
fn has_scheme(text: &str) -> bool {
    let b = text.as_bytes();
    if b.is_empty() || !b[0].is_ascii_alphabetic() {
        return false;
    }
    let mut i = 1;
    while i < b.len() && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'+' | b'.' | b'-')) {
        i += 1;
    }
    i < b.len() && b[i] == b':'
}

/// The link inside a written target: `[[x|alias]]`, `![[x]]`, `[text](x)`, `![alt](x "title")`,
/// `<x>` or `x` itself.
fn unwrap_link(raw: &str) -> &str {
    let mut s = raw.trim();
    if let Some(rest) = s.strip_prefix('!') {
        s = rest.trim_start();
    }
    if let Some(inner) = s.strip_prefix("[[").and_then(|r| r.strip_suffix("]]")) {
        return inner.split('|').next().unwrap_or(inner).trim();
    }
    if s.starts_with('[')
        && s.ends_with(')')
        && let Some(open) = s.find("](")
    {
        let inner = s[open + 2..s.len() - 1].trim();
        let inner = match inner.find(" \"") {
            Some(at) => &inner[..at],
            None => inner,
        };
        return inner.trim();
    }
    if let Some(inner) = s.strip_prefix('<').and_then(|r| r.strip_suffix('>')) {
        return inner.trim();
    }
    s
}

/// A target as written in a property or an embed, cleaned and checked; `None` for anything that
/// is neither an `https://` address nor a notebook path inside the notebook.
pub(crate) fn clean_target(raw: &str) -> Option<Target> {
    let s = unwrap_link(raw);
    if s.is_empty() || s.len() > MAX_TARGET_LEN || s.chars().any(char::is_control) {
        return None;
    }
    if s.to_ascii_lowercase().starts_with("https://") {
        let rest = &s["https://".len()..];
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        if host.is_empty() || s.chars().any(char::is_whitespace) || host.contains('@') {
            return None;
        }
        return Some(Target::Remote(s.to_string()));
    }
    if has_scheme(s) || s.starts_with("//") {
        return None;
    }
    let s = s.split('#').next().unwrap_or("");
    let decoded = percent_decode(s)?;
    let path = decoded.replace('\\', "/");
    if path.starts_with('/') || path.starts_with('~') || has_scheme(&path) {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            p => parts.push(p),
        }
    }
    if parts.is_empty() {
        return None;
    }
    Some(Target::Local(parts.join("/")))
}

fn extension_of(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let name = name.split(['?', '#']).next().unwrap_or(name);
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext.to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// Image or video by the file's extension.
pub(crate) fn kind_of(path: &str) -> Option<GymMediaKind> {
    let ext = extension_of(path);
    if IMAGE_EXTENSIONS.contains(&ext.as_str()) {
        Some(GymMediaKind::Image)
    } else if VIDEO_EXTENSIONS.contains(&ext.as_str()) {
        Some(GymMediaKind::Video)
    } else {
        None
    }
}

fn file_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

fn host_of(url: &str) -> String {
    url.split_once("://")
        .map_or(url, |(_, rest)| rest)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .to_string()
}

/// The targets of the embeds in a note (`![[x]]`, `![alt](x)`), outside fenced code.
pub(crate) fn embedded_targets(content: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut fence: Option<&str> = None;
    for line in content.lines() {
        let trimmed = line.trim_start();
        let marker = if trimmed.starts_with("```") {
            Some("```")
        } else if trimmed.starts_with("~~~") {
            Some("~~~")
        } else {
            None
        };
        if let Some(m) = marker {
            match fence {
                Some(open) if open == m => fence = None,
                None => fence = Some(m),
                _ => {}
            }
            continue;
        }
        if fence.is_some() {
            continue;
        }
        let mut rest = line;
        while let Some(at) = rest.find('!') {
            let after = &rest[at + 1..];
            if let Some(inner) = after.strip_prefix("[[") {
                if let Some(end) = inner.find("]]") {
                    out.push(format!("[[{}]]", &inner[..end]));
                    rest = &inner[end + 2..];
                    continue;
                }
            } else if after.starts_with('[')
                && let Some(close) = after.find("](")
                && let Some(end) = after[close + 2..].find(')')
            {
                out.push(format!("[x]({})", &after[close + 2..close + 2 + end]));
                rest = &after[close + 2 + end + 1..];
                continue;
            }
            rest = after;
        }
    }
    out
}

/// Is `key` one of [`MEDIA_KEYS`] (any case)?
/// Where `key` stands in [`MEDIA_KEYS`] (any case), when it is one.
pub(crate) fn media_key_rank(key: &str) -> Option<usize> {
    let k = key.trim().to_lowercase();
    MEDIA_KEYS.iter().position(|m| *m == k)
}

pub(crate) fn is_media_key(key: &str) -> bool {
    MEDIA_KEYS.contains(&key.trim().to_lowercase().as_str())
}

/// One written target as media: an attachment `resolve` finds in the notebook (else a missing
/// one), or an `https://` address (a picture, or a link opened in the browser).
fn media_item(raw: &str, resolve: &dyn Fn(&str) -> Option<String>) -> Option<GymMediaDto> {
    match clean_target(raw)? {
        Target::Remote(url) => Some(GymMediaDto {
            kind: match kind_of(&url) {
                Some(GymMediaKind::Image) => GymMediaKind::Image,
                _ => GymMediaKind::Link,
            },
            label: host_of(&url),
            src: url,
            remote: true,
            missing: false,
        }),
        Target::Local(path) => {
            let kind = kind_of(&path)?;
            match resolve(&path).filter(|found| kind_of(found).is_some()) {
                Some(found) => Some(GymMediaDto {
                    kind,
                    label: file_name(&found),
                    src: found,
                    remote: false,
                    missing: false,
                }),
                None => Some(GymMediaDto {
                    kind,
                    label: file_name(&path),
                    src: path,
                    remote: false,
                    missing: true,
                }),
            }
        }
    }
}

/// The media of a note: its media properties' items first, then its embeds; each once, at most
/// [`MAX_NOTE_MEDIA`]. `resolve` finds a notebook path's attachment.
pub(crate) fn note_media(
    props: &[(String, String)],
    content: &str,
    resolve: &dyn Fn(&str) -> Option<String>,
) -> Vec<GymMediaDto> {
    // The host lists properties by name: put them in MEDIA_KEYS' order (videos first).
    let mut keyed: Vec<(usize, &String)> = props
        .iter()
        .filter_map(|(key, value)| media_key_rank(key).map(|rank| (rank, value)))
        .collect();
    keyed.sort_by_key(|(rank, _)| *rank);
    let mut raws: Vec<String> = Vec::new();
    for (_, value) in keyed {
        raws.extend(split_values(value));
    }
    raws.extend(embedded_targets(content));
    let mut out: Vec<GymMediaDto> = Vec::new();
    for raw in raws {
        if out.len() >= MAX_NOTE_MEDIA {
            break;
        }
        let Some(item) = media_item(&raw, resolve) else {
            continue;
        };
        if !out.iter().any(|o| o.src == item.src) {
            out.push(item);
        }
    }
    out
}

fn property_strings(value: &Value) -> Vec<String> {
    match value {
        Value::StringList(_) | Value::List(_) => value.to_string_list(),
        other => vec![other.to_qstring()],
    }
}

/// The notes of the notebook that carry media for an exercise: a note with a media property, or
/// a note about an exercise (named as one in `exercise_keys` — folded names — or naming a catalog
/// exercise with `katalog::`) that embeds pictures or videos. Journals are left out.
pub(crate) fn collect_exercise_media(
    index: &VaultIndex,
    exercise_keys: &HashSet<String>,
) -> Vec<GymExerciseMediaDto> {
    let mut out: Vec<GymExerciseMediaDto> = Vec::new();
    index.for_each_note(|path, note| {
        if out.len() >= MAX_MEDIA_NOTES || note.journal_date.is_some() {
            return;
        }
        let mut props: Vec<(String, String)> = Vec::new();
        let mut catalog_id: Option<String> = None;
        let mut has_media_key = false;
        for (key, value) in &note.properties {
            let k = key.trim().to_lowercase();
            if CATALOG_KEYS.contains(&k.as_str()) {
                catalog_id = value
                    .to_qstring()
                    .split(',')
                    .next()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
            }
            if is_media_key(&k) {
                has_media_key = true;
                props.push((k, property_strings(value).join(", ")));
            }
        }
        let about_exercise = catalog_id.is_some() || exercise_keys.contains(&fold_key(&note.title));
        if !has_media_key && !about_exercise {
            return;
        }
        let content = index.content(path).unwrap_or_default();
        if !has_media_key && !content.contains("![") {
            return;
        }
        let resolve = |target: &str| index.resolve_link(target, path).map(|p| p.to_string());
        let media = note_media(&props, &content, &resolve);
        if media.is_empty() {
            return;
        }
        out.push(GymExerciseMediaDto {
            name: note.title.clone(),
            page_id: path.to_string(),
            catalog_id,
            aliases: note.aliases.clone(),
            media,
        });
    });
    out
}

/// The media of the exercise named `name` (or the catalog exercise `catalog_id`): the note of
/// that name or alias first, else a note that names the catalog exercise.
pub(crate) fn media_for<'a>(
    notes: &'a [GymExerciseMediaDto],
    name: &str,
    catalog_id: Option<&str>,
) -> Option<&'a GymExerciseMediaDto> {
    let key = fold_key(name.trim());
    notes
        .iter()
        .find(|n| fold_key(&n.name) == key || n.aliases.iter().any(|a| fold_key(a) == key))
        .or_else(|| {
            let id = catalog_id?;
            notes.iter().find(|n| n.catalog_id.as_deref() == Some(id))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "https://raw.githubusercontent.com/yuhonas/free-exercise-db/abc/exercises/";

    fn props(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn bundled_catalog_finds_frames_by_id_name_and_alias() {
        let pictures = CatalogPictures::bundled();
        let (id, urls) = pictures.lookup("back-squat").expect("back-squat");
        assert_eq!(id, "back-squat");
        assert_eq!(urls.len(), 2);
        assert!(urls[0].starts_with("https://raw.githubusercontent.com/yuhonas/free-exercise-db/"));
        assert!(urls[0].ends_with("/Barbell_Squat/0.jpg"));
        assert!(urls[1].ends_with("/Barbell_Squat/1.jpg"));
        assert_eq!(
            pictures.lookup("PRZYSIAD ZE SZTANGĄ").map(|p| p.0),
            Some("back-squat")
        );
        assert_eq!(
            pictures.lookup("przysiad ze sztanga").map(|p| p.0),
            Some("back-squat")
        );
        assert_eq!(pictures.lookup("Przysiad").map(|p| p.0), Some("back-squat"));
        assert_eq!(
            pictures.lookup("Back squat").map(|p| p.0),
            Some("back-squat")
        );
        // In the catalog without frames.
        let (_, none) = pictures
            .lookup("kettlebell-swing")
            .expect("kettlebell-swing");
        assert!(none.is_empty());
        assert!(pictures.lookup("Rzut beretem").is_none());
        assert!(pictures.lookup("").is_none());
    }

    #[test]
    fn malformed_catalog_json_is_empty() {
        assert!(
            CatalogPictures::from_json("{not json")
                .lookup("back-squat")
                .is_none()
        );
        let hostile = CatalogPictures::from_json(
            r#"{"source":{"pictures":"javascript:alert(1)//"},"exercises":[{"id":"x","pl":"Iks","source":"A","pictures":2},{"id":"y","source":"../../etc","pictures":2},{"pl":"bez id"}]}"#,
        );
        assert_eq!(hostile.lookup("Iks").map(|p| p.1.len()), Some(0));
        assert_eq!(hostile.lookup("y").map(|p| p.1.len()), Some(0));
        assert!(hostile.lookup("bez id").is_none());
    }

    #[test]
    fn picture_urls_are_https_frames_only() {
        assert_eq!(
            picture_urls(BASE, "3_4_Sit-Up", 2),
            vec![
                format!("{BASE}3_4_Sit-Up/0.jpg"),
                format!("{BASE}3_4_Sit-Up/1.jpg")
            ]
        );
        assert_eq!(picture_urls(BASE, "Squat", 99).len(), MAX_PICTURES);
        assert!(picture_urls("http://x.example/", "Squat", 2).is_empty());
        assert!(picture_urls(BASE, "a/b", 2).is_empty());
        assert!(picture_urls(BASE, "..", 2).is_empty());
        assert!(picture_urls(BASE, "Zażółć", 2).is_empty());
    }

    #[test]
    fn clean_target_refuses_unsafe_schemes_and_paths() {
        assert_eq!(
            clean_target("[[filmy/przysiad źle.mp4|film]]"),
            Some(Target::Local("filmy/przysiad źle.mp4".into()))
        );
        assert_eq!(
            clean_target("![x](zdj%C4%99cia/a%20b.jpg \"tytuł\")"),
            Some(Target::Local("zdjęcia/a b.jpg".into()))
        );
        assert_eq!(
            clean_target("https://youtu.be/abc"),
            Some(Target::Remote("https://youtu.be/abc".into()))
        );
        for bad in [
            "javascript:alert(1)",
            "data:video/mp4;base64,AAAA",
            "file:///etc/passwd.mp4",
            "http://example.com/a.mp4",
            "/etc/a.png",
            "C:\\a.mp4",
            "../a.mp4",
            "a/../../b.mp4",
            "//host/a.png",
            "https://user@host/a.png",
            "",
            "\u{7}.mp4",
        ] {
            assert_eq!(clean_target(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn note_media_resolves_and_marks_missing() {
        let resolve = |t: &str| match t {
            "przysiad-bok.mp4" => Some("assets/przysiad-bok.mp4".to_string()),
            "łydki.jpg" => Some("Ćwiczenia/łydki.jpg".to_string()),
            "notatka" => Some("notatka.md".to_string()),
            _ => None,
        };
        let media = note_media(
            &props(&[
                ("Video", "[[przysiad-bok.mp4]], https://youtu.be/xyz"),
                ("wideo", "javascript:alert(1); brak.webm"),
            ]),
            "Opis ąćęłńóśźż ![[łydki.jpg]] ![[przysiad-bok.mp4]]\n```\n![[kod.mp4]]\n```\n![](https://example.com/a.png)",
            &resolve,
        );
        let got: Vec<(GymMediaKind, &str, bool, bool)> = media
            .iter()
            .map(|m| (m.kind, m.src.as_str(), m.remote, m.missing))
            .collect();
        assert_eq!(
            got,
            vec![
                (GymMediaKind::Video, "assets/przysiad-bok.mp4", false, false),
                (GymMediaKind::Link, "https://youtu.be/xyz", true, false),
                (GymMediaKind::Video, "brak.webm", false, true),
                (GymMediaKind::Image, "Ćwiczenia/łydki.jpg", false, false),
                (
                    GymMediaKind::Image,
                    "https://example.com/a.png",
                    true,
                    false
                ),
            ]
        );
        assert_eq!(media[3].label, "łydki.jpg");
        let many: String = (0..30).map(|i| format!("![[f{i}.png]] ")).collect();
        assert_eq!(note_media(&[], &many, &|_| None).len(), MAX_NOTE_MEDIA);
        assert!(note_media(&props(&[("muscles", "quads")]), "tekst", &|_| None).is_empty());
    }
}

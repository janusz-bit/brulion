//! Exercise media: the catalog's photos (free-exercise-db start and end frames) and the photos,
//! videos and links an exercise note carries — its `video::` / `media::` properties and the
//! attachments embedded in it (`![[przysiad.mp4]]`, `![start](zdjęcia/przysiad.jpg)`).
//!
//! Everything here is pure (text in, values out) so it is tested natively; the host calls that
//! read the note live in [`exercise_note_media`]. Notes come from untrusted sources (imports,
//! sync), so a target is only ever a notebook path without `..` or an `https://` address: every
//! other scheme (`javascript:`, `data:`, `file:`, `http:`) and absolute paths are dropped.

use brulion_plugin_sdk::prelude::*;

/// Properties of an exercise note whose values are media (English, Polish, German).
/// Videos first, then the rest: the order a note's media are shown in.
pub const MEDIA_KEYS: &[&str] = &[
    "video", "videos", "wideo", "film", "filmy", "nagranie", "media", "medien", "foto", "photo",
    "zdjecie", "zdjęcie", "bild",
];

/// At most this many media items of one note are shown.
pub const MAX_NOTE_MEDIA: usize = 12;
/// At most this many catalog frames of one exercise.
pub const MAX_PICTURES: usize = 8;
/// Longer targets are not paths anybody wrote.
const MAX_TARGET_LEN: usize = 1024;

const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "avif", "bmp"];
const VIDEO_EXTENSIONS: &[&str] = &["mp4", "m4v", "webm", "ogv", "mov"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Video,
    /// An `https://` address that is not a picture (a video site): opened in the browser.
    Link,
}

impl MediaKind {
    pub fn as_str(self) -> &'static str {
        match self {
            MediaKind::Image => "image",
            MediaKind::Video => "video",
            MediaKind::Link => "link",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaItem {
    pub kind: MediaKind,
    /// A notebook path (`remote == false`) or an `https://` address.
    pub src: String,
    pub remote: bool,
    /// A notebook file the note names but the notebook does not have.
    pub missing: bool,
    /// Its file name, or the address's host.
    pub label: String,
}

impl MediaItem {
    pub fn to_json(&self) -> Value {
        json!({
            "kind": self.kind.as_str(),
            "src": self.src,
            "remote": self.remote,
            "missing": self.missing,
            "label": self.label,
        })
    }
}

/// A cleaned target: an `https://` address or a notebook-relative path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Remote(String),
    Local(String),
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

/// A property value's items: split at commas, semicolons and line ends.
pub fn split_values(raw: &str) -> Vec<String> {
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

/// `%20`-style escapes decoded (Markdown links write spaces so); `None` when the result is not
/// UTF-8.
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
        let inner = &s[open + 2..s.len() - 1];
        let inner = inner.trim();
        // `(path "title")`: the path alone.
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
pub fn clean_target(raw: &str) -> Option<Target> {
    let s = unwrap_link(raw);
    if s.is_empty() || s.len() > MAX_TARGET_LEN || s.chars().any(char::is_control) {
        return None;
    }
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("https://") {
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
    // A local path: no fragment, no query, slashes forward.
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
pub fn kind_of(path: &str) -> Option<MediaKind> {
    let ext = extension_of(path);
    if IMAGE_EXTENSIONS.contains(&ext.as_str()) {
        Some(MediaKind::Image)
    } else if VIDEO_EXTENSIONS.contains(&ext.as_str()) {
        Some(MediaKind::Video)
    } else {
        None
    }
}

fn file_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

fn host_of(url: &str) -> String {
    url.split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(url)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .to_string()
}

/// The targets of the embeds in a note (`![[x]]`, `![alt](x)`), outside fenced code.
pub fn embedded_targets(content: &str) -> Vec<String> {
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
                let target = &after[close + 2..close + 2 + end];
                out.push(format!("[x]({target})"));
                rest = &after[close + 2 + end + 1..];
                continue;
            }
            rest = after;
        }
    }
    out
}

/// The notebook attachment a local target names: the path itself, the path beside the note, then
/// the same names ignoring case, then a file of that name anywhere (shortest path first).
pub fn resolve_local(target: &str, note_path: &str, attachments: &[String]) -> Option<String> {
    let folder = match note_path.rfind('/') {
        Some(at) => &note_path[..at],
        None => "",
    };
    let beside = if folder.is_empty() {
        target.to_string()
    } else {
        format!("{folder}/{target}")
    };
    for wanted in [target, beside.as_str()] {
        if let Some(hit) = attachments.iter().find(|a| a.as_str() == wanted) {
            return Some(hit.clone());
        }
    }
    let lower = target.to_lowercase();
    let beside_lower = beside.to_lowercase();
    if let Some(hit) = attachments.iter().find(|a| {
        let l = a.to_lowercase();
        l == lower || l == beside_lower
    }) {
        return Some(hit.clone());
    }
    let suffix = format!("/{lower}");
    attachments
        .iter()
        .filter(|a| a.to_lowercase().ends_with(&suffix))
        .min_by_key(|a| (a.chars().count(), a.as_str()))
        .cloned()
}

fn media_item(raw: &str, note_path: &str, attachments: &[String]) -> Option<MediaItem> {
    match clean_target(raw)? {
        Target::Remote(url) => {
            let kind = match kind_of(&url) {
                Some(MediaKind::Image) => MediaKind::Image,
                _ => MediaKind::Link,
            };
            Some(MediaItem {
                kind,
                label: host_of(&url),
                src: url,
                remote: true,
                missing: false,
            })
        }
        Target::Local(path) => {
            let kind = kind_of(&path)?;
            match resolve_local(&path, note_path, attachments) {
                Some(found) => Some(MediaItem {
                    kind,
                    label: file_name(&found),
                    src: found,
                    remote: false,
                    missing: false,
                }),
                None => Some(MediaItem {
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

/// Is `key` one of [`MEDIA_KEYS`] (any case)?
/// Where `key` stands in [`MEDIA_KEYS`] (any case), when it is one.
pub fn media_key_rank(key: &str) -> Option<usize> {
    let k = key.trim().to_lowercase();
    MEDIA_KEYS.iter().position(|m| *m == k)
}

pub fn is_media_key(key: &str) -> bool {
    let k = key.trim().to_lowercase();
    MEDIA_KEYS.contains(&k.as_str())
}

/// The media of an exercise note: its media properties' items first, then its embeds; each once,
/// at most [`MAX_NOTE_MEDIA`].
pub fn note_media(
    props: &[(String, String)],
    content: &str,
    note_path: &str,
    attachments: &[String],
) -> Vec<MediaItem> {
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

    let mut out: Vec<MediaItem> = Vec::new();
    for raw in raws {
        if out.len() >= MAX_NOTE_MEDIA {
            break;
        }
        let Some(item) = media_item(&raw, note_path, attachments) else {
            continue;
        };
        if out.iter().any(|o| o.src == item.src) {
            continue;
        }
        out.push(item);
    }
    out
}

/// Does the note say anything a media item could come from (cheap: before reading the
/// notebook's attachments)?
pub fn may_have_media(props: &[(String, String)], content: &str) -> bool {
    props.iter().any(|(k, _)| is_media_key(k)) || content.contains("![")
}

/// The media of the exercise note `name` (none when there is no such note). `attachments` is read
/// from the notebook once, the first time a note needs it.
pub fn exercise_note_media(
    name: &str,
    attachments: &mut Option<Vec<String>>,
) -> Result<Vec<MediaItem>, String> {
    if name.trim().is_empty() {
        return Ok(Vec::new());
    }
    let Some(page) = brulion::page(name)? else {
        return Ok(Vec::new());
    };
    let path = page.get("path").and_then(Value::as_str).unwrap_or("");
    if path.is_empty() {
        return Ok(Vec::new());
    }
    let props: Vec<(String, String)> = page
        .get("props")
        .and_then(Value::as_object)
        .map(|obj| {
            obj.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default();
    let content = brulion::read(name)?.unwrap_or_default();
    if !may_have_media(&props, &content) {
        return Ok(Vec::new());
    }
    if attachments.is_none() {
        *attachments = Some(brulion::attachments()?);
    }
    let list = attachments.as_deref().unwrap_or(&[]);
    Ok(note_media(&props, &content, path, list))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "https://raw.githubusercontent.com/yuhonas/free-exercise-db/abc/exercises/";

    fn atts(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn props(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn picture_urls_are_start_and_end_frames() {
        assert_eq!(
            picture_urls(BASE, "Barbell_Squat", 2),
            vec![
                format!("{BASE}Barbell_Squat/0.jpg"),
                format!("{BASE}Barbell_Squat/1.jpg")
            ]
        );
        assert_eq!(picture_urls(BASE, "3_4_Sit-Up", 50).len(), MAX_PICTURES);
        assert!(picture_urls(BASE, "Barbell_Squat", 0).is_empty());
    }

    #[test]
    fn picture_urls_refuse_unsafe_bases_and_sources() {
        assert!(picture_urls("http://example.com/", "Squat", 2).is_empty());
        assert!(picture_urls("javascript:alert(1)//", "Squat", 2).is_empty());
        assert!(picture_urls("https://example.com", "Squat", 2).is_empty());
        assert!(picture_urls(BASE, "../../etc", 2).is_empty());
        assert!(picture_urls(BASE, "a/b", 2).is_empty());
        assert!(picture_urls(BASE, "", 2).is_empty());
        assert!(picture_urls(BASE, "Przysiad ząb", 2).is_empty());
    }

    #[test]
    fn clean_target_keeps_https_and_notebook_paths_only() {
        assert_eq!(
            clean_target("https://youtu.be/abc"),
            Some(Target::Remote("https://youtu.be/abc".into()))
        );
        assert_eq!(
            clean_target("[[filmy/przysiad źle.mp4|mój film]]"),
            Some(Target::Local("filmy/przysiad źle.mp4".into()))
        );
        assert_eq!(
            clean_target("![start](zdj%C4%99cia/przysiad%20start.jpg)"),
            Some(Target::Local("zdjęcia/przysiad start.jpg".into()))
        );
        assert_eq!(
            clean_target("![[./assets\\wyciskanie.webm#t=3]]"),
            Some(Target::Local("assets/wyciskanie.webm".into()))
        );
        assert_eq!(
            clean_target("<ćwiczenia/łydki.png>"),
            Some(Target::Local("ćwiczenia/łydki.png".into()))
        );
        for bad in [
            "javascript:alert(1)",
            "JavaScript:alert(1)//x.mp4",
            "data:image/png;base64,AAAA",
            "file:///etc/passwd.png",
            "http://example.com/a.mp4",
            "vbscript:x",
            "/etc/shadow.png",
            "C:\\Users\\x.mp4",
            "../poza/notatnikiem.mp4",
            "filmy/../../x.mp4",
            "//evil.example/x.png",
            "https://",
            "https://user@evil.example/x.png",
            "https://example.com/a b.png",
            "",
            "   ",
            "[[]]",
            "line\u{0}break.mp4",
        ] {
            assert_eq!(clean_target(bad), None, "{bad:?} must be refused");
        }
        assert_eq!(clean_target(&"a".repeat(2000)), None);
    }

    #[test]
    fn kind_of_reads_the_extension() {
        assert_eq!(kind_of("a/Przysiad.MP4"), Some(MediaKind::Video));
        assert_eq!(kind_of("x.webm"), Some(MediaKind::Video));
        assert_eq!(kind_of("zdjęcie.JPeG"), Some(MediaKind::Image));
        assert_eq!(kind_of("notatka.md"), None);
        assert_eq!(kind_of(".mp4"), None);
        assert_eq!(kind_of("mp4"), None);
        assert_eq!(kind_of("plik.pdf"), None);
    }

    #[test]
    fn split_values_splits_lists() {
        assert_eq!(
            split_values(" a.mp4, b.jpg;c.webm\n\n d.png "),
            vec!["a.mp4", "b.jpg", "c.webm", "d.png"]
        );
        assert!(split_values(" , ;").is_empty());
    }

    #[test]
    fn embedded_targets_skip_code_and_plain_links() {
        let text = "Opis ćwiczenia.\n![[przysiad.mp4]] i ![bok](zdjęcia/bok.jpg)\n[[Zwykły link]] [tekst](x.mp4)\n```\n![[w kodzie.mp4]]\n```\n~~~\n![[też.png]]\n~~~\nKoniec ![[łydki.webp|200]]";
        assert_eq!(
            embedded_targets(text),
            vec![
                "[[przysiad.mp4]]",
                "[x](zdjęcia/bok.jpg)",
                "[[łydki.webp|200]]"
            ]
        );
        assert!(embedded_targets("![[niedomknięte.mp4").is_empty());
        assert!(embedded_targets("!").is_empty());
    }

    #[test]
    fn resolve_local_finds_the_file() {
        let list = atts(&[
            "assets/Przysiad.mp4",
            "Ćwiczenia/filmy/wyciskanie.webm",
            "deep/a/b/łydki.png",
            "x/łydki.png",
        ]);
        assert_eq!(
            resolve_local("assets/Przysiad.mp4", "Przysiad.md", &list).as_deref(),
            Some("assets/Przysiad.mp4")
        );
        assert_eq!(
            resolve_local("filmy/wyciskanie.webm", "Ćwiczenia/Wyciskanie.md", &list).as_deref(),
            Some("Ćwiczenia/filmy/wyciskanie.webm")
        );
        assert_eq!(
            resolve_local("assets/przysiad.MP4", "Przysiad.md", &list).as_deref(),
            Some("assets/Przysiad.mp4")
        );
        assert_eq!(
            resolve_local("ŁYDKI.png", "Łydki.md", &list).as_deref(),
            Some("x/łydki.png")
        );
        assert_eq!(resolve_local("brak.mp4", "Przysiad.md", &list), None);
    }

    #[test]
    fn note_media_reads_properties_then_embeds() {
        let list = atts(&["assets/przysiad-bok.mp4", "zdjęcia/przysiad.jpg"]);
        let media = note_media(
            &props(&[
                ("katalog", "back-squat"),
                ("Video", "[[przysiad-bok.mp4]], https://youtu.be/xyz"),
                (
                    "media",
                    "zdjęcia/przysiad.jpg; javascript:alert(1); brak.webm",
                ),
            ]),
            "Notatki ąćęłńóśźż\n![[przysiad-bok.mp4]]\n![](https://example.com/foto.png)\n![[Inna notatka]]",
            "Ćwiczenia/Przysiad.md",
            &list,
        );
        let summary: Vec<(&str, &str, bool, bool)> = media
            .iter()
            .map(|m| (m.kind.as_str(), m.src.as_str(), m.remote, m.missing))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("video", "assets/przysiad-bok.mp4", false, false),
                ("link", "https://youtu.be/xyz", true, false),
                ("image", "zdjęcia/przysiad.jpg", false, false),
                ("video", "brak.webm", false, true),
                ("image", "https://example.com/foto.png", true, false),
            ]
        );
        assert_eq!(media[0].label, "przysiad-bok.mp4");
        assert_eq!(media[1].label, "youtu.be");
        assert_eq!(
            media[0].to_json(),
            json!({
                "kind": "video",
                "src": "assets/przysiad-bok.mp4",
                "remote": false,
                "missing": false,
                "label": "przysiad-bok.mp4",
            })
        );
    }

    #[test]
    fn note_media_is_capped_and_empty_for_plain_notes() {
        let many: String = (0..40).map(|i| format!("![[f{i}.png]]\n")).collect();
        assert_eq!(note_media(&[], &many, "a.md", &[]).len(), MAX_NOTE_MEDIA);
        assert!(note_media(&props(&[("muscles", "quads")]), "tekst", "a.md", &[]).is_empty());
        assert!(!may_have_media(&props(&[("muscles", "quads")]), "tekst"));
        assert!(may_have_media(&props(&[("Wideo", "x.mp4")]), ""));
        assert!(may_have_media(&[], "a ![[x.png]]"));
    }
}

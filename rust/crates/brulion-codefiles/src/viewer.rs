//! The file viewer's and the composer's helpers (`codefiles/viewer.h`): what the viewer shows
//! of a file (the file lent by the host), how a text file is written, the language of a file,
//! file links of agents' answers, files inside a folder, @-mentions and #-mentions being
//! written, dropped files, review comments. Carets are byte offsets (R5); the C++'s character
//! tests look at one UTF-16 unit, and so do these.

use sha1::{Digest, Sha1};

use crate::fileindex::clean_relative_path;
use crate::qchar::{self, units};

/// The most of a file the viewer reads.
pub const MAX_VIEW_BYTES: i64 = 2 * 1024 * 1024;

/// What a file is for the viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileKind {
    Text,
    Picture,
    Binary,
    #[default]
    Missing,
    Folder,
    Unreadable,
}

/// How a text file is written, for an edit to be saved as it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextShape {
    /// Its line break (the first one in it; "\n" when none).
    pub newline: &'static str,
    pub bom: bool,
    pub final_newline: bool,
    /// Its bytes were no valid UTF-8 (an edit would replace them).
    pub lossy: bool,
}

impl Default for TextShape {
    fn default() -> Self {
        TextShape {
            newline: "\n",
            bom: false,
            final_newline: false,
            lossy: false,
        }
    }
}

pub fn shape_of(bytes: &[u8]) -> TextShape {
    let mut shape = TextShape {
        bom: bytes.starts_with(b"\xef\xbb\xbf"),
        ..TextShape::default()
    };
    let lf = bytes.iter().position(|&b| b == b'\n');
    if let Some(cr) = bytes.iter().position(|&b| b == b'\r')
        && lf.is_none_or(|lf| cr < lf)
    {
        shape.newline = if bytes.get(cr + 1) == Some(&b'\n') {
            "\r\n"
        } else {
            "\r"
        };
    }
    shape.final_newline = bytes.ends_with(b"\n") || bytes.ends_with(b"\r");
    shape.lossy = std::str::from_utf8(bytes).is_err();
    shape
}

/// `text` as the editor gives it (any line breaks) written in `shape`: UTF-8.
pub fn encode_edited(text: &str, shape: &TextShape) -> Vec<u8> {
    let mut unified = text.replace("\r\n", "\n").replace('\r', "\n");
    if shape.final_newline && !unified.is_empty() && !unified.ends_with('\n') {
        unified.push('\n');
    }
    if shape.newline != "\n" {
        unified = unified.replace('\n', shape.newline);
    }
    let mut out = Vec::with_capacity(unified.len() + 3);
    if shape.bom {
        out.extend_from_slice(b"\xef\xbb\xbf");
    }
    out.extend_from_slice(unified.as_bytes());
    out
}

/// What the viewer shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ViewerFile {
    pub kind: FileKind,
    /// The text (Text only), at most the bytes read, cut after its last whole line then.
    pub text: String,
    pub truncated: bool,
    /// The file's size in bytes.
    pub size: i64,
    pub shape: TextShape,
    /// SHA-1 of the whole file when not truncated (empty otherwise).
    pub hash: Vec<u8>,
}

/// A file as the host sees it on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStat {
    Missing,
    Folder,
    File { size: i64 },
}

/// The files [`read_for_viewer`] reads, lent by the host.
pub trait ViewerFs {
    fn stat(&self, path: &str) -> FileStat;
    /// The first `max` bytes of a file; `None` when it cannot be opened.
    fn read_start(&self, path: &str, max: i64) -> Option<Vec<u8>>;
}

/// The file at `path` for the viewer: a picture by its name, a folder, missing, unreadable,
/// binary ([`looks_binary`] of its start), else its text.
pub fn read_for_viewer(fs: &dyn ViewerFs, path: &str, max_bytes: i64) -> ViewerFile {
    let mut out = ViewerFile::default();
    let size = match fs.stat(path) {
        FileStat::Missing => return out,
        FileStat::Folder => {
            out.kind = FileKind::Folder;
            return out;
        }
        FileStat::File { size } => size,
    };
    out.size = size;
    if is_picture_name(path.rsplit('/').next().unwrap_or(path)) {
        out.kind = FileKind::Picture;
        return out;
    }
    let Some(mut bytes) = fs.read_start(path, max_bytes.max(0) + 1) else {
        out.kind = FileKind::Unreadable;
        return out;
    };
    if looks_binary(&bytes) {
        out.kind = FileKind::Binary;
        return out;
    }
    let max = usize::try_from(max_bytes.max(0)).unwrap_or(usize::MAX);
    if bytes.len() > max {
        out.truncated = true;
        bytes.truncate(max);
        if let Some(lf) = bytes.iter().rposition(|&b| b == b'\n') {
            bytes.truncate(lf + 1);
        }
    }
    out.kind = FileKind::Text;
    out.shape = shape_of(&bytes);
    out.hash = if out.truncated {
        Vec::new()
    } else {
        Sha1::digest(&bytes).to_vec()
    };
    out.text = brulion_qt::from_utf8(&bytes);
    out
}

/// The start of a file is not text: a NUL in its first 8 KiB, or more than a tenth of it control
/// characters other than tab, line breaks, form feed and escape.
pub fn looks_binary(head: &[u8]) -> bool {
    let start = &head[..head.len().min(8192)];
    if start.contains(&0) {
        return true;
    }
    let control = start
        .iter()
        .filter(|&&c| c < 0x20 && !matches!(c, b'\t' | b'\n' | b'\r' | 0x0c | 0x1b))
        .count();
    control * 10 > start.len()
}

/// A picture the viewer shows as one (by the extension): png, jpg, jpeg, gif, webp, bmp, svg,
/// ico.
pub fn is_picture_name(name: &str) -> bool {
    match name.rfind('.') {
        None => false,
        Some(dot) => ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "ico"]
            .contains(&brulion_util::unicode::to_lower(&name[dot + 1..]).as_str()),
    }
}

/// The separator a table file is shown with: a tab for ".tsv"; for ".csv" the one of ",", ";"
/// and tab `first_line` has most of outside quotes ("," when none); `None` for any other file.
pub fn table_separator(path: &str, first_line: &str) -> Option<char> {
    let name = brulion_util::unicode::to_lower(&path[path.rfind('/').map_or(0, |s| s + 1)..]);
    if name.ends_with(".tsv") {
        return Some('\t');
    }
    if !name.ends_with(".csv") {
        return None;
    }
    let (mut commas, mut semicolons, mut tabs) = (0, 0, 0);
    let mut quoted = false;
    for c in first_line.chars() {
        if c == '"' {
            quoted = !quoted;
        }
        if quoted {
            continue;
        }
        match c {
            ',' => commas += 1,
            ';' => semicolons += 1,
            '\t' => tabs += 1,
            _ => {}
        }
    }
    if semicolons > commas && semicolons >= tabs {
        return Some(';');
    }
    Some(if tabs > commas { '\t' } else { ',' })
}

/// The language of a file by its name, as a Markdown fence names it ("cpp", "python", "qml",
/// "json", "dockerfile", …; "" unknown).
pub fn language_for_path(path: &str) -> &'static str {
    let name = &path[path.rfind('/').map_or(0, |s| s + 1)..];
    let lower = brulion_util::unicode::to_lower(name);
    const NAMES: [(&str, &str); 18] = [
        ("dockerfile", "dockerfile"),
        ("containerfile", "dockerfile"),
        ("makefile", "makefile"),
        ("gnumakefile", "makefile"),
        ("cmakelists.txt", "cmake"),
        ("justfile", "makefile"),
        (".bashrc", "sh"),
        (".zshrc", "sh"),
        (".profile", "sh"),
        (".gitignore", "gitignore"),
        (".gitattributes", "gitignore"),
        (".editorconfig", "ini"),
        ("flake.lock", "json"),
        ("cargo.lock", "toml"),
        ("gemfile", "ruby"),
        ("rakefile", "ruby"),
        ("meson.build", "meson"),
        ("build.gradle", "groovy"),
    ];
    if let Some((_, l)) = NAMES.iter().find(|(n, _)| *n == lower) {
        return l;
    }
    if lower.starts_with("dockerfile.") {
        return "dockerfile";
    }
    let Some(dot) = lower.rfind('.') else {
        return "";
    };
    let ext = &lower[dot + 1..];
    const EXTENSIONS: &[(&str, &str)] = &[
        ("c", "c"),
        ("h", "cpp"),
        ("cc", "cpp"),
        ("cpp", "cpp"),
        ("cxx", "cpp"),
        ("hpp", "cpp"),
        ("hh", "cpp"),
        ("hxx", "cpp"),
        ("ipp", "cpp"),
        ("inl", "cpp"),
        ("m", "objectivec"),
        ("mm", "objectivec"),
        ("cs", "cs"),
        ("java", "java"),
        ("kt", "kotlin"),
        ("kts", "kotlin"),
        ("scala", "scala"),
        ("groovy", "groovy"),
        ("gradle", "groovy"),
        ("swift", "swift"),
        ("go", "go"),
        ("rs", "rust"),
        ("zig", "zig"),
        ("dart", "dart"),
        ("js", "js"),
        ("mjs", "js"),
        ("cjs", "js"),
        ("jsx", "jsx"),
        ("ts", "ts"),
        ("mts", "ts"),
        ("cts", "ts"),
        ("tsx", "tsx"),
        ("vue", "vue"),
        ("svelte", "svelte"),
        ("qml", "qml"),
        ("py", "python"),
        ("pyi", "python"),
        ("rb", "ruby"),
        ("php", "php"),
        ("pl", "perl"),
        ("pm", "perl"),
        ("lua", "lua"),
        ("luau", "luau"),
        ("sh", "sh"),
        ("bash", "sh"),
        ("zsh", "sh"),
        ("fish", "fish"),
        ("ps1", "powershell"),
        ("bat", "bat"),
        ("cmd", "bat"),
        ("json", "json"),
        ("jsonc", "jsonc"),
        ("json5", "jsonc"),
        ("yaml", "yaml"),
        ("yml", "yaml"),
        ("toml", "toml"),
        ("ini", "ini"),
        ("cfg", "ini"),
        ("conf", "ini"),
        ("properties", "ini"),
        ("cmake", "cmake"),
        ("nix", "nix"),
        ("mk", "makefile"),
        ("md", "markdown"),
        ("markdown", "markdown"),
        ("html", "html"),
        ("htm", "html"),
        ("xml", "xml"),
        ("svg", "xml"),
        ("ui", "xml"),
        ("qrc", "xml"),
        ("ts.xml", "xml"),
        ("xaml", "xml"),
        ("plist", "xml"),
        ("css", "css"),
        ("scss", "scss"),
        ("sass", "scss"),
        ("less", "less"),
        ("sql", "sql"),
        ("diff", "diff"),
        ("patch", "diff"),
        ("hs", "haskell"),
        ("ml", "ocaml"),
        ("ex", "elixir"),
        ("exs", "elixir"),
        ("erl", "erlang"),
        ("clj", "clojure"),
        ("r", "r"),
        ("jl", "julia"),
        ("tf", "hcl"),
        ("hcl", "hcl"),
        ("proto", "protobuf"),
        ("graphql", "graphql"),
        ("gql", "graphql"),
        ("vim", "vim"),
        ("tex", "latex"),
        ("glsl", "glsl"),
        ("frag", "glsl"),
        ("vert", "glsl"),
        ("wgsl", "wgsl"),
        ("txt", "text"),
        ("log", "text"),
        ("csv", "csv"),
        ("tsv", "csv"),
        ("env", "sh"),
    ];
    EXTENSIONS
        .iter()
        .find(|(e, _)| *e == ext)
        .map_or("", |(_, l)| l)
}

/// A file a link of an agent's answer names.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileLink {
    /// As written, percent-decoded, without the line part.
    pub path: String,
    /// 0: none.
    pub line: i32,
    pub column: i32,
    /// "#L12-L20", "12-20": 20; 0 none.
    pub end_line: i32,
}

fn parse_line_part(s: &[u16], link: &mut FileLink) -> bool {
    if s.is_empty() {
        return false;
    }
    let mut i = 0;
    let number = |i: &mut usize| -> Option<i32> {
        let from = *i;
        while *i < s.len() && qchar::is_digit(s[*i]) && *i - from < 9 {
            *i += 1;
        }
        if *i == from {
            return None;
        }
        // QString::toInt: ASCII digits only (another script's digits read as 0).
        Some(qchar::text(&s[from..*i]).parse().unwrap_or(0))
    };
    let Some(line) = number(&mut i).filter(|&l| l > 0) else {
        return false;
    };
    let (mut column, mut end) = (0, 0);
    if i < s.len() && s[i] == u16::from(b':') {
        i += 1;
        match number(&mut i) {
            Some(c) => column = c,
            None => return false,
        }
    } else if i < s.len() && s[i] == u16::from(b'-') {
        i += 1;
        match number(&mut i) {
            Some(e) => end = e,
            None => return false,
        }
    }
    if i != s.len() {
        return false;
    }
    link.line = line;
    link.column = column;
    link.end_line = if end >= line { end } else { 0 };
    true
}

fn parse_anchor(s: &[u16], link: &mut FileLink) -> bool {
    if s.len() < 2 || (s[0] != u16::from(b'L') && s[0] != u16::from(b'l')) {
        return false;
    }
    let mut rest = qchar::text(&s[1..]).replace("-L", "-").replace("-l", "-");
    if let Some(c) = rest.find(['C', 'c']).filter(|&c| c > 0) {
        rest = format!("{}:{}", &rest[..c], &rest[c + 1..]);
    }
    parse_line_part(&units(&rest), link)
}

/// A link's target as a file: "path", "path:12", "path:12:5", "path:12-20", "path#L12",
/// "path#L12-L20", "path#L12C5", "file:///abs/path…" (and "file://localhost/…"); `None` for a URL
/// of another scheme, an empty path, or one with a line break.
pub fn parse_file_link(link: &str) -> Option<FileLink> {
    let mut s = link.trim().to_owned();
    if s.is_empty() || s.contains(['\n', '\r']) {
        return None;
    }
    let mut out = FileLink::default();
    let su = units(&s);
    if su.len() >= 5 && qchar::text(&su[..5]).eq_ignore_ascii_case("file:") {
        let url = brulion_qurl::Url::new(&s);
        if !url.is_valid() || (!url.host().is_empty() && url.host() != "localhost") {
            return None;
        }
        let path = url.path_decoded();
        s = if url.is_local_file() {
            path
        } else {
            String::new()
        };
        if url.has_fragment() {
            s.push('#');
            s += &url.fragment_decoded();
        }
    } else {
        if let Some(colon) = su
            .iter()
            .position(|&c| c == u16::from(b':'))
            .filter(|&c| c > 1)
        {
            let mut scheme = qchar::is_letter(su[0]);
            for &c in &su[1..colon] {
                if !scheme {
                    break;
                }
                scheme = qchar::is_letter_or_number(c) || qchar::is_ascii_unit(c, "+-.");
            }
            let dotted = su[..colon].contains(&u16::from(b'.'));
            if scheme && !dotted && (su.len() == colon + 1 || !qchar::is_digit(su[colon + 1])) {
                return None;
            }
        }
        s = brulion_qt::percent_decoded(&s);
    }
    let mut su = units(&s);
    if let Some(hash) = su.iter().rposition(|&c| c == u16::from(b'#')) {
        let mut anchored = FileLink::default();
        if parse_anchor(&su[hash + 1..], &mut anchored) {
            out.line = anchored.line;
            out.column = anchored.column;
            out.end_line = anchored.end_line;
        }
        su.truncate(hash);
    }
    if out.line == 0 {
        let mut colon = 2;
        while let Some(c) = su
            .get(colon..)
            .and_then(|r| r.iter().position(|&x| x == u16::from(b':')))
            .map(|p| colon + p)
        {
            let mut lined = FileLink::default();
            if parse_line_part(&su[c + 1..], &mut lined) {
                out.line = lined.line;
                out.column = lined.column;
                out.end_line = lined.end_line;
                su.truncate(c);
                break;
            }
            colon = c + 1;
        }
    }
    if su.is_empty() {
        return None;
    }
    out.path = qchar::text(&su);
    Some(out)
}

use brulion_qt::clean_path;

/// `path` — absolute, or relative to `folder` (an absolute folder: no current directory here) —
/// as a "/"-separated path relative to `folder` when it is inside it; "" otherwise, and for the
/// folder itself.
pub fn relative_inside(folder: &str, path: &str) -> String {
    if folder.is_empty() || path.is_empty() {
        return String::new();
    }
    let base = clean_path(folder);
    let full = clean_path(&if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("{base}/{path}")
    });
    let prefix = if base.ends_with('/') {
        base.clone()
    } else {
        format!("{base}/")
    };
    if !full.starts_with(&prefix) || full.len() == prefix.len() {
        return String::new();
    }
    clean_relative_path(&full[prefix.len()..])
}

fn is_mention_char(c: u16) -> bool {
    qchar::is_letter_or_number(c) || qchar::is_mark(c) || qchar::is_ascii_unit(c, "-_./+~")
}

fn is_hash_char(c: u16) -> bool {
    qchar::is_letter_or_number(c) || qchar::is_mark(c) || qchar::is_ascii_unit(c, "-_.")
}

/// Where a mention being written at the caret starts (byte offset) and what it is so far.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MentionAt {
    pub start: Option<usize>,
    pub query: String,
}

/// The caret in UTF-16 units, `None` past the text's end.
fn caret_units(text: &str, caret: usize) -> Option<usize> {
    (caret <= text.len()).then(|| qchar::unit_at(text, caret))
}

fn mention_units(t: &[u16], caret: usize, hash: bool) -> Option<(usize, String)> {
    if caret > t.len() {
        return None;
    }
    let ok = |c: u16| {
        if hash {
            is_hash_char(c)
        } else {
            is_mention_char(c)
        }
    };
    let mut at = caret;
    while at > 0 && ok(t[at - 1]) {
        at -= 1;
    }
    let mark = if hash {
        u16::from(b'#')
    } else {
        u16::from(b'@')
    };
    let before_ok =
        |c: u16| qchar::is_space(c) || c == u16::from(b'(') || (!hash && c == u16::from(b'['));
    if at > 0 && t[at - 1] == mark && (at == 1 || before_ok(t[at - 2])) {
        return Some((at - 1, qchar::text(&t[at..caret])));
    }
    None
}

/// Where an @-mention being written at `caret` (bytes) starts and what it is so far: "@" at the
/// start or after white space, "(" or "[", and the characters of a path.
pub fn mention_at(text: &str, caret: usize) -> MentionAt {
    let t = units(text);
    match caret_units(text, caret).and_then(|c| mention_units(&t, c, false)) {
        Some((start, query)) => MentionAt {
            start: Some(qchar::byte_at(text, start)),
            query,
        },
        None => MentionAt::default(),
    }
}

/// Where a "#" mention being written at `caret` starts and what it is so far.
pub fn hash_at(text: &str, caret: usize) -> MentionAt {
    let t = units(text);
    match caret_units(text, caret).and_then(|c| mention_units(&t, c, true)) {
        Some((start, query)) => MentionAt {
            start: Some(qchar::byte_at(text, start)),
            query,
        },
        None => MentionAt::default(),
    }
}

fn mention_token(path: &str) -> String {
    if path.contains(' ') {
        format!("@\"{path}\"")
    } else {
        format!("@{path}")
    }
}

/// `text` with the mention being written at `caret` replaced by "@<path> " (a path with a space
/// quoted); `None` when none is being written.
pub fn with_mention(text: &str, caret: usize, path: &str) -> Option<String> {
    let t = units(text);
    let c = caret_units(text, caret)?;
    let (start, _) = mention_units(&t, c, false)?;
    let p = path.trim();
    if p.is_empty() {
        return None;
    }
    let mut skip = c;
    while skip < t.len() && is_mention_char(t[skip]) {
        skip += 1;
    }
    let rest = qchar::text(&t[skip..]);
    let space = if rest.starts_with(' ') { "" } else { " " };
    Some(format!(
        "{}{}{space}{rest}",
        qchar::text(&t[..start]),
        mention_token(p)
    ))
}

/// Where the caret goes after [`with_mention`] (bytes).
pub fn mention_end(text: &str, caret: usize, path: &str) -> usize {
    let t = units(text);
    let p = path.trim();
    match caret_units(text, caret).and_then(|c| mention_units(&t, c, false)) {
        Some((start, _)) if !p.is_empty() => {
            let start = qchar::byte_at(text, start);
            start + 1 + p.len() + if p.contains(' ') { 2 } else { 0 } + 1
        }
        _ => caret,
    }
}

/// `text` with the "#" mention replaced by `token` and a space (`token` "": taken out with the
/// space after it); `None` when none is being written.
pub fn with_hash(text: &str, caret: usize, token: &str) -> Option<String> {
    let t = units(text);
    let c = caret_units(text, caret)?;
    let (start, _) = mention_units(&t, c, true)?;
    let mut skip = c;
    while skip < t.len() && is_hash_char(t[skip]) {
        skip += 1;
    }
    let rest = qchar::text(&t[skip..]);
    let head = qchar::text(&t[..start]);
    if token.is_empty() {
        return Some(head + rest.strip_prefix(' ').unwrap_or(&rest));
    }
    let space = if rest.starts_with(' ') { "" } else { " " };
    Some(format!("{head}{token}{space}{rest}"))
}

/// Where the caret goes after [`with_hash`] (bytes).
pub fn hash_end(text: &str, caret: usize, token: &str) -> usize {
    let t = units(text);
    match mention_units(&t, qchar::unit_at(text, caret), true) {
        Some((start, _)) => {
            qchar::byte_at(text, start) + token.len() + usize::from(!token.is_empty())
        }
        None => caret,
    }
}

/// The threads a message names with `#[Title]`, in order, each once.
pub fn threads_named(message: &str) -> Vec<String> {
    static NAMED: std::sync::LazyLock<fancy_regex::Regex> = std::sync::LazyLock::new(|| {
        fancy_regex::Regex::new(r"#\[([^\[\]\n]{1,120})\]").expect("pattern")
    });
    let mut out: Vec<String> = Vec::new();
    for c in NAMED.captures_iter(message).flatten() {
        let title = c.get(1).map_or("", |m| m.as_str()).trim().to_owned();
        if !title.is_empty() && !out.contains(&title) {
            out.push(title);
        }
    }
    out
}

/// The paths a message names with "@" (and `@"…"`), in order, each once; a trailing ".", ",",
/// ":", ";", "!" or "?" is no part of one.
pub fn mentioned_paths(message: &str) -> Vec<String> {
    let t = units(message);
    let n = t.len();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < n {
        if t[i] != u16::from(b'@')
            || (i > 0
                && !(qchar::is_space(t[i - 1])
                    || t[i - 1] == u16::from(b'(')
                    || t[i - 1] == u16::from(b'[')))
        {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        let path;
        if j < n && t[j] == u16::from(b'"') {
            let Some(close) = t[j + 1..]
                .iter()
                .position(|&c| c == u16::from(b'"'))
                .map(|p| j + 1 + p)
            else {
                i += 1;
                continue;
            };
            path = qchar::text(&t[j + 1..close]);
            j = close + 1;
        } else {
            while j < n && is_mention_char(t[j]) {
                j += 1;
            }
            path = qchar::text(&t[i + 1..j])
                .trim_end_matches(['.', ',', ':', ';', '!', '?'])
                .to_owned();
        }
        i = j;
        if path.is_empty() || path.contains('\n') || out.contains(&path) {
            continue;
        }
        out.push(path);
    }
    out
}

/// Files dropped on a thread: the pictures go with the message, the others are named in its
/// text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Dropped {
    pub pictures: Vec<String>,
    pub text: String,
}

fn code_span(text: &str) -> String {
    let (mut longest, mut run) = (0, 0);
    for c in text.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat(longest + 1);
    format!("{fence}{text}{fence}")
}

/// Files dropped on a thread (absolute paths): pictures with the message, the others named in
/// its text — "@path" inside `folder` (`@"a b.md"` with a space; the folder itself "@./"), else
/// the path in a code span — each once.
pub fn dropped_files(folder: &str, paths: &[&str]) -> Dropped {
    let mut out = Dropped::default();
    let mut named: Vec<String> = Vec::new();
    for &path in paths {
        if path.is_empty() {
            continue;
        }
        // QFileInfo::suffix(): after the last '.' of the file name.
        let name = path.rsplit('/').next().unwrap_or(path);
        let suffix = name.rfind('.').map_or(String::new(), |d| {
            brulion_util::unicode::to_lower(&name[d + 1..])
        });
        if ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg"].contains(&suffix.as_str()) {
            if !out.pictures.iter().any(|p| p == path) {
                out.pictures.push(path.to_owned());
            }
            continue;
        }
        let itself = !folder.is_empty() && clean_path(path) == clean_path(folder);
        let inside = relative_inside(folder, path);
        let token = if itself {
            "@./".to_owned()
        } else if !inside.is_empty() {
            mention_token(&inside)
        } else {
            code_span(path)
        };
        if !named.contains(&token) {
            named.push(token);
        }
    }
    out.text = named.join(" ");
    out
}

/// The composer's text for a review comment on lines `from` … `to` (1-based) of `path`.
pub fn review_comment(path: &str, from: i32, to: i32, lines: &str, comment: &str) -> String {
    let (from, to) = if to < from { (to, from) } else { (from, to) };
    let body = lines.trim_end_matches(['\n', '\r']);
    let (mut longest, mut run) = (0, 0);
    for c in body.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat((longest + 1).max(3));
    let mut out = format!("{path}:{from}");
    if to > from {
        out += &format!("-{to}");
    }
    out += &format!("\n{fence}{}\n{body}\n{fence}", language_for_path(path));
    let note = comment.trim();
    if !note.is_empty() {
        out.push('\n');
        out += note;
    }
    out
}

/// A review comment's chip: its first line, " · " and the comment's first 40 UTF-16 units ("…"
/// when longer); "" for an empty one.
pub fn review_label(review: &str) -> String {
    let text = review.trim();
    if text.is_empty() {
        return String::new();
    }
    let place = text.split('\n').next().unwrap_or("");
    let comment = text
        .rfind("```")
        .and_then(|fence| text[fence..].find('\n').map(|nl| fence + nl))
        .map_or("", |after| text[after + 1..].trim());
    if comment.is_empty() {
        return place.to_owned();
    }
    let u = units(comment);
    if u.len() > 40 {
        format!("{place} · {}…", qchar::text(&u[..39]))
    } else {
        format!("{place} · {comment}")
    }
}

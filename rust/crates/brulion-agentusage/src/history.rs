//! `history.h`, `history.cpp`: the usage history of an agent's session logs
//! ([`crate::usage`]), read from its folders with an incremental cache: per log file its size,
//! time, how far it was read, the state a Codex rollout carries, the keys of the messages counted
//! (a message counts once in all files) and its use per quarter of an hour (UTC: every time
//! zone's day is whole quarters of it), so a refresh reads only what was appended. A file that
//! shrank or whose first bytes changed is read again from its start; one that is gone (Claude
//! Code deletes sessions after 30 days) keeps its use in the cache, so the history outlives the
//! agent's own clean-up, for [`RETENTION_DAYS`]. A Codex rollout is known by its name wherever it
//! is: archived (moved to archived_sessions/) or compressed by Codex ("….jsonl.zst", its text the
//! same: nothing counted again, only what was appended read), it stays one file of the cache.
//!
//! Reading: line by line in chunks (never a whole file), at most [`MAX_LINE_BYTES`] per line (a
//! longer one is skipped — a tool result's picture), only lines that may carry usage parsed, a
//! truncated last line (still being written) left for the next time, malformed lines skipped and
//! counted; a compressed rollout decompressed as it is read ([`crate::logstream`]: at most
//! [`MAX_UNPACKED_BYTES`] of text, a broken frame ends it as one skipped line); no symlink is
//! followed out of a log folder, at most [`MAX_FILES`] files. The cache is JSON, versioned (with
//! the price table's date: a newer table reads everything again), written atomically and for the
//! owner only, rebuilt when it is malformed. Blocking: the host runs it off its main thread
//! ([`crate::reader`]).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};

use brulion_agentlimits::{Provider, credentials_file};
use brulion_qt::{base64, clean_path, dir_file_path, ends_with_ignoring_case};
use brulion_qtjson::{JsonFormat, Object, Value, parse, qt_double, to_json};
use brulion_util::strings::utf16_cmp;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use sha1::{Digest, Sha1};

use crate::logstream::LogStream;
use crate::prices::PRICES_AS_OF;
use crate::usage::{
    CodexState, DayUse, Event, History, Tokens, claude_event, codex_event, may_carry_usage,
};

const SLOT_MS: i64 = 15 * 60 * 1000;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const CHUNK_BYTES: usize = 256 * 1024;
const HEAD_BYTES: usize = 4096;
const MAX_CACHE_BYTES: u64 = 256 * 1024 * 1024;
/// 2: Codex's token_usage_record lines; 3: rollouts by name, compressed ones.
const CACHE_VERSION: i64 = 3;

/// How long the history keeps a day's use.
pub const RETENTION_DAYS: i64 = 400;
pub const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_FILES: usize = 50_000;
/// Folders below a log folder at most (a session's subagents' files are two down).
pub const MAX_DEPTH: usize = 6;
/// A compressed rollout's text at most (the largest plain one seen was 58 MB): beyond it, the
/// rest of the file is left unread as one skipped line.
pub const MAX_UNPACKED_BYTES: i64 = 1024 * 1024 * 1024;

/// Where an agent's logs are.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Source {
    pub provider: Provider,
    /// Claude: `<config>/projects` (CLAUDE_CONFIG_DIR's, else ~/.claude's and
    /// ~/.config/claude's); Codex: `<CODEX_HOME>/sessions` and `archived_sessions`.
    pub folders: Vec<String>,
}

impl Source {
    /// "claude:/home/ola/.claude/projects|/home/ola/.config/claude/projects".
    pub fn key(&self) -> String {
        format!("{}:{}", self.provider.name(), self.folders.join("|"))
    }

    pub fn valid(&self) -> bool {
        self.provider != Provider::None && !self.folders.is_empty()
    }
}

/// `QFileInfo(path).path()`.
fn dir_of(path: &str) -> &str {
    match path.rfind('/') {
        None => ".",
        Some(0) => "/",
        Some(at) => &path[..at],
    }
}

/// The log folders of `provider` as an agent's command and the environment set them (as
/// [`credentials_file`]: `VAR=… prog`, `env VAR=… prog`, else `environment`, else under `home`).
pub fn source_of<S: AsRef<str>>(
    provider: Provider,
    command: &[S],
    environment: &HashMap<String, String>,
    home: &str,
) -> Source {
    let credentials = credentials_file(provider, command, environment, home);
    if credentials.is_empty() {
        return Source::default();
    }
    let dir = dir_of(&credentials);
    let mut folders = Vec::new();
    if provider == Provider::Claude {
        folders.push(dir_file_path(dir, "projects"));
        // Claude Code without CLAUDE_CONFIG_DIR also keeps them in the XDG folder.
        if clean_path(dir) == clean_path(&dir_file_path(home, ".claude")) {
            folders.push(dir_file_path(home, ".config/claude/projects"));
        }
    } else {
        folders.push(dir_file_path(dir, "sessions"));
        folders.push(dir_file_path(dir, "archived_sessions"));
    }
    Source {
        provider,
        folders: folders.iter().map(|f| clean_path(f)).collect(),
    }
}

/// What a reading needs besides the source.
#[derive(Debug, Clone)]
pub struct ReadOptions<'a> {
    /// "" none: every file read whole each time.
    pub cache_file: String,
    /// Whose days the history has (the computer's, as the host knows it).
    pub time_zone: TimeZone,
    /// UTC ms: the time of the reading (the history keeps [`RETENTION_DAYS`] before it).
    pub now_ms: i64,
    /// Set: stop soon, the cache left as it was.
    pub cancel: Option<&'a AtomicBool>,
    /// A compressed rollout's text at most.
    pub max_unpacked_bytes: i64,
}

impl ReadOptions<'_> {
    pub fn new(now_ms: i64) -> Self {
        Self {
            cache_file: String::new(),
            time_zone: TimeZone::UTC,
            now_ms,
            cancel: None,
            max_unpacked_bytes: MAX_UNPACKED_BYTES,
        }
    }

    fn cancelled(&self) -> bool {
        self.cancel.is_some_and(|c| c.load(Ordering::Relaxed))
    }
}

/// What a reading did (tests, the log).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReadStats {
    /// Files opened because they changed.
    pub files_read: i32,
    /// Bytes read from them.
    pub bytes_read: i64,
    /// Requests counted this time.
    pub events: i64,
    /// Repeated messages left out.
    pub duplicates: i64,
    pub cache_rebuilt: bool,
    pub cancelled: bool,
}

/// A key's stable hash (FNV-1a, 64 bits: a hasher seeded per process would not do).
fn key_hash(key: &str) -> u64 {
    let mut h: u64 = 14_695_981_039_346_656_037;
    for &byte in key.as_bytes() {
        h ^= u64::from(byte);
        h = h.wrapping_mul(1_099_511_628_211);
    }
    h
}

fn slot_of(msecs: i64) -> i64 {
    msecs.div_euclid(SLOT_MS)
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct BucketKey {
    slot: i64,
    model: String,
    project: String,
    flags: u8,
}

#[derive(Debug, Clone, Default)]
struct Bucket {
    tokens: Tokens,
    logged_cost: f64,
}

/// What the cache knows of one log file.
#[derive(Debug, Clone, Default)]
struct FileState {
    size: i64,
    mtime: i64,
    /// Read up to here (the start of a line not ended yet).
    offset: i64,
    /// `head` is the hash of this many first bytes.
    head_length: i64,
    head: Vec<u8>,
    /// No longer on the disk: its use is kept.
    gone: bool,
    /// Read last as a compressed rollout ("….jsonl.zst").
    compressed: bool,
    /// In the middle of a line too long to read.
    skipping: bool,
    /// Lines left out (malformed, too long).
    skipped: i64,
    /// Claude: the last cwd of the file.
    project: String,
    codex: CodexState,
    keys: HashSet<u64>,
    buckets: BTreeMap<BucketKey, Bucket>,
}

#[derive(Debug, Default)]
struct Cache {
    /// By the file's key ([`Found::key`]): its absolute path, a Codex rollout's name.
    files: HashMap<String, FileState>,
    /// Every file's keys.
    keys: HashSet<u64>,
}

// ---- the cache's JSON ---------------------------------------------------------------------

fn number(n: i64) -> Value {
    qt_double(n as f64)
}

fn tokens_json(t: &Tokens) -> Vec<Value> {
    [
        t.input,
        t.output,
        t.cache_write_5m,
        t.cache_write_1h,
        t.cache_read,
        t.reasoning,
        t.requests,
    ]
    .iter()
    .map(|&n| number(n))
    .collect()
}

/// Seven counts of `a` from `at`; false when one is missing, no number or negative.
fn tokens_from(a: &[Value], at: usize, t: &mut Tokens) -> bool {
    if a.len() < at + 7 {
        return false;
    }
    let mut values = [0i64; 7];
    for (i, slot) in values.iter_mut().enumerate() {
        let v = &a[at + i];
        if !v.is_double() || v.to_double() < 0.0 {
            return false;
        }
        *slot = v.to_integer();
    }
    t.input = values[0];
    t.output = values[1];
    t.cache_write_5m = values[2];
    t.cache_write_1h = values[3];
    t.cache_read = values[4];
    t.reasoning = values[5];
    t.requests = values[6];
    true
}

/// The keys of the messages counted, 8 bytes each (little endian), sorted, in base64.
fn keys_json(keys: &HashSet<u64>) -> String {
    let mut sorted: Vec<u64> = keys.iter().copied().collect();
    sorted.sort_unstable();
    let bytes: Vec<u8> = sorted.iter().flat_map(|k| k.to_le_bytes()).collect();
    base64::encode(&bytes)
}

/// The buckets as arrays, their strings once in `names` and each bucket by their index.
fn buckets_json(buckets: &BTreeMap<BucketKey, Bucket>, names: &mut Vec<String>) -> Vec<Value> {
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut name_index = |name: &str| -> i64 {
        let at = *index.entry(name.to_owned()).or_insert_with(|| {
            names.push(name.to_owned());
            names.len() - 1
        });
        at as i64
    };
    buckets
        .iter()
        .map(|(key, bucket)| {
            let mut b = vec![
                number(key.slot),
                Value::Integer(name_index(&key.model)),
                Value::Integer(name_index(&key.project)),
                Value::Integer(i64::from(key.flags)),
            ];
            b.extend(tokens_json(&bucket.tokens));
            b.push(qt_double(bucket.logged_cost));
            Value::Array(b)
        })
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// `QByteArray::fromHex`: characters that are no hexadecimal digit are skipped; read from the
/// end, so a digit left over at the start is a byte of its own.
fn from_hex(text: &str) -> Vec<u8> {
    let nibbles: Vec<u8> = text
        .bytes()
        .filter_map(|c| match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        })
        .collect();
    let mut out = Vec::with_capacity(nibbles.len().div_ceil(2));
    let mut rest = nibbles.as_slice();
    if rest.len() % 2 == 1 {
        out.push(rest[0]);
        rest = &rest[1..];
    }
    out.extend(rest.chunks(2).map(|pair| (pair[0] << 4) | pair[1]));
    out
}

fn string_value(s: &str) -> Value {
    Value::from(s)
}

fn file_json(key: &str, s: &FileState) -> Value {
    let mut names = Vec::new();
    let buckets = buckets_json(&s.buckets, &mut names);
    let mut o = Object::new();
    o.insert("key", string_value(key));
    o.insert("size", number(s.size));
    o.insert("mtime", number(s.mtime));
    o.insert("offset", number(s.offset));
    o.insert("headLength", number(s.head_length));
    o.insert("head", Value::from(hex(&s.head)));
    o.insert("gone", Value::Bool(s.gone));
    o.insert("compressed", Value::Bool(s.compressed));
    o.insert("skipping", Value::Bool(s.skipping));
    o.insert("skipped", number(s.skipped));
    o.insert("project", string_value(&s.project));
    o.insert("keys", Value::from(keys_json(&s.keys)));
    o.insert(
        "names",
        Value::Array(names.iter().map(|n| string_value(n)).collect()),
    );
    o.insert("buckets", Value::Array(buckets));
    // (What a Codex rollout carries from line to line, when it carries something.)
    if s.codex != CodexState::default() {
        let mut c = Object::new();
        c.insert("has", Value::Bool(s.codex.has_totals));
        c.insert("totals", Value::Array(tokens_json(&s.codex.totals)));
        c.insert("total", number(s.codex.total_tokens));
        c.insert("model", string_value(&s.codex.model));
        c.insert("project", string_value(&s.codex.project));
        c.insert("fast", Value::Bool(s.codex.fast));
        c.insert("records", Value::Bool(s.codex.records));
        o.insert("codex", Value::Object(c));
    }
    Value::Object(o)
}

/// A whole number of the cache that is not negative (`None`: anything else).
fn count_from(v: &Value) -> Option<i64> {
    (v.is_double() && v.to_double() >= 0.0).then(|| v.to_integer())
}

/// A Codex rollout's state from the cache ({}: none); false when malformed.
fn codex_from(c: &Value, state: &mut CodexState) -> bool {
    if c.as_object().is_none_or(|o| o.is_empty()) {
        return true;
    }
    state.has_totals = c.get("has").to_bool();
    state.total_tokens = c.get("total").to_integer();
    state.model = c.get("model").to_qstring();
    state.project = c.get("project").to_qstring();
    state.fast = c.get("fast").to_bool();
    state.records = c.get("records").to_bool();
    tokens_from(c.get("totals").items(), 0, &mut state.totals)
}

/// `keys_json` read back; false when malformed.
fn keys_from(text: &Value, keys: &mut HashSet<u64>) -> bool {
    let bytes = base64::decode_lenient(text.to_qstring().as_bytes());
    if !bytes.len().is_multiple_of(8) {
        return false;
    }
    let (chunks, _) = bytes.as_chunks::<8>();
    keys.extend(chunks.iter().map(|chunk| u64::from_le_bytes(*chunk)));
    true
}

/// One bucket of `buckets_json` read back with its `names` (`None`: malformed).
fn bucket_from(b: &[Value], names: &[Value]) -> Option<(BucketKey, Bucket)> {
    if b.len() != 12 {
        return None;
    }
    let named = |i: i64| usize::try_from(i).ok().filter(|&i| i < names.len());
    let model = named(b[1].to_integer_or(-1))?;
    let project = named(b[2].to_integer_or(-1))?;
    let key = BucketKey {
        slot: b[0].to_integer(),
        model: names[model].to_qstring(),
        project: names[project].to_qstring(),
        flags: b[3].to_int() as u8,
    };
    let mut bucket = Bucket::default();
    if !tokens_from(b, 4, &mut bucket.tokens) {
        return None;
    }
    bucket.logged_cost = b[11].to_double();
    Some((key, bucket))
}

/// `buckets_json` read back; false when a bucket is malformed.
fn buckets_from(o: &Value, buckets: &mut BTreeMap<BucketKey, Bucket>) -> bool {
    let names = o.get("names").items();
    for value in o.get("buckets").items() {
        let Some((key, bucket)) = bucket_from(value.items(), names) else {
            return false;
        };
        buckets.insert(key, bucket);
    }
    true
}

/// A file's size, time, offset and head's length from the cache; false when one is malformed.
fn numbers_from(o: &Value, s: &mut FileState) -> bool {
    let fields: [(&str, &mut i64); 4] = [
        ("size", &mut s.size),
        ("mtime", &mut s.mtime),
        ("offset", &mut s.offset),
        ("headLength", &mut s.head_length),
    ];
    for (name, field) in fields {
        let Some(n) = count_from(o.get(name)) else {
            return false;
        };
        *field = n;
    }
    true
}

fn file_from(o: &Value) -> Option<FileState> {
    let mut s = FileState::default();
    if !numbers_from(o, &mut s) {
        return None;
    }
    s.head = from_hex(&o.get("head").to_qstring());
    s.gone = o.get("gone").to_bool();
    s.compressed = o.get("compressed").to_bool();
    s.skipping = o.get("skipping").to_bool();
    s.skipped = o.get("skipped").to_integer();
    s.project = o.get("project").to_qstring();
    // (A compressed rollout's offset is in its text, which is longer than the file.)
    let consistent = (s.compressed || s.offset <= s.size) && s.head_length <= HEAD_BYTES as i64;
    if !consistent
        || !codex_from(o.get("codex"), &mut s.codex)
        || !keys_from(o.get("keys"), &mut s.keys)
        || !buckets_from(o, &mut s.buckets)
    {
        return None;
    }
    Some(s)
}

/// The cache file's object when it is of this version, price table and source (`None`: none,
/// unreadable, malformed or another's; `existed`: there was a file).
fn cache_root(file: &str, source_key: &str, existed: &mut bool) -> Option<Value> {
    let path = std::path::Path::new(file);
    *existed = path.exists();
    if !*existed {
        return None;
    }
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > MAX_CACHE_BYTES || meta.is_dir() {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let root = parse(&bytes).ok()?;
    let ours = root.get("version").to_int() == CACHE_VERSION as i32
        && root.get("prices").to_qstring() == PRICES_AS_OF
        && root.get("source").to_qstring() == source_key;
    ours.then_some(root)
}

/// The cache of `source` (`None`: none, or not to be trusted — read everything again).
fn load_cache(file: &str, source_key: &str, existed: &mut bool) -> Option<Cache> {
    let root = cache_root(file, source_key, existed)?;
    let mut cache = Cache::default();
    for value in root.get("files").items() {
        let key = value.get("key").to_qstring();
        let state = file_from(value)?;
        if key.is_empty() {
            return None;
        }
        cache.keys.extend(state.keys.iter().copied());
        cache.files.insert(key, state);
    }
    Some(cache)
}

fn save_cache(file: &str, source_key: &str, cache: &Cache) -> bool {
    let mut keys: Vec<&String> = cache.files.keys().collect();
    keys.sort_by(|a, b| utf16_cmp(a, b));
    let files: Vec<Value> = keys
        .into_iter()
        .map(|key| file_json(key, &cache.files[key]))
        .collect();
    let mut root = Object::new();
    root.insert("version", Value::Integer(CACHE_VERSION));
    root.insert("prices", string_value(PRICES_AS_OF));
    root.insert("source", string_value(source_key));
    root.insert("files", Value::Array(files));
    let text = to_json(&Value::Object(root), JsonFormat::Compact);
    write_private(file, text.as_bytes())
}

/// Writes `bytes` to `file` atomically (a temporary file beside it, renamed), for the owner only
/// (which folders the user worked in).
fn write_private(file: &str, bytes: &[u8]) -> bool {
    let path = std::path::Path::new(file);
    if let Some(parent) = path.parent()
        && std::fs::create_dir_all(parent).is_err()
    {
        return false;
    }
    let temporary = format!("{file}.new");
    if write_and_rename(&temporary, file, bytes).is_err() {
        let _ = std::fs::remove_file(&temporary);
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600));
    }
    true
}

fn write_and_rename(temporary: &str, file: &str, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.open(temporary)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(temporary, file)
}

// ---- the files ----------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Found {
    path: String,
    /// What the cache knows it by: its absolute path; a Codex rollout by its name
    /// ("rollout-….jsonl", also when compressed), wherever it is — sessions/ or
    /// archived_sessions/ — and however it is kept.
    key: String,
    /// A compressed rollout ("rollout-….jsonl.zst").
    compressed: bool,
    size: i64,
    /// UTC ms.
    mtime: i64,
}

/// A Codex rollout's name as the cache knows it: "rollout-….jsonl", its compressed file's too.
fn rollout_name(file_name: &str) -> &str {
    file_name.strip_suffix(".zst").unwrap_or(file_name)
}

fn mtime_ms(meta: &std::fs::Metadata) -> i64 {
    match meta.modified() {
        Ok(time) => match time.duration_since(std::time::UNIX_EPOCH) {
            Ok(after) => i64::try_from(after.as_millis()).unwrap_or(i64::MAX),
            Err(before) => -i64::try_from(before.duration().as_millis()).unwrap_or(i64::MAX),
        },
        Err(_) => 0,
    }
}

/// The log files below `root` (canonical), by path; at most `room` of them. No folder below is
/// a symlink's, no symlinked file leads out of the folder (`prefix`), nothing is deeper than
/// [`MAX_DEPTH`], a Codex file is a rollout.
fn logs_in(root: &str, codex: bool, options: &ReadOptions, room: usize) -> Vec<Found> {
    let prefix = if root.ends_with('/') {
        root.to_owned()
    } else {
        format!("{root}/")
    };
    let mut out = Vec::new();
    let mut folders = vec![(root.to_owned(), 0usize)];
    'walk: while let Some((folder, depth)) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            if options.cancelled() || out.len() >= room {
                break 'walk;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = if folder.ends_with('/') {
                format!("{folder}{name}")
            } else {
                format!("{folder}/{name}")
            };
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                // (Nothing deeper than MAX_DEPTH holds a log: not entered.)
                if depth + 1 < MAX_DEPTH {
                    folders.push((path, depth + 1));
                }
                continue;
            }
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let wanted = ends_with_ignoring_case(&name, ".jsonl")
                || (codex && ends_with_ignoring_case(&name, ".jsonl.zst"));
            if !wanted || (codex && !name.starts_with("rollout-")) {
                continue;
            }
            if kind.is_symlink() {
                let leads_in = std::fs::canonicalize(&path)
                    .ok()
                    .is_some_and(|target| target.to_string_lossy().starts_with(&prefix));
                if !leads_in {
                    continue;
                }
            }
            let compressed = name.ends_with(".zst");
            let key = if codex {
                rollout_name(&name).to_owned()
            } else {
                path.clone()
            };
            out.push(Found {
                path,
                key,
                compressed: codex && compressed,
                size: i64::try_from(meta.len()).unwrap_or(i64::MAX),
                mtime: mtime_ms(&meta),
            });
        }
    }
    out.sort_by(|a, b| utf16_cmp(&a.path, &b.path));
    out
}

/// The log files of `source`, by path: no symlink out of its folders, at most [`MAX_DEPTH`] deep
/// and [`MAX_FILES`] in all; Codex's rollouts once by name (sessions before archived_sessions, a
/// plain file before its compressed copy).
fn discover(source: &Source, options: &ReadOptions, found: &mut bool) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    let mut keys: HashSet<String> = HashSet::new();
    for folder in &source.folders {
        let is_dir = std::fs::metadata(folder).is_ok_and(|m| m.is_dir());
        let root = std::fs::canonicalize(folder)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        *found = *found || is_dir;
        if !is_dir || root.is_empty() {
            continue;
        }
        let room = MAX_FILES.saturating_sub(out.len());
        for f in logs_in(&root, source.provider == Provider::Codex, options, room) {
            if keys.insert(f.key.clone()) {
                out.push(f);
            }
        }
    }
    out
}

fn head_hash(bytes: &[u8]) -> Vec<u8> {
    Sha1::digest(bytes).to_vec()
}

fn forget(state: &mut FileState, keys: &mut HashSet<u64>) {
    for k in &state.keys {
        keys.remove(k);
    }
    *state = FileState::default();
}

/// `QByteArray::trimmed()` is empty: nothing but white space (`isspace`).
fn blank(text: &[u8]) -> bool {
    text.iter().all(|&b| b.is_ascii_whitespace() || b == 0x0b)
}

struct Resumed {
    stream: LogStream,
    /// What of the head lies past where the last reading stopped.
    carry: Vec<u8>,
}

struct FileReader<'a> {
    provider: Provider,
    keys: &'a mut HashSet<u64>,
    options: &'a ReadOptions<'a>,
    since: i64,
    stats: &'a mut ReadStats,
    // The file being read: where its next piece starts, after its last line that ended (or was
    // skipped), whether a line too long is being skipped, the start of a line not ended yet.
    next: i64,
    consumed: i64,
    skipping: bool,
    pending: Vec<u8>,
}

impl<'a> FileReader<'a> {
    fn new(
        provider: Provider,
        keys: &'a mut HashSet<u64>,
        options: &'a ReadOptions<'a>,
        since: i64,
        stats: &'a mut ReadStats,
    ) -> Self {
        Self {
            provider,
            keys,
            options,
            since,
            stats,
            next: 0,
            consumed: 0,
            skipping: false,
            pending: Vec::new(),
        }
    }

    /// Reads what is new in `found` into `state`; false when cancelled (the state then half
    /// read: the caller writes no cache).
    fn read(&mut self, found: &Found, state: &mut FileState) -> bool {
        if Self::read_already(found, state) {
            return true;
        }
        let Some(mut text) = self.resume(found, state) else {
            return true; // (another time)
        };
        self.stats.files_read += 1;
        if !self.read_rest(&mut text, state) {
            return false;
        }
        state.size = found.size;
        state.mtime = found.mtime;
        state.compressed = found.compressed;
        state.gone = false;
        true
    }

    /// Read at this size and time, as it is kept now, already — an empty text too (a compressed
    /// file broken at once).
    fn read_already(found: &Found, state: &FileState) -> bool {
        !state.gone
            && state.size == found.size
            && state.mtime == found.mtime
            && state.compressed == found.compressed
    }

    /// The text of `found` from where `state` stopped reading it — the same first bytes as
    /// before, or (other ones, or a text shorter than what was read: a file rewritten) from its
    /// start again —, `state`'s head set anew; `None` when it cannot be opened now.
    fn resume(&mut self, found: &Found, state: &mut FileState) -> Option<Resumed> {
        loop {
            let mut stream = LogStream::new(
                &found.path,
                found.compressed,
                self.options.max_unpacked_bytes,
            );
            if !stream.open() {
                return None;
            }
            let head = stream.read(HEAD_BYTES);
            let known = usize::try_from(state.head_length).unwrap_or(0);
            if known > 0 && (head.len() < known || head_hash(&head[..known]) != state.head) {
                forget(state, self.keys);
            }
            state.head_length = head.len() as i64;
            state.head = head_hash(&head);
            let offset = usize::try_from(state.offset).unwrap_or(0);
            if offset <= head.len() {
                return Some(Resumed {
                    stream,
                    carry: head[offset..].to_vec(),
                });
            }
            if stream.skip_to(offset as u64) {
                return Some(Resumed {
                    stream,
                    carry: Vec::new(),
                });
            }
            forget(state, self.keys);
            // (From the start: within the head now.)
        }
    }

    /// The text from where `text` stands into `state`, the line not ended yet left for the next
    /// time; false when cancelled.
    fn read_rest(&mut self, text: &mut Resumed, state: &mut FileState) -> bool {
        self.next = state.offset;
        self.consumed = state.offset;
        self.skipping = state.skipping;
        self.pending.clear();
        let carry = std::mem::take(&mut text.carry);
        self.feed(&carry, state);
        loop {
            let chunk = text.stream.read(CHUNK_BYTES);
            if chunk.is_empty() {
                break;
            }
            if self.options.cancelled() {
                return false;
            }
            self.feed(&chunk, state);
        }
        // (The rest of a compressed rollout that could not be read: one line left out.)
        if text.stream.failed() {
            state.skipped += 1;
        }
        state.offset = self.consumed;
        state.skipping = self.skipping;
        true
    }

    /// The next piece of the text: its whole lines parsed, a line too long to read skipped, the
    /// rest kept for the next piece.
    fn feed(&mut self, chunk: &[u8], state: &mut FileState) {
        self.stats.bytes_read += chunk.len() as i64;
        let position = self.next; // (of the chunk's first byte)
        self.next += chunk.len() as i64;
        let mut start = 0;
        while start < chunk.len() {
            let Some(end) = chunk[start..]
                .iter()
                .position(|&b| b == b'\n')
                .map(|at| at + start)
            else {
                let rest = chunk.len() - start;
                if self.skipping {
                    self.consumed = position + chunk.len() as i64;
                } else if self.pending.len() + rest > MAX_LINE_BYTES {
                    self.pending.clear();
                    self.skipping = true;
                    self.consumed = position + chunk.len() as i64;
                } else {
                    self.pending.extend_from_slice(&chunk[start..]);
                }
                return;
            };
            let length = end - start;
            if self.skipping {
                self.skipping = false;
                state.skipped += 1;
            } else if self.pending.len() + length > MAX_LINE_BYTES {
                state.skipped += 1;
            } else {
                self.pending.extend_from_slice(&chunk[start..end]);
                let text = std::mem::take(&mut self.pending);
                self.line(&text, state);
            }
            self.pending.clear();
            self.consumed = position + end as i64 + 1;
            start = end + 1;
        }
    }

    /// `e` the first time a file of the source has it (its key, kept in `state`); an event
    /// without a key always.
    fn counts_once(&mut self, e: &Event, state: &mut FileState) -> bool {
        if e.key.is_empty() {
            return true;
        }
        let h = key_hash(&e.key);
        if self.keys.contains(&h) {
            self.stats.duplicates += 1;
            return false;
        }
        self.keys.insert(h);
        state.keys.insert(h);
        true
    }

    /// The event of one whole line (`None`: none; a malformed line counted in `state`). A
    /// Windows line end's "\r" is JSON's white space.
    fn event_of(&self, text: &[u8], state: &mut FileState) -> Option<Event> {
        if blank(text) || !may_carry_usage(self.provider, text) {
            return None;
        }
        let parsed = if self.provider == Provider::Claude {
            claude_event(text, &state.project)
        } else {
            codex_event(text, &mut state.codex)
        };
        state.skipped += i64::from(parsed.malformed);
        parsed.event
    }

    /// One whole line into `state`: its use, once.
    fn line(&mut self, text: &[u8], state: &mut FileState) {
        let Some(e) = self.event_of(text, state) else {
            return;
        };
        if self.provider == Provider::Claude && !e.project.is_empty() {
            state.project.clone_from(&e.project);
        }
        if e.msecs < self.since || !self.counts_once(&e, state) {
            return;
        }
        let b = state
            .buckets
            .entry(BucketKey {
                slot: slot_of(e.msecs),
                model: e.model.clone(),
                project: e.project.clone(),
                flags: e.flags,
            })
            .or_default();
        b.tokens += e.tokens;
        b.logged_cost += e.logged_cost;
        self.stats.events += 1;
    }
}

/// The cache file of `source` in the app's cache folder:
/// "<cacheDir>/agent-usage/claude-<hash>.json".
pub fn cache_file_for(cache_dir: &str, source: &Source) -> String {
    let digest = Sha1::digest(source.key().as_bytes());
    let hash = hex(&digest);
    dir_file_path(
        cache_dir,
        &format!(
            "agent-usage/{}-{}.json",
            source.provider.name(),
            &hash[..16]
        ),
    )
}

/// Gone files keep their use (marked so); what is older than `since` is forgotten — and a gone
/// file with nothing left.
fn prune(cache: &mut Cache, present: &HashSet<String>, since: i64) {
    let oldest_slot = slot_of(since);
    let Cache { files, keys } = cache;
    files.retain(|key, state| {
        state.gone = state.gone || !present.contains(key);
        state.buckets.retain(|b, _| b.slot >= oldest_slot);
        if !state.gone || !state.buckets.is_empty() {
            return true;
        }
        for k in &state.keys {
            keys.remove(k);
        }
        false
    });
}

/// The cache's use per day in `zone` (oldest first), its files on the disk and lines left out
/// into `out`.
fn collect_days(cache: &Cache, zone: &TimeZone, out: &mut History) {
    type DayKey = (Date, String, String, u8);
    let mut days: HashMap<DayKey, DayUse> = HashMap::new();
    for state in cache.files.values() {
        out.files += i32::from(!state.gone);
        out.skipped_lines += state.skipped;
        for (key, bucket) in &state.buckets {
            let Some(date) = key
                .slot
                .checked_mul(SLOT_MS)
                .and_then(|ms| Timestamp::from_millisecond(ms).ok())
                .map(|ts| zone.to_datetime(ts).date())
            else {
                continue;
            };
            let day = days
                .entry((date, key.model.clone(), key.project.clone(), key.flags))
                .or_insert_with(|| DayUse {
                    date,
                    model: key.model.clone(),
                    project: key.project.clone(),
                    flags: key.flags,
                    tokens: Tokens::default(),
                    logged_cost: 0.0,
                });
            day.tokens += bucket.tokens;
            day.logged_cost += bucket.logged_cost;
        }
    }
    out.days = days.into_values().collect();
    out.days.sort_by(|a, b| {
        a.date
            .cmp(&b.date)
            .then_with(|| utf16_cmp(&a.model, &b.model))
            .then_with(|| utf16_cmp(&a.project, &b.project))
            .then_with(|| a.flags.cmp(&b.flags))
    });
}

/// The files `found` read into `cache` (a new one only when it changed since `since`); the keys
/// of those found. Stops when a reading was cancelled.
fn read_files(
    found: &[Found],
    files: &mut HashMap<String, FileState>,
    reader: &mut FileReader,
    since: i64,
) -> HashSet<String> {
    let mut present = HashSet::new();
    for f in found {
        present.insert(f.key.clone());
        // (Untouched for longer than the history is kept: nothing in it counts.)
        if !files.contains_key(&f.key) && f.mtime < since {
            continue;
        }
        let state = files.entry(f.key.clone()).or_default();
        if !reader.read(f, state) {
            break;
        }
    }
    present
}

/// The cache of `source` as `options` name it (empty: none, or not to be trusted).
fn cache_of(source: &Source, options: &ReadOptions, stats: &mut ReadStats) -> Cache {
    if options.cache_file.is_empty() {
        return Cache::default();
    }
    let mut existed = false;
    let loaded = load_cache(&options.cache_file, &source.key(), &mut existed);
    stats.cache_rebuilt = loaded.is_none() && existed;
    loaded.unwrap_or_default()
}

/// Reads the logs of `source` (blocking): only what changed since the cache last read them, then
/// writes the cache. Cancelled: `History::error` "cancelled", nothing written.
pub fn read_history(source: &Source, options: &ReadOptions) -> History {
    read_history_with(source, options, &mut ReadStats::default())
}

/// [`read_history`], with what the reading did in `stats`.
pub fn read_history_with(source: &Source, options: &ReadOptions, stats: &mut ReadStats) -> History {
    *stats = ReadStats::default();
    let mut out = History {
        provider: source.provider,
        ..History::default()
    };
    if !source.valid() {
        out.error = "no_source".to_owned();
        return out;
    }
    let now = options.now_ms;
    let since = now.saturating_sub(RETENTION_DAYS * DAY_MS);
    let mut cache = cache_of(source, options, stats);
    let found = discover(source, options, &mut out.found);
    let present = {
        let Cache { files, keys } = &mut cache;
        let mut reader = FileReader::new(source.provider, keys, options, since, stats);
        read_files(&found, files, &mut reader, since)
    };
    if options.cancelled() {
        stats.cancelled = true;
        out.error = "cancelled".to_owned();
        return out;
    }
    prune(&mut cache, &present, since);
    if !options.cache_file.is_empty() && !save_cache(&options.cache_file, &source.key(), &cache) {
        out.error = "cache_not_written".to_owned();
    }
    collect_days(&cache, &options.time_zone, &mut out);
    out.read_at_ms = Some(now);
    out
}

//! The vault's helpers (`vaultutil_p.h`, `vaultutil.cpp`): path arithmetic, the files Brulion
//! handles as text, reads with a limit, atomic writes with the folder's stamps around their
//! steps, the probe of a folder's clock, and the leftovers of interrupted writes — over the lent
//! file system.

use std::io::Read;

use brulion_util::paths;

use crate::config::{
    is_chat_thread_path, is_comment_path, is_config_conflict_copy, is_notebook_settings_file,
};
use crate::fs::{FsWriter, Replaced, VaultFs};
use crate::types::VaultPath;

/// ".brulion" — the folder of the shared vault settings (ignored except for config.json).
pub const CONFIG_FOLDER: &str = ".brulion";

/// "\xEF\xBB\xBF" — the UTF-8 byte order mark.
pub const UTF8_BOM: &[u8] = b"\xef\xbb\xbf";

/// Ancestor folders, outermost first: "a/b/c.md" → ["a", "a/b"]; "c.md" → [].
pub fn ancestors(path: &str) -> Vec<String> {
    path.match_indices('/')
        .map(|(i, _)| path[..i].to_string())
        .collect()
}

/// True if `path` equals `dir` or lies inside it. The root ("") contains everything.
pub fn is_within(path: &str, dir: &str) -> bool {
    dir.is_empty() || path == dir || is_strictly_within(path, dir)
}

/// True if `path` lies strictly inside `dir`.
pub fn is_strictly_within(path: &str, dir: &str) -> bool {
    if dir.is_empty() {
        return !path.is_empty();
    }
    path.len() > dir.len() && path.as_bytes()[dir.len()] == b'/' && path.starts_with(dir)
}

/// Re-roots `path` from `from` to `to`: rebase("a/x/y.md", "a", "b") == "b/x/y.md". `path` must
/// be within `from`.
pub fn rebase(path: &str, from: &str, to: &str) -> VaultPath {
    if path == from {
        return to.to_string();
    }
    let rest = if from.is_empty() {
        path
    } else {
        &path[from.len() + 1..]
    };
    if to.is_empty() {
        return rest.to_string();
    }
    format!("{to}/{rest}")
}

/// Inserts `suffix` before the extension of the last segment: ("a/b.md", " 2") → "a/b 2.md".
/// Folders (`is_dir`), names without an extension and dot files (".env") get it appended.
pub fn insert_before_extension(path: &str, suffix: &str, is_dir: bool) -> VaultPath {
    let slash = path.rfind('/').map_or(-1, |i| i as isize);
    let dot = path.rfind('.').map_or(-1, |i| i as isize);
    if is_dir || dot <= slash + 1 {
        return format!("{path}{suffix}");
    }
    let dot = dot as usize;
    format!("{}{suffix}{}", &path[..dot], &path[dot..])
}

/// `base`, or the first of "Name 2.ext", "Name 3.ext", … for which `is_taken` is false. Unlike
/// `paths::unique_path()` the extension keeps its case ("Raport.PDF" → "Raport 2.PDF").
pub fn unique_name(base: &str, mut is_taken: impl FnMut(&str) -> bool, is_dir: bool) -> VaultPath {
    if !is_taken(base) {
        return base.to_string();
    }
    let mut i = 2u64;
    loop {
        let candidate = insert_before_extension(base, &format!(" {i}"), is_dir);
        if !is_taken(&candidate) {
            return candidate;
        }
        i += 1;
    }
}

/// Local wall-clock trash stamp "yyyyMMdd-HHmmss".
pub fn trash_stamp(time: jiff::civil::DateTime) -> String {
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        time.year(),
        time.month(),
        time.day(),
        time.hour(),
        time.minute(),
        time.second()
    )
}

/// Removes a " (yyyyMMdd-HHmmss)" or " (yyyyMMdd-HHmmss) n" trash suffix from one path segment
/// ("a (20261014-101112) 2.md" → "a.md"): every match of PCRE's
/// ` \(\d{8}-\d{6}\)(?: \d+)?(?=\.[^.]*\z|\z)` (`\d` is ASCII only without UCP).
pub fn strip_trash_stamp(segment: &str) -> String {
    let b = segment.as_bytes();
    let mut out = String::with_capacity(segment.len());
    let mut i = 0;
    let mut copied = 0;
    while i < b.len() {
        if let Some(end) = trash_stamp_at(b, i) {
            out.push_str(&segment[copied..i]);
            i = end;
            copied = end;
            continue;
        }
        i += 1;
    }
    out.push_str(&segment[copied..]);
    out
}

/// The end of a trash stamp match at `at`, if one starts there (the lookahead included).
fn trash_stamp_at(b: &[u8], at: usize) -> Option<usize> {
    let digits = |from: usize, n: usize| {
        from + n <= b.len() && b[from..from + n].iter().all(u8::is_ascii_digit)
    };
    let mut i = at;
    if b.get(i) != Some(&b' ') || b.get(i + 1) != Some(&b'(') {
        return None;
    }
    i += 2;
    if !digits(i, 8)
        || b.get(i + 8) != Some(&b'-')
        || !digits(i + 9, 6)
        || b.get(i + 15) != Some(&b')')
    {
        return None;
    }
    i += 16;
    // (?: \d+)? is greedy, then backtracks: try the longest run first, then none.
    let lookahead =
        |pos: usize| pos == b.len() || (b[pos] == b'.' && !b[pos + 1..].contains(&b'.'));
    if b.get(i) == Some(&b' ') {
        let mut j = i + 1;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        // Every shorter run fails the lookahead (a digit follows), so only the longest counts.
        if j > i + 1 && lookahead(j) {
            return Some(j);
        }
    }
    lookahead(i).then_some(i)
}

/// Files Brulion handles as UTF-8 text (hashed, cached and snapshotted into History);
/// everything else is binary and compared by size and modification time only.
pub fn is_text_path(path: &str) -> bool {
    const TEXT: &[&str] = &[
        ".md",
        ".markdown",
        ".txt",
        ".text",
        ".json",
        ".canvas",
        ".excalidraw",
        ".base",
        ".csv",
        ".tsv",
        ".css",
        ".html",
        ".htm",
        ".xml",
        ".svg",
        ".yml",
        ".yaml",
        ".toml",
        ".ini",
        ".ics",
        ".opml",
        ".org",
        ".tex",
        ".rst",
        ".adoc",
        ".log",
        ".js",
        ".mjs",
        ".ts",
        ".edn",
    ];
    let ext = paths::extension(path);
    TEXT.contains(&ext.as_str())
}

/// Paths the vault tracks: everything `paths::is_ignored()` lets through, plus the notebook's
/// settings files, the conflict copies of its settings, comments, and persisted AI chat threads.
pub fn is_tracked(path: &str) -> bool {
    !path.is_empty()
        && (is_notebook_settings_file(path)
            || is_config_conflict_copy(path)
            || is_comment_path(path)
            || is_chat_thread_path(path)
            || !paths::is_ignored(path))
}

/// UTF-8 bytes to text with a leading byte order mark removed (`QString::fromUtf8()` drops a
/// second one too; every byte of a broken character is one U+FFFD).
pub fn decode_utf8(bytes: &[u8]) -> String {
    brulion_qt::from_utf8(bytes.strip_prefix(UTF8_BOM).unwrap_or(bytes))
}

/// `later` − `earlier` of two fine stamps of the same clock (modulo 2^64: right for any two
/// stamps less than 292 years apart).
pub fn fine_stamp_age(later: i64, earlier: i64) -> i64 {
    (later as u64).wrapping_sub(earlier as u64) as i64
}

/// The modification time of the folder (or file) at `abs` in nanoseconds of the file system's
/// clock, when finer than milliseconds (`Target::fine_mtime`).
pub fn fine_mtime(fs: &dyn VaultFs, abs: &str) -> Option<i64> {
    fs.metadata(abs)?.target?.fine_mtime
}

/// A file's content as [`read_content`] found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContentRead {
    Ok(Vec<u8>),
    /// More than the limit, by its size or by what reading it gave.
    TooBig,
    /// A symlink: the vault never follows links to files.
    Link,
    /// Cannot be opened or read (`QFile::errorString()`).
    Failed(String),
}

impl ContentRead {
    pub fn is_ok(&self) -> bool {
        matches!(self, ContentRead::Ok(_))
    }
    pub fn into_bytes(self) -> Option<Vec<u8>> {
        match self {
            ContentRead::Ok(bytes) => Some(bytes),
            _ => None,
        }
    }
}

/// The content of the file at `abs`, at most `limit` bytes: every read in the vault goes through
/// here (a link is refused first).
pub fn read_content(fs: &dyn VaultFs, abs: &str, limit: u64) -> ContentRead {
    if fs.metadata(abs).is_some_and(|m| m.is_symlink) {
        return ContentRead::Link;
    }
    match fs.read(abs, limit) {
        Ok(Some(bytes)) => ContentRead::Ok(bytes),
        Ok(None) => ContentRead::TooBig,
        Err(error) => ContentRead::Failed(error),
    }
}

/// What a caller saw of a file when it read it to decide on a write (a compare-and-swap: write
/// only over what it compared), for [`save_atomically_stamped`]'s check right before its rename.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReadMark {
    /// No file was there: the write creates one.
    pub absent: bool,
    pub size: i64,
    /// The modification time (ms since the epoch).
    pub mtime_ms: i64,
    pub fine_mtime: Option<i64>,
    /// What the read gave.
    pub bytes: Vec<u8>,
    /// The monotonic clock when the mark was taken (before the stat); `None`: never.
    pub since_ns: Option<u64>,
}

/// A [`ReadMark`] of the file at `abs` as it is now (stat first, then the clock — call it right
/// before reading; the caller sets `bytes` after the read). `absent` when no file is there.
pub fn mark_before_read(fs: &dyn VaultFs, abs: &str) -> ReadMark {
    let mut mark = ReadMark {
        size: -1,
        ..Default::default()
    };
    match fs.metadata(abs) {
        Some(meta) if meta.exists() || meta.is_symlink => {
            if let Some(t) = &meta.target {
                mark.size = t.size;
                mark.mtime_ms = t.mtime_ms;
                mark.fine_mtime = t.fine_mtime;
            } else {
                // (A link leading nowhere: QFileInfo's size 0 and an invalid time.)
                mark.size = 0;
            }
        }
        _ => mark.absent = true,
    }
    mark.since_ns = Some(fs.monotonic_ns());
    mark
}

/// Two clock ticks of a kernel without fine-grained times (Windows' 15.6 ms among them).
pub const RACY_NS: i64 = 100_000_000;
/// How long after a write with a coarse file time another write of the same size can keep the
/// stat: FAT's 2 s tick with a margin.
pub const SETTLE_MS: i64 = 3000;
/// Under the finest tick of any clock that stamps files.
pub const CLOCK_PROBE_SPAN_NS: u64 = 400_000;
/// The waits between the attempts of a rename refused for a moment (ms), 0.3 s in all.
pub const REPLACE_WAITS_MS: [u64; 5] = [10, 20, 40, 80, 160];
/// A leftover is removed only after this long without a change.
pub const LEFTOVER_AGE_MS: i64 = 24 * 60 * 60 * 1000;

/// True when an unchanged size and modification time prove that a file is still what `mark`
/// read: its time is fine-grained and was already old when it was read — more than [`RACY_NS`]
/// plus the time since `mark` before `now_stamp`.
pub fn stamps_vouch(
    fs: &dyn VaultFs,
    mark: &ReadMark,
    fine: Option<i64>,
    now_stamp: Option<i64>,
) -> bool {
    let since = match mark.since_ns {
        Some(start) => fs.monotonic_ns().saturating_sub(start) as i64,
        None => i64::MAX / 2,
    };
    match (fine, now_stamp) {
        (Some(fine), Some(now)) => fine_stamp_age(now, fine) >= RACY_NS.saturating_add(since),
        _ => false,
    }
}

/// True when the file at `abs` still is what `mark` saw: the same kind, size and times — and,
/// where those cannot tell, the same bytes, read again.
pub fn still_as_read(fs: &dyn VaultFs, abs: &str, mark: &ReadMark, now_stamp: Option<i64>) -> bool {
    let meta = fs.metadata(abs);
    if mark.absent {
        return meta.is_none_or(|m| !m.exists() && !m.is_symlink);
    }
    let Some(meta) = meta else {
        return false;
    };
    let Some(t) = meta
        .target
        .as_ref()
        .filter(|_| !meta.is_symlink && meta.is_file())
    else {
        return false;
    };
    if t.size != mark.size || t.mtime_ms != mark.mtime_ms || t.fine_mtime != mark.fine_mtime {
        return false;
    }
    if stamps_vouch(fs, mark, t.fine_mtime, now_stamp) {
        return true;
    }
    // The stamps cannot tell: the bytes decide (this one file's, read again).
    matches!(read_content(fs, abs, mark.bytes.len() as u64), ContentRead::Ok(bytes) if bytes == mark.bytes)
}

/// What the clock that stamps a folder's changes can tell apart ([`probe_folder_clock`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderClock {
    /// Every change of the folder's entries made right after a look at its stamp moved it.
    Fine,
    /// A change right after a look kept the stamp: the clock's tick stamps every change within it.
    Coarse,
    /// The probe could not tell.
    Unknown,
}

fn own_temp_name() -> String {
    format!(".brulion-tmp-{:016x}", rand::random::<u64>())
}

/// Removes a file of the probe — again a moment later when another program holds it.
fn remove_probe(fs: &dyn VaultFs, path: &str) -> bool {
    for wait in [0, 10, 40] {
        if wait > 0 {
            fs.sleep_ms(wait);
        }
        if fs.remove_file(path) {
            return true;
        }
    }
    false
}

/// The absolute path of `name` in the folder `dir` ("E:/" at a drive's root: no "E://").
fn file_in(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

/// Probes the clock of the folder `dir`: four own changes of its entries (two files
/// `.brulion-tmp-…` created and removed), each right after a look at the folder's stamp. Coarse as
/// soon as one kept the stamp; Fine when every one moved it within [`CLOCK_PROBE_SPAN_NS`]; a
/// slower attempt is made again, four attempts in all, then Unknown.
pub fn probe_folder_clock(fs: &dyn VaultFs, dir: &str, stamp: Option<i64>) -> FolderClock {
    const ATTEMPTS: usize = 4;
    const CHANGES: usize = 4;
    for attempt in 0..ATTEMPTS {
        let mut last = if attempt == 0 && stamp.is_some() {
            stamp
        } else {
            fine_mtime(fs, dir)
        };
        let Some(mut last_stamp) = last.take() else {
            return FolderClock::Unknown;
        };
        let start = fs.monotonic_ns();
        let mut probe = String::new();
        for change in 0..CHANGES {
            let changed = if change % 2 == 0 {
                probe = file_in(dir, &own_temp_name());
                let made = fs.create_new(&probe).is_ok();
                if !made {
                    probe.clear();
                }
                made
            } else {
                let removed = remove_probe(fs, &probe);
                probe.clear();
                removed
            };
            let now = if changed { fine_mtime(fs, dir) } else { None };
            match now {
                Some(now) if now != last_stamp => last_stamp = now,
                _ => {
                    if !probe.is_empty() {
                        remove_probe(fs, &probe);
                    }
                    return if now.is_some() {
                        FolderClock::Coarse
                    } else {
                        FolderClock::Unknown
                    };
                }
            }
        }
        if fs.monotonic_ns().saturating_sub(start) < CLOCK_PROBE_SPAN_NS {
            return FolderClock::Fine;
        }
    }
    FolderClock::Unknown
}

/// What [`save_atomically_stamped`] saw of the folder around its own changes of its entries.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StampedSave {
    pub ok: bool,
    /// Why not, when !ok.
    pub error: String,
    /// The file was not what the caller's ReadMark saw right before the rename: nothing written.
    pub changed: bool,
    /// The written file's modification time is fine-grained.
    pub fine_stamps: bool,
    /// The folder's fine stamp right before the save's first change of its entries, right after
    /// the temporary file was created, right before the rename and right after it.
    pub before: Option<i64>,
    pub after_temp: Option<i64>,
    pub before_rename: Option<i64>,
    pub after: Option<i64>,
    /// [`probe_folder_clock`] of the folder, when the save was asked to probe.
    pub folder_clock: Option<FolderClock>,
    /// The written file's fine stamp, taken from the temporary file before the rename.
    pub file_mtime: Option<i64>,
    pub file_size: i64,
}

/// "another program changed it meanwhile" — the reason in "Cannot write %1: %2".
pub const CHANGED_MEANWHILE: &str = "another program changed it meanwhile";

/// A new empty file with an own temporary name (`.brulion-tmp-` and 16 hexadecimal digits) in
/// the folder `dir`, open for writing; its absolute path with it.
pub fn create_own_temp(fs: &dyn VaultFs, dir: &str) -> Result<(String, Box<dyn FsWriter>), String> {
    let mut attempt = 0;
    loop {
        let path = file_in(dir, &own_temp_name());
        match fs.create_new(&path) {
            Ok(writer) => return Ok((path, writer)),
            Err(e) if attempt < 8 && e.exists => attempt += 1,
            Err(e) => return Err(e.message),
        }
    }
}

/// Writes `bytes` to `abs` atomically (a temporary file synced, then renamed over it — the
/// fallback without a sync of its own, `QSaveFile`'s): a rename refused for a moment is tried
/// again three times within about a tenth of a second.
pub fn save_atomically(fs: &dyn VaultFs, abs: &str, bytes: &[u8]) -> Result<(), String> {
    const ATTEMPTS: u64 = 4;
    let dir = parent_dir(abs);
    if let Some(meta) = fs.metadata(abs)
        && meta.exists()
        && !meta.target.as_ref().is_some_and(|t| t.writable)
    {
        return Err(format!("Existing file {abs} is not writable"));
    }
    let mut attempt = 1;
    loop {
        let (temp, mut writer) = create_own_temp(fs, &dir)?;
        if fs.metadata(abs).is_some_and(|m| m.exists()) {
            fs.copy_permissions(abs, &temp);
        }
        let written = writer
            .write_all(bytes)
            .and_then(|()| writer.flush())
            .map_err(|e| e.to_string())
            .and_then(|()| writer.sync());
        drop(writer);
        if let Err(error) = written {
            fs.remove_file(&temp);
            return Err(error);
        }
        match fs.replace(&temp, abs) {
            Replaced::Done => return Ok(()),
            Replaced::Busy(error) if attempt < ATTEMPTS => {
                fs.remove_file(&temp);
                let _ = error;
                fs.sleep_ms(15 * attempt);
                attempt += 1;
            }
            Replaced::Busy(error) | Replaced::Failed(error) => {
                fs.remove_file(&temp);
                return Err(error);
            }
        }
    }
}

/// The folder of the absolute path `abs` (`QFileInfo::absolutePath()`).
pub fn parent_dir(abs: &str) -> String {
    match abs.rfind('/') {
        Some(0) => "/".to_string(),
        Some(i) if i == 2 && abs.as_bytes().get(1) == Some(&b':') => abs[..3].to_string(),
        Some(i) => abs[..i].to_string(),
        None => ".".to_string(),
    }
}

use std::io::Write;

/// How the temporary file of [`save_with_temp`] gets its content.
enum Fill<'a> {
    Bytes(&'a [u8]),
    Staged,
}

/// The rest of [`save_atomically_stamped`] and [`commit_staged_stamped`] once the temporary file
/// `temp` is there: content, sync, the caller's check, the rename. The temporary file is gone
/// afterwards unless it was renamed.
#[allow(clippy::too_many_arguments)]
fn replace_with_temp(
    fs: &dyn VaultFs,
    mut out: StampedSave,
    temp: &str,
    writer: Option<Box<dyn FsWriter>>,
    abs: &str,
    dir: &str,
    fill: Fill<'_>,
    before_rename: &mut dyn FnMut(),
    expect: Option<&ReadMark>,
) -> StampedSave {
    let failed = |mut out: StampedSave, why: String| {
        out.error = why;
        fs.remove_file(temp);
        out.before = None;
        out.after_temp = None;
        out.before_rename = None;
        out.file_mtime = None;
        out
    };
    if fs.metadata(abs).is_some_and(|m| m.exists()) {
        fs.copy_permissions(abs, temp);
    }
    let synced = match (fill, writer) {
        (Fill::Bytes(bytes), Some(mut writer)) => writer
            .write_all(bytes)
            .and_then(|()| writer.flush())
            .map_err(|e| e.to_string())
            .and_then(|()| writer.sync()),
        (_, Some(mut writer)) => writer.sync(),
        (_, None) => fs.sync_file(temp),
    };
    if let Err(error) = synced {
        return failed(out, error);
    }
    let temp_meta = fs.metadata(temp).and_then(|m| m.target);
    out.file_mtime = temp_meta.as_ref().and_then(|t| t.fine_mtime);
    out.file_size = temp_meta.map_or(-1, |t| t.size);
    before_rename();
    let mut attempt = 0;
    let result = loop {
        if let Some(expect) = expect
            && !still_as_read(fs, abs, expect, out.file_mtime)
        {
            out.changed = true;
            return failed(out, CHANGED_MEANWHILE.to_string());
        }
        out.before_rename = fine_mtime(fs, dir);
        let result = fs.replace(temp, abs);
        if !matches!(result, Replaced::Busy(_)) || attempt == REPLACE_WAITS_MS.len() {
            break result;
        }
        fs.sleep_ms(REPLACE_WAITS_MS[attempt]);
        attempt += 1;
    };
    match result {
        Replaced::Done => {}
        Replaced::Busy(error) | Replaced::Failed(error) => return failed(out, error),
    }
    out.after = fine_mtime(fs, dir);
    out.fine_stamps = out.file_mtime.is_some();
    out.ok = true;
    out
}

/// [`save_atomically`] that writes the temporary file itself, syncs it and only then renames it
/// over the file, taking the folder's stamps around each step ([`StampedSave`]). `before_rename`
/// (tests) runs between the sync and the rename. `expect`: the file must still be what the
/// caller read ([`still_as_read`], right before every attempt of the rename), else nothing is
/// written (`changed`). `probe_clock`: [`probe_folder_clock`] of the folder first. Without a sync
/// of its own ([`VaultFs::syncs`] false) it is [`save_atomically`] without stamps.
pub fn save_atomically_stamped(
    fs: &dyn VaultFs,
    abs: &str,
    bytes: &[u8],
    before_rename: &mut dyn FnMut(),
    expect: Option<&ReadMark>,
    probe_clock: bool,
) -> StampedSave {
    let mut out = StampedSave {
        file_size: -1,
        ..Default::default()
    };
    if !fs.syncs() {
        before_rename();
        if let Some(expect) = expect
            && !still_as_read(fs, abs, expect, None)
        {
            out.changed = true;
            out.error = CHANGED_MEANWHILE.to_string();
            return out;
        }
        match save_atomically(fs, abs, bytes) {
            Ok(()) => {
                out.ok = true;
                out.fine_stamps = fine_mtime(fs, abs).is_some();
            }
            Err(error) => out.error = error,
        }
        return out;
    }
    if let Some(meta) = fs.metadata(abs)
        && meta.exists()
        && !meta.target.as_ref().is_some_and(|t| t.writable)
    {
        out.error = format!("Existing file {abs} is not writable");
        return out;
    }
    let dir = parent_dir(abs);
    out.before = fine_mtime(fs, &dir);
    if probe_clock {
        out.folder_clock = Some(match out.before {
            Some(_) => probe_folder_clock(fs, &dir, out.before),
            None => FolderClock::Unknown,
        });
    }
    let (temp, writer) = match create_own_temp(fs, &dir) {
        Ok(made) => made,
        Err(error) => {
            out.error = error;
            return out;
        }
    };
    out.after_temp = fine_mtime(fs, &dir);
    replace_with_temp(
        fs,
        out,
        &temp,
        Some(writer),
        abs,
        &dir,
        Fill::Bytes(bytes),
        before_rename,
        expect,
    )
}

/// [`save_atomically_stamped`] of a temporary file written beforehand, piece by piece (a
/// download): `staged`, made by [`create_own_temp`] in the folder of `abs`, is synced and renamed
/// over the file with the same checks and stamps — `after_temp` is `before`. The staged file is
/// gone afterwards, also when the save fails.
pub fn commit_staged_stamped(
    fs: &dyn VaultFs,
    abs: &str,
    staged: &str,
    before_rename: &mut dyn FnMut(),
    expect: Option<&ReadMark>,
    probe_clock: bool,
) -> StampedSave {
    let mut out = StampedSave {
        file_size: -1,
        ..Default::default()
    };
    let sync = fs.syncs();
    let dir = parent_dir(abs);
    if let Some(meta) = fs.metadata(abs)
        && meta.exists()
        && !meta.target.as_ref().is_some_and(|t| t.writable)
    {
        out.error = format!("Existing file {abs} is not writable");
        fs.remove_file(staged);
        return out;
    }
    if sync {
        out.before = fine_mtime(fs, &dir);
        if probe_clock {
            out.folder_clock = Some(match out.before {
                Some(_) => probe_folder_clock(fs, &dir, out.before),
                None => FolderClock::Unknown,
            });
        }
        out.after_temp = out.before;
    } else {
        // Renamed unsynced and without stamps.
        before_rename();
        if let Some(expect) = expect
            && !still_as_read(fs, abs, expect, None)
        {
            out.changed = true;
            out.error = CHANGED_MEANWHILE.to_string();
            fs.remove_file(staged);
            return out;
        }
        return match fs.replace(staged, abs) {
            Replaced::Done => {
                out.ok = true;
                out.fine_stamps = fine_mtime(fs, abs).is_some();
                out
            }
            Replaced::Busy(error) | Replaced::Failed(error) => {
                out.error = error;
                fs.remove_file(staged);
                out
            }
        };
    }
    if fs
        .metadata(staged)
        .is_none_or(|m| m.is_symlink || !m.is_file())
    {
        out.error = "No such file or directory".to_string();
        fs.remove_file(staged);
        return out;
    }
    replace_with_temp(
        fs,
        out,
        staged,
        None,
        abs,
        &dir,
        Fill::Staged,
        before_rename,
        expect,
    )
}

/// The name of a temporary file one of Brulion's own atomic writes leaves behind when it is
/// stopped between writing it and renaming it: `.brulion-tmp-` and 16 hexadecimal digits, a UUID
/// (the Android widget's journal append) or `CaseProbe-` and six letters or digits (the backup's
/// case probe). Never the shorter base-36 names of a case-only rename.
pub fn is_leftover_temp_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix(".brulion-tmp-") else {
        return false;
    };
    let hex = |s: &str| {
        s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    };
    if rest.len() == 16 && hex(rest) {
        return true;
    }
    let groups: Vec<&str> = rest.split('-').collect();
    if groups.len() == 5
        && groups.iter().map(|g| g.len()).eq([8, 4, 4, 4, 12])
        && groups.iter().all(|g| hex(g))
    {
        return true;
    }
    rest.strip_prefix("CaseProbe-")
        .is_some_and(|s| s.len() == 6 && s.bytes().all(|c| c.is_ascii_alphanumeric()))
}

/// Removes the file at `abs` when it is a leftover: a regular file — never a link or a folder —
/// with a leftover's name, unchanged for [`LEFTOVER_AGE_MS`] before `now_ms`.
pub fn remove_leftover_temp(fs: &dyn VaultFs, abs: &str, now_ms: i64) -> bool {
    let Some(meta) = fs.metadata(abs) else {
        return false;
    };
    let name = abs.rsplit('/').next().unwrap_or("");
    if meta.is_symlink || !meta.is_file() || !is_leftover_temp_name(name) {
        return false;
    }
    let t = meta.target.expect("a file");
    let newest = [Some(t.mtime_ms), t.ctime_ms, t.birth_ms]
        .into_iter()
        .flatten()
        .max();
    // (No time at all, or one from the future: kept.)
    match newest {
        Some(newest) if now_ms - newest >= LEFTOVER_AGE_MS => fs.remove_file(abs),
        _ => false,
    }
}

/// Reads all of `reader` in pieces of `piece` bytes, giving each to `each`.
pub fn read_pieces(
    mut reader: impl Read,
    piece: usize,
    mut each: impl FnMut(&[u8]),
) -> Result<u64, String> {
    let mut buf = vec![0u8; piece];
    let mut total = 0u64;
    loop {
        let got = match reader.read(&mut buf) {
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.to_string()),
        };
        if got == 0 {
            return Ok(total);
        }
        each(&buf[..got]);
        total += got as u64;
    }
}

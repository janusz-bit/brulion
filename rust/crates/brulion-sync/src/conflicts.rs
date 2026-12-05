//! Conflict copies (`conflicts.h`): Brulion's own ("Note.conflict-<device>-<yyyyMMdd-HHmmss>.md",
//! made by the WebDAV engine when both sides changed and could not be merged) and Syncthing's
//! ("Note.sync-conflict-<yyyyMMdd>-<HHmmss>-<DEVICE>.md"). The Sync Center lists them so the
//! user can merge them back.

use brulion_util::paths::{self, parse_syncthing_conflict};
use brulion_util::unicode::{is_digit, is_letter, is_number, nfc};
use brulion_vault::types::{FileStat, VaultPath};
use jiff::civil::DateTime;

/// Where a conflict copy comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictSource {
    Syncthing,
    Brulion,
}

/// A conflict copy found in the vault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictCopy {
    /// The file the copy belongs to.
    pub original: VaultPath,
    /// The conflict copy itself.
    pub copy: VaultPath,
    /// Local time of the conflict, "YYYY-MM-DDTHH:mm:ss".
    pub time: String,
    /// Syncthing short device id or Brulion device name.
    pub device: String,
    pub source: ConflictSource,
}

/// A parsed Brulion conflict copy name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrulionConflict {
    pub original: VaultPath,
    /// "YYYY-MM-DDTHH:mm:ss".
    pub time: String,
    pub device: String,
}

/// "dir/Name.ext" → ("dir/Name", ".ext"); no extension (or a leading-dot name) → (path, "").
fn split_extension(path: &str) -> (&str, &str) {
    let base = paths::basename(path);
    match base.rfind('.') {
        Some(dot) if dot > 0 => {
            let ext_len = base.len() - dot;
            path.split_at(path.len() - ext_len)
        }
        _ => (path, ""),
    }
}

/// Local wall-clock stamp "yyyyMMdd-HHmmss" (the caller gives the local time: the C++ converts
/// its `QDateTime` with `toLocalTime()`).
pub fn conflict_stamp(time: DateTime) -> String {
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

/// Device name usable inside a file name: letters (any script), digits, '_' and '-' only; other
/// runs become one '-', at most 40 UTF-16 code units (a surrogate pair is never split).
/// "Mój laptop" → "Mój-laptop"; nothing usable → "urzadzenie".
pub fn sanitize_device_name(device: &str) -> String {
    let safe = |c: char| is_letter(c) || is_number(c) || c == '_' || c == '-';
    let mut cleaned = String::new();
    let mut in_unsafe = false;
    for c in nfc(device).chars() {
        if safe(c) {
            in_unsafe = false;
            // "-{2,}" → "-": runs of dashes (the replaced runs included) become one.
            if c == '-' && cleaned.ends_with('-') {
                continue;
            }
            cleaned.push(c);
        } else if !in_unsafe {
            in_unsafe = true;
            if !cleaned.ends_with('-') {
                cleaned.push('-');
            }
        }
    }
    let mut cleaned = cleaned.trim_matches('-').to_owned();
    // truncate(40) in UTF-16 units; a cut inside a pair drops its high surrogate too.
    let mut units = 0;
    let mut end = cleaned.len();
    for (i, c) in cleaned.char_indices() {
        if units + c.len_utf16() > 40 {
            end = i;
            break;
        }
        units += c.len_utf16();
    }
    cleaned.truncate(end);
    let cleaned = cleaned.trim_matches('-'); // the cut may end in '-' again
    if cleaned.is_empty() {
        "urzadzenie".to_owned()
    } else {
        cleaned.to_owned()
    }
}

/// "dir/Name.ext" → "dir/Name.conflict-<device>-<yyyyMMdd-HHmmss>.ext" (no extension:
/// appended). The caller makes the path unique (Vault::create appends " 2").
pub fn conflict_copy_path(path: &str, device: &str, time: DateTime) -> VaultPath {
    let (stem, ext) = split_extension(path);
    format!(
        "{stem}.conflict-{}-{}{ext}",
        sanitize_device_name(device),
        conflict_stamp(time)
    )
}

/// `n` characters matching `\d` (PCRE2 with UCP: Unicode's Nd) at the start of `s`: their
/// byte length.
fn digits(s: &str, n: usize) -> Option<usize> {
    let mut it = s.char_indices();
    for _ in 0..n {
        let (_, c) = it.next()?;
        if !is_digit(c) {
            return None;
        }
    }
    Some(it.next().map_or(s.len(), |(i, _)| i))
}

/// `(?: \d+)?(\.[^./]*)?$` on `r`: the extension group (empty when absent).
fn tail_extension(r: &str) -> Option<&str> {
    let mut r = r;
    if let Some(rest) = r.strip_prefix(' ') {
        let n = rest.chars().take_while(|&c| is_digit(c)).count();
        if n > 0 {
            let len: usize = rest.chars().take(n).map(char::len_utf8).sum();
            // Fewer digits leave a digit that neither the extension nor `$` can take.
            r = &rest[len..];
        }
    }
    if r.starts_with('.') && !r[1..].contains(['.', '/']) {
        return Some(r);
    }
    (r.is_empty() || r == "\n").then_some("")
}

/// `-(\d{8})-(\d{6})(?: \d+)?(\.[^./]*)?$` on `t`: (date, time, extension).
fn conflict_tail(t: &str) -> Option<(&str, &str, &str)> {
    let t = t.strip_prefix('-')?;
    let d_len = digits(t, 8)?;
    let rest = t[d_len..].strip_prefix('-')?;
    let t_len = digits(rest, 6)?;
    let ext = tail_extension(&rest[t_len..])?;
    Some((&t[..d_len], &rest[..t_len], ext))
}

/// `s.mid(from, n)` in UTF-16 units (a cut pair becomes U+FFFD; the C++ keeps the surrogate).
fn mid16(units: &[u16], from: usize, n: usize) -> String {
    let start = from.min(units.len());
    let end = (from + n).min(units.len());
    String::from_utf16_lossy(&units[start..end])
}

/// Parse "dir/Name.conflict-<device>-<yyyyMMdd>-<HHmmss>[ N].ext"; `None` for other names.
/// PCRE's `^(.*)\.conflict-(.+)-(\d{8})-(\d{6})(?: \d+)?(\.[^./]*)?$` on the base name, with
/// its backtracking: the last marker that fits, the longest device name.
pub fn parse_brulion_conflict(path: &str) -> Option<BrulionConflict> {
    const MARK: &str = ".conflict-";
    let base = paths::basename(path);
    let starts: Vec<usize> = base.match_indices(MARK).map(|(i, _)| i).collect();
    for &at in starts.iter().rev() {
        if base[..at].contains('\n') {
            continue;
        }
        let after = &base[at + MARK.len()..];
        let line_end = after.find('\n').unwrap_or(after.len());
        // (.+): the longest device first.
        let ends: Vec<usize> = after[..line_end]
            .char_indices()
            .map(|(i, c)| i + c.len_utf8())
            .collect();
        for &dev_end in ends.iter().rev() {
            let Some((d, t, ext)) = conflict_tail(&after[dev_end..]) else {
                continue;
            };
            if at == 0 {
                return None; // the name before the marker is empty
            }
            let d: Vec<u16> = d.encode_utf16().collect();
            let t: Vec<u16> = t.encode_utf16().collect();
            let time = format!(
                "{}-{}-{}T{}:{}:{}",
                mid16(&d, 0, 4),
                mid16(&d, 4, 2),
                mid16(&d, 6, 2),
                mid16(&t, 0, 2),
                mid16(&t, 2, 2),
                mid16(&t, 4, 2)
            );
            return Some(BrulionConflict {
                original: paths::join(paths::dirname(path), &format!("{}{ext}", &base[..at])),
                time,
                device: after[..dev_end].to_owned(),
            });
        }
    }
    None
}

/// Conflict copies among `files` (Syncthing and Brulion; folders skipped), sorted by original
/// path, then time.
pub fn find_conflicts(files: &[FileStat]) -> Vec<ConflictCopy> {
    let mut out = Vec::new();
    for file in files.iter().filter(|f| !f.is_dir) {
        if let Some(st) = parse_syncthing_conflict(&file.path) {
            out.push(ConflictCopy {
                original: st.original,
                copy: file.path.clone(),
                time: st.time,
                device: st.device,
                source: ConflictSource::Syncthing,
            });
        } else if let Some(own) = parse_brulion_conflict(&file.path) {
            out.push(ConflictCopy {
                original: own.original,
                copy: file.path.clone(),
                time: own.time,
                device: own.device,
                source: ConflictSource::Brulion,
            });
        }
    }
    out.sort_by(|a, b| {
        brulion_util::strings::utf16_cmp(&a.original, &b.original)
            .then_with(|| brulion_util::strings::utf16_cmp(&a.time, &b.time))
    });
    out
}

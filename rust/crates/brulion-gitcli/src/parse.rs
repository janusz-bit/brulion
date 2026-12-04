//! `git status`, `git diff --numstat / --raw`, `git worktree list`, `git branch`, gh's pull
//! request URL, and the shared rules (C++ `parse.cpp`).

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

use crate::{
    Branch, BranchStatus, Change, DiffRecords, EntryKind, NumstatEntry, PickedBranch, RawEntry,
    Status, StatusEntry, Worktree,
};
use brulion_qt::from_utf8;

/// The NUL-terminated tokens of `data`; a last token without its NUL (a truncated output) too.
pub(crate) fn split_nul(data: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut rest = data;
    while !rest.is_empty() {
        match rest.iter().position(|&b| b == 0) {
            Some(end) => {
                out.push(&rest[..end]);
                rest = &rest[end + 1..];
            }
            None => {
                out.push(rest);
                break;
            }
        }
    }
    out
}

/// The first `count` space-separated fields of `line` and, with `rest`, what follows the next
/// space (a path, which may hold spaces itself). `None` when the line is shorter.
fn split_fields(line: &[u8], count: usize, rest: bool) -> Option<(Vec<&[u8]>, &[u8])> {
    let mut fields = Vec::with_capacity(count);
    let mut start = 0;
    for i in 0..count {
        match line[start..].iter().position(|&b| b == b' ') {
            Some(space) => {
                fields.push(&line[start..start + space]);
                start += space + 1;
            }
            None if !rest && i == count - 1 => {
                fields.push(&line[start..]);
                return Some((fields, &[]));
            }
            None => return None,
        }
    }
    Some((fields, if rest { &line[start..] } else { &[] }))
}

fn parse_mode(field: &[u8]) -> Option<u32> {
    if field.is_empty() || field.len() > 6 {
        return None;
    }
    brulion_qt::bytes_to_u32(field, 8)
}

fn is_hex(field: &[u8]) -> bool {
    field.len() >= 4 && field.iter().all(u8::is_ascii_hexdigit)
}

fn is_status_letter(c: u8) -> bool {
    matches!(c, b'.' | b'M' | b'T' | b'A' | b'D' | b'R' | b'C' | b'U')
}

/// "XY" of a v2 record.
fn parse_xy(field: &[u8], entry: &mut StatusEntry) -> bool {
    if field.len() != 2 || !is_status_letter(field[0]) || !is_status_letter(field[1]) {
        return false;
    }
    entry.staged = char::from(field[0]);
    entry.unstaged = char::from(field[1]);
    true
}

/// "N..." or "S<c><m><u>".
fn parse_submodule(field: &[u8], entry: &mut StatusEntry) -> bool {
    if field.len() != 4 || (field[0] != b'N' && field[0] != b'S') {
        return false;
    }
    entry.submodule = field[0] == b'S';
    true
}

/// The modes of fields `modes` (into HEAD, index, work tree) and the hex ids of fields `ids`.
fn parse_record_fields(
    f: &[&[u8]],
    entry: &mut StatusEntry,
    modes: [usize; 3],
    ids: &[usize],
) -> bool {
    if !parse_xy(f[0], entry) || !parse_submodule(f[1], entry) {
        return false;
    }
    let (Some(head), Some(index), Some(worktree)) = (
        parse_mode(f[modes[0]]),
        parse_mode(f[modes[1]]),
        parse_mode(f[modes[2]]),
    ) else {
        return false;
    };
    entry.head_mode = head;
    entry.index_mode = index;
    entry.worktree_mode = worktree;
    ids.iter().all(|&i| is_hex(f[i]))
}

fn parse_header(line: &[u8], status: &mut Status) {
    // "# branch.oid <commit> | (initial)", "# branch.head <branch> | (detached)",
    // "# branch.upstream <upstream>", "# branch.ab +<ahead> -<behind>", "# stash <n>".
    let value = |key: &[u8]| -> Option<&[u8]> {
        let rest = line.strip_prefix(key)?;
        rest.strip_prefix(b" ")
    };
    let b: &mut BranchStatus = &mut status.branch;
    if let Some(v) = value(b"# branch.oid") {
        if v == b"(initial)" {
            b.initial = true;
            b.oid.clear();
        } else if is_hex(v) {
            b.oid = from_utf8(v);
        }
    } else if let Some(v) = value(b"# branch.head") {
        if v == b"(detached)" {
            b.detached = true;
            b.head.clear();
        } else if !v.is_empty() {
            b.head = from_utf8(v);
        }
    } else if let Some(v) = value(b"# branch.upstream") {
        b.upstream = from_utf8(v);
    } else if let Some(v) = value(b"# branch.ab") {
        // "+<ahead> -<behind>"
        if let Some(space) = v.iter().position(|&c| c == b' ')
            && space > 1
            && v[0] == b'+'
            && space + 2 < v.len()
            && v[space + 1] == b'-'
            && let (Some(a), Some(behind)) = (
                brulion_qt::bytes_to_i32(&v[1..space]),
                brulion_qt::bytes_to_i32(&v[space + 2..]),
            )
            && a >= 0
            && behind >= 0
        {
            b.ahead = a as u32;
            b.behind = behind as u32;
            b.ahead_behind_known = true;
        }
    } else if let Some(v) = value(b"# stash")
        && let Some(n) = brulion_qt::bytes_to_i32(v)
        && n >= 0
    {
        status.stash_count = n as u32;
    }
}

// ---- git status --------------------------------------------------------------------------------

/// `git status --porcelain=v2 --branch -z [--show-stash]`.
pub fn parse_status(data: &[u8]) -> Status {
    let mut status = Status::default();
    let tokens = split_nul(data);
    let starts_record = |t: &[u8]| t.len() >= 2 && t[1] == b' ';
    let mut i = 0;
    while i < tokens.len() {
        let line = tokens[i];
        i += 1;
        if line.is_empty() {
            continue;
        }
        if !starts_record(line) {
            status.skipped += 1;
            continue;
        }
        let body = &line[2..];
        let mut e = StatusEntry::default();
        match line[0] {
            b'#' => {
                parse_header(line, &mut status);
                continue;
            }
            b'1' => {
                // 1 <XY> <sub> <mH> <mI> <mW> <hH> <hI> <path>
                match split_fields(body, 7, true) {
                    Some((f, path))
                        if parse_record_fields(&f, &mut e, [2, 3, 4], &[5, 6])
                            && !path.is_empty() =>
                    {
                        e.kind = EntryKind::Ordinary;
                        e.path = from_utf8(path);
                    }
                    _ => {
                        status.skipped += 1;
                        continue;
                    }
                }
            }
            b'2' => {
                // 2 <XY> <sub> <mH> <mI> <mW> <hH> <hI> <X><score> <path>NUL<origPath>
                let Some((f, path)) = split_fields(body, 8, true).filter(|(f, path)| {
                    parse_record_fields(f, &mut e, [2, 3, 4], &[5, 6]) && !path.is_empty()
                }) else {
                    status.skipped += 1;
                    // A well-formed record's original path follows; this one's is unknown — when
                    // the next token cannot start a record, it is that path.
                    if i < tokens.len() && !starts_record(tokens[i]) {
                        i += 1;
                    }
                    continue;
                };
                let score = f[7];
                if score.is_empty() || (score[0] != b'R' && score[0] != b'C') {
                    status.skipped += 1;
                    continue;
                }
                e.score =
                    brulion_qt::bytes_to_i32(&score[1..]).map_or(0, |v| v.clamp(0, 100) as u32);
                e.kind = if score[0] == b'R' {
                    EntryKind::Renamed
                } else {
                    EntryKind::Copied
                };
                e.path = from_utf8(path);
                if i >= tokens.len() {
                    status.skipped += 1; // truncated: the original path is missing
                    continue;
                }
                e.old_path = from_utf8(tokens[i]);
                i += 1;
            }
            b'u' => {
                // u <XY> <sub> <m1> <m2> <m3> <mW> <h1> <h2> <h3> <path>
                match split_fields(body, 9, true) {
                    Some((f, path))
                        if parse_record_fields(&f, &mut e, [2, 3, 5], &[6]) && !path.is_empty() =>
                    {
                        e.kind = EntryKind::Unmerged;
                        e.path = from_utf8(path);
                    }
                    _ => {
                        status.skipped += 1;
                        continue;
                    }
                }
            }
            kind @ (b'?' | b'!') => {
                if body.is_empty() {
                    status.skipped += 1;
                    continue;
                }
                e.kind = if kind == b'?' {
                    EntryKind::Untracked
                } else {
                    EntryKind::Ignored
                };
                e.staged = char::from(kind);
                e.unstaged = char::from(kind);
                e.path = from_utf8(body);
            }
            _ => {
                status.skipped += 1;
                continue;
            }
        }
        status.entries.push(e);
    }
    status
}

/// An entry's change against HEAD: Unmerged → Conflicted, Untracked, Ignored; Renamed; Copied →
/// Added; else Deleted when the index or the work tree deleted it, Added when the index added
/// it, Modified (also a type change).
pub fn change_of(entry: &StatusEntry) -> Change {
    match entry.kind {
        EntryKind::Unmerged => return Change::Conflicted,
        EntryKind::Untracked => return Change::Untracked,
        EntryKind::Ignored => return Change::Ignored,
        EntryKind::Renamed => return Change::Renamed,
        EntryKind::Copied => return Change::Added,
        EntryKind::Ordinary => {}
    }
    if entry.staged == 'U' || entry.unstaged == 'U' {
        Change::Conflicted
    } else if entry.staged == 'D' || entry.unstaged == 'D' {
        Change::Deleted
    } else if entry.staged == 'A' {
        Change::Added
    } else {
        Change::Modified
    }
}

/// "modified" | "added" | "deleted" | "renamed" | "untracked" | "conflicted" | "ignored".
pub fn change_name(change: Change) -> &'static str {
    match change {
        Change::Modified => "modified",
        Change::Added => "added",
        Change::Deleted => "deleted",
        Change::Renamed => "renamed",
        Change::Untracked => "untracked",
        Change::Conflicted => "conflicted",
        Change::Ignored => "ignored",
    }
}

/// M A D R U C I — the letter the changes panel shows.
pub fn change_letter(change: Change) -> &'static str {
    match change {
        Change::Modified => "M",
        Change::Added => "A",
        Change::Deleted => "D",
        Change::Renamed => "R",
        Change::Untracked => "U",
        Change::Conflicted => "C",
        Change::Ignored => "I",
    }
}

/// A raw diff's status letter (A C D M R T U X) as a Change: C → Added, T → Modified,
/// U → Conflicted, anything else → Modified.
pub fn change_of_raw_status(status: char) -> Change {
    match status {
        'A' | 'C' => Change::Added,
        'D' => Change::Deleted,
        'R' => Change::Renamed,
        'U' => Change::Conflicted,
        _ => Change::Modified,
    }
}

// ---- git diff --numstat / --raw ----------------------------------------------------------------

/// `--raw` records (":…"), `--numstat` records, or both in one output (`--raw --numstat`: git
/// writes the raw ones first).
pub fn parse_diff(data: &[u8]) -> DiffRecords {
    let mut out = DiffRecords::default();
    let tokens = split_nul(data);
    let mut i = 0;
    while i < tokens.len() {
        let t = tokens[i];
        i += 1;
        if t.is_empty() {
            continue;
        }
        if t[0] == b':' {
            // :<old mode> <new mode> <old oid> <new oid> <status>[<score>] NUL <path> NUL [<path> NUL]
            let Some((f, _)) = split_fields(&t[1..], 5, false) else {
                continue;
            };
            let (Some(old_mode), Some(new_mode)) = (parse_mode(f[0]), parse_mode(f[1])) else {
                continue;
            };
            if !is_hex(f[2]) || !is_hex(f[3]) || f[4].is_empty() {
                continue;
            }
            let status = f[4];
            if !b"ACDMRTUX".contains(&status[0]) {
                continue;
            }
            let mut e = RawEntry {
                old_mode,
                new_mode,
                old_oid: from_utf8(f[2]),
                new_oid: from_utf8(f[3]),
                status: char::from(status[0]),
                ..RawEntry::default()
            };
            if status.len() > 1 {
                e.score =
                    brulion_qt::bytes_to_i32(&status[1..]).map_or(0, |v| v.clamp(0, 100) as u32);
            }
            let two_paths = e.status == 'R' || e.status == 'C';
            // (The C++ checks i + n >= size before taking the paths, i at the header.)
            if (i - 1) + (if two_paths { 2 } else { 1 }) >= tokens.len() {
                break; // truncated
            }
            if two_paths {
                e.old_path = from_utf8(tokens[i]);
                e.path = from_utf8(tokens[i + 1]);
                i += 2;
            } else {
                e.path = from_utf8(tokens[i]);
                i += 1;
            }
            if !e.path.is_empty() {
                out.raw.push(e);
            }
            continue;
        }
        // <added>\t<deleted>\t<path> NUL, or <added>\t<deleted>\t NUL <old> NUL <new> NUL
        let Some(tab1) = t.iter().position(|&b| b == b'\t') else {
            continue;
        };
        let Some(tab2) = t[tab1 + 1..]
            .iter()
            .position(|&b| b == b'\t')
            .map(|p| p + tab1 + 1)
        else {
            continue;
        };
        if tab1 == 0 || tab2 <= tab1 + 1 {
            continue;
        }
        let added = &t[..tab1];
        let deleted = &t[tab1 + 1..tab2];
        let mut e = NumstatEntry::default();
        if added == b"-" && deleted == b"-" {
            e.binary = true;
        } else {
            match (
                brulion_qt::bytes_to_i32(added),
                brulion_qt::bytes_to_i32(deleted),
            ) {
                (Some(a), Some(d)) if a >= 0 && d >= 0 => {
                    e.additions = a as u32;
                    e.deletions = d as u32;
                }
                _ => continue,
            }
        }
        let path = &t[tab2 + 1..];
        if path.is_empty() {
            if i + 1 >= tokens.len() {
                break; // truncated
            }
            e.old_path = from_utf8(tokens[i]);
            e.path = from_utf8(tokens[i + 1]);
            i += 2;
        } else {
            e.path = from_utf8(path);
        }
        if !e.path.is_empty() {
            out.numstat.push(e);
        }
    }
    out
}

/// `git diff --numstat -z`: lines added / deleted per file, "-" for binary.
pub fn parse_numstat(data: &[u8]) -> Vec<NumstatEntry> {
    parse_diff(data).numstat
}

// ---- git worktree list -------------------------------------------------------------------------

/// `git worktree list --porcelain`, with -z (NUL after every line) or without (newlines).
pub fn parse_worktrees(data: &[u8]) -> Vec<Worktree> {
    let separator = if data.contains(&0) { 0 } else { b'\n' };
    let mut out = Vec::new();
    let mut open = false;
    let mut w = Worktree::default();
    let mut close = |open: &mut bool, w: &mut Worktree| {
        let done = std::mem::take(w);
        if *open && !done.path.is_empty() {
            out.push(done);
        }
        *open = false;
    };
    let mut start = 0;
    while start < data.len() {
        let end = data[start..]
            .iter()
            .position(|&b| b == separator)
            .map_or(data.len(), |p| start + p);
        let mut line = &data[start..end];
        start = end + 1;
        if separator == b'\n'
            && let Some(chopped) = line.strip_suffix(b"\r")
        {
            line = chopped;
        }
        if line.is_empty() {
            close(&mut open, &mut w); // the end of a record
            continue;
        }
        let (key, value): (&[u8], &[u8]) = match line.iter().position(|&b| b == b' ') {
            Some(space) => (&line[..space], &line[space + 1..]),
            None => (line, &[]),
        };
        if key == b"worktree" {
            close(&mut open, &mut w);
            open = true;
            w.path = from_utf8(value);
        } else if !open {
            continue;
        } else if key == b"HEAD" {
            w.head = from_utf8(value);
        } else if key == b"branch" {
            let r = from_utf8(value);
            w.branch = r
                .strip_prefix("refs/heads/")
                .map_or(r.clone(), str::to_owned);
        } else if key == b"bare" {
            w.bare = true;
        } else if key == b"detached" {
            w.detached = true;
        } else if key == b"locked" {
            w.locked = true;
            w.lock_reason = from_utf8(value);
        } else if key == b"prunable" {
            w.prunable = true;
            w.prunable_reason = from_utf8(value);
        }
    }
    close(&mut open, &mut w);
    out
}

// ---- git branch --------------------------------------------------------------------------------

const BRANCH_FIELDS: usize = 7;

/// The --format [`parse_branches`] reads (fields NUL-separated, the record ended by a NUL too,
/// which git follows with a newline).
pub fn branch_format() -> &'static str {
    "%(refname)%00%(objectname)%00%(upstream:short)%00%(upstream:track,nobracket)%00%(HEAD)%00\
     %(worktreepath)%00%(symref)%00"
}

/// `git branch [-a] --format=<branch_format()>`: local and remote-tracking branches, in git's
/// order; symbolic refs (origin/HEAD) left out.
pub fn parse_branches(data: &[u8]) -> Vec<Branch> {
    let mut out = Vec::new();
    let tokens = split_nul(data);
    for record in tokens.as_chunks::<BRANCH_FIELDS>().0 {
        let mut r = record[0];
        while let Some((&first, rest)) = r.split_first()
            && (first == b'\n' || first == b'\r')
        {
            r = rest;
        }
        let ref_name = from_utf8(r);
        let mut b = Branch::default();
        if let Some(name) = ref_name.strip_prefix("refs/heads/") {
            b.name = name.to_owned();
        } else if let Some(name) = ref_name.strip_prefix("refs/remotes/") {
            b.name = name.to_owned();
            b.remote = true;
        } else {
            continue;
        }
        if b.name.is_empty() || !record[6].is_empty() {
            continue; // a symbolic ref (origin/HEAD)
        }
        b.ref_name = ref_name;
        b.oid = from_utf8(record[1]);
        b.upstream = from_utf8(record[2]);
        let track = from_utf8(record[3]);
        let track = track.trim();
        if track == "gone" {
            b.upstream_gone = true;
        } else {
            for part in track.split(',').filter(|p| !p.is_empty()) {
                let p = part.trim();
                if let Some(n) = p.strip_prefix("ahead ").and_then(brulion_qt::string_to_i32)
                    && n >= 0
                {
                    b.ahead = n as u32;
                } else if let Some(n) = p
                    .strip_prefix("behind ")
                    .and_then(brulion_qt::string_to_i32)
                    && n >= 0
                {
                    b.behind = n as u32;
                }
            }
        }
        b.current = record[4] == b"*";
        b.worktree_path = from_utf8(record[5]);
        out.push(b);
    }
    out
}

/// The branches a picker lists, as git branches() gave them: the local ones, then the
/// remote-tracking ones no local branch tracks (that local one stands for it). The default is
/// `origin_head` ("origin/main": origin's HEAD — its local branch "main", and itself), else
/// main, master or trunk among the local ones. One rule for this device's projects and for a
/// computer's projects a device lists (acp serve's GET projects/<id>/branches).
pub fn picker_branches(branches: &[Branch], origin_head: &str) -> Vec<PickedBranch> {
    // (QString::section('/', 1): everything after the first '/'.)
    let mut local_default = origin_head
        .split_once('/')
        .map_or("", |(_, rest)| rest)
        .to_owned();
    if local_default.is_empty()
        && let Some(name) = ["main", "master", "trunk"]
            .into_iter()
            .find(|name| branches.iter().any(|b| !b.remote && b.name == *name))
    {
        local_default = name.to_owned();
    }
    let tracked: HashSet<&str> = branches
        .iter()
        .filter(|b| !b.remote && !b.upstream.is_empty())
        .map(|b| b.upstream.as_str())
        .collect();
    let mut local = Vec::new();
    let mut remote = Vec::new();
    for b in branches {
        if b.remote && tracked.contains(b.name.as_str()) {
            continue;
        }
        let is_default = if b.remote {
            b.name == origin_head
        } else {
            b.name == local_default
        };
        let picked = PickedBranch {
            branch: b.clone(),
            is_default,
        };
        if b.remote {
            remote.push(picked);
        } else {
            local.push(picked);
        }
    }
    local.extend(remote);
    local
}

// ---- gh ----------------------------------------------------------------------------------------

/// The last pull request URL (http(s)://…/pull/<n>) in `gh pr create`'s output or error; ""
/// none.
pub fn parse_pull_request_url(output: &str) -> String {
    // (PCRE2's \s without Unicode properties: ASCII white space only.)
    static URL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"https?://[^\t\n\x0B\x0C\r "'<>]+/pull/[0-9]+"#).expect("pattern")
    });
    URL.find_iter(output)
        .last()
        .map_or_else(String::new, |m| m.as_str().to_owned())
}

// ---- Rules -------------------------------------------------------------------------------------

/// A name `git check-ref-format --branch` takes (a little stricter): not empty, no leading '-',
/// no ASCII control characters, space, ~ ^ : ? * [ \, no "..", "@{", "//", no component
/// starting with '.' or ending with ".lock", not ending with '/' or '.', not "@" or "HEAD".
/// Letters of any language are fine.
pub fn is_valid_branch_name(name: &str) -> bool {
    if name.is_empty()
        || brulion_util::strings::utf16_len(name) > 250
        || name.starts_with('-')
        || name == "@"
        || name == "HEAD"
    {
        return false;
    }
    if name.starts_with('/') || name.ends_with('/') || name.ends_with('.') {
        return false;
    }
    if name.contains("..") || name.contains("@{") || name.contains("//") {
        return false;
    }
    if name.chars().any(|c| {
        (c as u32) < 0x20 || matches!(c, '\x7f' | ' ' | '~' | '^' | ':' | '?' | '*' | '[' | '\\')
    }) {
        return false;
    }
    name.split('/')
        .all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock"))
}

/// A checkpoint's id (the last part of refs/brulion/checkpoints/<id>): 1–200 of
/// [A-Za-z0-9_-], '/'-separated parts allowed (no empty part).
pub fn is_valid_checkpoint_id(id: &str) -> bool {
    if id.is_empty()
        || brulion_util::strings::utf16_len(id) > 200
        || id.starts_with('/')
        || id.ends_with('/')
        || id.contains("//")
    {
        return false;
    }
    id.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '/'))
}

/// A path inside the work tree as git writes it: relative, '/'-separated, no drive ("C:"), no
/// empty, ".", ".." or ".git" part (".git" in any case, and as NTFS also reads it: with
/// trailing dots or spaces, or its short name "git~1"), no backslash, no NUL. What restore()
/// deletes passes this.
pub fn is_safe_relative_path(path: &str) -> bool {
    if path.is_empty() || path.starts_with('/') || path.contains('\\') || path.contains('\0') {
        return false;
    }
    // "C:" — a drive on Windows (the second UTF-16 unit).
    if path.encode_utf16().nth(1) == Some(u16::from(b':')) {
        return false;
    }
    path.split('/').all(|part| {
        if part.is_empty() || part == "." || part == ".." {
            return false;
        }
        // NTFS names .git also as ".git." / ".git " (Windows drops trailing dots and spaces)
        // and by its short name GIT~1 — git's own core.protectNTFS rule.
        let name = part.trim_end_matches(['.', ' ']);
        !brulion_qt::eq_ignoring_case(name, ".git") && !brulion_qt::eq_ignoring_case(name, "git~1")
    })
}

/// A revision the client hands git as an argument (a commit's id, a branch, "HEAD~1",
/// "origin/main", a checkpoint's ref): not empty, no leading '-' (never an option), no space,
/// control character or ':' (a revision and a path are joined with ':'), at most 250
/// characters.
pub fn is_safe_revision(revision: &str) -> bool {
    if revision.is_empty()
        || brulion_util::strings::utf16_len(revision) > 250
        || revision.starts_with('-')
    {
        return false;
    }
    !revision
        .chars()
        .any(|c| (c as u32) <= 0x20 || matches!(c, '\x7f' | ':' | '\\'))
}

/// git's own test: a NUL in the first 8000 bytes.
pub fn looks_binary(data: &[u8]) -> bool {
    data[..data.len().min(8000)].contains(&0)
}

/// The first line of a commit message that is not blank, trimmed — a pull request's default
/// title.
pub fn subject_of(message: &str) -> String {
    message
        .split('\n')
        .map(str::trim)
        .find(|t| !t.is_empty())
        .unwrap_or_default()
        .to_owned()
}

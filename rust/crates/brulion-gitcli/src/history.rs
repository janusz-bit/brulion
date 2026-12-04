//! History and remotes: `git log`, `git stash list`, `git remote -v`, a remote's URL, the fork a
//! pull request comes from, `gh pr view --json` (C++ `history.cpp`).

use crate::parse::split_nul;
use crate::{Commit, ForkTarget, PullRequestInfo, Remote, RepoSlug, Stash};
use brulion_qt::{from_latin1, from_utf8};

/// The parts of `data` between `separator`s (empty ones left out).
fn parts_of(data: &[u8], separator: u8) -> impl Iterator<Item = &[u8]> {
    data.split(move |&b| b == separator)
        .filter(|p| !p.is_empty())
}

/// A record's first field without the newline that ended the record before it.
fn first_field(field: &[u8]) -> &[u8] {
    let start = field
        .iter()
        .position(|&b| b != b'\n' && b != b'\r')
        .unwrap_or(field.len());
    &field[start..]
}

fn is_hex_id(field: &[u8]) -> bool {
    (7..=64).contains(&field.len())
        && field
            .iter()
            .all(|&c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

const LOG_FIELDS: usize = 6;
const STASH_FIELDS: usize = 4;

// ---- git log -----------------------------------------------------------------------------------

/// The --format [`parse_log`] reads (`tformat:`, six NUL-terminated fields a commit, the record
/// ended by a newline).
pub fn log_format() -> &'static str {
    "tformat:%H%x00%P%x00%an%x00%ae%x00%at%x00%s%x00"
}

/// `git log --format=<log_format()>`: the commits in git's order.
pub fn parse_log(data: &[u8]) -> Vec<Commit> {
    let tokens = split_nul(data);
    tokens
        .as_chunks::<LOG_FIELDS>()
        .0
        .iter()
        .filter_map(|f| {
            let oid = first_field(f[0]);
            if !is_hex_id(oid) {
                return None;
            }
            Some(Commit {
                oid: from_latin1(oid),
                parents: parts_of(f[1], b' ')
                    .filter(|p| is_hex_id(p))
                    .map(from_latin1)
                    .collect(),
                author_name: from_utf8(f[2]),
                author_email: from_utf8(f[3]),
                author_time: brulion_qt::bytes_to_i64(f[4]).unwrap_or(0),
                subject: from_utf8(f[5]),
            })
        })
        .collect()
}

// ---- git stash list ----------------------------------------------------------------------------

/// The --format [`parse_stashes`] reads (four NUL-terminated fields a stash).
pub fn stash_format() -> &'static str {
    "tformat:%gd%x00%H%x00%ct%x00%gs%x00"
}

/// `git stash list --format=<stash_format()>`.
pub fn parse_stashes(data: &[u8]) -> Vec<Stash> {
    let tokens = split_nul(data);
    let mut out = Vec::new();
    for f in tokens.as_chunks::<STASH_FIELDS>().0 {
        let r = first_field(f[0]);
        let Some(inner) = r
            .strip_prefix(b"stash@{")
            .and_then(|r| r.strip_suffix(b"}"))
        else {
            continue;
        };
        // ("stash@{}", nothing between, is no index.)
        let Some(index) = brulion_qt::bytes_to_i32(inner).filter(|&i| i >= 0) else {
            continue;
        };
        if !is_hex_id(f[1]) {
            continue;
        }
        let message = from_utf8(f[3]);
        // "On main: message" (stash push -m) / "WIP on main: 1a2b3c4 subject".
        let m = message
            .strip_prefix("WIP on ")
            .or_else(|| message.strip_prefix("On "))
            .unwrap_or("");
        let branch = match m.find(": ") {
            Some(colon) if colon > 0 => m[..colon].to_owned(),
            _ => String::new(),
        };
        out.push(Stash {
            index: index as u32,
            oid: from_latin1(f[1]),
            time: brulion_qt::bytes_to_i64(f[2]).unwrap_or(0),
            branch,
            message,
        });
    }
    out
}

// ---- Remotes -----------------------------------------------------------------------------------

/// `git remote -v`: "name<TAB>url (fetch)" and "(push)" lines, one Remote a name, in git's
/// order.
pub fn parse_remotes(data: &[u8]) -> Vec<Remote> {
    let mut out: Vec<Remote> = Vec::new();
    for line in parts_of(data, b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let Some(tab) = line.iter().position(|&b| b == b'\t').filter(|&t| t > 0) else {
            continue;
        };
        let name = from_utf8(&line[..tab]);
        let rest = &line[tab + 1..];
        let (rest, push) = if let Some(r) = rest.strip_suffix(b" (push)") {
            (r, true)
        } else if let Some(r) = rest.strip_suffix(b" (fetch)") {
            (r, false)
        } else {
            continue;
        };
        let url = from_utf8(rest);
        let at = match out.iter().position(|r| r.name == name) {
            Some(at) => at,
            None => {
                out.push(Remote {
                    name,
                    ..Remote::default()
                });
                out.len() - 1
            }
        };
        if push {
            out[at].push_url = url;
        } else {
            out[at].fetch_url = url;
        }
    }
    for r in &mut out {
        if r.push_url.is_empty() {
            r.push_url = r.fetch_url.clone();
        }
        if r.fetch_url.is_empty() {
            r.fetch_url = r.push_url.clone();
        }
    }
    out
}

/// The host, owner and name of `git@github.com:owner/name.git`, `https://github.com/owner/name`,
/// `ssh://git@host:22/owner/name.git` …; invalid for anything else (a local path, one part
/// only).
pub fn parse_remote_url(url: &str) -> RepoSlug {
    let url = url.trim();
    let (host, mut path) = match url.find("://").filter(|&s| s > 0) {
        Some(scheme) => {
            // https://[user[:token]@]host[:port]/owner/name[.git]
            let rest = &url[scheme + 3..];
            let Some(slash) = rest.find('/').filter(|&s| s > 0) else {
                return RepoSlug::default();
            };
            let mut authority = &rest[..slash];
            if let Some(at) = authority.rfind('@') {
                authority = &authority[at + 1..];
            }
            let host = authority.split(':').next().unwrap_or_default();
            (host, &rest[slash + 1..])
        }
        None => {
            // [user@]host:owner/name[.git] — not a Windows drive ("C:\…") or a local path.
            let Some(colon) = url.find(':') else {
                return RepoSlug::default();
            };
            if brulion_util::strings::utf16_len(&url[..colon]) <= 1 || url[..colon].contains('/') {
                return RepoSlug::default();
            }
            let mut authority = &url[..colon];
            if let Some(at) = authority.rfind('@') {
                authority = &authority[at + 1..];
            }
            (authority, &url[colon + 1..])
        }
    };
    path = path.trim_start_matches('/').trim_end_matches('/');
    path = path.strip_suffix(".git").unwrap_or(path);
    let Some(last) = path.rfind('/') else {
        return RepoSlug::default();
    };
    if host.is_empty() || last == 0 || last == path.len() - 1 {
        return RepoSlug::default();
    }
    let slug = RepoSlug {
        host: brulion_util::unicode::to_lower(host),
        owner: path[..last].to_owned(),
        name: path[last + 1..].to_owned(),
    };
    if slug.owner.contains("//") || slug.owner.contains(' ') || slug.name.contains(' ') {
        return RepoSlug::default();
    }
    slug
}

/// The fork case: the branch is pushed to `push_remote` ("" origin), and a remote called
/// "upstream" is another repository on the same host — the pull request goes there, from
/// "<push remote's owner>:<branch>".
pub fn fork_target(remotes: &[Remote], push_remote: &str, branch: &str) -> ForkTarget {
    let push_name = if push_remote.is_empty() {
        "origin"
    } else {
        push_remote
    };
    // (The last remote of each name, as the C++ loop finds it.)
    let push = remotes.iter().rposition(|r| r.name == push_name);
    let upstream = remotes.iter().rposition(|r| r.name == "upstream");
    let (Some(push), Some(upstream)) = (push, upstream) else {
        return ForkTarget::default();
    };
    if push == upstream || branch.is_empty() {
        return ForkTarget::default();
    }
    let mut from = parse_remote_url(&remotes[push].push_url);
    if !from.is_valid() {
        // (A push URL of its own that names no host: the fetch URL's owner.)
        from = parse_remote_url(&remotes[push].fetch_url);
    }
    let to = parse_remote_url(&remotes[upstream].fetch_url);
    if !from.is_valid()
        || !to.is_valid()
        || from.host != to.host
        || brulion_qt::eq_ignoring_case(&from.path(), &to.path())
    {
        return ForkTarget::default();
    }
    ForkTarget {
        repo: if to.host == "github.com" {
            to.path()
        } else {
            format!("{}/{}", to.host, to.path())
        },
        head: format!("{}:{branch}", from.owner),
    }
}

// ---- gh ----------------------------------------------------------------------------------------

/// gh's JSON; invalid (default) when it does not read (no number or no url).
pub fn parse_pull_request_view(json: &[u8]) -> PullRequestInfo {
    let Ok(o) = brulion_qtjson::parse(json) else {
        return PullRequestInfo::default();
    };
    if !o.is_object() {
        return PullRequestInfo::default();
    }
    let state = brulion_util::unicode::to_lower(&o.get("state").to_qstring());
    let mut pr = PullRequestInfo {
        number: o.get("number").to_int(),
        url: o.get("url").to_qstring(),
        title: o.get("title").to_qstring(),
        base_ref_name: o.get("baseRefName").to_qstring(),
        state: if state == "merged" || state == "closed" {
            state
        } else if o.get("isDraft").to_bool() {
            "draft".to_owned()
        } else {
            "open".to_owned()
        },
    };
    if !pr.url.starts_with("https://") && !pr.url.starts_with("http://") {
        pr.url.clear();
    }
    if !pr.is_valid() {
        return PullRequestInfo::default();
    }
    pr
}

/// A name `gh repo create` takes: "name" or "owner/name", each of 1–100 of [A-Za-z0-9._-], not
/// "." or "..".
pub fn is_valid_repository_name(name: &str) -> bool {
    let parts: Vec<&str> = name.split('/').collect();
    if parts.len() > 2 {
        return false;
    }
    let parts_ok = parts.iter().all(|part| {
        !part.is_empty()
            && part.len() <= 100
            && *part != "."
            && *part != ".."
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    });
    parts_ok && !name.starts_with('-')
}

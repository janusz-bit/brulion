//! Cloning for Code mode's "Clone a repository" (docs/CODE.md "Cloning") — what the user typed
//! read as a clone address (T3 Code's rules: "owner/name" is GitHub, a web page of a repository
//! is cut to the repository), ssh ↔ https for a second try, `git clone --progress`'s stages,
//! `gh repo list`'s JSON (the pure half of C++ `clone.cpp`).

use std::sync::LazyLock;

use regex::Regex;

use crate::{CloneProgress, CloneSource, CloneStage, HostedRepository};

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("pattern")
}

/// A folder name that is safe on every platform: not "." or "..", none of \ / : * ? " < > |,
/// no control characters, no trailing dot or space, no Windows device name.
fn is_safe_folder_name(name: &str) -> bool {
    static DEVICE: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"(?i)^(con|prn|aux|nul|com[0-9]|lpt[0-9])( *\.| *$)"));
    if name.is_empty()
        || name == "."
        || name == ".."
        || brulion_util::strings::utf16_len(name) > 255
    {
        return false;
    }
    if name.chars().any(|c| {
        (c as u32) < 0x20
            || matches!(
                c,
                '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\x7f'
            )
    }) {
        return false;
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return false;
    }
    !DEVICE.is_match(name)
}

/// The repository's name from the last segment of its path, ".git" taken off; "" when that is
/// no safe folder name.
fn repository_name(path: &str) -> String {
    let path = path.trim_end_matches(['/', '\\']);
    let last = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let last = brulion_qt::strip_suffix_ignoring_case(last, ".git").unwrap_or(last);
    if is_safe_folder_name(last) {
        last.to_owned()
    } else {
        String::new()
    }
}

/// Where a repository's web page path stops being the repository's: GitHub's and Gitea's
/// /tree/, /blob/, /pull/ …, GitLab's /-/, Bitbucket's /src/.
fn web_page_cut(segments: &[String], github: bool) -> usize {
    const MARKERS: [&str; 17] = [
        "-",
        "tree",
        "blob",
        "raw",
        "src",
        "commit",
        "commits",
        "pull",
        "pulls",
        "issues",
        "merge_requests",
        "pull-requests",
        "branches",
        "tags",
        "releases",
        "actions",
        "wiki",
    ];
    if github {
        return segments.len().min(2);
    }
    (2..segments.len())
        .find(|&i| MARKERS.contains(&segments[i].as_str()))
        .unwrap_or(segments.len())
}

/// A host name as written in an address: letters, digits, dots and dashes (or an [IPv6] one).
fn is_host_name(host: &str) -> bool {
    static HOST: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r"^(?:\[[0-9A-Fa-f:.]+\]|[A-Za-z0-9](?:[A-Za-z0-9.-]*[A-Za-z0-9])?)$")
    });
    HOST.is_match(host)
}

/// The path of an address checked: segments without "." or "..", spaces or control
/// characters.
fn is_safe_repository_path(segments: &[String]) -> bool {
    segments.len() >= 2
        && segments.iter().all(|s| {
            !s.is_empty()
                && s != "."
                && s != ".."
                && !s
                    .chars()
                    .any(|c| (c as u32) <= 0x20 || c == '\x7f' || c == '\\')
        })
}

fn failed(error: String) -> CloneSource {
    CloneSource {
        error,
        ..CloneSource::default()
    }
}

fn no_address(t: &str) -> CloneSource {
    failed(format!("“{t}” is no repository’s address."))
}

/// `QDir::isAbsolutePath()` on Linux and Android: '/' first, or ':' (a Qt resource).
fn is_absolute(path: &str) -> bool {
    path.starts_with('/') || path.starts_with(':')
}

/// A URL's host as QUrl keeps it ("" when QUrl finds it invalid): an IPv4 address in any of
/// `inet_aton`'s forms written as four numbers, percent escapes decoded first, else a name of
/// letters, digits, '-' and '_' lower-cased — labels of 1–63 characters, no '-' at either end, no
/// empty one but a last (a trailing dot stays). (IPv6 and IPvFuture hosts in brackets are kept as
/// written, and names beyond ASCII lower-cased, where QUrl would write them out and run IDNA.)
fn url_host(host: &str) -> String {
    if host.is_empty() {
        return String::new();
    }
    if host.starts_with('[') {
        return if host.ends_with(']') {
            host.to_owned()
        } else {
            String::new()
        };
    }
    if let Some(ip) = brulion_qt::host_address::parse_ip4(host) {
        return ipv4_to_string(ip);
    }
    if host.contains('%') {
        let b = host.as_bytes();
        let escapes_ok = b.iter().enumerate().all(|(i, &c)| {
            c != b'%'
                || (i + 2 < b.len() && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit())
        });
        if !escapes_ok {
            return String::new();
        }
        let decoded = url_path_decoded(host);
        if decoded.is_empty() || decoded.contains('%') || decoded.starts_with('[') {
            return String::new();
        }
        return url_host(&decoded);
    }
    let name = brulion_util::unicode::to_lower(host);
    if !name.is_ascii() {
        return name;
    }
    let body = name.strip_suffix('.').unwrap_or(&name);
    let labels_ok = !body.is_empty()
        && body.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        });
    if !labels_ok {
        return String::new();
    }
    match brulion_qt::host_address::parse_ip4(&name) {
        Some(ip) => ipv4_to_string(ip),
        None => name,
    }
}

fn ipv4_to_string(a: u32) -> String {
    let [b0, b1, b2, b3] = a.to_be_bytes();
    format!("{b0}.{b1}.{b2}.{b3}")
}

/// `QUrl(t).toLocalFile()` of a "file:" address: its path fully decoded, a host as "//host"
/// before it ([`url_host`]: an invalid one left out), the query and fragment cut off.
fn to_local_file(t: &str) -> String {
    let rest = &t["file:".len()..];
    let rest = &rest[..rest.find(['?', '#']).unwrap_or(rest.len())];
    let (host, path) = match rest.strip_prefix("//") {
        Some(after) => {
            let slash = after.find('/').unwrap_or(after.len());
            let mut authority = &after[..slash];
            if let Some(at) = authority.rfind('@') {
                authority = &authority[at + 1..];
            }
            if let Some(colon) = authority.rfind(':')
                && !authority.ends_with(']')
            {
                authority = &authority[..colon];
            }
            (url_host(authority), &after[slash..])
        }
        None => (String::new(), rest),
    };
    let path = url_path_decoded(path);
    if host.is_empty() {
        path
    } else if !path.is_empty() && !path.starts_with('/') {
        format!("//{host}/{path}")
    } else {
        format!("//{host}{path}")
    }
}

/// A URL's path `FullyDecoded`: when every '%' starts an escape of two hex digits, each `%XX`
/// decoded and the bytes read as UTF-8 with every byte that is no part of a character as
/// U+FFFD; else (a '%' Qt cannot decode) the path as it is, nothing decoded.
fn url_path_decoded(path: &str) -> String {
    let b = path.as_bytes();
    let escapes_ok = b.iter().enumerate().all(|(i, &c)| {
        c != b'%'
            || (i + 2 < b.len() && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit())
    });
    if !escapes_ok {
        return path.to_owned();
    }
    let mut bytes = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = |c: u8| char::from(c).to_digit(16).unwrap_or(0) as u8;
            bytes.push(hex(b[i + 1]) << 4 | hex(b[i + 2]));
            i += 3;
        } else {
            bytes.push(b[i]);
            i += 1;
        }
    }
    let mut out = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        out.push_str(chunk.valid());
        out.extend(std::iter::repeat_n('\u{fffd}', chunk.invalid().len()));
    }
    out
}

/// `^(?:([^@/\s]+)@)?([^:/\s\[\]]+|\[[^\]/\s]+\]):(?!/|:)(.+)$` (scp-like `[user@]host:path`,
/// never "host::…": a transport helper, `ext::sh -c …`) matched by hand for its lookahead —
/// the user group taken first, as the pattern does, then none; the host and the path. (The
/// text has no control characters here, so `\s` is a space and `.` anything.)
fn scp_like(t: &str) -> Option<(&str, &str)> {
    let from = |rest: &'_ str| -> Option<(usize, usize)> {
        let host_len = if rest.starts_with('[') {
            let close = rest.find(']')?;
            let inner = &rest[1..close];
            if inner.is_empty() || inner.contains(['/', ' ']) {
                return None;
            }
            close + 1
        } else {
            let end = rest.find([':', '/', ' ', '[', ']']).unwrap_or(rest.len());
            if end == 0 {
                return None;
            }
            end
        };
        let path = rest[host_len..].strip_prefix(':')?;
        if path.is_empty() || path.starts_with('/') || path.starts_with(':') {
            return None;
        }
        Some((host_len, host_len + 1))
    };
    if let Some(at) = t.find('@') {
        let user = &t[..at];
        let rest = &t[at + 1..];
        if !user.is_empty()
            && !user.contains(['/', ' '])
            && let Some((host_end, path_start)) = from(rest)
        {
            return Some((&rest[..host_end], &rest[path_start..]));
        }
    }
    let (host_end, path_start) = from(t)?;
    Some((&t[..host_end], &t[path_start..]))
}

/// Reads `text` as T3 Code's "Clone a repository" does: "owner/name" (GitHub),
/// "github.com/owner/name", an https or ssh address ("https://host/owner/name[.git]",
/// "ssh://git@host[:port]/owner/name.git", "git@host:owner/name.git"), a repository's web page
/// ("…/owner/name/tree/main/src", "…/pull/12", "…/blob/…", GitLab's "…/-/…") — cut to the
/// repository — or a repository on this computer (an absolute path, a file: URL). Never
/// anything git would read as an option, another transport (`ext::`, `fd::`) or a relative
/// path.
pub fn parse_clone_source(text: &str) -> CloneSource {
    static SHORTHAND: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r"^([A-Za-z0-9](?:[A-Za-z0-9-]{0,38}))/([A-Za-z0-9._-]+?)(?:\.git)?$")
    });
    static OWNER_ONLY: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[A-Za-z0-9][A-Za-z0-9-]*/*$"));
    static HOST_FIRST: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"^[A-Za-z0-9.-]+\.[A-Za-z]{2,}/"));

    let t = text.trim();
    if t.is_empty() {
        return CloneSource::default();
    }
    if t.starts_with('-') {
        return no_address(t);
    }
    if t.chars().any(|c| (c as u32) < 0x20 || c == '\x7f') {
        return failed("The address has a control character.".to_owned());
    }

    // A repository on this computer: an absolute path or a file: URL.
    let file_url = brulion_qt::starts_with_ignoring_case(t, "file:");
    if file_url || is_absolute(t) {
        let path = if file_url {
            to_local_file(t)
        } else {
            t.to_owned()
        };
        if path.is_empty() || !is_absolute(&path) {
            return failed(format!("“{t}” is no folder of this computer."));
        }
        let url = brulion_qt::clean_path(&path);
        let name = repository_name(&url);
        return CloneSource {
            name: if name.is_empty() {
                "repository".to_owned()
            } else {
                name
            },
            url,
            local: true,
            ..CloneSource::default()
        };
    }

    // "owner/name": GitHub (T3 Code's shorthand; GitHub's own rules for both names).
    if let Some(m) = SHORTHAND.captures(t) {
        let name = &m[2];
        if name == "." || name == ".." {
            return no_address(t);
        }
        let path = format!("{}/{name}", &m[1]);
        return CloneSource {
            url: format!("https://github.com/{path}.git"),
            host: "github.com".to_owned(),
            path,
            name: if is_safe_folder_name(name) {
                name.to_owned()
            } else {
                "repository".to_owned()
            },
            shorthand: true,
            ..CloneSource::default()
        };
    }
    if OWNER_ONLY.is_match(t) {
        return failed("Type the whole owner/repository name.".to_owned());
    }

    let (scheme, rest) = match t.find("://").filter(|&at| at > 0) {
        Some(at) => (brulion_util::unicode::to_lower(&t[..at]), &t[at + 3..]),
        // "github.com/owner/name": a web address without its scheme.
        None if HOST_FIRST.is_match(t) => ("https".to_owned(), t),
        None => (String::new(), t),
    };

    if scheme.is_empty() {
        let refused = || {
            failed(format!(
                "“{t}” is no repository’s address: type owner/name, an https or ssh address, or \
                 a repository’s page."
            ))
        };
        let Some((host, path)) = scp_like(t) else {
            return refused();
        };
        if !is_host_name(host) || brulion_util::strings::utf16_len(host) < 2 {
            return refused();
        }
        let path = path.trim_end_matches('/');
        let mut segments: Vec<String> = path
            .split('/')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        if let Some(last) = segments.last_mut()
            && let Some(cut) = brulion_qt::strip_suffix_ignoring_case(last, ".git")
        {
            *last = cut.to_owned();
        }
        if !is_safe_repository_path(&segments) {
            return no_address(t);
        }
        let path = segments.join("/");
        let name = repository_name(&path);
        return CloneSource {
            url: t.to_owned(),
            host: brulion_util::unicode::to_lower(host),
            name: if name.is_empty() {
                "repository".to_owned()
            } else {
                name
            },
            path,
            ..CloneSource::default()
        };
    }

    if !matches!(scheme.as_str(), "https" | "http" | "ssh" | "git") {
        return failed(format!(
            "Brulion clones over https and ssh, not “{scheme}”."
        ));
    }

    // [user[:password]@]host[:port]/path[?query][#fragment]
    let Some(slash) = rest.find('/').filter(|&s| s > 0) else {
        return failed(format!("“{t}” names no repository."));
    };
    let mut authority = &rest[..slash];
    let mut path = &rest[slash + 1..];
    let mut user_info = "";
    if let Some(at) = authority.rfind('@') {
        user_info = &authority[..at];
        authority = &authority[at + 1..];
    }
    let mut host = authority;
    let mut port = "";
    if let Some(colon) = authority.rfind(':')
        && colon > 0
        && !authority.ends_with(']')
    {
        host = &authority[..colon];
        port = &authority[colon + 1..];
        if port.is_empty() || port.len() > 5 || !port.bytes().all(|b| b.is_ascii_digit()) {
            return no_address(t);
        }
    }
    if !is_host_name(host) {
        return no_address(t);
    }
    let host = brulion_util::unicode::to_lower(host);
    let web = scheme == "https" || scheme == "http";
    // A page's query and fragment are not the repository's (an ssh path keeps a literal '#').
    if web && let Some(end) = path.find(['?', '#']) {
        path = &path[..end];
    }
    let mut segments: Vec<String> = path
        .split('/')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let github = host == "github.com" || host == "www.github.com";
    if web {
        segments.truncate(web_page_cut(&segments, github));
    }
    let mut dot_git = false;
    if let Some(last) = segments.last_mut()
        && let Some(cut) = brulion_qt::strip_suffix_ignoring_case(last, ".git")
    {
        *last = cut.to_owned();
        dot_git = true;
    }
    if web {
        for segment in &mut segments {
            *segment = brulion_qt::percent_decoded(segment);
        }
    }
    if !is_safe_repository_path(&segments) {
        return failed(format!(
            "“{t}” names no repository: an address of one is host/owner/name."
        ));
    }

    let host = if github {
        "github.com".to_owned()
    } else {
        host
    };
    let path = segments.join("/");
    let name = repository_name(&path);
    let url = if web {
        // The repository's own address: the page cut off, ".git" on GitHub, a login kept (the
        // user pasted it) — never the query.
        let encoded: Vec<String> = segments
            .iter()
            .map(|s| brulion_qt::percent_encoded(s))
            .collect();
        format!(
            "{scheme}://{}{host}{}/{}{}",
            if user_info.is_empty() {
                String::new()
            } else {
                format!("{user_info}@")
            },
            if port.is_empty() {
                String::new()
            } else {
                format!(":{port}")
            },
            encoded.join("/"),
            if github || dot_git { ".git" } else { "" }
        )
    } else {
        t.to_owned()
    };
    CloneSource {
        url,
        host,
        path,
        name: if name.is_empty() {
            "repository".to_owned()
        } else {
            name
        },
        ..CloneSource::default()
    }
}

/// `url` over the other protocol (`ssh` true: "git@host:path.git", false:
/// "https://host/path.git") — the computer may have only ssh keys, or only a credential helper;
/// "" when it cannot be rewritten (a custom port, a local path, anything else).
pub fn clone_url_for_protocol(url: &str, ssh: bool) -> String {
    static PORT: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)^[a-z]+://[^/]*:[0-9]+/"));
    let s = parse_clone_source(url);
    if !s.is_valid() || s.local {
        return String::new();
    }
    let t = &s.url; // ("owner/name": its https address)
    let is_ssh = !t.contains("://") || brulion_qt::starts_with_ignoring_case(t, "ssh://");
    let is_web = brulion_qt::starts_with_ignoring_case(t, "https://")
        || brulion_qt::starts_with_ignoring_case(t, "http://");
    if !is_ssh && !is_web {
        return String::new();
    }
    if ssh == is_ssh {
        return t.clone();
    }
    // A custom port belongs to one protocol only.
    if PORT.is_match(t) {
        return String::new();
    }
    // (The path is the same on both protocols on GitHub, GitLab, Codeberg, Bitbucket's
    // bitbucket.org.)
    if ssh {
        return format!("git@{}:{}.git", s.host, s.path);
    }
    let encoded: Vec<String> = s.path.split('/').map(brulion_qt::percent_encoded).collect();
    format!("https://{}/{}.git", s.host, encoded.join("/"))
}

/// An http(s) address without what can carry a login (the user and password or token before
/// '@', the query); any other address as it is.
pub fn without_url_credentials(url: &str) -> String {
    static WEB: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)^(https?://)[^/?#]*@"));
    let t = url.trim();
    if !brulion_qt::starts_with_ignoring_case(t, "http://")
        && !brulion_qt::starts_with_ignoring_case(t, "https://")
    {
        return t.to_owned();
    }
    let mut t = WEB.replace(t, "${1}").into_owned();
    if let Some(query) = t.find('?') {
        let end = t[query..].find('#').map_or(t.len(), |f| query + f);
        t.replace_range(query..end, "");
    }
    t
}

/// The progress the last progress line of `err` (git's standard error so far: lines end with
/// '\r' while they are rewritten, '\n' when done) says; Connecting when none.
pub fn parse_clone_progress(err: &str) -> CloneProgress {
    // (PCRE2's \s without Unicode properties: ASCII white space, newlines too.)
    static LINE: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?:remote: )?(Enumerating objects|Counting objects|Compressing objects|Receiving objects|Resolving deltas|Updating files|Checking out files):[\t\n\x0B\x0C\r ]*(?:([0-9]{1,3})%)?[^\r\n]*",
        )
    });
    let mut p = CloneProgress::default();
    let Some(last) = LINE.captures_iter(err).last() else {
        return p;
    };
    p.stage = match &last[1] {
        "Receiving objects" => CloneStage::Receiving,
        "Resolving deltas" => CloneStage::Resolving,
        "Updating files" | "Checking out files" => CloneStage::Checkout,
        _ => CloneStage::Counting,
    };
    if let Some(percent) = last.get(2) {
        p.percent = percent.as_str().parse::<u32>().ok().map(|v| v.min(100));
    }
    // "45% (450/1000), 12.40 MiB | 3.10 MiB/s" → "12.40 MiB | 3.10 MiB/s"; ", done." → "".
    let whole = &last[0];
    if let Some(comma) = whole.find("), ") {
        let mut detail = whole[comma + 3..].trim();
        detail = detail.strip_suffix(", done.").unwrap_or(detail);
        if detail != "done." && detail != "done" {
            p.detail = brulion_qt::left(detail, 80).to_owned();
        }
    }
    p
}

/// "connecting", "counting", "receiving", "resolving", "checkout".
pub fn clone_stage_name(stage: CloneStage) -> &'static str {
    match stage {
        CloneStage::Connecting => "connecting",
        CloneStage::Counting => "counting",
        CloneStage::Receiving => "receiving",
        CloneStage::Resolving => "resolving",
        CloneStage::Checkout => "checkout",
    }
}

/// The failure (git's standard error) is one of signing in: ssh's "Permission denied
/// (publickey)", "Host key verification failed", https's "Authentication failed", "could not
/// read Username" (no credential and no prompt), "terminal prompts disabled".
pub fn is_authentication_failure(error: &str) -> bool {
    const SIGNS: [&str; 9] = [
        "permission denied (publickey",
        "host key verification failed",
        "authentication failed",
        "could not read username",
        "could not read password",
        "terminal prompts disabled",
        "invalid username or password",
        "returned error: 401",
        "returned error: 403",
    ];
    let e = brulion_util::unicode::to_lower(error);
    SIGNS.iter().any(|sign| e.contains(sign))
}

/// The fields asked of `gh repo list --json`.
pub fn repository_list_fields() -> &'static str {
    "nameWithOwner,description,url,sshUrl,isPrivate,isFork,isArchived,updatedAt"
}

/// gh's JSON array; entries without a valid nameWithOwner are left out, the rest in gh's order.
pub fn parse_repository_list(json: &[u8]) -> Vec<HostedRepository> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[A-Za-z0-9-]+/[A-Za-z0-9._-]+$"));
    let Ok(doc) = brulion_qtjson::parse(json) else {
        return Vec::new();
    };
    let Some(array) = doc.as_array() else {
        return Vec::new();
    };
    array
        .iter()
        .filter_map(|o| {
            let name_with_owner = o.get("nameWithOwner").to_qstring();
            // (PCRE2's `$` also matches before a final newline.)
            let checked = name_with_owner
                .strip_suffix('\n')
                .unwrap_or(&name_with_owner);
            if !NAME.is_match(checked) {
                return None;
            }
            Some(HostedRepository {
                name_with_owner,
                description: brulion_qt::left(
                    &brulion_qt::simplified(&o.get("description").to_qstring()),
                    300,
                )
                .to_owned(),
                url: o.get("url").to_qstring(),
                ssh_url: o.get("sshUrl").to_qstring(),
                is_private: o.get("isPrivate").to_bool(),
                is_fork: o.get("isFork").to_bool(),
                is_archived: o.get("isArchived").to_bool(),
                updated_at: o.get("updatedAt").to_qstring(),
            })
        })
        .collect()
}

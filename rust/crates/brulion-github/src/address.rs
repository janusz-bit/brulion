//! Repository addresses as people paste them, and the addresses Brulion builds itself
//! (`address.h`).

use brulion_qt::{percent_decoded, percent_encoded};
use brulion_qurl::{ParsingMode, Url};
use brulion_util::unicode::{is_space, nfc, to_lower};

/// github.com, its API and the host of its raw files: the only hosts the module ever contacts.
pub const WEB_HOST: &str = "github.com";
pub const API_HOST: &str = "api.github.com";
pub const RAW_HOST: &str = "raw.githubusercontent.com";

/// A repository as typed: "owner/name", "https://github.com/owner/name(.git)", "github.com/owner/
/// name/tree/<branch>/<folder>", "…/blob/<branch>/<folder>/<file>", "git@github.com:owner/name.git",
/// "ssh://git@github.com/owner/name", "https://raw.githubusercontent.com/owner/name/<branch>/<file>".
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RepoAddress {
    pub owner: String,
    pub name: String,
    /// The decoded segments after "tree/" or "blob/" (raw addresses: after the name) — a branch
    /// and a folder that only the repository can tell apart: a branch name may contain "/"
    /// ([`split_ref_path`]). Empty when the address names none.
    pub ref_path: Vec<String>,
    /// The address names a file (blob/, raw): the last segment of `ref_path` is the file, its
    /// folder is the notebook's.
    pub file: bool,
}

/// First path segments of github.com that are pages of the site, not accounts.
const RESERVED_OWNERS: [&str; 26] = [
    "about",
    "apps",
    "codespaces",
    "collections",
    "customer-stories",
    "enterprise",
    "explore",
    "features",
    "issues",
    "login",
    "marketplace",
    "new",
    "notifications",
    "orgs",
    "organizations",
    "pricing",
    "pulls",
    "readme",
    "search",
    "security",
    "settings",
    "site",
    "sponsors",
    "team",
    "topics",
    "trending",
];

fn is_ascii_control(c: char) -> bool {
    (c as u32) < 0x20 || c as u32 == 0x7f
}

/// An ASCII letter or digit, "-" or "_": what account and repository names are made of.
fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_'
}

fn github_url(encoded_path: &str, encoded_query: &str) -> Url {
    let mut text = format!("https://{WEB_HOST}/{encoded_path}");
    if !encoded_query.is_empty() {
        text.push('?');
        text.push_str(encoded_query);
    }
    Url::parse(&text, ParsingMode::Strict)
}

/// `^[A-Za-z0-9._-]+@([A-Za-z0-9.-]+):(?!//)(.*)$` (no lookahead in `regex`): the host and the
/// path of an scp-like remote ("git@github.com:owner/name.git").
fn scp_remote(text: &str) -> Option<(&str, &str)> {
    let at = text.find('@')?;
    let user = &text[..at];
    if user.is_empty()
        || !user
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return None;
    }
    let rest = &text[at + 1..];
    let host_len = rest
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        .count();
    if host_len == 0 || rest.as_bytes().get(host_len) != Some(&b':') {
        return None;
    }
    let path = &rest[host_len + 1..];
    // `.` matches no line feed; `$` also stands before a final one.
    let body = path.strip_suffix('\n').unwrap_or(path);
    if path.starts_with("//") || body.contains('\n') {
        return None;
    }
    Some((&rest[..host_len], body))
}

/// The repository named by `input` (white space around it and a query or fragment ignored, a
/// final ".git" dropped, segments percent-decoded); `None` when it names no GitHub repository —
/// another host, a user's page, an owner or a name GitHub would not accept.
pub fn parse_repo_address(input: &str) -> Option<RepoAddress> {
    let text = input.trim();
    if text.is_empty() {
        return None;
    }
    let host: String;
    let path: String;
    let scp = scp_remote(text).filter(|_| !text.contains("://"));
    if let Some((scp_host, scp_path)) = scp {
        host = to_lower(scp_host);
        path = scp_path.to_owned();
    } else if text.contains("://") {
        let url = Url::parse(text, ParsingMode::Tolerant);
        if !url.is_valid() {
            return None;
        }
        let scheme = to_lower(url.scheme());
        if !["https", "http", "ssh", "git"].contains(&scheme.as_str()) {
            return None;
        }
        host = to_lower(&url.host());
        path = url.path_fully_encoded();
    } else {
        let slash = text.find('/');
        let first = to_lower(slash.map_or(text, |s| &text[..s]));
        let mut typed;
        if first == WEB_HOST || first == "www.github.com" || first == RAW_HOST {
            host = first;
            typed = slash.map_or("", |s| &text[s + 1..]).to_owned();
        } else {
            host = WEB_HOST.to_owned();
            typed = text.to_owned();
        }
        // Typed, not a URL: the query and fragment of a pasted address go.
        if let Some(cut) = typed.find(['?', '#']) {
            typed.truncate(cut);
        }
        path = typed;
    }
    let host = if host == "www.github.com" {
        WEB_HOST.to_owned()
    } else {
        host
    };
    let raw = host == RAW_HOST;
    if host != WEB_HOST && !raw {
        return None;
    }

    let segments: Vec<String> = path
        .split('/')
        .filter(|s| !s.is_empty())
        .map(percent_decoded)
        .collect();
    if segments.len() < 2 {
        return None;
    }
    let mut address = RepoAddress {
        owner: segments[0].clone(),
        name: segments[1].clone(),
        ..RepoAddress::default()
    };
    if address.name.len() >= 4
        && address
            .name
            .get(address.name.len() - 4..)
            .is_some_and(|tail| tail.eq_ignore_ascii_case(".git"))
    {
        address.name.truncate(address.name.len() - 4);
    }
    if !is_valid_owner(&address.owner)
        || !is_valid_repo_name(&address.name)
        || RESERVED_OWNERS.contains(&to_lower(&address.owner).as_str())
    {
        return None;
    }
    if raw {
        address.ref_path = segments[2..].to_vec();
        address.file = !address.ref_path.is_empty();
    } else if segments.len() >= 3 && (segments[2] == "tree" || segments[2] == "blob") {
        address.ref_path = segments[3..].to_vec();
        address.file = segments[2] == "blob" && !address.ref_path.is_empty();
    }
    Some(address)
}

/// An account or organisation name GitHub accepts: 1–39 letters, digits, "-" or "_", not
/// starting with "-".
pub fn is_valid_owner(owner: &str) -> bool {
    if owner.is_empty() || owner.len() > 39 || owner.starts_with('-') {
        return false;
    }
    owner.chars().all(is_name_char)
}

/// A repository name GitHub accepts: 1–100 ASCII letters, digits, ".", "-" or "_", neither "."
/// nor "..".
pub fn is_valid_repo_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 100 || name == "." || name == ".." {
        return false;
    }
    name.chars().all(|c| is_name_char(c) || c == '.')
}

/// A branch name Git accepts (git check-ref-format, branch rules): no "..", "@{", control
/// characters, space ~ ^ : ? * [ \, no segment starting with "." or ending with ".lock", not
/// ending with "/" or ".", not "@".
pub fn is_valid_branch_name(branch: &str) -> bool {
    if branch.is_empty()
        || branch == "@"
        || branch.starts_with('/')
        || branch.starts_with('-')
        || branch.ends_with('/')
        || branch.ends_with('.')
        || branch.contains("..")
        || branch.contains("@{")
        || branch.contains("//")
    {
        return false;
    }
    let forbidden = |c: char| is_ascii_control(c) || " ~^:?*[\\".contains(c);
    !branch.chars().any(forbidden)
        && !branch
            .split('/')
            .any(|segment| segment.starts_with('.') || segment.ends_with(".lock"))
}

/// A folder of the repository as Brulion keeps it: segments joined by "/", empty ones (leading,
/// trailing, doubled slashes) dropped, NFC; "" is the repository's root. `None` for "." or ".."
/// segments, backslashes and control characters.
pub fn normalize_folder(folder: &str) -> Option<String> {
    // Trimmed as a whole and segment by segment ("/ A" is "A"), so a normalised folder is
    // normalised again to itself.
    let composed = nfc(folder.trim());
    let mut segments: Vec<&str> = Vec::new();
    for segment in composed.split('/').filter(|s| !s.is_empty()) {
        if segment.contains('\\') || segment.chars().any(is_ascii_control) {
            return None;
        }
        let name = segment.trim_matches(is_space);
        if name == "." || name == ".." {
            return None;
        }
        if !name.is_empty() {
            segments.push(name);
        }
    }
    Some(segments.join("/"))
}

/// The branch and the folder of an address's `ref_path`: the longest of `branches` that the
/// segments start with (whole segments), else the first segment. A file's address leaves its name
/// out of the folder. Returns (branch, folder) ("" for none).
pub fn split_ref_path(ref_path: &[String], branches: &[String], file: bool) -> (String, String) {
    if ref_path.is_empty() {
        return (String::new(), String::new());
    }
    let mut best = 0;
    for branch in branches {
        let parts: Vec<&str> = branch.split('/').collect();
        if parts.len() > ref_path.len() || parts.len() <= best {
            continue;
        }
        if parts.iter().zip(ref_path).all(|(part, seg)| part == seg) {
            best = parts.len();
        }
    }
    if best == 0 {
        best = 1;
    }
    let mut rest: Vec<&String> = ref_path.iter().skip(best).collect();
    if file && !rest.is_empty() {
        rest.pop();
    }
    let take = best.min(ref_path.len());
    (
        ref_path[..take].join("/"),
        rest.iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("/"),
    )
}

/// "owner/name".
pub fn full_name(owner: &str, name: &str) -> String {
    format!("{owner}/{name}")
}

/// A path of the repository with every segment percent-encoded ("/" kept): for URLs.
pub fn encode_path(path: &str) -> String {
    path.split('/')
        .map(percent_encoded)
        .collect::<Vec<_>>()
        .join("/")
}

/// <https://github.com/owner/name>, with "/tree/<branch>[/<folder>]" when a branch is given.
pub fn web_url(owner: &str, name: &str, branch: &str, folder: &str) -> Url {
    let mut path = format!("{}/{}", encode_path(owner), encode_path(name));
    if !branch.is_empty() {
        path.push_str("/tree/");
        path.push_str(&encode_path(branch));
        if !folder.is_empty() {
            path.push('/');
            path.push_str(&encode_path(folder));
        }
    }
    github_url(&path, "")
}

/// <https://github.com/owner/name/commit/><sha>.
pub fn commit_url(owner: &str, name: &str, sha: &str) -> Url {
    github_url(
        &format!(
            "{}/{}/commit/{}",
            encode_path(owner),
            encode_path(name),
            encode_path(sha)
        ),
        "",
    )
}

/// <https://github.com/owner/name/blob/><branch>/<path> — a file of the branch.
pub fn file_url(owner: &str, name: &str, branch: &str, path: &str) -> Url {
    github_url(
        &format!(
            "{}/{}/blob/{}/{}",
            encode_path(owner),
            encode_path(name),
            encode_path(branch),
            encode_path(path)
        ),
        "",
    )
}

/// <https://github.com/settings/tokens/new> with Brulion's description and the scope `repo`
/// (`public_repo` with `public_only`): the page that makes a classic token for Brulion.
pub fn new_token_url(public_only: bool) -> Url {
    github_url(
        "settings/tokens/new",
        &format!(
            "description=Brulion&scopes={}",
            if public_only { "public_repo" } else { "repo" }
        ),
    )
}

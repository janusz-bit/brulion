//! Repositories on other Git servers (Forgejo, Gitea, GitLab — a server of one's own too): their
//! addresses as people paste them, the server's kind told by its API, and the [`RepoHost`] of a
//! kind (`hostaddress.h`).

use std::rc::Rc;

use brulion_host::{Header, Http, HttpRequest};
use brulion_qt::{ends_with_ignoring_case, percent_decoded};
use brulion_qurl::{ParsingMode, Url};
use brulion_sync::Post;

use crate::address::{commit_url, encode_path, new_token_url, parse_repo_address, web_url};
use crate::client::{GitHubClient, RepoHost, RepoId, json_of};
use crate::forgejo::ForgejoClient;
use crate::gitlab::GitLabClient;
use crate::transport::send_once;

/// The REST API a server speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostKind {
    GitHub,
    Forgejo,
    GitLab,
}

/// A repository on a server: "https://codeberg.org/jan/notatki[.git][/src/branch/<branch>/<folder>]"
/// (Forgejo, Gitea), "https://gitlab.com/<group>[/<subgroup>…]/<name>[/-/tree|blob/<branch>/…]"
/// (GitLab), "git@host:owner/name.git", "ssh://git@host/owner/name", "host/owner/name"; GitHub's
/// addresses as [`parse_repo_address`] reads them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostedRepo {
    /// The server's root ("https://codeberg.org"; an SSH remote's host over https).
    pub server: Url,
    /// Known from the address (github.com, codeberg.org, gitlab.com, GitLab's "/-/", Forgejo's
    /// "/src/"), else `None`: [`detect_host`] asks the server.
    pub kind: Option<HostKind>,
    /// The owner may hold "/" (GitLab's subgroups; a server under a path: its segments).
    pub repo: RepoId,
    /// As `RepoAddress::ref_path`: a branch and a folder the repository tells apart.
    pub ref_path: Vec<String>,
    pub file: bool,
}

/// The server's scheme, host and port as a URL starts ("https://codeberg.org:3000").
pub(crate) fn origin_of(url: &Url) -> String {
    let host = url.host();
    let host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host
    };
    let port = if url.port() >= 0 {
        format!(":{}", url.port())
    } else {
        String::new()
    };
    format!("{}://{host}{port}", url.scheme())
}

/// `text` as an http(s) URL: an SSH remote's host over https, a bare "host/…" over https.
fn web_address(text: &str) -> Url {
    if let Some(rest) = text.strip_prefix("git@") {
        let Some(colon) = rest.find(':') else {
            return Url::new("");
        };
        return Url::parse(
            &format!("https://{}/{}", &rest[..colon], &rest[colon + 1..]),
            ParsingMode::Strict,
        );
    }
    let url = Url::parse(
        &if text.contains("://") {
            text.to_owned()
        } else {
            format!("https://{text}")
        },
        ParsingMode::Strict,
    );
    if url.scheme() == "ssh" {
        // (setScheme("https"), setUserName({}), setPort(-1): a password stays.)
        let password = url.password();
        let info = if password.is_empty() {
            String::new()
        } else {
            format!(":{}@", brulion_qt::percent_encoded(&password))
        };
        let host = url.host();
        let host = if host.contains(':') {
            format!("[{host}]")
        } else {
            host
        };
        return Url::parse(
            &format!("https://{info}{host}{}", url.path_fully_encoded()),
            ParsingMode::Strict,
        );
    }
    url
}

/// The kind a well-known server is.
fn known_kind(host: &str) -> Option<HostKind> {
    match host {
        "codeberg.org" => Some(HostKind::Forgejo),
        "gitlab.com" => Some(HostKind::GitLab),
        _ => None,
    }
}

/// `segments` before `at` as the owner and the name; false when there are not both.
fn take_repo(segments: &[String], at: usize, repo: &mut HostedRepo) -> bool {
    if at < 2 {
        return false;
    }
    let name = &segments[at - 1];
    let name = name.strip_suffix(".git").unwrap_or(name);
    repo.repo = RepoId::new(segments[..at - 1].join("/"), name);
    !name.is_empty()
}

/// The repository and what follows it, by the markers of GitLab ("/-/tree|blob/…") and Forgejo
/// ("/src/branch/…"), else the last segment as the name.
fn read_path(segments: &[String], repo: &mut HostedRepo) -> bool {
    let value = |at: usize| segments.get(at).map_or("", String::as_str);
    if let Some(dash) = segments.iter().position(|s| s == "-") {
        repo.kind = Some(HostKind::GitLab);
        let what = value(dash + 1);
        repo.file = what == "blob";
        if what == "tree" || what == "blob" {
            repo.ref_path = segments.iter().skip(dash + 2).cloned().collect();
        }
        return take_repo(segments, dash, repo);
    }
    if let Some(src) = segments.iter().position(|s| s == "src") {
        if src >= 2 && value(src + 1) == "branch" {
            repo.kind = Some(HostKind::Forgejo);
            repo.ref_path = segments.iter().skip(src + 2).cloned().collect();
            // (Forgejo names a file and a folder alike: a note's name says a file.)
            repo.file = repo.ref_path.len() >= 2
                && repo
                    .ref_path
                    .last()
                    .is_some_and(|last| ends_with_ignoring_case(last, ".md"));
            return take_repo(segments, src, repo);
        }
    }
    take_repo(segments, segments.len(), repo)
}

/// An http(s) address of a server with no one's name or password in it.
fn is_web_address(url: &Url) -> bool {
    url.is_valid()
        && (url.scheme() == "https" || url.scheme() == "http")
        && !url.host().is_empty()
        && url.password().is_empty()
        && url.user_name().is_empty()
}

/// The path's decoded segments; `None` for a "." or ".." among them.
fn segments_of(url: &Url) -> Option<Vec<String>> {
    let mut segments = Vec::new();
    for s in url
        .path_fully_encoded()
        .split('/')
        .filter(|s| !s.is_empty())
    {
        let decoded = percent_decoded(s);
        if decoded == "." || decoded == ".." {
            return None;
        }
        segments.push(decoded);
    }
    Some(segments)
}

/// The repository `text` names on any server; `None` for no http(s)/ssh address of one, an
/// address without an owner and a name, "." or ".." segments, or one carrying a password.
pub fn parse_hosted_address(text: &str) -> Option<HostedRepo> {
    let typed = text.trim();
    if typed.is_empty() {
        return None;
    }
    if let Some(hub) = parse_repo_address(typed) {
        return Some(HostedRepo {
            server: Url::new("https://github.com"),
            kind: Some(HostKind::GitHub),
            repo: RepoId::new(hub.owner, hub.name),
            ref_path: hub.ref_path,
            file: hub.file,
        });
    }
    let url = web_address(typed);
    if !is_web_address(&url) {
        return None;
    }
    let segments = segments_of(&url)?;
    let mut repo = HostedRepo {
        server: Url::parse(&origin_of(&url), ParsingMode::Tolerant),
        kind: known_kind(&url.host()),
        repo: RepoId::default(),
        ref_path: Vec::new(),
        file: false,
    };
    if !read_path(&segments, &mut repo) {
        return None;
    }
    Some(repo)
}

/// Which API answers at `server`: GET <server>/api/v1/version (Forgejo, Gitea), then
/// <server>/api/v4/version (GitLab: a 401 there says GitLab too); `done(None)` when neither.
pub fn detect_host(http: Rc<dyn Http>, server: &Url, done: Box<dyn FnOnce(Option<HostKind>)>) {
    let root = server.path_fully_encoded();
    let root = if root.ends_with('/') {
        root
    } else {
        format!("{root}/")
    };
    let origin = origin_of(server);
    let ask =
        move |http: &Rc<dyn Http>, api: &str, then: Box<dyn FnOnce(&crate::transport::Reply)>| {
            let url = Url::parse(&format!("{origin}{root}{api}"), ParsingMode::Tolerant);
            let mut request = HttpRequest::new("GET", url.to_encoded());
            request.timeout_ms = 20_000;
            request
                .headers
                .push(Header::new("Accept", "application/json"));
            send_once(http, request, then);
        };
    let ask = Rc::new(ask);
    let second = Rc::clone(&ask);
    let later_http = Rc::clone(&http);
    ask(
        &http,
        "api/v1/version",
        Box::new(move |v1| {
            if v1.status == 200 && !json_of(&v1.body).get("version").is_undefined() {
                done(Some(HostKind::Forgejo));
                return;
            }
            // (GitLab's version wants a token on most servers: its 401 says GitLab as well.)
            second(
                &later_http,
                "api/v4/version",
                Box::new(move |v4| {
                    let gitlab =
                        v4.status == 401 || (v4.status == 200 && json_of(&v4.body).is_object());
                    done(if gitlab { Some(HostKind::GitLab) } else { None });
                }),
            );
        }),
    );
}

/// `server` with `path` (segments already encoded) after its own path.
fn under(server: &Url, path: &str) -> Url {
    let root = server.path_fully_encoded();
    let root = root.strip_suffix('/').unwrap_or(&root);
    Url::parse(
        &format!("{}{root}/{path}", origin_of(server)),
        ParsingMode::Tolerant,
    )
}

fn repo_path(repo: &RepoId) -> String {
    format!("{}/{}", encode_path(&repo.owner), encode_path(&repo.name))
}

/// The repository's page on its server, at `branch` and `folder` when given (GitHub:
/// [`web_url`]).
pub fn host_web_url(
    kind: HostKind,
    server: &Url,
    repo: &RepoId,
    branch: &str,
    folder: &str,
) -> Url {
    if kind == HostKind::GitHub {
        return web_url(&repo.owner, &repo.name, branch, folder);
    }
    let mut path = repo_path(repo);
    if !branch.is_empty() {
        path.push_str(if kind == HostKind::GitLab {
            "/-/tree/"
        } else {
            "/src/branch/"
        });
        path.push_str(&encode_path(branch));
        if !folder.is_empty() {
            path.push('/');
            path.push_str(&encode_path(folder));
        }
    }
    under(server, &path)
}

/// A commit's page there.
pub fn host_commit_url(kind: HostKind, server: &Url, repo: &RepoId, sha: &str) -> Url {
    if kind == HostKind::GitHub {
        return commit_url(&repo.owner, &repo.name, sha);
    }
    let marker = if kind == HostKind::GitLab {
        "/-/commit/"
    } else {
        "/commit/"
    };
    under(server, &format!("{}{marker}{sha}", repo_path(repo)))
}

/// The page that makes an access token there (GitHub: [`new_token_url`]; GitLab: one named
/// Brulion with the `api` scope; Forgejo: the account's applications).
pub fn host_token_url(kind: HostKind, server: &Url) -> Url {
    match kind {
        HostKind::Forgejo => under(server, "user/settings/applications"),
        HostKind::GitLab => {
            let url = under(server, "-/user_settings/personal_access_tokens");
            Url::parse(
                &format!("{}?name=Brulion&scopes=api", url.to_encoded()),
                ParsingMode::Tolerant,
            )
        }
        HostKind::GitHub => new_token_url(false),
    }
}

/// The client of a kind at `server` (GitHub's ignores it).
pub fn make_host(kind: HostKind, http: Rc<dyn Http>, post: Post, server: &Url) -> Rc<dyn RepoHost> {
    match kind {
        HostKind::Forgejo => Rc::new(ForgejoClient::new(http, post, server)),
        HostKind::GitLab => Rc::new(GitLabClient::new(http, post, server)),
        HostKind::GitHub => Rc::new(GitHubClient::new(http, post)),
    }
}

//! Repositories on other Git servers: their addresses as people paste them (Forgejo's and Gitea's
//! /src/branch/…, GitLab's /-/tree/…, subgroups, SSH remotes), the server's kind told by its API's
//! answer, and the RepoHost made for a kind (the C++ `tst_github_hosts`).

#![allow(clippy::type_complexity)]

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use brulion_github::*;
use brulion_host::{Http, HttpRequest, HttpResponse};
use brulion_qurl::Url;
use common::fakegithub::{arr, json_answer, obj};
use common::{EventLoop, FakeForgejo, FakeGitHub, FakeGitLab, Net};

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

/// The server's kind told by its API (`detect_host`) over `net`.
fn detected(lp: &Rc<EventLoop>, net: &Rc<Net>, server: &str) -> Option<HostKind> {
    lp.add_net(net);
    let result: Rc<RefCell<Option<Option<HostKind>>>> = Rc::new(RefCell::new(None));
    let r = result.clone();
    detect_host(
        net.clone() as Rc<dyn Http>,
        &Url::new(server),
        Box::new(move |kind| *r.borrow_mut() = Some(kind)),
    );
    assert!(
        lp.run_until(|| result.borrow().is_some()),
        "the server's kind was never told"
    );
    let kind = *result.borrow();
    kind.expect("told")
}

#[test]
fn parse() {
    // (text, server, kind, owner, name, ref_path, file)
    let rows: Vec<(&str, &str, Option<HostKind>, &str, &str, Vec<&str>, bool)> = vec![
        (
            "https://github.com/jan/notatki/tree/main/Dziennik",
            "https://github.com",
            Some(HostKind::GitHub),
            "jan",
            "notatki",
            vec!["main", "Dziennik"],
            false,
        ),
        (
            "https://codeberg.org/jan/notatki",
            "https://codeberg.org",
            Some(HostKind::Forgejo),
            "jan",
            "notatki",
            vec![],
            false,
        ),
        (
            "https://git.example.org/jan/notatki.git/src/branch/main/Zażółć%20gęślą",
            "https://git.example.org",
            Some(HostKind::Forgejo),
            "jan",
            "notatki",
            vec!["main", "Zażółć gęślą"],
            false,
        ),
        (
            "https://codeberg.org/jan/notatki/src/branch/main/a/b.md",
            "https://codeberg.org",
            Some(HostKind::Forgejo),
            "jan",
            "notatki",
            vec!["main", "a", "b.md"],
            true,
        ),
        (
            "gitlab.com/jan/notatki",
            "https://gitlab.com",
            Some(HostKind::GitLab),
            "jan",
            "notatki",
            vec![],
            false,
        ),
        (
            "https://gitlab.example.org/grupa/podgrupa/notatki/-/tree/feature/x/Notatki?ref_type=heads",
            "https://gitlab.example.org",
            Some(HostKind::GitLab),
            "grupa/podgrupa",
            "notatki",
            vec!["feature", "x", "Notatki"],
            false,
        ),
        (
            "https://gitlab.com/jan/notatki/-/blob/main/Witaj.md",
            "https://gitlab.com",
            Some(HostKind::GitLab),
            "jan",
            "notatki",
            vec!["main", "Witaj.md"],
            true,
        ),
        (
            "http://192.168.1.5:3000/jan/notatki/",
            "http://192.168.1.5:3000",
            None,
            "jan",
            "notatki",
            vec![],
            false,
        ),
        (
            "https://example.org/git/jan/notatki",
            "https://example.org",
            None,
            "git/jan",
            "notatki",
            vec![],
            false,
        ),
        (
            "git@codeberg.org:jan/notatki.git",
            "https://codeberg.org",
            Some(HostKind::Forgejo),
            "jan",
            "notatki",
            vec![],
            false,
        ),
        (
            "ssh://git@gitlab.com/grupa/notatki.git",
            "https://gitlab.com",
            Some(HostKind::GitLab),
            "grupa",
            "notatki",
            vec![],
            false,
        ),
    ];
    for (text, server, kind, owner, name, ref_path, file) in rows {
        let repo = parse_hosted_address(text).unwrap_or_else(|| panic!("{text:?} is an address"));
        assert_eq!(repo.server, Url::new(server), "{text:?}");
        assert_eq!(repo.kind, kind, "{text:?}");
        assert_eq!(repo.repo.owner, owner, "{text:?}");
        assert_eq!(repo.repo.name, name, "{text:?}");
        assert_eq!(repo.ref_path, strings(&ref_path), "{text:?}");
        assert_eq!(repo.file, file, "{text:?}");
    }
}

#[test]
fn refused() {
    let rows = [
        "",
        "https://codeberg.org/",
        "https://codeberg.org/jan",
        "ftp://codeberg.org/jan/notatki",
        "https://codeberg.org/jan/../notatki",
        "https://gitlab.com/-/tree/main",
        "https://jan:haslo@codeberg.org/jan/notatki",
    ];
    for text in rows {
        assert_eq!(parse_hosted_address(text), None, "{text:?}");
    }
}

#[test]
fn detects_the_server() {
    // The server's API says what it is: Forgejo's /api/v1/version first, then GitLab's
    // /api/v4/version (which may want a token: its 401 says GitLab as well); else nothing.
    let github = FakeGitHub::new();
    let lp = EventLoop::new();
    let forgejo = FakeForgejo::new(&github);
    let net = Net::new(move |request| Some(forgejo.handle(request)));
    assert_eq!(
        detected(&lp, &net, "https://codeberg.org"),
        Some(HostKind::Forgejo)
    );
    let gitlab = FakeGitLab::new(&github);
    let net = Net::new(move |request| Some(gitlab.handle(request)));
    assert_eq!(
        detected(&lp, &net, "https://gitlab.example.org"),
        Some(HostKind::GitLab)
    );
    let asked: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let nothing = {
        let asked = asked.clone();
        // Answers 404 to everything: a server that is no Git host.
        Net::new(move |request: &HttpRequest| {
            asked.borrow_mut().push(request.url.clone());
            Some(Ok(HttpResponse {
                status: 404,
                ..HttpResponse::default()
            }))
        })
    };
    assert_eq!(detected(&lp, &nothing, "https://example.org/git"), None);
    assert_eq!(
        *asked.borrow(),
        strings(&[
            "https://example.org/git/api/v1/version",
            "https://example.org/git/api/v4/version"
        ])
    );
}

#[test]
fn host_urls() {
    let repo = RepoId::new("grupa/podgrupa", "notatki");
    let lab = Url::new("https://gitlab.example.org");
    assert_eq!(
        host_web_url(HostKind::GitLab, &lab, &repo, "main", "Zażółć gęślą").to_encoded(),
        "https://gitlab.example.org/grupa/podgrupa/notatki/-/tree/main/Za%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85"
    );
    assert_eq!(
        host_web_url(HostKind::GitLab, &lab, &repo, "", "").to_display_string(),
        "https://gitlab.example.org/grupa/podgrupa/notatki"
    );
    assert_eq!(
        host_commit_url(HostKind::GitLab, &lab, &repo, "abc").to_display_string(),
        "https://gitlab.example.org/grupa/podgrupa/notatki/-/commit/abc"
    );
    let berg = Url::new("https://codeberg.org");
    let jan = RepoId::new("jan", "notatki");
    assert_eq!(
        host_web_url(HostKind::Forgejo, &berg, &jan, "main", "Notatki").to_display_string(),
        "https://codeberg.org/jan/notatki/src/branch/main/Notatki"
    );
    assert_eq!(
        host_commit_url(HostKind::Forgejo, &berg, &jan, "abc").to_display_string(),
        "https://codeberg.org/jan/notatki/commit/abc"
    );
    assert_eq!(
        host_web_url(
            HostKind::GitHub,
            &Url::new("https://github.com"),
            &jan,
            "main",
            ""
        )
        .to_display_string(),
        "https://github.com/jan/notatki/tree/main"
    );
    assert_eq!(
        host_token_url(HostKind::Forgejo, &berg).to_display_string(),
        "https://codeberg.org/user/settings/applications"
    );
    assert_eq!(
        host_token_url(HostKind::GitLab, &lab).to_display_string(),
        "https://gitlab.example.org/-/user_settings/personal_access_tokens?name=Brulion&scopes=api"
    );
    assert_eq!(
        host_token_url(HostKind::GitHub, &Url::new("https://github.com")),
        new_token_url(false)
    );
    // A server under a path keeps it.
    assert_eq!(
        host_web_url(
            HostKind::Forgejo,
            &Url::new("https://example.org/git"),
            &jan,
            "",
            ""
        )
        .to_display_string(),
        "https://example.org/git/jan/notatki"
    );
}

#[test]
fn makes_the_host() {
    let github = FakeGitHub::new();
    let lp = EventLoop::new();
    let net = Net::new(move |request| github.handle(request));
    let http = || net.clone() as Rc<dyn Http>;
    let forgejo = make_host(
        HostKind::Forgejo,
        http(),
        lp.post(),
        &Url::new("https://codeberg.org"),
    );
    assert!(!forgejo.writes_trees());
    let gitlab = make_host(
        HostKind::GitLab,
        http(),
        lp.post(),
        &Url::new("https://gitlab.com"),
    );
    assert!(!gitlab.writes_trees());
    let hub = make_host(
        HostKind::GitHub,
        http(),
        lp.post(),
        &Url::new("https://github.com"),
    );
    assert!(hub.writes_trees());
}

// Forgejo's and Gitea's recursive trees come in pages (`page=1..`, `truncated` while more follow).

type Answer = Box<dyn FnMut(usize) -> HttpResponse>;

const TREE: &str = "3f4c0a1b2c3d4e5f60718293a4b5c6d7e8f90123";

fn tree_entry(path: &str, kind: &str) -> brulion_qtjson::Value {
    let (mode, sha) = if kind == "tree" {
        ("040000", "d".repeat(40))
    } else {
        ("100644", blob_sha(path.as_bytes()))
    };
    obj(vec![
        ("path", path.into()),
        ("mode", mode.into()),
        ("type", kind.into()),
        ("sha", sha.into()),
        ("size", 7i64.into()),
    ])
}

fn tree_page(entries: Vec<brulion_qtjson::Value>, truncated: bool) -> HttpResponse {
    json_answer(
        200,
        &obj(vec![
            ("sha", TREE.into()),
            ("tree", arr(entries)),
            ("truncated", truncated.into()),
        ]),
    )
}

/// The page a request asks for (none: the first).
fn page_of(url: &str) -> usize {
    let query = url.split_once('?').map_or("", |(_, q)| q);
    query
        .split('&')
        .find_map(|part| part.strip_prefix("page="))
        .and_then(|n| n.parse().ok())
        .unwrap_or(1)
}

/// A Forgejo host's recursive tree of `TREE` answered page by page by `answer`, and the URLs
/// asked for. (An answer after 3000 requests is a 500, so a client that never stops still ends.)
fn forgejo_tree(mut answer: Answer) -> (GitHubError, Tree, Vec<String>) {
    let lp = EventLoop::new();
    let urls: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let u = urls.clone();
    let net = Net::new(move |request| {
        u.borrow_mut().push(request.url.clone());
        if u.borrow().len() > 3000 {
            return Some(Ok(json_answer(500, &obj(vec![]))));
        }
        Some(Ok(answer(page_of(&request.url))))
    });
    lp.add_net(&net);
    let host = make_host(
        HostKind::Forgejo,
        net.clone() as Rc<dyn Http>,
        lp.post(),
        &Url::new("https://codeberg.org"),
    );
    let out: Rc<RefCell<Option<(GitHubError, Tree)>>> = Rc::new(RefCell::new(None));
    let o = out.clone();
    host.tree(
        &RepoId::new("jan", "notatki"),
        TREE,
        true,
        Box::new(move |error, tree| *o.borrow_mut() = Some((error, tree))),
    );
    assert!(
        lp.run_until(|| out.borrow().is_some()),
        "the tree never came"
    );
    let (error, tree) = out.borrow_mut().take().expect("came");
    let urls = urls.borrow().clone();
    (error, tree, urls)
}

/// 2500 entries; Polish names on both page boundaries.
fn big_tree() -> Vec<brulion_qtjson::Value> {
    (0..2500)
        .map(|i| match i {
            999 => tree_entry("Notatki/zażółć.md", "blob"),
            1000 => tree_entry("Notatki/Gęślą jaźń/ąćęłńóśźż.md", "blob"),
            1999 => tree_entry("Notatki/Gęślą jaźń", "tree"),
            2000 => tree_entry("ąćęłńóśźż/ŻÓŁW.md", "blob"),
            _ => tree_entry(&format!("Notatki/plik-{i:04}.md"), "blob"),
        })
        .collect()
}

fn pages_of(entries: Vec<brulion_qtjson::Value>, size: usize) -> Answer {
    Box::new(move |page| {
        let start = ((page - 1) * size).min(entries.len());
        let end = (start + size).min(entries.len());
        tree_page(entries[start..end].to_vec(), end < entries.len())
    })
}

#[test]
fn forgejo_tree_joins_its_pages() {
    let all = big_tree();
    let (error, tree, urls) = forgejo_tree(pages_of(all.clone(), 1000));
    assert!(!error.is_error(), "{error:?}");
    assert!(!tree.truncated);
    assert_eq!(tree.sha, TREE);
    let paths: Vec<String> = tree.entries.iter().map(|e| e.path.clone()).collect();
    let want: Vec<String> = all.iter().map(|e| e.get("path").to_qstring()).collect();
    assert_eq!(paths.len(), 2500);
    assert_eq!(paths, want);
    assert_eq!(tree.entries[999].path, "Notatki/zażółć.md");
    assert_eq!(tree.entries[1000].path, "Notatki/Gęślą jaźń/ąćęłńóśźż.md");
    assert_eq!(tree.entries[1999].entry_type, "tree");
    assert_eq!(tree.entries[2000].path, "ąćęłńóśźż/ŻÓŁW.md");
    assert_eq!(
        tree.entries[2000].sha,
        blob_sha("ąćęłńóśźż/ŻÓŁW.md".as_bytes())
    );
    assert_eq!(urls.len(), 3, "{urls:?}");
    for (at, url) in urls.iter().enumerate() {
        assert!(
            url.contains(&format!("/api/v1/repos/jan/notatki/git/trees/{TREE}?")),
            "{url}"
        );
        assert!(url.contains("recursive=true"), "{url}");
        assert_eq!(page_of(url), at + 1, "{url}");
    }
}

#[test]
fn forgejo_tree_of_one_page_is_one_request() {
    let entries = vec![
        tree_entry("zażółć.md", "blob"),
        tree_entry("Gęślą jaźń", "tree"),
        tree_entry("Gęślą jaźń/ąćęłńóśźż.md", "blob"),
    ];
    let (error, tree, urls) = forgejo_tree(pages_of(entries, 1000));
    assert!(!error.is_error(), "{error:?}");
    assert!(!tree.truncated);
    assert_eq!(
        tree.entries
            .iter()
            .map(|e| e.path.as_str())
            .collect::<Vec<_>>(),
        vec!["zażółć.md", "Gęślą jaźń", "Gęślą jaźń/ąćęłńóśźż.md"]
    );
    assert_eq!(urls.len(), 1, "{urls:?}");
}

#[test]
fn forgejo_tree_of_an_empty_tree() {
    let (error, tree, urls) = forgejo_tree(pages_of(Vec::new(), 1000));
    assert!(!error.is_error(), "{error:?}");
    assert!(!tree.truncated);
    assert!(tree.entries.is_empty());
    assert_eq!(urls.len(), 1);
}

#[test]
fn forgejo_tree_of_null_entries_is_empty() {
    // Gitea answers a page past the end, and so an empty tree, with `"tree": null`.
    let (error, tree, urls) = forgejo_tree(Box::new(|_| {
        json_answer(
            200,
            &obj(vec![
                ("sha", TREE.into()),
                ("tree", brulion_qtjson::Value::Null),
                ("truncated", false.into()),
            ]),
        )
    }));
    assert!(!error.is_error(), "{error:?}");
    assert!(tree.entries.is_empty());
    assert_eq!(urls.len(), 1);
}

/// The answer of a tree that fails: an error, no entries, never a part of the tree.
fn assert_refused(error: &GitHubError, tree: &Tree) {
    assert!(error.is_error(), "no error: {tree:?}");
    assert!(
        tree.entries.is_empty(),
        "a partial tree: {}",
        tree.entries.len()
    );
}

#[test]
fn forgejo_tree_that_never_ends_is_refused() {
    // A broken server: `truncated` on every page, each with new entries.
    let (error, tree, urls) = forgejo_tree(Box::new(|page| {
        tree_page(
            vec![tree_entry(&format!("ąćęłńóśźż/{page}.md"), "blob")],
            true,
        )
    }));
    assert_refused(&error, &tree);
    assert_eq!(error.code, ErrorCode::TooLarge, "{error:?}");
    assert!(urls.len() <= 1000, "{} requests", urls.len());
}

#[test]
fn forgejo_tree_with_an_empty_next_page_is_refused() {
    let (error, tree, urls) = forgejo_tree(Box::new(|page| {
        if page == 1 {
            tree_page(vec![tree_entry("zażółć.md", "blob")], true)
        } else {
            tree_page(Vec::new(), true)
        }
    }));
    assert_refused(&error, &tree);
    assert_eq!(urls.len(), 2, "{urls:?}");
}

#[test]
fn forgejo_tree_with_an_empty_last_page_is_whole() {
    // `truncated` on a full page that was the last one: an empty page after it ends the tree.
    let (error, tree, urls) = forgejo_tree(Box::new(|page| {
        if page == 1 {
            tree_page(vec![tree_entry("zażółć.md", "blob")], true)
        } else {
            tree_page(Vec::new(), false)
        }
    }));
    assert!(!error.is_error(), "{error:?}");
    assert!(!tree.truncated);
    assert_eq!(tree.entries.len(), 1);
    assert_eq!(urls.len(), 2);
}

#[test]
fn forgejo_tree_repeating_its_page_is_refused() {
    // A server that ignores `page`: the first page again and again.
    let (error, tree, urls) = forgejo_tree(Box::new(|_| {
        tree_page(
            vec![
                tree_entry("zażółć.md", "blob"),
                tree_entry("Gęślą jaźń/ąćęłńóśźż.md", "blob"),
            ],
            true,
        )
    }));
    assert_refused(&error, &tree);
    assert_eq!(urls.len(), 2, "{urls:?}");
}

#[test]
fn forgejo_tree_pages_overlapping_are_joined_once() {
    // A page that repeats some of the one before (the tree listed again from a shifted offset)
    // and adds new entries: each entry once.
    let (error, tree, _) = forgejo_tree(Box::new(|page| match page {
        1 => tree_page(
            vec![tree_entry("a.md", "blob"), tree_entry("zażółć.md", "blob")],
            true,
        ),
        _ => tree_page(
            vec![
                tree_entry("zażółć.md", "blob"),
                tree_entry("ąćęłńóśźż.md", "blob"),
            ],
            false,
        ),
    }));
    assert!(!error.is_error(), "{error:?}");
    assert_eq!(
        tree.entries
            .iter()
            .map(|e| e.path.as_str())
            .collect::<Vec<_>>(),
        vec!["a.md", "zażółć.md", "ąćęłńóśźż.md"]
    );
}

#[test]
fn forgejo_tree_whose_pages_disagree_is_refused() {
    // A next page of another tree (the branch moved, a broken server), or an answer with no tree.
    let (error, tree, _) = forgejo_tree(Box::new(|page| match page {
        1 => tree_page(vec![tree_entry("zażółć.md", "blob")], true),
        _ => json_answer(
            200,
            &obj(vec![
                ("sha", "0".repeat(40).into()),
                ("tree", arr(vec![tree_entry("ąćęłńóśźż.md", "blob")])),
                ("truncated", false.into()),
            ]),
        ),
    }));
    assert_refused(&error, &tree);
    let (error, tree, _) = forgejo_tree(Box::new(|page| match page {
        1 => tree_page(vec![tree_entry("zażółć.md", "blob")], true),
        _ => json_answer(200, &obj(vec![("message", "?".into())])),
    }));
    assert_refused(&error, &tree);
    let (error, tree, _) = forgejo_tree(Box::new(|page| match page {
        1 => tree_page(vec![tree_entry("zażółć.md", "blob")], true),
        _ => json_answer(
            200,
            &obj(vec![("sha", TREE.into()), ("tree", "nie drzewo".into())]),
        ),
    }));
    assert_refused(&error, &tree);
}

#[test]
fn forgejo_tree_failing_on_a_later_page_is_refused() {
    let (error, tree, urls) = forgejo_tree(Box::new(|page| match page {
        1 => tree_page(vec![tree_entry("zażółć.md", "blob")], true),
        _ => json_answer(500, &obj(vec![("message", "boom".into())])),
    }));
    assert_refused(&error, &tree);
    assert_eq!(error.code, ErrorCode::Server, "{error:?}");
    assert_eq!(urls.len(), 2);
}

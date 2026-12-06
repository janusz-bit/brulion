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

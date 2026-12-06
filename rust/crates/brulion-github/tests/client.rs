//! The GitHub client's requests and how it reads the answers (no C++ counterpart: the C++ module
//! tested these only through RepoSync): headers, URLs, request bodies byte for byte, dates, scopes,
//! the rate limit, cancelling and dropping a client, and GitHub Pages.

#![allow(clippy::type_complexity)]

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use brulion_github::*;
use brulion_host::{Header, Http, HttpError, HttpRequest, HttpResponse, HttpResult};
use common::{EventLoop, FakeGitHub, Net, civil_ms, wait_for};

/// A client whose requests are all logged and answered by `answer`.
fn make_client(
    answer: impl Fn(&HttpRequest) -> HttpResult + 'static,
) -> (Rc<EventLoop>, GitHubClient, Rc<RefCell<Vec<HttpRequest>>>) {
    let lp = EventLoop::new();
    let log: Rc<RefCell<Vec<HttpRequest>>> = Rc::new(RefCell::new(Vec::new()));
    let seen = log.clone();
    let net = Net::new(move |request| {
        seen.borrow_mut().push(request.clone());
        Some(answer(request))
    });
    lp.add_net(&net);
    let client = GitHubClient::new(net as Rc<dyn Http>, lp.post());
    (lp, client, log)
}

fn ok(body: &str) -> HttpResult {
    Ok(HttpResponse {
        status: 200,
        headers: Vec::new(),
        body: body.as_bytes().to_vec(),
    })
}

fn header<'a>(request: &'a HttpRequest, name: &str) -> Option<&'a str> {
    request
        .headers
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str())
}

fn repo() -> RepoId {
    RepoId::new("jan", "notatki")
}

#[test]
fn requests_carry_the_headers() {
    let (lp, client, log) = make_client(|_| ok("{}"));
    client.set_token("  ghp_token \n");
    let (_, _) = wait_for(&lp, |done| client.repository(&repo(), done));
    let (_, _) = wait_for(&lp, |done| {
        client.raw_file(&repo(), &"a".repeat(40), "Zażółć gęślą.md", done);
    });
    let (_, _) = wait_for(&lp, |done| client.blob(&repo(), &"b".repeat(40), done));
    let log = log.borrow();
    assert_eq!(log[0].method, "GET");
    assert_eq!(log[0].url, "https://api.github.com/repos/jan/notatki");
    assert_eq!(header(&log[0], "Authorization"), Some("Bearer ghp_token"));
    assert_eq!(header(&log[0], "User-Agent"), Some("Brulion"));
    assert_eq!(
        header(&log[0], "Accept"),
        Some("application/vnd.github+json")
    );
    assert_eq!(header(&log[0], "X-GitHub-Api-Version"), Some("2022-11-28"));
    assert_eq!(header(&log[0], "Content-Type"), None);
    assert_eq!(log[0].timeout_ms, 60_000);
    // Raw files come from another host: no token there.
    assert_eq!(
        log[1].url,
        format!(
            "https://raw.githubusercontent.com/jan/notatki/{}/Za%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85.md",
            "a".repeat(40)
        )
    );
    assert_eq!(header(&log[1], "Authorization"), None);
    // A blob's bytes: the raw media type.
    assert_eq!(
        header(&log[2], "Accept"),
        Some("application/vnd.github.raw+json")
    );
    assert_eq!(client.request_count(), 3);
}

#[test]
fn a_browser_sends_no_user_agent() {
    let (lp, client, log) = make_client(|_| ok("{}"));
    client.set_browser(true);
    client.set_timeout_ms(5000);
    let (_, _) = wait_for(&lp, |done| client.repository(&repo(), done));
    let log = log.borrow();
    assert_eq!(header(&log[0], "User-Agent"), None);
    assert_eq!(log[0].timeout_ms, 5000);
    assert_eq!(header(&log[0], "Authorization"), None);
}

#[test]
fn bodies_are_written_as_qt_writes_them() {
    let (lp, client, log) = make_client(|_| ok("{}"));
    client.set_token("t");
    let entries = vec![
        {
            let mut e = NewTreeEntry::new("Notatki/Zażółć.md");
            e.content = Some("żółw\n".as_bytes().to_vec());
            e
        },
        {
            let mut e = NewTreeEntry::new("Notatki/obraz.png");
            e.sha = Some("c".repeat(40));
            e
        },
        NewTreeEntry::new("Notatki/Stare.md"),
    ];
    let _ = wait_for(&lp, |done| {
        client.create_tree(&repo(), "base", &entries, done)
    });
    let _ = wait_for(&lp, |done| {
        client.create_commit(
            &repo(),
            "Zmiany",
            "tree",
            &["p1".to_owned(), "p2".to_owned()],
            done,
        );
    });
    let _ = wait_for(&lp, |done| client.create_blob(&repo(), b"\x01\xff", done));
    let _ = wait_for(&lp, |done| {
        client.update_branch(&repo(), "main", "sha", Box::new(move |e| done(e, ())))
    });
    let _ = wait_for(&lp, |done| {
        client.create_branch(&repo(), "brulion/x", "sha", Box::new(move |e| done(e, ())))
    });
    let _ = wait_for(&lp, |done| {
        client.create_pull_request(&repo(), "Tytuł", "Treść", "jan:x", "main", done);
    });
    let _ = wait_for(&lp, |done| client.create_fork(&repo(), done));
    let _ = wait_for(&lp, |done| {
        client.put_file(&repo(), "a/b c.md", "", "Pierwszy", b"x", done);
    });
    let log = log.borrow();
    let body = |i: usize| String::from_utf8_lossy(&log[i].body).into_owned();
    assert_eq!(log[0].method, "POST");
    assert_eq!(
        log[0].url,
        "https://api.github.com/repos/jan/notatki/git/trees"
    );
    assert_eq!(header(&log[0], "Content-Type"), Some("application/json"));
    assert_eq!(
        body(0),
        r#"{"base_tree":"base","tree":[{"content":"żółw\n","mode":"100644","path":"Notatki/Zażółć.md","type":"blob"},{"mode":"100644","path":"Notatki/obraz.png","sha":"cccccccccccccccccccccccccccccccccccccccc","type":"blob"},{"mode":"100644","path":"Notatki/Stare.md","sha":null,"type":"blob"}]}"#
    );
    assert_eq!(
        body(1),
        r#"{"message":"Zmiany","parents":["p1","p2"],"tree":"tree"}"#
    );
    assert_eq!(body(2), r#"{"content":"Af8=","encoding":"base64"}"#);
    assert_eq!(log[3].method, "PATCH");
    assert_eq!(
        log[3].url,
        "https://api.github.com/repos/jan/notatki/git/refs/heads/main"
    );
    assert_eq!(body(3), r#"{"force":false,"sha":"sha"}"#);
    assert_eq!(
        log[4].url,
        "https://api.github.com/repos/jan/notatki/git/refs"
    );
    assert_eq!(body(4), r#"{"ref":"refs/heads/brulion/x","sha":"sha"}"#);
    assert_eq!(
        body(5),
        r#"{"base":"main","body":"Treść","head":"jan:x","maintainer_can_modify":true,"title":"Tytuł"}"#
    );
    assert_eq!(body(6), r#"{"default_branch_only":true}"#);
    assert_eq!(log[7].method, "PUT");
    assert_eq!(
        log[7].url,
        "https://api.github.com/repos/jan/notatki/contents/a/b%20c.md"
    );
    assert_eq!(body(7), r#"{"content":"eA==","message":"Pierwszy"}"#);
}

#[test]
fn urls_of_the_reads() {
    let (lp, client, log) = make_client(|_| ok("[]"));
    let _ = wait_for(&lp, |done| {
        client.branch(
            &repo(),
            "feature/x y",
            "W/\"abc\"",
            Box::new(move |e, h, _| done(e, h)),
        )
    });
    let _ = wait_for(&lp, |done| client.branch_names(&repo(), "brulion/", done));
    let _ = wait_for(&lp, |done| client.branch_names(&repo(), "", done));
    let _ = wait_for(&lp, |done| client.tree(&repo(), "sha", true, done));
    let _ = wait_for(&lp, |done| client.tree(&repo(), "sha", false, done));
    let _ = wait_for(&lp, |done| {
        client.folder(&repo(), "Notatki/Dziennik", "main", done)
    });
    let _ = wait_for(&lp, |done| client.folder(&repo(), "", "feature/x", done));
    let _ = wait_for(&lp, |done| {
        client.commits(&repo(), "main", "Notatki/a b.md", 500, done)
    });
    let _ = wait_for(&lp, |done| client.pull_request(&repo(), 12, done));
    let log = log.borrow();
    let base = "https://api.github.com/repos/jan/notatki";
    assert_eq!(log[0].url, format!("{base}/branches/feature/x%20y"));
    assert_eq!(header(&log[0], "If-None-Match"), Some("W/\"abc\""));
    assert_eq!(
        log[1].url,
        format!("{base}/git/matching-refs/heads/brulion/?per_page=100")
    );
    assert_eq!(
        log[2].url,
        format!("{base}/git/matching-refs/heads?per_page=100")
    );
    assert_eq!(log[3].url, format!("{base}/git/trees/sha?recursive=1"));
    assert_eq!(log[4].url, format!("{base}/git/trees/sha"));
    assert_eq!(
        log[5].url,
        format!("{base}/contents/Notatki/Dziennik?ref=main")
    );
    assert_eq!(log[6].url, format!("{base}/contents?ref=feature%2Fx"));
    assert_eq!(
        log[7].url,
        format!("{base}/commits?sha=main&path=Notatki%2Fa%20b.md&per_page=100")
    );
    assert_eq!(log[8].url, format!("{base}/pulls/12"));
}

#[test]
fn commits_are_read_with_their_dates() {
    let sha = |c: char| c.to_string().repeat(40);
    let json = format!(
        r#"[
        {{"sha":"{}","commit":{{"message":"Pierwsza linia\nDruga","author":{{"name":"Ala Żółwińska","date":"2026-11-01T08:01:00Z"}}}}}},
        {{"sha":"{}","commit":{{"message":"Z przesunięciem","author":{{"name":"Ola","date":"2026-11-01T09:01:00+01:00"}}}}}},
        {{"sha":"{}","commit":{{"message":"Bez strefy","author":{{"name":"Ela","date":"2026-11-01T08:01:00"}}}}}},
        {{"sha":"nie-sha","commit":{{"message":"Odrzucona","author":{{"name":"X","date":"2026-11-01T08:01:00Z"}}}}}},
        {{"sha":"{}","commit":{{"message":"Zła data","author":{{"name":"Ula","date":"wczoraj"}}}}}}
        ]"#,
        sha('a'),
        sha('b'),
        sha('c'),
        sha('d')
    );
    let (lp, client, _) = make_client(move |_| ok(&json));
    let (error, commits) = wait_for(&lp, |done| {
        client.commits(&repo(), "main", "a.md", 30, done)
    });
    assert!(!error.is_error());
    assert_eq!(commits.len(), 4); // (a commit without an id is none)
    let expected = civil_ms(2026, 11, 1, 8, 1, 0);
    assert_eq!(commits[0].message, "Pierwsza linia");
    assert_eq!(commits[0].author, "Ala Żółwińska");
    assert_eq!(commits[0].when_ms, Some(expected));
    assert_eq!(commits[1].when_ms, Some(expected)); // the offset is applied
    assert_eq!(commits[2].when_ms, Some(expected)); // no zone: read as UTC
    assert_eq!(commits[3].when_ms, None);
    // At most `limit`.
    let (_, one) = wait_for(&lp, |done| client.commits(&repo(), "main", "a.md", 1, done));
    assert_eq!(one.len(), 1);
}

#[test]
fn the_user_and_the_scopes_of_a_token() {
    let (lp, client, _) = make_client(|_| {
        Ok(HttpResponse {
            status: 200,
            headers: vec![Header::new("X-OAuth-Scopes", "repo, read:org ,, ")],
            body: br#"{"login":"jan","name":"Jan Kowalski"}"#.to_vec(),
        })
    });
    let (error, user) = wait_for(&lp, |done| client.user(done));
    assert!(!error.is_error());
    assert_eq!(user.login, "jan");
    assert_eq!(user.name, "Jan Kowalski");
    assert!(user.scopes_known);
    assert_eq!(user.scopes, vec!["repo".to_owned(), "read:org".to_owned()]);

    // A fine-grained token sends none; an answer without a login is no user.
    let (lp, client, _) = make_client(|_| ok(r#"{"login":"jan"}"#));
    let (_, user) = wait_for(&lp, |done| client.user(done));
    assert!(!user.scopes_known);
    assert!(user.scopes.is_empty());
    let (lp, client, _) = make_client(|_| ok("{}"));
    let (error, _) = wait_for(&lp, |done| client.user(done));
    assert_eq!(error.code, ErrorCode::Parse);
}

#[test]
fn the_rate_limit_is_noted() {
    let (lp, client, _) = make_client(|_| {
        Ok(HttpResponse {
            status: 200,
            headers: vec![
                Header::new("x-ratelimit-limit", "5000"),
                Header::new("x-ratelimit-remaining", " 4990 "),
                Header::new("x-ratelimit-reset", "1793955600"),
            ],
            body: b"{}".to_vec(),
        })
    });
    assert_eq!(client.rate_limit(), RateLimit::default());
    let _ = wait_for(&lp, |done| client.repository(&repo(), done));
    assert_eq!(
        client.rate_limit(),
        RateLimit {
            limit: 5000,
            remaining: 4990,
            reset_at: 1_793_955_600_000
        }
    );
}

#[test]
fn what_is_not_what_was_asked_for() {
    // Not JSON, no body, a body that holds nothing the call needs, a 304.
    let (lp, client, _) = make_client(|_| ok("<html>"));
    let (error, _) = wait_for(&lp, |done| client.repository(&repo(), done));
    assert_eq!(error.code, ErrorCode::Parse);
    assert!(error.message.starts_with("Not JSON: "), "{}", error.message);
    let (lp, client, _) = make_client(|_| ok("  \n"));
    let (error, _) = wait_for(&lp, |done| client.repository(&repo(), done));
    assert_eq!(error.code, ErrorCode::Parse);
    assert_eq!(error.message, "No repository in the answer");
    let (lp, client, _) = make_client(|_| ok("{}"));
    let (error, _) = wait_for(&lp, |done| client.create_blob(&repo(), b"x", done));
    assert_eq!(error.message, "No blob in the answer");
    let (error, _) = wait_for(&lp, |done| client.folder(&repo(), "a", "main", done));
    assert_eq!(error.code, ErrorCode::NotFound); // a file, not a folder
    let (lp, client, _) = make_client(|_| {
        Ok(HttpResponse {
            status: 304,
            ..HttpResponse::default()
        })
    });
    let (error, head) = {
        let result: Rc<RefCell<Option<(GitHubError, BranchHead, bool)>>> =
            Rc::new(RefCell::new(None));
        let r = result.clone();
        client.branch(
            &repo(),
            "main",
            "etag",
            Box::new(move |e, h, unchanged| *r.borrow_mut() = Some((e, h, unchanged))),
        );
        assert!(lp.run_until(|| result.borrow().is_some()));
        let (e, h, unchanged) = result.borrow_mut().take().expect("an answer");
        assert!(unchanged);
        (e, h)
    };
    assert!(!error.is_error());
    assert_eq!(head, BranchHead::default());
}

#[test]
fn cancelling_answers_cancelled_once() {
    let (lp, client, _) = make_client(|_| ok("{}"));
    let answers = Rc::new(RefCell::new(Vec::new()));
    let seen = answers.clone();
    client.repository(
        &repo(),
        Box::new(move |error, _| seen.borrow_mut().push(error.code)),
    );
    client.cancel();
    assert!(answers.borrow().is_empty(), "never inside the call");
    lp.run_all();
    // (The network's late answer is dropped.)
    assert_eq!(*answers.borrow(), vec![ErrorCode::Cancelled]);
}

#[test]
fn a_dropped_client_answers_nothing() {
    let (lp, client, _) = make_client(|_| ok("{}"));
    let calls = Rc::new(Cell::new(0));
    let seen = calls.clone();
    client.repository(&repo(), Box::new(move |_, _| seen.set(seen.get() + 1)));
    drop(client);
    lp.run_all();
    assert_eq!(calls.get(), 0);
}

#[test]
fn a_network_that_fails_is_told() {
    let (lp, client, _) = make_client(|_| {
        Err(HttpError::Network(
            "Host api.github.com not found".to_owned(),
        ))
    });
    let (error, _) = wait_for(&lp, |done| client.repository(&repo(), done));
    assert_eq!(error.code, ErrorCode::Network);
    assert_eq!(error.message, "Host api.github.com not found");
    let (lp, client, _) = make_client(|_| Err(HttpError::Timeout));
    let (error, _) = wait_for(&lp, |done| client.repository(&repo(), done));
    assert_eq!(error.code, ErrorCode::Timeout);
}

#[test]
fn github_pages() {
    let github = FakeGitHub::new();
    github.create_repo("jan", "notatki", &[("index.md", b"x\n")]);
    github.create_repo("jan", "jan.github.io", &[("index.md", b"x\n")]);
    let lp = EventLoop::new();
    let net = Net::new({
        let github = github.clone();
        move |request| github.handle(request)
    });
    lp.add_net(&net);
    let client = GitHubClient::new(net as Rc<dyn Http>, lp.post());
    client.set_token(&github.token());

    // Off: NotFound.
    let (error, _) = wait_for(&lp, |done| client.pages(&repo(), done));
    assert_eq!(error.code, ErrorCode::NotFound);
    // On, served from a branch and folder; on again: Conflict.
    let (error, site) = wait_for(&lp, |done| {
        client.enable_pages(&repo(), "main", "/docs", done)
    });
    assert!(!error.is_error(), "{}", error.message);
    assert_eq!(site.branch, "main");
    assert_eq!(site.path, "/docs");
    assert_eq!(site.status, "built");
    assert_eq!(
        site.html_url.to_display_string(),
        "https://jan.github.io/notatki/"
    );
    assert_eq!(site.cname, "");
    let (error, _) = wait_for(&lp, |done| client.enable_pages(&repo(), "main", "/", done));
    assert_eq!(error.code, ErrorCode::Conflict);
    // Served from elsewhere instead.
    let (error, _) = wait_for(&lp, |done| {
        client.update_pages(&repo(), "main", "/", Box::new(move |e| done(e, ())));
    });
    assert!(!error.is_error(), "{}", error.message);
    let (_, site) = wait_for(&lp, |done| client.pages(&repo(), done));
    assert_eq!(site.path, "/");
    // A branch that is not there, a path GitHub does not serve: refused.
    let other = RepoId::new("jan", "jan.github.io");
    let (error, _) = wait_for(&lp, |done| client.enable_pages(&other, "nie-ma", "/", done));
    assert_eq!(error.code, ErrorCode::Validation);
    let (error, _) = wait_for(&lp, |done| {
        client.enable_pages(&other, "main", "/inne", done)
    });
    assert_eq!(error.code, ErrorCode::Validation);
    // A custom domain.
    github.with_repo("jan/jan.github.io", |r| {
        r.pages = true;
        r.pages_branch = "main".to_owned();
        r.pages_cname = "notatki.example.org".to_owned();
    });
    let (_, site) = wait_for(&lp, |done| client.pages(&other, done));
    assert_eq!(site.cname, "notatki.example.org");
    assert_eq!(
        site.html_url.to_display_string(),
        "https://notatki.example.org/"
    );
}

#[test]
fn rest_hosts_keep_the_servers_path_and_send_their_token() {
    // (No C++ test: the requests of Forgejo's and GitLab's clients, as the servers see them.)
    let lp = EventLoop::new();
    let log: Rc<RefCell<Vec<HttpRequest>>> = Rc::new(RefCell::new(Vec::new()));
    let seen = log.clone();
    let net = Net::new(move |request| {
        seen.borrow_mut().push(request.clone());
        Some(ok("{}"))
    });
    lp.add_net(&net);
    let base = brulion_qurl::Url::new("https://example.org/git");
    let forgejo = ForgejoClient::create(net.clone() as Rc<dyn Http>, lp.post(), &base);
    let gitlab = GitLabClient::create(net as Rc<dyn Http>, lp.post(), &base);
    // Without a token none is sent.
    let _ = wait_for(&lp, |done| forgejo.user(done));
    forgejo.set_token(" forgejo-token ");
    gitlab.set_token("gitlab-token");
    let _ = wait_for(&lp, |done| forgejo.user(done));
    let _ = wait_for(&lp, |done| {
        forgejo.branch_names(&repo(), "x", done);
    });
    let _ = wait_for(&lp, |done| gitlab.user(done));
    let _ = wait_for(&lp, |done| {
        gitlab.commits(&repo(), "main", "Notatki/a.md", 500, done);
    });
    let log = log.borrow();
    assert_eq!(log[0].url, "https://example.org/git/api/v1/user");
    assert_eq!(header(&log[0], "Authorization"), None);
    assert_eq!(header(&log[0], "Accept"), Some("application/json"));
    assert_eq!(
        header(&log[1], "Authorization"),
        Some("token forgejo-token")
    );
    assert_eq!(
        log[2].url,
        "https://example.org/git/api/v1/repos/jan/notatki/branches?limit=100"
    );
    assert_eq!(log[3].url, "https://example.org/git/api/v4/user");
    assert_eq!(header(&log[3], "PRIVATE-TOKEN"), Some("gitlab-token"));
    assert_eq!(header(&log[3], "Authorization"), None);
    assert_eq!(
        log[4].url,
        "https://example.org/git/api/v4/projects/jan%2Fnotatki/repository/commits?ref_name=main&path=Notatki%2Fa.md&per_page=100"
    );
    assert_eq!(log[0].timeout_ms, 60_000);
}

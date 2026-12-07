//! Port of `tests/core/publish/tst_publish_github.cpp` (all 13 test functions): first publish
//! (orphan `gh-pages` branch, GitHub Pages enabled), incremental publishes (one commit, only
//! changed files, deletions, empty manifest from another device), conflicts and forced replace,
//! moving branch retry and giving up, `docs/` of `main` and unsupported folders, Pages served
//! elsewhere, empty repository bootstrap via contents API, auth/permission/missing/invalid
//! refusals, offline preview and failed offline publish, unpublish preserving foreign files,
//! moved target manifest reset, token masking, and cancellation.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use brulion_github::{GitHubClient, RepoHost};
use brulion_host::{Http, HttpError, HttpResponse};
use brulion_log::redact;
use brulion_publish::{
    ItemKind, PublishCredentials, PublishManifest, PublishReport, PublishTarget, Publisher,
    TargetKind, error_text, identity, warning_text,
};
use brulion_qt::from_utf8;
use brulion_qtjson::parse;

use common::fakegithub::FakeGitHub;
use common::{EventLoop, Net, Notebook, fixed_clock, run_publisher, scope_of, write_blog};

fn pages_target(repository: &str, branch: &str, folder: &str) -> PublishTarget {
    PublishTarget {
        id: "t0000000000a1".to_owned(),
        name: "Strona".to_owned(),
        kind: TargetKind::GitHubPages,
        repository: repository.to_owned(),
        branch: branch.to_owned(),
        folder: folder.to_owned(),
        scope: scope_of(&[
            (ItemKind::Folder, "Blog"),
            (ItemKind::Page, "Zażółć gęślą jaźń.md"),
        ]),
        ..PublishTarget::default()
    }
}

/// The paths a commit's new trees named (from the createTree requests' bodies).
fn tree_paths(gh: &FakeGitHub) -> Vec<String> {
    let mut out = Vec::new();
    for r in gh.requests() {
        if r.method != "POST" || !r.path.ends_with("/git/trees") {
            continue;
        }
        let Ok(doc) = parse(&r.body) else {
            continue;
        };
        let Some(tree) = doc.get("tree").as_array() else {
            continue;
        };
        for v in tree {
            let mut path = v.get("path").to_qstring();
            let removed =
                v.get("sha").is_null() && v.as_object().is_some_and(|o| !o.contains_key("content"));
            if removed {
                path.push_str(" (removed)");
            }
            out.push(path);
        }
    }
    out.sort();
    out
}

struct Fixture {
    event_loop: Rc<EventLoop>,
    gh: FakeGitHub,
    net: Rc<Net>,
    publisher: Publisher,
    credentials: PublishCredentials,
    nb: Notebook,
}

impl Fixture {
    fn new() -> Self {
        let event_loop = EventLoop::new();
        let gh = FakeGitHub::new();
        let gh_net = gh.clone();
        let net = Net::new(move |req| gh_net.handle(req));
        event_loop.add_net(&net);
        let http: Rc<dyn Http> = Rc::clone(&net) as Rc<dyn Http>;
        let publisher = Publisher::new(
            Some(http),
            event_loop.post(),
            fixed_clock(2026, 11, 20, 18, 30),
        );
        let credentials = PublishCredentials {
            token: gh.token(),
            ..PublishCredentials::default()
        };
        let mut nb = Notebook::new();
        write_blog(&mut nb);
        nb.write(
            "Zażółć gęślą jaźń.md",
            "Pchnąć w tę łódź jeża lub ośm skrzyń fig.\n",
        );
        gh.create_repo("jan", "strona", &[("README.md", b"# Strona\n")]);
        Fixture {
            event_loop,
            gh,
            net,
            publisher,
            credentials,
            nb,
        }
    }

    fn publish(&self, t: &PublishTarget, m: &PublishManifest, force: bool) -> PublishReport {
        let site = self.nb.site(t);
        run_publisher(&self.event_loop, |done| {
            self.publisher
                .publish(t, &site, m, &self.credentials, force, done);
        })
    }

    fn preview(&self, t: &PublishTarget, m: &PublishManifest) -> PublishReport {
        let site = self.nb.site(t);
        run_publisher(&self.event_loop, |done| {
            self.publisher.preview(t, &site, m, &self.credentials, done);
        })
    }
}

#[test]
fn first_publish() {
    let f = Fixture::new();
    let t = pages_target("jan/strona", "gh-pages", "");
    let empty = PublishManifest::default();

    // The dry run sends nothing that writes.
    let mut r = f.preview(&t, &empty);
    assert!(r.ok, "{}", r.error_code);
    assert!(r.plan.remote_checked);
    assert_eq!(r.uploaded, f.nb.site(&t).files.len());
    assert_eq!(f.gh.count("POST", "", ""), 0);
    assert_eq!(f.gh.count("PATCH", "", ""), 0);

    f.gh.clear_log();
    r = f.publish(&t, &empty, false);
    assert!(r.ok, "{}: {}", r.error_code, r.error);
    let site = f.nb.site(&t);
    assert_eq!(r.uploaded, site.files.len());

    // A new branch without history, holding the site only.
    let head = f.gh.head("jan/strona", "gh-pages");
    assert!(!head.is_empty());
    assert!(f.gh.parents_of(&head).is_empty());
    assert_eq!(r.commit, head);
    assert_eq!(
        r.commit_url,
        format!("https://github.com/jan/strona/commit/{head}")
    );
    assert!(f.gh.message_of(&head).starts_with("Publish from Brulion: "));
    let files = f.gh.files("jan/strona", "gh-pages");
    assert_eq!(files.len(), site.files.len());
    assert!(files.contains_key(".nojekyll"));
    assert!(files.contains_key("Zażółć gęślą jaźń.html"));
    assert_eq!(
        files.get("assets/kot.png").expect("kot.png"),
        f.nb.files.get("assets/kot.png").expect("nb kot.png")
    );
    assert!(!files.contains_key("README.md")); // main's files are main's
    assert!(f.gh.file("jan/strona", "main", "README.md").is_some());

    // The picture as a blob, the text inline in the tree: one blob request.
    assert_eq!(f.gh.count("POST", "/git/blobs", ""), 1);
    assert_eq!(f.gh.count("POST", "/git/commits", ""), 1);

    // Pages turned on, its address reported.
    let repo = f.gh.repo("jan/strona").expect("repo");
    assert!(repo.pages);
    assert_eq!(repo.pages_branch, "gh-pages");
    assert_eq!(repo.pages_path, "/");
    assert_eq!(r.url, "https://jan.github.io/strona/");
    assert_eq!(r.manifest.url, r.url);
    assert_eq!(r.manifest.files.len(), site.files.len());
    assert_eq!(r.manifest.identity, identity(&t));
    assert_eq!(
        r.manifest.files["style.css"].remote,
        site.file("style.css").expect("style.css").git_sha
    );
    assert!(r.warning_codes.is_empty());
}

#[test]
fn incremental() {
    let mut f = Fixture::new();
    let t = pages_target("jan/strona", "gh-pages", "");
    let empty = PublishManifest::default();

    let mut r = f.publish(&t, &empty, false);
    assert!(r.ok);
    let mut manifest = r.manifest;

    // Nothing changed: no commit at all.
    f.gh.clear_log();
    r = f.publish(&t, &manifest, false);
    assert!(r.ok);
    assert_eq!(r.uploaded + r.updated + r.deleted, 0);
    assert_eq!(f.gh.count("POST", "/git/commits", ""), 0);
    assert_eq!(f.gh.count("POST", "/git/trees", ""), 0);
    manifest = r.manifest;

    // One page changed: a commit with what that changes (the page, the search index) only.
    f.nb.write("Zażółć gęślą jaźń.md", "Nowa treść o źdźble.\n");
    f.gh.clear_log();
    let before = f.gh.head("jan/strona", "gh-pages");
    r = f.publish(&t, &manifest, false);
    assert!(r.ok);
    assert_eq!(r.updated, 2);
    assert_eq!(
        tree_paths(&f.gh),
        vec!["Zażółć gęślą jaźń.html", "search-index.js"]
    );
    assert_eq!(f.gh.count("POST", "/git/blobs", ""), 0);
    assert_eq!(f.gh.parents_of(&r.commit), vec![before]);
    assert!(f.gh.message_of(&r.commit).contains("2 changed"));
    manifest = r.manifest;

    // A page gone from the site: deleted in the next commit.
    f.nb.remove("Blog/Drugi wpis.md");
    f.gh.clear_log();
    r = f.publish(&t, &manifest, false);
    assert!(r.ok);
    assert_eq!(r.deleted, 1);
    assert!(tree_paths(&f.gh).contains(&"Blog/Drugi wpis.html (removed)".to_owned()));
    assert!(
        !f.gh
            .files("jan/strona", "gh-pages")
            .contains_key("Blog/Drugi wpis.html")
    );

    // Another device (no manifest): what GitHub has already is not sent again.
    f.gh.clear_log();
    r = f.publish(&t, &empty, false);
    assert!(r.ok);
    assert_eq!(r.uploaded + r.updated, 0);
    assert_eq!(f.gh.count("POST", "/git/commits", ""), 0);
}

#[test]
fn conflicts() {
    let mut f = Fixture::new();
    let t = pages_target("jan/strona", "gh-pages", "");
    let empty = PublishManifest::default();

    let mut r = f.publish(&t, &empty, false);
    assert!(r.ok);
    let manifest = r.manifest;

    // Someone edits a published file on GitHub.
    f.gh.push(
        "jan/strona",
        "gh-pages",
        &[("style.css", Some(b"body{color:red}"))],
    );
    f.nb.write("Zażółć gęślą jaźń.md", "Zmiana.\n");
    f.gh.clear_log();
    r = f.publish(&t, &manifest, false);
    assert!(!r.ok);
    assert_eq!(r.error_code, "conflicts");
    assert_eq!(r.conflicts.len(), 1);
    assert_eq!(r.conflicts[0].path, "style.css");
    assert!(!r.manifest_changed);
    assert_eq!(f.gh.count("POST", "/git/commits", ""), 0);
    assert!(!error_text(&r.error_code, "").is_empty());

    // The dry run lists it.
    r = f.preview(&t, &manifest);
    assert!(r.ok);
    assert_eq!(r.conflicts.len(), 1);

    // "Replace them".
    r = f.publish(&t, &manifest, true);
    assert!(r.ok);
    assert_ne!(
        f.gh.file("jan/strona", "gh-pages", "style.css")
            .expect("css"),
        b"body{color:red}"
    );

    // A file there that we never published, with other bytes: a conflict too.
    f.gh.push(
        "jan/strona",
        "gh-pages",
        &[("index.html", Some(b"<p>stara strona</p>"))],
    );
    r = f.publish(&t, &empty, false);
    assert_eq!(r.error_code, "conflicts");
}

#[test]
fn branch_moved() {
    let mut f = Fixture::new();
    let t = pages_target("jan/strona", "gh-pages", "");
    let mut r = f.publish(&t, &PublishManifest::default(), false);
    assert!(r.ok);

    f.nb.write(
        "Zażółć gęślą jaźń.md",
        "Zmiana w czasie, gdy ktoś inny pcha.\n",
    );
    let pushed = Rc::new(Cell::new(false));
    let pushed_hook = Rc::clone(&pushed);
    let gh_hook = f.gh.clone();
    f.gh.set_hook(Some(Rc::new(move |request, logged| {
        if !pushed_hook.get()
            && request.method == "PATCH"
            && logged.path.contains("/git/refs/heads/gh-pages")
        {
            pushed_hook.set(true);
            gh_hook.push(
                "jan/strona",
                "gh-pages",
                &[("CNAME", Some(b"strona.example.pl\n"))],
            );
        }
        None
    })));
    f.gh.clear_log();
    r = f.publish(&t, &r.manifest, false);
    assert!(r.ok, "{}", r.error_code);
    assert!(pushed.get());
    assert_eq!(f.gh.count("PATCH", "", ""), 2);

    // Both: the other push's file and ours.
    assert!(f.gh.file("jan/strona", "gh-pages", "CNAME").is_some());
    let html = from_utf8(
        &f.gh
            .file("jan/strona", "gh-pages", "Zażółć gęślą jaźń.html")
            .expect("published html"),
    );
    assert!(html.contains("pcha"));

    // A branch that keeps moving: told, nothing forced.
    let gh_hook = f.gh.clone();
    f.gh.set_hook(Some(Rc::new(move |request, logged| {
        if request.method == "PATCH" && logged.path.contains("/git/refs/heads/gh-pages") {
            let n = gh_hook.count("PATCH", "", "").to_string();
            gh_hook.push("jan/strona", "gh-pages", &[("CNAME", Some(n.as_bytes()))]);
        }
        None
    })));
    f.nb.write("Zażółć gęślą jaźń.md", "Jeszcze raz.\n");
    r = f.publish(&t, &r.manifest, false);
    assert!(!r.ok);
    assert_eq!(r.error_code, "not-fast-forward");
}

#[test]
fn docs_of_main() {
    let f = Fixture::new();
    f.gh.push(
        "jan/strona",
        "main",
        &[("src/main.cpp", Some(b"int main() {}\n"))],
    );
    let t = pages_target("jan/strona", "main", "docs");
    let empty = PublishManifest::default();
    let r = f.publish(&t, &empty, false);
    assert!(r.ok, "{}", r.error_code);
    let files = f.gh.files("jan/strona", "main");
    assert!(files.contains_key("docs/index.html"));
    assert!(files.contains_key("docs/.nojekyll"));
    assert!(files.contains_key("src/main.cpp"));
    assert!(files.contains_key("README.md"));
    assert_eq!(f.gh.repo("jan/strona").expect("repo").pages_path, "/docs");
    assert_eq!(r.url, "https://jan.github.io/strona/");

    // A folder Pages cannot serve: published, Pages left alone, said so.
    let other = pages_target("jan/strona", "main", "strona/blog");
    f.gh.with_repo("jan/strona", |repo| repo.pages = false);
    let r2 = f.publish(&other, &empty, false);
    assert!(r2.ok);
    assert_eq!(r2.warning_codes, vec!["pages-folder"]);
    assert!(!f.gh.repo("jan/strona").expect("repo").pages);
    assert!(!warning_text(&r2.warning_codes[0], "").is_empty());
}

#[test]
fn pages_elsewhere() {
    let f = Fixture::new();
    f.gh.with_repo("jan/strona", |repo| {
        repo.pages = true;
        repo.pages_branch = "main".to_owned();
        repo.pages_path = "/".to_owned();
        repo.pages_cname = "strona.example.pl".to_owned();
    });
    let r = f.publish(
        &pages_target("jan/strona", "gh-pages", ""),
        &PublishManifest::default(),
        false,
    );
    assert!(r.ok);
    assert_eq!(r.warning_codes, vec!["pages-elsewhere"]);
    assert_eq!(f.gh.repo("jan/strona").expect("repo").pages_branch, "main"); // never changed by itself
}

#[test]
fn empty_repository() {
    let f = Fixture::new();
    f.gh.create_repo("jan", "pusta", &[]);
    let t = pages_target("jan/pusta", "gh-pages", "");
    let r = f.publish(&t, &PublishManifest::default(), false);
    assert!(r.ok, "{} {}", r.error_code, r.error);
    assert!(
        f.gh.files("jan/pusta", "gh-pages")
            .contains_key("index.html")
    );
    assert_eq!(f.gh.count("PUT", "/contents/", ""), 1);
}

#[test]
fn refusals() {
    let mut f = Fixture::new();
    let t = pages_target("jan/strona", "gh-pages", "");
    let empty = PublishManifest::default();

    // No token: nothing sent that writes.
    f.credentials.token.clear();
    let mut r = f.publish(&t, &empty, false);
    assert_eq!(r.error_code, "no-token");
    assert!(!error_text(&r.error_code, "").is_empty());

    // The dry run works without one (a public repository).
    r = f.preview(&t, &empty);
    assert!(r.ok);

    // A token GitHub does not accept.
    f.credentials.token = "ghp_wrong".to_owned();
    r = f.publish(&t, &empty, false);
    assert_eq!(r.error_code, "auth");

    // Someone else's repository: no push.
    f.credentials.token = f.gh.token();
    f.gh.create_repo("ola", "jej-strona", &[("a.md", b"a")]);
    r = f.publish(
        &pages_target("ola/jej-strona", "gh-pages", ""),
        &empty,
        false,
    );
    assert_eq!(r.error_code, "no-push");

    // A repository that is not there.
    r = f.publish(&pages_target("jan/nie-ma", "gh-pages", ""), &empty, false);
    assert_eq!(r.error_code, "not-found");

    // An invalid target is refused before anything is sent.
    f.gh.clear_log();
    r = f.publish(&pages_target("jan", "gh-pages", ""), &empty, false);
    assert_eq!(r.error_code, "bad-repository");
    assert_eq!(f.gh.requests().len(), 0);

    // Pages that cannot be turned on: the site is published, the user told.
    f.gh.set_hook(Some(Rc::new(|request, logged| {
        if request.method == "POST" && logged.path.ends_with("/pages") {
            return Some(Ok(HttpResponse {
                status: 403,
                headers: Vec::new(),
                body: br#"{"message":"Resource not accessible by personal access token"}"#.to_vec(),
            }));
        }
        None
    })));
    r = f.publish(&t, &empty, false);
    assert!(r.ok);
    assert_eq!(r.warning_codes, vec!["pages-not-enabled"]);
    assert_eq!(r.url, "https://jan.github.io/strona/");
}

#[test]
fn offline_preview() {
    let mut f = Fixture::new();
    let t = pages_target("jan/strona", "gh-pages", "");
    let mut r = f.publish(&t, &PublishManifest::default(), false);
    assert!(r.ok);
    let manifest = r.manifest;

    f.nb.write("Zażółć gęślą jaźń.md", "Bez sieci.\n");
    f.gh.set_hook(Some(Rc::new(|_, _| {
        Some(Err(HttpError::Network("Host not found".to_owned())))
    })));
    r = f.preview(&t, &manifest);
    assert!(r.ok);
    assert!(!r.plan.remote_checked);
    assert_eq!(r.remote_error_code, "network");
    assert_eq!(r.updated, 2);
    assert_eq!(r.url, "https://jan.github.io/strona/");

    // Publishing offline fails, the manifest kept.
    r = f.publish(&t, &manifest, false);
    assert_eq!(r.error_code, "network");
    assert!(!r.manifest_changed);
}

#[test]
fn unpublish() {
    let f = Fixture::new();
    let t = pages_target("jan/strona", "gh-pages", "");
    let r = f.publish(&t, &PublishManifest::default(), false);
    assert!(r.ok);
    f.gh.push(
        "jan/strona",
        "gh-pages",
        &[("CNAME", Some(b"strona.example.pl\n"))],
    );
    let gone = run_publisher(&f.event_loop, |done| {
        f.publisher
            .unpublish(&t, &r.manifest, &f.credentials, false, done);
    });
    assert!(gone.ok, "{}", gone.error_code);
    assert_eq!(gone.deleted, f.nb.site(&t).files.len());
    assert!(gone.manifest.files.is_empty());
    let keys: Vec<String> =
        f.gh.files("jan/strona", "gh-pages")
            .keys()
            .cloned()
            .collect();
    assert_eq!(keys, vec!["CNAME"]);
    assert!(f.gh.message_of(&gone.commit).starts_with("Unpublish"));
}

#[test]
fn moved_target() {
    let f = Fixture::new();
    let mut t = pages_target("jan/strona", "gh-pages", "");
    let r = f.publish(&t, &PublishManifest::default(), false);
    assert!(r.ok);

    // The same target pointed at another branch: its manifest does not apply there.
    t.branch = "strona".to_owned();
    let r2 = f.publish(&t, &r.manifest, false);
    assert!(r2.ok);
    assert!(r2.warning_codes.iter().any(|w| w == "moved"));
    assert_eq!(r2.manifest.identity, identity(&t));
}

#[test]
fn token_masked() {
    let f = Fixture::new();
    let r = f.publish(
        &pages_target("jan/strona", "gh-pages", ""),
        &PublishManifest::default(),
        false,
    );
    assert!(r.ok);
    // While a client holds the token it is masked in every log line.
    let http: Rc<dyn Http> = Rc::clone(&f.net) as Rc<dyn Http>;
    let client = GitHubClient::new(http, f.event_loop.post());
    let token = f.gh.token();
    client.set_token(&token);
    assert!(!redact(&format!("Bearer {token}")).contains(&token));
}

#[test]
fn cancel() {
    let f = Fixture::new();
    f.gh.stall_next();
    let t = pages_target("jan/strona", "gh-pages", "");
    let site = f.nb.site(&t);
    let out: Rc<RefCell<Option<PublishReport>>> = Rc::new(RefCell::new(None));
    let slot = Rc::clone(&out);
    f.publisher.publish(
        &t,
        &site,
        &PublishManifest::default(),
        &f.credentials,
        false,
        Box::new(move |r| *slot.borrow_mut() = Some(r)),
    );
    f.event_loop.run_until(|| f.gh.count("", "", "") > 0);
    assert!(f.publisher.busy());
    f.publisher.cancel();
    assert!(f.event_loop.run_until(|| out.borrow().is_some()));
    let report = out.borrow_mut().take().expect("cancelled report");
    assert_eq!(report.error_code, "cancelled");
    assert!(!f.publisher.busy());
}

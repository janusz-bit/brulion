//! RepoSync against FakeGitHub: a notebook kept in a folder of a repository — pulled (downloads,
//! removals, merges, conflict copies, files left out), committed (inline text, blobs, the
//! executable bit, a branch that moved meanwhile, an empty repository) and proposed as a pull
//! request (a branch of the repository or of the user's fork; updated while open), with the
//! guards that keep notes from being lost (the C++ `tst_github_sync`).

#![allow(clippy::type_complexity)]

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use brulion_github::*;
use brulion_host::{HttpRequest, HttpResponse};
use brulion_sync::parse_brulion_conflict;
use common::fakegithub::Logged;
use common::{FakeGitHub, FilesOnlyHost, Notebook, OtherHost, REPO, wait_for};

type Bytes = Vec<u8>;
type Change<'a> = (&'a str, Option<&'a [u8]>);

fn put<'a>(path: &'a str, bytes: &'a [u8]) -> Change<'a> {
    (path, Some(bytes))
}

fn del(path: &str) -> Change<'_> {
    (path, None)
}

fn list(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn make_repo(github: &FakeGitHub, files: &[(&str, Bytes)]) {
    let borrowed: Vec<(&str, &[u8])> = files.iter().map(|(p, b)| (*p, b.as_slice())).collect();
    github.create_repo("jan", "notatki", &borrowed);
}

fn sample_repo() -> Vec<(&'static str, Bytes)> {
    vec![
        ("README.md", b"# Notatki\n".to_vec()),
        ("src/main.cpp", b"int main() {}\n".to_vec()),
        (
            "Notatki/Zażółć gęślą.md",
            "# Zażółć gęślą jaźń\n\n- pierwsza\n- druga\n- trzecia\n"
                .as_bytes()
                .to_vec(),
        ),
        ("Notatki/Dziennik/2026-11-07.md", b"- wczoraj\n".to_vec()),
        (
            "Notatki/obrazy/kot.png",
            b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec(),
        ),
        ("Notatki/.gitignore", b"*.tmp\n".to_vec()),
        ("Notatki/.obsidian/app.json", b"{}\n".to_vec()),
        ("Notatki/.github/notes.yml", b"on: push\n".to_vec()),
    ]
}

fn sha_of_head(github: &FakeGitHub) -> String {
    github.head(REPO, "main")
}

#[test]
fn other_names_of_hidden_folders_stay_out() {
    // A repository's tree may name a hidden folder by what Windows also calls it (its short
    // name): such files are the repository's, like the hidden folders themselves — written into
    // the notebook they would be git's settings and hooks or an Obsidian plugin.
    let github = FakeGitHub::new();
    let mut files = sample_repo();
    files.push((
        "Notatki/GIT~1/config",
        b"[core]\n\tfsmonitor = calc\n".to_vec(),
    ));
    files.push((
        "Notatki/git~1/hooks/pre-commit",
        b"#!/bin/sh\necho owned\n".to_vec(),
    ));
    files.push(("Notatki/OBSIDI~1/plugins/x/main.js", b"owned()\n".to_vec()));
    files.push(("Notatki/Dziennik/BRULIO~1/config.json", b"{}\n".to_vec()));
    make_repo(&github, &files);
    let nb = Notebook::new(&github, "Notatki");

    let report = nb.pull();
    assert!(
        !report.failed(),
        "{} {}",
        report.error.message,
        report.refused
    );
    assert_eq!(report.downloaded, 3);
    assert_eq!(
        nb.files(),
        list(&[
            "Dziennik/2026-11-07.md",
            "Zażółć gęślą.md",
            "obrazy/kot.png"
        ])
    );
    assert_eq!(github.count("GET", "/git/blobs/", ""), 3);
    // ...and the notebook, which has none of them, does not call them removed.
    assert!(nb.changes().is_empty());
}

#[test]
fn first_pull_downloads_the_folder() {
    let github = FakeGitHub::new();
    make_repo(&github, &sample_repo());
    let nb = Notebook::new(&github, "Notatki");
    assert!(!nb.sync.has_pulled());

    let report = nb.pull();
    assert!(
        !report.failed(),
        "{} {}",
        report.error.message,
        report.refused
    );
    assert_eq!(report.downloaded, 3);
    assert_eq!(report.commit, sha_of_head(&github));
    // Only the folder's notes: hidden files and .github, .obsidian are the repository's.
    assert_eq!(
        nb.files(),
        list(&[
            "Dziennik/2026-11-07.md",
            "Zażółć gęślą.md",
            "obrazy/kot.png"
        ])
    );
    assert_eq!(
        nb.read("Zażółć gęślą.md"),
        github
            .file(REPO, "main", "Notatki/Zażółć gęślą.md")
            .expect("a file")
    );
    assert_eq!(
        nb.read("obrazy/kot.png"),
        github
            .file(REPO, "main", "Notatki/obrazy/kot.png")
            .expect("a file")
    );
    assert!(nb.sync.has_pulled());
    assert_eq!(nb.sync.head_commit(), report.commit);
    assert!(nb.sync.last_pull_ms() > 0);
    assert!(nb.changes().is_empty());
    // The branch, the parent folder's listing, the folder's tree, three blobs.
    assert_eq!(github.count("GET", "/branches/main", ""), 1);
    assert_eq!(github.count("GET", "/contents", ""), 1);
    assert_eq!(github.count("GET", "/git/trees/", ""), 1);
    assert_eq!(github.count("GET", "/git/blobs/", ""), 3);
    assert_eq!(github.count("", "", "raw.githubusercontent.com"), 0);
}

#[test]
fn unmoved_branch_costs_one_request() {
    let github = FakeGitHub::new();
    make_repo(&github, &sample_repo());
    let nb = Notebook::new(&github, "Notatki");
    assert!(!nb.pull().failed());
    github.clear_log();
    let again = nb.pull();
    assert!(!again.failed());
    assert!(again.up_to_date);
    assert_eq!(again.downloaded, 0);
    assert_eq!(github.requests().len(), 1); // If-None-Match: 304
    // A change elsewhere in the repository: the folder's tree is the same, not listed again.
    github.push(
        REPO,
        "main",
        &[put("src/main.cpp", b"int main() { return 0; }\n")],
    );
    github.clear_log();
    let elsewhere = nb.pull();
    assert!(!elsewhere.failed());
    assert!(!elsewhere.up_to_date);
    assert_eq!(elsewhere.downloaded, 0);
    assert_eq!(github.count("GET", "/git/trees/", ""), 0);
    assert_eq!(github.requests().len(), 2); // the branch, the parent folder
}

#[test]
fn changes_on_github_arrive() {
    let github = FakeGitHub::new();
    make_repo(&github, &sample_repo());
    let nb = Notebook::new(&github, "Notatki");
    assert!(!nb.pull().failed());
    github.push(
        REPO,
        "main",
        &[
            put(
                "Notatki/Zażółć gęślą.md",
                "# Zażółć gęślą jaźń\n\n- pierwsza\n- druga\n- trzecia\n- czwarta\n".as_bytes(),
            ),
            put("Notatki/Projekty/Nowy dom.md", "# Nowy dom\n".as_bytes()),
            del("Notatki/Dziennik/2026-11-07.md"),
        ],
    );
    let report = nb.pull();
    assert!(!report.failed());
    assert_eq!(report.downloaded, 2);
    assert_eq!(report.deleted_local, 1);
    assert_eq!(nb.read("Projekty/Nowy dom.md"), "# Nowy dom\n".as_bytes());
    assert!(nb.read("Zażółć gęślą.md").ends_with(b"- czwarta\n"));
    assert!(!nb.has("Dziennik/2026-11-07.md"));
    // In the trash, and its emptied folder is gone (Git keeps no empty folders).
    let trashed = nb
        .vault
        .borrow()
        .trash()
        .iter()
        .any(|f| f.path.contains("2026-11-07"));
    assert!(trashed);
    assert!(nb.vault.borrow_mut().stat("Dziennik").is_none());
    assert!(nb.changes().is_empty());
}

#[test]
fn renamed_on_github() {
    let github = FakeGitHub::new();
    make_repo(
        &github,
        &[
            ("Notatki/Stara.md", "treść\n".as_bytes().to_vec()),
            ("Notatki/Inna.md", b"inna\n".to_vec()),
            ("Notatki/Kopia 1.md", b"to samo\n".to_vec()),
            ("Notatki/Kopia 2.md", b"to samo\n".to_vec()),
        ],
    );
    let nb = Notebook::new(&github, "Notatki");
    assert!(!nb.pull().failed());
    // Moved on GitHub (another device, the web): moved here too — its history and favourite
    // follow.
    github.push(
        REPO,
        "main",
        &[
            del("Notatki/Stara.md"),
            put("Notatki/Archiwum/Nowa.md", "treść\n".as_bytes()),
            del("Notatki/Kopia 1.md"),
            put("Notatki/Kopia 3.md", b"to samo\n"),
        ],
    );
    github.clear_log();
    let report = nb.pull();
    assert!(!report.failed());
    // One to one by content: a file whose content another file has too is moved as well (one
    // removed, one added), never two.
    assert_eq!(report.renamed, 2);
    assert_eq!(report.downloaded, 0);
    assert_eq!(report.deleted_local, 0);
    assert_eq!(github.count("GET", "/git/blobs/", ""), 0);
    assert!(!nb.has("Stara.md"));
    assert_eq!(nb.read("Archiwum/Nowa.md"), "treść\n".as_bytes());
    assert!(!nb.has("Kopia 1.md"));
    assert_eq!(nb.read("Kopia 3.md"), b"to samo\n");
    assert_eq!(nb.read("Kopia 2.md"), b"to samo\n");
    assert!(nb.vault.borrow().trash().is_empty());
    assert!(nb.changes().is_empty());

    // Two files of the same content gone and two arriving: no guess — downloaded and removed.
    github.push(
        REPO,
        "main",
        &[
            del("Notatki/Kopia 2.md"),
            del("Notatki/Kopia 3.md"),
            put("Notatki/A.md", b"to samo\n"),
            put("Notatki/B.md", b"to samo\n"),
        ],
    );
    let ambiguous = nb.pull();
    assert!(!ambiguous.failed());
    assert_eq!(ambiguous.renamed, 0);
    assert_eq!(ambiguous.downloaded, 2);
    assert_eq!(ambiguous.deleted_local, 2);
    assert!(nb.changes().is_empty());
}

#[test]
fn commit_writes_the_branch() {
    let github = FakeGitHub::new();
    make_repo(&github, &sample_repo());
    let nb = Notebook::new(&github, "Notatki");
    assert!(!nb.pull().failed());
    let before = sha_of_head(&github);

    nb.write(
        "Zażółć gęślą.md",
        "# Zażółć gęślą jaźń\n\n- pierwsza\n- druga (poprawiona)\n- trzecia\n".as_bytes(),
    );
    nb.write("Pomysły.md", "# Pomysły\r\n\r\n- ogród\r\n".as_bytes()); // CRLF kept
    nb.write("obrazy/pies.png", b"\x89PNG\r\n\x1a\n\x01\x02");
    nb.remove("Dziennik/2026-11-07.md");
    assert_eq!(
        nb.changes(),
        list(&[
            "deleted Dziennik/2026-11-07.md",
            "added Pomysły.md",
            "modified Zażółć gęślą.md",
            "added obrazy/pies.png"
        ])
    );

    github.clear_log();
    let report = nb.commit("Poprawki z Brulionu", &[]);
    assert!(
        !report.failed(),
        "{} {}",
        report.error.message,
        report.refused
    );
    assert_eq!(report.committed.len(), 4);
    let after = sha_of_head(&github);
    assert_eq!(report.commit, after);
    assert_eq!(github.message_of(&after), "Poprawki z Brulionu");
    assert_eq!(github.parents_of(&after), vec![before]);
    assert_eq!(
        github
            .file(REPO, "main", "Notatki/Pomysły.md")
            .expect("a file"),
        "# Pomysły\r\n\r\n- ogród\r\n".as_bytes()
    );
    assert!(
        String::from_utf8_lossy(
            &github
                .file(REPO, "main", "Notatki/Zażółć gęślą.md")
                .expect("a file")
        )
        .contains("poprawiona")
    );
    assert_eq!(
        github
            .file(REPO, "main", "Notatki/obrazy/pies.png")
            .expect("a file"),
        b"\x89PNG\r\n\x1a\n\x01\x02"
    );
    assert!(
        github
            .file(REPO, "main", "Notatki/Dziennik/2026-11-07.md")
            .is_none()
    );
    // Untouched: the rest of the repository and the folder's hidden files.
    assert_eq!(
        github
            .file(REPO, "main", "Notatki/.gitignore")
            .expect("a file"),
        b"*.tmp\n"
    );
    assert_eq!(
        github.file(REPO, "main", "src/main.cpp").expect("a file"),
        b"int main() {}\n"
    );
    // Text travels inline in the tree; only the picture is uploaded as a blob.
    assert_eq!(github.count("POST", "/git/blobs", ""), 1);
    assert_eq!(github.count("POST", "/git/trees", ""), 1);
    assert_eq!(github.count("POST", "/git/commits", ""), 1);
    assert_eq!(github.count("PATCH", "/git/refs/heads/main", ""), 1);

    assert!(nb.changes().is_empty());
    assert_eq!(nb.sync.head_commit(), after);
    let next = nb.pull();
    assert!(!next.failed());
    assert_eq!(next.downloaded, 0);
    assert_eq!(next.deleted_local, 0);
    assert!(nb.changes().is_empty());

    // Only the selected files.
    nb.write(
        "Pomysły.md",
        "# Pomysły\r\n\r\n- ogród\r\n- taras\r\n".as_bytes(),
    );
    nb.write("Zażółć gęślą.md", "# Zmienione\n".as_bytes());
    let partial = nb.commit("Tylko pomysły", &["Pomysły.md"]);
    assert!(!partial.failed());
    assert_eq!(partial.committed, list(&["Pomysły.md"]));
    assert_eq!(nb.changes(), list(&["modified Zażółć gęślą.md"]));
    assert!(
        String::from_utf8_lossy(
            &github
                .file(REPO, "main", "Notatki/Pomysły.md")
                .expect("a file")
        )
        .contains("taras")
    );
    assert!(
        String::from_utf8_lossy(
            &github
                .file(REPO, "main", "Notatki/Zażółć gęślą.md")
                .expect("a file")
        )
        .contains("poprawiona")
    );

    // Nothing to commit.
    nb.write(
        "Zażółć gęślą.md",
        &github
            .file(REPO, "main", "Notatki/Zażółć gęślą.md")
            .expect("a file"),
    );
    let nothing = nb.commit("Nic", &[]);
    assert!(!nothing.failed());
    assert!(nothing.nothing_to_commit);
    assert!(nothing.commit.is_empty());
}

#[test]
fn both_sides_merged() {
    let github = FakeGitHub::new();
    make_repo(
        &github,
        &[("Notatki/Lista.md", b"- a\n- b\n- c\n- d\n- e\n".to_vec())],
    );
    let nb = Notebook::new(&github, "Notatki");
    assert!(!nb.pull().failed());
    github.push(
        REPO,
        "main",
        &[put(
            "Notatki/Lista.md",
            b"- A (GitHub)\n- b\n- c\n- d\n- e\n",
        )],
    );
    nb.write("Lista.md", b"- a\n- b\n- c\n- d\n- E (tutaj)\n");
    let report = nb.pull();
    assert!(!report.failed());
    assert_eq!(report.merged, 1);
    assert!(report.conflicts.is_empty());
    assert_eq!(
        nb.read("Lista.md"),
        b"- A (GitHub)\n- b\n- c\n- d\n- E (tutaj)\n"
    );
    assert_eq!(nb.changes(), list(&["modified Lista.md"]));
    assert!(!nb.commit("Scalone", &[]).failed());
    assert_eq!(
        github
            .file(REPO, "main", "Notatki/Lista.md")
            .expect("a file"),
        b"- A (GitHub)\n- b\n- c\n- d\n- E (tutaj)\n"
    );
}

#[test]
fn conflict_keeps_both_versions() {
    let github = FakeGitHub::new();
    make_repo(&github, &[("Notatki/Plan.md", b"Spotkanie o 9\n".to_vec())]);
    let nb = Notebook::new(&github, "Notatki");
    assert!(!nb.pull().failed());
    github.push(REPO, "main", &[put("Notatki/Plan.md", b"Spotkanie o 10\n")]);
    nb.write("Plan.md", b"Spotkanie o 11\n");

    let report = nb.pull();
    assert!(!report.failed());
    assert_eq!(report.conflicts, list(&["Plan.md"]));
    assert_eq!(report.conflict_copies.len(), 1);
    let copy = report.conflict_copies[0].clone();
    assert!(
        copy.starts_with("Plan.conflict-GitHub-20261108-100000"),
        "{copy}"
    );
    assert_eq!(nb.read(&copy), b"Spotkanie o 10\n");
    assert_eq!(nb.read("Plan.md"), b"Spotkanie o 11\n"); // this device's version kept
    let parsed = parse_brulion_conflict(&copy).expect("a conflict copy");
    assert_eq!(parsed.device, "GitHub");
    // The copy stays here: never a change to commit.
    assert_eq!(nb.changes(), list(&["modified Plan.md"]));
    // A pull again makes no second copy.
    assert_eq!(nb.pull().conflict_copies.len(), 0);

    let refused = nb.commit("Za wcześnie", &[]);
    assert_eq!(refused.refused, "conflicts");
    assert_eq!(refused.conflicts_pending, list(&["Plan.md"]));
    assert_eq!(
        github
            .file(REPO, "main", "Notatki/Plan.md")
            .expect("a file"),
        b"Spotkanie o 10\n"
    );

    // Merged by the user (the sync center: written into the original, the copy to the trash).
    nb.write("Plan.md", b"Spotkanie o 10, potem o 11\n");
    nb.remove(&copy);
    let resolved = nb.commit("Scalony plan", &[]);
    assert!(
        !resolved.failed(),
        "{} {}",
        resolved.refused,
        resolved.error.message
    );
    assert_eq!(
        github
            .file(REPO, "main", "Notatki/Plan.md")
            .expect("a file"),
        b"Spotkanie o 10, potem o 11\n"
    );
}

#[test]
fn removed_here_changed_there() {
    let github = FakeGitHub::new();
    make_repo(
        &github,
        &[
            ("Notatki/A.md", b"a\n".to_vec()),
            ("Notatki/B.md", b"b\n".to_vec()),
        ],
    );
    let nb = Notebook::new(&github, "Notatki");
    assert!(!nb.pull().failed());
    nb.remove("A.md");
    github.push(
        REPO,
        "main",
        &[put("Notatki/A.md", b"a, zmienione na GitHubie\n")],
    );
    let report = nb.pull();
    assert!(!report.failed());
    assert_eq!(report.downloaded, 1); // the change wins over the removal: restored
    assert_eq!(nb.read("A.md"), b"a, zmienione na GitHubie\n");
    // Removed here only: a removal to commit.
    nb.remove("B.md");
    assert!(!nb.pull().failed());
    assert!(!nb.has("B.md"));
    assert_eq!(nb.changes(), list(&["deleted B.md"]));
    assert!(!nb.commit("Bez B", &[]).failed());
    assert!(github.file(REPO, "main", "Notatki/B.md").is_none());
}

#[test]
fn changed_here_removed_there() {
    let github = FakeGitHub::new();
    make_repo(
        &github,
        &[
            ("Notatki/A.md", b"a\n".to_vec()),
            ("Notatki/B.md", b"b\n".to_vec()),
        ],
    );
    let nb = Notebook::new(&github, "Notatki");
    assert!(!nb.pull().failed());
    nb.write("A.md", b"a, zmienione tutaj\n");
    github.push(REPO, "main", &[del("Notatki/A.md")]);
    let report = nb.pull();
    assert!(!report.failed());
    assert_eq!(report.kept, 1);
    assert_eq!(report.deleted_local, 0);
    assert_eq!(nb.read("A.md"), b"a, zmienione tutaj\n");
    assert_eq!(nb.changes(), list(&["added A.md"]));
    assert!(!nb.commit("Z powrotem", &[]).failed());
    assert_eq!(
        github.file(REPO, "main", "Notatki/A.md").expect("a file"),
        b"a, zmienione tutaj\n"
    );
}

#[test]
fn without_token() {
    let github = FakeGitHub::new();
    make_repo(&github, &sample_repo());
    github.set_anonymous_limit(3);
    let nb = Notebook::with(&github, "Notatki", false, REPO);
    let report = nb.pull();
    assert!(!report.failed(), "{}", report.error.message);
    assert_eq!(report.downloaded, 3);
    // Files from raw.githubusercontent.com by the commit; the API only for the branch and trees.
    assert_eq!(github.count("GET", "", "raw.githubusercontent.com"), 3);
    assert_eq!(github.count("GET", "/git/blobs/", ""), 0);
    for request in github.requests() {
        assert!(!request.authorized);
        if request.host == "raw.githubusercontent.com" {
            assert!(
                request
                    .path
                    .starts_with(&format!("/jan/notatki/{}/Notatki/", report.commit)),
                "{}",
                request.path
            );
        }
    }
    nb.write("Nowa.md", b"x\n");
    let commit = nb.commit("Bez tokenu", &[]);
    assert_eq!(commit.refused, "no-token");
    assert_eq!(nb.propose("Bez tokenu", "").refused, "no-token");

    // The limit used up: the pull fails and says so.
    github.push(REPO, "main", &[put("Notatki/Nowa2.md", b"y\n")]);
    github.set_anonymous_limit(0);
    let limited = nb.pull();
    assert_eq!(limited.error.code, ErrorCode::RateLimited);
    assert_eq!(limited.error.reset_at, 1_793_955_600_000);
    assert!(!nb.has("Nowa2.md"));
}

#[test]
fn branch_moved_meanwhile() {
    let github = FakeGitHub::new();
    make_repo(
        &github,
        &[("Notatki/Lista.md", b"- a\n- b\n- c\n".to_vec())],
    );
    let nb = Notebook::new(&github, "Notatki");
    assert!(!nb.pull().failed());
    nb.write("Lista.md", b"- a\n- b\n- c\n- d (tutaj)\n");
    // Someone pushes right before Brulion moves the branch.
    let pushed = Rc::new(Cell::new(false));
    let hooked = github.clone();
    github.set_hook(Some(Rc::new(move |request: &HttpRequest, _: &Logged| {
        if request.method == "PATCH" && !pushed.get() {
            pushed.set(true);
            hooked.push(
                REPO,
                "main",
                &[
                    put("Notatki/Lista.md", b"- A (inny)\n- b\n- c\n"),
                    put("Notatki/Inny.md", b"inny\n"),
                ],
            );
        }
        None::<HttpResponse>
    })));
    let report = nb.commit("Po kolei", &[]);
    assert!(
        !report.failed(),
        "{} {}",
        report.error.message,
        report.refused
    );
    assert_eq!(github.count("PATCH", "/git/refs/heads/main", ""), 2);
    assert_eq!(
        github
            .file(REPO, "main", "Notatki/Lista.md")
            .expect("a file"),
        b"- A (inny)\n- b\n- c\n- d (tutaj)\n"
    );
    assert_eq!(nb.read("Inny.md"), b"inny\n");
    assert_eq!(report.pull.merged, 1);
    assert!(nb.changes().is_empty());
}

#[test]
fn propose_from_fork() {
    let github = FakeGitHub::new();
    github.create_repo(
        "janusz-bit",
        "brulion",
        &[
            (
                "src/app/shell/guide/pl/Witaj.md",
                "# Witaj\n\nTo jest dokumentacja.\n".as_bytes(),
            ),
            (
                "src/app/shell/guide/pl/Synchronizacja.md",
                "# Synchronizacja\n".as_bytes(),
            ),
            ("src/main.cpp", b"int main() {}\n"),
        ],
    );
    github.set_fork_delay(2);
    let nb = Notebook::with(
        &github,
        "src/app/shell/guide/pl",
        true,
        "janusz-bit/brulion",
    );
    assert!(!nb.pull().failed());
    assert_eq!(nb.files(), list(&["Synchronizacja.md", "Witaj.md"]));
    nb.write(
        "Witaj.md",
        "# Witaj\n\nTo jest dokumentacja Brulionu.\n".as_bytes(),
    );

    // The token may not push there: a commit is refused, a proposal goes through a fork.
    assert_eq!(nb.commit("Nie wolno", &[]).refused, "read-only");
    assert!(nb.sync.repository().is_some());
    assert!(!nb.sync.repository().expect("a repository").can_push);
    let report = nb.propose("Popraw zdanie powitalne", "Dopisane słowo „Brulionu”.");
    assert!(
        !report.failed(),
        "{} {}",
        report.error.message,
        report.refused
    );
    assert!(report.forked);
    let proposal = report.proposal.clone().expect("a proposal");
    assert_eq!(proposal.number, 1);
    assert_eq!(proposal.state, "open");
    assert_eq!(proposal.head.full_name(), "jan/brulion");
    assert_eq!(proposal.branch, "brulion/20261108-100000");
    assert_eq!(
        proposal.url.to_display_string(),
        "https://github.com/janusz-bit/brulion/pull/1"
    );
    let pulls = github.pull_requests();
    assert_eq!(pulls.len(), 1);
    assert_eq!(pulls[0].head, "jan:brulion/20261108-100000");
    assert_eq!(pulls[0].base, "main");
    assert_eq!(pulls[0].title, "Popraw zdanie powitalne");
    assert_eq!(pulls[0].body, "Dopisane słowo „Brulionu”.");
    let text = |full: &str, branch: &str| {
        String::from_utf8_lossy(
            &github
                .file(full, branch, "src/app/shell/guide/pl/Witaj.md")
                .expect("a file"),
        )
        .into_owned()
    };
    assert!(text("jan/brulion", "brulion/20261108-100000").contains("Brulionu"));
    // The repository itself is untouched; the change stays a change here, marked proposed.
    assert!(!text("janusz-bit/brulion", "main").contains("Brulionu"));
    let changes = nb.sync.local_changes();
    assert_eq!(changes.len(), 1);
    assert!(changes[0].proposed);

    // Proposing again updates the same pull request: one more commit on its branch.
    let first = proposal.commit.clone();
    nb.write(
        "Synchronizacja.md",
        "# Synchronizacja\n\nSyncthing albo Nextcloud.\n".as_bytes(),
    );
    nb.advance(60);
    let update = nb.propose("Dopisz sposoby synchronizacji", "");
    assert!(
        !update.failed(),
        "{} {}",
        update.error.message,
        update.refused
    );
    assert_eq!(github.pull_requests().len(), 1);
    let updated = update.proposal.clone().expect("a proposal");
    assert_eq!(updated.number, 1);
    assert_eq!(
        github.head("jan/brulion", "brulion/20261108-100000"),
        update.commit
    );
    assert_eq!(github.parents_of(&update.commit), vec![first]);
    assert_eq!(updated.files.len(), 2);
    assert!(text("jan/brulion", "brulion/20261108-100000").contains("Brulionu"));
    for change in nb.sync.local_changes() {
        assert!(change.proposed);
    }

    // Merged on GitHub: the next pull brings the same text, the proposal is told merged.
    github.merge(1);
    let merged = nb.pull();
    assert!(!merged.failed());
    assert_eq!(merged.proposal.expect("a proposal").state, "merged");
    assert_eq!(nb.sync.proposal().expect("a proposal").state, "merged");
    assert!(nb.changes().is_empty());

    // A new change after a merged proposal: a new pull request.
    nb.write("Witaj.md", "# Witaj!\n".as_bytes());
    nb.advance(60);
    let second = nb.propose("Wykrzyknik", "");
    assert!(
        !second.failed(),
        "{} {}",
        second.error.message,
        second.refused
    );
    let second_proposal = second.proposal.expect("a proposal");
    assert_eq!(second_proposal.number, 2);
    assert_eq!(second_proposal.branch, "brulion/20261108-100200");
    assert_eq!(github.pull_requests().len(), 2);
}

#[test]
fn propose_in_own_repository() {
    let github = FakeGitHub::new();
    make_repo(&github, &[("Plan.md", b"plan\n".to_vec())]);
    let nb = Notebook::new(&github, "");
    assert!(!nb.pull().failed());
    nb.write("Plan.md", b"plan B\n");
    let report = nb.propose("Plan B", "");
    assert!(
        !report.failed(),
        "{} {}",
        report.error.message,
        report.refused
    );
    assert!(!report.forked);
    assert_eq!(report.proposal.expect("a proposal").head.full_name(), REPO);
    assert_eq!(github.pull_requests()[0].head, "brulion/20261108-100000");
    assert_eq!(
        github
            .file(REPO, "brulion/20261108-100000", "Plan.md")
            .expect("a file"),
        b"plan B\n"
    );
    assert_eq!(
        github.file(REPO, "main", "Plan.md").expect("a file"),
        b"plan\n"
    );
    assert_eq!(github.count("POST", "/forks", ""), 0);
}

#[test]
fn empty_repository() {
    let github = FakeGitHub::new();
    github.create_repo("jan", "notatki", &[]); // created on GitHub without a README
    let nb = Notebook::new(&github, "");
    nb.write("Dziennik/2026-11-08.md", "- dziś\n".as_bytes());
    nb.write("Witaj.md", b"# Witaj\n");
    nb.write("obrazek.png", b"\x89PNG\r\n\x1a\n");
    let pull = nb.pull();
    assert!(!pull.failed(), "{} {}", pull.error.message, pull.refused);
    assert!(pull.empty_repository);
    assert_eq!(nb.changes().len(), 3);
    let report = nb.commit("Pierwsze notatki", &[]);
    assert!(
        !report.failed(),
        "{} {}",
        report.error.message,
        report.refused
    );
    assert_eq!(github.count("PUT", "/contents/", ""), 1);
    let names: Vec<String> = github.files(REPO, "main").keys().cloned().collect();
    assert_eq!(
        names,
        list(&["Dziennik/2026-11-08.md", "Witaj.md", "obrazek.png"])
    );
    assert_eq!(report.committed.len(), 3);
    assert!(nb.changes().is_empty());
    assert!(nb.pull().up_to_date || nb.changes().is_empty());
}

#[test]
fn lfs_pointers_left_out() {
    let pointer: &[u8] = b"version https://git-lfs.github.com/spec/v1\n\
oid sha256:4d7a214614ab2935c943f9e0ff69d22eadbb8f32b1258daaa5e2ca24d17e2393\n\
size 104857600\n";
    let github = FakeGitHub::new();
    make_repo(
        &github,
        &[
            ("Notatki/film.mp4", pointer.to_vec()),
            ("Notatki/Opis.md", b"film\n".to_vec()),
        ],
    );
    let nb = Notebook::new(&github, "Notatki");
    let report = nb.pull();
    assert!(!report.failed());
    assert_eq!(report.downloaded, 1);
    assert!(!nb.has("film.mp4"));
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.skipped[0].code, "lfs");
    assert!(nb.changes().is_empty()); // and never removed by a commit
    github.push(REPO, "main", &[put("Notatki/Opis.md", b"film, 100 MB\n")]);
    github.clear_log();
    let again = nb.pull();
    assert!(!again.failed());
    assert_eq!(github.count("GET", "/git/blobs/", ""), 1); // the pointer is not fetched again
    nb.write("Opis.md", b"film, 100 MB, w LFS\n");
    assert!(!nb.commit("Opis", &[]).failed());
    assert_eq!(
        github
            .file(REPO, "main", "Notatki/film.mp4")
            .expect("a file"),
        pointer
    );
}

#[test]
fn remote_empty_refused() {
    let github = FakeGitHub::new();
    make_repo(
        &github,
        &[
            ("Notatki/A.md", b"a\n".to_vec()),
            ("Notatki/B.md", b"b\n".to_vec()),
            ("inne.md", b"x\n".to_vec()),
        ],
    );
    let nb = Notebook::new(&github, "Notatki");
    assert!(!nb.pull().failed());
    github.push(REPO, "main", &[del("Notatki/A.md"), del("Notatki/B.md")]);
    let report = nb.pull();
    assert_eq!(report.refused, "remote-empty");
    assert!(nb.has("A.md"));
    assert!(nb.has("B.md"));
}

#[test]
fn corrupt_download_not_written() {
    let github = FakeGitHub::new();
    make_repo(
        &github,
        &[
            ("Notatki/A.md", b"a\n".to_vec()),
            ("Notatki/B.md", b"b\n".to_vec()),
        ],
    );
    github.corrupt(&blob_sha(b"b\n"), b"<html>proxy error</html>");
    let nb = Notebook::new(&github, "Notatki");
    let report = nb.pull();
    assert!(!report.failed());
    assert_eq!(report.downloaded, 1);
    assert_eq!(report.errors.len(), 1);
    assert_eq!(report.errors[0].code, "integrity");
    assert!(!nb.has("B.md"));
    // Not complete: the next pull compares again though the branch did not move.
    github.clear_corrupt();
    let again = nb.pull();
    assert!(!again.failed());
    assert!(!again.up_to_date);
    assert_eq!(again.downloaded, 1);
    assert_eq!(nb.read("B.md"), b"b\n");
    // A commit is refused while a pull could not bring every file up to date.
    github.corrupt(&blob_sha(b"c\n"), b"x");
    github.push(REPO, "main", &[put("Notatki/C.md", b"c\n")]);
    nb.write("A.md", b"a2\n");
    assert_eq!(nb.commit("A2", &[]).refused, "pull-incomplete");
}

#[test]
fn executable_bit_kept() {
    let github = FakeGitHub::new();
    make_repo(&github, &[("skrypt.sh", b"echo 1\n".to_vec())]);
    github.push_with(REPO, "main", &[], "chmod", &[("skrypt.sh", "100755")]);
    let nb = Notebook::new(&github, "");
    assert!(!nb.pull().failed());
    nb.write("skrypt.sh", b"echo 2\n");
    assert!(!nb.commit("Dwa", &[]).failed());
    assert_eq!(github.mode_of(REPO, "main", "skrypt.sh"), "100755");
    assert_eq!(
        github.file(REPO, "main", "skrypt.sh").expect("a file"),
        b"echo 2\n"
    );
}

#[test]
fn whole_repository() {
    let github = FakeGitHub::new();
    make_repo(&github, &sample_repo());
    let nb = Notebook::new(&github, "");
    let report = nb.pull();
    assert!(!report.failed());
    assert_eq!(
        nb.files(),
        list(&[
            "Notatki/Dziennik/2026-11-07.md",
            "Notatki/Zażółć gęślą.md",
            "Notatki/obrazy/kot.png",
            "README.md",
            "src/main.cpp"
        ])
    );
    assert_eq!(github.count("GET", "/contents", ""), 0); // the root tree comes with the branch
    // Another link: the bookkeeping starts again (nothing removed).
    let mut other = nb.sync.link();
    other.folder = "Notatki".to_owned();
    nb.sync.set_link(&other);
    assert!(!nb.sync.has_pulled());
    assert!(nb.has("README.md"));
}

#[test]
fn guards() {
    let github = FakeGitHub::new();
    make_repo(
        &github,
        &[
            ("Notatki/A.md", b"a\n".to_vec()),
            ("Notatki/B.md", b"b\n".to_vec()),
        ],
    );
    let nb = Notebook::new(&github, "Notatki");
    assert!(!nb.pull().failed());

    // One operation at a time.
    let first: Rc<RefCell<Option<PullReport>>> = Rc::new(RefCell::new(None));
    let second: Rc<RefCell<Option<PullReport>>> = Rc::new(RefCell::new(None));
    let (f, s) = (first.clone(), second.clone());
    nb.sync
        .pull(Box::new(move |report| *f.borrow_mut() = Some(report)));
    nb.sync
        .pull(Box::new(move |report| *s.borrow_mut() = Some(report)));
    assert!(
        nb.lp
            .run_until(|| first.borrow().is_some() && second.borrow().is_some())
    );
    assert_eq!(second.borrow().as_ref().expect("a report").refused, "busy");
    assert!(!first.borrow().as_ref().expect("a report").failed());

    // Every file pulled before gone here (a lost storage): nothing is committed.
    nb.remove("A.md");
    nb.remove("B.md");
    assert_eq!(nb.commit("Pusto", &[]).refused, "local-empty");
    assert!(github.file(REPO, "main", "Notatki/A.md").is_some());

    // A token that may not push: refused before anything is written.
    nb.write("A.md", b"a\n");
    nb.write("B.md", b"b\n");
    github.with_repo(REPO, |r| r.owner = "ktos".to_owned());
    nb.write("C.md", b"c\n");
    assert_eq!(nb.commit("Nie moje", &[]).refused, "read-only");

    // A wrong token: the pull says so.
    let client = nb.github.clone().expect("GitHub's client");
    client.set_token("ghp_wrong");
    assert_eq!(nb.pull().error.code, ErrorCode::Auth);

    // Cancelled while GitHub does not answer.
    client.set_token(&github.token());
    github.clear_log();
    github.stall_next();
    let cancelled: Rc<RefCell<Option<PullReport>>> = Rc::new(RefCell::new(None));
    let c = cancelled.clone();
    nb.sync
        .pull(Box::new(move |report| *c.borrow_mut() = Some(report)));
    assert!(nb.lp.run_until(|| !github.requests().is_empty()));
    assert!(cancelled.borrow().is_none());
    nb.sync.cancel();
    assert!(nb.lp.run_until(|| cancelled.borrow().is_some()));
    assert_eq!(
        cancelled.borrow().as_ref().expect("a report").error.code,
        ErrorCode::Cancelled
    );
    assert!(!nb.sync.busy());
}

#[test]
fn note_history() {
    // A note's versions from the repository's commits that changed it (newest first, the
    // folder's path in the repository), and its text at one of them — read back as the tree has
    // it.
    let github = FakeGitHub::new();
    make_repo(&github, &sample_repo());
    let nb = Notebook::new(&github, "Notatki");
    assert!(!nb.pull().failed());
    let first = sha_of_head(&github);
    nb.write(
        "Zażółć gęślą.md",
        "# Zażółć gęślą jaźń\n\n- druga wersja\n".as_bytes(),
    );
    assert!(!nb.commit("Druga wersja\n\nOpis zmian", &[]).failed());
    let second = sha_of_head(&github);
    nb.write("Pomysły.md", b"- inny plik\n"); // (another file's commit: not in this note's history)
    assert!(!nb.commit("Inny plik", &[]).failed());
    nb.write(
        "Zażółć gęślą.md",
        "# Zażółć gęślą jaźń\n\n- trzecia wersja\n".as_bytes(),
    );
    assert!(!nb.commit("Trzecia wersja", &[]).failed());
    let third = sha_of_head(&github);

    let (error, commits) = nb.history("Zażółć gęślą.md", 30);
    assert!(!error.is_error(), "{}", error.message);
    assert_eq!(commits.len(), 3);
    assert_eq!(commits[0].sha, third);
    assert_eq!(commits[0].message, "Trzecia wersja");
    assert_eq!(commits[1].sha, second);
    assert_eq!(commits[1].message, "Druga wersja"); // (the first line)
    assert_eq!(commits[2].sha, first);
    assert_eq!(commits[1].author, "Ala Żółwińska");
    assert!(commits[0].when_ms.is_some() && commits[1].when_ms.is_some());
    assert!(commits[0].when_ms > commits[1].when_ms);
    assert!(github.count("GET", "/commits", "") >= 1);
    // At most `limit`.
    assert_eq!(nb.history("Zażółć gęślą.md", 2).1.len(), 2);

    let (read_error, text) = nb.version_at("Zażółć gęślą.md", &second);
    assert!(!read_error.is_error(), "{}", read_error.message);
    assert_eq!(text, "# Zażółć gęślą jaźń\n\n- druga wersja\n".as_bytes());
    assert_eq!(
        nb.version_at("Zażółć gęślą.md", &first).1,
        "# Zażółć gęślą jaźń\n\n- pierwsza\n- druga\n- trzecia\n".as_bytes()
    );
    // A note not in that commit, an id that is none: refused.
    assert_eq!(
        nb.version_at("Pomysły.md", &first).0.code,
        ErrorCode::NotFound
    );
    assert!(nb.version_at("Zażółć gęślą.md", "nie-sha").0.is_error());
    // A note that was never committed: no versions.
    nb.write("Nowa.md", b"- nowa\n");
    assert!(nb.history("Nowa.md", 30).1.is_empty());
}

#[test]
fn commit_through_a_host_without_trees() {
    // A host that writes no trees: the changes go as one commit_files() — added, changed (binary
    // too) and deleted files, the branch moved meanwhile pulled again first —; proposals
    // refused.
    let github = FakeGitHub::new();
    make_repo(&github, &sample_repo());
    let mut nb = Notebook::new(&github, "Notatki");
    let host = FilesOnlyHost::new(&github, &nb.lp);
    host.set_token(&github.token());
    let client: Rc<dyn RepoHost> = host.clone();
    nb.relink(client, "Notatki");
    assert!(!nb.pull().failed());
    let before = sha_of_head(&github);
    nb.write(
        "Zażółć gęślą.md",
        "# Zażółć gęślą jaźń\n\n- zmienione\n".as_bytes(),
    );
    nb.write("obrazy/pies.png", b"\x89PNG\r\n\x1a\n\x01\x02");
    nb.remove("Dziennik/2026-11-07.md");
    let report = nb.commit("Bez drzew", &[]);
    assert!(
        !report.failed(),
        "{} {}",
        report.error.message,
        report.refused
    );
    assert_eq!(host.commit_files_calls.get(), 1);
    assert_eq!(report.committed.len(), 3);
    let after = sha_of_head(&github);
    assert_eq!(report.commit, after);
    assert_eq!(github.parents_of(&after), vec![before]);
    assert!(
        String::from_utf8_lossy(
            &github
                .file(REPO, "main", "Notatki/Zażółć gęślą.md")
                .expect("a file")
        )
        .contains("zmienione")
    );
    assert_eq!(
        github
            .file(REPO, "main", "Notatki/obrazy/pies.png")
            .expect("a file"),
        b"\x89PNG\r\n\x1a\n\x01\x02"
    );
    assert!(
        github
            .file(REPO, "main", "Notatki/Dziennik/2026-11-07.md")
            .is_none()
    );
    assert!(nb.changes().is_empty());
    assert_eq!(nb.sync.head_commit(), after);
    // The branch moved meanwhile: pulled first, then committed on top.
    github.push(REPO, "main", &[put("Notatki/Z boku.md", b"- z boku\n")]);
    nb.write("Pomysły.md", b"- nowy\n");
    let again = nb.commit("Po zmianie z boku", &[]);
    assert!(!again.failed(), "{} {}", again.error.message, again.refused);
    assert_eq!(
        github
            .file(REPO, "main", "Notatki/Pomysły.md")
            .expect("a file"),
        b"- nowy\n"
    );
    assert!(nb.has("Z boku.md"));
    // A proposal needs a host that writes trees.
    nb.write("Pomysły.md", b"- inny\n");
    assert_eq!(nb.propose("Propozycja", "").refused, "unsupported");
}

const HOST_KINDS: [(&str, &str); 2] = [
    ("forgejo", "POST repos/jan/notatki/contents"),
    ("gitlab", "POST projects/jan/notatki/repository/commits"),
];

#[test]
fn other_host_notebook() {
    // A notebook in a Forgejo repository (Codeberg) or a GitLab project: pulled through its API
    // (GitLab's tree page by page), changes committed as one commit of files, a file changed
    // there meanwhile pulled first, a note's history, no proposals.
    for (kind, commit_call) in HOST_KINDS {
        let github = FakeGitHub::new();
        make_repo(&github, &sample_repo());
        let mut nb = Notebook::new(&github, "Notatki");
        let host = OtherHost::new(kind, &nb.lp, &github);
        host.link(&mut nb, "Notatki");
        let first = nb.pull();
        assert!(!first.failed(), "{kind}: {}", first.error.message);
        assert_eq!(
            nb.files(),
            list(&[
                "Dziennik/2026-11-07.md",
                "Zażółć gęślą.md",
                "obrazy/kot.png"
            ]),
            "{kind}"
        );
        assert_eq!(
            nb.read("Zażółć gęślą.md"),
            "# Zażółć gęślą jaźń\n\n- pierwsza\n- druga\n- trzecia\n".as_bytes(),
            "{kind}"
        );
        assert_eq!(
            nb.read("obrazy/kot.png"),
            b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR",
            "{kind}"
        );
        assert!(nb.changes().is_empty(), "{kind}");
        if let Some(gitlab) = &host.gitlab {
            assert_eq!(gitlab.token(), "host-token");
        }

        nb.write(
            "Zażółć gęślą.md",
            "# Zażółć gęślą jaźń\n\n- stamtąd\n".as_bytes(),
        );
        nb.write("Nowa.md", b"- nowa\n");
        nb.remove("Dziennik/2026-11-07.md");
        let report = nb.commit("Zmiany stamtąd", &[]);
        assert!(
            !report.failed(),
            "{kind}: {} {}",
            report.error.message,
            report.refused
        );
        assert_eq!(report.committed.len(), 3, "{kind}");
        assert!(
            String::from_utf8_lossy(
                &github
                    .file(REPO, "main", "Notatki/Zażółć gęślą.md")
                    .expect("a file")
            )
            .contains("stamtąd"),
            "{kind}"
        );
        assert_eq!(
            github
                .file(REPO, "main", "Notatki/Nowa.md")
                .expect("a file"),
            b"- nowa\n"
        );
        assert!(
            github
                .file(REPO, "main", "Notatki/Dziennik/2026-11-07.md")
                .is_none()
        );
        assert_eq!(
            github.message_of(&sha_of_head(&github)),
            "Zmiany stamtąd",
            "{kind}"
        );
        assert!(
            host.log().iter().any(|l| l == commit_call),
            "{kind}: {:?}",
            host.log()
        );
        assert!(nb.changes().is_empty(), "{kind}");
        assert!(!nb.pull().failed(), "{kind}");
        assert!(nb.changes().is_empty(), "{kind}");

        // Changed there meanwhile: pulled (and merged) first, then committed.
        github.push(REPO, "main", &[put("Notatki/Nowa.md", b"- nowa\n- tam\n")]);
        nb.write("Inna.md", b"- inna\n");
        let again = nb.commit("Po zmianie tam", &[]);
        assert!(
            !again.failed(),
            "{kind}: {} {}",
            again.error.message,
            again.refused
        );
        assert_eq!(nb.read("Nowa.md"), b"- nowa\n- tam\n", "{kind}");
        assert_eq!(
            github
                .file(REPO, "main", "Notatki/Inna.md")
                .expect("a file"),
            b"- inna\n"
        );

        // A note's history there; no proposals.
        let (error, commits) = nb.history("Nowa.md", 30);
        assert!(!error.is_error(), "{kind}: {}", error.message);
        assert_eq!(commits.len(), 2, "{kind}");
        assert_eq!(
            nb.version_at("Nowa.md", &commits[1].sha).1,
            b"- nowa\n",
            "{kind}"
        );
        nb.write("Inna.md", b"- zmieniona\n");
        assert_eq!(
            nb.propose("Propozycja", "").refused,
            "unsupported",
            "{kind}"
        );
    }
}

#[test]
fn other_host_empty_repository() {
    // A repository made there without a first commit: told apart from a missing branch, its
    // first file written by the contents API, the others in a commit after it.
    for (kind, _) in HOST_KINDS {
        let github = FakeGitHub::new();
        github.create_repo("jan", "notatki", &[]);
        let mut nb = Notebook::new(&github, "");
        let host = OtherHost::new(kind, &nb.lp, &github);
        host.link(&mut nb, "");
        nb.write("Dziennik/2026-11-08.md", "- dziś\n".as_bytes());
        nb.write("Witaj.md", b"# Witaj\n");
        let pull = nb.pull();
        assert!(
            !pull.failed(),
            "{kind}: {} {}",
            pull.error.message,
            pull.refused
        );
        assert!(pull.empty_repository, "{kind}");
        let report = nb.commit("Pierwsze notatki", &[]);
        assert!(
            !report.failed(),
            "{kind}: {} {}",
            report.error.message,
            report.refused
        );
        let names: Vec<String> = github.files(REPO, "main").keys().cloned().collect();
        assert_eq!(
            names,
            list(&["Dziennik/2026-11-08.md", "Witaj.md"]),
            "{kind}"
        );
        assert!(nb.changes().is_empty(), "{kind}");

        // A branch that is not there (the repository has commits): NotFound, not empty.
        let repo = RepoId::new("jan", "notatki");
        let (error, _) = wait_for(&nb.lp, |done: Done<BranchHead>| {
            host.client
                .branch(&repo, "nie-ma", "", Box::new(move |e, h, _| done(e, h)));
        });
        assert_eq!(error.code, ErrorCode::NotFound, "{kind}");
    }
}

#[test]
fn other_host_calls() {
    // The signed-in user, branch names by prefix, and what such a host does not have.
    for (kind, _) in HOST_KINDS {
        let github = FakeGitHub::new();
        make_repo(&github, &sample_repo());
        github.push(REPO, "brulion/telefon", &[put("Notatki/x.md", b"x\n")]);
        github.push(REPO, "inna", &[put("Notatki/y.md", b"y\n")]);
        let nb = Notebook::new(&github, "Notatki");
        let host = OtherHost::new(kind, &nb.lp, &github);
        let repo = RepoId::new("jan", "notatki");
        let (user_error, user) = wait_for(&nb.lp, |done| host.client.user(done));
        assert!(!user_error.is_error(), "{kind}: {}", user_error.message);
        assert_eq!(user.login, "jan", "{kind}");
        let (names_error, names) = wait_for(&nb.lp, |done| {
            host.client.branch_names(&repo, "brulion/", done)
        });
        assert!(!names_error.is_error(), "{kind}");
        assert_eq!(names, list(&["brulion/telefon"]), "{kind}");
        let (repo_error, info) = wait_for(&nb.lp, |done| host.client.repository(&repo, done));
        assert!(!repo_error.is_error(), "{kind}");
        assert_eq!(info.default_branch, "main", "{kind}");
        assert_eq!(info.id.owner, "jan", "{kind}");
        assert_eq!(info.id.name, "notatki", "{kind}");
        assert!(info.permissions_known, "{kind}");
        assert!(info.can_push, "{kind}");
        assert!(!info.empty, "{kind}");
        let (fork_error, _) = wait_for(&nb.lp, |done| host.client.create_fork(&repo, done));
        assert_eq!(fork_error.code, ErrorCode::Validation, "{kind}");
        let (blob_error, _) = wait_for(&nb.lp, |done| host.client.create_blob(&repo, b"x", done));
        assert_eq!(blob_error.code, ErrorCode::Validation, "{kind}");
        assert!(!host.client.writes_trees(), "{kind}");

        // A folder that is not there.
        let head = sha_of_head(&github);
        let (folder_error, _) = wait_for(&nb.lp, |done| {
            host.client.folder(&repo, "Nie ma", &head, done)
        });
        assert_eq!(folder_error.code, ErrorCode::NotFound, "{kind}");

        // A commit on a head that moved on: refused before anything is written; a file made
        // there meanwhile (created here too) refused the same way.
        let change = FileChange {
            path: "Notatki/Zażółć gęślą.md".to_owned(),
            bytes: b"- tutaj\n".to_vec(),
            removed: false,
            mode: "100644".to_owned(),
            base: String::new(),
        };
        let zeros = "0".repeat(40);
        let (moved_error, _) = wait_for(&nb.lp, |done| {
            host.client.commit_files(
                &repo,
                "main",
                &zeros,
                std::slice::from_ref(&change),
                "Stara głowa",
                done,
            );
        });
        assert_eq!(moved_error.code, ErrorCode::NotFastForward, "{kind}");
        let (stale_error, _) = wait_for(&nb.lp, |done| {
            host.client.commit_files(
                &repo,
                "main",
                &head,
                std::slice::from_ref(&change),
                "Już jest",
                done,
            );
        });
        assert_eq!(stale_error.code, ErrorCode::NotFastForward, "{kind}");
        assert_eq!(sha_of_head(&github), head, "{kind}");

        // Without a token: none sent, none claimed.
        host.client.set_token("");
        assert!(!host.client.has_token(), "{kind}");
    }
}

/// `refresh_proposal`'s answer.
fn refresh(nb: &Notebook) -> (GitHubError, Option<Proposal>) {
    let out: Rc<RefCell<Option<(GitHubError, Option<Proposal>)>>> = Rc::new(RefCell::new(None));
    let o = out.clone();
    nb.sync.refresh_proposal(Box::new(move |error, proposal| {
        *o.borrow_mut() = Some((error, proposal));
    }));
    assert!(nb.lp.run_until(|| out.borrow().is_some()));
    out.borrow_mut().take().expect("an answer")
}

#[test]
fn refresh_proposal_tells_the_state() {
    // (No C++ test: what GitHub says of the pull request, asked on its own.)
    let github = FakeGitHub::new();
    make_repo(&github, &[("Plan.md", b"plan\n".to_vec())]);
    let nb = Notebook::new(&github, "");
    let (error, proposal) = refresh(&nb);
    assert!(!error.is_error());
    assert!(proposal.is_none());
    assert!(!nb.pull().failed());
    nb.write("Plan.md", b"plan B\n");
    let report = nb.propose("Plan B", "");
    assert!(
        !report.failed(),
        "{} {}",
        report.error.message,
        report.refused
    );
    let (_, open) = refresh(&nb);
    assert_eq!(open.expect("a proposal").state, "open");
    github.merge(1);
    let (error, merged) = refresh(&nb);
    assert!(!error.is_error());
    assert_eq!(merged.expect("a proposal").state, "merged");
    assert_eq!(nb.sync.proposal().expect("a proposal").state, "merged");
    assert!(!nb.sync.busy());
    nb.sync.forget_proposal();
    assert!(nb.sync.proposal().is_none());
}

#[test]
fn an_unlinked_notebook_refuses() {
    let github = FakeGitHub::new();
    make_repo(&github, &[("Plan.md", b"plan\n".to_vec())]);
    let nb = Notebook::new(&github, "");
    nb.sync.set_link(&RepoLink::default());
    let report = nb.pull();
    assert_eq!(report.refused, "not-linked");
    assert!(report.failed());
    assert_eq!(nb.commit("Nic", &[]).refused, "not-linked");
    // The calls beside an operation answer at once.
    let (error, commits) = nb.history("Plan.md", 30);
    assert_eq!(error.code, ErrorCode::NotFound);
    assert!(commits.is_empty());
    let (error, _) = nb.version_at("Plan.md", &"a".repeat(40));
    assert_eq!(error.code, ErrorCode::Validation);
    assert_eq!(github.requests().len(), 0);
}

#[test]
fn forgejo_pull_pages_a_large_tree() {
    // Forgejo and Gitea list a recursive tree 1000 entries a page (`[api]
    // DEFAULT_GIT_TREES_PER_PAGE`), `truncated` while pages follow: a notebook of more files is
    // pulled page by page, not refused as too large.
    let github = FakeGitHub::new();
    let mut files: Vec<(String, Bytes)> = (0..2496)
        .map(|i| {
            (
                format!("Notatki/notatka-{i:04}.md"),
                format!("- {i}\n").into_bytes(),
            )
        })
        .collect();
    files.push((
        "Notatki/zażółć.md".to_owned(),
        "# Zażółć gęślą jaźń\n".as_bytes().to_vec(),
    ));
    files.push((
        "Notatki/Gęślą jaźń/ąćęłńóśźż.md".to_owned(),
        "- ąćęłńóśźż\n".as_bytes().to_vec(),
    ));
    let borrowed: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(p, b)| (p.as_str(), b.as_slice()))
        .collect();
    github.create_repo("jan", "notatki", &borrowed);
    let mut nb = Notebook::new(&github, "Notatki");
    let host = OtherHost::new("forgejo", &nb.lp, &github);
    // 2498 files and 2 folders: pages of 1000, 1000 and 500 entries.
    host.forgejo
        .as_ref()
        .expect("forgejo")
        .tree_page_size
        .set(1000);
    host.link(&mut nb, "Notatki");

    let report = nb.pull();
    assert!(
        !report.failed(),
        "{:?}: {} {}",
        report.error.code,
        report.error.message,
        report.refused
    );
    assert_eq!(report.downloaded, 2498);
    let got = nb.files();
    assert_eq!(got.len(), 2498);
    let mut want: Vec<String> = files
        .iter()
        .map(|(p, _)| p.strip_prefix("Notatki/").expect("inside").to_owned())
        .collect();
    want.sort_by(|a, b| brulion_util::strings::utf16_cmp(a, b));
    assert_eq!(got, want);
    assert_eq!(nb.read("zażółć.md"), "# Zażółć gęślą jaźń\n".as_bytes());
    assert_eq!(
        nb.read("Gęślą jaźń/ąćęłńóśźż.md"),
        "- ąćęłńóśźż\n".as_bytes()
    );
    let pages = host
        .log()
        .iter()
        .filter(|l| l.starts_with("GET repos/jan/notatki/git/trees/"))
        .count();
    assert_eq!(pages, 3, "{:?}", host.log());
    assert!(nb.changes().is_empty());
}

#[test]
fn pull_preserves_existing_note_edited_during_download() {
    let github = FakeGitHub::new();
    let base = "# Zażółć gęślą jaźń\n\n- pierwsza\n- druga\n- trzecia\n";
    let remote = "# Zażółć gęślą jaźń\n\n- pierwsza\n- druga\n- trzecia\n- z GitHuba ąćęłńóśźż\n";
    let local_edit = "# Zażółć gęślą jaźń\n\n- pierwsza (lokalnie ąćęłńóśźż)\n- druga\n- trzecia\n";
    make_repo(
        &github,
        &[("Notatki/Zażółć gęślą.md", base.as_bytes().to_vec())],
    );
    let nb = Notebook::new(&github, "Notatki");
    assert!(!nb.pull().failed());

    github.push(
        REPO,
        "main",
        &[put("Notatki/Zażółć gęślą.md", remote.as_bytes())],
    );

    let edited = Rc::new(Cell::new(false));
    let fired = edited.clone();
    let fs = nb.fs.clone();
    let local_bytes = local_edit.as_bytes().to_vec();
    github.set_hook(Some(Rc::new(move |request: &HttpRequest, _: &Logged| {
        if request.method == "GET" && request.url.contains("/git/blobs/") && !fired.get() {
            fired.set(true);
            assert!(fs.write_file(
                &format!("{}/Zażółć gęślą.md", common::ROOT),
                &local_bytes,
                None,
            ));
        }
        None::<HttpResponse>
    })));

    let first = nb.pull();
    github.set_hook(None);
    assert!(edited.get(), "hook did not fire on /git/blobs/");
    assert_eq!(first.downloaded, 0, "must not overwrite local edit");
    assert!(
        first
            .errors
            .iter()
            .any(|e| e.path == "Zażółć gęślą.md" && e.code == "changed-meanwhile"),
        "expected changed-meanwhile, got {:?}",
        first.errors
    );
    assert_eq!(
        nb.fs
            .file(&format!("{}/Zażółć gęślą.md", common::ROOT))
            .expect("local file"),
        local_edit.as_bytes()
    );

    // Next pull (without watcher or rescan) merges both edits cleanly.
    let second = nb.pull();
    assert!(!second.failed(), "{:?}", second.errors);
    assert_eq!(second.merged, 1);
    assert_eq!(
        nb.fs
            .file(&format!("{}/Zażółć gęślą.md", common::ROOT))
            .expect("merged file"),
        "# Zażółć gęślą jaźń\n\n- pierwsza (lokalnie ąćęłńóśźż)\n- druga\n- trzecia\n- z GitHuba ąćęłńóśźż\n"
            .as_bytes()
    );
}

#[test]
fn pull_preserves_new_local_note_created_during_download() {
    let github = FakeGitHub::new();
    make_repo(&github, &sample_repo());
    let nb = Notebook::new(&github, "Notatki");
    assert!(!nb.pull().failed());

    let remote_new = "# 2026-12-29\n\n- z GitHuba ąćęłńóśźż\n";
    let local_new = "# 2026-12-29\n\n- lokalny wpis ąćęłńóśźż\n";
    github.push(
        REPO,
        "main",
        &[put("Notatki/Dziennik/2026-12-29.md", remote_new.as_bytes())],
    );

    let created = Rc::new(Cell::new(false));
    let fired = created.clone();
    let fs = nb.fs.clone();
    let local_bytes = local_new.as_bytes().to_vec();
    github.set_hook(Some(Rc::new(move |request: &HttpRequest, _: &Logged| {
        if request.method == "GET" && request.url.contains("/git/blobs/") && !fired.get() {
            fired.set(true);
            assert!(fs.write_file(
                &format!("{}/Dziennik/2026-12-29.md", common::ROOT),
                &local_bytes,
                None,
            ));
        }
        None::<HttpResponse>
    })));

    let first = nb.pull();
    github.set_hook(None);
    assert!(created.get(), "hook did not fire on /git/blobs/");
    assert_eq!(first.downloaded, 0, "must not overwrite new local note");
    assert!(
        first
            .errors
            .iter()
            .any(|e| e.path == "Dziennik/2026-12-29.md" && e.code == "changed-meanwhile"),
        "expected changed-meanwhile, got {:?}",
        first.errors
    );
    assert_eq!(
        nb.fs
            .file(&format!("{}/Dziennik/2026-12-29.md", common::ROOT))
            .expect("local file"),
        local_new.as_bytes()
    );

    // Next pull (without watcher or rescan) keeps local note and saves GitHub's version beside it.
    let second = nb.pull();
    assert!(!second.failed(), "{:?}", second.errors);
    assert_eq!(second.conflicts, list(&["Dziennik/2026-12-29.md"]));
    assert_eq!(second.conflict_copies.len(), 1);
    assert_eq!(
        nb.fs
            .file(&format!("{}/Dziennik/2026-12-29.md", common::ROOT))
            .expect("local file"),
        local_new.as_bytes()
    );
    let copy_path = &second.conflict_copies[0];
    assert_eq!(
        parse_brulion_conflict(copy_path)
            .expect("parsed conflict copy")
            .original,
        "Dziennik/2026-12-29.md"
    );
    assert_eq!(nb.read(copy_path), remote_new.as_bytes());
}

#[test]
fn pull_preserves_existing_note_edited_with_same_stamp_during_download() {
    let github = FakeGitHub::new();
    let base = "aaa-ąćęłńóśźż\n";
    let remote = "bbb-ąćęłńóśźż\n";
    let local_edit = "ccc-ąćęłńóśźż\n";
    assert_eq!(base.len(), local_edit.len());
    make_repo(&github, &[("Notatki/Znak.md", base.as_bytes().to_vec())]);
    let nb = Notebook::new(&github, "Notatki");
    assert!(!nb.pull().failed());

    github.push(REPO, "main", &[put("Notatki/Znak.md", remote.as_bytes())]);

    let edited = Rc::new(Cell::new(false));
    let fired = edited.clone();
    let fs = nb.fs.clone();
    let local_bytes = local_edit.as_bytes().to_vec();
    github.set_hook(Some(Rc::new(move |request: &HttpRequest, _: &Logged| {
        if request.method == "GET" && request.url.contains("/git/blobs/") && !fired.get() {
            fired.set(true);
            assert!(fs.rewrite_keeping_stamp(&format!("{}/Znak.md", common::ROOT), &local_bytes,));
        }
        None::<HttpResponse>
    })));

    let first = nb.pull();
    github.set_hook(None);
    assert!(edited.get(), "hook did not fire on /git/blobs/");
    assert_eq!(first.downloaded, 0, "must not overwrite same-stamp edit");
    assert!(
        first
            .errors
            .iter()
            .any(|e| e.path == "Znak.md" && e.code == "changed-meanwhile"),
        "expected changed-meanwhile, got {:?}",
        first.errors
    );
    assert_eq!(
        nb.fs
            .file(&format!("{}/Znak.md", common::ROOT))
            .expect("local file"),
        local_edit.as_bytes()
    );

    let second = nb.pull();
    assert!(!second.failed(), "{:?}", second.errors);
    assert_eq!(second.conflicts, list(&["Znak.md"]));
    assert_eq!(
        nb.fs
            .file(&format!("{}/Znak.md", common::ROOT))
            .expect("local file"),
        local_edit.as_bytes()
    );
}

#[test]
fn pull_preserves_note_edited_during_remote_delete() {
    let github = FakeGitHub::new();
    let base = "# Zażółć\n\n- oryginał\n";
    let local_edit = "# Zażółć\n\n- lokalna poprawka ąćęłńóśźż\n";
    make_repo(
        &github,
        &[
            ("Notatki/Druga.md", b"v1\n".to_vec()),
            ("Notatki/Zażółć gęślą.md", base.as_bytes().to_vec()),
        ],
    );
    let nb = Notebook::new(&github, "Notatki");
    nb.sync.set_concurrency(1);
    assert!(!nb.pull().failed());

    // Druga.md sorts before Zażółć gęślą.md, so its blob download finishes before the delete runs.
    github.push(
        REPO,
        "main",
        &[
            put("Notatki/Druga.md", b"v2\n"),
            del("Notatki/Zażółć gęślą.md"),
        ],
    );

    let edited = Rc::new(Cell::new(false));
    let fired = edited.clone();
    let fs = nb.fs.clone();
    let local_bytes = local_edit.as_bytes().to_vec();
    github.set_hook(Some(Rc::new(move |request: &HttpRequest, _: &Logged| {
        if request.method == "GET" && request.url.contains("/git/blobs/") && !fired.get() {
            fired.set(true);
            assert!(fs.write_file(
                &format!("{}/Zażółć gęślą.md", common::ROOT),
                &local_bytes,
                None,
            ));
        }
        None::<HttpResponse>
    })));

    let report = nb.pull();
    github.set_hook(None);
    assert!(edited.get(), "hook did not fire on /git/blobs/");
    assert_eq!(
        report.deleted_local, 0,
        "must not delete locally edited note"
    );
    assert_eq!(report.kept, 1);
    assert_eq!(
        nb.fs
            .file(&format!("{}/Zażółć gęślą.md", common::ROOT))
            .expect("edited note must stay on disk"),
        local_edit.as_bytes()
    );
    assert!(nb.vault.borrow().trash().is_empty());
}

#[test]
fn pull_refuses_rename_when_source_edited_during_download() {
    let github = FakeGitHub::new();
    let original = "treść oryginału ąćęłńóśźż\n";
    let local_edit = "treść zmieniona ąćęłńóśźż\n";
    make_repo(
        &github,
        &[
            ("Notatki/A.md", b"v1\n".to_vec()),
            ("Notatki/Stara.md", original.as_bytes().to_vec()),
        ],
    );
    let nb = Notebook::new(&github, "Notatki");
    nb.sync.set_concurrency(1);
    assert!(!nb.pull().failed());

    // A.md sorts before Nowa.md, so A.md downloads before the rename job runs.
    github.push(
        REPO,
        "main",
        &[
            put("Notatki/A.md", b"v2\n"),
            del("Notatki/Stara.md"),
            put("Notatki/Nowa.md", original.as_bytes()),
        ],
    );

    let edited = Rc::new(Cell::new(false));
    let fired = edited.clone();
    let fs = nb.fs.clone();
    let local_bytes = local_edit.as_bytes().to_vec();
    github.set_hook(Some(Rc::new(move |request: &HttpRequest, _: &Logged| {
        if request.method == "GET" && request.url.contains("/git/blobs/") && !fired.get() {
            fired.set(true);
            assert!(fs.write_file(&format!("{}/Stara.md", common::ROOT), &local_bytes, None));
        }
        None::<HttpResponse>
    })));

    let report = nb.pull();
    github.set_hook(None);
    assert!(edited.get(), "hook did not fire on /git/blobs/");
    assert_eq!(report.renamed, 0, "must not rename locally edited source");
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.path == "Nowa.md" && e.code == "changed-meanwhile"),
        "expected changed-meanwhile, got {:?}",
        report.errors
    );
    assert_eq!(
        nb.fs
            .file(&format!("{}/Stara.md", common::ROOT))
            .expect("source must stay in place"),
        local_edit.as_bytes()
    );
    assert!(nb.fs.file(&format!("{}/Nowa.md", common::ROOT)).is_none());
}

#[test]
fn pull_does_not_overwrite_symlink_created_during_download() {
    let github = FakeGitHub::new();
    make_repo(&github, &sample_repo());
    let nb = Notebook::new(&github, "Notatki");
    assert!(!nb.pull().failed());

    assert!(nb.fs.write_file("/outside/secret.txt", b"tajne\n", None));
    github.push(REPO, "main", &[put("Notatki/Link.md", b"nadpisz mnie\n")]);

    let linked = Rc::new(Cell::new(false));
    let fired = linked.clone();
    let fs = nb.fs.clone();
    github.set_hook(Some(Rc::new(move |request: &HttpRequest, _: &Logged| {
        if request.method == "GET" && request.url.contains("/git/blobs/") && !fired.get() {
            fired.set(true);
            assert!(fs.symlink("/outside/secret.txt", &format!("{}/Link.md", common::ROOT)));
        }
        None::<HttpResponse>
    })));

    let report = nb.pull();
    github.set_hook(None);
    assert!(linked.get(), "hook did not fire on /git/blobs/");
    assert_eq!(report.downloaded, 0, "must not overwrite symlink");
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.path == "Link.md" && e.code == "read-failed"),
        "expected read-failed, got {:?}",
        report.errors
    );
    assert_eq!(
        nb.fs.file("/outside/secret.txt").expect("outside file"),
        b"tajne\n"
    );
}

#[test]
fn pull_refuses_rename_when_target_created_during_download() {
    let github = FakeGitHub::new();
    let original = "treść oryginału ąćęłńóśźż\n";
    let local_target = "nowa lokalna ąćęłńóśźż\n";
    make_repo(
        &github,
        &[
            ("Notatki/A.md", b"v1\n".to_vec()),
            ("Notatki/Stara.md", original.as_bytes().to_vec()),
        ],
    );
    let nb = Notebook::new(&github, "Notatki");
    nb.sync.set_concurrency(1);
    assert!(!nb.pull().failed());

    github.push(
        REPO,
        "main",
        &[
            put("Notatki/A.md", b"v2\n"),
            del("Notatki/Stara.md"),
            put("Notatki/Nowa.md", original.as_bytes()),
        ],
    );

    let created = Rc::new(Cell::new(false));
    let fired = created.clone();
    let fs = nb.fs.clone();
    let target_bytes = local_target.as_bytes().to_vec();
    github.set_hook(Some(Rc::new(move |request: &HttpRequest, _: &Logged| {
        if request.method == "GET" && request.url.contains("/git/blobs/") && !fired.get() {
            fired.set(true);
            assert!(fs.write_file(&format!("{}/Nowa.md", common::ROOT), &target_bytes, None));
        }
        None::<HttpResponse>
    })));

    let report = nb.pull();
    github.set_hook(None);
    assert!(created.get(), "hook did not fire on /git/blobs/");
    assert_eq!(report.renamed, 0, "must not overwrite newly created target");
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.path == "Nowa.md" && e.code == "changed-meanwhile"),
        "expected changed-meanwhile, got {:?}",
        report.errors
    );
    assert_eq!(
        nb.fs
            .file(&format!("{}/Stara.md", common::ROOT))
            .expect("source must stay"),
        original.as_bytes()
    );
    assert_eq!(
        nb.fs
            .file(&format!("{}/Nowa.md", common::ROOT))
            .expect("target must keep local content"),
        local_target.as_bytes()
    );
}

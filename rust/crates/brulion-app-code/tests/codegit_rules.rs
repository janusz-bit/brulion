//! The changes panel's rules without processes (`tst_codegit`'s rows, branch names, turns, main
//! action and reasons, tests/app/gitpanel).

use brulion_app_code::codegit::{
    Checkpoint, FileChange, PanelState, PullRequestState, apply_numstat, branch_name_for,
    change_row, change_rows, file_change_of, row_of, turn_rows, when_text,
};
use brulion_gitcli::{Change, EntryKind, NumstatEntry, StatusEntry};

fn entry(kind: EntryKind, staged: char, unstaged: char, path: &str) -> StatusEntry {
    StatusEntry {
        kind,
        staged,
        unstaged,
        path: path.to_string(),
        ..StatusEntry::default()
    }
}

#[test]
fn rows_of_status_entries() {
    let modified = file_change_of(&entry(EntryKind::Ordinary, 'M', '.', "src/żółw.cpp"));
    assert_eq!(modified.change, Change::Modified);
    assert!(modified.staged && !modified.unstaged);
    assert_eq!((modified.additions, modified.deletions), (-1, -1));
    let both = file_change_of(&entry(EntryKind::Ordinary, 'M', 'M', "a.txt"));
    assert!(both.staged && both.unstaged);
    let untracked = file_change_of(&StatusEntry {
        worktree_mode: 0o100644,
        ..entry(EntryKind::Untracked, '?', '?', "nowy.txt")
    });
    assert_eq!(untracked.change, Change::Untracked);
    assert!(!untracked.staged && untracked.unstaged);
    assert_eq!(untracked.new_mode, 0);
    let conflict = file_change_of(&entry(EntryKind::Unmerged, 'U', 'U', "c.txt"));
    assert_eq!(conflict.change, Change::Conflicted);
}

#[test]
fn names_and_folders_of_the_rows() {
    let row = |path: &str| change_row(&file_change_of(&entry(EntryKind::Ordinary, '.', 'M', path)));
    let nested = row("src/ui/żółw.cpp");
    assert_eq!(
        (nested.name.as_str(), nested.dir.as_str()),
        ("żółw.cpp", "src/ui")
    );
    assert_eq!(nested.status, "modified");
    assert_eq!(nested.letter, "M");
    let top = row("a.txt");
    assert_eq!((top.name.as_str(), top.dir.as_str()), ("a.txt", ""));
    // An untracked folder — a repository inside — comes as "dir/".
    let folder = row("vendor/lib/");
    assert_eq!(
        (
            folder.path.as_str(),
            folder.name.as_str(),
            folder.dir.as_str()
        ),
        ("vendor/lib/", "lib", "vendor")
    );
}

#[test]
fn lines_counted_from_numstat() {
    let mut renamed = file_change_of(&StatusEntry {
        old_path: "stara.txt".to_string(),
        ..entry(EntryKind::Renamed, 'R', '.', "nowa.txt")
    });
    renamed.change = Change::Renamed;
    let mut changes = vec![
        file_change_of(&entry(EntryKind::Ordinary, '.', 'M', "a.txt")),
        renamed,
        file_change_of(&entry(EntryKind::Ordinary, '.', 'M', "logo.png")),
        file_change_of(&entry(EntryKind::Ordinary, '.', 'M', "bez-liczb.txt")),
    ];
    let numstat = [
        NumstatEntry {
            path: "a.txt".to_string(),
            additions: 3,
            deletions: 1,
            ..NumstatEntry::default()
        },
        NumstatEntry {
            path: "stara.txt".to_string(),
            additions: 5,
            deletions: 0,
            ..NumstatEntry::default()
        },
        NumstatEntry {
            path: "logo.png".to_string(),
            binary: true,
            ..NumstatEntry::default()
        },
    ];
    apply_numstat(&mut changes, &numstat);
    assert_eq!((changes[0].additions, changes[0].deletions), (3, 1));
    // A rename found by its old path.
    assert_eq!((changes[1].additions, changes[1].deletions), (5, 0));
    // A binary file: no counts.
    assert!(changes[2].binary);
    assert_eq!((changes[2].additions, changes[2].deletions), (-1, -1));
    // No entry: left as it was.
    assert_eq!((changes[3].additions, changes[3].deletions), (-1, -1));
    let rows = change_rows(&changes);
    assert_eq!(rows.len(), 4);
    assert_eq!(row_of(&rows, "nowa.txt").unwrap().additions, 5);
    assert!(row_of(&rows, "nie ma").is_none());
}

#[test]
fn rows_are_bounded() {
    let many: Vec<FileChange> = (0..2005)
        .map(|i| file_change_of(&entry(EntryKind::Untracked, '?', '?', &format!("p{i}.txt"))))
        .collect();
    assert_eq!(change_rows(&many).len(), 2000);
}

#[test]
fn branch_names_of_messages() {
    let rows = [
        (
            "Fix the sync conflict\n\nLonger body.",
            "fix-the-sync-conflict",
        ),
        ("Popraw błąd żółwia!", "popraw-błąd-żółwia"),
        ("Naprawa: nie działa (#12)", "naprawa-nie-działa-12"),
        ("  \n\n  Drugi wiersz  \n", "drugi-wiersz"),
        ("   ", ""),
        ("---", ""),
        ("", ""),
    ];
    for (message, expected) in rows {
        assert_eq!(branch_name_for(message), expected, "{message:?}");
    }
    let long = branch_name_for(&"słowo ".repeat(30));
    assert!(long.chars().count() <= 49, "{long}");
    assert!(!long.ends_with('-'));
}

fn id(c: char) -> String {
    c.to_string().repeat(32)
}

#[test]
fn turns_of_the_checkpoints() {
    let checkpoints = [
        Checkpoint {
            id: id('1'),
            message: 0,
            end: String::new(),
            at: "2026-12-06T10:00:00".to_string(),
        },
        Checkpoint {
            id: id('2'),
            message: 5,
            end: id('9'),
            at: "2026-12-06T11:00:00".to_string(),
        },
        Checkpoint {
            id: "nie id/..".to_string(),
            ..Checkpoint::default()
        },
        Checkpoint {
            id: id('3'),
            message: 0,
            end: String::new(),
            at: "2026-12-06T12:00:00".to_string(),
        },
    ];
    let rows = turn_rows(&checkpoints);
    // The newest first, the invalid id left out.
    assert_eq!(rows.iter().map(|r| r.index).collect::<Vec<_>>(), [3, 1, 0]);
    assert_eq!(rows[0].number, 4);
    assert_eq!(rows[0].label, "Turn 4");
    assert!(rows[0].latest);
    assert_eq!(
        rows[0].base,
        format!("refs/brulion/checkpoints/{}", id('3'))
    );
    assert_eq!(rows[0].target, "", "the latest turn runs to the work tree");
    // The message's number; where it ended.
    assert_eq!(rows[1].number, 5);
    assert_eq!(
        rows[1].target,
        format!("refs/brulion/checkpoints/{}", id('9'))
    );
    assert!(!rows[1].latest);
    // Else the next checkpoint's start (here the invalid one: not a ref).
    assert_eq!(rows[2].number, 1);
    assert_eq!(
        rows[2].target,
        format!("refs/brulion/checkpoints/{}", id('2'))
    );
    assert!(turn_rows(&[]).is_empty());
}

fn repo() -> PanelState {
    PanelState {
        loaded: true,
        has_folder: true,
        folder_is_dir: true,
        is_repo: true,
        git_available: true,
        gh_available: true,
        has_commits: true,
        has_remote: true,
        upstream: "origin/feature".to_string(),
        branch: "feature".to_string(),
        default_branch: "main".to_string(),
        ..PanelState::default()
    }
}

#[test]
fn the_main_action() {
    let state = |change: &dyn Fn(&mut PanelState)| {
        let mut s = repo();
        change(&mut s);
        s.primary_action()
    };
    assert_eq!(state(&|_| {}), "createPr");
    assert_eq!(state(&|s| s.loaded = false), "");
    assert_eq!(state(&|s| s.has_folder = false), "");
    assert_eq!(state(&|s| s.is_repo = false), "init");
    assert_eq!(
        state(&|s| {
            s.is_repo = false;
            s.git_available = false;
        }),
        ""
    );
    assert_eq!(
        state(&|s| {
            s.is_repo = false;
            s.folder_is_dir = false;
        }),
        ""
    );
    assert_eq!(state(&|s| s.operation = "merge".to_string()), "");
    assert_eq!(state(&|s| s.change_count = 2), "commit");
    assert_eq!(state(&|s| s.has_commits = false), "");
    assert_eq!(state(&|s| s.detached = true), "");
    assert_eq!(state(&|s| s.has_remote = false), "publish");
    assert_eq!(
        state(&|s| {
            s.has_remote = false;
            s.gh_available = false;
        }),
        ""
    );
    assert_eq!(state(&|s| s.upstream.clear()), "push");
    assert_eq!(state(&|s| s.behind = 1), "pull");
    assert_eq!(
        state(&|s| {
            s.behind = 1;
            s.ahead = 1;
        }),
        "pull"
    );
    assert_eq!(state(&|s| s.ahead = 2), "push");
    assert_eq!(
        state(&|s| {
            s.pull_request = PullRequestState {
                number: 7,
                state: "open".to_string(),
                ..PullRequestState::default()
            }
        }),
        "openPr"
    );
    assert_eq!(
        state(&|s| {
            s.pull_request = PullRequestState {
                number: 7,
                state: "merged".to_string(),
                ..PullRequestState::default()
            }
        }),
        "createPr"
    );
    assert_eq!(state(&|s| s.branch = "main".to_string()), "");
    assert_eq!(state(&|s| s.gh_available = false), "");
}

#[test]
fn why_an_action_is_not_available() {
    let reason = |action: &str, change: &dyn Fn(&mut PanelState)| {
        let mut s = repo();
        change(&mut s);
        s.unavailable_reason(action)
    };
    assert_eq!(reason("commit", &|_| {}), "There are no changes to commit");
    assert_eq!(reason("commit", &|s| s.change_count = 1), "");
    assert_eq!(
        reason("commit", &|s| {
            s.change_count = 1;
            s.operation = "rebase".to_string();
        }),
        "Finish or abort what is in progress first"
    );
    assert_eq!(reason("init", &|_| {}), "This is a git repository already");
    assert_eq!(
        reason("init", &|s| {
            s.is_repo = false;
            s.git_available = false;
        }),
        "git is not installed"
    );
    assert_eq!(reason("init", &|s| s.is_repo = false), "");
    assert_eq!(
        reason("push", &|s| s.is_repo = false),
        "Not a git repository"
    );
    assert_eq!(
        reason("push", &|s| s.busy = true),
        "Wait for the action that runs"
    );
    assert_eq!(
        reason("push", &|s| s.detached = true),
        "HEAD is detached: switch to a branch to push it"
    );
    assert_eq!(
        reason("push", &|s| s.has_commits = false),
        "Nothing is committed yet"
    );
    assert_eq!(
        reason("push", &|s| s.has_remote = false),
        "The repository has no remote: publish it first"
    );
    assert_eq!(
        reason("push", &|s| s.behind = 3),
        "The remote has 3 new commit(s): pull first"
    );
    assert_eq!(reason("push", &|_| {}), "Everything is pushed");
    assert_eq!(reason("push", &|s| s.ahead = 1), "");
    assert_eq!(reason("push", &|s| s.upstream.clear()), "");
    assert_eq!(
        reason("pull", &|s| s.upstream.clear()),
        "The branch has no upstream to pull from"
    );
    assert_eq!(reason("pull", &|_| {}), "");
    assert_eq!(
        reason("fetch", &|s| s.upstream.clear()),
        "The branch has no upstream to fetch from"
    );
    assert_eq!(
        reason("createPr", &|s| s.gh_available = false),
        "Install the GitHub CLI (gh) to create pull requests"
    );
    assert_eq!(
        reason("createPr", &|s| s.branch = "main".to_string()),
        "This is the default branch: make a branch for the pull request"
    );
    assert_eq!(
        reason("createPr", &|s| {
            s.pull_request = PullRequestState {
                number: 12,
                state: "draft".to_string(),
                ..PullRequestState::default()
            }
        }),
        "The branch has a pull request: #12"
    );
    assert_eq!(reason("createPr", &|_| {}), "");
    assert_eq!(
        reason("publish", &|_| {}),
        "The repository has a remote already"
    );
    assert_eq!(
        reason("publish", &|s| {
            s.has_remote = false;
            s.has_commits = false;
        }),
        "Commit something first"
    );
    assert_eq!(reason("publish", &|s| s.has_remote = false), "");
    assert_eq!(reason("stash", &|_| {}), "There are no changes to stash");
    assert_eq!(reason("stash", &|s| s.change_count = 1), "");
}

#[test]
fn how_the_chosen_files_are_committed() {
    let mut s = repo();
    s.change_paths = vec!["a.txt".into(), "b.txt".into(), "c.txt".into()];
    s.staged_paths = vec!["b.txt".into()];
    let paths = |p: &[&str]| p.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(s.commit_mode_for(&[]), "");
    assert_eq!(
        s.commit_mode_for(&paths(&["c.txt", "a.txt", "b.txt"])),
        "all"
    );
    assert_eq!(s.commit_mode_for(&paths(&["b.txt"])), "staged");
    assert_eq!(s.commit_mode_for(&paths(&["a.txt"])), "paths");
    // A merge is committed whole: git refuses a partial commit then.
    s.operation = "merge".to_string();
    assert_eq!(s.commit_mode_for(&paths(&["a.txt"])), "all");
}

#[test]
fn when_a_commit_was_made() {
    let date = |t: i64| format!("dnia {t}");
    let now = 1_800_000_000;
    assert_eq!(when_text(now, 0, &date), "");
    assert_eq!(when_text(now, now - 5, &date), "just now");
    assert_eq!(when_text(now, now - 300, &date), "5 minute(s) ago");
    assert_eq!(when_text(now, now - 7200, &date), "2 hour(s) ago");
    assert_eq!(when_text(now, now - 3 * 86400, &date), "3 day(s) ago");
    assert_eq!(
        when_text(now, now - 40 * 86400, &date),
        format!("dnia {}", now - 40 * 86400)
    );
}

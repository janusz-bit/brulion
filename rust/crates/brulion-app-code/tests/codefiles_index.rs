//! The index cache and its view, and the project search (`tst_codefiles_app`'s index and search
//! tests, tests/app/codefiles), over files in memory and processes answered by a function.

mod support;

use brulion_app_code::index::{CacheEvent, CodeFileIndex, IndexEvent, MAX_FOLDERS};
use brulion_app_code::search::{CodeSearch, SearchEvent};
use brulion_host::{Exit, Output};
use std::sync::{Arc, Mutex};
use support::{listing, make_project, output, paths, world};

fn ls_files_only(listing: Vec<u8>) -> impl FnMut(&brulion_host::Command) -> Output + Send {
    move |command| {
        if command.args.iter().any(|a| a == "ls-files") {
            output(0, &listing)
        } else {
            output(128, b"")
        }
    }
}

#[test]
fn index_of_a_repository() {
    let w = world("git", ls_files_only(listing()));
    make_project(&w.fs, "/p");
    let index = CodeFileIndex::new(w.cache.clone(), w.bg.clone());
    index.set_kinds("files");
    index.set_query("main");
    index.set_folder("/p");
    assert!(index.building() || index.ready());
    w.settle_with(&[&index], None);
    assert!(index.ready());
    assert_eq!(index.source(), "git");
    // Untracked files listed, ignored ones not; folders derived.
    assert!(index.contains("src/main.cpp"));
    assert!(index.contains("docs/żółw.md"));
    assert!(index.contains(".gitignore"));
    assert!(!index.contains("build/out.o"));
    assert!(index.is_folder("src/app"));
    assert_eq!(index.file_count(), 7);
    assert_eq!(
        paths(&index.rows()),
        ["src/main.cpp", "src/app/qml/Main.qml"]
    );
    let first = index.rows().remove(0);
    assert_eq!(first.name, "main.cpp");
    assert_eq!(first.folder, "src");
    assert_eq!(first.icon_name, "code");
    assert!(first.name_markup.starts_with("<b><font color="));
    assert!(first.name_markup.ends_with(".cpp"));
    assert_eq!(index.path_at(1), "src/app/qml/Main.qml");
    assert_eq!(index.path_at(5), "");
    // Folders and files; a limit; inactive: no rows.
    index.set_kinds("all");
    index.set_query("src");
    assert!(paths(&index.rows()).contains(&"src".to_string()));
    assert_eq!(index.rows()[0].title, "src/");
    index.set_limit(1);
    assert_eq!(index.rows().len(), 1);
    index.set_active(false);
    assert_eq!(index.rows().len(), 0);
    index.set_active(true);
    assert_eq!(index.rows().len(), 1);
    assert!(index.take_events().contains(&IndexEvent::RowsChanged));
}

#[test]
fn a_new_file_is_seen_after_a_refresh() {
    let files = Arc::new(Mutex::new(listing()));
    let shared = Arc::clone(&files);
    let w = world("git", move |command| {
        if command.args.iter().any(|a| a == "ls-files") {
            output(0, &shared.lock().unwrap())
        } else {
            output(128, b"")
        }
    });
    make_project(&w.fs, "/p");
    let index = CodeFileIndex::new(w.cache.clone(), w.bg.clone());
    index.set_always_sync(true);
    index.set_kinds("files");
    index.set_query("main");
    index.set_folder("/p");
    w.settle_with(&[&index], None);
    assert!(!index.contains("src/nowy_main.cpp"));
    files.lock().unwrap().extend(b"src/nowy_main.cpp\0");
    index.refresh();
    assert!(index.building());
    w.settle_with(&[&index], None);
    assert!(index.contains("src/nowy_main.cpp"));
    assert_eq!(index.rows().len(), 3);
}

#[test]
fn a_refresh_during_a_build_is_followed_by_one_more() {
    let counted = Arc::new(Mutex::new(0usize));
    let counter = Arc::clone(&counted);
    let w = world("git", move |command| {
        if command.args.iter().any(|a| a == "ls-files") {
            *counter.lock().unwrap() += 1;
            output(0, b"a.txt\0")
        } else {
            output(128, b"")
        }
    });
    let cache = w.cache.clone();
    assert!(cache.index("/p").is_none());
    cache.refresh("/p");
    cache.refresh("/p");
    w.settle();
    assert_eq!(*counted.lock().unwrap(), 2, "one build, one more after it");
    assert!(!cache.building("/p"));
    assert_eq!(cache.source("/p"), "git");
}

#[test]
fn index_of_a_folder_is_a_walk() {
    let w = world("", |_| output(1, b""));
    make_project(&w.fs, "/p");
    let index = CodeFileIndex::new(w.cache.clone(), w.bg.clone());
    index.set_folder("/p");
    w.settle_with(&[&index], None);
    assert!(index.ready());
    // (No repository: a walk, build output and hidden folders skipped.)
    assert_eq!(index.source(), "folder");
    assert!(index.contains("src/main.cpp"));
    assert!(!index.contains("build/out.o"));
    // Recent files first while nothing is typed; only those the index has.
    index.set_kinds("files");
    index.set_recent(&[
        "docs/żółw.md".to_string(),
        "gone.txt".to_string(),
        "src/main.cpp".to_string(),
    ]);
    index.set_query("");
    let shown = paths(&index.rows());
    assert_eq!(shown[..2], ["docs/żółw.md", "src/main.cpp"]);
    assert_eq!(shown.iter().filter(|p| *p == "src/main.cpp").count(), 1);
    assert!(!shown.contains(&"gone.txt".to_string()));
    // Two views of one folder share its index.
    let other = CodeFileIndex::new(w.cache.clone(), w.bg.clone());
    other.set_folder("/p/");
    assert!(other.ready());
    assert_eq!(other.file_count(), index.file_count());
    // No folder: nothing.
    let none = CodeFileIndex::new(w.cache.clone(), w.bg.clone());
    none.set_query("a");
    assert!(!none.ready());
    assert!(none.rows().is_empty());
}

#[test]
fn a_git_that_fails_falls_back_to_a_walk() {
    let w = world("git", |_| Output {
        exit: Exit::Code(128),
        stdout: Vec::new(),
        stderr: b"fatal: not a git repository\n".to_vec(),
    });
    make_project(&w.fs, "/p");
    let index = CodeFileIndex::new(w.cache.clone(), w.bg.clone());
    index.set_folder("/p");
    w.settle_with(&[&index], None);
    assert_eq!(index.source(), "folder");
    assert!(index.contains("README.md"));
}

fn follows_the_disk(polling: bool) {
    let w = world("", |_| output(1, b""));
    w.fs.write("/t/src/main.cpp", b"int main() {}\n");
    w.fs.write("/t/docs/a.md", b"a\n");
    let cache = w.cache.clone();
    cache.set_polling(polling);
    assert!(cache.index("/t").is_none());
    let events = w.settle_with(&[], None);
    assert!(cache.index("/t").unwrap().contains("src/main.cpp"));
    assert_eq!(cache.watched_count("/t"), 3); // (the folder, docs, src)
    if polling {
        assert!(events.contains(&CacheEvent::StartPollTimer));
    } else {
        assert!(events.iter().any(|e| match e {
            CacheEvent::Watch { folder, dirs } if folder == "/t" => {
                let mut sorted = dirs.clone();
                sorted.sort();
                sorted == ["/t", "/t/docs", "/t/src"]
            }
            _ => false,
        }));
    }
    assert!(!cache.building("/t"));
    // Nothing changed: nothing built again (a poll that rebuilt every time would).
    cache.poll();
    assert!(cache.take_events().is_empty());

    let change = |folder_changed: &str| {
        if polling {
            cache.poll();
            assert!(cache.take_events().contains(&CacheEvent::StartWatchTimer));
        } else {
            cache.changed_on_disk(folder_changed);
            assert!(cache.take_events().contains(&CacheEvent::StartWatchTimer));
        }
        cache.fire_watch_timer();
        w.settle_with(&[], None);
    };
    w.fs.write("/t/src/żółw.cpp", b"\n");
    change("/t");
    assert!(cache.index("/t").unwrap().contains("src/żółw.cpp"));
    w.fs.remove_dir("/t/docs");
    change("/t");
    assert!(!cache.index("/t").unwrap().contains("docs/a.md"));
    assert_eq!(cache.watched_count("/t"), 2);
    // A new folder is watched too.
    w.fs.write("/t/lib/x.h", b"\n");
    change("/t");
    assert!(cache.index("/t").unwrap().contains("lib/x.h"));
    assert_eq!(cache.watched_count("/t"), 3);

    // More folders than the cache keeps: the least recently asked for goes, its watcher with it.
    for i in 0..MAX_FOLDERS {
        let other = format!("/other{i}");
        w.fs.write(&format!("{other}/a.txt"), b"a\n");
        cache.index(&other);
    }
    assert_eq!(cache.watched_count("/t"), 0);
    assert!(!cache.building("/t"));
    if !polling {
        assert!(
            cache
                .take_events()
                .iter()
                .any(|e| matches!(e, CacheEvent::Unwatch { folder } if folder == "/t"))
        );
    }
}

#[test]
fn the_index_follows_the_disk_watched() {
    follows_the_disk(false);
}

#[test]
fn the_index_follows_the_disk_polled() {
    follows_the_disk(true);
}

#[test]
fn big_index_queries_run_in_the_background() {
    let mut big = Vec::new();
    for i in 0..20_500 {
        big.extend(format!("d{}/plik{i}.txt", i / 100).as_bytes());
        big.push(0);
    }
    let w = world("git", ls_files_only(big));
    w.fs.mkdir("/projekt");
    let index = CodeFileIndex::new(w.cache.clone(), w.bg.clone());
    index.set_kinds("files");
    index.set_folder("/projekt");
    w.settle_with(&[&index], None);
    assert!(index.ready());
    assert_eq!(index.file_count(), 20_500);
    index.set_query("plik1");
    index.set_query("plik20499");
    // (The rows of the empty query stay until the newest query's come: C++'s setRows is called
    // from the pool's callback only.)
    assert_ne!(index.rows().len(), 1, "the rows come a moment later");
    w.settle_with(&[&index], None);
    assert_eq!(index.rows().len(), 1);
    assert_eq!(index.path_at(0), "d204/plik20499.txt");
}

// ---- The search -----------------------------------------------------------------------------------

fn grep_record(path: &str, line: i32, column: i32, text: &str) -> Vec<u8> {
    format!("{path}\0{line}\0{column}\0{text}\n").into_bytes()
}

fn new_search(w: &support::World, rg: &str, git: &str) -> CodeSearch {
    CodeSearch::new(
        w.code_fs(),
        w.bg.clone(),
        w.runner.clone(),
        w.cache.clone(),
        rg,
        git,
        true,
    )
}

#[test]
fn search_with_git_grep() {
    let w = world("git", |command| {
        if command.program == "/nonexistent/rg" {
            return Output {
                exit: Exit::FailedToStart("no such file".to_string()),
                stdout: Vec::new(),
                stderr: Vec::new(),
            };
        }
        if command.args.iter().any(|a| a == "żółw") {
            let mut out = grep_record("README.md", 1, 11, "# Projekt żółwia");
            out.extend(grep_record("docs/żółw.md", 1, 1, "żółw idzie"));
            out.extend(grep_record(
                "src/main.cpp",
                3,
                22,
                "\treturn zolw(); // Żółw <b>&",
            ));
            return output(0, &out);
        }
        output(1, b"")
    });
    make_project(&w.fs, "/p");
    let search = new_search(&w, "/nonexistent/rg", "git");
    search.set_folder("/p");
    search.start("żółw");
    assert!(search.running());
    w.settle();
    assert!(search.done());
    // (rg did not start: git grep.)
    assert_eq!(search.engine(), "git");
    assert_eq!(search.error(), "");
    assert_eq!(search.match_count(), 3);
    assert_eq!(search.file_count(), 3);
    // A file's row, then its matches.
    let rows = search.rows();
    assert_eq!(rows[0].kind(), "file");
    let doc_row = rows
        .iter()
        .position(|r| r.file && r.path == "docs/żółw.md")
        .unwrap();
    assert_eq!(rows[doc_row].name(), "żółw.md");
    assert_eq!(rows[doc_row].folder(), "docs");
    assert_eq!(rows[doc_row].count, 1);
    assert_eq!(search.line_at(doc_row as i32 + 1), 1);
    assert_eq!(search.path_at(doc_row as i32 + 1), "docs/żółw.md");
    assert!(rows[doc_row + 1].html.starts_with("<b><font color="));
    assert_eq!(search.next_match(doc_row as i32, 1), doc_row as i32 + 1);
    assert_eq!(search.next_match(-1, 1), 1);
    assert_eq!(search.next_match(1, -1), -1);
    assert!(rows.iter().all(|r| r.path != "data.bin"));
    // Nothing found; an invalid expression; cleared.
    search.start("nie ma tego nigdzie");
    w.settle();
    assert!(search.done());
    assert_eq!(search.match_count(), 0);
    assert_eq!(search.error(), "");
    search.set_regex(true);
    search.start("a(");
    assert!(search.done());
    assert!(!search.error().is_empty());
    assert!(!search.running());
    search.clear();
    assert_eq!(search.row_count(), 0);
    assert!(!search.done());
}

#[test]
fn search_with_ripgrep() {
    let json = |path: &str, line: i32, text: &str, start: i32, end: i32| {
        format!(
            "{{\"type\":\"match\",\"data\":{{\"path\":{{\"text\":\"./{path}\"}},\"lines\":{{\"text\":\"{text}\\n\"}},\"line_number\":{line},\"absolute_offset\":0,\"submatches\":[{{\"match\":{{\"text\":\"żółw\"}},\"start\":{start},\"end\":{end}}}]}}}}\n"
        )
    };
    let mut out = json("README.md", 1, "# Projekt żółwia", 10, 17);
    out.push_str(&json("docs/żółw.md", 1, "żółw idzie", 0, 7));
    out.push_str("{\"type\":\"summary\",\"data\":{}}\n");
    let bytes = out.into_bytes();
    let w = world("git", move |command| {
        if command.program == "/usr/bin/rg" {
            assert!(command.args.contains(&"--case-sensitive".to_string()));
            output(0, &bytes)
        } else {
            output(1, b"")
        }
    });
    make_project(&w.fs, "/p");
    let search = new_search(&w, "/usr/bin/rg", "git");
    search.set_folder("/p");
    search.set_case_sensitive(true);
    search.start("żółw");
    w.settle();
    assert!(search.done());
    assert_eq!(search.engine(), "rg");
    assert_eq!(search.match_count(), 2);
    assert_eq!(search.file_count(), 2);
    assert!(search.rows().iter().all(|r| r.path != "src/main.cpp"));
    assert_eq!(
        search.rows()[1].html,
        "# Projekt <b><font color=\"#ffd84d\">żółw</font></b>ia"
    );
}

#[test]
fn ripgrep_errors_are_told() {
    let w = world("git", |command| {
        if command.program == "/usr/bin/rg" {
            Output {
                exit: Exit::Code(2),
                stdout: Vec::new(),
                stderr: b"regex parse error:\n    (\n".to_vec(),
            }
        } else {
            output(1, b"")
        }
    });
    make_project(&w.fs, "/p");
    let search = new_search(&w, "/usr/bin/rg", "git");
    search.set_folder("/p");
    search.start("x");
    w.settle();
    assert_eq!(search.error(), "regex parse error:");
    // A program that crashed: the search stopped.
    let crash = world("git", |_| Output {
        exit: Exit::Crashed,
        stdout: Vec::new(),
        stderr: Vec::new(),
    });
    crash.fs.mkdir("/p");
    let again = new_search(&crash, "/usr/bin/rg", "git");
    again.set_folder("/p");
    again.start("x");
    crash.settle();
    assert_eq!(again.error(), "The search stopped.");
}

#[test]
fn own_search() {
    let w = world("", |_| output(1, b""));
    make_project(&w.fs, "/p");
    let search = new_search(&w, "", "");
    search.set_folder("/p");
    search.set_whole_word(true);
    search.start("żółw");
    // (Its index is being built: the search waits for it.)
    assert!(search.running());
    w.settle_with(&[], Some(&search));
    assert!(search.done());
    assert_eq!(search.engine(), "brulion");
    // "żółw idzie" and "Żółw" (case ignored), not "żółwia"; never the binary file or build output.
    assert_eq!(search.match_count(), 2);
    assert!(search.rows().iter().all(|r| r.path != "data.bin"));
    // Bounded.
    search.set_whole_word(false);
    search.set_max_matches(1);
    search.start("ż");
    w.settle_with(&[], Some(&search));
    assert!(search.done());
    assert_eq!(search.match_count(), 1);
    assert!(search.truncated());
    // Cancelled: nothing more comes.
    search.set_max_matches(2000);
    search.start("a");
    search.cancel();
    assert!(!search.running());
    w.settle_with(&[], Some(&search));
    assert_eq!(search.match_count(), 0);
    assert!(search.take_events().contains(&SearchEvent::StateChanged));
}

#[test]
fn match_html_hides_leading_blanks_and_escapes() {
    use brulion_app_code::search::match_html;
    use brulion_codefiles::SearchMatch;
    let m = SearchMatch {
        path: "a.cpp".to_string(),
        line: 3,
        text: "\t  if (a < b && \"c\") {".to_string(),
        ranges: vec![(7, 12)],
    };
    assert_eq!(
        match_html(&m, "#ffd84d"),
        "if (<b><font color=\"#ffd84d\">a &lt; b</font></b> &amp;&amp; &quot;c&quot;) {"
    );
    // Ranges past the text are clamped; no ranges: the text.
    let far = SearchMatch {
        ranges: vec![(1, 99)],
        text: "abc".to_string(),
        ..SearchMatch::default()
    };
    assert_eq!(
        match_html(&far, "#000000"),
        "a<b><font color=\"#000000\">bc</font></b>"
    );
    let plain = SearchMatch {
        text: "  x".to_string(),
        ..SearchMatch::default()
    };
    assert_eq!(match_html(&plain, "#000000"), "x");
}

//! `tst_notebook_replace`: text replaced in the whole notebook — what a plan lists and leaves out,
//! its contexts and links, applying (bytes outside the hits, excluded hits, a file changed since
//! the plan, History), undoing, and the scan on threads and in slices.

mod common;

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use brulion_notebook::pool::WorkerPool;
use brulion_notebook::replace::{
    ReplaceChoice, ReplaceLimits, ReplaceScan, ReplaceStatus, ScanStep, UndoReplaceStatus,
    apply_replace, is_replaceable_note, plan_file, plan_replace, undo_replaced_file,
};
use brulion_text::FindOptions;
use brulion_vault::{ChangeSource, VaultFs};
use common::{Fixture, Threads};

fn plan(f: &Fixture, query: &str) -> brulion_notebook::replace::ReplacePlan {
    plan_replace(
        &f.vault,
        query,
        FindOptions::default(),
        ReplaceLimits::default(),
    )
}

fn choice(path: &str) -> ReplaceChoice {
    ReplaceChoice {
        path: path.into(),
        excluded: HashSet::new(),
    }
}

fn paths_of(plan: &brulion_notebook::replace::ReplacePlan) -> Vec<String> {
    plan.files.iter().map(|f| f.path.clone()).collect()
}

fn units(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

#[test]
fn note_or_not() {
    let rows: Vec<(&str, &str, bool)> = vec![
        ("note", "Żółw.md", true),
        ("in a folder", "Projekty/Dom.md", true),
        ("markdown extension", "a.markdown", true),
        ("drawing", "Szkic.excalidraw.md", false),
        ("drawing, upper case", "Szkic.EXCALIDRAW.MD", false),
        ("svg", "assets/Rysunek.svg", false),
        ("picture", "assets/a.png", false),
        ("hidden file", ".ukryta.md", false),
        ("hidden folder", "a/.b/c.md", false),
        (
            "syncthing conflict",
            "a.sync-conflict-20261014-101010-ABCDEFG.md",
            false,
        ),
    ];
    for (name, path, note) in rows {
        assert_eq!(is_replaceable_note(path), note, "{name}");
    }
}

#[test]
fn plans_only_notes() {
    let f = Fixture::open_bytes(&[
        ("A.md", "żółw\n".as_bytes()),
        ("B/Dom.md", b"ZOLW i zolw\n"),
        ("Bez.md", b"nic\n"),
        (".trash/Stary.md", "żółw\n".as_bytes()),
        (".obsidian/x.md", "żółw\n".as_bytes()),
        (
            "Szkic.excalidraw.md",
            "---\nexcalidraw-plugin: parsed\n---\nżółw\n".as_bytes(),
        ),
        (
            "Rysunek po cichu.md",
            "---\nexcalidraw-plugin: parsed\n---\nżółw\n".as_bytes(),
        ),
        ("assets/r.svg", "<svg>żółw</svg>".as_bytes()),
        ("notatka.txt", "żółw\n".as_bytes()),
        ("Windows.md", b"\xBF\xF3\xB3w zolw\n"), // windows-1250: left alone
    ]);
    let plan = plan(&f, "zolw");
    assert_eq!(paths_of(&plan), vec!["A.md", "B/Dom.md"]);
    assert_eq!(plan.total_hits, 3);
    assert_eq!(plan.preview_hits, 3);
    assert_eq!(plan.skipped, vec!["Windows.md".to_owned()]);
    assert_eq!(plan.files[1].hit_count, 2);
}

#[test]
fn contexts() {
    let text = "pierwsza\r\n- druga żółw koniec\r\nżółw\n";
    let file = plan_file("a.md", text, "zolw", FindOptions::default(), 50);
    assert_eq!(file.hit_count, 2);
    assert_eq!(file.hits[0].index, 0);
    assert_eq!(file.hits[0].line, 1);
    assert_eq!(file.hits[0].before, "- druga ");
    assert_eq!(file.hits[0].matched, "żółw");
    assert_eq!(file.hits[0].after, " koniec");
    assert_eq!(file.hits[1].line, 2);
    assert_eq!(file.hits[1].before, "");
    assert_eq!(file.hits[1].after, "");
    let h = &file.hits[1];
    assert_eq!(&text[h.start..h.start + h.length], "żółw");
}

#[test]
fn context_is_cut() {
    let pad = "x".repeat(100);
    let emoji = format!("{}😀{}", "y".repeat(100), "x".repeat(39));
    let text = format!("{pad}kot{pad}\n{emoji}kot");
    let file = plan_file("a.md", &text, "kot", FindOptions::default(), 50);
    assert_eq!(units(&file.hits[0].before), 41);
    assert!(file.hits[0].before.starts_with('…'));
    assert!(file.hits[0].after.ends_with('…'));
    // The cut does not fall inside the emoji.
    assert_eq!(file.hits[1].before.chars().nth(1), Some('😀'));
}

#[test]
fn preview_is_limited() {
    let many = "a ".repeat(100);
    let file = plan_file("a.md", &many, "a", FindOptions::default(), 10);
    assert_eq!(file.hit_count, 100);
    assert_eq!(file.hits.len(), 10);

    let rows: Vec<(String, Vec<u8>)> = (0..5)
        .map(|i| (format!("n{i}.md"), many.clone().into_bytes()))
        .collect();
    let refs: Vec<(&str, &[u8])> = rows
        .iter()
        .map(|(p, c)| (p.as_str(), c.as_slice()))
        .collect();
    let f = Fixture::open_bytes(&refs);
    let plan = plan_replace(
        &f.vault,
        "a",
        FindOptions::default(),
        ReplaceLimits {
            preview_per_file: 10,
            preview_total: 25,
        },
    );
    assert_eq!(plan.total_hits, 500);
    assert_eq!(plan.preview_hits, 25);
    assert_eq!(plan.files.len(), 5); // listed and counted without a preview too
    assert_eq!(plan.files[4].hit_count, 100);
    assert_eq!(plan.files[4].hits.len(), 0);
}

#[test]
fn hits_in_links() {
    let rows: Vec<(&str, &str, bool)> = vec![
        ("plain", "kot w domu", false),
        ("wiki link", "zobacz [[kot]]", true),
        ("wiki link with a path", "[[Zwierzęta/kot|mruczek]]", true),
        ("display text is the link's too", "[[Strona|kot]]", true),
        ("embed", "![[kot.png]]", true),
        ("after a link", "[[a]] kot", false),
        ("before a link", "kot [[a]]", false),
        ("markdown target", "[x](kot.md)", true),
        ("markdown text", "[kot](x.md)", false),
        ("after a markdown link", "[x](y.md) kot", false),
    ];
    for (name, line, in_link) in rows {
        let text = format!("wstęp\n{line}\n[[inna]]");
        let file = plan_file("a.md", &text, "kot", FindOptions::default(), 50);
        assert_eq!(file.hits.len(), 1, "{name}");
        assert_eq!(file.hits[0].in_link, in_link, "{name}");
    }
}

#[test]
fn apply_keeps_every_other_byte() {
    let mut crlf = b"\xEF\xBB\xBF".to_vec();
    crlf.extend_from_slice("- żółw\r\n\tZOLW i ą\r\n\r\nkoniec bez końca linii".as_bytes());
    let mut f = Fixture::open_bytes(&[("Crlf.md", &crlf), ("Lf.md", "zolw\n".as_bytes())]);
    let plan = plan(&f, "zolw");
    let results = apply_replace(
        &mut f.vault,
        &plan,
        "kot",
        &[choice("Crlf.md")],
        ChangeSource::User,
    );
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].status, ReplaceStatus::Written);
    assert_eq!(results[0].replaced, 2);
    let mut expected = b"\xEF\xBB\xBF".to_vec();
    expected.extend_from_slice("- kot\r\n\tkot i ą\r\n\r\nkoniec bez końca linii".as_bytes());
    assert_eq!(f.read_raw("Crlf.md"), expected);
    assert_eq!(f.read_raw("Lf.md"), "zolw\n".as_bytes()); // not chosen
}

#[test]
fn excluded_hits_stay() {
    let mut f = Fixture::open(&[("a.md", "a a a a\n")]);
    let plan = plan(&f, "a");
    let choices = [ReplaceChoice {
        path: "a.md".into(),
        excluded: HashSet::from([1, 3]),
    }];
    let results = apply_replace(&mut f.vault, &plan, "b", &choices, ChangeSource::User);
    assert_eq!(results[0].replaced, 2);
    assert_eq!(f.read_raw("a.md"), b"b a b a\n");
}

#[test]
fn all_excluded_writes_nothing() {
    let mut f = Fixture::open(&[("a.md", "a\n")]);
    let plan = plan(&f, "a");
    let choices = [ReplaceChoice {
        path: "a.md".into(),
        excluded: HashSet::from([0]),
    }];
    let results = apply_replace(&mut f.vault, &plan, "b", &choices, ChangeSource::User);
    assert_eq!(results[0].status, ReplaceStatus::Written);
    assert_eq!(results[0].replaced, 0);
    assert_eq!(f.read_raw("a.md"), b"a\n");
}

#[test]
fn stale_plan_is_refused() {
    let mut f = Fixture::open(&[
        ("Zmieniona.md", "kot\n"),
        ("Usunięta.md", "kot\n"),
        ("Bez zmian.md", "kot\n"),
    ]);
    let plan = plan(&f, "kot");
    assert_eq!(plan.files.len(), 3);
    // Another program writes between the plan and applying; the vault has not seen it yet.
    f.write_behind("Zmieniona.md", "nowy tekst, kot gdzie indziej\n".as_bytes());
    assert!(f.fs.remove_file(&f.abs("Usunięta.md")));
    let choices: Vec<ReplaceChoice> = plan.files.iter().map(|file| choice(&file.path)).collect();
    let results = apply_replace(&mut f.vault, &plan, "pies", &choices, ChangeSource::User);
    let status: HashMap<String, ReplaceStatus> =
        results.iter().map(|r| (r.path.clone(), r.status)).collect();
    assert_eq!(status["Zmieniona.md"], ReplaceStatus::Changed);
    assert_eq!(status["Usunięta.md"], ReplaceStatus::Changed);
    assert_eq!(status["Bez zmian.md"], ReplaceStatus::Written);
    assert_eq!(
        f.read_raw("Zmieniona.md"),
        "nowy tekst, kot gdzie indziej\n".as_bytes()
    );
    assert!(!f.exists_behind("Usunięta.md"));
    assert_eq!(f.read_raw("Bez zmian.md"), b"pies\n");
}

#[test]
fn history_keeps_the_old_text() {
    let mut f = Fixture::open(&[("a.md", "kot\n")]);
    // An ordinary save a moment ago: its throttle must not swallow the replace's snapshot.
    assert!(
        f.vault
            .write_text("a.md", "kot i kot\n", ChangeSource::User)
    );
    let plan = plan(&f, "kot");
    apply_replace(
        &mut f.vault,
        &plan,
        "pies",
        &[choice("a.md")],
        ChangeSource::User,
    );
    let history = f.vault.history().expect("history").clone();
    let entries = history.list("a.md");
    assert!(!entries.is_empty());
    assert_eq!(entries[0].reason, "replace");
    assert_eq!(
        history.read(&entries[0].id).unwrap_or_default(),
        "kot i kot\n"
    );
    assert_eq!(f.vault.history_reason(), ""); // the vault's own reason back
}

#[test]
fn undo_only_what_still_holds() {
    let mut tak = b"\xEF\xBB\xBF".to_vec();
    tak.extend_from_slice(b"kot\r\n");
    let mut f = Fixture::open_bytes(&[
        ("Tak.md", &tak),
        ("Nie.md", b"kot\n"),
        ("Bez pliku.md", b"kot\n"),
    ]);
    let plan = plan(&f, "kot");
    let choices: Vec<ReplaceChoice> = plan.files.iter().map(|file| choice(&file.path)).collect();
    let results = apply_replace(&mut f.vault, &plan, "pies", &choices, ChangeSource::User);
    assert!(
        f.vault
            .write_text("Nie.md", "pies i coś nowego\n", ChangeSource::User)
    );
    assert!(f.vault.remove("Bez pliku.md", ChangeSource::User));
    for r in &results {
        let undone = undo_replaced_file(&mut f.vault, r, ChangeSource::User);
        if r.path == "Tak.md" {
            assert_eq!(undone, UndoReplaceStatus::Restored);
        } else {
            assert_eq!(undone, UndoReplaceStatus::Changed, "{}", r.path);
        }
    }
    assert_eq!(f.read_raw("Tak.md"), tak);
    assert_eq!(f.read_raw("Nie.md"), "pies i coś nowego\n".as_bytes());
    assert!(!f.exists_behind("Bez pliku.md"));
}

#[test]
fn undo_does_not_bring_back_a_deleted_note() {
    let mut f = Fixture::open(&[("Skasowana.md", "kot\n")]);
    let plan = plan(&f, "kot");
    let results = apply_replace(
        &mut f.vault,
        &plan,
        "pies",
        &[choice("Skasowana.md")],
        ChangeSource::User,
    );
    assert_eq!(results[0].status, ReplaceStatus::Written);
    // Another program deletes it; the vault's cached listing has not seen that yet.
    assert!(f.fs.remove_file(&f.abs("Skasowana.md")));
    assert!(f.vault.exists("Skasowana.md"));
    assert_eq!(
        undo_replaced_file(&mut f.vault, &results[0], ChangeSource::User),
        UndoReplaceStatus::Changed
    );
    assert!(!f.exists_behind("Skasowana.md"));
}

#[test]
fn identical_text_replaces_nothing() {
    let mut f = Fixture::open(&[("a.md", "kot kot\n")]);
    let plan = plan(&f, "kot");
    let results = apply_replace(
        &mut f.vault,
        &plan,
        "kot",
        &[choice("a.md")],
        ChangeSource::User,
    );
    assert_eq!(results[0].status, ReplaceStatus::Written);
    assert_eq!(results[0].replaced, 0);
    assert!(results[0].before.is_empty());
    let history = f.vault.history().expect("history").clone();
    assert!(history.list("a.md").is_empty());
}

#[test]
fn scan_on_threads() {
    let owned: Vec<(String, &str)> = (0..60)
        .map(|i| {
            (
                format!("n{i:03}.md"),
                if i % 3 == 0 { "żółw\n" } else { "nic\n" },
            )
        })
        .collect();
    let refs: Vec<(&str, &str)> = owned.iter().map(|(p, c)| (p.as_str(), *c)).collect();
    let f = Fixture::open(&refs);
    let threads = Threads::new();
    let mut scan = ReplaceScan::new(
        &f.vault,
        threads.pool(3),
        "zolw",
        FindOptions::default(),
        ReplaceLimits::default(),
        None,
    );
    assert_eq!(scan.total(), 60);
    let start = Instant::now();
    while scan.step(&mut || false) != ScanStep::Done {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "the scan never finished"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    let plan = scan.plan().clone();
    assert_eq!(plan.files.len(), 20);
    assert_eq!(plan.total_hits, 20);
    assert!(plan.files.windows(2).all(|w| w[0].path <= w[1].path));
    assert_eq!(scan.take_merged().len(), 20);
    assert!(scan.take_merged().is_empty());
    threads.join();
}

#[test]
fn scan_dropped_while_working() {
    let owned: Vec<String> = (0..40).map(|i| format!("n{i}.md")).collect();
    let refs: Vec<(&str, &str)> = owned.iter().map(|p| (p.as_str(), "żółw\n")).collect();
    let f = Fixture::open(&refs);
    let threads = Threads::new();
    {
        let _scan = ReplaceScan::new(
            &f.vault,
            threads.pool(2),
            "zolw",
            FindOptions::default(),
            ReplaceLimits::default(),
            None,
        );
    }
    threads.join();
}

#[test]
fn scan_in_slices() {
    let owned: Vec<String> = (0..10).map(|i| format!("n{i}.md")).collect();
    let refs: Vec<(&str, &str)> = owned.iter().map(|p| (p.as_str(), "żółw\n")).collect();
    let f = Fixture::open(&refs);
    let mut scan = ReplaceScan::new(
        &f.vault,
        WorkerPool::default(),
        "zolw",
        FindOptions::default(),
        ReplaceLimits::default(),
        None,
    );
    let mut step = ScanStep::More;
    let mut steps = 0;
    while step != ScanStep::Done && steps < 100 {
        steps += 1;
        step = scan.step(&mut || true); // one note per slice with no budget
    }
    assert_eq!(steps, 10);
    assert_eq!(scan.done(), 10);
    assert_eq!(scan.plan().files.len(), 10);
}

#[test]
fn empty_query_finds_nothing() {
    let f = Fixture::open(&[("a.md", "kot\n")]);
    let plan = plan(&f, "");
    assert_eq!(plan.total_hits, 0);
    assert!(plan.files.is_empty());
}

//! The Logseq importer (`tst_io_logseq.cpp`: `importKeepsTaskTime`, `importGraph`,
//! `importCustomJournalFormats`, `importConfigComments`, `importJournalLinksNestedFormat`); the
//! syntax helpers are in `logseq.rs`.

mod imp;

use brulion_markdown::Value;
use brulion_markdown::logbook::{clocked_seconds, task_logbook};
use imp::*;
use jiff::civil::date;

const UUID: &str = "6523f6a0-1234-4abc-9def-0123456789ab";

#[test]
fn import_keeps_task_time() {
    // A task's time and status history from a Logseq graph reach Brulion's time tracking.
    let journal = "- DONE spotkanie\n  :LOGBOOK:\n  CLOCK: [2026-10-14 Wed 10:00:00]--[2026-10-14 Wed 10:25:00] =>  00:25:00\n  CLOCK: [2026-10-14 Wed 11:00:00]--[2026-10-14 Wed 12:00:00] =>  01:00:00\n  State \"DONE\"       from \"NOW\"        [2026-10-14 Wed 12:00]\n  :END:\n- NOW pisać\n  :LOGBOOK:\n  CLOCK: [2026-10-14 Wed 13:00:00]\n  :END:\n";
    let r = import_with(
        "logseq",
        &[
            text("logseq/config.edn", "{:meta/version 1}"),
            text("journals/2026_10_14.md", journal),
        ],
        &options(""),
    );
    let content = text_at(&r, "journals/2026-10-14.md");
    let zone = warsaw();
    let done = task_logbook(&content, 0, &zone);
    assert!(done.present);
    assert_eq!(done.clocks.len(), 2);
    assert_eq!(clocked_seconds(&done.clocks, &zone), 85 * 60);
    assert_eq!(done.changes.len(), 1);
    assert_eq!(done.changes[0].from, "NOW");
    assert_eq!(done.malformed, 0);
    let doing = content[..content.find("[/] pisać").expect("the running task")]
        .matches('\n')
        .count();
    let running = task_logbook(&content, doing, &zone);
    assert_eq!(
        running.running().expect("a running clock").start,
        date(2026, 10, 14).at(13, 0, 0, 0)
    );
}

#[test]
fn import_graph() {
    let graph = zip_bytes(&[
        entry(
            "graf/logseq/config.edn",
            b"{:meta/version 1\n :journal/page-title-format \"MMM do, yyyy\"\n :journal/file-name-format \"yyyy_MM_dd\"}",
        ),
        entry("graf/logseq/bak/pages/old.md", b"- stare"),
        entry(
            "graf/pages/Projekty___Dom.md",
            format!(
                "title:: Projekty/Dom\nalias:: Remont\ntags:: praca, dom\n\n- TODO [#A] kup farbę\n  SCHEDULED: <2026-10-15 Thu>\n  id:: {UUID}\n- zdjęcie ![plan](../assets/plan_1.png)\n- spotkanie [[Oct 14th, 2026]]\n"
            )
            .as_bytes(),
        ),
        entry(
            "graf/pages/What%3F.md",
            format!("- pytanie {{{{embed (({UUID}))}}}}\n").as_bytes(),
        ),
        entry(
            "graf/journals/2026_10_14.md",
            format!("- DONE rano\n- ref (({UUID}))\n").as_bytes(),
        ),
        entry("graf/journals/notadate.md", b"- x"),
        entry("graf/assets/plan_1.png", b"PNG"),
        entry("graf/draws/rysunek.excalidraw", b"{}"),
        entry("graf/pages/stara.org", b"* org"),
    ]);
    let r = import_with("logseq", &[bytes("graf.zip", &graph)], &options("Logseq"));
    assert_eq!(
        paths_of(&r),
        [
            "Logseq/Projekty/Dom.md",
            "Logseq/What.md",
            "Logseq/notadate.md",
            "assets/Logseq/draws/rysunek.excalidraw",
            "assets/Logseq/pages/stara.org",
            "assets/Logseq/plan_1.png",
            "journals/2026-10-14.md"
        ]
    );
    let dom = text_at(&r, "Logseq/Projekty/Dom.md");
    let fm = frontmatter_of(&dom);
    assert_eq!(
        fm.get("aliases").map(Value::to_string_list),
        Some(strings(&["Remont"]))
    );
    assert_eq!(
        fm.get("tags").map(Value::to_string_list),
        Some(strings(&["praca", "dom"]))
    );
    assert!(!fm.contains_key("title"));
    assert_eq!(
        body_of(&dom),
        format!(
            "- [ ] kup farbę ⏫ ⏳ 2026-10-15 ^{UUID}\n- zdjęcie ![plan](../../assets/Logseq/plan_1.png)\n- spotkanie [[2026-10-14]]\n"
        )
    );
    let what = text_at(&r, "Logseq/What.md");
    assert_eq!(
        frontmatter_of(&what)
            .get("aliases")
            .map(Value::to_string_list),
        Some(strings(&["What?"]))
    );
    assert_eq!(body_of(&what), format!("- pytanie !(({UUID}))\n"));
    assert_eq!(
        text_at(&r, "journals/2026-10-14.md"),
        format!("- [x] rano\n- ref (({UUID}))\n")
    );
    assert!(file_at(&r, "journals/2026-10-14.md").unwrap().append);
    assert_eq!(r.warnings.len(), 1); // the .org page
}

#[test]
fn import_custom_journal_formats() {
    let files = vec![
        text(
            "logseq/config.edn",
            "{:journal/page-title-format \"dd.MM.yyyy\" :journal/file-name-format \"yyyy-MM-dd\"}",
        ),
        text("journals/2026-10-14.md", "- dziś\n"),
        text(
            "pages/Plan.md",
            "- zob. [[14.10.2026]] i [[Oct 1st, 2026]] i [[Plan B]]\n",
        ),
    ];
    let mut o = options("");
    o.config.journals_folder = "Dziennik".to_owned();
    o.config.journal_file_format = "dd.MM.yyyy".to_owned();
    let r = import_with("logseq", &files, &o);
    assert_eq!(paths_of(&r), ["Dziennik/14.10.2026.md", "Plan.md"]);
    assert_eq!(
        text_at(&r, "Plan.md"),
        "- zob. [[14.10.2026]] i [[01.10.2026]] i [[Plan B]]\n"
    );
}

#[test]
fn import_config_comments() {
    let rows = [
        (
            "commented old value",
            "{;; :journal/page-title-format \"MMM do, yyyy\"\n :journal/page-title-format \"dd.MM.yyyy\" ; ;-)\n :journal/file-name-format \"yyyy-MM-dd\"}",
        ),
        ("legacy date-formatter", "{:date-formatter \"dd.MM.yyyy\"}"),
        (
            "semicolon in a string",
            "{:custom \"a;b\" :journal/page-title-format \"dd.MM.yyyy\"}",
        ),
    ];
    for (name, edn) in rows {
        let r = import_with(
            "logseq",
            &[
                text("logseq/config.edn", edn),
                text("pages/Plan.md", "- [[14.10.2026]]\n"),
            ],
            &options(""),
        );
        assert_eq!(text_at(&r, "Plan.md"), "- [[2026-10-14]]\n", "{name}");
    }
}

#[test]
fn import_journal_links_nested_format() {
    // Journal formats with folders: the day alone ("14") names no page uniquely, the link then
    // names the journal by its path.
    let rows = [
        (
            "folders, day only",
            "yyyy/MM/dd",
            "- [[journals/2026/10/14]]\n",
        ),
        (
            "folders, full date",
            "yyyy/MM/yyyy-MM-dd",
            "- [[2026-10-14]]\n",
        ),
        ("flat", "dd.MM.yyyy", "- [[14.10.2026]]\n"),
    ];
    for (name, format, expected) in rows {
        let mut o = options("");
        o.config.journal_file_format = format.to_owned();
        let r = import_with(
            "logseq",
            &[
                text("pages/Plan.md", "- [[Oct 14th, 2026]]\n"),
                text("journals/2026_10_14.md", "- dziś\n"),
            ],
            &o,
        );
        assert_eq!(text_at(&r, "Plan.md"), expected, "{name}");
    }
}

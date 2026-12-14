//! The functions of `brulion` that read and change notes beyond a block's first line, and the
//! helpers for dates, words and recurrence rules (`tst_extensions_api.cpp`; docs/EXTENSIONS.md
//! "Reading", "Writing", "Helpers"), on a real notebook (`NotebookHost` writing, the index
//! following each write): blocks and pages by a property, a query's pages, attachments, the
//! revision, a page appended to, blocks inserted, removed, their checkbox and properties set —
//! each refusing a stale or forged reference, every other byte of the note kept (line endings, a
//! missing final line break) —, and the pure helpers.

mod common;

use brulion_extensions::blockedit::set_block_property;
use brulion_extensions::notebookhost::Options;
use brulion_extensions::{Extension, Variant, VariantExt};
use common::nb::{Nb, options_at};
use jiff::civil::{Weekday, date};

fn open() -> Nb {
    let nb = Nb::open(
        &[
            (
                "Nawyki.md",
                "- Medytacja\n  habit:: codziennie\n- Bieganie #zdrowie\n  nawyk:: pn, śr, pt\n  start:: 2026-10-05\n- Zwykły punkt\n",
            ),
            (
                "Czytanie.md",
                "---\nhabit: 3 razy w tygodniu\n---\n# Czytanie\n",
            ),
            (
                "Lista.md",
                "- [ ] mleko\r\n  - pełne\r\n- [x] chleb ✅ 2026-11-01\r\n- DONE masło\r\n- ostatni",
            ),
            (
                "journals/2026_11_14.md",
                "- [x] Medytacja #nawyk ✅ 2026-11-14\n- [[Strony/Czytanie|Książka]] #habit #zdrowie 📅 2026-11-20\n",
            ),
            ("assets/zdjęcie.png", "png"),
        ],
        Options {
            update_index: true,
            ui_language: "pl".into(),
            ..options_at(date(2026, 11, 14).at(9, 5, 0, 0), false)
        },
    );
    {
        let mut config = nb.index.borrow().config().clone();
        config.week_starts_on = Weekday::Sunday;
        nb.index.borrow_mut().set_config(config);
    }
    nb.load_writer("t");
    nb
}

fn value(nb: &Nb, code: &str) -> Variant {
    let r = nb.run(code);
    assert!(r.ok(), "{code}: {}", r.error);
    r.value
}

fn error(nb: &Nb, code: &str) -> String {
    let r = nb.run(code);
    if r.ok() {
        "<no error>".to_string()
    } else {
        r.error
    }
}

fn strings(v: &Variant) -> Vec<String> {
    v.to_string_list()
}

fn ints(items: &[i64]) -> Vec<Variant> {
    items.iter().map(|n| Variant::Int(*n)).collect()
}

#[test]
fn blocks_and_pages_by_property() {
    let nb = open();
    // Blocks with one of the properties (frontmatter is the page's, not a block's).
    let blocks = value(
        &nb,
        r#"return brulion.blocks({ prop = { "habit", "NAWYK" } })"#,
    )
    .to_list();
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].get("plain").to_qstring(), "Medytacja");
    assert_eq!(blocks[1].get("plain").to_qstring(), "Bieganie");
    assert_eq!(
        blocks[1].get("props").get("start").to_qstring(),
        "2026-10-05"
    );
    // With a tag: both; with a page: that page's at any depth.
    let count = |code: &str| value(&nb, code).to_i64();
    assert_eq!(
        count(r#"return #brulion.blocks({ prop = "nawyk", tag = "zdrowie" })"#),
        1
    );
    assert_eq!(
        count(r#"return #brulion.blocks({ prop = "habit", page = "Lista" })"#),
        0
    );
    assert_eq!(count(r#"return #brulion.blocks({ page = "Lista" })"#), 4); // top level, as before
    assert_eq!(
        count(r#"return #brulion.blocks({ tag = "zdrowie", page = "2026_11_14" })"#),
        1
    );
    // A task's plain words: no dates, no tags, links as their labels.
    assert_eq!(
        value(&nb, r#"return brulion.blocks({ tag = "habit" })[1].plain"#).to_qstring(),
        "Książka"
    );
    assert_eq!(
        value(&nb, r#"return brulion.blocks({ tag = "nawyk" })[1].plain"#).to_qstring(),
        "Medytacja"
    );
    assert!(error(&nb, "return brulion.blocks({ prop = 3 })").contains("prop must be a text"));
    assert!(error(&nb, "return brulion.blocks({})").contains("a page, a tag or a prop"));
    // Pages by a page property; a page's path.
    assert_eq!(
        strings(&value(&nb, r#"return brulion.pages({ prop = "habit" })"#)),
        vec!["Czytanie"]
    );
    assert!(
        strings(&value(
            &nb,
            r#"return brulion.pages({ prop = "habit", tag = "x" })"#
        ))
        .is_empty()
    );
    assert_eq!(
        value(&nb, r#"return brulion.page("Czytanie").path"#).to_qstring(),
        "Czytanie.md"
    );
    assert_eq!(
        value(&nb, r#"return brulion.page("2026_11_14").path"#).to_qstring(),
        "journals/2026_11_14.md"
    );
}

#[test]
fn query_pages_attachments_revision() {
    let nb = open();
    let int = |code: &str| value(&nb, code).to_i64();
    assert_eq!(int(r#"return brulion.query("type:tasks", 2).total"#), 4);
    let first = value(
        &nb,
        r#"return brulion.query("type:tasks sort:text", 2)["items"][2].text"#,
    )
    .to_qstring();
    assert_eq!(
        value(
            &nb,
            r#"return brulion.query("type:tasks sort:text", 1, 1).items[1].text"#
        )
        .to_qstring(),
        first
    );
    assert_eq!(
        int(r#"return #brulion.query("type:tasks", 10, 3).items"#),
        1
    );
    assert_eq!(
        int(r#"return #brulion.query("type:tasks", 10, 40).items"#),
        0
    );
    assert_eq!(
        int(r#"return brulion.query("type:tasks", 10, 40).total"#),
        4
    );
    assert_eq!(
        strings(&value(&nb, "return brulion.attachments()")),
        vec!["assets/zdjęcie.png"]
    );
    // The revision follows every write.
    let before = value(&nb, "return brulion.revision()").to_f64();
    assert_eq!(value(&nb, "return brulion.revision()").to_f64(), before);
    assert!(nb.run(r#"brulion.appendToPage("Lista", "- nowy")"#).ok());
    assert_ne!(value(&nb, "return brulion.revision()").to_f64(), before);
}

#[test]
fn helpers() {
    let nb = open();
    let text = |code: &str| value(&nb, code).to_qstring();
    assert_eq!(text("return brulion.now()"), "2026-11-14 09:05");
    assert_eq!(
        text(r#"return brulion.addDays("2026-12-31", 1)"#),
        "2027-01-01"
    );
    assert_eq!(
        text(r#"return brulion.addDays("2026-03-01", -1)"#),
        "2026-02-28"
    );
    assert_eq!(
        text(r#"return brulion.addMonths("2026-01-31", 1)"#),
        "2026-02-28"
    );
    assert_eq!(
        text(r#"return brulion.addMonths("2026-11-14", -11)"#),
        "2025-12-14"
    );
    assert!(error(&nb, r#"return brulion.addDays("2026-02-30", 1)"#).contains("invalid date"));
    assert!(error(&nb, r#"return brulion.addDays("2026-02-03", 1.5)"#).contains("whole number"));
    assert_eq!(
        value(&nb, r#"return brulion.weekday("2026-11-14")"#).to_i64(),
        6
    );
    assert_eq!(value(&nb, "return brulion.weekStart()").to_i64(), 7);
    assert_eq!(text("return brulion.weekdayName(3)"), "środa");
    assert_eq!(text(r#"return brulion.weekdayName(1, "short")"#), "pn");
    assert_eq!(text("return brulion.monthName(11)"), "listopad");
    assert_eq!(text(r#"return brulion.monthName(11, "of")"#), "listopada");
    assert!(error(&nb, "return brulion.weekdayName(8)").contains("from 1 to 7"));
    assert_eq!(text(r#"return brulion.lower("ŻÓŁW Łódź")"#), "żółw łódź");
    assert_eq!(
        text(r#"return brulion.plain("Czytać [[Książki/Diuna]] i [[A|bajki]] #wieczór\ndruga")"#),
        "Czytać Diuna i bajki"
    );
    // Recurrence rules: read, written in either language, a rule that is none.
    let rule = value(
        &nb,
        r#"return brulion.parseRecurrence("co 2 tygodnie w poniedziałek i piątek")"#,
    );
    assert_eq!(rule.get("every").to_qstring(), "week");
    assert_eq!(rule.get("interval").to_i64(), 2);
    assert_eq!(rule.get("weekdays").to_list(), ints(&[1, 5]));
    assert!(
        value(
            &nb,
            r#"return brulion.parseRecurrence("co miesiąc ostatniego").lastDay"#
        )
        .to_bool()
    );
    assert!(
        value(
            &nb,
            r#"return brulion.parseRecurrence("w dni robocze").workdays"#
        )
        .to_bool()
    );
    assert!(
        value(
            &nb,
            r#"return brulion.parseRecurrence("co drugi wtorek") == nil"#
        )
        .to_bool()
    );
    assert_eq!(
        text(r#"return brulion.formatRecurrence({ every = "week", weekdays = { 5, 1 } }, "en")"#),
        "every week on Monday, Friday"
    );
    assert_eq!(
        text(r#"return brulion.formatRecurrence(brulion.parseRecurrence("every 3 days"))"#),
        "co 3 dni"
    );
    assert!(
        error(
            &nb,
            r#"return brulion.formatRecurrence({ every = "hour" })"#
        )
        .contains("every must be")
    );
    assert_eq!(
        value(&nb, r#"return brulion.parseWeekdays("pn, śr i pt")"#).to_list(),
        ints(&[1, 3, 5])
    );
    assert!(value(&nb, r#"return brulion.parseWeekdays("pn, jutro") == nil"#).to_bool());
}

#[test]
fn append_to_page() {
    let nb = open();
    assert!(
        nb.run(r#"brulion.appendToPage("Nawyki", "- Pływanie\n  habit:: sob")"#)
            .ok()
    );
    assert_eq!(
        nb.on_disk("Nawyki.md"),
        "- Medytacja\n  habit:: codziennie\n- Bieganie #zdrowie\n  nawyk:: pn, śr, pt\n  start:: 2026-10-05\n- Zwykły punkt\n- Pływanie\n  habit:: sob\n"
    );
    // A page that does not exist is made where new pages go.
    assert!(nb.run(r#"brulion.appendToPage("Nowa", "- pierwszy")"#).ok());
    assert!(nb.on_disk("Nowa.md").contains("- pierwszy"));
    assert!(error(&nb, r#"brulion.appendToPage("", "- x")"#).contains("the page's name is empty"));
}

#[test]
fn insert_and_remove_blocks() {
    let nb = open();
    // After a block and its children, with the note's own line ending.
    let mut reference =
        value(&nb, r#"return brulion.blocks({ page = "Lista" })[1].ref"#).to_qstring();
    let added = value(
        &nb,
        &format!(r#"return brulion.insertBlock("{reference}", "- [ ] ser")"#),
    )
    .to_qstring();
    assert_eq!(
        nb.on_disk("Lista.md"),
        "- [ ] mleko\r\n  - pełne\r\n- [ ] ser\r\n- [x] chleb ✅ 2026-11-01\r\n- DONE masło\r\n- ostatni"
    );
    assert!(added.starts_with("Lista.md#L3@"), "{added}");
    // As a child (the children's indentation) and before; the last line keeps having no break.
    reference = value(&nb, r#"return brulion.blocks({ page = "Lista" })[1].ref"#).to_qstring();
    assert!(
        nb.run(&format!(
            r#"brulion.insertBlock("{reference}", "- chude\n  ilość:: 2", "child")"#
        ))
        .ok()
    );
    reference = value(&nb, r#"return brulion.blocks({ page = "Lista" })[5].ref"#).to_qstring();
    assert!(
        nb.run(&format!(
            r#"brulion.insertBlock("{reference}", "- przed", "before")"#
        ))
        .ok()
    );
    assert!(
        nb.run(r#"brulion.insertBlock(brulion.blocks({ page = "Lista" })[6].ref, "- po")"#)
            .ok()
    );
    assert_eq!(
        nb.on_disk("Lista.md"),
        "- [ ] mleko\r\n  - pełne\r\n  - chude\r\n    ilość:: 2\r\n- [ ] ser\r\n- [x] chleb ✅ 2026-11-01\r\n- DONE masło\r\n- przed\r\n- ostatni\r\n- po"
    );
    // A child of a block without children: one level, two spaces.
    assert!(
        nb.run(
            r#"brulion.insertBlock(brulion.blocks({ page = "Lista" })[2].ref, "- dziecko", "child")"#
        )
        .ok()
    );
    assert!(
        nb.on_disk("Lista.md")
            .contains("- [ ] ser\r\n  - dziecko\r\n")
    );
    // Removing a block takes its children; the end of the note stays without a break.
    reference = value(&nb, r#"return brulion.blocks({ page = "Lista" })[1].ref"#).to_qstring();
    assert!(
        nb.run(&format!(r#"brulion.removeBlock("{reference}")"#))
            .ok()
    );
    assert!(
        nb.run(
            r#"local all = brulion.blocks({ page = "Lista" }) brulion.removeBlock(all[#all].ref)"#
        )
        .ok()
    );
    assert_eq!(
        nb.on_disk("Lista.md"),
        "- [ ] ser\r\n  - dziecko\r\n- [x] chleb ✅ 2026-11-01\r\n- DONE masło\r\n- przed\r\n- ostatni"
    );
    // Stale and forged references, a wrong placement, nothing to insert.
    assert!(error(&nb, &format!(r#"brulion.removeBlock("{reference}")"#)).contains("stale"));
    assert!(
        error(&nb, r#"brulion.insertBlock("Lista.md#L1", "- x")"#)
            .contains("not a block reference")
    );
    assert!(
        error(
            &nb,
            r#"brulion.removeBlock(".brulion/config.json#L1@00000000")"#
        )
        .contains("not a block reference")
    );
    assert!(
        error(
            &nb,
            r#"brulion.insertBlock(brulion.blocks({ page = "Lista" })[1].ref, "- x", "inside")"#
        )
        .contains("\"after\"")
    );
    assert!(
        error(
            &nb,
            r#"brulion.insertBlock(brulion.blocks({ page = "Lista" })[1].ref, "\n")"#
        )
        .contains("nothing to insert")
    );
}

#[test]
fn task_status_and_properties() {
    let nb = open();
    // The checkbox alone: ✅ / ❌ dates as the editor writes them, a Logseq keyword stays one.
    assert!(
        nb.run(r#"brulion.setTask(brulion.blocks({ page = "Lista" })[1].ref, "x")"#)
            .ok()
    );
    assert!(
        nb.run(r#"brulion.setTask(brulion.blocks({ page = "Lista" })[2].ref, " ")"#)
            .ok()
    );
    assert!(
        nb.run(r#"brulion.setTask(brulion.blocks({ page = "Lista" })[3].ref, "-")"#)
            .ok()
    );
    assert_eq!(
        nb.on_disk("Lista.md"),
        "- [x] mleko ✅ 2026-11-14\r\n  - pełne\r\n- [ ] chleb\r\n- CANCELED masło ❌ 2026-11-14\r\n- ostatni"
    );
    assert!(
        error(
            &nb,
            r#"brulion.setTask(brulion.blocks({ page = "Lista" })[1].ref, "xx")"#
        )
        .contains("one character")
    );
    // A recurring task: its next occurrence goes above, the ref returned is the task done.
    assert!(
        nb.run(r#"brulion.appendToPage("Powtarzane", "- [ ] podlać kwiaty 🔁 every week 📅 2026-11-14")"#)
            .ok()
    );
    let done = value(
        &nb,
        r#"return brulion.setTask(brulion.blocks({ page = "Powtarzane" })[1].ref, "x")"#,
    )
    .to_qstring();
    assert!(done.starts_with("Powtarzane.md#L2@"), "{done}");
    assert_eq!(
        value(
            &nb,
            r#"return brulion.blocks({ page = "Powtarzane" })[2].task"#
        )
        .to_qstring(),
        "x"
    );
    // Properties: a new one under the text, one changed, one removed; a number as a value.
    assert!(
        nb.run(r#"brulion.setProperty(brulion.blocks({ page = "Lista" })[4].ref, "ilość", 3)"#)
            .ok()
    );
    assert!(nb.on_disk("Lista.md").ends_with("- ostatni\r\n  ilość:: 3"));
    assert!(
        nb.run(r#"brulion.setProperty(brulion.blocks({ prop = "nawyk" })[1].ref, "Nawyk", "codziennie")"#)
            .ok()
    );
    assert!(
        nb.run(
            r#"brulion.setProperty(brulion.blocks({ prop = "habit" })[1].ref, "notatka", "rano")"#
        )
        .ok()
    );
    assert!(
        nb.run(r#"brulion.setProperty(brulion.blocks({ prop = "nawyk" })[1].ref, "start", nil)"#)
            .ok()
    );
    assert_eq!(
        nb.on_disk("Nawyki.md"),
        "- Medytacja\n  habit:: codziennie\n  notatka:: rano\n- Bieganie #zdrowie\n  nawyk:: codziennie\n- Zwykły punkt\n"
    );
    assert!(
        error(
            &nb,
            r#"brulion.setProperty(brulion.blocks({ prop = "habit" })[1].ref, "zły klucz", "x")"#
        )
        .contains("cannot set")
    );
    assert!(
        error(
            &nb,
            r#"brulion.setProperty(brulion.blocks({ prop = "habit" })[1].ref, "a", "x\ny")"#
        )
        .contains("one line")
    );
}

#[test]
fn writing_needs_the_permission() {
    let nb = open();
    let reader = Extension::new("czyta", "");
    assert!(nb.engine.load(&reader).ok());
    for call in [
        r#"brulion.appendToPage("Lista", "- x")"#,
        r#"brulion.removeBlock("Lista.md#L1@0")"#,
        r#"brulion.insertBlock("Lista.md#L1@0", "- x")"#,
        r#"brulion.setTask("Lista.md#L1@0", "x")"#,
        r#"brulion.setProperty("Lista.md#L1@0", "a", "b")"#,
    ] {
        let r = nb.engine.evaluate("czyta", call, "test");
        assert!(
            r.error.contains("permission denied: write"),
            "{call}: {}",
            r.error
        );
    }
    assert_eq!(
        nb.on_disk("Lista.md"),
        "- [ ] mleko\r\n  - pełne\r\n- [x] chleb ✅ 2026-11-01\r\n- DONE masło\r\n- ostatni"
    );
}

#[test]
fn pure_edits() {
    let rows = [
        (
            "property after the text",
            "- a\n- b\n",
            "- a\n  k:: v\n- b\n",
        ),
        ("numbered item", "12. a\n", "12. a\n    k:: v\n"),
        (
            "after other properties",
            "- a\n  x:: 1\n  - dziecko\n",
            "- a\n  x:: 1\n  k:: v\n  - dziecko\n",
        ),
        ("tabs", "\t- a\n", "\t- a\n\t  k:: v\n"),
        ("no final break", "- a", "- a\n  k:: v"),
        ("value replaced", "- a\n  K:: stare\n", "- a\n  K:: v\n"),
    ];
    for (name, content, expected) in rows {
        let lines = content.split('\n').count();
        assert_eq!(
            set_block_property(content, 0, lines - 1, "k", "v").as_deref(),
            Some(expected),
            "{name}"
        );
    }
}

#[test]
fn links_returns_resolved_deduplicated_sorted_note_links_and_empty_vault() {
    // Empty vault: `brulion.links()` returns an empty list.
    let empty = Nb::open(
        &[],
        Options {
            update_index: true,
            ..options_at(date(2026, 11, 14).at(9, 5, 0, 0), false)
        },
    );
    empty.load_writer("t");
    assert!(value(&empty, "return brulion.links()").to_list().is_empty());

    // Vault with Polish paths, aliases, embeds, Markdown links, block refs, code blocks,
    // attachments, unresolved targets, and same-page heading links.
    let nb = Nb::open(
        &[
            (
                "Żółć/Śniadanie.md",
                "---\naliases: [Poranek]\n---\n# Śniadanie\n\n\
                 Zobacz [[Kawa]], [[Kawa|espresso]], ![[Kawa#Parzenie]] i [kawa](../Kuchnia/Kawa.md).\n\
                 Link do siebie: [[Śniadanie]] oraz ten sam nagłówek [[#Śniadanie]].\n\
                 Nieistniejąca [[Brak]] i załącznik ![[zdjęcie.png]] oraz https://example.com.\n\
                 `[[Ukryta]]`\n\
                 ```\n[[WKodzie]]\n```\n",
            ),
            (
                "Kuchnia/Kawa.md",
                "# Kawa\n\n- Przepis na [[Poranek]] ^przepis-1\n",
            ),
            (
                "Ala.md",
                "# Ala\n\nCytat: ((przepis-1)) oraz [[Żółć/Śniadanie]]\n",
            ),
            ("Ukryta.md", "# Ukryta\n"),
            ("WKodzie.md", "# WKodzie\n"),
            ("assets/zdjęcie.png", "png"),
        ],
        Options {
            update_index: true,
            ..options_at(date(2026, 11, 14).at(9, 5, 0, 0), false)
        },
    );
    nb.load_writer("t");

    let list = value(&nb, "return brulion.links()").to_list();
    let edges: Vec<(String, String, i64)> = list
        .iter()
        .map(|item| {
            (
                item.get("source").to_qstring(),
                item.get("target").to_qstring(),
                item.get("count").to_i64(),
            )
        })
        .collect();
    assert_eq!(
        edges,
        vec![
            ("Ala.md".into(), "Kuchnia/Kawa.md".into(), 1),
            ("Ala.md".into(), "Żółć/Śniadanie.md".into(), 1),
            ("Kuchnia/Kawa.md".into(), "Żółć/Śniadanie.md".into(), 1),
            ("Żółć/Śniadanie.md".into(), "Kuchnia/Kawa.md".into(), 4),
            ("Żółć/Śniadanie.md".into(), "Żółć/Śniadanie.md".into(), 1),
        ]
    );
}

//! `tst_index_vault.cpp`: notes, backlinks, unlinked references, block ids, tags, tasks,
//! reminders, journals, graph, change notification and configuration.

#![allow(clippy::type_complexity, clippy::needless_late_init)]

mod common;

use brulion_index::*;
use brulion_markdown::{LinkKind, Priority, TaskStatus};
use common::*;
use jiff::civil::{Time, Weekday};

fn paths_of(links: &[Backlink]) -> Vec<String> {
    links.iter().map(|b| b.path.to_string()).collect()
}

fn find_node<'a>(g: &'a GraphData, id: &str) -> Option<&'a GraphNode> {
    g.nodes.iter().find(|n| n.id == id)
}

fn has_edge(g: &GraphData, source: &str, target: &str) -> bool {
    g.edges
        .iter()
        .any(|e| e.source == source && e.target == target)
}

fn tag_ref(path: &str, block: Option<usize>, tag: &str) -> TagReference {
    TagReference {
        path: path.into(),
        block,
        tag: tag.to_owned(),
    }
}

// ---- notes --------------------------------------------------------------------------------------

#[test]
fn notes_and_paths() {
    let index = built();
    assert_eq!(
        strs(&index.paths()),
        [
            "Archiwum/Stare/Dom.md",
            "Ludzie/Jan Kowalski.md",
            "Notatki.md",
            "Projekty/Budżet.md",
            "Projekty/Dom.md",
            "Zakupy.md",
            "journals/2026-10-12.md",
            "journals/2026-10-13.md",
            "journals/2026-10-14.md",
        ]
    );
    assert_eq!(strs(&index.attachments()), ["assets/salon.png", "plan.pdf"]);
    let dom = index.note("Projekty/Dom.md").expect("note");
    assert_eq!(dom.title, "Dom");
    assert_eq!(dom.aliases, ["Remont", "Dom Jana"]);
    assert!(content(&index, "Zakupy.md").starts_with("tags:: zakupy"));
    assert!(index.content("nope.md").is_none());
    assert!(index.note("nope.md").is_none());
    assert!(index.contains("plan.pdf"));
    assert!(!index.contains("Plan.pdf")); // exact paths, case-sensitive
}

#[test]
fn ignored_paths_are_skipped() {
    for path in [
        ".trash/Old.md",
        ".brulion/config.json",
        ".obsidian/workspace.md",
        "logseq/custom.md",
        "Dom.sync-conflict-20261014-101010-ABCDEFG.md",
        "Dom.conflict-laptop-20261014.md",
        "~syncthing~Dom.md.tmp",
        "",
    ] {
        let mut index = VaultIndex::default();
        index.update(path, "[[X]] #tag");
        assert!(index.paths().is_empty(), "{path}");
        assert!(index.attachments().is_empty(), "{path}");
        assert_eq!(index.version(), 0, "{path}");
    }
}

// ---- links --------------------------------------------------------------------------------------

#[test]
fn backlinks() {
    let index = built();
    let links = index.backlinks("Projekty/Dom.md");
    assert_eq!(
        paths_of(&links),
        [
            "journals/2026-10-13.md",
            "journals/2026-10-12.md",
            "Ludzie/Jan Kowalski.md",
            "Notatki.md",
            "Notatki.md",
            "Projekty/Budżet.md",
            "Projekty/Budżet.md",
        ]
    );
    assert_eq!(links[0].link.kind, LinkKind::BlockRef);
    assert_eq!(links[0].link.block_id, "plan01");
    assert_eq!(
        block_text(&index, &links[0].path, links[0].block.unwrap()),
        "Pomysł na ((plan01))"
    );
    assert_eq!(links[1].link.display, "domu");
    assert_eq!(links[1].block, Some(0));
    assert_eq!(links[3].link.target, "dom");
    assert_eq!(links[4].link.target, "Remont");
    assert!(links[3].link.from < links[4].link.from);
    // The [[Dom]] inside the calc block is code, not a link.
    assert_eq!(links[5].link.line, 7);
    assert_eq!(links[6].link.block_id, "plan01");
}

#[test]
fn backlinks_of_other_pages() {
    let index = built();
    assert_eq!(
        paths_of(&index.backlinks("Ludzie/Jan Kowalski.md")),
        ["journals/2026-10-12.md", "Notatki.md"]
    );
    // ((koszty)) in Zakupy.md refers to a block of Budżet.
    assert_eq!(
        paths_of(&index.backlinks("Projekty/Budżet.md")),
        ["Projekty/Dom.md", "Zakupy.md"]
    );
    assert_eq!(
        paths_of(&index.backlinks("Zakupy.md")),
        ["Projekty/Budżet.md"]
    );
    assert_eq!(
        paths_of(&index.backlinks("assets/salon.png")),
        ["Notatki.md", "Projekty/Dom.md"]
    );
    assert!(index.backlinks("Archiwum/Stare/Dom.md").is_empty());
    assert!(index.backlinks("missing.md").is_empty());
}

#[test]
fn links_to() {
    let index = built();
    assert_eq!(
        strs(&index.links_to("Projekty/Dom.md")),
        [
            "Ludzie/Jan Kowalski.md",
            "Notatki.md",
            "Projekty/Budżet.md",
            "journals/2026-10-12.md"
        ]
    );
    assert_eq!(strs(&index.links_to("plan.pdf")), ["Projekty/Dom.md"]);
    assert_eq!(index.links_to("Zakupy.md").len(), 1);
}

#[test]
fn outgoing_links() {
    let index = built();
    let out = index.outgoing_links("Projekty/Dom.md");
    let targets: Vec<String> = out
        .iter()
        .map(|l| l.target.as_deref().unwrap_or("-").to_owned())
        .collect();
    assert_eq!(
        targets,
        [
            "Projekty/Budżet.md",
            "-",
            "assets/salon.png",
            "plan.pdf",
            "-"
        ]
    );
    let refs = index.outgoing_links("Zakupy.md");
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0].link.kind, LinkKind::BlockRef);
    assert_eq!(refs[0].target.as_deref(), Some("Projekty/Budżet.md"));
}

#[test]
fn missing_pages() {
    let index = built();
    let missing = index.missing_pages();
    assert_eq!(missing.len(), 1); // brak.png is a missing attachment, not a page
    assert_eq!(missing[0].name, "Nieistniejąca strona");
    assert_eq!(strs(&missing[0].sources), ["Notatki.md", "Projekty/Dom.md"]);
}

#[test]
fn unlinked_references() {
    let index = built();
    let refs = index.unlinked_references("Projekty/Dom.md");
    assert_eq!(refs.len(), 3);
    assert_eq!(&*refs[0].path, "journals/2026-10-14.md");
    assert_eq!(refs[0].line, 2);
    assert_eq!(
        refs[0].excerpt,
        "Dzisiaj rozmawiałem z Jan Kowalski o dom i Dom Jana."
    );
    assert_eq!(&*refs[1].path, "journals/2026-10-12.md"); // alias "Remont", other case
    assert_eq!(refs[1].line, 3);
    assert_eq!(&*refs[2].path, "Archiwum/Stare/Dom.md"); // "# Stary dom"
    assert_eq!(refs[2].line, 0);
    assert_eq!(refs[2].excerpt, "Stary dom");

    let jan = index.unlinked_references("Ludzie/Jan Kowalski.md");
    assert_eq!(jan.len(), 1);
    assert_eq!(&*jan[0].path, "journals/2026-10-14.md");
    assert!(index.unlinked_references("nope.md").is_empty());
}

#[test]
fn unlinked_reference_rules() {
    let rows: &[(&str, &str, bool)] = &[
        ("plain", "Byłem w Łódź wczoraj", true),
        ("upper case", "ŁÓDŹ jest duża", true),
        ("punctuation", "(Łódź), a potem", true),
        ("at line end", "Jadę do: Łódź", true),
        ("longer word", "Łódźka i łódźki", false),
        ("word before", "XŁódź", false),
        ("digits glued", "Łódź2", false),
        ("underscore glued", "Łódź_miasto", false),
        ("folded spelling is not the title", "Lodz", false),
        ("wiki link", "[[Łódź]]", false),
        ("wiki link alias", "[[Miasta|Łódź]]", false),
        ("markdown link", "[Łódź](https://lodz.pl)", false),
        ("url", "https://example.com/Łódź", false),
        ("inline code", "`Łódź`", false),
        ("tag", "#Łódź", false),
        ("tag with brackets", "#[[Łódź]]", false),
        ("nested tag", "#miasta/Łódź", false),
        ("comment", "%%Łódź%%", false),
        ("hashes in heading", "## Łódź", true),
        ("task", "- [ ] Pojechać do Łódź 📅 2026-10-20", true),
        ("alias multi-word", "Miasto  włókniarzy\tna mapie", true),
        ("alias across words", "Miastowłókniarzy", false),
        ("other letter", "Byłem w Ĺodź", false),
        ("nfd text", "Byłem w Ło\u{301}dz\u{301}.", true),
    ];
    for &(name, line, mention) in rows {
        let mut index = VaultIndex::default();
        index.update(
            "Miasta/Łódź.md",
            "---\naliases: [Miasto włókniarzy, X]\n---\nOpis",
        );
        index.update("Notatka.md", line);
        let refs = index.unlinked_references("Miasta/Łódź.md");
        assert_eq!(refs.len(), usize::from(mention), "{name}");
        if mention {
            assert_eq!(&*refs[0].path, "Notatka.md", "{name}");
            assert_eq!(refs[0].line, 0, "{name}");
        }
    }
}

#[test]
fn unlinked_references_unicode_spaces_in_names() {
    let mut index = VaultIndex::default();
    index.update(
        "Łódź.md",
        "---\naliases: [\"Miasto\u{a0}włókniarzy\", \"W mieście\"]\n---\nx",
    );
    index.update("A.md", "Miasto włókniarzy jest duże");
    index.update("B.md", "Mieszkam w\u{a0}mieście od lat");
    let refs = index.unlinked_references("Łódź.md");
    assert_eq!(refs.len(), 2);
    assert_eq!(&*refs[0].path, "A.md");
    assert_eq!(&*refs[1].path, "B.md");
}

#[test]
fn unlinked_references_names_starting_with_emoji() {
    let mut index = VaultIndex::default();
    index.update("🚀 Start.md", "x");
    index.update("A.md", "x🚀 Start, potem 🚀 Start");
    let refs = index.unlinked_references("🚀 Start.md");
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0].line, 0);
}

#[test]
fn unlinked_references_stray_backtick() {
    let mut index = VaultIndex::default();
    index.update("Dom.md", "x");
    index.update(
        "N.md",
        "- Użyj ` jako separatora\n- Dom jest duży\n\nAkapit o Dom.\n- a tu `kod` i `Dom`",
    );
    let refs = index.unlinked_references("Dom.md");
    assert_eq!(refs.len(), 2);
    assert_eq!(refs[0].line, 1);
    assert_eq!(refs[1].line, 3);
}

#[test]
fn unlinked_references_multi_block_comment() {
    let mut index = VaultIndex::default();
    index.update("Dom.md", "x");
    index.update(
        "N.md",
        "%%\nDom ukryty\n\n- Dom też\n%%\nDom widoczny <!-- Dom -->",
    );
    let refs = index.unlinked_references("Dom.md");
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0].line, 5);
    assert_eq!(refs[0].excerpt, "Dom widoczny <!-- Dom -->");
}

#[test]
fn unlinked_references_skip_code_and_frontmatter() {
    let mut index = VaultIndex::default();
    index.update("Kawa.md", "Kawa jest dobra");
    index.update(
        "N.md",
        "---\ntitle: Kawa\n---\n```\nKawa\n```\n    \n- kawa z mlekiem ^k1\n\n<div>Kawa</div>",
    );
    let refs = index.unlinked_references("Kawa.md");
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0].line, 7);
    assert_eq!(refs[0].excerpt, "kawa z mlekiem"); // list marker and block id dropped
}

#[test]
fn unlinked_references_are_capped() {
    let mut index = VaultIndex::default();
    index.update("Kot.md", "x");
    let many: Vec<String> = (0..150).map(|i| format!("- kot numer {i}")).collect();
    index.update("A.md", &many.join("\n"));
    index.update("B.md", &many.join("\n"));
    let refs = index.unlinked_references("Kot.md");
    assert_eq!(refs.len(), MAX_UNLINKED_REFERENCES);
    assert_eq!(&*refs.last().unwrap().path, "B.md");
    assert_eq!(refs.last().unwrap().line, 49);
}

#[test]
fn unlinked_excerpts_are_shortened() {
    let mut index = VaultIndex::default();
    index.update("Kot.md", "x");
    let filler = "bardzo długi tekst ".repeat(12);
    index.update("A.md", &format!("- {filler}o kot i {filler}"));
    let refs = index.unlinked_references("Kot.md");
    assert_eq!(refs.len(), 1);
    let excerpt = &refs[0].excerpt;
    assert!(excerpt.encode_utf16().count() <= 122, "{excerpt}");
    assert!(excerpt.starts_with('…'));
    assert!(excerpt.ends_with('…'));
    assert!(excerpt.contains("o kot i"));
}

#[test]
fn unlinked_references_long_line_is_linear() {
    let mut index = VaultIndex::default();
    index.update("Strona 1.md", "# Strona 1\n");
    let mut line = String::new();
    for i in 0..20000 {
        line += &format!("Strona 1{} ", i % 10);
    }
    index.update("Długa notatka.md", &format!("{line}i na końcu Strona 1.\n"));
    let start = std::time::Instant::now();
    let refs = index.unlinked_references("Strona 1.md");
    // (The C++ bound is 2 s; unoptimised test builds get more.)
    assert!(start.elapsed().as_millis() < 20000, "{:?}", start.elapsed());
    assert_eq!(refs.len(), 1);
    assert!(refs[0].excerpt.ends_with("i na końcu Strona 1."));
}

#[test]
fn unlinked_references_invalid_utf16() {
    // Difference: the C++ never finds mentions on a line with a lone surrogate (PCRE2 refuses the
    // subject). Lone surrogates cannot reach Rust: the facade gives U+FFFD, a valid character,
    // so that line is searched like any other.
    let mut index = VaultIndex::default();
    index.update("Kot.md", "x");
    index.update("A.md", "Mój kot \u{fffd}\nDrugi kot tutaj\n");
    let refs = index.unlinked_references("Kot.md");
    assert_eq!(refs.len(), 2);
    assert_eq!(refs[0].line, 0);
    assert_eq!(refs[1].line, 1);
}

// ---- blocks, tags, tasks, reminders, journals ---------------------------------------------------

#[test]
fn block_by_id() {
    let index = built();
    let rows: &[(&str, &str, &str)] = &[
        ("plan01", "Projekty/Dom.md", "Plan remontu domu w Krakowie."),
        (
            "^plan01",
            "Projekty/Dom.md",
            "Plan remontu domu w Krakowie.",
        ),
        (
            "((koszty))",
            "Projekty/Budżet.md",
            "Farba: [lista](../Zakupy.md)",
        ),
        (
            "  koszty ",
            "Projekty/Budżet.md",
            "Farba: [lista](../Zakupy.md)",
        ),
        ("nope", "", ""),
        ("PLAN01", "", ""),
        ("", "", ""),
    ];
    for &(id, path, text) in rows {
        let r = index.block_by_id(id);
        assert_eq!(r.is_some(), !path.is_empty(), "{id}");
        if let Some(r) = r {
            assert_eq!(&*r.path, path);
            assert_eq!(block_text(&index, &r.path, r.block), text);
        }
    }
}

#[test]
fn duplicate_block_ids_smallest_path_wins() {
    let mut index = VaultIndex::default();
    index.update("b.md", "- drugi ^dup");
    index.update("a.md", "- pierwszy ^dup");
    index.update("c.md", "((dup))");
    assert_eq!(&*index.block_by_id("dup").unwrap().path, "a.md");
    assert_eq!(paths_of(&index.backlinks("a.md")), ["c.md"]);
    assert!(index.backlinks("b.md").is_empty());
    index.remove("a.md");
    assert_eq!(&*index.block_by_id("dup").unwrap().path, "b.md");
    assert_eq!(paths_of(&index.backlinks("b.md")), ["c.md"]);
}

#[test]
fn logseq_id_property() {
    let mut index = VaultIndex::default();
    index.update(
        "L.md",
        "- Blok z Logseq\n  id:: 650a1b2c-0000-4000-8000-000000000001",
    );
    let r = index
        .block_by_id("650a1b2c-0000-4000-8000-000000000001")
        .expect("block");
    assert_eq!(block_text(&index, &r.path, r.block), "Blok z Logseq");
}

#[test]
fn tags() {
    let index = built();
    let tags = index.tags();
    let names: Vec<&str> = tags.iter().map(|t| t.tag.as_str()).collect();
    let counts: Vec<usize> = tags.iter().map(|t| t.count).collect();
    assert_eq!(
        names,
        [
            "zakupy",
            "dom",
            "praca",
            "praca/raporty",
            "projekt",
            "remont/łazienka"
        ]
    );
    assert_eq!(counts, [3, 2, 2, 1, 1, 1]);
    assert_eq!(
        strs(&tags[0].paths),
        ["Projekty/Dom.md", "Zakupy.md", "journals/2026-10-13.md"]
    );
    assert_eq!(tags[4].display, "Projekt"); // frontmatter spelling
    assert_eq!(tags[5].display, "Remont/Łazienka"); // inline spelling
    assert_eq!(tags[1].display, "dom"); // first spelling wins (#dom before #Dom)
}

#[test]
fn tasks() {
    let index = built();
    let tasks = index.tasks();
    assert_eq!(tasks.len(), 13);
    assert_eq!(&*tasks[0].path, "Notatki.md");
    assert!(tasks[0].task.text.starts_with("Bez daty"));
    assert_eq!(&*tasks.last().unwrap().path, "journals/2026-10-14.md");
    assert_eq!(tasks.last().unwrap().task.status, TaskStatus::Doing);
    for t in tasks.iter() {
        let note = index.note(&t.path).expect("note");
        let task = note.blocks[t.block].task.as_ref().expect("task");
        assert_eq!(task.line, t.task.line);
    }
    let raport = tasks
        .iter()
        .find(|t| t.task.text.starts_with("Pisanie"))
        .expect("raport");
    assert_eq!(raport.task.priority, Priority::High);
    assert_eq!(raport.task.due.unwrap().date, date(2026, 10, 20));
}

#[test]
fn reminders() {
    let index = built();
    let reminders = index.reminders();
    assert_eq!(reminders.len(), 3);
    assert_eq!(&*reminders[0].path, "journals/2026-10-14.md");
    assert!(reminders[0].task.is_some());
    assert_eq!(reminders[0].reminder.at.date, date(2026, 10, 14));
    assert_eq!(
        reminders[0].reminder.at.time,
        Some(Time::constant(17, 30, 0, 0))
    );
    assert!(reminders[1].reminder.alarm);
    assert!(reminders[1].task.is_none());
    assert_eq!(reminders[2].reminder.at.date, date(2026, 10, 13));
    assert_eq!(
        block_text(&index, &reminders[1].path, reminders[1].block),
        "Pobudka na lotnisko"
    );
}

#[test]
fn journals() {
    let index = built();
    let got: Vec<(jiff::civil::Date, String)> = index
        .journals()
        .iter()
        .map(|j| (j.date, j.path.to_string()))
        .collect();
    assert_eq!(
        got,
        [
            (date(2026, 10, 14), "journals/2026-10-14.md".to_owned()),
            (date(2026, 10, 13), "journals/2026-10-13.md".to_owned()),
            (date(2026, 10, 12), "journals/2026-10-12.md".to_owned()),
        ]
    );
}

#[test]
fn journal_config_changes_reparse() {
    let mut index = VaultIndex::default();
    index.update("daily/14.10.2026.md", "- [ ] zadanie ⏰ 2026-10-15");
    index.update("journals/2026-10-13.md", "x");
    assert_eq!(index.journals().len(), 1);
    assert_eq!(
        index.reminders()[0].reminder.at.time,
        Some(Time::constant(9, 0, 0, 0))
    );
    let mut config = VaultConfig {
        journals_folder: "daily".into(),
        journal_file_format: "dd.MM.yyyy".into(),
        default_reminder_time: Time::constant(7, 15, 0, 0),
        ..Default::default()
    };
    let before = index.version();
    index.set_config(config.clone());
    assert!(index.version() > before);
    let journals = index.journals();
    assert_eq!(journals.len(), 1);
    assert_eq!(journals[0].date, date(2026, 10, 14));
    assert_eq!(&*journals[0].path, "daily/14.10.2026.md");
    assert_eq!(
        index.reminders()[0].reminder.at.time,
        Some(Time::constant(7, 15, 0, 0))
    );
    // Fields that do not affect parsing change nothing.
    config.week_starts_on = Weekday::Sunday;
    let v = index.version();
    index.set_config(config);
    assert_eq!(index.version(), v);
    assert_eq!(index.config().week_starts_on, Weekday::Sunday);
}

// ---- graph --------------------------------------------------------------------------------------

#[test]
fn graph() {
    let index = built();
    let g = index.graph(false, false);
    assert_eq!(g.nodes.len(), 9);
    assert_eq!(g.edges.len(), 13);
    assert!(has_edge(&g, "journals/2026-10-13.md", "Projekty/Dom.md")); // block reference
    assert!(has_edge(&g, "Projekty/Budżet.md", "Zakupy.md")); // Markdown link
    assert!(has_edge(&g, "Notatki.md", "Ludzie/Jan Kowalski.md")); // alias
    assert!(!has_edge(&g, "Notatki.md", "assets/salon.png")); // attachments skipped
    assert!(has_edge(&g, "journals/2026-10-14.md", "Projekty/Dom.md"));
    assert!(has_edge(&g, "journals/2026-10-13.md", "Zakupy.md"));
    assert!(has_edge(&g, "Projekty/Dom.md", "Zakupy.md"));
    assert_eq!(find_node(&g, "Projekty/Dom.md").unwrap().degree, 8);
    assert_eq!(find_node(&g, "Archiwum/Stare/Dom.md").unwrap().degree, 0);
    assert_eq!(find_node(&g, "Projekty/Dom.md").unwrap().title, "Dom");
    let degree_sum: usize = g.nodes.iter().map(|n| n.degree).sum();
    assert_eq!(degree_sum, 2 * g.edges.len());
}

#[test]
fn graph_with_tags_and_missing() {
    let index = built();
    let g = index.graph(true, true);
    let missing = find_node(&g, "Nieistniejąca strona").expect("missing node");
    assert!(missing.is_missing);
    assert_eq!(missing.degree, 2);
    assert!(find_node(&g, "brak.png").is_none());
    let tag = find_node(&g, "#praca").expect("tag node");
    assert!(tag.is_tag);
    assert_eq!(tag.degree, 2);
    assert!(find_node(&g, "#zakupy").is_none());
    assert!(find_node(&g, "#dom").is_none());
    assert!(find_node(&g, "praca").is_none());
    assert_eq!(g.nodes.len(), 9 + 1 + 4);
    assert_eq!(g.edges.len(), 10 + 3 + 2 + 5);
}

// ---- tags as page links -------------------------------------------------------------------------

#[test]
fn resolve_tag() {
    let index = built();
    let rows: &[(&str, &str)] = &[
        ("dom", "Projekty/Dom.md"),
        ("#DOM", "Projekty/Dom.md"),
        ("dom/", "Projekty/Dom.md"),
        ("remont", "Projekty/Dom.md"),
        ("#[[Dom Jana]]", "Projekty/Dom.md"),
        ("Janek", "Ludzie/Jan Kowalski.md"),
        ("projekty/dom", "Projekty/Dom.md"),
        ("Archiwum/Stare/Dom", "Archiwum/Stare/Dom.md"),
        ("stare/dom", "Archiwum/Stare/Dom.md"),
        ("zakupy", "Zakupy.md"),
        ("Budżet", "Projekty/Budżet.md"),
        ("budzet", ""),
        ("2026-10-13", "journals/2026-10-13.md"),
        ("praca", ""),
        ("remont/łazienka", ""),
        ("salon.png", ""),
        ("plan", ""),
        ("#", ""),
        ("#[[ ]]", ""),
    ];
    for &(tag, page) in rows {
        assert_eq!(
            index.resolve_tag(tag).as_deref().unwrap_or(""),
            page,
            "{tag}"
        );
    }
}

#[test]
fn resolve_tag_notes_only() {
    let mut index = VaultIndex::default();
    index.update("TODO", "");
    index.update("Archiwum/plan", "");
    index.update("kot.png", "");
    index.update("Projekty/TODO.md", "- lista");
    index.update("Stare/Archiwum/plan.md", "- plan");
    index.update("Zwierzęta/kot.png.md", "- opis zdjęcia");
    index.update("A.md", "- #todo\n- #Archiwum/plan i #[[kot.png]]\n");
    assert_eq!(
        strs(&index.attachments()),
        ["Archiwum/plan", "TODO", "kot.png"]
    );
    assert_eq!(
        index.resolve_tag("todo").as_deref(),
        Some("Projekty/TODO.md")
    );
    assert_eq!(
        index.resolve_tag("archiwum/plan").as_deref(),
        Some("Stare/Archiwum/plan.md")
    );
    assert_eq!(
        index.resolve_tag("kot.png").as_deref(),
        Some("Zwierzęta/kot.png.md")
    );
    assert_eq!(index.tags_naming("Projekty/TODO.md"), ["todo"]);
    assert_eq!(
        index.tag_references("Projekty/TODO.md"),
        [tag_ref("A.md", Some(0), "todo")]
    );
    assert_eq!(strs(&index.tags_to("Stare/Archiwum/plan.md")), ["A.md"]);
    assert!(index.tags_naming("TODO").is_empty());
    assert!(index.tags_naming("kot.png").is_empty());
    assert!(index.tags_naming("assets/kot.png").is_empty());
}

#[test]
fn resolve_tag_keeps_hash_in_name() {
    let mut index = VaultIndex::default();
    index.update("Języki/C#.md", "# C#");
    index.update("A.md", "Uczę się #[[C#]]");
    assert_eq!(index.resolve_tag("C#").as_deref(), Some("Języki/C#.md"));
    assert_eq!(
        index.tag_references("Języki/C#.md"),
        [tag_ref("A.md", Some(0), "c#")]
    );
}

#[test]
fn tag_references() {
    let index = built();
    assert_eq!(
        index.tag_references("Projekty/Dom.md"),
        [
            tag_ref("journals/2026-10-14.md", Some(1), "dom"),
            tag_ref("journals/2026-10-14.md", Some(3), "dom")
        ]
    );
    assert_eq!(
        index.tag_references("Zakupy.md"),
        [
            tag_ref("journals/2026-10-13.md", Some(1), "zakupy"),
            tag_ref("Projekty/Dom.md", Some(3), "zakupy")
        ]
    );
    assert!(index.tag_references("Archiwum/Stare/Dom.md").is_empty());
    assert!(index.tag_references("Notatki.md").is_empty());
    assert!(index.tag_references("assets/salon.png").is_empty());
    assert_eq!(
        strs(&index.tags_to("Projekty/Dom.md")),
        ["journals/2026-10-14.md"]
    );
    assert_eq!(
        strs(&index.tags_to("Zakupy.md")),
        ["Projekty/Dom.md", "Zakupy.md", "journals/2026-10-13.md"]
    );
    assert!(
        !paths_of(&index.backlinks("Zakupy.md")).contains(&"journals/2026-10-13.md".to_owned())
    );
    for m in index.missing_pages().iter() {
        assert!(!m.name.eq_ignore_ascii_case("praca"), "{}", m.name);
    }
}

#[test]
fn tags_naming() {
    let index = built();
    assert_eq!(index.tags_naming("Projekty/Dom.md"), ["dom"]);
    assert_eq!(index.tags_naming("Zakupy.md"), ["zakupy"]);
    assert!(index.tags_naming("Archiwum/Stare/Dom.md").is_empty());
    assert_eq!(index.tags_naming("Praca.md"), ["praca"]);
    assert_eq!(index.tags_naming("praca/raporty.md"), ["praca/raporty"]);
    assert!(index.tags_naming("Inny/Dom.md").is_empty());
    assert!(index.tags_naming("").is_empty());
}

#[test]
fn tag_references_of_missing_pages() {
    let index = built();
    assert_eq!(
        index.tag_references("Praca.md"),
        [
            tag_ref("journals/2026-10-12.md", Some(0), "praca"),
            tag_ref("Notatki.md", Some(3), "praca")
        ]
    );
    assert_eq!(
        index.tag_references("praca/raporty.md"),
        [tag_ref("journals/2026-10-13.md", Some(3), "praca/raporty")]
    );
    assert_eq!(
        index.tag_references("Strony/praca/raporty.md"),
        index.tag_references("praca/raporty.md")
    );
    assert!(index.tag_references("Inne/raporty.md").is_empty());
    assert!(index.tag_references("Inny/Dom.md").is_empty());
    assert_eq!(
        strs(&index.tags_to("Praca.md")),
        ["Notatki.md", "journals/2026-10-12.md"]
    );
    assert_eq!(
        paths_of(&index.backlinks("Nieistniejąca strona.md")),
        ["Notatki.md", "Projekty/Dom.md"]
    );
    assert_eq!(
        paths_of(&index.backlinks("Nowe/Nieistniejąca strona.md")),
        ["Notatki.md", "Projekty/Dom.md"]
    );
    assert!(index.backlinks("Nieistniejąca.md").is_empty());
    assert!(index.backlinks("brak.png").is_empty());
}

#[test]
fn tag_references_page_level() {
    let mut index = VaultIndex::default();
    index.update("Projekt.md", "# Projekt\n\n#projekt sam o sobie");
    index.update(
        "A.md",
        "---\ntags: [Projekt, inne]\n---\n- treść #projekt\n- inna",
    );
    index.update("B.md", "tags:: projekt\n\n- treść");
    index.update(
        "C.md",
        "- zadanie\n  tags:: projekt, x\n- #projekt/dom podtag",
    );
    assert_eq!(
        index.tag_references("Projekt.md"),
        [
            tag_ref("A.md", None, "projekt"),
            tag_ref("A.md", Some(1), "projekt"),
            tag_ref("B.md", None, "projekt"),
            tag_ref("C.md", Some(0), "projekt"),
        ]
    );
    assert_eq!(
        strs(&index.tags_to("Projekt.md")),
        ["A.md", "B.md", "C.md", "Projekt.md"]
    );
}

#[test]
fn tag_references_from_any_folder() {
    let mut index = built();
    index.update("Archiwum/Stare/Notatka.md", "- [[dom]] #dom");
    assert_eq!(
        index
            .resolve_link("dom", "Archiwum/Stare/Notatka.md")
            .as_deref(),
        Some("Archiwum/Stare/Dom.md")
    );
    assert!(index.tag_references("Projekty/Dom.md").contains(&tag_ref(
        "Archiwum/Stare/Notatka.md",
        Some(0),
        "dom"
    )));
    assert!(index.tag_references("Archiwum/Stare/Dom.md").is_empty());
}

#[test]
fn tag_resolution_is_incremental() {
    let mut index = built();
    assert!(index.resolve_tag("praca").is_none());
    index.update("Praca.md", "# Praca");
    assert_eq!(index.resolve_tag("praca").as_deref(), Some("Praca.md"));
    assert_eq!(index.tag_references("Praca.md").len(), 2);
    assert!(has_edge(
        &index.graph(false, false),
        "Notatki.md",
        "Praca.md"
    ));
    index.remove("Praca.md");
    assert!(index.resolve_tag("praca").is_none());
    assert_eq!(index.tag_references("Praca.md").len(), 2); // as a missing page
    assert!(!has_edge(
        &index.graph(false, false),
        "Notatki.md",
        "Praca.md"
    ));
    index.update(
        "Ludzie/Jan Kowalski.md",
        "alias:: Janek, Praca\n\n- Telefon",
    );
    assert_eq!(
        index.resolve_tag("#Praca").as_deref(),
        Some("Ludzie/Jan Kowalski.md")
    );
    assert_eq!(index.tag_references("Ludzie/Jan Kowalski.md").len(), 2);
    assert!(index.tag_references("Praca.md").is_empty());
    let zakupy = content(&index, "Zakupy.md");
    index.rename("Zakupy.md", "Listy/Zakupy.md", &zakupy);
    assert_eq!(
        index.resolve_tag("zakupy").as_deref(),
        Some("Listy/Zakupy.md")
    );
    assert_eq!(index.tag_references("Listy/Zakupy.md").len(), 2);
    assert!(index.tag_references("Zakupy.md").is_empty());
}

#[test]
fn graph_missing_pages_deduplicated() {
    let mut index = VaultIndex::default();
    index.update("A.md", "[[Brak]] [[brak]]");
    let g = index.graph(false, true);
    assert_eq!(g.nodes.len(), 2);
    assert_eq!(g.edges.len(), 1);
    assert_eq!(g.nodes[1].id, "Brak");
    assert_eq!(g.nodes[1].title, "Brak");
}

// ---- changes and notification -------------------------------------------------------------------

#[test]
fn changed_is_coalesced() {
    let mut index = VaultIndex::default();
    let mut spy = 0;
    index.update("a.md", "a");
    index.update("b.md", "b");
    index.remove("a.md");
    assert_eq!(index.version(), 3);
    assert_eq!(spy, 0); // not synchronously
    spy += usize::from(index.take_changed()); // the event loop turns
    assert_eq!(spy, 1);
    spy += usize::from(index.take_changed());
    assert_eq!(spy, 1);
    index.update("b.md", "b"); // unchanged content: no-op
    spy += usize::from(index.take_changed());
    assert_eq!(spy, 1);
    assert_eq!(index.version(), 3);
    index.remove("nothing.md");
    spy += usize::from(index.take_changed());
    assert_eq!(spy, 1);
}

#[test]
fn batches_emit_once_at_the_end() {
    let mut index = VaultIndex::default();
    let mut spy = 0;
    index.begin_batch(Links::Now);
    index.update("a.md", "a");
    index.begin_batch(Links::Now);
    index.update("b.md", "b");
    spy += usize::from(index.end_batch(Links::Now));
    spy += usize::from(index.take_changed());
    assert_eq!(spy, 0); // still inside the outer batch
    spy += usize::from(index.end_batch(Links::Now));
    assert_eq!(spy, 1); // the outermost end_batch()
    spy += usize::from(index.take_changed());
    assert_eq!(spy, 1);
    index.begin_batch(Links::Now);
    spy += usize::from(index.end_batch(Links::Now)); // nothing changed
    assert_eq!(spy, 1);
    spy += usize::from(index.end_batch(Links::Now)); // unbalanced: ignored
    assert_eq!(spy, 1);
}

#[test]
fn clear_forgets_everything() {
    let mut index = built();
    let _ = index.take_changed();
    index.clear();
    assert!(index.paths().is_empty());
    assert!(index.attachments().is_empty());
    assert!(index.tags().is_empty());
    assert!(index.tasks().is_empty());
    assert!(index.search("dom", DEFAULT_SEARCH_LIMIT).is_empty());
    assert!(index.resolve_link("Dom", "").is_none());
    assert!(index.block_by_id("plan01").is_none());
    assert!(index.take_changed());
    build(&mut index);
    assert_eq!(index.paths().len(), 9);
    assert_eq!(index.backlinks("Projekty/Dom.md").len(), 7);
}

#[test]
fn empty_notes_are_not_unknown() {
    let mut index = VaultIndex::default();
    index.update("Pusta.md", "");
    assert!(index.contains("Pusta.md"));
    assert_eq!(index.content("Pusta.md").as_deref(), Some(""));
    assert!(index.content("Brak.md").is_none());
    let v = index.version();
    index.update("Pusta.md", "");
    assert_eq!(index.version(), v);
}

#[test]
fn updates_replace_everything() {
    let mut index = VaultIndex::default();
    index.update("Strona.md", "- [ ] stare #tagA ^b1\n- [[Cel]]");
    index.update("Cel.md", "x");
    assert_eq!(index.tasks().len(), 1);
    assert_eq!(index.tags()[0].tag, "taga");
    assert!(index.block_by_id("b1").is_some());
    assert_eq!(index.backlinks("Cel.md").len(), 1);
    index.update("Strona.md", "- nowe #tagB");
    assert!(index.tasks().is_empty());
    assert_eq!(index.tags().len(), 1);
    assert_eq!(index.tags()[0].tag, "tagb");
    assert!(index.block_by_id("b1").is_none());
    assert!(index.backlinks("Cel.md").is_empty());
    assert_eq!(&*index.suggest_pages("", 20)[0].path, "Strona.md"); // most recent
}

fn malformed_rows() -> Vec<(&'static str, String)> {
    let mut deep = String::new();
    for i in 0..300 {
        deep += &format!("{}- poziom {i} [[A]]\n", "\t".repeat(i));
    }
    vec![
        ("empty", String::new()),
        // Lone surrogates reach Rust as U+FFFD (the facade).
        (
            "lone surrogates",
            "- [[Strona\u{fffd}]] #tag\u{fffd} żółw".to_owned(),
        ),
        ("nul characters", "- tekst \0 [[A]] \0\n- ((id".to_owned()),
        (
            "crlf",
            "---\r\naliases: [Ala]\r\n---\r\n- [[A]] ^x1\r\n- ((x1)) żółw\r\n".to_owned(),
        ),
        (
            "lone cr",
            "- a\r- [[B]]\r- [ ] task 📅 2026-10-15".to_owned(),
        ),
        (
            "unclosed constructs",
            "- [[abc\n- ((\n- ![[\n```\nkod bez końca\n- #".to_owned(),
        ),
        (
            "only frontmatter",
            "---\ntags: [a, b]\naliases: x\n---".to_owned(),
        ),
        ("broken frontmatter", "---\n: : :\n- [[A]]".to_owned()),
        ("huge line", format!("- {}", "słowo [[A]] #t ".repeat(5000))),
        ("deep nesting", deep),
        ("binary-ish", format!("{}\x7f\x1b[0m", "\x01".repeat(256))),
    ]
}

fn first_chars(s: &str, n: usize) -> String {
    // QString::left counts UTF-16 units; never split a character here.
    let mut units = 0;
    let mut out = String::new();
    for c in s.chars() {
        units += c.len_utf16();
        if units > n {
            break;
        }
        out.push(c);
    }
    out
}

#[test]
fn malformed_input_is_handled() {
    for (name, content) in malformed_rows() {
        let mut index = VaultIndex::default();
        index.update("A.md", "Strona A");
        index.update("Zły plik.md", &content);
        index.update("Inny.md", &format!("[[Zły plik]] Zły plik\n\n{content}"));
        assert!(index.note("Zły plik.md").is_some(), "{name}");
        assert_eq!(index.paths().len(), 3, "{name}");
        for p in index.paths().iter() {
            index.backlinks(p);
            index.links_to(p);
            index.outgoing_links(p);
            assert!(index.unlinked_references(p).len() <= MAX_UNLINKED_REFERENCES);
        }
        index.tags();
        index.tasks();
        index.reminders();
        index.missing_pages();
        index.search("słowo żółw", DEFAULT_SEARCH_LIMIT);
        index.search(&first_chars(&content, 200), DEFAULT_SEARCH_LIMIT);
        index.suggest_pages(&first_chars(&content, 50), 20);
        index.suggest_blocks(&first_chars(&content, 50), 20);
        let g = index.graph(true, true);
        let degree_sum: usize = g.nodes.iter().map(|n| n.degree).sum();
        assert_eq!(degree_sum, 2 * g.edges.len(), "{name}");
        assert!(!index.backlinks("Zły plik.md").is_empty(), "{name}");
        index.rename("Zły plik.md", "Dobry plik.md", &content);
        index.remove("Dobry plik.md");
        assert_eq!(index.paths().len(), 2, "{name}");
    }
}

#[test]
fn note_data_is_consistent_after_many_edits() {
    let mut incremental = built();
    incremental.update(
        "Projekty/Dom.md",
        "---\naliases: [Remont]\n---\n- [ ] nowe #zakupy ^plan01",
    );
    incremental.remove("Notatki.md");
    let zakupy = content(&incremental, "Zakupy.md");
    incremental.rename("Zakupy.md", "Listy/Zakupy.md", &zakupy);
    incremental.update("Nieistniejąca strona.md", "teraz istnieje [[Dom Jana]]");

    let mut fresh = VaultIndex::default();
    for p in incremental.paths().iter() {
        fresh.update(p, &content(&incremental, p));
    }
    for p in incremental.attachments().iter() {
        fresh.update(p, "");
    }

    assert_eq!(strs(&incremental.paths()), strs(&fresh.paths()));
    for p in fresh.paths().iter() {
        assert_eq!(
            paths_of(&incremental.backlinks(p)),
            paths_of(&fresh.backlinks(p))
        );
        assert_eq!(incremental.links_to(p), fresh.links_to(p));
        let a = incremental.outgoing_links(p);
        let b = fresh.outgoing_links(p);
        assert_eq!(a.len(), b.len());
        for i in 0..a.len() {
            assert_eq!(a[i].target, b[i].target);
        }
    }
    assert_eq!(
        incremental.missing_pages().len(),
        fresh.missing_pages().len()
    );
    let (ti, tf) = (incremental.tags(), fresh.tags());
    assert_eq!(ti.len(), tf.len());
    for i in 0..tf.len() {
        assert_eq!(ti[i].tag, tf[i].tag);
        assert_eq!(ti[i].count, tf[i].count);
        assert_eq!(ti[i].paths, tf[i].paths);
    }
    assert_eq!(
        incremental.graph(true, true).edges.len(),
        fresh.graph(true, true).edges.len()
    );
    let mut all: Vec<String> = strs(&fresh.paths());
    all.push("Praca.md".into());
    all.push("praca/raporty.md".into());
    for p in &all {
        assert_eq!(incremental.tag_references(p), fresh.tag_references(p));
        assert_eq!(incremental.tags_to(p), fresh.tags_to(p));
    }
    for t in tf.iter() {
        assert_eq!(incremental.resolve_tag(&t.tag), fresh.resolve_tag(&t.tag));
    }
}

// ---- what a change replaced ---------------------------------------------------------------------

#[test]
fn a_changed_note_is_recorded_as_it_was_before_its_first_change() {
    let mut index = VaultIndex::new(VaultConfig::default());
    index.update("Żółw.md", "- [ ] nakarmić żółwia\n");
    index.update("Łąka.md", "kwiaty\n");
    assert!(index.take_replaced().is_empty(), "nothing is kept unasked");
    assert!(!index.records_replaced());

    index.record_replaced(true);
    assert!(index.records_replaced());
    index.update("Żółw.md", "- [ ] nakarmić żółwia\n"); // the same text: no change
    assert!(index.take_replaced().is_empty());

    index.update("Żółw.md", "- [/] nakarmić żółwia\n");
    index.update("Żółw.md", "- [x] nakarmić żółwia\n");
    index.update("Nowa.md", "świeża\n");
    index.remove("Łąka.md");
    let replaced = index.take_replaced();
    let paths: Vec<&str> = replaced.keys().map(|p| &**p).collect();
    assert_eq!(paths, ["Nowa.md", "Łąka.md", "Żółw.md"]);
    let before = replaced["Żółw.md"].as_ref().expect("it was there");
    assert_eq!(&*before.content, "- [ ] nakarmić żółwia\n");
    assert_eq!(before.note.tasks[0].status, TaskStatus::Todo);
    assert_eq!(&*replaced["Łąka.md"].as_ref().unwrap().content, "kwiaty\n");
    assert!(replaced["Nowa.md"].is_none(), "it was not there");
    assert!(index.take_replaced().is_empty(), "taken once");
}

#[test]
fn a_rename_replaces_both_paths_and_a_new_parse_replaces_nothing() {
    let mut index = VaultIndex::new(VaultConfig::default());
    index.update("Stara.md", "treść\n");
    index.record_replaced(true);
    index.set_time_zone(jiff::tz::TimeZone::fixed(jiff::tz::offset(2)));
    assert!(index.take_replaced().is_empty(), "the text did not change");

    index.rename("Stara.md", "Nowa.md", "treść\n");
    let replaced = index.take_replaced();
    assert_eq!(&*replaced["Stara.md"].as_ref().unwrap().content, "treść\n");
    assert!(replaced["Nowa.md"].is_none());

    index.record_replaced(false);
    index.update("Nowa.md", "inna\n");
    assert!(index.take_replaced().is_empty());
}

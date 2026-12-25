//! `tests/core/markdown/tst_markdown_parse.cpp`, every function: parse_note on a realistic mixed
//! note and on focused features, robustness, the block structure parser (`structure_p.h`) and
//! find_note_tags. Offsets are bytes (the C++ compares slices, so the expectations are unchanged).
//!
//! Left out: the second half of `defaultReminderTime` (an invalid `QTime` as the default reminder
//! time: a `jiff::civil::Time` is always valid).

use std::collections::BTreeSet;
use std::time::Instant;

use brulion_dates::{Date, DateSpec};
use brulion_markdown::structure::{
    LineRole, Node, Structure, StructureOptions, is_table_start, match_list_marker, node_at_line,
    parse_structure, pre_order,
};
use brulion_markdown::*;
use brulion_text::split_lines;
use jiff::civil::{date, time};
use jiff::tz::TimeZone;

/// A realistic note mixing Obsidian (frontmatter, Tasks emoji, callouts) and Logseq syntax.
const FIXTURE: &str = r##"---
title: Tydzień 42
tags: [projekt, "Dom/Remont"]
aliases:
  - Remont łazienki
  - Łazienka
created: 2026-10-14
related: "[[Budżet]]"
---
type:: plan
status:: [[W toku]]

# Remont łazienki #dom

Plan prac na ten tydzień. Zobacz [[Budżet#Koszty|koszty]] i [instrukcję](docs/Instrukcja%20montażu.md#Krok%202). ^plan

## Zadania

- [ ] Kupić płytki 📅 2026-10-16 ⏫ #zakupy/budowlane
  - [x] Zmierzyć ścianę ✅ 2026-10-13
  - [/] Wybrać fugę ⏳ 2026-10-15 10:00 🛫 2026-10-14
  - [-] Zamówić kuriera ❌ 2026-10-12
  - [>] Zapytać sąsiada
- [ ] Zapłacić fakturę 📅 2026-10-20 🔁 co miesiąc ⏰! 2026-10-20 08:00 ^faktura
  kwota:: 1200 zł
  tags:: [[Finanse]], #rachunki
- TODO [#B] Zadzwonić do hydraulika
  SCHEDULED: <2026-10-15 Thu 09:00 .+1w>
  id:: 64f0a1b2-0000-4c4c-8888-123456789abc
- LATER Przeczytać ((faktura)) i !((plan))
- Spotkanie z ekipą ⏰ 2026-10-15 (@2026-10-15 07:30)

> [!warning] Uwaga
> - [ ] Wyłączyć wodę ⏰ 2026-10-16 07:00
> Tekst z #ostrzeżenie

```calc
płytki = 12 * 45 zł
- [ ] nie zadanie #nie-tag [[Nie link]] ⏰ 2026-10-15 10:00
```

| Pozycja | Cena |
|---|---|
| [[Płytki]] | =120*12 |
^koszty

%% Ukryty [[Komentarz]] #ukryty %%
Odnośnik https://sklep.example.com/plytki?id=5. `#kod` i \#escaped.

---
Stopka
"##;

const PATH: &str = "Projekty/Remont łazienki.md";

fn parse(path: &str, content: &str) -> ParsedNote {
    parse_note(path, content, &VaultConfig::default(), &TimeZone::UTC)
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn kind_name(k: BlockKind) -> &'static str {
    match k {
        BlockKind::ListItem => "listItem",
        BlockKind::Paragraph => "paragraph",
        BlockKind::Heading => "heading",
        BlockKind::Code => "code",
        BlockKind::Table => "table",
        BlockKind::Quote => "quote",
        BlockKind::Callout => "callout",
        BlockKind::Rule => "hr",
        BlockKind::Html => "html",
        BlockKind::Frontmatter => "frontmatter",
    }
}

fn status_name(s: TaskStatus) -> &'static str {
    match s {
        TaskStatus::Todo => "todo",
        TaskStatus::Doing => "doing",
        TaskStatus::Done => "done",
        TaskStatus::Cancelled => "cancelled",
        TaskStatus::Deferred => "deferred",
    }
}

fn priority_name(p: Priority) -> &'static str {
    match p {
        Priority::None => "",
        Priority::Lowest => "lowest",
        Priority::Low => "low",
        Priority::Medium => "medium",
        Priority::High => "high",
        Priority::Highest => "highest",
    }
}

fn spec(s: &Option<DateSpec>) -> String {
    s.map(|s| s.to_string()).unwrap_or_default()
}

fn date_str(d: Option<Date>) -> String {
    d.map(|d| d.strftime("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// "status|marker|text|line|due|scheduled|start|created|done|cancelled|recurrence|priority"
fn describe_task(t: &Task) -> String {
    [
        status_name(t.status).to_string(),
        t.marker.clone(),
        t.text.clone(),
        t.line.to_string(),
        spec(&t.due),
        spec(&t.scheduled),
        spec(&t.start),
        date_str(t.created),
        date_str(t.done_date),
        date_str(t.cancelled_date),
        t.recurrence.clone(),
        priority_name(t.priority).to_string(),
    ]
    .join("|")
}

fn describe_tasks(n: &ParsedNote) -> Vec<String> {
    n.tasks.iter().map(|t| describe_task(t)).collect()
}

/// "at|alarm|text|line|recurrence"
fn describe_reminder(r: &Reminder) -> String {
    [
        r.at.to_string(),
        if r.alarm {
            "alarm".into()
        } else {
            String::new()
        },
        r.text.clone(),
        r.line.to_string(),
        r.recurrence.clone(),
    ]
    .join("|")
}

fn describe_reminders(n: &ParsedNote) -> Vec<String> {
    n.reminders.iter().map(describe_reminder).collect()
}

fn link_kind(k: LinkKind) -> &'static str {
    match k {
        LinkKind::Wiki => "wiki",
        LinkKind::Embed => "embed",
        LinkKind::BlockRef => "blockref",
        LinkKind::BlockEmbed => "blockembed",
        LinkKind::Markdown => "markdown",
        LinkKind::Url => "url",
    }
}

fn by_line(n: &ParsedNote, line: usize) -> &Block {
    n.blocks
        .iter()
        .find(|b| b.line == line)
        .unwrap_or_else(|| panic!("no block at line {line}"))
}

fn root_labels(n: &ParsedNote) -> Vec<String> {
    n.blocks
        .iter()
        .filter(|b| b.parent.is_none())
        .map(|b| format!("{}@{}", kind_name(b.kind), b.line))
        .collect()
}

fn line_count(s: &str) -> usize {
    split_lines(s).len()
}

/// Structural invariants of a parsed note (checked on every fuzz input too).
fn check_invariants(note: &ParsedNote, content: &str) -> Result<(), String> {
    let lines = line_count(content);
    for (i, b) in note.blocks.iter().enumerate() {
        if b.line > b.own_end_line || b.own_end_line > b.end_line || b.end_line >= lines {
            return Err(format!("line range of block {i}"));
        }
        if let Some(pi) = b.parent {
            let p = &note.blocks[pi];
            if pi >= i
                || b.line < p.line
                || b.end_line > p.end_line
                || b.depth <= p.depth
                || !p.children.contains(&i)
            {
                return Err(format!("parent of block {i}"));
            }
        }
        for &c in &b.children {
            if c <= i || note.blocks[c].parent != Some(i) {
                return Err(format!("children of block {i}"));
            }
        }
    }
    for l in &note.links {
        if l.from >= l.to || l.to > content.len() {
            return Err("link range".into());
        }
    }
    for (id, &i) in &note.block_ids {
        if i >= note.blocks.len() || note.blocks[i].id != *id {
            return Err(format!("block id {id}"));
        }
    }
    Ok(())
}

// --- structure helpers ---------------------------------------------------------------------------

fn node_label(st: &Structure<'_>, n: usize) -> String {
    let node = &st.nodes[n];
    let mut label = format!("{}@{}-{}", kind_name(node.kind), node.line, node.end_line);
    if node.own_end_line != node.end_line {
        label += &format!("({})", node.own_end_line);
    }
    label += &format!(":d{}", node.depth);
    if !node.children.is_empty() {
        let kids: Vec<String> = node.children.iter().map(|&c| node_label(st, c)).collect();
        label += &format!("[{}]", kids.join(","));
    }
    label
}

fn structure(src: &str) -> Structure<'_> {
    parse_structure(src, StructureOptions::default())
}

fn outline(src: &str) -> String {
    let st = structure(src);
    st.roots
        .iter()
        .map(|&r| node_label(&st, r))
        .collect::<Vec<_>>()
        .join(", ")
}

fn own_lines(n: &Node) -> Vec<usize> {
    n.own.iter().map(|l| l.view.line).collect()
}

fn roles(n: &Node) -> String {
    n.own
        .iter()
        .map(|l| match l.role {
            LineRole::Text => "text",
            LineRole::Code => "code",
            LineRole::Fence => "fence",
            LineRole::Blank => "blank",
            LineRole::Meta => "meta",
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn prop<'a>(p: &'a Properties, key: &str) -> &'a Value {
    p.get(key).unwrap_or(&Value::Null)
}

// --- realistic mixed note ------------------------------------------------------------------------

#[test]
fn fixture_title_frontmatter_properties() {
    let note = parse(PATH, FIXTURE);
    assert_eq!(note.title, "Remont łazienki");
    assert_eq!(note.path, PATH);
    let s = |t: &str| Value::String(t.into());
    let fm: VariantMap = [
        ("title", s("Tydzień 42")),
        ("tags", Value::List(vec![s("projekt"), s("Dom/Remont")])),
        (
            "aliases",
            Value::List(vec![s("Remont łazienki"), s("Łazienka")]),
        ),
        ("created", s("2026-10-14")),
        ("related", s("[[Budżet]]")),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    assert_eq!(note.frontmatter, fm);
    assert_eq!(note.properties.len(), 7);
    assert_eq!(prop(&note.properties, "title"), &s("Tydzień 42"));
    assert_eq!(
        prop(&note.properties, "tags").to_string_list(),
        strings(&["projekt", "Dom/Remont"])
    );
    assert_eq!(
        prop(&note.properties, "aliases").to_string_list(),
        strings(&["Remont łazienki", "Łazienka"])
    );
    assert_eq!(prop(&note.properties, "created"), &s("2026-10-14"));
    assert_eq!(prop(&note.properties, "related"), &s("[[Budżet]]"));
    assert_eq!(prop(&note.properties, "type"), &s("plan"));
    assert_eq!(
        prop(&note.properties, "status").to_string_list(),
        strings(&["W toku"])
    );
    assert_eq!(note.aliases, strings(&["Remont łazienki", "Łazienka"]));
    assert!(note.journal_date.is_none());
}

#[test]
fn fixture_tags() {
    let note = parse(PATH, FIXTURE);
    assert_eq!(
        note.tags,
        strings(&[
            "projekt",
            "dom/remont",
            "dom",
            "zakupy/budowlane",
            "rachunki",
            "finanse",
            "ostrzeżenie"
        ])
    );
}

#[test]
fn fixture_links() {
    let note = parse(PATH, FIXTURE);
    let summary: Vec<String> = note
        .links
        .iter()
        .map(|l| {
            format!(
                "{}|{}|{}|{}",
                link_kind(l.kind),
                l.target,
                if l.heading.is_empty() {
                    &l.block_id
                } else {
                    &l.heading
                },
                l.display
            )
        })
        .collect();
    assert_eq!(
        summary,
        strings(&[
            "wiki|Budżet||",
            "wiki|W toku||",
            "wiki|Budżet|Koszty|koszty",
            "markdown|docs/Instrukcja montażu.md|Krok 2|instrukcję",
            "wiki|Finanse||",
            "blockref|faktura|faktura|",
            "blockembed|plan|plan|",
            "wiki|Płytki||",
            "url|https://sklep.example.com/plytki?id=5||"
        ])
    );
    let lines: Vec<&str> = FIXTURE.split('\n').collect();
    for l in &note.links {
        let src = &FIXTURE[l.from..l.to];
        assert!(!src.is_empty());
        assert!(lines[l.line].contains(src), "{src}");
    }
    assert_eq!(note.links[0].line, 7);
}

#[test]
fn fixture_outline() {
    let note = parse(PATH, FIXTURE);
    assert_eq!(
        root_labels(&note),
        strings(&[
            "frontmatter@0",
            "frontmatter@9",
            "heading@12",
            "paragraph@14",
            "heading@16",
            "listItem@18",
            "listItem@23",
            "listItem@26",
            "listItem@29",
            "listItem@30",
            "callout@32",
            "code@36",
            "table@41",
            "paragraph@47",
            "hr@49",
            "paragraph@50"
        ])
    );
    let first = by_line(&note, 18);
    assert_eq!(first.own_end_line, 18);
    assert_eq!(first.end_line, 22);
    assert_eq!(first.depth, 0);
    let kids: Vec<String> = first
        .children
        .iter()
        .map(|&c| format!("{}:{}", note.blocks[c].line, note.blocks[c].depth))
        .collect();
    assert_eq!(kids, strings(&["19:1", "20:1", "21:1", "22:1"]));
    for i in 1..note.blocks.len() {
        assert!(note.blocks[i - 1].line <= note.blocks[i].line);
    }
    check_invariants(&note, FIXTURE).unwrap();
}

#[test]
fn fixture_block_text() {
    let note = parse(PATH, FIXTURE);
    assert_eq!(by_line(&note, 12).text, "Remont łazienki #dom");
    assert_eq!(
        by_line(&note, 14).text,
        "Plan prac na ten tydzień. Zobacz [[Budżet#Koszty|koszty]] i [instrukcję](docs/Instrukcja%20montażu.md#Krok%202)."
    );
    assert_eq!(by_line(&note, 18).text, "Kupić płytki #zakupy/budowlane");
    assert_eq!(by_line(&note, 23).text, "Zapłacić fakturę");
    assert_eq!(by_line(&note, 26).text, "Zadzwonić do hydraulika");
    assert_eq!(by_line(&note, 30).text, "Spotkanie z ekipą");
    assert_eq!(by_line(&note, 32).text, "Uwaga");
    assert_eq!(
        by_line(&note, 36).text,
        "płytki = 12 * 45 zł\n- [ ] nie zadanie #nie-tag [[Nie link]] ⏰ 2026-10-15 10:00"
    );
    assert_eq!(by_line(&note, 36).lang, "calc");
    assert_eq!(
        by_line(&note, 41).text,
        "| Pozycja | Cena |\n|---|---|\n| [[Płytki]] | =120*12 |"
    );
    let lines: Vec<&str> = FIXTURE.split('\n').collect();
    assert_eq!(by_line(&note, 23).raw, lines[23..26].join("\n"));
}

#[test]
fn fixture_tasks() {
    let note = parse(PATH, FIXTURE);
    assert_eq!(
        describe_tasks(&note),
        strings(&[
            "todo| |Kupić płytki #zakupy/budowlane|18|2026-10-16|||||||high",
            "done|x|Zmierzyć ścianę|19|||||2026-10-13|||",
            "doing|/|Wybrać fugę|20||2026-10-15 10:00|2026-10-14|||||",
            "cancelled|-|Zamówić kuriera|21||||||2026-10-12||",
            "deferred|>|Zapytać sąsiada|22||||||||",
            "todo| |Zapłacić fakturę|23|2026-10-20||||||every month|",
            "todo|TODO|Zadzwonić do hydraulika|26||2026-10-15 09:00|||||every week when done|medium",
            "todo|LATER|Przeczytać ((faktura)) i !((plan))|29||||||||",
            "todo| |Wyłączyć wodę|33||||||||",
        ])
    );
}

#[test]
fn fixture_reminders() {
    let note = parse(PATH, FIXTURE);
    assert_eq!(
        describe_reminders(&note),
        strings(&[
            "2026-10-20 08:00|alarm|Zapłacić fakturę|23|every month",
            "2026-10-15 09:00||Spotkanie z ekipą|30|",
            "2026-10-15 07:30||Spotkanie z ekipą|30|",
            "2026-10-16 07:00||Wyłączyć wodę\nTekst z #ostrzeżenie|33|"
        ])
    );
}

#[test]
fn fixture_properties_and_ids() {
    let note = parse(PATH, FIXTURE);
    assert!(note.block_ids.contains_key("faktura"));
    let faktura = &note.blocks[note.block_ids["faktura"]];
    assert_eq!(faktura.line, 23);
    assert_eq!(faktura.properties.len(), 2);
    assert_eq!(
        prop(&faktura.properties, "kwota"),
        &Value::String("1200 zł".into())
    );
    assert_eq!(
        prop(&faktura.properties, "tags").to_string_list(),
        strings(&["Finanse", "rachunki"])
    );
    assert_eq!(faktura.tags, strings(&["rachunki", "finanse"]));
    assert_eq!(
        note.blocks[note.block_ids["plan"]].kind,
        BlockKind::Paragraph
    );
    assert_eq!(
        note.blocks[note.block_ids["64f0a1b2-0000-4c4c-8888-123456789abc"]].line,
        26
    );
    assert_eq!(note.blocks[note.block_ids["koszty"]].kind, BlockKind::Table);
    let mut ids: Vec<String> = note.block_ids.keys().cloned().collect();
    ids.sort();
    assert_eq!(
        ids,
        strings(&[
            "64f0a1b2-0000-4c4c-8888-123456789abc",
            "faktura",
            "koszty",
            "plan"
        ])
    );
    let callout = by_line(&note, 32);
    assert_eq!(callout.properties.len(), 1);
    assert_eq!(
        prop(&callout.properties, "callouttype"),
        &Value::String("warning".into())
    );
}

#[test]
fn fixture_headings() {
    let note = parse(PATH, FIXTURE);
    assert_eq!(note.headings.len(), 2);
    assert_eq!(note.headings[0].level, 1);
    assert_eq!(note.headings[0].text, "Remont łazienki #dom");
    assert_eq!(note.headings[0].line, 12);
    assert_eq!(note.headings[1].level, 2);
    assert_eq!(note.headings[1].text, "Zadania");
    assert_eq!(note.headings[1].line, 16);
}

#[test]
fn fixture_crlf() {
    let note = parse(PATH, FIXTURE);
    let crlf = FIXTURE.replace('\n', "\r\n");
    let n2 = parse(PATH, &crlf);
    assert_eq!(describe_tasks(&n2), describe_tasks(&note));
    assert_eq!(describe_reminders(&n2), describe_reminders(&note));
    assert_eq!(n2.tags, note.tags);
    assert_eq!(n2.blocks.len(), note.blocks.len());
    for (a, b) in n2.blocks.iter().zip(&note.blocks) {
        assert_eq!(a.kind, b.kind);
        assert_eq!(a.line, b.line);
        assert_eq!(a.end_line, b.end_line);
        assert_eq!(a.text, b.text);
    }
    assert_eq!(n2.links.len(), note.links.len());
    for (a, b) in n2.links.iter().zip(&note.links) {
        assert_eq!(&crlf[a.from..a.to], &FIXTURE[b.from..b.to]);
        assert_eq!(a.line, b.line);
    }
    check_invariants(&n2, &crlf).unwrap();
}

// --- focused features ----------------------------------------------------------------------------

#[test]
fn empty_notes() {
    for s in ["", "\n\n", "   \r\n\t"] {
        let n = parse("Pusta.md", s);
        assert!(n.blocks.is_empty(), "{s:?}");
        assert_eq!(n.title, "Pusta");
        assert!(n.tags.is_empty());
    }
}

#[test]
fn journal_date() {
    assert_eq!(
        parse("journals/2026-10-14.md", "- x").journal_date,
        Some(date(2026, 10, 14))
    );
    let cfg = VaultConfig {
        journals_folder: "Dziennik".into(),
        journal_file_format: "yyyy_MM_dd".into(),
        ..VaultConfig::default()
    };
    assert_eq!(
        parse_note("Dziennik/2026_10_14.md", "", &cfg, &TimeZone::UTC).journal_date,
        Some(date(2026, 10, 14))
    );
    assert!(
        parse_note("journals/2026_10_14.md", "", &cfg, &TimeZone::UTC)
            .journal_date
            .is_none()
    );
}

#[test]
fn default_reminder_time() {
    let cfg = VaultConfig {
        default_reminder_time: time(7, 15, 0, 0),
        ..VaultConfig::default()
    };
    assert_eq!(
        parse_note("a.md", "x ⏰ 2026-10-15", &cfg, &TimeZone::UTC).reminders[0]
            .at
            .to_string(),
        "2026-10-15 07:15"
    );
    // (An invalid default time cannot be written: jiff's `Time` is always valid.)
    assert_eq!(
        parse("a.md", "x ⏰ 2026-10-15").reminders[0].at.to_string(),
        "2026-10-15 09:00"
    );
}

#[test]
fn reminders_anywhere_but_code() {
    let src = "# Spotkanie ⏰ 2026-10-15 10:00\n\nAkapit\ndruga linia ⏰! 2026-10-16 06:30 🔁 every day\n\n`⏰ 2026-10-17 09:00`\n\n```\n⏰ 2026-10-18 09:00\n```";
    assert_eq!(
        describe_reminders(&parse("a.md", src)),
        strings(&[
            "2026-10-15 10:00||Spotkanie|0|",
            "2026-10-16 06:30|alarm|Akapit\ndruga linia|3|every day"
        ])
    );
}

/// What starts inside a formula is part of the formula for the index as in the editor (SYNTAX
/// §11): tags, links, task dates and reminders there do not count; outside they do.
#[test]
fn formulas_hide_indexed_syntax() {
    #[allow(clippy::type_complexity)]
    let rows: &[(&str, &str, &[&str], &[&str], &str, &str, &[&str])] = &[
        (
            "tags and links",
            "Wzór $x \\in A #B$ i $[[Strona]]$, poza nim #pilne i [[Budżet]]",
            &["pilne"],
            &["Budżet"],
            "",
            "",
            &[],
        ),
        (
            "task date inside",
            "- [ ] Zapłacić $📅 2026-10-30$ do końca",
            &[],
            &[],
            "Zapłacić $📅 2026-10-30$ do końca",
            "",
            &[],
        ),
        (
            "task date and reminder outside",
            "- [ ] Zapłacić $x$ 📅 2026-10-30 ⏰ 2026-10-22 09:00",
            &[],
            &[],
            "Zapłacić $x$",
            "2026-10-30",
            &["2026-10-22 09:00"],
        ),
        (
            "reminder inside",
            "Spotkanie $⏰ 2026-10-22 09:00$ #ważne",
            &["ważne"],
            &[],
            "",
            "",
            &[],
        ),
        // The editor shows a list item with its blank lines and code: they end an inline formula.
        (
            "blank line in an item",
            "- a $x\n\n  #tag$",
            &["tag"],
            &[],
            "",
            "",
            &[],
        ),
        (
            "code in an item",
            "- a $x\n  ```\n  kod\n  ```\n  #tag$",
            &["tag"],
            &[],
            "",
            "",
            &[],
        ),
        // Table cells are shown one by one: no formula spans cells or rows.
        (
            "table cells",
            "| Usługa | Cena |\n|---|---|\n| [[Netflix]] | $15 |\n| [[Spotify]] #muzyka | 10$ |\n| $x #y$ | =A1 |",
            &["muzyka"],
            &["Netflix", "Spotify"],
            "",
            "",
            &[],
        ),
        // A formula right after the checkbox is the task's text.
        (
            "formula first in a task",
            "- [ ] $x^2$ policzyć 📅 2026-10-30",
            &[],
            &[],
            "$x^2$ policzyć",
            "2026-10-30",
            &[],
        ),
        (
            "display formula over a blank line",
            "- $$a\n\n  #b [[Ukryta]]$$ #c",
            &["c"],
            &[],
            "",
            "",
            &[],
        ),
    ];
    for (name, src, tags, links, task_text, due, reminders) in rows {
        let n = parse("a.md", src);
        assert_eq!(n.tags, strings(tags), "{name}");
        let targets: Vec<String> = n.links.iter().map(|l| l.target.clone()).collect();
        assert_eq!(targets, strings(links), "{name}");
        assert_eq!(
            n.tasks.first().map(|t| t.text.clone()).unwrap_or_default(),
            *task_text,
            "{name}"
        );
        assert_eq!(
            n.tasks.first().map(|t| spec(&t.due)).unwrap_or_default(),
            *due,
            "{name}"
        );
        let at: Vec<String> = n.reminders.iter().map(|r| r.at.to_string()).collect();
        assert_eq!(at, strings(reminders), "{name}");
    }
}

#[test]
fn formula_lines_are_no_properties() {
    let n = parse("a.md", "$$\nf:: x \\cdot y\n$$\n\nklucz:: wartość");
    assert_eq!(n.blocks.len(), 2);
    assert!(n.blocks[0].properties.is_empty());
    assert_eq!(n.blocks[0].text, "$$\nf:: x \\cdot y\n$$");
    assert_eq!(
        prop(&n.blocks[1].properties, "klucz").to_qstring(),
        "wartość"
    );
}

#[test]
fn block_ids_survive_false_formulas() {
    // A price on one line and a `$` on a later one make a formula (SYNTAX §11) that hides the
    // tags inside it, but never the block's id, which references point to, or its folding.
    let a = parse("a.md", "- Cena $5 #a ^abc123\n  razem 15$");
    assert_eq!(a.blocks.len(), 1);
    assert_eq!(a.blocks[0].id, "abc123");
    assert!(a.tags.is_empty());
    assert_eq!(a.blocks[0].text, "Cena $5 #a\nrazem 15$");
    let b = parse(
        "a.md",
        "- Cena $5\n  id:: 6512-abcd\n  collapsed:: true\n  razem 15$\n  - dziecko",
    );
    assert_eq!(b.blocks.len(), 2);
    assert_eq!(b.blocks[0].id, "6512-abcd");
    assert_eq!(
        prop(&b.blocks[0].properties, "collapsed").to_qstring(),
        "true"
    );
    assert_eq!(b.blocks[0].text, "Cena $5\nrazem 15$");
}

#[test]
fn polish_and_nested_tags() {
    let n = parse(
        "a.md",
        "Lista #zakupy/spożywcze i #Żółw oraz #[[Lista życzeń]]",
    );
    assert_eq!(
        n.tags,
        strings(&["zakupy/spożywcze", "żółw", "lista życzeń"])
    );
    assert_eq!(n.blocks[0].tags, n.tags);
}

#[test]
fn frontmatter_tag_forms() {
    assert_eq!(
        parse("a.md", "---\ntags: a, b c\n---\n").tags,
        strings(&["a", "b", "c"])
    );
    assert_eq!(
        parse("a.md", "---\ntags: \"#a #b\"\n---\n").tags,
        strings(&["a", "b"])
    );
    // " #" starts a comment
    assert_eq!(
        parse("a.md", "---\ntags: a, #b\n---\n").tags,
        strings(&["a"])
    );
    assert_eq!(
        parse("a.md", "---\ntag: [X, \"#y\"]\n---\n").tags,
        strings(&["x", "y"])
    );
    assert_eq!(
        parse("a.md", "---\ntags:\n  - Praca\n  - praca\n---\n").tags,
        strings(&["praca"])
    );
}

#[test]
fn aliases() {
    assert_eq!(
        parse("a.md", "---\nalias: Jeden, Dwa\n---\n").aliases,
        strings(&["Jeden", "Dwa"])
    );
    assert_eq!(
        parse("a.md", "alias:: [[Trzy]], Cztery\n\n- x").aliases,
        strings(&["Trzy", "Cztery"])
    );
}

#[test]
fn logseq_page_properties() {
    let n = parse(
        "a.md",
        "tags:: [[Książki]], fantastyka\nautor:: [[Lem]]\n\n- Solaris",
    );
    assert_eq!(n.properties.len(), 2);
    assert_eq!(
        prop(&n.properties, "tags").to_string_list(),
        strings(&["Książki", "fantastyka"])
    );
    assert_eq!(
        prop(&n.properties, "autor").to_string_list(),
        strings(&["Lem"])
    );
    assert_eq!(n.tags, strings(&["książki", "fantastyka"]));
    assert_eq!(n.blocks[0].kind, BlockKind::Frontmatter);
    let targets: Vec<&str> = n.links.iter().map(|l| l.target.as_str()).collect();
    assert_eq!(targets, ["Książki", "Lem"]);
    // Review regression: a byte order mark before the page properties (Windows editors).
    let bom = parse(
        "a.md",
        "\u{FEFF}tags:: [[Książki]]\nautor:: Lem\n\n- Solaris",
    );
    assert_eq!(prop(&bom.properties, "autor").to_qstring(), "Lem");
    assert_eq!(bom.tags, strings(&["książki"]));
    assert_eq!(bom.blocks[0].kind, BlockKind::Frontmatter);
    assert_eq!(bom.blocks.len(), 2);
}

#[test]
fn property_values() {
    let n = parse(
        "a.md",
        "- item\n  a:: [[X]], #y\n  b:: plain, text\n  c::\n  D-e_f:: 5\n  std::vector is not a property",
    );
    let p = &n.blocks[0].properties;
    assert_eq!(p.len(), 4);
    assert_eq!(prop(p, "a").to_string_list(), strings(&["X", "y"]));
    assert_eq!(prop(p, "b"), &Value::String("plain, text".into()));
    assert_eq!(prop(p, "c"), &Value::String(String::new()));
    assert_eq!(prop(p, "d-e_f"), &Value::String("5".into()));
    assert_eq!(n.blocks[0].text, "item\nstd::vector is not a property");
}

#[test]
fn block_ids_first_or_last_line() {
    let n = parse(
        "a.md",
        "- item ^first\n  second line\n\npara line 1\npara line 2 ^last\n\n## Head ## ^h1",
    );
    assert_eq!(n.block_ids.len(), 3);
    assert_eq!(n.blocks[n.block_ids["first"]].text, "item\nsecond line");
    assert_eq!(
        n.blocks[n.block_ids["last"]].text,
        "para line 1\npara line 2"
    );
    assert_eq!(n.blocks[n.block_ids["h1"]].text, "Head");
    assert_eq!(n.headings[0].level, 2);
    assert_eq!(n.headings[0].text, "Head");
    assert_eq!(n.headings[0].line, 6);
}

#[test]
fn duplicate_ids_keep_first() {
    let n = parse("a.md", "a ^dup\n\nb ^dup");
    assert_eq!(n.blocks[n.block_ids["dup"]].text, "a");
}

#[test]
fn logseq_drawers_and_planning() {
    let src = "- DONE Zrobione\n  :LOGBOOK:\n  CLOCK: [2026-10-14 Wed 10:00]--[2026-10-14 Wed 11:00] =>  01:00:00\n  :END:\n  DEADLINE: <2026-10-20 Tue>\n  notatka";
    let n = parse("a.md", src);
    assert_eq!(n.blocks[0].text, "Zrobione\nnotatka");
    assert_eq!(n.tasks[0].status, TaskStatus::Done);
    assert_eq!(n.tasks[0].marker, "DONE");
    assert_eq!(spec(&n.tasks[0].due), "2026-10-20");
    assert!(n.links.is_empty());
}

#[test]
fn emoji_beats_planning() {
    let n = parse(
        "a.md",
        "- TODO [#A] x 📅 2026-10-01 🔽\n  DEADLINE: <2026-10-20 Tue +1m>",
    );
    assert_eq!(spec(&n.tasks[0].due), "2026-10-01");
    assert_eq!(n.tasks[0].priority, Priority::Low);
    assert_eq!(n.tasks[0].recurrence, "every month");
}

#[test]
fn only_list_items_are_tasks() {
    let n = parse(
        "a.md",
        "[ ] not a task\n\nTODO not a task\n\n1. [x] ordered task",
    );
    assert_eq!(n.tasks.len(), 1);
    assert_eq!(n.tasks[0].text, "ordered task");
}

#[test]
fn unknown_checkbox_characters() {
    let n = parse("a.md", "- [?] question\n- [X] upper");
    assert_eq!(n.tasks.len(), 2);
    assert_eq!(n.tasks[0].status, TaskStatus::Todo);
    assert_eq!(n.tasks[0].marker, "?");
    assert_eq!(n.tasks[1].status, TaskStatus::Done);
    assert_eq!(n.tasks[1].marker, "X");
}

#[test]
fn hidden_tasks_in_comments() {
    let n = parse(
        "a.md",
        "tekst\n\n%%\n- [ ] ukryte ⏰ 2026-10-15 09:00 [[X]]\n%%\n\n- [ ] widoczne",
    );
    assert_eq!(n.tasks.len(), 1);
    assert_eq!(n.tasks[0].text, "widoczne");
    assert!(n.reminders.is_empty());
    assert!(n.links.is_empty());
}

#[test]
fn text_right_after_the_marker_kept() {
    // A code span right after the marker is the text's start, not whitespace; a comment there
    // is left out like any comment.
    assert_eq!(
        parse("a.md", "- [ ] `npm i` w katalogu").tasks[0].text,
        "`npm i` w katalogu"
    );
    assert_eq!(parse("a.md", "- TODO `ą` b").tasks[0].text, "`ą` b");
    assert_eq!(
        parse("a.md", "- [ ] %%ważne%% zadzwonić").tasks[0].text,
        "zadzwonić"
    );
}

#[test]
fn inline_markdown_kept_and_code_spans_respected() {
    let n = parse(
        "a.md",
        "- [ ] **Ważne** `📅 2026-10-15` [[Link]] 📅 2026-10-16",
    );
    assert_eq!(n.tasks[0].text, "**Ważne** `📅 2026-10-15` [[Link]]");
    assert_eq!(spec(&n.tasks[0].due), "2026-10-16");
}

#[test]
fn tasks_in_callouts() {
    let n = parse(
        "a.md",
        "> [!todo] Dziś\n> - [ ] a\n>   - [x] b ✅ 2026-10-14",
    );
    assert_eq!(n.tasks.len(), 2);
    assert_eq!(n.tasks[0].text, "a");
    assert_eq!(n.tasks[0].line, 1);
    assert_eq!(n.tasks[1].text, "b");
    assert_eq!(n.tasks[1].line, 2);
    assert_eq!(n.tasks[1].status, TaskStatus::Done);
    let depths: Vec<usize> = n.blocks.iter().map(|b| b.depth).collect();
    assert_eq!(depths, [0, 1, 2]);
}

#[test]
fn frontmatter_links() {
    let src = "---\nup: \"[[Rodzic]]\"\nlist: [[Dziecko]]\n---\n";
    let n = parse("a.md", src);
    assert_eq!(n.links.len(), 2);
    assert_eq!(n.links[0].target, "Rodzic");
    assert_eq!(n.links[0].line, 1);
    assert_eq!(&src[n.links[0].from..n.links[0].to], "[[Rodzic]]");
    assert_eq!(n.links[1].target, "Dziecko");
    assert_eq!(n.links[1].line, 2);
    assert_eq!(
        prop(&n.properties, "list").to_string_list(),
        strings(&["[[Dziecko]]"])
    );
}

#[test]
fn block_at_line_innermost() {
    let n = parse("a.md", "- a\n  - b\n  more a\n\npara");
    assert_eq!(n.blocks[block_at_line(&n, 1).unwrap()].text, "b");
    assert_eq!(n.blocks[block_at_line(&n, 2).unwrap()].text, "a\nmore a");
    assert_eq!(block_at_line(&n, 3), None);
    assert_eq!(
        n.blocks[block_at_line(&n, 4).unwrap()].kind,
        BlockKind::Paragraph
    );
    assert_eq!(block_at_line(&n, 99), None);
}

// --- robustness ----------------------------------------------------------------------------------

#[test]
fn fuzz() {
    let pieces = [
        "- ",
        "  ",
        "\t",
        "[ ]",
        "[x]",
        "#",
        "##",
        ">",
        "[!note]",
        "```",
        "~~~",
        "|",
        "---",
        "%%",
        "`",
        "[[",
        "]]",
        "((",
        "))",
        "^id",
        "::",
        "TODO ",
        "📅 2026-10-15",
        "⏰ 2026-10-15 09:00",
        "🔁 every day",
        "<div>",
        "\n",
        "\n",
        "\r\n",
        "zażółć",
        "x",
        " ",
        "1. ",
        "\\",
        "<!--",
        "-->",
        "$",
        "SCHEDULED: <2026-10-15 Thu +1d>",
        "key:: [[v]]",
        ":LOGBOOK:",
    ];
    let mut seed: u32 = 42;
    let mut rnd = |n: u32| {
        seed = (seed.wrapping_mul(1103515245).wrapping_add(12345)) % 2147483648;
        seed % n
    };
    for _ in 0..400 {
        let mut s = String::new();
        let len = 1 + rnd(120);
        for _ in 0..len {
            s += pieces[rnd(pieces.len() as u32) as usize];
        }
        let note = parse("fuzz.md", &s);
        if let Err(why) = check_invariants(&note, &s) {
            panic!("{why}: {s:?}");
        }
    }
}

#[test]
fn binary_and_huge_lines() {
    let mut binary = String::new();
    for _ in 0..1000 {
        binary += "\u{0000}�\u{FFFD}"; // (a lone surrogate cannot reach Rust: U+FFFD)
    }
    parse("a.md", &binary);
    parse("a.md", &"#".repeat(100_000));
    parse("a.md", &"[[".repeat(50_000));
}

#[test]
fn deep_outline() {
    let lines: Vec<String> = (0..3000).map(|i| format!("{}- x", " ".repeat(i))).collect();
    let src = lines.join("\n");
    let n = parse("a.md", &src);
    assert_eq!(n.blocks.len(), 3000);
    assert_eq!(n.blocks[0].end_line, 2999);
    assert_eq!(n.blocks.last().unwrap().depth, 2999);
}

#[test]
fn performance() {
    let chunk = [
        "## Sekcja",
        "- [ ] Zadanie [[Strona]] #tag/pod 📅 2026-10-15 ⏫ ^id{n}",
        "  - podpunkt z `kodem` i https://example.com/x",
        "  - TODO Logseq [#A] zadanie",
        "    SCHEDULED: <2026-10-15 Thu 09:00 .+1w>",
        "Akapit z ((abc123)) i [link](Strona%20B.md) ⏰ 2026-10-15 09:00",
        "> [!note] Uwaga",
        "> - [x] w callout ✅ 2026-10-14",
        "```js",
        "const x = 1; // [[nie]]",
        "```",
        "| a | b |",
        "|---|---|",
        "| 1 | =A1 |",
        "",
        "key:: value",
        "",
    ];
    let mut lines: Vec<String> = Vec::new();
    let mut n = 0;
    while lines.len() < 5000 {
        for l in chunk {
            lines.push(l.replace("{n}", &n.to_string()));
        }
        n += 1;
    }
    let src = lines[..5000].join("\n");
    let mut best = u128::MAX;
    let mut note = ParsedNote::default();
    for _ in 0..3 {
        let t = Instant::now();
        note = parse("perf.md", &src);
        best = best.min(t.elapsed().as_millis());
    }
    assert!(note.tasks.len() > 800);
    assert!(note.blocks.len() > 2500);
    // Generous bound: the tests run unoptimised (Debug) and possibly on a busy machine.
    assert!(best < 1500, "{best}");
}

// --- review regressions --------------------------------------------------------------------------

#[test]
fn tag_after_quote_marker() {
    assert_eq!(parse("a.md", ">#cytat tekst").tags, strings(&["cytat"]));
    assert_eq!(
        parse("a.md", "> [!note]\n>#uwaga").tags,
        strings(&["uwaga"])
    );
}

#[test]
fn tasks_in_plain_quotes() {
    let src = "Wstęp\n\n> Cytat #ważne\n> - [ ] zadanie 📅 2026-10-15 #praca\n>   - [x] pod ✅ 2026-10-14\n> ~~~\n> #nie [[Nie]] ⏰ 2026-10-15 09:00\n> ~~~\n\nPo";
    let n = parse("a.md", src);
    assert_eq!(n.tasks.len(), 2);
    assert_eq!(n.tasks[0].text, "zadanie #praca");
    assert_eq!(n.tasks[0].line, 3);
    assert_eq!(n.tasks[1].text, "pod");
    assert_eq!(n.tasks[1].line, 4);
    assert_eq!(n.tasks[1].status, TaskStatus::Done);
    assert_eq!(spec(&n.tasks[0].due), "2026-10-15");
    let quote = by_line(&n, 2);
    let quote = if quote.kind == BlockKind::Quote {
        quote
    } else {
        n.blocks
            .iter()
            .find(|b| b.line == 2 && b.kind == BlockKind::Quote)
            .unwrap()
    };
    assert_eq!(quote.kind, BlockKind::Quote);
    assert_eq!(quote.end_line, 7);
    assert_eq!(quote.own_end_line, 2);
    assert_eq!(quote.depth, 0);
    assert!(quote.text.is_empty());
    let kids: Vec<String> = quote
        .children
        .iter()
        .map(|&c| {
            format!(
                "{}@{}:d{}",
                kind_name(n.blocks[c].kind),
                n.blocks[c].line,
                n.blocks[c].depth
            )
        })
        .collect();
    assert_eq!(
        kids,
        strings(&["paragraph@2:d1", "listItem@3:d1", "code@5:d1"])
    );
    let mut tags = n.tags.clone();
    tags.sort();
    assert_eq!(tags, strings(&["praca", "ważne"]));
    assert!(n.links.is_empty());
    assert!(n.reminders.is_empty());
    assert_eq!(n.blocks.last().unwrap().kind, BlockKind::Paragraph);
    assert_eq!(n.blocks.last().unwrap().line, 9);
}

#[test]
fn quotes_without_structure_are_leaves() {
    let n = parse("a.md", "> linia 1\n> linia 2 ^cyt\n>\n> akapit 2");
    assert_eq!(n.blocks.len(), 1);
    assert_eq!(n.blocks[0].kind, BlockKind::Quote);
    assert_eq!(n.blocks[0].end_line, 3);
    assert_eq!(n.blocks[0].own_end_line, 3);
    assert!(n.blocks[0].children.is_empty());
}

#[test]
fn comment_in_item_fence_does_not_hide_rest() {
    let src = "- ```mermaid\n  %% komentarz diagramu\n  graph TD\n  ```\n- [ ] widoczne #t ⏰ 2026-10-15 08:00\n- koniec %%c%%";
    let n = parse("a.md", src);
    assert_eq!(n.tasks.len(), 1);
    assert_eq!(n.tasks[0].text, "widoczne #t");
    assert_eq!(n.tags, strings(&["t"]));
    assert_eq!(n.reminders[0].at.to_string(), "2026-10-15 08:00");
    assert_eq!(
        root_labels(&n),
        strings(&["listItem@0", "listItem@4", "listItem@5"])
    );
}

#[test]
fn comment_in_callout_fence_does_not_hide_rest() {
    let src = "> [!info] Diagram\n> ```mermaid\n> %% komentarz\n> graph TD\n> ```\n\n- [ ] zadanie po callout\n\n%% prawdziwy komentarz %%";
    let n = parse("a.md", src);
    assert_eq!(n.tasks.len(), 1);
    assert_eq!(n.tasks[0].text, "zadanie po callout");
}

#[test]
fn prototype_like_keys() {
    let n = parse(
        "a.md",
        "- a ^constructor\n- b ^toString\n  constructor:: 1\n  valueOf:: 2",
    );
    assert_eq!(n.blocks[n.block_ids["constructor"]].line, 0);
    assert_eq!(n.blocks[n.block_ids["toString"]].line, 1);
    assert_eq!(
        prop(&n.blocks[1].properties, "constructor"),
        &Value::String("1".into())
    );
    assert_eq!(
        prop(&n.blocks[1].properties, "valueof"),
        &Value::String("2".into())
    );
}

#[test]
fn comments_not_in_text() {
    let n = parse(
        "a.md",
        "- [ ] Zadzwonić %%numer w notatkach%% do mamy ⏰ 2026-10-15 09:00\n\nAkapit %%ukryty\nkomentarz%% widoczny `%%kod%%`",
    );
    assert_eq!(n.tasks[0].text, "Zadzwonić do mamy");
    assert_eq!(n.reminders[0].text, "Zadzwonić do mamy");
    assert_eq!(n.blocks[1].text, "Akapit\nwidoczny `%%kod%%`");
    assert_eq!(
        n.blocks[1].raw,
        "Akapit %%ukryty\nkomentarz%% widoczny `%%kod%%`"
    );
}

#[test]
fn comment_continuing_on_next_line() {
    let n = parse(
        "a.md",
        "- [x] zadanie ✅ 2026-10-14 %%notatka\n  ciąg%% dalej",
    );
    assert_eq!(n.tasks[0].text, "zadanie");
    assert_eq!(date_str(n.tasks[0].done_date), "2026-10-14");
    assert_eq!(n.blocks[0].text, "zadanie\ndalej");
}

// --- structure -----------------------------------------------------------------------------------

#[test]
fn structure_nesting() {
    let big_table = format!(
        "{}\n|{}{}",
        "|".repeat(2001),
        "-|".repeat(2000),
        "\n|".repeat(40)
    );
    let full_table = format!(
        "|{}\n|{}{}",
        " Zażółć |".repeat(300),
        "---|".repeat(300),
        format!("\n|{}", " ż |".repeat(300)).repeat(300)
    );
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "spaces",
            "- a\n  - b\n    - c\n  - d\n- e".into(),
            "listItem@0-3(0):d0[listItem@1-2(1):d1[listItem@2-2:d2],listItem@3-3:d1], listItem@4-4:d0",
        ),
        (
            "tabs",
            "- a\n\t- b\n\t\t- c\n- d".into(),
            "listItem@0-2(0):d0[listItem@1-2(1):d1[listItem@2-2:d2]], listItem@3-3:d0",
        ),
        (
            "mixed",
            "- a\n  - b\n\t- c\n - d".into(),
            "listItem@0-3(0):d0[listItem@1-2(1):d1[listItem@2-2:d2],listItem@3-3:d1]",
        ),
        (
            "one space",
            "- a\n - b".into(),
            "listItem@0-1(0):d0[listItem@1-1:d1]",
        ),
        (
            "markers",
            "1. a\n2. b\n   1) c\n+ d\n* e".into(),
            "listItem@0-0:d0, listItem@1-2(1):d0[listItem@2-2:d1], listItem@3-3:d0, listItem@4-4:d0",
        ),
        (
            "ends at blocks",
            "- a\n# H\n- b\n```\ncode\n```\n- c\n> q".into(),
            "listItem@0-0:d0, heading@1-1:d0, listItem@2-2:d0, code@3-5:d0, listItem@6-6:d0, quote@7-7:d0",
        ),
        (
            "hr vs items",
            "- - -\n* * *\n- x".into(),
            "hr@0-0:d0, hr@1-1:d0, listItem@2-2:d0",
        ),
        (
            "paragraphs",
            "a\nb\n\nc\n- item".into(),
            "paragraph@0-1:d0, paragraph@3-3:d0, listItem@4-4:d0",
        ),
        (
            "ordered no interrupt",
            "W roku\n2024. było".into(),
            "paragraph@0-1:d0",
        ),
        (
            "table",
            "| a | b |\n|---|:-:|\n| 1 | 2 |\nafter".into(),
            "table@0-2:d0, paragraph@3-3:d0",
        ),
        (
            "table no pipes",
            "a | b\n--- | ---\n1 | 2".into(),
            "table@0-2:d0",
        ),
        (
            "table after text",
            "text\n| a | b |\n|---|---|".into(),
            "paragraph@0-0:d0, table@1-2:d0",
        ),
        // A table holds as many body cells as its lines have characters, or 65 536 when that is
        // more: 2000 columns of empty rows end after 32 of them, the rest is text. Rows written
        // out in full never end it.
        (
            "table ends at its size limit",
            big_table,
            "table@0-33:d0, paragraph@34-41:d0",
        ),
        ("table written out in full", full_table, "table@0-301:d0"),
        (
            "quotes",
            "> a\n> b\nlazy\n\n> c".into(),
            "quote@0-2:d0, quote@4-4:d0",
        ),
        (
            "html",
            "<div>\n[[x]]\n</div>\n\n<!-- c\n\nstill -->\ntext\n\n<span>inline</span> text".into(),
            "html@0-2:d0, html@4-6:d0, paragraph@7-7:d0, paragraph@9-9:d0",
        ),
        (
            "comments",
            "a\n\n%%\n- [ ] hidden\n%%\n\nb".into(),
            "paragraph@0-0:d0, paragraph@6-6:d0",
        ),
        (
            "frontmatter",
            "---\na: 1\n---\n\ntitle:: X\ntags:: a\n\n- first".into(),
            "frontmatter@0-2:d0, frontmatter@4-5:d0, listItem@7-7:d0",
        ),
        (
            "properties only at top",
            "- a\nkey:: v".into(),
            "listItem@0-1:d0",
        ),
        // A line that is only `$$` opens a display formula up to the next such line (SYNTAX §11).
        (
            "display math",
            "$$\nf(x) = a\n + b\n - c\n$$\n".into(),
            "paragraph@0-4:d0",
        ),
        (
            "display math with block syntax",
            "$$\nf(x) = a\n+ b\n> c\n1. d\n# e\n---\n```\n$$\npo\n\n- x".into(),
            "paragraph@0-9:d0, listItem@11-11:d0",
        ),
        (
            "display math after text",
            "Tekst:\n$$\na\n- b\n$$\n- c".into(),
            "paragraph@0-4:d0, listItem@5-5:d0",
        ),
        (
            "display math unclosed",
            "$$\na\n- b".into(),
            "paragraph@0-1:d0, listItem@2-2:d0",
        ),
        (
            "display math ends at a blank line",
            "$$\na\n\n- b\n$$".into(),
            "paragraph@0-1:d0, listItem@3-4:d0",
        ),
        (
            "display math in an item",
            "- Wzór:\n  $$\n  f(x) = a\n  + b\n  - c\n  $$\n- dalej".into(),
            "listItem@0-5:d0, listItem@6-6:d0",
        ),
        (
            "item opening display math",
            "- $$\n  a\n  - b\n  $$\n- c".into(),
            "listItem@0-3:d0, listItem@4-4:d0",
        ),
        (
            "lazy display math in an item",
            "- Wzór:\n$$\na\n+ b\n$$\n- c".into(),
            "listItem@0-4:d0, listItem@5-5:d0",
        ),
        (
            "display math in a quote",
            "> $$\n> a\n> - b\n> $$".into(),
            "quote@0-3:d0",
        ),
        (
            "two display formulas",
            "$$\na\n$$\n\n$$\n- b\n$$".into(),
            "paragraph@0-2:d0, paragraph@4-6:d0",
        ),
        (
            "$$ inside a line is no fence",
            "Wzór $$a\n+ b$$".into(),
            "paragraph@0-0:d0, listItem@1-1:d0",
        ),
        // A search that found no closing line before a blank one is not repeated for the next
        // opener before that blank line; after it, a `$$` line opens a formula again.
        (
            "display math after failed searches",
            "- $$\n- $$\n\n- $$\n  a\n  - b\n  $$".into(),
            "listItem@0-0:d0, listItem@1-1:d0, listItem@3-6:d0",
        ),
    ];
    for (name, src, expected) in &rows {
        assert_eq!(outline(src), *expected, "{name}");
    }
}

/// What more lines after the text could go on with: a quote ends with its own lines.
#[test]
fn what_is_open_at_the_end() {
    type Fence = Option<(u8, usize, usize)>;
    let rows: [(&str, Fence, &[usize]); 11] = [
        ("Akapit\n", None, &[]),
        ("```js\nkod", Some((b'`', 3, 0)), &[]),
        ("```js\nkod\n```\n", None, &[]),
        ("- Żółw\n  ~~~~\n  ~~~\n", Some((b'~', 4, 1)), &[0]),
        ("- Żółw\n  ~~~\n  ~~~~\n", None, &[0]),
        ("- Żółw\n  - Ryba\n\n    ```\n", Some((b'`', 3, 3)), &[0, 2]),
        ("- Żółw\n  - Ryba\n\n    ```\n  dalej\n", None, &[0]),
        ("- Żółw\n  - Ryba\n\nAkapit\n", None, &[]),
        ("> ```\n> kod ąę\n", None, &[]),
        ("- Żółw\n\n> [!note]\n> - ```\n>   kod\n", None, &[]),
        ("> - Żółw\n\n- Ryba\n", None, &[0]),
    ];
    for (text, fence, items) in rows {
        let read = structure(text);
        let open = read.fence_open_at_end;
        assert_eq!(open.map(|f| (f.ch, f.length, f.line)), fence, "{text}");
        assert_eq!(read.items_open_at_end, items, "{text}");
    }
}

#[test]
fn display_math_openers_in_linear_time() {
    // An outline of `- $$` items with no closing line: each item's search would run to the end
    // of the note (a hostile note of half a megabyte took seconds).
    let src = "- $$\n  - a\n".repeat(50_000);
    let t = Instant::now();
    let note = parse("a.md", &src);
    assert!(t.elapsed().as_millis() < 3000, "{:?}", t.elapsed());
    assert_eq!(note.blocks.len(), 100_000);
}

#[test]
fn display_math_keeps_its_lines() {
    let n = parse(
        "a.md",
        "- Wzór #wzory:\n  $$\n  f(x) = a\n  + b\n  - c\n  $$\n- dalej",
    );
    assert_eq!(n.blocks.len(), 2);
    assert_eq!(n.blocks[0].text, "Wzór #wzory:\n$$\nf(x) = a\n+ b\n- c\n$$");
    assert_eq!(n.blocks[0].tags, strings(&["wzory"]));
    assert_eq!(n.blocks[1].text, "dalej");
    let top = parse("a.md", "$$\nf(x) = a\n + b\n - c\n$$\n");
    assert_eq!(top.blocks.len(), 1);
    assert_eq!(top.blocks[0].kind, BlockKind::Paragraph);
    assert_eq!(top.blocks[0].text, "$$\nf(x) = a\n+ b\n- c\n$$");
}

#[test]
fn continuation_and_lazy_lines() {
    let st = structure("- a\n  more a\n  - b\nlazy b\n  back in a\n- c");
    let a = &st.nodes[st.roots[0]];
    assert_eq!(own_lines(a), [0, 1, 4]);
    assert_eq!(own_lines(&st.nodes[a.children[0]]), [2, 3]);
    assert_eq!(a.own_end_line, 4);
    assert_eq!(a.end_line, 4);
}

#[test]
fn blank_lines_inside_items() {
    let src = "- a\n\n  para\n\n- b\n\n\ntext";
    let st = structure(src);
    assert_eq!(
        outline(src),
        "listItem@0-2:d0, listItem@4-4:d0, paragraph@7-7:d0"
    );
    assert_eq!(roles(&st.nodes[st.roots[0]]), "text,blank,text");
}

#[test]
fn fences_inside_items() {
    let st = structure("- item\n  ```js\n  - [ ] not a task\n\n  ```\n  after\n- next");
    let item = &st.nodes[st.roots[0]];
    assert_eq!(roles(item), "text,fence,code,code,fence,text");
    assert!(item.children.is_empty());
    assert_eq!(st.roots.len(), 2);
    let unclosed = structure("- a\n  ```\n  code\n- b");
    assert_eq!(unclosed.nodes[unclosed.roots[0]].line, 0);
    assert_eq!(unclosed.nodes[unclosed.roots[1]].line, 3);
    let first = structure("- ```\n  - x\n  ```\n- y");
    assert_eq!(roles(&first.nodes[first.roots[0]]), "fence,code,fence");
    assert_eq!(first.roots.len(), 2);
}

#[test]
fn list_markers() {
    let lm = match_list_marker("  - [ ] x").unwrap();
    assert_eq!(lm.bullet, b'-');
    assert_eq!(lm.marker_end, 3);
    assert_eq!(lm.content_start, 4);
    assert_eq!(lm.content_col, 4);
    let lm = match_list_marker("10) x").unwrap();
    assert!(lm.ordered);
    assert_eq!(lm.number, 10);
    assert_eq!(lm.content_start, 4);
    let lm = match_list_marker("-").unwrap();
    assert_eq!(lm.content_start, 1);
    assert_eq!(lm.content_col, 2);
    assert!(match_list_marker("-x").is_none());
    assert!(match_list_marker("1.5 kg").is_none());
    assert!(match_list_marker("1234567890. x").is_none());
    assert!(!is_table_start("| a | b |", Some("|---|")));
}

#[test]
fn table_start_escaped_pipes() {
    // A `|` directly after a `\` is escaped, whatever precedes that backslash — what the table
    // writer produces for a cell that is `\|`, `a\` or `x \| y`.
    let rows: &[(&str, &str, &str, bool)] = &[
        (
            "escaped backslash then pipe",
            "| \\\\| | b |",
            "|---|---|",
            true,
        ),
        (
            "header cell \\|",
            "| \\\\|           | Ilość |        Cena | Kolumna 4 |",
            "| ----------- | ----: | ----------: | --------- |",
            true,
        ),
        ("one cell", "| \\\\| |", "|---|", true),
        (
            "backslash at the end of a cell",
            "| a\\ | b |",
            "|---|---|",
            true,
        ),
        ("double backslash", "| \\\\ | b |", "|---|---|", true),
        (
            "three backslashes then pipe",
            "| a \\\\\\| b | c |",
            "|---|---|",
            true,
        ),
        ("polish", "| zażółć \\| gęślą | ż |", "|---|---|", true),
        ("escaped pipe at the end", "| a | b \\|", "|---|---|", true),
        ("too few cells", "| \\\\| | b |", "|---|---|---|", false),
    ];
    for (name, header, delimiter, table) in rows {
        assert_eq!(is_table_start(header, Some(delimiter)), *table, "{name}");
    }
}

#[test]
fn headings() {
    let st = structure("# One\n## Two ##\nSetext\n===\nAlso\n---\n#nottag");
    let got: Vec<String> = st
        .roots
        .iter()
        .map(|&r| {
            let n = &st.nodes[r];
            format!(
                "{}/{}/{}-{}",
                kind_name(n.kind),
                n.heading_level,
                n.line,
                n.end_line
            )
        })
        .collect();
    assert_eq!(
        got,
        strings(&[
            "heading/1/0-0",
            "heading/2/1-1",
            "heading/1/2-3",
            "heading/2/4-5",
            "paragraph/0/6-6"
        ])
    );
}

#[test]
fn fenced_code() {
    let st = structure("```Calc\nx = 1\n```\n~~~query {.x}\ntype:tasks\n~~~\n```\nopen\n\n");
    let got: Vec<String> = st
        .roots
        .iter()
        .map(|&r| {
            let n = &st.nodes[r];
            format!("{}/{}/{}-{}", kind_name(n.kind), n.lang, n.line, n.end_line)
        })
        .collect();
    assert_eq!(
        got,
        strings(&["code/calc/0-2", "code/query/3-5", "code//6-7"])
    );
}

#[test]
fn callouts() {
    let st = structure(
        "> [!todo]- Zakupy\n> - [ ] mleko\n>   - [ ] chleb\n> \n> > [!note] inner\n> > text\n\nafter",
    );
    let c = &st.nodes[st.roots[0]];
    assert_eq!(c.kind, BlockKind::Callout);
    assert_eq!(c.callout_type, "todo");
    assert_eq!(c.callout_fold, "-");
    assert_eq!(c.line, 0);
    assert_eq!(c.end_line, 5);
    assert_eq!(c.own_end_line, 0);
    assert_eq!(
        node_label(&st, st.roots[0]),
        "callout@0-5(0):d0[listItem@1-2(1):d1[listItem@2-2:d2],callout@4-5(4):d1[paragraph@5-5:d2]]"
    );
    assert_eq!(st.nodes[st.roots[1]].line, 7);
    assert_eq!(structure("> [!note] t\n> body\nlazy").nodes[0].end_line, 2);
    let item = &st.nodes[c.children[0]];
    assert_eq!(st.text(&item.own[0].view), "- [ ] mleko");
    assert_eq!(item.own[0].view.offset, st.lines[1].start + 2);
}

#[test]
fn trailing_ids() {
    let st = structure(
        "| a | b |\n|---|---|\n| 1 | 2 |\n^tbl\n\n```\nx\n```\n\n^code1\n\n- item\n\n^para",
    );
    let got: Vec<String> = st
        .roots
        .iter()
        .map(|&r| {
            let n = &st.nodes[r];
            format!("{}/{}/{}", kind_name(n.kind), n.trailing_id, n.end_line)
        })
        .collect();
    assert_eq!(
        got,
        strings(&[
            "table/tbl/3",
            "code/code1/9",
            "listItem//11",
            "paragraph//13"
        ])
    );
}

// ---- find_note_tags -----------------------------------------------------------------------------

/// "form:name=written@line" for every occurrence (written: the text of its range).
fn note_tags(content: &str) -> Vec<String> {
    find_note_tags(content)
        .iter()
        .map(|t| {
            let form = match t.form {
                TagForm::Hash => "hash",
                TagForm::Bracketed => "bracket",
                TagForm::Property => "prop",
                TagForm::Frontmatter => "front",
            };
            format!("{form}:{}={}@{}", t.name, &content[t.from..t.to], t.line)
        })
        .collect()
}

#[test]
fn find_note_tags_rows() {
    let rows: &[(&str, &str, &[&str])] = &[
        (
            "forms",
            "- a #praca i #[[Jan Kowalski]] (#dom/)\n- #Łąka",
            &[
                "hash:praca=#praca@0",
                "bracket:Jan Kowalski=#[[Jan Kowalski]]@0",
                "hash:dom=#dom@0",
                "hash:Łąka=#Łąka@1",
            ],
        ),
        (
            "quote",
            ">#cytat\n> #drugi",
            &["hash:cytat=#cytat@0", "hash:drugi=#drugi@1"],
        ),
        ("no tags", "# Tytuł\n#1 i #٣\nzwykły#tekst", &[]),
        (
            "code",
            "`#kod` i #tak\n```\n#nie\n```",
            &["hash:tak=#tak@0"],
        ),
        ("formula", "$a #wzór b$ i #tak", &["hash:tak=#tak@0"]),
        (
            "url and link target",
            "https://x.pl/#abc [[Strona#Nagłówek]] [t](a.md#b) #tak",
            &["hash:tak=#tak@0"],
        ),
        (
            "html block",
            "<div>\n#nie\n</div>\n\n#tak",
            &["hash:tak=#tak@4"],
        ),
        (
            "comments",
            "%% #nie %% <!-- #nie --> #tak",
            &["hash:tak=#tak@0"],
        ),
        (
            "crlf",
            "- #a\r\n- b #c\r\n",
            &["hash:a=#a@0", "hash:c=#c@1"],
        ),
        (
            "decomposed",
            "#z\u{0307}o\u{0301}\u{0142}w",
            &["hash:\u{017C}\u{00F3}\u{0142}w=#z\u{0307}o\u{0301}\u{0142}w@0"],
        ),
        (
            "properties",
            "- zadanie\n  tags:: dom, \"praca\", #pilne, [[Jan]], a,#b",
            &[
                "prop:dom=dom@1",
                "prop:praca=praca@1",
                "hash:pilne=#pilne@1",
                "prop:a=a@1",
                "prop:b=b@1",
            ],
        ),
        (
            "page properties",
            "tag:: Projekt\nalias:: Remont\n\n- treść",
            &["prop:Projekt=Projekt@0"],
        ),
        (
            "other property with tag",
            "- x\n  typ:: #plan",
            &["hash:plan=#plan@1"],
        ),
        (
            "frontmatter flow",
            "---\ntags: [dom, \"praca\", '#pilne', [[Link]]]\n---\n#tekst",
            &[
                "front:dom=dom@1",
                "front:praca=praca@1",
                "front:pilne=pilne@1",
                "hash:tekst=#tekst@3",
            ],
        ),
        (
            "frontmatter block",
            "---\r\ntitle: X\r\ntags:\r\n  - dom # komentarz\r\n  - \"Jan Kowalski\"\r\nother: 1\r\n---\r\n",
            &["front:dom=dom@3", "front:Jan Kowalski=Jan Kowalski@4"],
        ),
        (
            "frontmatter scalar",
            "---\nTag: a, b c #komentarz\n---\n",
            &["front:a=a@1", "front:b=b@1", "front:c=c@1"],
        ),
        (
            "frontmatter quoted scalar",
            "---\ntags: \"dom\"\n---\n",
            &["front:dom=dom@1"],
        ),
        (
            "frontmatter multi-line flow",
            "---\ntags: [a,\n  b]\n---\n",
            &["front:a=a@1", "front:b=b@2"],
        ),
        ("frontmatter not placed", "---\ntags: {a: 1}\n---\n", &[]),
        (
            "frontmatter hash in yaml is a comment",
            "---\ntags: #dom\n---\n",
            &[],
        ),
        ("no frontmatter tags", "---\ntitle: #a b\n---\n", &[]),
        ("empty", "", &[]),
        ("garbage", "#[[ ]] #[[a|b]] #[[x #[[\n#", &[]),
    ];
    for (name, content, tags) in rows {
        assert_eq!(note_tags(content), strings(tags), "{name}");
        // The same tags as the parser's (keys), page and blocks.
        let keys: BTreeSet<String> = find_note_tags(content)
            .iter()
            .map(|t| brulion_util::unicode::to_lower(&t.name))
            .collect();
        let note = parse("a.md", content);
        // `[[…]]` in a tag list is a link, not reported
        let from_links: BTreeSet<String> = note
            .links
            .iter()
            .map(|l| brulion_util::unicode::to_lower(&l.target))
            .collect();
        for k in &note.tags {
            assert!(keys.contains(k) || from_links.contains(k), "{name}: {k}");
        }
    }
}

#[test]
fn node_at_line_innermost() {
    let st = structure("- a\n  - b\n  cont a\n- c");
    assert_eq!(st.nodes[node_at_line(&st, 1).unwrap()].line, 1);
    assert_eq!(st.nodes[node_at_line(&st, 2).unwrap()].line, 0);
    assert_eq!(st.nodes[node_at_line(&st, 3).unwrap()].line, 3);
    assert_eq!(node_at_line(&st, 9), None);
    let st2 = structure("- a\n  - b\n- c");
    let seen: Vec<usize> = pre_order(&st2).into_iter().map(|(n, _)| n).collect();
    assert_eq!(seen.len(), 3);
}

// ---- the Rust side's own rows ---------------------------------------------------------------------

/// A byte order mark is one column of indentation, as in the C++ (it is three bytes here).
#[test]
fn byte_order_mark_is_one_column() {
    assert_eq!(
        outline("\u{FEFF}- a\n  - b"),
        "listItem@0-1(0):d0[listItem@1-1:d1]"
    );
    assert_eq!(outline("\u{FEFF}  # H"), "heading@0-0:d0");
    assert_eq!(outline("\u{FEFF}   # H"), "paragraph@0-0:d0");
    assert_eq!(outline("\u{FEFF}  > q"), "quote@0-0:d0");
}

/// A `%%comment%%` with multi-byte characters before a line's content counts one column per
/// UTF-16 unit, as in the C++.
#[test]
fn masked_comment_characters_are_columns_of_their_units() {
    // "żż%%" is the end of a comment: four columns of indentation, not six.
    assert_eq!(
        outline("- a %%x\nżż%%  - b"),
        "listItem@0-1(0):d0[listItem@1-1:d1]"
    );
    assert_eq!(
        outline("- a\n    - b %%x\nżż%% c"),
        "listItem@0-2(0):d0[listItem@1-2:d1]"
    );
}

/// A rule the parser cannot read is kept as written, read from the masked line: a formula with
/// multi-byte characters inside it is one space per byte here (the C++ one per UTF-16 unit, so
/// it reads "co     raz").
#[test]
fn known_difference_masked_width_in_rule_text() {
    let n = parse("a.md", "x 🔁 co $ż$ raz ⏰ 2026-10-15 09:00");
    assert_eq!(n.reminders[0].recurrence, "co      raz");
    // A rule that reads is canonical either way.
    let n = parse("a.md", "x 🔁 every $ż$ day ⏰ 2026-10-15");
    assert_eq!(n.reminders[0].recurrence, "every day");
}

/// HTML tag names match as PCRE2 matches them caselessly in UTF mode (checked against the C++):
/// 'ſ' (U+017F) is an "s", the Kelvin sign (U+212A) a "k".
#[test]
fn html_tag_names_caseless_as_pcre() {
    assert_eq!(outline("<ſcript>\n#nie\n\n#tak"), "html@0-3:d0");
    assert_eq!(
        outline("<bloc\u{212A}quote>\n#x\n\n#y"),
        "html@0-1:d0, paragraph@3-3:d0"
    );
    assert_eq!(
        outline("<SCRIPT>\n#a\n</ſcript>\n#b\n\n#c"),
        "html@0-2:d0, paragraph@3-3:d0, paragraph@5-5:d0"
    );
    // Type 7 (a tag alone on its line) does not interrupt a paragraph.
    assert_eq!(
        outline("para\n<x-y a=b c='d'/>\n\n<x a=\"1\">\ntext"),
        "paragraph@0-1:d0, html@3-4:d0"
    );
}

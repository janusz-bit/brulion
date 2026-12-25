//! Port of `tests/core/markdown/tst_markdown_blockdoc.cpp`: BlockDocument's lossless round trip,
//! block entries, every editing operation (including the row changes reported for the UI model),
//! versions and undo, the typing shortcut and the Locator. Carries every function of the C++ file
//! (data-driven ones with their `_data` rows); `typingMatchesTheLongWay` and its
//! `_tookTheShortWay` check are one test here.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use brulion_dates::Date;
use brulion_markdown::{
    BlankBlock, BlockChange, BlockChangeType, BlockDocument, BlockEntry, BlockKind, Delta,
    EditResult, Locator, RowRange, TaskStatus, VaultConfig, blocks_markdown, fenced_code,
    find_frontmatter, parse_note,
};
use brulion_text_offsets::{utf8_offset, utf16_len};
use jiff::tz::TimeZone;

// --- helpers -------------------------------------------------------------------------------------

fn today() -> Date {
    Date::new(2026, 10, 14).unwrap()
}

/// The C++'s linear congruential generator (`seed % n`).
struct Lcg(u32);

impl Lcg {
    fn step(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_103_515_245).wrapping_add(12_345) % 2_147_483_648;
        self.0
    }
    fn next(&mut self, n: usize) -> usize {
        let s = self.step();
        if n == 0 { 0 } else { s as usize % n }
    }
}

fn describe(changes: &[BlockChange]) -> String {
    changes
        .iter()
        .map(|c| match c.kind {
            BlockChangeType::Removed => format!("removed {}+{}", c.first, c.count),
            BlockChangeType::Inserted => format!("inserted {}+{}", c.first, c.count),
            BlockChangeType::Changed => format!("changed {}+{}", c.first, c.count),
            BlockChangeType::Moved => format!(
                "moved {}+{}->{}",
                c.first,
                c.count,
                c.destination.map_or(-1, |d| d as i64)
            ),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn kind_name(k: BlockKind) -> &'static str {
    match k {
        BlockKind::ListItem => "li",
        BlockKind::Paragraph => "p",
        BlockKind::Heading => "h",
        BlockKind::Code => "code",
        BlockKind::Table => "table",
        BlockKind::Quote => "quote",
        BlockKind::Callout => "callout",
        BlockKind::Rule => "hr",
        BlockKind::Html => "html",
        BlockKind::Frontmatter => "fm",
    }
}

fn entry_text(e: &BlockEntry) -> String {
    format!(
        "{}:{}:{}|{}",
        kind_name(e.kind),
        e.depth,
        e.prefix.replace('\t', "→"),
        e.body.replace('\n', "⏎").replace('\t', "→")
    )
}

/// "kind:depth:prefix|body" per block (prefix/body with visible tabs and line breaks).
fn entries(doc: &BlockDocument) -> Vec<String> {
    (0..doc.count()).map(|i| entry_text(doc.at(i))).collect()
}

fn uids(doc: &BlockDocument) -> Vec<u64> {
    (0..doc.count()).map(|i| doc.at(i).uid).collect()
}

fn lines_of(doc: &BlockDocument) -> Vec<usize> {
    (0..doc.count()).map(|i| doc.at(i).line).collect()
}

fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// Replays `changes` on the old uid list (new rows take their uids from `after`) and checks that
/// the result is the new uid list — i.e. the row changes describe the edit exactly.
fn changes_replay(before: &[u64], after: &[u64], changes: &[BlockChange]) -> Result<(), String> {
    let mut rows = before.to_vec();
    for c in changes {
        match c.kind {
            BlockChangeType::Removed => {
                if c.count == 0 || c.first + c.count > rows.len() {
                    return Err("bad removal".into());
                }
                rows.drain(c.first..c.first + c.count);
            }
            BlockChangeType::Moved => {
                let Some(destination) = c.destination else {
                    return Err("bad move".into());
                };
                if c.count == 0
                    || c.first + c.count > rows.len()
                    || (destination >= c.first && destination <= c.first + c.count)
                {
                    return Err("bad move".into());
                }
                let part: Vec<u64> = rows.drain(c.first..c.first + c.count).collect();
                let dest = if destination > c.first {
                    destination - c.count
                } else {
                    destination
                };
                for (k, u) in part.into_iter().enumerate() {
                    rows.insert(dest + k, u);
                }
            }
            BlockChangeType::Inserted => {
                if c.count == 0 || c.first > rows.len() || c.first + c.count > after.len() {
                    return Err("bad insertion".into());
                }
                for k in 0..c.count {
                    rows.insert(c.first + k, after[c.first + k]);
                }
            }
            BlockChangeType::Changed => {
                if c.count == 0 || c.first + c.count > after.len() {
                    return Err("bad change range".into());
                }
            }
        }
    }
    if rows != after {
        return Err("replayed rows differ".into());
    }
    Ok(())
}

fn assert_replays(before: &[u64], after: &[u64], changes: &[BlockChange], what: &str) {
    if let Err(why) = changes_replay(before, after, changes) {
        panic!("{what}{why}: {}", describe(changes));
    }
}

/// The first difference between two documents, empty when there is none: their text, every field
/// of every block (uids only with `uids`: two documents read from text never share one), and what
/// the same edit of each block does (it reads the parse results the entries do not show:
/// continuation indentation, list marker columns, open display formulas).
fn difference(a: &BlockDocument, b: &BlockDocument, edits: bool, with_uids: bool) -> String {
    if a.to_string() != b.to_string() {
        return format!("text: {a} | {b}");
    }
    if a.count() != b.count() {
        return format!("count {} != {}", a.count(), b.count());
    }
    for i in 0..a.count() {
        let (x, y) = (a.at(i), b.at(i));
        if (with_uids && x.uid != y.uid)
            || x.kind != y.kind
            || x.prefix != y.prefix
            || x.body != y.body
            || x.depth != y.depth
            || x.parent != y.parent
            || x.heading_level != y.heading_level
            || x.lang != y.lang
            || x.task_status != y.task_status
            || x.block_id != y.block_id
            || x.trailing != y.trailing
            || x.line != y.line
            || a.has_children(i) != b.has_children(i)
            || a.block_source(i) != b.block_source(i)
        {
            return format!("block {i}: {} | {}", entry_text(x), entry_text(y));
        }
    }
    if !edits {
        return String::new();
    }
    for i in 0..a.count() {
        let mut ea = a.clone();
        let mut eb = b.clone();
        ea.set_body(i, &format!("{}\nciąg dalszy", a.at(i).body));
        eb.set_body(i, &format!("{}\nciąg dalszy", b.at(i).body));
        let d = difference(&ea, &eb, false, false);
        if !d.is_empty() {
            return format!("after editing block {i}: {d}");
        }
    }
    String::new()
}

/// Fixtures for the round trip (ported from the archive's markdown tests plus edge cases).
fn fixtures() -> Vec<String> {
    strs(&[
        "",
        "\n",
        "\n\n",
        "   \r\n\t",
        "a",
        "a\n",
        "\u{FEFF}# Tytuł z BOM\n\nTreść",
        "---\ntitle: Tydzień 42\ntags: [projekt, \"Dom/Remont\"]\n---\ntype:: plan\nstatus:: [[W toku]]\n\n# Remont łazienki #dom\n\nPlan prac. ^plan\n",
        "- a\n  - b\n    - c\n  - d\n- e",
        "- a\n\t- b\n\t\t- c\n- d\n",
        "- a\n  - b\n\t- c\n - d",
        "1. a\n2. b\n   1) c\n+ d\n* e\n",
        "- a\n  more a\n  - b\nlazy b\n  back in a\n- c",
        "- a\n\n  para\n\n- b\n\n\ntext",
        "- a\n# H\n- b\n```\ncode\n```\n- c\n> q",
        "- item\n  ```js\n  - [ ] not a task\n\n  ```\n  after\n- next",
        "- ```\n  - x\n  ```\n- y",
        "- - -\n* * *\n- x",
        "# One\n## Two ##\nSetext\n===\nAlso\n---\n#nottag",
        "```Calc\nx = 1\n```\n~~~query {.x}\ntype:tasks\n~~~\n```\nopen\n\n",
        "````md\n```\ninner\n```\n````\n",
        "| a | b |\n|---|:-:|\n| 1 | 2 |\nafter",
        "> [!todo]- Zakupy\n> - [ ] mleko\n>   - [ ] chleb\n> \n> > [!note] inner\n> > text\n\nafter",
        "<div>\n[[x]]\n</div>\n\n<!-- c\n\nstill -->\ntext\n\n<span>inline</span> text",
        "a\n\n%%\n- [ ] hidden\n%%\n\nb",
        "%% komentarz na początku %%\n\nAkapit",
        "| a | b |\n|---|---|\n| 1 | 2 |\n^tbl\n\n```\nx\n```\n\n^code1\n\n- item\n\n^para",
        "- [ ] Kupić płytki 📅 2026-10-16 ⏫ #zakupy\r\n  - [x] Zmierzyć ✅ 2026-10-13\r\n- TODO [#B] Zadzwonić\r\n  SCHEDULED: <2026-10-15 Thu 09:00 .+1w>\r\n",
        "line with trailing spaces   \n\t\n  \nnext\n  ",
        "mixed\r\nendings\nhere\r\n",
        "old\rmac\rendings",
        "- DONE Zrobione\n  :LOGBOOK:\n  CLOCK: [2026-10-14 Wed 10:00]\n  :END:\n  DEADLINE: <2026-10-20 Tue>\n",
        "Wstęp\n\n> Cytat #ważne\n> - [ ] zadanie\n>   - [x] pod\n> ~~~\n> kod\n> ~~~\n\nPo",
        "tags:: [[Książki]], fantastyka\nautor:: [[Lem]]\n\n- Solaris\n",
        "\n\n\n- zaczyna się od pustych linii\n",
        "10. dziesięć\n11. jedenaście\n",
        "- \n-\n- [ ] \n",
        "$$\nf(x) = a\n + b\n - c\n$$\n\n- Wzór:\n  $$\n  a\n  + b\n  $$\n- dalej\n",
    ])
}

/// More documents for undo / redo: Polish text and emoji, recurring tasks, a leading `---` rule
/// and an open `$$` formula as loaded (never normalised), callouts, ordered lists, page properties
/// that an edit before them turns into a paragraph.
fn delta_fixtures() -> Vec<String> {
    strs(&[
        "- Zażółć gęślą jaźń 😀👍🏽\n\t- dziecko ✅\n- [ ] Kupić żółty ser 📅 2026-10-30\n",
        "- [ ] Podlać kwiaty 🔁 co tydzień 📅 2026-10-30\n\t- notatka\n- [ ] Kupić żółty ser 📅 2026-10-30\n",
        "---\nAkapit pod kreską\n\nDrugi akapit\n",
        "- Wzór:\n  $$\n  a\n- b\n- $$\n- c\n",
        "> [!note] Notatka ąę\n> - a\n\n- b\n\t- c\n",
        "1. jeden\n2. dwa\n   1) trzy\n   2) cztery\n3. pięć\n",
        "- przed\n\nklucz:: wartość\nstatus:: szkic\n\n- po\n",
        "---\ntytuł: Łódź\n---\nklucz:: wartość\n\n# Nagłówek\n\n- [x] Zrobione ✅ 2026-10-29 ^id1\n",
    ])
}

fn crlf_of(f: &str) -> String {
    f.replace("\r\n", "\n").replace('\n', "\r\n")
}

fn chopped(f: &str) -> &str {
    &f[..f.len() - 1]
}

type Operation = fn(&mut BlockDocument, Option<usize>) -> EditResult;

/// An index the operation takes as it is (`None`, the C++'s -1: out of range).
fn ix(i: Option<usize>) -> usize {
    i.unwrap_or(usize::MAX)
}

/// `min(i + 1, count - 1)`.
fn last_of(d: &BlockDocument, i: Option<usize>) -> usize {
    match i {
        None => usize::MAX,
        Some(i) => (i + 1).min(d.count().saturating_sub(1)),
    }
}

/// The editing operations an undo step can hold, on block `i` (`None` for an empty document).
fn delta_operations() -> Vec<(&'static str, Operation)> {
    vec![
        ("setBody", |d, i| {
            d.set_body(ix(i), "Zażółć gęślą jaźń 😀\nnowa linia")
        }),
        ("typed", |d, i| match i {
            None => EditResult::default(),
            Some(i) => {
                let body = format!("{}ż", d.at(i).body);
                d.set_body(i, &body)
            }
        }),
        ("typed over", |d, i| match i {
            None => EditResult::default(),
            Some(i) => d.set_body_over(i, "- [ ] było", "Zażółć\ndalej"),
        }),
        ("rule", |d, i| d.set_body(ix(i), "---")),
        ("formula", |d, i| d.set_body(ix(i), "$$")),
        ("split at 0", |d, i| d.split(ix(i), 0, false)),
        ("split middle", |d, i| match i {
            None => EditResult::default(),
            Some(i) => {
                let body = &d.at(i).body;
                let middle = utf8_offset(body, utf16_len(body) / 2);
                d.split(i, middle, false)
            }
        }),
        ("split at end", |d, i| match i {
            None => EditResult::default(),
            Some(i) => {
                let end = d.at(i).body.len();
                d.split(i, end, false)
            }
        }),
        ("merge", |d, i| d.merge_with_previous(ix(i))),
        ("remove", |d, i| d.remove(ix(i), true)),
        ("remove one", |d, i| d.remove(ix(i), false)),
        ("indent", |d, i| d.indent(ix(i))),
        ("outdent", |d, i| d.outdent(ix(i))),
        ("up", |d, i| d.move_up(ix(i))),
        ("down", |d, i| d.move_down(ix(i))),
        ("toggle task", |d, i| d.toggle_task(ix(i), today(), 0)),
        ("done", |d, i| {
            d.set_task_status(ix(i), TaskStatus::Done, today(), 0)
        }),
        ("block id", |d, i| d.ensure_block_id(ix(i), None).edit),
        ("to list", |d, i| d.convert_to_list(ix(i))),
        ("to paragraph", |d, i| d.convert_to_paragraph(ix(i))),
        ("remove range", |d, i| {
            let last = last_of(d, i);
            d.remove_range(ix(i), last)
        }),
        ("indent range", |d, i| {
            let last = last_of(d, i);
            d.indent_range(ix(i), last)
        }),
        ("outdent range", |d, i| {
            let last = last_of(d, i);
            d.outdent_range(ix(i), last)
        }),
        ("range up", |d, i| {
            let last = last_of(d, i);
            d.move_range_up(ix(i), last)
        }),
        ("range down", |d, i| {
            let last = last_of(d, i);
            d.move_range_down(ix(i), last)
        }),
        ("insert item", |d, i| {
            let depth = i.map_or(0, |i| d.at(i).depth + 1);
            d.insert_after(i, "wstawiony ą", depth, true)
        }),
        ("insert paragraph", |d, i| {
            d.insert_after(i, "akapit ę", 0, false)
        }),
        ("insert at start", |d, _| {
            d.insert_after(None, "pierwszy ł", 0, true)
        }),
    ]
}

/// The Locator over `content` and its parse_note() against BlockDocument::new(content): the same
/// block — kind, prefix, body, heading level, language, task status, id, first line, blank lines
/// after — for every line (and none where index_at_line() has none). "" or what differed.
fn locator_difference(content: &str) -> String {
    let doc = BlockDocument::new(content);
    let note = parse_note(
        "Notatki/Strona.md",
        content,
        &VaultConfig::default(),
        &TimeZone::UTC,
    );
    let blocks = Locator::new(content, &note);
    let lines = content.matches('\n').count() + content.matches('\r').count() + 3;
    for line in 0..lines {
        let i = doc.index_at_line(line);
        let found = blocks.entry_at_line(line);
        let head: String = content.chars().take(120).collect();
        let place = format!("line {line} of {head:?}: ");
        if i.is_some() != found.is_some() {
            return format!(
                "{place}block {i:?}, the locator {}",
                if found.is_some() { "found one" } else { "none" }
            );
        }
        let (Some(i), Some(got)) = (i, found) else {
            continue;
        };
        let want = doc.at(i);
        if got.kind != want.kind
            || got.prefix != want.prefix
            || got.body != want.body
            || got.heading_level != want.heading_level
            || got.lang != want.lang
            || got.task_status != want.task_status
            || got.block_id != want.block_id
            || got.line != want.line
            || got.trailing != want.trailing
        {
            return format!(
                "{place}{} {}|{} (line {}) instead of {} {}|{} (line {})",
                kind_name(got.kind),
                got.prefix,
                got.body,
                got.line,
                kind_name(want.kind),
                want.prefix,
                want.body,
                want.line
            );
        }
    }
    String::new()
}

/// Text, blocks (with their uids) and empty paragraphs of `doc` equal to `want`; the parse of
/// every block too when `edits` (see difference()).
fn version_difference(doc: &BlockDocument, want: &BlockDocument, edits: bool) -> String {
    let d = difference(doc, want, edits, true);
    if !d.is_empty() {
        return d;
    }
    if doc.blank_blocks() != want.blank_blocks() {
        return "empty paragraphs differ".into();
    }
    String::new()
}

fn assert_empty(d: String) {
    assert!(d.is_empty(), "{d}");
}

/// A time limit of the C++ in a debug build (as BRULION_TEST_SLOWDOWN gives the C++ one).
fn budget(limit_ms: u64) -> Duration {
    Duration::from_millis(limit_ms * if cfg!(debug_assertions) { 10 } else { 2 })
}

const PIECES: &[&str] = &[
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
    "^id",
    "::",
    "TODO ",
    "📅 2026-10-15",
    "<div>",
    "\n",
    "\n",
    "\r\n",
    "zażółć",
    "x",
    " ",
    "1. ",
    "2) ",
    "<!--",
    "-->",
    "key:: v",
    "\u{FEFF}",
    "\r",
];

// --- round trip ----------------------------------------------------------------------------------

#[test]
fn round_trip() {
    let mut rows: Vec<(String, String)> = Vec::new();
    for (k, f) in fixtures().iter().enumerate() {
        rows.push((format!("fixture {k}"), f.clone()));
        rows.push((format!("fixture {k} crlf"), crlf_of(f)));
        if f.ends_with('\n') {
            rows.push((
                format!("fixture {k} no final newline"),
                chopped(f).to_string(),
            ));
        }
    }
    for (name, content) in rows {
        let doc = BlockDocument::new(&content);
        assert_eq!(doc.to_string(), content, "{name}");
        assert_eq!(doc.text(), content, "{name}");
        let joined: usize = (0..doc.count()).map(|i| doc.block_source(i).len()).sum();
        assert!(joined <= content.len(), "{name}");
    }
}

#[test]
fn round_trip_fuzz() {
    let mut rnd = Lcg(1234);
    for _ in 0..500 {
        let mut s = String::new();
        let len = 1 + rnd.next(80);
        for _ in 0..len {
            s.push_str(PIECES[rnd.next(PIECES.len())]);
        }
        let doc = BlockDocument::new(&s);
        assert_eq!(doc.to_string(), s);
    }
}

// --- one block found by line (Locator: the linked references) ------------------------------------

#[test]
fn locator_matches_the_document() {
    let mut all = fixtures();
    all.extend(delta_fixtures());
    all.extend(strs(&[
        "- [[Strona]] w wierszu\n\t- dziecko z [[Strona]]\n\t\t- wnuk ✅\n- [ ] zadanie [[Strona]] ^blok1\n",
        "---\naliases: [Łódź]\n---\n\n- po frontmatter i pustej linii\n",
        "\n---\ntytuł: nie frontmatter\n---\n- dalej\n",
        "klucz:: wartość\ndrugi:: też\n\nklucz2:: już nie właściwość strony\n- lista\n",
        "Akapit\nw dwóch liniach\n- lista po akapicie\n  ciąg dalszy\n\n    wcięty kod?\n",
        "    wcięty kod na początku\n\n- a\n",
        "* gwiazdka\n  + plus w środku\n    1. numer\n       - minus głęboko\n",
        "> - [ ] zadanie w cytacie [[Strona]]\n> zwykły tekst\n\n- poza cytatem\n",
    ]));
    for (k, f) in all.iter().enumerate() {
        let mut variants = vec![
            (format!("fixture {k}"), f.clone()),
            (format!("fixture {k} crlf"), crlf_of(f)),
            (format!("fixture {k} bom"), format!("\u{FEFF}{f}")),
        ];
        if f.ends_with('\n') {
            variants.push((
                format!("fixture {k} no final newline"),
                chopped(f).to_string(),
            ));
        }
        for (name, content) in variants {
            let d = locator_difference(&content);
            assert!(d.is_empty(), "{name}: {d}");
        }
    }
}

#[test]
fn locator_matches_the_document_fuzz() {
    let mut pieces = PIECES.to_vec();
    pieces.push("$$");
    let mut rnd = Lcg(4321);
    for _ in 0..800 {
        let mut s = String::new();
        let len = 1 + rnd.next(90);
        for _ in 0..len {
            s.push_str(pieces[rnd.next(pieces.len())]);
        }
        assert_empty(locator_difference(&s));
    }
}

#[test]
fn operations_fuzz() {
    // Random operations never crash, keep the text parseable, and their row changes replay.
    let docs = fixtures();
    let mut rnd = Lcg(99);
    for _ in 0..400 {
        let mut doc = BlockDocument::new(&docs[rnd.next(docs.len())]);
        for _ in 0..6 {
            let before = uids(&doc);
            let prior = doc.clone();
            let n = doc.count();
            let i = if n > 0 { rnd.next(n) } else { usize::MAX };
            let j = if n > 0 { rnd.next(n) } else { usize::MAX };
            let (lo, hi) = (i.min(j), i.max(j));
            let at = (n > 0).then_some(i);
            let r = match rnd.next(19) {
                0 => doc.set_body(i, "nowy **tekst** #tag\ndruga linia"),
                1 => doc.split(i, rnd.next(20), false),
                2 => doc.insert_after(at, "wstawiony", rnd.next(3), true),
                3 => doc.merge_with_previous(i),
                4 => {
                    let with_children = rnd.next(2) == 0;
                    doc.remove(i, with_children)
                }
                5 => doc.indent(i),
                6 => doc.outdent(i),
                7 => doc.move_up(i),
                8 => doc.move_down(i),
                9 => doc.toggle_task(i, today(), 0),
                10 => doc.ensure_block_id(i, None).edit,
                11 => doc.convert_to_list(i),
                12 => doc.convert_to_paragraph(i),
                13 => doc.remove_range(lo, hi),
                14 => doc.indent_range(lo, hi),
                15 => doc.outdent_range(lo, hi),
                16 => doc.move_range_up(lo, hi),
                17 => doc.move_range_down(lo, hi),
                _ => doc.insert_after(at, "akapit", 0, false),
            };
            assert_replays(&before, &uids(&doc), &r.changes, "");
            let text = doc.to_string();
            let fresh = BlockDocument::new(&text);
            assert_eq!(fresh.to_string(), text);
            // Read again with the parse of the blocks before and after the edit (it comes from
            // the operations): the same document.
            assert_empty(difference(
                &BlockDocument::with_reuse(&text, &doc),
                &fresh,
                false,
                false,
            ));
            assert_empty(difference(
                &BlockDocument::with_reuse(&text, &prior),
                &fresh,
                false,
                false,
            ));
            for b in 0..doc.count() {
                let e = doc.at(b);
                assert!(e.parent.is_none_or(|p| p < b));
                assert!(e.parent.is_none_or(|p| doc.at(p).depth + 1 == e.depth));
            }
            if let Some(f) = r.focus {
                assert!(f < doc.count());
            }
        }
    }
}

// --- reusing the parse of another document -------------------------------------------------------

#[test]
fn reuse() {
    let fm = "---\ntytuł: Zażółć\n---\n";
    let rest = "status:: szkic\n\n- [ ] zadanie ^z1\n";
    let fm_rest = format!("{fm}{rest}");
    // Frontmatter and page properties are only read at the top: the same text elsewhere is a
    // paragraph, a rule or a heading.
    let rows: Vec<(&str, String, String)> = vec![
        ("frontmatter removed", fm_rest.clone(), rest.to_string()),
        ("frontmatter added", rest.to_string(), fm_rest.clone()),
        ("frontmatter moved down", fm_rest.clone(), format!("- przed\n\n{fm_rest}")),
        ("page properties pushed down", "tags:: dom\n\n- a\n".into(), "- nowy\n\ntags:: dom\n\n- a\n".into()),
        ("page properties moved up", "- nowy\n\ntags:: dom\n\n- a\n".into(), "tags:: dom\n\n- a\n".into()),
        (
            "the same text at the top and below",
            "klucz:: wartość\n\n- a\n\nklucz:: wartość\n".into(),
            "- a\n\nklucz:: wartość\n\nklucz:: wartość\n".into(),
        ),
        ("blank lines before the first block", fm_rest.clone(), format!("\n\n{fm_rest}")),
        ("byte order mark", format!("\u{FEFF}{fm_rest}"), fm_rest.clone()),
        (
            "display math",
            "- Wzór:\n  $$\n  a\n- b\n- $$\n- c $$ d\n".into(),
            "- b\n- Wzór:\n  $$\n  a\n- $$\n- c $$ d\n- $$\n".into(),
        ),
        (
            "display math blocks",
            "$$\nf(x) = a\n+ b\n$$\n\n- Wzór:\n  $$\n  a\n  $$\n".into(),
            "- Wzór:\n  $$\n  a\n  $$\n\n$$\nf(x) = a\n+ b\n$$\n".into(),
        ),
        (
            "code fences",
            "```calc\nx = 1 zł\n```\n\n- ```\n  - nie lista\n  ```\n- y\n".into(),
            "- y\n- ```\n  - nie lista\n  ```\n\n```calc\nx = 1 zł\n```\n\n```query\ntype:tasks\n```\n".into(),
        ),
        (
            "tasks, ids and headings",
            "# Nagłówek ąę\n\n- [x] Zrobione ✅ 2026-10-14 ^id1\n- TODO Zadzwonić\n  SCHEDULED: <2026-10-15 Thu>\n## Dwa ##\n".into(),
            "## Dwa ##\n- TODO Zadzwonić\n  SCHEDULED: <2026-10-15 Thu>\n\n# Nagłówek ąę\n\n- [x] Zrobione ✅ 2026-10-14 ^id1\n- [-] Anulowane\n".into(),
        ),
        (
            "nesting changes",
            "- a\n\t- b\n\t  ciąg\n\t\t- c\n- d\n".into(),
            "- d\n\t\t- c\n\t- b\n\t  ciąg\n- a\n".into(),
        ),
        ("numbered lists", "1. jeden\n2. dwa\n   1) trzy\n".into(), "2. dwa\n   1) trzy\n1. jeden\n".into()),
        (
            "callouts and quotes",
            "> [!note] Notatka\n> - a\n\n- b\n\t- c\n".into(),
            "- b\n\t- c\n\n> [!note] Notatka\n> - a\n\n> cytat\n".into(),
        ),
        ("line endings", "- a\n- b\n  ciąg\n".into(), "- a\r\n- b\r\n  ciąg\r\n".into()),
        ("comments", "%% komentarz %%\n\nAkapit\n".into(), "Akapit\n\n%% komentarz %%\n".into()),
        ("to empty", fm_rest.clone(), String::new()),
        ("from empty", String::new(), fm_rest.clone()),
        (
            "malformed",
            "- \n-\n- [ ] \n```\nniezamknięty".into(),
            "-\n- \n```\nniezamknięty\n- [ ] ".into(),
        ),
    ];
    for (name, before, after) in rows {
        // A document built with the parse of another one (undo / redo re-read a page that is
        // mostly unchanged) is the document built from scratch: blocks with the same text whose
        // position changes the parse options (frontmatter, page properties) are parsed again.
        let fresh = BlockDocument::new(&after);
        let old = BlockDocument::new(&before);
        let d = difference(
            &BlockDocument::with_reuse(&after, &old),
            &fresh,
            true,
            false,
        );
        assert!(d.is_empty(), "{name}: {d}");
        // Reusing itself.
        let mut own = BlockDocument::new(&before);
        own.reread(&after);
        let mut fresh_own = BlockDocument::new(&before);
        fresh_own.set_content(&after);
        let d = difference(&own, &fresh_own, true, false);
        assert!(d.is_empty(), "{name} (itself): {d}");
        // And back, from a document whose blocks came from the reuse.
        let reused = BlockDocument::with_reuse(&after, &old);
        let d = difference(
            &BlockDocument::with_reuse(&before, &reused),
            &BlockDocument::new(&before),
            true,
            false,
        );
        assert!(d.is_empty(), "{name} (back): {d}");
    }
}

// --- versions and undo (deltas) ------------------------------------------------------------------

#[test]
fn delta_round_trip() {
    let mut rows: Vec<(String, String, bool)> = Vec::new();
    let mut all = fixtures();
    all.extend(delta_fixtures());
    for (k, f) in all.iter().enumerate() {
        let mut variants = vec![f.clone()];
        let crlf = crlf_of(f);
        if crlf != *f {
            variants.push(crlf);
        }
        if f.ends_with('\n') {
            variants.push(chopped(f).to_string());
        }
        if !f.starts_with('\u{FEFF}') && k % 3 == 0 {
            variants.push(format!("\u{FEFF}{f}"));
        }
        for (v, content) in variants.into_iter().enumerate() {
            rows.push((format!("fixture {k}/{v}"), content.clone(), false));
            rows.push((format!("fixture {k}/{v} empty paragraph"), content, true));
        }
    }
    let ops = delta_operations();
    for (row, content, blank) in rows {
        // Every operation, on every block: the delta of the edit turns the document back into
        // the version before it and forward again exactly — text, empty paragraphs, uids, every
        // entry field — and its row changes replay.
        let mut base = BlockDocument::new(&content);
        if blank {
            let Some(p) = (0..base.count())
                .find(|&p| base.at(p).kind == BlockKind::Paragraph && !base.at(p).body.is_empty())
            else {
                continue; // (QSKIP: no paragraph)
            };
            base.split(p, 0, false);
            assert!(!base.blank_blocks().is_empty(), "{row}");
        }
        let mut checks = 0;
        for (name, op) in &ops {
            let indices: Vec<Option<usize>> = if base.is_empty() {
                vec![None]
            } else {
                (0..base.count()).map(Some).collect()
            };
            for i in indices {
                let mut doc = base.clone();
                let before = doc.clone();
                let v = doc.version();
                op(&mut doc, i);
                let after = doc.clone();
                let delta = doc.diff_from(&v);
                let place = format!("{row}: {name} at {i:?}: ");
                assert_eq!(
                    delta.is_empty(),
                    version_difference(&after, &before, false).is_empty(),
                    "{place}"
                );
                for round in 0..2 {
                    let r = doc
                        .revert(&delta)
                        .unwrap_or_else(|| panic!("{place}revert refused"));
                    let d = version_difference(&doc, &before, round == 1);
                    assert!(d.is_empty(), "{place}revert: {d}");
                    assert_replays(&uids(&after), &uids(&doc), &r.changes, &place);
                    assert_eq!(r.focus, None, "{place}");
                    let r = doc
                        .reapply(&delta)
                        .unwrap_or_else(|| panic!("{place}reapply refused"));
                    let d = version_difference(&doc, &after, round == 1);
                    assert!(d.is_empty(), "{place}reapply: {d}");
                    assert_replays(&uids(&before), &uids(&doc), &r.changes, &place);
                }
                checks += 1;
            }
        }
        assert!(checks > 0, "{row}");
    }
}

#[test]
fn delta_fuzz() {
    // Random edits recorded as deltas: undone all in reverse and redone all, the document is each
    // version again; two steps joined (composed) and all steps joined undo and redo as one.
    let mut docs = fixtures();
    docs.extend(delta_fixtures());
    let mut rnd = Lcg(2026);
    let check = |doc: &BlockDocument, want: &BlockDocument, what: &str, step: usize| {
        let d = version_difference(doc, want, false);
        assert!(d.is_empty(), "{what} of step {step}: {d}");
    };
    let ops = delta_operations();
    for _ in 0..300 {
        let mut doc = BlockDocument::new(&docs[rnd.next(docs.len())]);
        let mut states = vec![doc.clone()];
        let mut deltas: Vec<Delta> = Vec::new();
        let mut all = Delta::default();
        for _ in 0..6 {
            let v = doc.version();
            let i = if doc.count() > 0 {
                Some(rnd.next(doc.count()))
            } else {
                None
            };
            (ops[rnd.next(ops.len())].1)(&mut doc, i);
            deltas.push(doc.diff_from(&v));
            states.push(doc.clone());
            // Small documents: the runs are never far apart.
            all = doc
                .composed(&all, deltas.last().unwrap(), false)
                .expect("composed");
        }
        let mut whole = doc.clone();
        assert!(whole.revert(&all).is_some());
        check(&whole, &states[0], "all undone", 0);
        assert!(whole.reapply(&all).is_some());
        check(&whole, states.last().unwrap(), "all redone", 0);

        for k in (0..deltas.len()).rev() {
            if k >= 1 {
                let two = doc
                    .composed(&deltas[k - 1], &deltas[k], false)
                    .expect("two composed");
                let mut copy = doc.clone();
                assert!(copy.revert(&two).is_some());
                check(&copy, &states[k - 1], "two undone", k);
                assert!(copy.reapply(&two).is_some());
                check(&copy, &states[k + 1], "two redone", k);
            }
            let rows = uids(&doc);
            let r = doc.revert(&deltas[k]).expect("undo");
            check(&doc, &states[k], "undo", k);
            assert_replays(&rows, &uids(&doc), &r.changes, "");
        }
        for (k, delta) in deltas.iter().enumerate() {
            assert!(doc.reapply(delta).is_some());
            check(&doc, &states[k + 1], "redo", k);
        }
    }
}

#[test]
fn delta_refuses_other_versions() {
    // A delta applies only to its own version: anything else is left as it is, never patched.
    for how in [
        "undone twice",
        "redone twice",
        "text of the block",
        "same text, other blocks",
        "a block more",
        "byte order mark",
        "final newline",
        "empty document",
    ] {
        let content = "- a\n- Zażółć gęślą\n\t- dziecko\n- c 😀\n";
        let mut doc = BlockDocument::new(content);
        let v = doc.version();
        doc.indent(3); // "c" becomes a child of "Zażółć": the run is that block
        let delta = doc.diff_from(&v);
        assert!(!delta.is_empty(), "{how}");
        let mut other = BlockDocument::default();
        let mut redo = false;
        match how {
            "undone twice" => {
                assert!(doc.revert(&delta).is_some(), "{how}");
                other = doc.clone();
            }
            "redone twice" => {
                other = doc.clone();
                redo = true;
            }
            "text of the block" => {
                other = doc.clone();
                other.set_body(3, "c zmienione");
            }
            "same text, other blocks" => other = BlockDocument::new(&doc.to_string()),
            "a block more" => {
                other = doc.clone();
                let last = other.count() - 1;
                other.insert_after(Some(last), "nowy", 0, true);
            }
            "byte order mark" | "final newline" => {
                // The same blocks (uids) in a document with other edges.
                let text = doc.to_string();
                other = BlockDocument::new(&if how == "final newline" {
                    chopped(&text).to_string()
                } else {
                    format!("\u{FEFF}{text}")
                });
                let same: Vec<(usize, u64)> =
                    (0..doc.count()).map(|i| (i, doc.at(i).uid)).collect();
                other.adopt_uids(&same);
                assert_eq!(uids(&other), uids(&doc), "{how}");
            }
            _ => {}
        }
        let text = other.to_string();
        let rows = uids(&other);
        let r = if redo {
            other.reapply(&delta)
        } else {
            other.revert(&delta)
        };
        assert!(r.is_none(), "{how}");
        assert_eq!(other.to_string(), text, "{how}");
        assert_eq!(uids(&other), rows, "{how}");
    }
}

#[test]
fn set_body_over_takes_the_marker_with_the_text_it_came_with() {
    // (What the block was, the text typed into it first, the one typed over that, the result.)
    for (was, first, then, expected) in [
        ("akapit", "- punkt", "punkt", "a\n\npunkt\n\nz\n"),
        (
            "akapit",
            "- [ ] żółw",
            "- [ ] żółw i jeż",
            "a\n\n- [ ] żółw i jeż\n\nz\n",
        ),
        (
            "- [ ] było",
            "TODO jest",
            "[ ] jest",
            "a\n\n- [ ] jest\n\nz\n",
        ),
        (
            "3. trzy",
            "drugi\nwiersz",
            "inny\nwiersz",
            "a\n\n3. inny\n   wiersz\n\nz\n",
        ),
    ] {
        let mut doc = BlockDocument::new(&format!("a\n\n{was}\n\nz\n"));
        doc.set_body(1, first);
        let entry = doc.entry_as(1, was);
        let fresh = BlockDocument::new(&format!("a\n\n{was}\n\nz\n"));
        assert_eq!(
            (entry.kind, &entry.prefix, &entry.body),
            (fresh.at(1).kind, &fresh.at(1).prefix, &fresh.at(1).body)
        );
        let uid = doc.at(1).uid;
        let v = doc.version();
        doc.set_body_over(1, was, then);
        assert_eq!(doc.to_string(), expected);
        assert_eq!(doc.at(1).uid, uid);
        // Undone and saved again: nothing is left of either step.
        let delta = doc.diff_from(&v);
        assert!(doc.revert(&delta).is_some());
        assert!(!doc.set_body_over(1, was, first).changed());
    }
    let mut doc = BlockDocument::new("a\n");
    assert!(!doc.set_body_over(7, "a", "b").changed());
}

#[test]
fn delta_holds_changes_only() {
    // One character typed into a 100 000-character code block: the step holds a few characters.
    let line = "linia kodu zażółć gęślą jaźń\n";
    let mut code = String::from("```\n");
    let mut units = utf16_len(&code);
    while units < 100_000 {
        code.push_str(line);
        units += utf16_len(line);
    }
    code.push_str("```");
    let content = format!("- przed\n\n{code}\n\n- po\n");
    let mut doc = BlockDocument::new(&content);
    assert_eq!(doc.at(1).kind, BlockKind::Code);
    let v = doc.version();
    let body = doc.at(1).body.clone();
    let at = utf8_offset(&body, 5000);
    doc.set_body(1, &format!("{}ż{}", &body[..at], &body[at..]));
    let delta = doc.diff_from(&v);
    assert!(delta.size() < 50, "{}", delta.size());
    assert!(doc.revert(&delta).is_some());
    assert_eq!(doc.to_string(), content);

    // A removed subtree: the step holds its text.
    let removed = "- rodzic ąę\n\t- dziecko 1\n\t- dziecko 2\n";
    let mut tree = BlockDocument::new(&format!("- a\n{removed}- b\n"));
    let v = tree.version();
    tree.remove(1, true);
    assert_eq!(tree.to_string(), "- a\n- b\n");
    let delta = tree.diff_from(&v);
    assert!(
        delta.size() >= removed.len() && delta.size() <= removed.len() + 4,
        "{}",
        delta.size()
    );
    // Nothing changed: an empty delta.
    assert!(tree.diff_from(&tree.version()).is_empty());
    assert_eq!(tree.diff_from(&tree.version()).size(), 0);
}

#[test]
fn delta_keeps_uids_of_changed_blocks() {
    // Undo and redo report a block in both versions as changed, never removed and inserted.
    let mut doc = BlockDocument::new("- a\n- bęben\n\t- c\n- d\n");
    let rows = uids(&doc);
    let v = doc.version();
    doc.set_body(1, "bęben i trąbka");
    let delta = doc.diff_from(&v);
    assert_eq!(
        describe(&doc.revert(&delta).unwrap().changes),
        "changed 1+1"
    );
    assert_eq!(uids(&doc), rows);
    assert_eq!(
        describe(&doc.reapply(&delta).unwrap().changes),
        "changed 1+1"
    );
    // A move: rows moved (and changed where the indentation follows), nothing removed.
    let v = doc.version();
    doc.move_down(1);
    let delta = doc.diff_from(&v);
    let moved = describe(&doc.revert(&delta).unwrap().changes);
    assert!(
        moved.starts_with("moved") && !moved.contains("removed") && !moved.contains("inserted"),
        "{moved}"
    );
    assert_eq!(uids(&doc), rows);
    // Enter at the end: only the new block comes and goes.
    let v = doc.version();
    doc.split(3, 1, false);
    let delta = doc.diff_from(&v);
    assert_eq!(
        describe(&doc.revert(&delta).unwrap().changes),
        "removed 4+1"
    );
    assert_eq!(
        describe(&doc.reapply(&delta).unwrap().changes),
        "inserted 4+1"
    );
}

#[test]
fn delta_restores_the_version_exactly() {
    // Normalisations of an edit are undone with it (the version comes back as it was loaded).
    let rows: &[(&str, &str, usize, &str, &str)] = &[
        (
            "leading rule",
            "---\nAkapit\n\nDrugi\n",
            2,
            "---",
            "\n---\nAkapit\n\n---\n",
        ),
        (
            "open formula",
            "- Wzór:\n  $$\n  a\n  $$\n- b\n- c\n  $$\n  d\n  $$\n",
            0,
            "Wzór ąę:\n$$\na",
            "- Wzór ąę:\n  $$\n  a\n\n- b\n- c\n  $$\n  d\n  $$\n",
        ),
        (
            "no final newline",
            "Ala\n\nOla",
            1,
            "Ola ma kota",
            "Ala\n\nOla ma kota",
        ),
        (
            "crlf",
            "- a\r\n- b\r\n",
            1,
            "b\nżółw",
            "- a\r\n- b\r\n  żółw\r\n",
        ),
        // Page properties are only read at the top: what is before them decides.
        (
            "properties",
            "- przed\n\nklucz:: wartość\n",
            0,
            "",
            "klucz:: wartość\n",
        ),
    ];
    for &(name, content, block, body, edited) in rows {
        let mut doc = BlockDocument::new(content);
        let before = entries(&doc);
        let v = doc.version();
        if body.is_empty() {
            doc.remove(block, true);
        } else {
            doc.set_body(block, body);
        }
        assert_eq!(doc.to_string(), edited, "{name}");
        let after = entries(&doc);
        let delta = doc.diff_from(&v);
        assert!(doc.revert(&delta).is_some(), "{name}");
        assert_eq!(doc.to_string(), content, "{name}");
        assert_eq!(entries(&doc), before, "{name}");
        assert_eq!(
            entries(&doc),
            entries(&BlockDocument::new(content)),
            "{name}"
        );
        assert!(doc.reapply(&delta).is_some(), "{name}");
        assert_eq!(doc.to_string(), edited, "{name}");
        assert_eq!(entries(&doc), after, "{name}");
    }
}

#[test]
fn delta_compose_keeps_distant_steps_apart() {
    let content: String = (0..200).map(|i| format!("- wpis {i} źdźbło\n")).collect();
    let mut doc = BlockDocument::new(&content);
    // Typing in one block, one character at a time: one small step.
    let mut typing = Delta::default();
    for c in "ą ć ę ł ń ó ś ź ż 😀 👍🏽".split(' ') {
        let v = doc.version();
        let body = format!("{}{c}", doc.at(10).body);
        doc.set_body(10, &body);
        typing = doc
            .composed(&typing, &doc.diff_from(&v), false)
            .expect("typing composes");
    }
    // (The C++'s bound is 20 characters: the 15 UTF-16 units typed are 30 bytes.)
    assert!(typing.size() < 35, "{}", typing.size());
    let mut copy = doc.clone();
    assert!(copy.revert(&typing).is_some());
    assert_eq!(copy.to_string(), content);
    // Typing merges (bounded): edits far apart (more than MAX_COMPOSE_GAP untouched blocks
    // between them) stay two steps; near ones join. Unbounded (a step amended once) they join at
    // any distance and undo and redo as one.
    let v = doc.version();
    doc.set_body(20, "blisko");
    let near = doc.diff_from(&v);
    assert!(doc.composed(&typing, &near, true).is_some());
    let before_far = doc.to_string();
    let v = doc.version();
    doc.set_body(20 + BlockDocument::MAX_COMPOSE_GAP + 2, "daleko");
    let distant = doc.diff_from(&v);
    assert!(doc.composed(&near, &distant, true).is_none());
    let amended = doc.composed(&near, &distant, false).expect("amended");
    let after_far = doc.to_string();
    let mut copy = doc.clone();
    assert!(copy.revert(&amended).is_some());
    assert_eq!(
        copy.to_string(),
        before_far.replace("- blisko\n", "- wpis 20 źdźbło\n")
    );
    assert!(copy.reapply(&amended).is_some());
    assert_eq!(copy.to_string(), after_far);
    assert_eq!(uids(&copy), uids(&doc));
    // Deltas that do not chain: the same step twice.
    assert!(doc.composed(&near, &near, false).is_none());
    assert!(doc.composed(&near, &near, true).is_none());

    // A step that changed blocks far apart, then typing: bounded (typing merges) the joined run
    // may not pass MAX_COMPOSE_RUN blocks; unbounded it joins and undoes as one.
    let many: String = (0..400).map(|i| format!("- wpis {i} gęślą\n")).collect();
    let mut far = BlockDocument::new(&many);
    let v = far.version();
    far.set_body(10, "zmieniony ą");
    far.set_body(10 + BlockDocument::MAX_COMPOSE_RUN + 5, "daleko ę");
    let wide = far.diff_from(&v);
    let v = far.version();
    far.set_body(10, "zmieniony ąż");
    let typed = far.diff_from(&v);
    assert!(far.composed(&wide, &typed, true).is_none());
    let joined = far.composed(&wide, &typed, false).expect("joined");
    assert!(far.revert(&joined).is_some());
    assert_eq!(far.to_string(), many);
}

#[test]
fn uids_are_unique_across_documents() {
    // Two documents of the same text share no uid; adopt_uids() makes one the other's blocks, so
    // a delta of one applies to the other.
    let text = "---\ntytuł: Zażółć\n---\n- a\n\t- b ąę\n- c\n";
    let mut a = BlockDocument::new(text);
    let mut b = BlockDocument::new(text);
    let ua = uids(&a);
    for uid in uids(&b) {
        assert!(!ua.contains(&uid));
    }
    let same: Vec<(usize, u64)> = (0..a.count()).map(|i| (i, a.at(i).uid)).collect();
    b.adopt_uids(&same);
    assert_eq!(uids(&b), ua);
    let v = a.version();
    a.indent(3);
    assert!(b.reapply(&a.diff_from(&v)).is_some());
    assert_empty(difference(&a, &b, true, true));
    // New blocks never take a uid that exists.
    let before = uids(&b);
    b.insert_after(Some(1), "nowy", 1, true);
    for i in 0..b.count() {
        let n = before.iter().filter(|&&u| u == b.at(i).uid).count();
        assert_eq!(n, if b.at(i).body == "nowy" { 0 } else { 1 });
    }
}

// --- entries -------------------------------------------------------------------------------------

#[test]
fn entries_of_a_mixed_note() {
    let src = "---\ntitle: x\n---\n\n# Tytuł\n\nAkapit\ndruga linia\n\n- [ ] zadanie ^abc\n\t- dziecko\n\t  kontynuacja\n1. jeden\n\n```js\ncode\n```\n";
    let doc = BlockDocument::new(src);
    assert_eq!(
        entries(&doc),
        strs(&[
            "fm:0:|---⏎title: x⏎---",
            "h:0:|# Tytuł",
            "p:0:|Akapit⏎druga linia",
            "li:0:- |[ ] zadanie ^abc",
            "li:1:→- |dziecko⏎kontynuacja",
            "li:0:1. |jeden",
            "code:0:|```js⏎code⏎```",
        ])
    );
    assert_eq!(doc.at(1).heading_level, 1);
    assert_eq!(doc.at(3).task_status, Some(TaskStatus::Todo));
    assert_eq!(doc.at(3).block_id, "abc");
    assert!(doc.at(4).task_status.is_none());
    assert_eq!(doc.at(4).parent, Some(3));
    assert_eq!(doc.at(6).lang, "js");
    assert_eq!(&*doc.at(0).trailing, "\n");
    assert_eq!(&*doc.at(3).trailing, "");
    assert_eq!(lines_of(&doc), vec![0, 4, 6, 9, 10, 12, 14]);
    assert_eq!(doc.index_at_line(5), Some(1));
    assert_eq!(doc.index_at_line(11), Some(4));
    assert_eq!(doc.index_at_line(16), Some(6));
    assert_eq!(doc.index_at_line(17), Some(6)); // the empty line after the final newline
    assert_eq!(doc.index_at_line(18), None);
    assert!(doc.has_children(3));
    assert!(!doc.has_children(4));
    assert_eq!(doc.subtree_range(3), Some(RowRange { first: 3, count: 2 }));
    assert_eq!(doc.subtree_range(1), Some(RowRange { first: 1, count: 1 }));
    assert_eq!(doc.block_source(4), "\t- dziecko\n\t  kontynuacja");
}

#[test]
fn callouts_and_quotes_are_one_block() {
    let doc = BlockDocument::new("> [!todo] Lista\n> - [ ] a\n>   - [ ] b\n\n> cytat\n> - x\n");
    assert_eq!(
        entries(&doc),
        strs(&[
            "callout:0:|> [!todo] Lista⏎> - [ ] a⏎>   - [ ] b",
            "quote:0:|> cytat⏎> - x"
        ])
    );
}

// A display formula between `$$` lines is one block, also when its lines look like list items or
// quotes (SYNTAX §11): the editor's blocks and the parser's agree, also after an edit.
#[test]
fn display_math_is_one_block() {
    let mut doc = BlockDocument::new(
        "$$\nf(x) = a\n+ b\n- c\n$$\n\n- Wzór:\n  $$\n  a\n  > b\n  1. c\n  $$\n- dalej\n",
    );
    assert_eq!(
        entries(&doc),
        strs(&[
            "p:0:|$$⏎f(x) = a⏎+ b⏎- c⏎$$",
            "li:0:- |Wzór:⏎$$⏎a⏎> b⏎1. c⏎$$",
            "li:0:- |dalej"
        ])
    );
    assert!(doc.set_body(1, "Wzór:\n$$\nx\n+ y\n- z\n$$").changed());
    assert_eq!(
        doc.to_string(),
        "$$\nf(x) = a\n+ b\n- c\n$$\n\n- Wzór:\n  $$\n  x\n  + y\n  - z\n  $$\n- dalej\n"
    );
    assert_eq!(
        entries(&BlockDocument::new(&doc.to_string())),
        entries(&doc)
    );
    // Without a closing `$$` line the lines are blocks of their own.
    assert_eq!(
        entries(&BlockDocument::new("$$\na\n- b\n")),
        strs(&["p:0:|$$⏎a", "li:0:- |b"])
    );
}

fn reread_entries(doc: &BlockDocument) -> Vec<String> {
    entries(&BlockDocument::new(&doc.to_string()))
}

// Review regression: a `$$` line an edit leaves without its closing line reached the `$$` line of
// a later list item (no blank line between them), and the saved file read every block in between
// as part of that formula — their tasks and reminders gone from the index.
#[test]
fn display_math_never_swallows_later_blocks() {
    // The closing `$$` of the first of two formulas deleted.
    let mut doc = BlockDocument::new(
        "- Wzór:\n  $$\n  a\n  $$\n- [ ] Zadanie ⏰ 2026-10-20 9:00\n- Drugi:\n  $$\n  b\n  $$\n",
    );
    assert_eq!(doc.count(), 3);
    assert!(doc.set_body(0, "Wzór:\n$$\na").changed());
    assert_eq!(reread_entries(&doc), entries(&doc));
    assert_eq!(
        parse_note(
            "a.md",
            &doc.to_string(),
            &VaultConfig::default(),
            &TimeZone::UTC
        )
        .tasks
        .len(),
        1
    );
    // Typed back, the formula is whole again.
    assert!(doc.set_body(0, "Wzór:\n$$\na\n$$").changed());
    assert_eq!(reread_entries(&doc), entries(&doc));
    assert_eq!(doc.count(), 3);
    // The blank line uses the note's line ends; the other blocks keep their bytes.
    let mut crlf = BlockDocument::new(
        "- Wzór:\r\n  $$\r\n  a\r\n  $$\r\n- [ ] b\r\n- c\r\n  $$\r\n  d\r\n  $$\r\n",
    );
    assert!(crlf.set_body(0, "Wzór:\n$$\na").changed());
    assert_eq!(
        crlf.to_string(),
        "- Wzór:\r\n  $$\r\n  a\r\n\r\n- [ ] b\r\n- c\r\n  $$\r\n  d\r\n  $$\r\n"
    );
    assert_eq!(reread_entries(&crlf), entries(&crlf));
    // A closing `$$` line typed in a later item, an opening one above it.
    let mut later = BlockDocument::new("- $$\n- b\n");
    assert_eq!(later.count(), 2);
    assert!(later.set_body(1, "b\n$$").changed());
    assert_eq!(reread_entries(&later), entries(&later));
    // Enter inside a formula of an outline: two items, neither a formula.
    let mut split = BlockDocument::new("- $$\n  a\n  b\n  $$\n- c\n");
    assert_eq!(split.count(), 2);
    assert!(split.split(0, 5, false).changed());
    assert_eq!(split.count(), 3);
    assert_eq!(reread_entries(&split), entries(&split));
    // A move that puts an item with an unclosed `$$` above one that has a `$$` line.
    let mut moved = BlockDocument::new("- x\n  $$\n  y\n  $$\n- $$\n\n- z\n");
    assert_eq!(moved.count(), 3);
    assert!(moved.move_up(1).changed());
    assert_eq!(reread_entries(&moved), entries(&moved));
    // Untouched: an unclosed `$$` that reaches no `$$` line gets no blank line.
    let mut plain = BlockDocument::new("- $$\n- b\n");
    assert!(plain.set_body(1, "c").changed());
    assert_eq!(plain.to_string(), "- $$\n- c\n");
    // Nor when the later `$$` is no line of its own (a formula in the text, a comment beside it).
    let mut in_text = BlockDocument::new("- $$\n- b\n- wzór $$x$$ %%uwaga%%\n  $$ %%a%%x\n");
    assert_eq!(in_text.count(), 3);
    assert!(in_text.set_body(1, "c").changed());
    assert_eq!(
        in_text.to_string(),
        "- $$\n- c\n- wzór $$x$$ %%uwaga%%\n  $$ %%a%%x\n"
    );
    assert_eq!(reread_entries(&in_text), entries(&in_text));
    // A comment beside the closing `$$` line: it closes the formula.
    let comment = BlockDocument::new("- $$\n- b\n- c\n  $$ %%koniec%%\n");
    assert_eq!(comment.count(), 1);
    let mut split2 = BlockDocument::new("- $$\n  a\n  b\n  $$ %%koniec%%\n");
    assert!(split2.split(0, 5, false).changed());
    assert_eq!(reread_entries(&split2), entries(&split2));
}

// Review regression: a task status for a block that is a display formula wrote "- [ ] $$", which
// opens no formula: its lines that look like list items became blocks of their own when the page
// was read again.
#[test]
fn display_math_gets_no_task_status() {
    let src = "- Zadanie\n- $$\n  a\n  + b\n  $$\n\n$$\nf(x)\n- c\n$$\n";
    let mut doc = BlockDocument::new(src);
    assert_eq!(doc.count(), 3);
    for status in [TaskStatus::Todo, TaskStatus::Done, TaskStatus::Cancelled] {
        assert!(!doc.set_task_status(1, status, today(), 0).changed());
        assert!(!doc.set_task_status(2, status, today(), 0).changed());
    }
    assert!(!doc.toggle_task(1, today(), 0).changed());
    assert!(!doc.toggle_task(2, today(), 0).changed());
    assert_eq!(doc.to_string(), src);
    assert!(
        doc.set_task_status(0, TaskStatus::Todo, today(), 0)
            .changed()
    );
    assert_eq!(doc.to_string(), format!("- [ ] Zadanie\n{}", &src[10..]));
    assert_eq!(reread_entries(&doc), entries(&doc));
    // A "- [ ] $$" written elsewhere is a task: it opens no formula, its status changes.
    let mut task = BlockDocument::new("- [ ] $$\n- b\n");
    assert!(
        task.set_task_status(0, TaskStatus::Done, today(), 0)
            .changed()
    );
    assert_eq!(task.to_string(), "- [x] $$ ✅ 2026-10-14\n- b\n");
}

#[test]
fn properties_only_at_the_top() {
    let top = BlockDocument::new("title:: X\ntags:: a\n\n- a\n\nkey:: value\n");
    assert_eq!(
        entries(&top),
        strs(&["fm:0:|title:: X⏎tags:: a", "li:0:- |a", "p:0:|key:: value"])
    );
    let bom = BlockDocument::new("\u{FEFF}---\na: 1\n---\nprop:: 1\n- x\n");
    assert_eq!(
        entries(&bom),
        strs(&["fm:0:|---⏎a: 1⏎---", "fm:0:|prop:: 1", "li:0:- |x"])
    );
    assert_eq!(bom.to_string(), "\u{FEFF}---\na: 1\n---\nprop:: 1\n- x\n");
    let not_top = BlockDocument::new("Akapit\n\n---\na: 1\n---\n");
    assert_eq!(
        entries(&not_top),
        strs(&["p:0:|Akapit", "hr:0:|---", "h:0:|a: 1⏎---"])
    );
}

#[test]
fn crlf_insertions() {
    let mut doc = BlockDocument::new("- a\r\n");
    doc.insert_after(Some(0), "b\nc", 0, true);
    assert_eq!(doc.to_string(), "- a\r\n- b\r\n  c\r\n");
    doc.split(1, 1, false); // the line break at the split point is dropped
    assert_eq!(doc.to_string(), "- a\r\n- b\r\n- c\r\n");
}

#[test]
fn leading_comment_becomes_a_block() {
    let doc = BlockDocument::new("\n%% ukryty %%\n\nTekst\n");
    assert_eq!(entries(&doc), strs(&["p:0:|%% ukryty %%", "p:0:|Tekst"]));
    assert_eq!(doc.at(0).line, 1);
}

#[test]
fn empty_document() {
    let mut doc = BlockDocument::default();
    assert!(doc.is_empty());
    assert_eq!(doc.to_string(), "");
    let r = doc.insert_after(None, "pierwszy", 0, true);
    assert_eq!(doc.to_string(), "- pierwszy\n");
    assert_eq!(describe(&r.changes), "inserted 0+1");
    assert_eq!(r.focus, Some(0));
    assert_eq!(r.cursor, Some(8));
    let mut blank = BlockDocument::new("\n\n");
    blank.insert_after(None, "x", 0, true);
    assert_eq!(blank.to_string(), "\n\n- x\n");
}

// --- set_body ------------------------------------------------------------------------------------

#[test]
fn set_body_reindents_continuation_lines() {
    let mut doc = BlockDocument::new("- a\n\t- b\n\t  c\n- d\n");
    let r = doc.set_body(1, "x\ny\n\nz");
    assert_eq!(doc.to_string(), "- a\n\t- x\n\t  y\n\n\t  z\n- d\n");
    assert_eq!(describe(&r.changes), "changed 1+1");
    assert_eq!(doc.at(1).body, "x\ny\n\nz");
    assert!(!doc.set_body(1, "x\ny\n\nz").changed());
}

/// An item shows its code with the indentation it has to Markdown, which counts it from the line
/// that opens the code, wherever that one stands; and a letter typed in the item leaves the code
/// what it is.
#[test]
fn typing_in_an_item_keeps_the_indentation_of_its_code() {
    // The item, what it shows, and the item after "x" typed at the end of its first line.
    let rows = [
        (
            "a recipe that stands before the item's text",
            "10. Kompilacja\n  ```make\n  all:\n  \tcc -o żółw a.c\n  ```\n",
            "Kompilacja\n```make\nall:\n\tcc -o żółw a.c\n```",
            "10. Kompilacjax\n    ```make\n    all:\n    \tcc -o żółw a.c\n    ```\n",
        ),
        (
            "code a column before the text, with an empty line and one of blanks",
            "1. Krok\n  ```python\n  if ż:\n    y()\n\n     \n  ```\n",
            "Krok\n```python\nif ż:\n  y()\n\n   \n```",
            "1. Krokx\n   ```python\n   if ż:\n     y()\n\n      \n   ```\n",
        ),
        (
            "in a nested item",
            "- Kot\n\t1. Krok\n\t  ```\n\t  a\n\t    ż\n\t  ```\n",
            "Krok\n```\na\n  ż\n```",
            "- Kot\n\t1. Krokx\n\t   ```\n\t   a\n\t     ż\n\t   ```\n",
        ),
        (
            "in a task, left open",
            "- [ ] Krok\n ~~~\n a\n   ż\n",
            "[ ] Krok\n~~~\na\n  ż",
            "- [ ] Krokx\n  ~~~\n  a\n    ż\n",
        ),
        (
            "a tab across the column of the text",
            "1. Krok\n   ```\n\ta\n\t\tż\n\t```\n",
            "Krok\n```\n a\n \tż\n```",
            "1. Krokx\n   ```\n    a\n    \tż\n   ```\n",
        ),
        (
            "a marker with a tab behind it",
            "1.\tKrok\n  ```\n  a\n  \tż\n  ```\n",
            "Krok\n```\na\n\tż\n```",
            "1.\tKrokx\n  \t```\n  \ta\n  \t\tż\n  \t```\n",
        ),
        (
            "each code from a column of its own, and a line before the one that opens it",
            "10. Krok\n  ```\n  a\n    ż\n  ```\n     ~~~\n    c\n       ó\n     ~~~\n",
            "Krok\n```\na\n  ż\n```\n ~~~\nc\n   ó\n ~~~",
            "10. Krokx\n    ```\n    a\n      ż\n    ```\n     ~~~\n    c\n       ó\n     ~~~\n",
        ),
        (
            "that opens on the item's first line",
            "- ```\n  if ż:\n\ty()\n ```\n",
            "```\nif ż:\n  y()\n```",
            "- ```x\n  if ż:\n    y()\n  ```\n",
        ),
        (
            "that opens there, a line further out than the one before",
            "- ```\n\ta\n  ż\n\t```\n",
            "```\n  a\nż\n```",
            "- ```x\n    a\n  ż\n  ```\n",
        ),
        // (Tabs in front of every line stay tabs.)
        (
            "that opens there, behind tabs",
            "- ```\n\ta\n\t\tż\n\n\t```\n",
            "```\na\n\tż\n\n```",
            "- ```x\n\ta\n\t\tż\n\n\t```\n",
        ),
        (
            "behind tabs",
            "- Krok\n\t```\n\ta\n\t\tż\n\t```\n",
            "Krok\n```\na\n\tż\n```",
            "- Krokx\n\t```\n\ta\n\t\tż\n\t```\n",
        ),
        (
            "in the text of the item further out, which stands behind this one",
            "- Kot\n  - Krok\n  ```\n  a\n    ż\n  ```\n",
            "Krok\n```\na\n  ż\n```",
            "- Kot\n  - Krokx\n    ```\n    a\n      ż\n    ```\n",
        ),
        (
            "that opens there, a line before the item's text",
            "1. ```\n  a\n    ż\n   ```\n",
            "```\na\n ż\n```",
            "1. ```x\n   a\n    ż\n   ```\n",
        ),
        (
            "behind a comment that stands before the item's text",
            "10. Krok\n  %%k%%```\n  a\n    ż\n  ```\n",
            "Krok\n%%k%%```\na\n  ż\n```",
            "10. Krokx\n    %%k%%```\n    a\n      ż\n    ```\n",
        ),
        (
            "behind a comment, which moves with its line",
            "10. Krok\n    %%k%%```\n    a\n      ż\n    ```\n",
            "Krok\n%%k%%```\na\n  ż\n```",
            "10. Krokx\n    %%k%%```\n    a\n      ż\n    ```\n",
        ),
    ];
    for (what, note, shown, typed) in rows {
        for eol in ["\n", "\r\n"] {
            let mut doc = BlockDocument::new(&note.replace('\n', eol));
            let i = doc.count() - 1;
            assert_eq!(doc.at(i).body, shown, "{what}");
            let (first, rest) = shown.split_once('\n').expect("code");
            assert!(doc.set_body(i, &format!("{first}x\n{rest}")).changed());
            assert_eq!(doc.to_string(), typed.replace('\n', eol), "{what}");
            // The letter taken back: the code is what it was, though it can stand elsewhere.
            assert!(doc.set_body(i, shown).changed());
            assert_eq!(doc.at(i).body, shown, "{what}");
            assert_reads_back(&doc, what);
        }
    }
}

/// The same through the edits that take an item's text apart, put it together or make another
/// block of it.
#[test]
fn an_item_split_joined_or_converted_keeps_the_indentation_of_its_code() {
    type Op = fn(&mut BlockDocument) -> EditResult;
    let rows: [(&str, &str, Op, &str); 8] = [
        (
            "Enter before the code",
            "10. Krok\n  ```\n  a\n    ż\n  ```\n",
            |d| d.split(0, "Krok".len(), false),
            "10. Krok\n11. ```\n    a\n      ż\n    ```\n",
        ),
        (
            "Enter behind the code",
            "10. Krok\n  ```\n  a\n    ż\n  ```\n     dalej\n       niżej\n",
            |d| d.split(0, "Krok\n```\na\n  ż\n```".len(), false),
            "10. Krok\n    ```\n    a\n      ż\n    ```\n11.  dalej\n       niżej\n",
        ),
        (
            "joined to the item before",
            "10. Kot\n11. Krok\n  ```\n  a\n    ż\n  ```\n",
            |d| d.merge_with_previous(1),
            "10. KotKrok\n    ```\n    a\n      ż\n    ```\n",
        ),
        (
            "an item joined to one with code",
            "1. Krok\n  ```\n  a\n    ż\n  ```\n2. i dalej\n",
            |d| d.merge_with_previous(1),
            "1. Krok\n   ```\n   a\n     ż\n   ```i dalej\n",
        ),
        (
            "no item any more",
            "1. ```\n    a\n\t  ż\n   ```\n",
            |d| d.convert_to_paragraph(0),
            "```\n a\n   ż\n```\n",
        ),
        (
            "indented code made an item",
            "  ```\n  a\n\n    ż\n  ```\n",
            |d| d.convert_to_list(0),
            "- ```\n  a\n\n    ż\n  ```\n",
        ),
        (
            "by Tab, with a tab across the column it is indented to",
            "   ~~~\n\tif ż:\n\t\ty()\n x\n   ~~~\n",
            |d| d.indent(0),
            "- ~~~\n   if ż:\n   \ty()\n  x\n  ~~~\n",
        ),
        (
            "any other indented block",
            "  <div>\n    <p>ż</p>\n </div>\n",
            |d| d.convert_to_list(0),
            "- <div>\n    <p>ż</p>\n  </div>\n",
        ),
    ];
    for (what, note, op, expected) in rows {
        for eol in ["\n", "\r\n"] {
            let mut doc = BlockDocument::new(&note.replace('\n', eol));
            assert!(op(&mut doc).changed(), "{what}");
            assert_eq!(doc.to_string(), expected.replace('\n', eol), "{what}");
            assert_reads_back(&doc, what);
        }
    }
    // (With text before the code: one block, until the note is read again.)
    let mut doc = BlockDocument::new("1. Krok\n  ```\n  a\n    ż\n  ```\n");
    assert!(doc.convert_to_paragraph(0).changed());
    assert_eq!(doc.to_string(), "Krok\n```\na\n  ż\n```\n");
}

#[test]
fn set_body_keeps_line_endings_and_others() {
    let mut doc = BlockDocument::new("Wstęp  \r\n\r\n- a\r\n- b\r\n\r\n```\r\nkod\r\n```");
    doc.set_body(1, "x\r\ny");
    assert_eq!(
        doc.to_string(),
        "Wstęp  \r\n\r\n- x\r\n  y\r\n- b\r\n\r\n```\r\nkod\r\n```"
    );
}

#[test]
fn set_body_changes_kind() {
    let mut doc = BlockDocument::new("Akapit\n\nKoniec\n");
    doc.set_body(0, "# Nagłówek");
    assert_eq!(doc.at(0).kind, BlockKind::Heading);
    assert_eq!(doc.at(0).heading_level, 1);
    doc.set_body(0, "- punkt");
    assert_eq!(entries(&doc), strs(&["li:0:- |punkt", "p:0:|Koniec"]));
    assert_eq!(doc.to_string(), "- punkt\n\nKoniec\n");
    // A list item typed into a paragraph that was glued to the next one gets a blank line.
    let mut glued = BlockDocument::new("# T\nAkapit\n");
    glued.set_body(0, "- x");
    assert_eq!(glued.to_string(), "- x\n\nAkapit\n");
}

#[test]
fn set_body_on_empty_item() {
    let mut doc = BlockDocument::new("-\n- b\n");
    doc.set_body(0, "tekst");
    assert_eq!(doc.to_string(), "- tekst\n- b\n");
}

// --- typing: set_body of the same block again ----------------------------------------------------

#[test]
fn typing_changes_the_block_only() {
    let mut doc = BlockDocument::new("- pierwszy\n\t- drugi\n\t- trzeci\n- czwarty\n\nAkapit\n");
    assert!(!doc.is_typing_in(1)); // nothing typed yet
    let r = doc.set_body(1, "drugi ż");
    assert_eq!(describe(&r.changes), "changed 1+1");
    assert!(doc.is_typing_in(1));
    assert!(!doc.is_typing_in(2));
    // The same block again: the row and the text change, the lines below move with a line break.
    let r = doc.set_body(1, "drugi żó");
    assert_eq!(describe(&r.changes), "changed 1+1");
    assert_eq!(r.focus, None);
    assert_eq!(r.cursor, None);
    assert!(doc.is_typing_in(1));
    assert_eq!(
        doc.to_string(),
        "- pierwszy\n\t- drugi żó\n\t- trzeci\n- czwarty\n\nAkapit\n"
    );
    let r = doc.set_body(1, "drugi żó\nłąka");
    assert_eq!(describe(&r.changes), "changed 1+1");
    assert_eq!(
        doc.to_string(),
        "- pierwszy\n\t- drugi żó\n\t  łąka\n\t- trzeci\n- czwarty\n\nAkapit\n"
    );
    assert_eq!(doc.at(2).line, 3);
    assert_eq!(doc.at(4).line, 6);
    assert_eq!(doc.index_at_line(3), Some(2));
    assert!(doc.is_typing_in(1));
    // Nothing changed: nothing reported, and typing goes on.
    assert!(!doc.set_body(1, "drugi żó\nłąka").changed());
    assert!(doc.is_typing_in(1));
    // A text that makes the block something else goes the long way (a heading in a list ends it).
    doc.set_body(1, "# nagłówek");
    assert_eq!(doc.at(1).kind, BlockKind::ListItem); // "- # nagłówek" stays an item
    doc.set_body(4, "Akapit.");
    assert!(doc.is_typing_in(4));
    assert!(!doc.is_typing_in(1));
    doc.set_body(4, "- punkt"); // the paragraph becomes a list item
    assert_eq!(doc.at(4).kind, BlockKind::ListItem);
    assert_eq!(
        BlockDocument::new(&doc.to_string()).to_string(),
        doc.to_string()
    );
    // Any other operation ends the typing.
    doc.set_body(0, "pierwszy!");
    assert!(doc.is_typing_in(0));
    doc.toggle_task(3, today(), 0);
    assert!(!doc.is_typing_in(0));
    doc.set_body(0, "pierwszy!!");
    assert!(doc.is_typing_in(0));
    // Switched off: always the long way.
    doc.set_typing_shortcut(false);
    assert!(!doc.is_typing_in(0));
    doc.set_body(0, "pierwszy!!!");
    assert!(!doc.is_typing_in(0));
}

#[test]
fn typing_waits_for_what_the_document_still_needs() {
    // A loose ordered list is renumbered by the first edit; typing starts after it.
    let mut loose = BlockDocument::new("1. a\n5. b\n9. c\n");
    loose.set_body(0, "ax");
    assert_eq!(loose.to_string(), "1. ax\n2. b\n3. c\n");
    assert!(loose.is_typing_in(0));
    // A formula left open by a block: every edit looks at the whole document (the line that
    // closes it may be typed into any block after it).
    let mut open = BlockDocument::new("- $$\n- b\n- c\n");
    open.set_body(1, "bx");
    assert!(!open.is_typing_in(1));
    open.set_body(1, "bxy");
    assert!(!open.is_typing_in(1));
    open.set_body(1, "bxy\n$$"); // its last line would close it: a blank line keeps the blocks apart
    assert_eq!(open.to_string(), "- $$\n\n- bxy\n  $$\n- c\n");
    assert_eq!(reread_entries(&open), entries(&open));
    // A rule on the first line that a `---` typed below would make frontmatter of.
    let mut rule = BlockDocument::new("---\n\nAkapit\n");
    assert_eq!(rule.at(0).kind, BlockKind::Rule);
    rule.set_body(1, "Akapit.");
    assert!(rule.is_typing_in(1));
    rule.set_body(1, "---");
    assert!(find_frontmatter(&rule.to_string()).is_none());
    assert_eq!(
        BlockDocument::new(&rule.to_string()).at(0).kind,
        BlockKind::Rule
    );
    // A paragraph after a list item: indented, it would continue the item, so it never is.
    let mut glued = BlockDocument::new("- a\n\nb\n");
    glued.set_body(1, "bc");
    assert!(glued.is_typing_in(1));
    glued.set_body(1, "  bcd");
    assert_eq!(glued.to_string(), "- a\n\nbcd\n");
}

#[test]
fn typed_texts_match_the_long_way() {
    // What the rest of the document reads of the block being typed in, one case each: the texts
    // are typed in turn into the one block.
    let rows: &[(&str, &str, usize, &[&str])] = &[
        (
            "plain typing",
            "- a\n- b\n- c\n",
            1,
            &["bx", "bxy", "bx", "", "z"],
        ),
        (
            "line breaks move the lines below",
            "- a\n\t- b\n- c\n\nAkapit\n",
            1,
            &["bx", "bx\ny", "bx\ny\n\nz", "bx"],
        ),
        (
            "the kind changes: heading, list, quote, code, table",
            "Akapit\n\nKoniec\n",
            0,
            &[
                "Akapit.",
                "# Akapit.",
                "Akapit.",
                "- Akapit.",
                "Akapit.",
                "> Akapit.",
                "```",
                "1. Akapit.",
                "Akapit.\n===",
                "| a |\n|---|",
                "Akapit.",
            ],
        ),
        (
            "a list item stops being one",
            "- a\n- b\n- c\n",
            1,
            &["bx", "# b", "bx", "```\nkod", "bx"],
        ),
        (
            "a paragraph glued to the block after it",
            "# T\nAkapit\nDalej\n",
            0,
            &["Tytuł", "Tytuł!", "- x", "- xy"],
        ),
        (
            "an indented paragraph after a list item",
            "- a\n\nb\n",
            1,
            &["bc", "  bcd", "\tbcd", "bcd", "    bcd"],
        ),
        (
            "the block opens a formula that a later line closes",
            "- a\n- b\n  $$\n- c\n",
            0,
            &["ax", "ax\n$$", "ax\n$$ ", "ax\n$$\nb", "ax"],
        ),
        (
            "the block opens a formula above a block with a whole one",
            "- a\n- b\n  $$\n  x\n  $$\n- c\n",
            0,
            &["ax", "ax\n$$", "ax\n$$\ny", "ax\n$$\ny\n$$", "ax"],
        ),
        (
            "an ordered list that the first edit brings to the top level",
            "- a\n\n    5. x\n6. y\n8. z\n",
            0,
            &["ax", "axy", "axyz", "a"],
        ),
        (
            "a formula left open above: the closing line typed below",
            "- $$\n- b\n- c\n",
            1,
            &["bx", "bxy", "bxy\n$$", "bxy"],
        ),
        (
            "a formula left open above, a blank line typed in between",
            "- $$\n- b\n- c\n  $$\n- d\n",
            1,
            &["bx", "bx\n\ny", "bx", "bxy"],
        ),
        (
            "a rule on the first line: a closing line typed below",
            "---\n\nAkapit\n",
            1,
            &["Akapit.", "..", "...", "....", "...", "---", "Akapit"],
        ),
        (
            "a rule on the first line: another rule below becomes a closing line",
            "---\n\n***\n\nKoniec\n",
            1,
            &["****", "---", "***", "---"],
        ),
        (
            "the first line becomes a rule",
            "Akapit\n\n---\n\nKoniec\n",
            0,
            &["Akapit.", "---", "Akapit"],
        ),
        // The first block becoming a page property (or no longer one) changes what the block
        // after it is: `key:: value` lines are properties only below properties.
        (
            "a page property typed at the top",
            "tytul\n\nklucz:: wartość\n\n- a\n",
            0,
            &["tytul:", "tytul:: x", "tytul:: xy", "tytul"],
        ),
        (
            "frontmatter typed at the top",
            "Akapit\n\nklucz:: wartość\n\n- a\n",
            0,
            &[
                "Akapit.",
                "---\ntitle: x\n---",
                "---\ntitle: xy\n---",
                "Akapit",
            ],
        ),
        (
            "a page property that stops being one",
            "status:: szkic\n\nklucz:: wartość\n\n- a\n",
            0,
            &["status:: szkic.", "status: szkic", "status:: szkic"],
        ),
        (
            "page properties edited",
            "klucz:: wartość\nstatus:: szkic\n\n- a\n",
            0,
            &[
                "klucz:: wartość\nstatus:: gotowe",
                "klucz:: wartość\nstatus:: gotowe!",
                "klucz: wartość",
                "klucz:: wartość",
            ],
        ),
        (
            "a loose ordered list",
            "1. a\n5. b\n9. c\n",
            1,
            &["bx", "bxy", "2. bxy", "bxy"],
        ),
        (
            "an ordered list: a nested one typed",
            "1. a\n2. b\n   1. c\n   2. d\n3. e\n",
            2,
            &["cx", "cxy", "", "c"],
        ),
        (
            "no final newline: the last block",
            "- a\n- b",
            1,
            &["bx", "bxy", "", "b\n", "b"],
        ),
        (
            "no final newline: a paragraph cleared and typed again",
            "a\n\nb",
            1,
            &["bx", "", "x", "x\n", "x\ny"],
        ),
        (
            "CRLF",
            "- a\r\n- b\r\n\r\nc\r\n",
            1,
            &["bx", "bx\r\ny", "bx\ny\nz", "bx"],
        ),
        (
            "a callout typed in",
            "> [!note] Uwaga\n> tekst\n\n- a\n",
            0,
            &[
                "[!note] Uwaga\ntekst.",
                "[!note] Uwaga\ntekst.\n\ndalej",
                "Uwaga",
                "[!todo] Uwaga",
            ],
        ),
        (
            "a task typed and ticked in the text",
            "- [ ] a\n- b\n",
            0,
            &["[ ] ax", "[x] ax", "[x] ax ✅ 2026-10-14", "ax"],
        ),
        (
            "a block id typed",
            "- a\n- b\n",
            0,
            &["ax", "ax ^id1", "ax ^id12", "ax"],
        ),
    ];
    for &(name, content, block, bodies) in rows {
        let mut fast = BlockDocument::new(content);
        let mut slow = fast.clone();
        slow.set_typing_shortcut(false);
        assert!(block < fast.count(), "{name}");
        for body in bodies {
            let a = fast.set_body(block, body);
            let b = slow.set_body(block, body);
            let what = format!("{name}: body '{body}'");
            assert_eq!(
                a.changes,
                b.changes,
                "{what}: {} | {}",
                describe(&a.changes),
                describe(&b.changes)
            );
            assert!(a.focus == b.focus && a.cursor == b.cursor, "{what}");
            let d = difference(&fast, &slow, true, true);
            assert!(d.is_empty(), "{what}: {d}");
            // ...and it is the document its text gives when read again.
            assert_eq!(
                BlockDocument::new(&fast.to_string()).to_string(),
                fast.to_string(),
                "{what}"
            );
            if block >= fast.count() {
                break; // (no case removes blocks; stay in range all the same)
            }
        }
    }
}

/// The byte offset of the `n`th character boundary (inserting there keeps the text valid).
fn char_offset(s: &str, n: usize) -> usize {
    s.char_indices().nth(n).map_or(s.len(), |(i, _)| i)
}

#[test]
fn typing_matches_the_long_way() {
    // Two copies of a document, one with the typing shortcut and one without, get the same edits
    // — mostly text typed into one block, with everything that changes what a block is — and must
    // stay the same document, with the same row changes, after every one of them.
    // (typingMatchesTheLongWay with its rows, and typingMatchesTheLongWay_tookTheShortWay at the
    // end.)
    let mut rows: Vec<(String, String, u32)> = Vec::new();
    let mut seed = 7u32;
    let mut all = fixtures();
    all.extend(delta_fixtures());
    let mut k = 0;
    for f in &all {
        if f.trim().is_empty() {
            continue;
        }
        rows.push((format!("document {k}"), f.clone(), seed));
        rows.push((format!("document {k} crlf"), crlf_of(f), seed + 1));
        if f.ends_with('\n') {
            rows.push((
                format!("document {k} no final newline"),
                chopped(f).to_string(),
                seed + 2,
            ));
        }
        seed += 3;
        k += 1;
    }
    const TYPED: &[&str] = &[
        "x", " ", "ż", "\n", "$$", "$$\n", "- ", "1. ", "2) ", "# ", "> ", "---", "```", "| a |",
        "k:: v", "[ ] ", "TODO ", "  ", "\t", " ^id1", "%%", "<div>", "\n\n", "===", "12. ", "* ",
        "\r\n", "[[a]]", "😀", "\n- ", "\n  ", "...\n", "+ ", "    ",
    ];
    // (Not "block id": each copy would draw an id of its own.)
    let ops: Vec<(&str, Operation)> = delta_operations()
        .into_iter()
        .filter(|op| op.0 != "block id")
        .collect();
    let mut typed_total = 0;
    let mut short_ways_total = 0;
    for (row, content, seed) in rows {
        let mut state = seed;
        let mut rnd = |n: usize| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345) % 2_147_483_648;
            if n == 0 { 0 } else { (state >> 8) as usize % n }
        };
        let mut fast = BlockDocument::new(&content);
        let mut slow = fast.clone();
        slow.set_typing_shortcut(false);
        let mut at: Option<usize> = None;
        for step in 0..120 {
            let n = fast.count();
            assert_eq!(slow.count(), n, "{row}");
            let what;
            let (a, b);
            if n > 0 && rnd(100) < 80 {
                if at.is_none_or(|a| a >= n) || rnd(100) < 12 {
                    at = Some(rnd(n));
                }
                let i = at.unwrap();
                let mut body = fast.at(i).body.clone();
                let piece = TYPED[rnd(TYPED.len())];
                match rnd(8) {
                    0 => body.insert_str(0, piece),
                    1 => {
                        let chars = body.chars().count();
                        let p = char_offset(&body, rnd(chars + 1));
                        body.insert_str(p, piece);
                    }
                    2 => {
                        body.pop();
                    }
                    3 => {
                        if !body.is_empty() {
                            body.remove(0);
                        }
                    }
                    4 => body = piece.to_string(),
                    5 => body.clear(),
                    _ => body.push_str(piece),
                }
                what = format!("{row}: step {step}: body of block {i} = '{body}'");
                typed_total += 1;
                if fast.is_typing_in(i) {
                    short_ways_total += 1;
                }
                assert!(!slow.is_typing_in(i), "{what}");
                a = fast.set_body(i, &body);
                b = slow.set_body(i, &body);
            } else {
                let i = if n > 0 { Some(rnd(n)) } else { None };
                let (name, op) = ops[rnd(ops.len())];
                what = format!("{row}: step {step}: {name} of block {i:?}");
                a = op(&mut fast, i);
                b = op(&mut slow, i);
                // New blocks have other uids in each copy: the reference takes the first one's.
                assert_eq!(slow.count(), fast.count(), "{what}");
                let adopt: Vec<(usize, u64)> = (0..fast.count())
                    .filter(|&k| slow.at(k).uid != fast.at(k).uid)
                    .map(|k| (k, fast.at(k).uid))
                    .collect();
                slow.adopt_uids(&adopt);
            }
            assert_eq!(
                a.changes,
                b.changes,
                "{what}: {} | {}",
                describe(&a.changes),
                describe(&b.changes)
            );
            assert!(a.focus == b.focus && a.cursor == b.cursor, "{what}");
            let d = difference(&fast, &slow, false, true);
            assert!(d.is_empty(), "{what}: {d}");
            assert_eq!(fast.blank_blocks(), slow.blank_blocks(), "{what}");
        }
        // ...and what the entries do not show (the parse each block keeps) is the same too.
        let d = difference(&fast, &slow, true, true);
        assert!(d.is_empty(), "{row}: {d}");
    }
    // The comparison above had something to compare: a fair share of the typing met the shortcut
    // (a document with a formula left open never does).
    assert!(
        typed_total > 1000 && short_ways_total * 3 >= typed_total,
        "{short_ways_total} of {typed_total} edits met the typing shortcut"
    );
}

// --- split ---------------------------------------------------------------------------------------

#[test]
fn split_continues_tasks() {
    let mut doc = BlockDocument::new("- [ ] Kup mleko\n- inne\n");
    let r = doc.split(0, 13, false);
    assert_eq!(doc.to_string(), "- [ ] Kup mleko\n- [ ] \n- inne\n");
    assert_eq!(describe(&r.changes), "inserted 1+1");
    assert_eq!(r.focus, Some(1));
    assert_eq!(r.cursor, Some(4));
    let mut logseq = BlockDocument::new("- TODO x\n");
    logseq.split(0, 6, false);
    assert_eq!(logseq.to_string(), "- TODO x\n- TODO \n");
    let mut done = BlockDocument::new("- [x] zrobione ✅ 2026-10-14\n");
    done.split(0, 7, false);
    assert_eq!(done.to_string(), "- [x] zro\n- [ ] bione ✅ 2026-10-14\n");
}

#[test]
fn split_in_the_middle() {
    let mut doc = BlockDocument::new("- abc\n");
    let r = doc.split(0, 1, false);
    assert_eq!(doc.to_string(), "- a\n- bc\n");
    assert_eq!(describe(&r.changes), "inserted 1+1, changed 0+1");
    assert_eq!(r.focus, Some(1));
    assert_eq!(r.cursor, Some(0));
}

#[test]
fn split_numbered_lists() {
    let mut doc = BlockDocument::new("1. a\n2. b\n");
    let r = doc.split(0, 1, false);
    assert_eq!(doc.to_string(), "1. a\n2. \n3. b\n");
    assert_eq!(describe(&r.changes), "inserted 1+1, changed 2+1");
    let mut lazy = BlockDocument::new("1. a\n1. b\n");
    lazy.split(0, 1, false);
    assert_eq!(lazy.to_string(), "1. a\n1. \n1. b\n");
    let mut paren = BlockDocument::new("  9) dziewięć\n");
    // (The C++'s cursor 9 is past the body's 8 UTF-16 units: its end, 10 bytes.)
    paren.split(0, utf8_offset("dziewięć", 9), false);
    assert_eq!(paren.to_string(), "  9) dziewięć\n  10) \n");
}

#[test]
fn split_with_children() {
    let mut doc = BlockDocument::new("- a\n\t- b\n");
    doc.split(0, 1, false);
    assert_eq!(doc.to_string(), "- a\n\t- \n\t- b\n");
    assert_eq!(doc.at(1).depth, 1);
    let mut collapsed = BlockDocument::new("- a\n\t- b\n");
    let r = collapsed.split(0, 1, true);
    assert_eq!(collapsed.to_string(), "- a\n\t- b\n- \n");
    assert_eq!(r.focus, Some(2));
}

#[test]
fn split_at_start_inserts_above() {
    let mut doc = BlockDocument::new("- [x] zrobione\n");
    let r = doc.split(0, 0, false);
    assert_eq!(doc.to_string(), "- [ ] \n- [x] zrobione\n");
    assert_eq!(describe(&r.changes), "inserted 0+1");
    assert_eq!(r.focus, Some(1));
    assert_eq!(r.cursor, Some(4));
    let mut numbered = BlockDocument::new("1. a\n2. b\n");
    numbered.split(1, 0, false);
    assert_eq!(numbered.to_string(), "1. a\n2. \n3. b\n");
}

// The editor hides a task's marker, so Enter at the start of its text is a cursor right after the
// marker: an empty task above, the text keeps its status, children and uid.
#[test]
fn split_at_task_text_start() {
    // (name, content, row, cursor, collapsed, expected, focus, caret, same block)
    type Row = (
        &'static str,
        &'static str,
        usize,
        usize,
        bool,
        &'static str,
        usize,
        usize,
        bool,
    );
    let rows: &[Row] = &[
        (
            "done",
            "- [x] zrobione ✅ 2026-10-14\n",
            0,
            4,
            false,
            "- [ ] \n- [x] zrobione ✅ 2026-10-14\n",
            1,
            4,
            true,
        ),
        (
            "inside-marker",
            "- [x] źdźbło\n",
            0,
            2,
            false,
            "- [ ] \n- [x] źdźbło\n",
            1,
            4,
            true,
        ),
        (
            "children",
            "- [ ] Kupić ćwikłę\n\t- dziecko\n",
            0,
            4,
            false,
            "- [ ] \n- [ ] Kupić ćwikłę\n\t- dziecko\n",
            1,
            4,
            true,
        ),
        (
            "children-collapsed",
            "- [x] Kupić ćwikłę\n\t- dziecko\n",
            0,
            4,
            true,
            "- [ ] \n- [x] Kupić ćwikłę\n\t- dziecko\n",
            1,
            4,
            true,
        ),
        (
            "nested",
            "- rodzic\n\t- [x] żółw\n",
            1,
            4,
            false,
            "- rodzic\n\t- [ ] \n\t- [x] żółw\n",
            2,
            4,
            true,
        ),
        (
            "logseq-done",
            "- DONE łódź\n",
            0,
            5,
            false,
            "- TODO \n- DONE łódź\n",
            1,
            5,
            true,
        ),
        (
            "logseq-now",
            "- NOW ćma\n",
            0,
            4,
            false,
            "- LATER \n- NOW ćma\n",
            1,
            4,
            true,
        ),
        (
            "logseq-later",
            "- LATER ćma\n",
            0,
            6,
            false,
            "- LATER \n- LATER ćma\n",
            1,
            6,
            true,
        ),
        (
            "logseq-two-spaces",
            "- DONE  łódź\n",
            0,
            5,
            false,
            "- TODO \n- DONE  łódź\n",
            1,
            6,
            true,
        ),
        (
            "doing",
            "- [/] w toku\n",
            0,
            4,
            false,
            "- [ ] \n- [/] w toku\n",
            1,
            4,
            true,
        ),
        (
            "cancelled",
            "- [-] porzucone\n",
            0,
            4,
            false,
            "- [ ] \n- [-] porzucone\n",
            1,
            4,
            true,
        ),
        (
            "numbered",
            "1. [x] ąę\n2. b\n",
            0,
            4,
            false,
            "1. [ ] \n2. [x] ąę\n3. b\n",
            1,
            4,
            true,
        ),
        (
            "crlf",
            "- [x] źdźbło\r\n- b\r\n",
            0,
            4,
            false,
            "- [ ] \r\n- [x] źdźbło\r\n- b\r\n",
            1,
            4,
            true,
        ),
        (
            "block-id",
            "- [ ] zadanie ^abc123\n",
            0,
            4,
            false,
            "- [ ] \n- [ ] zadanie ^abc123\n",
            1,
            4,
            true,
        ),
        (
            "multi-line",
            "- [x] pierwsza\n  druga\n",
            0,
            4,
            false,
            "- [ ] \n- [x] pierwsza\n  druga\n",
            1,
            4,
            true,
        ),
        // In the text: an ordinary split (a done task continues as "[ ] ").
        (
            "after-first-char",
            "- [x] zrobione\n",
            0,
            5,
            false,
            "- [x] z\n- [ ] robione\n",
            1,
            4,
            false,
        ),
        // An empty task keeps its Enter: a new task below.
        (
            "empty-task",
            "- [ ] \n",
            0,
            4,
            false,
            "- [ ] \n- [ ] \n",
            1,
            4,
            false,
        ),
        (
            "empty-done-task",
            "- [x]\n",
            0,
            3,
            false,
            "- [x]\n- [ ] \n",
            1,
            4,
            false,
        ),
        // Not a task: brackets without a space are text.
        (
            "not-a-task",
            "- [x]tekst\n",
            0,
            3,
            false,
            "- [x]\n- tekst\n",
            1,
            0,
            false,
        ),
    ];
    for &(name, content, row, cursor, collapsed, expected, focus, caret, same_block) in rows {
        let mut doc = BlockDocument::new(content);
        let uid = doc.at(row).uid;
        let r = doc.split(row, cursor, collapsed);
        assert_eq!(doc.to_string(), expected, "{name}");
        assert_eq!(r.focus, Some(focus), "{name}");
        assert_eq!(r.cursor, Some(caret), "{name}");
        assert_eq!(doc.at(focus).uid == uid, same_block, "{name}");
        if same_block {
            let first = r.changes.first().expect(name);
            assert_eq!(first.kind, BlockChangeType::Inserted, "{name}");
            assert_eq!(first.first, row, "{name}");
            assert_eq!(first.count, 1, "{name}");
        }
        assert_eq!(reread_entries(&doc), entries(&doc), "{name}");
    }
}

#[test]
fn split_paragraphs_and_headings() {
    let mut doc = BlockDocument::new("Ala ma kota\n\nDalej\n");
    let r = doc.split(0, 4, false);
    assert_eq!(doc.to_string(), "Ala \n\nma kota\n\nDalej\n");
    assert_eq!(r.focus, Some(1));
    assert_eq!(r.cursor, Some(0));
    let mut heading = BlockDocument::new("# Tytuł\n");
    heading.split(0, 4, false);
    assert_eq!(heading.to_string(), "# Ty\ntuł\n");
    assert_eq!(entries(&heading), strs(&["h:0:|# Ty", "p:0:|tuł"]));
    assert!(
        !BlockDocument::new("```\nx\n```")
            .split(0, 2, false)
            .changed()
    );
}

// --- blank blocks across a re-read (undo/redo) ---------------------------------------------------

// Operations that leave empty paragraphs ("split row cursor", "insert after", "clear row",
// "spaces row"): a document read again from its text gets them back from their lines.
#[test]
fn restore_blank_blocks() {
    let rows: &[(&str, &str, &[&str])] = &[
        (
            "first-paragraph",
            "Pierwszy akapit źdźbła\n\nDrugi\n",
            &["split 0 0"],
        ),
        ("heading", "# Tytuł\n- treść\n", &["split 0 0"]),
        (
            "after-frontmatter",
            "---\nbrulion: document\n---\nPierwszy akapit\n",
            &["split 1 0"],
        ),
        (
            "after-page-properties",
            "tags:: dom\n\nŁąka\n",
            &["split 1 0"],
        ),
        ("between-paragraphs", "Ala\n\nOla\n", &["split 1 0"]),
        ("two-in-a-row", "Ala\n\nOla\n", &["split 1 0", "split 2 0"]),
        ("between-list-items", "- a\n\nĄ\n\n- b\n", &["clear 1"]),
        ("before-a-list", "Akapit\n- a\n", &["split 0 0"]),
        ("end", "Ala ma kota\n", &["split 0 11"]),
        ("end-no-final-newline", "Ala ma kota", &["split 0 11"]),
        ("heading-end-no-final-newline", "# Tytuł", &["split 0 7"]),
        ("crlf", "Żółw\r\n\r\nDrugi\r\n", &["split 0 0", "split 2 5"]),
        ("bom", "\u{FEFF}Zażółć\n", &["split 0 0"]),
        (
            "document-append",
            "---\nbrulion: document\n---\nTekst",
            &["insert 1"],
        ),
        ("empty-page", "", &["insert -1"]),
        ("cleared-only-block", "a", &["clear 0"]),
        ("spaces", "Ala\n\nŁ\n\nOla\n", &["spaces 1"]),
        (
            "many",
            "# Tytuł\n\nAla\n\n- a\n\t- b\n\nKoniec",
            &["split 0 0", "split 2 0", "insert 5", "split 7 6"],
        ),
        // Line breaks typed into an empty paragraph (Shift+Enter): one block of several lines.
        (
            "soft-break",
            "Pierwszy akapit źdźbła\n\nDrugi\n",
            &["split 0 0", "lines 0 2"],
        ),
        (
            "three-lines-between",
            "Ala\n\nOla\n",
            &["split 1 0", "lines 1 3"],
        ),
        (
            "multi-line-then-single",
            "Ala\n\nOla\n",
            &["split 1 0", "split 2 0", "lines 1 2"],
        ),
        (
            "single-then-multi-line",
            "Ala\n\nOla\n",
            &["split 1 0", "split 2 0", "lines 2 2"],
        ),
        (
            "multi-line-crlf",
            "Żółw\r\n\r\nDrugi\r\n",
            &["split 0 0", "lines 0 3"],
        ),
        (
            "multi-line-spaces",
            "Ala\n\nŁ\n\nOla\n",
            &["spaces 1", "lines 1 2"],
        ),
        (
            "multi-line-end-no-final-newline",
            "Ala ma kota",
            &["split 0 11", "lines 1 2"],
        ),
        (
            "multi-line-end",
            "Ala ma kota\n",
            &["split 0 11", "lines 1 3"],
        ),
        ("multi-line-empty-page", "", &["insert -1", "lines 0 2"]),
    ];
    let run = |d: &mut BlockDocument, op: &str| -> bool {
        let w: Vec<&str> = op.split(' ').collect();
        let a: i64 = w.get(1).and_then(|x| x.parse().ok()).unwrap_or(0);
        let b: usize = w.get(2).and_then(|x| x.parse().ok()).unwrap_or(0);
        let row = usize::try_from(a).ok();
        match w[0] {
            "split" => {
                let i = row.unwrap();
                // (The C++'s cursor counts UTF-16 units.)
                let cursor = utf8_offset(&d.at(i).body, b);
                d.split(i, cursor, false).changed()
            }
            "insert" => d.insert_after(row, "", 0, false).changed(),
            "lines" => {
                // "lines row n": a blank body of n lines ("spaces" kept)
                let i = row.unwrap();
                let first = d.at(i).body.split('\n').next().unwrap_or("").to_string();
                d.set_body(i, &format!("{first}{}", "\n".repeat(b - 1)))
                    .changed()
            }
            "spaces" => d.set_body(row.unwrap(), "   ").changed(),
            _ => d.set_body(row.unwrap(), "").changed(),
        }
    };
    for &(name, content, ops) in rows {
        let mut doc = BlockDocument::new(content);
        for op in ops {
            assert!(run(&mut doc, op), "{name}: {op}");
        }
        let blank = doc.blank_blocks();
        assert!(!blank.is_empty(), "{name}");
        if name == "soft-break" || name.starts_with("multi-line") {
            assert!(blank.iter().any(|b| b.lines > 1), "{name}");
        }

        let mut re = BlockDocument::new(&doc.to_string());
        assert_eq!(re.blank_blocks(), Vec::<BlankBlock>::new(), "{name}");
        assert_eq!(re.restore_blank_blocks(&blank), blank.len(), "{name}");
        assert_eq!(re.to_string(), doc.to_string(), "{name}");
        assert_eq!(entries(&re), entries(&doc), "{name}");
        assert_eq!(lines_of(&re), lines_of(&doc), "{name}");
        assert_eq!(re.blank_blocks(), blank, "{name}");
        // The same edits give the same text (line breaks, separators and the final newline).
        for d in [&mut doc, &mut re] {
            let last = d
                .blank_blocks()
                .last()
                .and_then(|b| d.index_at_line(b.line))
                .expect(name);
            d.set_body(last, "żółć");
            let end = d.count() - 1;
            d.insert_after(Some(end), "", 0, false);
            d.split(0, 0, false);
        }
        assert_eq!(re.to_string(), doc.to_string(), "{name}");
        assert_eq!(entries(&re), entries(&doc), "{name}");
        assert_eq!(re.blank_blocks(), doc.blank_blocks(), "{name}");
    }
}

#[test]
fn restore_blank_blocks_ignores_malformed() {
    let text = "Ala\n\n\n\nOla\n";
    let plain: &[&str] = &["p:0:|Ala", "p:0:|Ola"];
    // (name, content, (line, line count) pairs, made, entries after); a negative line or count of
    // the C++ cannot be a BlankBlock here: it is left out (the C++ skips it).
    type Row = (
        &'static str,
        &'static str,
        &'static [(i64, i64)],
        usize,
        &'static [&'static str],
    );
    let rows: &[Row] = &[
        ("none", text, &[], 0, plain),
        ("negative", text, &[(-1, 1), (-5, 1)], 0, plain),
        ("own-text", text, &[(0, 1), (4, 1)], 0, plain),
        ("past-the-end", text, &[(6, 1), (100, 1)], 0, plain),
        (
            "unsorted-duplicates",
            text,
            &[(3, 1), (1, 1), (3, 1), (2, 1), (1, 1)],
            3,
            &["p:0:|Ala", "p:0:|", "p:0:|", "p:0:|", "p:0:|Ola"],
        ),
        (
            "multi-line-block",
            "- a\n  b\n\n- c\n",
            &[(1, 1), (2, 1)],
            1,
            &["li:0:- |a⏎b", "p:0:|", "li:0:- |c"],
        ),
        (
            "code-block-blank-line",
            "```\nx\n\ny\n```\n",
            &[(2, 1)],
            0,
            &["code:0:|```⏎x⏎⏎y⏎```"],
        ),
        ("zero-lines", text, &[(1, 0), (2, -3)], 0, plain),
        ("span-into-own-text", text, &[(1, 4)], 0, plain),
        ("span-past-the-end", "Ala\n\n", &[(1, 3)], 0, &["p:0:|Ala"]),
        (
            "overlapping-spans",
            text,
            &[(2, 2), (1, 2)],
            1,
            &["p:0:|Ala", "p:0:|⏎", "p:0:|Ola"],
        ),
        (
            "multi-line-and-single",
            text,
            &[(1, 2), (3, 1)],
            2,
            &["p:0:|Ala", "p:0:|⏎", "p:0:|", "p:0:|Ola"],
        ),
        (
            "no-final-newline",
            "Ala\n\nOla",
            &[(3, 1)],
            0,
            &["p:0:|Ala", "p:0:|Ola"],
        ),
    ];
    for &(name, content, blocks, made, expected) in rows {
        let wanted: Vec<BlankBlock> = blocks
            .iter()
            .filter(|&&(line, lines)| line >= 0 && lines >= 0)
            .map(|&(line, lines)| BlankBlock {
                line: line as usize,
                lines: lines as usize,
            })
            .collect();
        let mut doc = BlockDocument::new(content);
        assert_eq!(doc.blank_blocks(), Vec::<BlankBlock>::new(), "{name}");
        assert_eq!(doc.restore_blank_blocks(&wanted), made, "{name}");
        assert_eq!(doc.to_string(), content, "{name}");
        assert_eq!(entries(&doc), strs(expected), "{name}");
    }
}

// --- insert_after --------------------------------------------------------------------------------

#[test]
fn insert_after_siblings_and_children() {
    let src = "- a\n\t- a1\n- b\n";
    let mut doc = BlockDocument::new(src);
    let r = doc.insert_after(Some(0), "nowy", 0, true);
    assert_eq!(doc.to_string(), "- a\n\t- a1\n- nowy\n- b\n");
    assert_eq!(describe(&r.changes), "inserted 2+1");
    assert_eq!(r.focus, Some(2));
    assert_eq!(r.cursor, Some(4));
    let mut child = BlockDocument::new(src);
    child.insert_after(Some(0), "pierwsze dziecko", 1, true);
    assert_eq!(
        child.to_string(),
        "- a\n\t- pierwsze dziecko\n\t- a1\n- b\n"
    );
    let mut up = BlockDocument::new(src);
    up.insert_after(Some(1), "x", 0, true);
    assert_eq!(up.to_string(), "- a\n\t- a1\n- x\n- b\n");
    let mut first = BlockDocument::new(src);
    first.insert_after(None, "start", 0, true);
    assert_eq!(first.to_string(), "- start\n- a\n\t- a1\n- b\n");
    let mut deep = BlockDocument::new(src);
    deep.insert_after(Some(2), "dziecko b", 5, true);
    assert_eq!(deep.to_string(), "- a\n\t- a1\n- b\n\t- dziecko b\n");
}

#[test]
fn insert_after_numbered() {
    let mut doc = BlockDocument::new("1. a\n2. b\n");
    doc.insert_after(Some(0), "x", 0, true);
    assert_eq!(doc.to_string(), "1. a\n2. x\n3. b\n");
    let mut child = BlockDocument::new("1. a\n");
    child.insert_after(Some(0), "x", 1, true);
    assert_eq!(child.to_string(), "1. a\n\t1. x\n");
}

#[test]
fn insert_paragraphs() {
    let mut doc = BlockDocument::new("- a\n\t- a1\n- b\n");
    doc.insert_after(Some(1), "akapit", 0, false);
    assert_eq!(doc.to_string(), "- a\n\t- a1\n\nakapit\n\n- b\n");
    assert_eq!(entries(&doc)[2], "p:0:|akapit");
    let mut end = BlockDocument::new("Tekst");
    end.insert_after(Some(0), "## Sekcja", 0, false);
    assert_eq!(end.to_string(), "Tekst\n\n## Sekcja");
    assert_eq!(end.at(1).kind, BlockKind::Heading);
}

#[test]
fn insert_keeps_missing_final_newline() {
    let mut doc = BlockDocument::new("- a");
    doc.insert_after(Some(0), "b", 0, true);
    assert_eq!(doc.to_string(), "- a\n- b");
}

// --- merge / remove ------------------------------------------------------------------------------

#[test]
fn merge_with_previous() {
    let mut doc = BlockDocument::new("- ab\n- cd\n");
    let r = doc.merge_with_previous(1);
    assert_eq!(doc.to_string(), "- abcd\n");
    assert_eq!(describe(&r.changes), "removed 1+1, changed 0+1");
    assert_eq!(r.focus, Some(0));
    assert_eq!(r.cursor, Some(2));
    let mut empty = BlockDocument::new("- a\n- \n- c\n");
    let e = empty.merge_with_previous(1);
    assert_eq!(empty.to_string(), "- a\n- c\n");
    assert_eq!(describe(&e.changes), "removed 1+1");
    assert_eq!(e.cursor, Some(1));
    let mut paras = BlockDocument::new("Ala\n\nma kota\n");
    paras.merge_with_previous(1);
    assert_eq!(paras.to_string(), "Alama kota\n");
    let mut code = BlockDocument::new("```\nx\n```\n- a\n");
    let none = code.merge_with_previous(1);
    assert!(!none.changed());
    assert_eq!(none.focus, Some(0));
    assert!(!code.merge_with_previous(0).changed());
}

#[test]
fn merge_keeps_children() {
    let mut doc = BlockDocument::new("- a\n- b\n\t- b1\n");
    doc.merge_with_previous(1);
    assert_eq!(doc.to_string(), "- ab\n\t- b1\n");
    assert_eq!(doc.at(1).parent, Some(0));
}

#[test]
fn remove_blocks() {
    let mut doc = BlockDocument::new("- a\n\t- b\n- c\n");
    let r = doc.remove(0, true);
    assert_eq!(doc.to_string(), "- c\n");
    assert_eq!(describe(&r.changes), "removed 0+2");
    assert_eq!(r.focus, Some(0));
    let mut keep = BlockDocument::new("- a\n\t- b\n- c\n");
    keep.remove(0, false);
    assert_eq!(keep.to_string(), "\t- b\n- c\n");
    assert_eq!(keep.at(0).depth, 0);
    let mut paras = BlockDocument::new("Akapit\n- lista\n\nKoniec\n");
    let p = paras.remove(1, true);
    assert_eq!(paras.to_string(), "Akapit\n\nKoniec\n");
    assert_eq!(describe(&p.changes), "removed 1+1, changed 0+1");
    let mut last = BlockDocument::new("- a\n- b");
    last.remove(1, true);
    assert_eq!(last.to_string(), "- a");
    let mut numbered = BlockDocument::new("1. a\n2. b\n3. c\n");
    numbered.remove(0, true);
    assert_eq!(numbered.to_string(), "2. b\n3. c\n");
    numbered.remove(1, true);
    assert_eq!(numbered.to_string(), "2. b\n");
    let mut middle = BlockDocument::new("1. a\n2. b\n3. c\n");
    middle.remove(1, true);
    assert_eq!(middle.to_string(), "1. a\n2. c\n");
}

// --- indent / outdent ----------------------------------------------------------------------------

#[test]
fn indent_with_tabs() {
    let mut doc = BlockDocument::new("- a\n- b\n- c\n");
    let r = doc.indent(1);
    assert_eq!(doc.to_string(), "- a\n\t- b\n- c\n");
    assert_eq!(describe(&r.changes), "changed 0+2");
    assert_eq!(doc.at(1).depth, 1);
    assert_eq!(doc.at(1).parent, Some(0));
    doc.indent(2);
    assert_eq!(doc.to_string(), "- a\n\t- b\n\t- c\n");
    assert!(!doc.indent(0).changed());
    assert!(!doc.indent(1).changed()); // no previous sibling
}

#[test]
fn indent_follows_space_style() {
    let mut doc = BlockDocument::new("- a\n  - x\n- b\n");
    doc.indent(2);
    assert_eq!(doc.to_string(), "- a\n  - x\n  - b\n");
    let mut fresh = BlockDocument::new("- a\n  - x\n- b\n- c\n");
    fresh.indent(3);
    assert_eq!(fresh.to_string(), "- a\n  - x\n- b\n  - c\n");
}

#[test]
fn indent_whole_subtree() {
    let mut doc = BlockDocument::new("- a\n- b\n\t- b1\n\t  ciąg\n");
    doc.indent(1);
    assert_eq!(doc.to_string(), "- a\n\t- b\n\t\t- b1\n\t\t  ciąg\n");
    assert_eq!(doc.at(2).depth, 2);
}

#[test]
fn indent_renumbers() {
    let mut doc = BlockDocument::new("1. a\n2. b\n3. c\n");
    doc.indent(1);
    assert_eq!(doc.to_string(), "1. a\n\t1. b\n2. c\n");
    doc.indent(2);
    assert_eq!(doc.to_string(), "1. a\n\t1. b\n\t2. c\n");
}

#[test]
fn indent_converts_paragraphs() {
    let mut doc = BlockDocument::new("- a\n\nAkapit\n");
    let r = doc.indent(1);
    assert_eq!(doc.to_string(), "- a\n\n\t- Akapit\n");
    assert_eq!(describe(&r.changes), "changed 0+2");
    let mut alone = BlockDocument::new("Akapit\ndruga linia\n");
    alone.indent(0);
    assert_eq!(alone.to_string(), "- Akapit\n  druga linia\n");
    assert!(!BlockDocument::new("---\n").indent(0).changed());
}

#[test]
fn outdent_in_place() {
    let mut doc = BlockDocument::new("- a\n\t- b\n\t- c\n");
    let r = doc.outdent(1);
    assert_eq!(doc.to_string(), "- a\n- b\n\t- c\n");
    assert_eq!(describe(&r.changes), "changed 0+3");
    assert_eq!(doc.at(1).depth, 0);
    assert_eq!(doc.at(2).parent, Some(1));
    assert!(!doc.outdent(1).changed());
}

#[test]
fn outdent_subtree_and_numbering() {
    let mut doc = BlockDocument::new("- p\n  - x\n    - x1\n  - y\n");
    doc.outdent(1);
    assert_eq!(doc.to_string(), "- p\n- x\n  - x1\n  - y\n");
    let mut numbered = BlockDocument::new("1. a\n\t1. x\n\t2. y\n\t3. z\n");
    numbered.outdent(2);
    assert_eq!(numbered.to_string(), "1. a\n\t1. x\n2. y\n\t1. z\n");
}

// --- move ----------------------------------------------------------------------------------------

#[test]
fn move_subtrees() {
    let mut doc = BlockDocument::new("- a\n\t- a1\n- b\n- c\n");
    let r = doc.move_up(2);
    assert_eq!(doc.to_string(), "- b\n- a\n\t- a1\n- c\n");
    assert_eq!(describe(&r.changes), "moved 2+1->0");
    assert_eq!(r.focus, Some(0));
    let r = doc.move_down(0);
    assert_eq!(doc.to_string(), "- a\n\t- a1\n- b\n- c\n");
    assert_eq!(describe(&r.changes), "moved 1+2->0");
    assert_eq!(r.focus, Some(2));
    assert!(!doc.move_up(0).changed());
    assert!(!doc.move_up(1).changed()); // first child
    assert!(!doc.move_down(3).changed());
}

#[test]
fn move_keeps_separators_in_place() {
    let mut doc = BlockDocument::new("Akapit 1\n\nAkapit 2\n");
    doc.move_down(0);
    assert_eq!(doc.to_string(), "Akapit 2\n\nAkapit 1\n");
    let mut no_final = BlockDocument::new("- a\n- b");
    no_final.move_up(1);
    assert_eq!(no_final.to_string(), "- b\n- a");
    let mut crlf = BlockDocument::new("# T\r\n\r\n- x\r\n- y\r\n");
    crlf.move_up(2);
    assert_eq!(crlf.to_string(), "# T\r\n\r\n- y\r\n- x\r\n");
}

#[test]
fn move_normalises_sibling_indentation() {
    let mut doc = BlockDocument::new("- p\n   - x\n  - y\n");
    doc.move_up(2);
    assert_eq!(doc.to_string(), "- p\n   - y\n  - x\n");
    assert_eq!(doc.at(1).parent, Some(0));
    assert_eq!(doc.at(2).parent, Some(0));
}

#[test]
fn move_renumbers() {
    let mut doc = BlockDocument::new("1. pierwszy\n2. drugi\n");
    doc.move_up(1);
    assert_eq!(doc.to_string(), "1. drugi\n2. pierwszy\n");
}

type Edit = fn(&mut BlockDocument) -> EditResult;

/// What it shows, an edit, the note before it and the note after it.
type EditCase<'a> = (&'a str, Edit, &'a str, &'a str);

/// The note of the document reads back as the outline the document shows, every block on the same
/// lines.
fn assert_reads_back(doc: &BlockDocument, what: &str) {
    let outline = |doc: &BlockDocument| -> Vec<(BlockKind, usize, usize, String)> {
        (0..doc.count())
            .map(|i| (i, doc.at(i)))
            .map(|(i, e)| {
                let source = doc.closed_source(i).trim_end().to_string();
                (e.kind, e.depth, e.line, source)
            })
            .collect()
    };
    let read = BlockDocument::new(&doc.to_string());
    assert_eq!(outline(&read), outline(doc), "{what}");
}

/// Every edit writes the note expected of it, with either line ending, and that note reads back as
/// the outline the document shows.
fn assert_edits(cases: &[EditCase<'_>]) {
    for (what, edit, source, expected) in cases {
        for eol in ["\n", "\r\n"] {
            let mut doc = BlockDocument::new(&source.replace('\n', eol));
            assert!(edit(&mut doc).changed(), "{what}");
            assert_eq!(doc.to_string(), expected.replace('\n', eol), "{what}");
            assert_reads_back(&doc, what);
        }
    }
}

/// Every edit that changes a block's place, in notes that mix tabs and spaces: the note reads back
/// as the outline the document shows, and bytes that already did stay as they were.
#[test]
fn blocks_keep_their_parents_when_tabs_and_spaces_are_mixed() {
    assert_edits(&[
        (
            "outdent: a tab below two spaces is worth two columns",
            |d| d.outdent(1),
            "- A\n  - B\n\t- Gęś\n\t  dalej\n",
            "- A\n- B\n  - Gęś\n    dalej\n",
        ),
        (
            "outdent: a second paragraph and code go with their item, a tab of the code stays",
            |d| d.outdent(1),
            "- A\n  - B\n\t- C\n\n\t  drugi akapit źż\n\t  ```\n\t  \tkod\n\t  ```\n",
            "- A\n- B\n  - C\n\n    drugi akapit źż\n    ```\n    \tkod\n    ```\n",
        ),
        (
            "outdent: the sibling that comes under the block is no child of its last child",
            |d| d.outdent(1),
            "1. A\n   - B\n     - C\n   - Żółw\n",
            "1. A\n- B\n   - C\n   - Żółw\n",
        ),
        (
            "outdent: what is under a child that comes to its new sibling's column goes with it",
            |d| d.outdent(1),
            "1. Zakupy\n   - Warzywa\n     - Marchew\n       - Młoda\n   - Owoce\n",
            "1. Zakupy\n- Warzywa\n   - Marchew\n     - Młoda\n   - Owoce\n",
        ),
        (
            "outdent: levels in one style each keep their bytes",
            |d| d.outdent(1),
            "- A\n\t- B\n\t    - C\n\t\t- Ć\n",
            "- A\n- B\n    - C\n\t- Ć\n",
        ),
        (
            "indent: a tab below two spaces stays below them",
            |d| d.indent(2),
            "- A\n  - B\n  - C\n\t- Gęś\n",
            "- A\n  - B\n    - C\n      - Gęś\n",
        ),
        (
            "indent: siblings indented otherwise stay siblings",
            |d| d.indent(1),
            "- A\n- B\n\t- C\n  - Ć\n\t- D\n",
            "- A\n\t- B\n\t\t- C\n\t  - Ć\n\t\t- D\n",
        ),
        (
            "indent: a quote made an item does not take the list after it",
            |d| d.indent(1),
            "- A\n\n> cytat ąę\n\n\t- B\n\t\t- C\n",
            "- A\n\n\t- > cytat ąę\n\n- B\n\t- C\n",
        ),
        (
            "indent: nor does that list, indented less now, take the paragraph after it",
            |d| d.indent(1),
            "- A\n\n> cytat\n\n\t- B\n\n  akapit źż\n",
            "- A\n\n\t- > cytat\n\n- B\n\nakapit źż\n",
        ),
        (
            "to an item: a quote made an item does not take the list after it",
            |d| d.convert_to_list(2),
            "- A\n\t- Ą\n\n> cytat ąę\n\n\t- B\n\t\t- C\n",
            "- A\n\t- Ą\n\n- > cytat ąę\n\n- B\n\t- C\n",
        ),
        (
            "to an item: nor does the first one take a tab from it",
            |d| d.convert_to_list(0),
            "> cytat ąę\n\n\t- B\n",
            "- > cytat ąę\n\n- B\n",
        ),
        (
            "indent: neither does it with Tab",
            |d| d.indent(0),
            "> cytat ąę\n\n\t- B\n",
            "- > cytat ąę\n\n- B\n",
        ),
        (
            "move: below a heading, before a list indented a little deeper",
            |d| d.move_down(0),
            "- Zakupy\n\n# Święta\n\n  - chleb\n",
            "# Święta\n\n  - Zakupy\n\n  - chleb\n",
        ),
        (
            "move: and what is under the moved item goes with it",
            |d| d.move_down(0),
            "1. Zakupy\n   - Chleb\n     - żytni\n\n# Święta\n\n  - barszcz\n",
            "# Święta\n\n  1. Zakupy\n     - Chleb\n       - żytni\n\n  - barszcz\n",
        ),
        (
            "move: a range whose first list is indented more than the next one",
            |d| d.move_range_down(0, 4),
            "   - Zakupy\n\n# Praca\n\n- Projekt\n  - Zadanie\n    - Krok\n- Dom\n",
            "   - Dom\n- Zakupy\n\n# Praca\n\n- Projekt\n  - Zadanie\n    - Krok\n",
        ),
        (
            "indent: a range one after the other, and a tab in the code of an ancestor's lines",
            |d| d.indent_range(1, 3),
            "- Żółw\n\nRyba\n\n  - Ptak\n\t\t  1. Kod\n          ```py\n          if ż:\n          \tkod()\n          ```\n- Kot\n",
            "- Żółw\n\n\t- Ryba\n\n\t- Ptak\n\t\t  1. Kod\n\t\t     ```py\n\t\t     if ż:\n\t\t     \tkod()\n\t\t     ```\n- Kot\n",
        ),
        (
            "move: before a list a tab in, which is code to others, the list comes out",
            |d| d.move_down(0),
            "- Zakupy\n\n# Święta\n\n\t- chleb\n\t\t- żytni\n\t\t  razowy\n    - mąka\n",
            "# Święta\n\n- Zakupy\n\n- chleb\n\t- żytni\n\t  razowy\n- mąka\n",
        ),
        (
            "move: past that list to one below the next heading, which stays as it is",
            |d| {
                for row in 0..3 {
                    assert!(d.move_down(row).changed());
                }
                d.move_down(3)
            },
            "- Zakupy\n\n# Święta\n\n\t- chleb\n\n# Praca\n\n- raport\n",
            "# Święta\n\n- chleb\n\n# Praca\n\n- raport\n\n- Zakupy\n",
        ),
        (
            "move: above a heading, after a list indented less",
            |d| d.move_up(2),
            "- Zakupy\n\n# Święta\n\n\t- chleb\n\t  razowy\n",
            "- Zakupy\n\n- chleb\n  razowy\n\n# Święta\n",
        ),
        (
            "move: a block between the items of a range has no indentation to take",
            |d| d.move_range_up(1, 3),
            "    - Ą\n- B\n# Święta\n\n- C\n",
            "    - B\n# Święta\n\n    - C\n- Ą\n",
        ),
        (
            "to a paragraph: the children come a level out by their columns",
            |d| d.convert_to_paragraph(0),
            "- A\n  - B\n\t- Gęś\n",
            "A\n\n- B\n  - Gęś\n",
        ),
        (
            "to a paragraph: children indented unalike stay beside the item after them",
            |d| d.convert_to_paragraph(0),
            "\t- A\n\t\t\t- B\n\t\t- Ć\n\t- D\n",
            "A\n\n\t- B\n\t- Ć\n\t- D\n",
        ),
        (
            "to a paragraph: a second paragraph shown with its last child stays in the list",
            |d| d.convert_to_paragraph(0),
            "- A\n\t\t- B\n\n  drugi akapit źż\n",
            "A\n\n- B\n\n  drugi akapit źż\n",
        ),
        (
            "to a paragraph: and so does its code, with the code's own indentation",
            |d| d.convert_to_paragraph(0),
            "- A\n\t- B\n\n\t```\n\traz\n\t    dwa\n\t```\n",
            "A\n\n- B\n\n  ```\n  raz\n      dwa\n  ```\n",
        ),
    ]);
}

/// Other Markdown readers see a child from its parent's text on, up to three columns behind it:
/// the first child of an item goes there where the note's own step does not.
#[test]
fn a_first_child_is_one_to_every_markdown_reader() {
    assert_edits(&[
        (
            "indent: under a number that stands behind two spaces",
            |d| d.indent(1),
            "  10. Żółw\n  11. Ryba\n",
            "  10. Żółw\n      1. Ryba\n",
        ),
        (
            "indent: under a bullet behind three, with its wrapped line",
            |d| d.indent(1),
            "   - Żółw\n   - Ryba\n     dalej ąę\n",
            "   - Żółw\n     - Ryba\n       dalej ąę\n",
        ),
        (
            "indent: a tab does not reach the text behind a number of three digits, two do",
            |d| d.indent(1),
            "100. Żółw\n101. Ryba\n",
            "100. Żółw\n\t\t1. Ryba\n",
        ),
        (
            "indent: nor do two spaces that behind one of two digits",
            |d| d.indent(3),
            "- Żółw\n  - Ryba\n\n10. Ptak\n11. Kot\n",
            "- Żółw\n  - Ryba\n\n10. Ptak\n    1. Kot\n",
        ),
        (
            "indent: a heading made an item",
            |d| d.indent(1),
            "  10. Żółw\n\n## Ryba\n",
            "  10. Żółw\n\n      - ## Ryba\n",
        ),
        (
            "a new child",
            |d| d.insert_after(Some(0), "Ryba", 1, true),
            "  10. Żółw\n",
            "  10. Żółw\n      1. Ryba\n",
        ),
        (
            "a new child: a step of eight spaces would make it code",
            |d| d.insert_after(Some(2), "Kot", 1, true),
            "- Żółw\n        - Ryba\n\n- Ptak\n",
            "- Żółw\n        - Ryba\n\n- Ptak\n  - Kot\n",
        ),
        (
            "indent: the note's step stays where it does reach",
            |d| d.indent(3),
            "- Żółw\n    - Ryba\n\n10. Ptak\n11. Kot\n",
            "- Żółw\n    - Ryba\n\n10. Ptak\n    1. Kot\n",
        ),
        (
            "indent: three columns behind the text are not too far",
            |d| d.indent(3),
            "- Żółw\n     - Ryba\n- Ptak\n- Kot\n",
            "- Żółw\n     - Ryba\n- Ptak\n     - Kot\n",
        ),
        (
            "indent: and so does a tab",
            |d| d.indent(2),
            "- Żółw\n\t10. Ptak\n\t11. Kot\n",
            "- Żółw\n\t10. Ptak\n\t\t1. Kot\n",
        ),
        (
            "indent: under one whose text, five columns behind its bullet, is code to others",
            |d| d.indent(1),
            "-      Żółw\n- Ryba\n",
            "-      Żółw\n\t- Ryba\n",
        ),
    ]);
}

/// A number that gets a digit more or less moves the text behind it: the item's other lines go
/// along, and so do its children where they would be none to other Markdown readers.
#[test]
fn lines_and_children_go_with_a_number_of_more_or_fewer_digits() {
    assert_edits(&[
        (
            "ten to nine: a move up",
            |d| d.move_up(1),
            "9. Żółw\n10. Ryba\n    dalej ąę\n\n    drugi akapit\n",
            "9. Ryba\n   dalej ąę\n\n   drugi akapit\n10. Żółw\n",
        ),
        (
            "nine to ten: a move down",
            |d| d.move_down(0),
            "9. Żółw\n   dalej ąę\n10. Ryba\n",
            "9. Ryba\n10. Żółw\n    dalej ąę\n",
        ),
        (
            "ten to one: Tab",
            |d| d.indent(1),
            "9. Żółw\n10. Ryba\n    dalej ąę\n",
            "9. Żółw\n\t1. Ryba\n\t   dalej ąę\n",
        ),
        (
            "ten to nine: code goes by its columns, its own indentation stays",
            |d| d.move_up(1),
            "9. Żółw\n10. Ryba\n    ```py\n    if ż:\n    \tkod()\n    ```\n",
            "9. Ryba\n   ```py\n   if ż:\n   \tkod()\n   ```\n10. Żółw\n",
        ),
        (
            "ten to nine: lines before the text stay",
            |d| d.move_up(1),
            "9. Żółw\n10. Ryba\n  dalej ąę\nleniwa linia\n",
            "9. Ryba\n  dalej ąę\nleniwa linia\n10. Żółw\n",
        ),
        (
            "nine to ten: children at the text go along with all that is under them",
            |d| d.insert_after(Some(0), "Nowy", 0, true),
            "8. Kot\n9. Żółw\n   - Ryba\n     dalej ąę\n     - Ptak\n   - Pies\n",
            "8. Kot\n9. Nowy\n10. Żółw\n    - Ryba\n      dalej ąę\n      - Ptak\n    - Pies\n",
        ),
        (
            "nine to ten: also one behind code left open; a line without indentation stays",
            |d| d.insert_after(Some(0), "Nowy", 0, true),
            "8. Kot\n9. Pies\n   - Żółw\n     ```js\n   - Ryba\n     dalej ąę\nleniwa linia\n",
            "8. Kot\n9. Nowy\n10. Pies\n    - Żółw\n      ```js\n    - Ryba\n      dalej ąę\n\
             leniwa linia\n",
        ),
        (
            "nine to ten: also the one beside them that would still be a child",
            |d| d.insert_after(Some(0), "Nowy", 0, true),
            "8. Kot\n9. Żółw\n    - Ryba\n   - Pies\n     - Ptak\n",
            "8. Kot\n9. Nowy\n10. Żółw\n    - Ryba\n    - Pies\n      - Ptak\n",
        ),
        (
            "ten to nine: and so does the one that is no child of the shorter number",
            |d| d.move_up(1),
            "9. Kot\n10. Żółw\n       - Ryba\n    - Pies\n",
            "9. Żółw\n   - Ryba\n   - Pies\n10. Kot\n",
        ),
        (
            "nine to ten: they go a step of the note further in where that is a child's place",
            |d| d.insert_after(Some(3), "Nowy", 0, true),
            "- Kot\n      - Pies\n\n# Dom\n\n8. Kot\n9. Żółw\n    - Ryba\n   - Pies\n",
            "- Kot\n      - Pies\n\n# Dom\n\n8. Kot\n9. Nowy\n10. Żółw\n      - Ryba\n      - Pies\n",
        ),
        (
            "nine to ten: a child further in is still one and stays",
            |d| d.insert_after(Some(3), "Nowy", 0, true),
            "- Kot\n  - Pies\n\n# Dom\n\n8. Kot\n9. Żółw\n      - Ryba\n",
            "- Kot\n  - Pies\n\n# Dom\n\n8. Kot\n9. Nowy\n10. Żółw\n      - Ryba\n",
        ),
        (
            "nine to ten: behind a text that begins five columns behind the number",
            |d| d.insert_after(Some(0), "Nowy", 0, true),
            "8. Kot\n9.      Żółw\n   - Ryba\n",
            "8. Kot\n9. Nowy\n10.      Żółw\n    - Ryba\n",
        ),
        (
            "nine to ten: and four columns behind it",
            |d| d.insert_after(Some(0), "Nowy", 0, true),
            "8. Kot\n9.    Żółw\n      - Ryba\n",
            "8. Kot\n9. Nowy\n10.    Żółw\n       - Ryba\n",
        ),
        (
            "nine to ten: a tab reaches either text and stays",
            |d| d.insert_after(Some(0), "Nowy", 0, true),
            "8. Kot\n9. Żółw\n\tdalej ąę\n\t- Ryba\n\t\ttak samo\n",
            "8. Kot\n9. Nowy\n10. Żółw\n\tdalej ąę\n\t- Ryba\n\t\ttak samo\n",
        ),
        (
            "nine to ten: and so does one that goes past either",
            |d| d.insert_after(Some(0), "Nowy", 0, true),
            "  8. Kot\n  9. Żółw\n\t\tdalej ąę\n",
            "  8. Kot\n  9. Nowy\n  10. Żółw\n\t\tdalej ąę\n",
        ),
        (
            "ten to nine: a tab that reached the text and goes past it now stays",
            |d| d.move_up(2),
            "- Pies\n\t9. Kot\n\t10. Żółw\n\t\tdalej ąę\n\t\t- Ryba\n",
            "- Pies\n\t9. Żółw\n\t\tdalej ąę\n\t\t- Ryba\n\t10. Kot\n",
        ),
        (
            "ten to nine: children that stay children keep their bytes",
            |d| d.remove(3, true),
            "- Kot\n\t- Pies\n\n8. Kot\n9. Nowy\n10. Żółw\n    dalej ąę\n     - Ryba\n       tak samo\n",
            "- Kot\n\t- Pies\n\n8. Kot\n9. Żółw\n   dalej ąę\n     - Ryba\n       tak samo\n",
        ),
        (
            "nine to ten: a tab behind a child's marker, or the child of that one would be none",
            |d| d.insert_after(Some(0), "Nowy", 0, true),
            "   8. Kot\n   9. Żółw\n      -\tRyba\n        - Pies\n",
            "   8. Kot\n   9. Nowy\n   10. Żółw\n       - Ryba\n         - Pies\n",
        ),
        (
            "ninety-nine to a hundred",
            |d| d.insert_after(Some(0), "Nowy", 0, true),
            "98. Kot\n99. Żółw\n    dalej ąę\n    - Ryba\n",
            "98. Kot\n99. Nowy\n100. Żółw\n     dalej ąę\n     - Ryba\n",
        ),
        (
            "nine to ten: the text behind its children goes along, also where they stay",
            |d| d.insert_after(Some(0), "Nowy", 0, true),
            "8. Kot\n9. Żółw\n    - Ryba\n\n   akapit\n\n   ```py\n   if ż:\n   \tkod()\n   ```\n    - Pies\n",
            "8. Kot\n9. Nowy\n10. Żółw\n    - Ryba\n\n    akapit\n\n    ```py\n    if ż:\n    \tkod()\n    ```\n    - Pies\n",
        ),
        (
            "nine to ten: a child's open code ends before its parent's text as it did",
            |d| d.insert_after(Some(0), "Nowy", 0, true),
            "8. Kot\n9. Żółw\n   - Ryba\n\n     ```\n     kod\n\n   akapit\n",
            "8. Kot\n9. Nowy\n10. Żółw\n    - Ryba\n\n      ```\n      kod\n\n    akapit\n",
        ),
        (
            "nine to ten: code before the text keeps its own indentation",
            |d| d.insert_after(Some(0), "Nowy", 0, true),
            "8. Kot\n9. Żółw\n ```make\n all:\n \tkod ąę\n ```\n",
            "8. Kot\n9. Nowy\n10. Żółw\n  ```make\n  all:\n  \tkod ąę\n  ```\n",
        ),
        (
            "ten to two: code further in than the text, a tab of it among the spaces",
            |d| d.insert_after(None, "Nowy", 0, true),
            "10. Żółw\n    ```\n        kod\n\t  ąę\n    ```\n    - Ryba\n",
            "1. Nowy\n2. Żółw\n   ```\n       kod\n     ąę\n   ```\n    - Ryba\n",
        ),
        (
            "ten to nine: a line of code before the one that opens it keeps its distance",
            |d| d.move_up(1),
            "9. Kot\n10. Żółw\n\n     ```\n  kod ąę\n",
            "9. Żółw\n\n    ```\n kod ąę\n10. Kot\n",
        ),
        (
            "a hundred to three: the text behind a child that goes stays the item's",
            |d| d.insert_after(Some(0), "Nowy", 0, true),
            "1. Kot\n100. Żółw\n        - Ryba\n        ```py\n        if ż:\n        \tkod()\n            dwa\n        ```\n",
            "1. Kot\n2. Nowy\n3. Żółw\n   - Ryba\n   ```py\n   if ż:\n   \tkod()\n       dwa\n   ```\n",
        ),
        (
            "ninety-eight to one: a child at the longer number's text is one below code just typed",
            |d| d.set_body(0, "Żółw\n```\nkod ąę"),
            "98. Żółw\n    - Ryba\n1. Kot\n",
            "1. Żółw\n   ```\n   kod ąę\n   ```\n    - Ryba\n2. Kot\n",
        ),
        (
            "nine to ten, and its new child ten to one: each goes once",
            |d| d.outdent(1),
            "9. Kot\n   9. Żółw\n      dalej ąę\n   10. Ryba\n       tak samo\n10. Ptak\n",
            "9. Kot\n10. Żółw\n    dalej ąę\n    1. Ryba\n       tak samo\n11. Ptak\n",
        ),
        (
            "as many digits: nothing but the number",
            |d| d.move_up(2),
            "1. Żółw\n    dalej ąę\n     - Ryba\n2. Ptak\n    tak samo\n",
            "1. Ptak\n    tak samo\n2. Żółw\n    dalej ąę\n     - Ryba\n",
        ),
    ]);
}

/// A range goes in or out block by block, and the numbers around it change with every one: what
/// goes with a number goes once, by the number it has in the end.
#[test]
fn a_range_moves_nothing_that_is_not_in_it() {
    assert_edits(&[
        (
            "indent: 98 to 101 and back to 99",
            |d| d.indent_range(1, 3),
            "98. Kot\n99. Pies\n    - Ryba\n100. Ptak\n98. Żółw\n    - Mysz\n      dalej ąę\n",
            "98. Kot\n    1. Pies\n        - Ryba\n    2. Ptak\n99. Żółw\n    - Mysz\n      dalej ąę\n",
        ),
        (
            "indent: 2 to 11 and back",
            |d| d.indent_range(1, 9),
            "1. a\n2. b\n3. c\n4. d\n5. e\n6. f\n7. g\n8. h\n9. i\n1. j\n2. Żółw\n   - Ryba\n",
            "1. a\n   1. b\n   2. c\n   3. d\n   4. e\n   5. f\n   6. g\n   7. h\n   8. i\n   9. j\n2. Żółw\n   - Ryba\n",
        ),
        (
            "indent: in the range too, also a line without indentation",
            |d| d.indent_range(1, 3),
            "   100. Kot\n\nPies\n\n   99. Ryba\nleniwa linia\n   100. Ptak\n        dalej ąę\n",
            "   99. Kot\n\n        - Pies\n\n        1. Ryba\n           leniwa linia\n        2. Ptak\n           dalej ąę\n",
        ),
        (
            "indent: a number gets two digits less and its new parent's one more",
            |d| d.indent_range(2, 4),
            "\t 9. Kot\n\t 9. Pies\n9. Ryba\n\nŻółw\n\n    100. Ptak\n\t\t  dalej ąę\n",
            "\t 9. Kot\n\t 10. Pies\n\t     1. Ryba\n\n\t     - Żółw\n\n\t     1. Ptak\n\t         dalej ąę\n",
        ),
        (
            "outdent: 9 to 10 and back",
            |d| d.outdent_range(2, 3),
            "8. Kot\n9. Pies\n   - Ryba\n   - Ptak\n10. Żółw\n    - Mysz\n",
            "8. Kot\n9. Pies\n- Ryba\n- Ptak\n10. Żółw\n    - Mysz\n",
        ),
    ]);
}

/// An item deleted alone leaves its children in its place: they go by their columns, their text
/// and code with them, and what the item's own text said behind the last of them is that one's.
#[test]
fn children_left_in_the_place_of_a_deleted_item_keep_their_text() {
    assert_edits(&[
        (
            "the text behind the children of a child",
            |d| d.remove_lifting_children(0),
            "- Kot\n  - Żółw\n    - Ryba\n\n    akapit ąę\n",
            "- Żółw\n  - Ryba\n\n  akapit ąę\n",
        ),
        (
            "code of the deleted item: the tab in it stays",
            |d| d.remove_lifting_children(0),
            "- Kot\n  - Żółw\n  ```make\n  \tkod ąę\n  ```\n",
            "- Żółw\n  ```make\n  \tkod ąę\n  ```\n",
        ),
        (
            "its paragraph, behind the children of its child",
            |d| d.remove_lifting_children(0),
            "10. Kot\n    - Żółw\n      - Ryba\n\n    akapit ąę\n",
            "- Żółw\n  - Ryba\n\n  akapit ąę\n",
        ),
        (
            "a wrapped line with a tab behind spaces",
            |d| d.remove_lifting_children(0),
            "- Kot\n  - Żółw\n  \tdalej ąę\n",
            "- Żółw\n  dalej ąę\n",
        ),
        (
            "one with a tab that goes past the text of the child before and after",
            |d| d.remove_lifting_children(0),
            "- Kot\n  - Żółw\n\tdalej ąę\n",
            "- Żółw\n  dalej ąę\n",
        ),
        (
            "one without indentation, after code that went on over the item's own text",
            |d| d.remove_lifting_children(0),
            "- Kot\n\t- Żółw\n\t  ```js\n  o kocie\n\t- Ryba\n\t  dalej ąę\nleniwa linia\n",
            "- Żółw\n  ```js\n  o kocie\n- Ryba\n  dalej ąę\nleniwa linia\n",
        ),
        (
            "one with a tab that goes past it and can go as far past it again",
            |d| d.remove_lifting_children(0),
            "  - Kot\n      100. Żółw\n\t\t\tdalej ąę\n",
            "  100. Żółw\n\t\tdalej ąę\n",
        ),
        (
            "a tab behind the marker of its child, or the child of that one would be none",
            |d| d.remove_lifting_children(0),
            "- Kot\n  -\tŻółw\n    dalej ąę\n    - Ryba\n",
            "- Żółw\n  dalej ąę\n  - Ryba\n",
        ),
        (
            "its text behind a child of its child goes before that one's marker",
            |d| d.remove_lifting_children(0),
            "- Kot\n    10. Żółw\n\n     - Ryba\n  dalej ąę\n",
            "10. Żółw\n\n - Ryba\n dalej ąę\n",
        ),
        (
            "code of a child, whose last line stands anywhere",
            |d| d.remove_lifting_children(0),
            "- Kot\n\t- Żółw\n\t  ```\n\t  kod ąę\n\t```\n\t\t- Ryba\n",
            "- Żółw\n  ```\n  kod ąę\n```\n\t- Ryba\n",
        ),
        (
            "with a tab each, the way the note has them",
            |d| d.remove_lifting_children(1),
            "- Kot\n\t- Pies\n\t\t- Żółw\n\n\t\t  akapit ąę\n\t\t\t- Ryba\n- Ptak\n",
            "- Kot\n\t- Żółw\n\n\t  akapit ąę\n\t\t- Ryba\n- Ptak\n",
        ),
        (
            "tabs that go past the text of its child do so in the new place",
            |d| d.remove_lifting_children(0),
            "  - Kot\n      100. Żółw\n\t\t\tdalej ąę\n",
            "  100. Żółw\n\t\tdalej ąę\n",
        ),
    ]);
}

/// Text of an item behind its children stands in the row of the last of them. It stays the item's,
/// and its code stays code, when an edit moves the item, that child, or a row before them.
#[test]
fn the_text_behind_children_stays_their_ancestors() {
    assert_edits(&[
        (
            "a move below two items: the text and the code that is left open go with it",
            |d| d.move_range_down(0, 1),
            "\t- Kot\n\t- Pies\n- Żółw\n\t- Ryba\n  dalej ąę\n\t\t- Ptak\n\n\t  ```\n  kod\n",
            "\t- Żółw\n\t\t- Ryba\n\t  dalej ąę\n\t\t\t- Ptak\n\n\t\t  ```\n\t  kod\n- Kot\n- Pies\n",
        ),
        (
            "Tab on a child: a line that looks like an item stays code",
            |d| d.indent(2),
            "- Żółw\n\n\t\t\t100. Kot\n\t\t\t- Ryba\n\t  ~~~~ py\n\t  if ż:\n\t- kod\n",
            "- Żółw\n\n\t\t\t100. Kot\n\t\t\t\t\t- Ryba\n\t\t\t  ~~~~ py\n\t\t\t  if ż:\n\t\t\t - kod\n",
        ),
        (
            "Tab on the item: code of it behind code of a child keeps its blanks",
            |d| d.indent(1),
            "- Kot\n- Żółw\n\t- Pies\n\t- Ryba\n\t\t- Ptak\n\n\t  ```\n\t  kod ąę\n\t\t- pięć\n ```py\n if ż:\n \tkod()\n     dwa\n ```\n",
            "- Kot\n\t- Żółw\n\t\t- Pies\n\t\t- Ryba\n\t\t\t- Ptak\n\n\t\t  ```\n\t\t  kod ąę\n\t\t\t- pięć\n\t ```py\n\t if ż:\n\t \tkod()\n\t     dwa\n\t ```\n",
        ),
        (
            "Shift+Tab on a child before it: code left open stays the ancestor's",
            |d| d.outdent_range(3, 3),
            "- Żółw\n\t- Kot\n  dalej ąę\n\t\t- Pies\n\t\t- Ryba\n\t\t- Ptak\n\t  ~~~~ py\n\t  if ż:\n\t- kod\n- Mysz\n",
            "- Żółw\n\t- Kot\n  dalej ąę\n\t\t- Pies\n\t- Ryba\n\t\t- Ptak\n\t  ~~~~ py\n\t  if ż:\n\t - kod\n- Mysz\n",
        ),
        (
            "Shift+Tab on a child whose code goes on over it now: the last line stays, too",
            |d| d.outdent(1),
            "- Żółw\n\t- Kot\n\t  ~~~~ py\n\t  if ż:\n\n  ```\n  kod ąę\n\t- Pies\n\n```\n- Ryba\n",
            "- Żółw\n- Kot\n  ~~~~ py\n  if ż:\n\n  ```\n  kod ąę\n    - Pies\n\n  ```\n- Ryba\n",
        ),
        (
            "and a line without indentation, too",
            |d| d.outdent(1),
            "- Żółw\n\t- Kot\n\t  ```py\n\t  if ż:\n  dalej ąę\nleniwa linia\n- Ryba\n",
            "- Żółw\n- Kot\n  ```py\n  if ż:\n  dalej ąę\n  leniwa linia\n- Ryba\n",
        ),
        (
            "a move up between items that are indented otherwise",
            |d| d.move_up(1),
            "\t\t- Kot\n\t - Żółw\n\n\t\t  - Ryba\n\n\t     ```\n      kod ąę\n    \t- osiem\n\n    \t```\n    \traz\n\n    \t    dwa\n    \t```\n",
            "\t\t- Żółw\n\n   \t\t  - Ryba\n\n\t     ```\n         kod ąę\n         - osiem\n\n         ```\n         raz\n\n    \t    dwa\n         ```\n\t - Kot\n",
        ),
        (
            "a hundred to three: a child comes out to the code of an item that stays",
            |d| d.insert_after(Some(1), "Nowy", 1, true),
            "- Żółw\n\t1. Kot\n\t100. Pies\n\n  akapit ąę\n\t\t\t- Ryba\n\t\t ```py\n\t\t if ż:\n\t\t ```\n",
            "- Żółw\n\t1. Kot\n\t2. Nowy\n\t3. Pies\n\n  akapit ąę\n\t\t- Ryba\n\t\t```py\n\t\tif ż:\n\t\t```\n",
        ),
    ]);
}

/// A line of an item goes by its columns: it is shown with the blanks it was shown with, a tab
/// before it or in its code notwithstanding.
#[test]
fn moved_lines_are_shown_as_they_were() {
    assert_edits(&[
        (
            "a move up: code whose first line has a tab, the others spaces",
            |d| d.move_up(1),
            "    - Kot\n   1. Żółw\n\n\t  ```\n        kod ąę\n",
            "    1. Żółw\n\n       ```\n         kod ąę\n   - Kot\n",
        ),
        (
            "Tab on a range of items indented each in its own way",
            |d| d.indent_range(1, 4),
            "   3) Kot\n\n    ```\n  kod ąę\n   - Pies\n 10. Ryba\n 9.\tŻółw\n\n     drugi akapit\n",
            "   3) Kot\n\n    ```\n    ```\n      - kod ąę\n      - Pies\n      1. Ryba\n      2.\tŻółw\n\n             drugi akapit\n",
        ),
        (
            "an indented block that comes behind an item: a tab in its code",
            |d| d.remove(1, true),
            "- Żółw\n\nRyba\n\n  ```make\n\tkod ąę\n  ```\n",
            "- Żółw\n\n```make\n  kod ąę\n```\n",
        ),
    ]);
}

/// Fenced code that a list item never closes runs to the end of the item: blocks an edit puts
/// behind it, where it would take them in, stay blocks. The note gets the line that closes it.
#[test]
fn code_left_open_in_an_item_never_takes_in_later_blocks() {
    assert_edits(&[
        (
            "Tab on the next item",
            |d| d.indent(1),
            "- Żółw\n  ```py\n  if ż:\n- Ryba\n",
            "- Żółw\n  ```py\n  if ż:\n  ```\n\t- Ryba\n",
        ),
        (
            "a new child; the closing line is of the same kind and length",
            |d| d.insert_after(Some(0), "Ryba", 1, true),
            "- Żółw\n  ~~~~\n  kod ąę\n  ```\n",
            "- Żółw\n  ~~~~\n  kod ąę\n  ```\n  ~~~~\n\t- Ryba\n",
        ),
        (
            "in its first line",
            |d| d.insert_after(Some(0), "Ryba", 1, true),
            "10. ```py\n    if ż:\n",
            "10. ```py\n    if ż:\n    ```\n\t1. Ryba\n",
        ),
        (
            "nothing but the line that opens it",
            |d| d.indent(1),
            "- ```py\n- Ryba\n",
            "- ```py\n  ```\n\t- Ryba\n",
        ),
        (
            "below its children",
            |d| d.insert_after(Some(1), "Ptak", 1, true),
            "- Żółw\n    - Ryba\n\n  ```\n  kod ąę\n",
            "- Żółw\n    - Ryba\n\n  ```\n  kod ąę\n  ```\n    - Ptak\n",
        ),
        (
            "below children that stand at its text",
            |d| d.insert_after(Some(1), "Ptak", 1, true),
            "- Żółw\n  - Ryba\n\n  ```\n  kod ąę\n",
            "- Żółw\n  - Ryba\n\n  ```\n  kod ąę\n  ```\n  - Ptak\n",
        ),
        (
            "below them behind a wrapped line of its own, which the row alone reads as the child's",
            |d| d.insert_after(Some(1), "Ptak", 1, true),
            "1. Żółw\n   - Ryba\n   dalej:\n      ```sh\n      kod ąę\n",
            "1. Żółw\n   - Ryba\n   dalej:\n      ```sh\n      kod ąę\n      ```\n   - Ptak\n",
        ),
        (
            "of an item whose second paragraph has ended the child it seems to be in",
            |d| d.indent(3),
            "- Żółw\n    - Ryba\n\n  akapit\n        - Ptak\n      ```\n      kod ąę\n- Kot\n",
            "- Żółw\n    - Ryba\n\n  akapit\n        - Ptak\n      ```\n      kod ąę\n      ```\n    - Kot\n",
        ),
        (
            "of its parent behind code of the item between them, which the row alone reads as closed",
            |d| d.indent(3),
            "- Żółw\n  - Ryba\n    - Ptak\n    ```\n    kod\n  ~~~\n  ąę\n  ```\n- Kot\n",
            "- Żółw\n  - Ryba\n    - Ptak\n    ```\n    kod\n  ~~~\n  ąę\n  ```\n  ~~~\n  - Kot\n",
        ),
        (
            "other code moved behind it, whose first line would close it",
            |d| d.move_down(0),
            "```\nkod\n```\n\n- Żółw\n  ```\n  kod ąę\n",
            "- Żółw\n  ```\n  kod ąę\n  ```\n\n```\nkod\n```\n",
        ),
        (
            "other code that comes behind it when the item between them goes",
            |d| d.remove(1, true),
            "- Żółw\n  ```\n  kod ąę\n- Ryba\n\n```\nkod\n```\n",
            "- Żółw\n  ```\n  kod ąę\n  ```\n\n```\nkod\n```\n",
        ),
        (
            "typed, over children",
            |d| d.set_body(0, "Żółw\n```py\nif ż:"),
            "- Żółw\n\t- Ryba\n",
            "- Żółw\n  ```py\n  if ż:\n  ```\n\t- Ryba\n",
        ),
        // Where it ends with its item, or takes nothing in, it is left as it is.
        (
            "a new item beside it",
            |d| d.insert_after(Some(0), "Ryba", 0, true),
            "- Żółw\n  ```\n  kod ąę\n",
            "- Żółw\n  ```\n  kod ąę\n- Ryba\n",
        ),
        (
            "a paragraph behind the list",
            |d| d.move_down(0),
            "Akapit\n\n- Żółw\n  ```\n  kod ąę\n",
            "- Żółw\n  ```\n  kod ąę\n\nAkapit\n",
        ),
        (
            "its parent's next paragraph has ended it",
            |d| d.set_body(3, "Kotek"),
            "- Żółw\n    - Ryba\n        - Ptak\n      ```\n      kod ąę\n\n  akapit\n      - Kot\n",
            "- Żółw\n    - Ryba\n        - Ptak\n      ```\n      kod ąę\n\n  akapit\n      - Kotek\n",
        ),
        (
            "a wrapped line of its parent has ended it, further out than the line that opens it",
            |d| d.insert_after(Some(2), "Kot", 2, true),
            "- Żółw\n  - Ryba\n    - Ptak\n\n   ```\n   kod ąę\n  akapit\n",
            "- Żółw\n  - Ryba\n    - Ptak\n\n   ```\n   kod ąę\n  akapit\n    - Kot\n",
        ),
        (
            "of an item further out than its columns say, behind a comment",
            |d| d.set_body(0, "Żółwik"),
            "- Żółw\n  - Ryba\n    - Ptak\n      - Pies\n%%%%```\n  - Kot\n",
            "- Żółwik\n  - Ryba\n    - Ptak\n      - Pies\n%%%%```\n  - Kot\n",
        ),
        (
            "a paragraph has ended the list before it: the next one stands before every marker",
            |d| d.insert_after(Some(0), "Ryba", 0, true),
            "- Żółw\n\nAkapit\n\n   - ```\n     kod ąę\n  dalej\n",
            "- Żółw\n- Ryba\n\nAkapit\n\n   - ```\n     kod ąę\n  dalej\n",
        ),
        (
            "its parent's code, closed, which the row alone reads as code left open",
            |d| d.set_body(3, "Kotek"),
            "1. Żółw\n   - Ryba\n   dalej:\n      ```sh\n   kod ąę\n      ```\n   - Ptak\n2. Kot\n",
            "1. Żółw\n   - Ryba\n   dalej:\n      ```sh\n   kod ąę\n      ```\n   - Ptak\n2. Kotek\n",
        ),
        (
            "behind a line that is not indented at all, an edit elsewhere",
            |d| d.insert_after(Some(2), "Ptak", 0, true),
            "- Żółw\n  - Ryba\nleniwa linia\n ```\n kod ąę\n- Kot\n",
            "- Żółw\n  - Ryba\nleniwa linia\n ```\n kod ąę\n- Kot\n- Ptak\n",
        ),
        (
            "in a quote",
            |d| d.move_down(0),
            "- Żółw\n- Ryba\n  > ```\n  > kod ąę\n",
            "- Ryba\n  > ```\n  > kod ąę\n- Żółw\n",
        ),
        (
            "at the end of the note",
            |d| d.set_body(1, "```py\nif ż:"),
            "- Żółw\n- Ryba\n",
            "- Żółw\n- ```py\n  if ż:\n",
        ),
        (
            "an edit elsewhere",
            |d| d.move_up(2),
            "- Żółw\n  ```\n  kod ąę\n- Ryba\n- Ptak\n  ~~~\n  kod\n",
            "- Żółw\n  ```\n  kod ąę\n- Ptak\n  ~~~\n  kod\n- Ryba\n",
        ),
    ]);
    // A comment counts as indentation: read again, the paragraph is the item's. Its text, though,
    // and none of its code.
    let mut doc = BlockDocument::new("- ```\n- %%ąę%% Ryba\n");
    assert!(doc.convert_to_paragraph(1).changed());
    assert_eq!(doc.to_string(), "- ```\n  ```\n\n%%ąę%% Ryba\n");
    // Behind a marker the code begins where the marker's text does, and there it ends.
    let mut doc = BlockDocument::new("- Żółw\n\t- Ryba\n- Kot\n");
    assert!(doc.set_body(0, "Żółw\n10. ```js").changed());
    assert_eq!(
        doc.to_string(),
        "- Żółw\n  10. ```js\n      ```\n\t- Ryba\n- Kot\n"
    );
}

/// Rows of a deep list, each with a line that is not indented: a comment in them does not make an
/// edit work out every level again for each row, which took about fifty times as long.
#[test]
fn comments_in_a_deep_list_cost_no_more_than_other_text() {
    let deep = |comment: &str| {
        let row = |level: usize| format!("{}- Żółw {comment}\nąę\n", "  ".repeat(level));
        let note: String = (0..400).map(row).collect();
        BlockDocument::new(&(note + "- Ryba\n- Kot\n"))
    };
    let indented = |doc: &BlockDocument| {
        let (mut doc, last) = (doc.clone(), doc.count() - 1);
        let timer = Instant::now();
        assert!(doc.indent(last).changed());
        timer.elapsed()
    };
    let (with, without) = (deep("%%uwaga%%"), deep("uwaga"));
    let took: Vec<_> = (0..5)
        .map(|_| (indented(&with), indented(&without)))
        .collect();
    let with = took.iter().map(|took| took.0).min().unwrap();
    let without = took.iter().map(|took| took.1).min().unwrap();
    assert!(with < without * 10, "{with:?}, other text {without:?}");
}

/// Typing changes one block, and what is typed decides whether the code left open before it goes
/// on into it. Who draws the rows hears of both blocks, also when it is taken back.
#[test]
fn what_is_typed_can_need_the_line_that_closes_the_code_before_it() {
    // The code is the row's own, or its ancestor's: the row alone reads that as closed.
    let own = "- Żółw\n  ```\n  kod ąę\n";
    let ancestors = "- Kot\n  - Pies\n    - Żółw\n    ~~~\n    kod\n  ```\n  ąę\n  ~~~\n";
    for list in [own, ancestors] {
        let source = format!("{list}\n~~~\nkod\n~~~\n");
        let mut doc = BlockDocument::new(&source);
        let last = doc.count() - 1;
        for (typed, closing, rows) in [
            ("~~~\nkod!\n~~~", "", 1),
            ("```\nkod!\n```", "  ```\n", 2),
            ("~~~\nkod?\n~~~", "", 2),
        ] {
            let (before, was) = (doc.version(), doc.to_string());
            let changed = format!("changed {}+{rows}", last + 1 - rows);
            assert_eq!(describe(&doc.set_body(last, typed).changes), changed);
            let now = format!("{list}{closing}\n{typed}\n");
            assert_eq!(doc.to_string(), now);
            assert_reads_back(&doc, typed);

            let step = doc.diff_from(&before);
            assert_eq!(describe(&doc.revert(&step).unwrap().changes), changed);
            assert_eq!(doc.to_string(), was);
            assert_eq!(describe(&doc.reapply(&step).unwrap().changes), changed);
            assert_eq!(doc.to_string(), now);
        }
    }
}

/// The line that closes the code is the note's and none of the block's: an editor in which the
/// code is still being typed shows what was typed, whatever is done to the block meanwhile. It
/// goes when nothing needs it any more.
#[test]
fn a_line_that_closes_code_is_none_of_the_blocks_text() {
    let typed = "Żółw\n~~~js\nlet ż = 1;\n\n~~~\npo kodzie";
    let mut doc = BlockDocument::new("- Pies\n- Żółw\n\t- Ryba\n- Kot\n");
    for (end, _) in typed.char_indices().skip(5) {
        let text = &typed[..end];
        assert!(doc.set_body(1, text).changed());
        let own: Vec<String> = text
            .split('\n')
            .enumerate()
            .map(|(k, line)| match k {
                0 => format!("- {line}"),
                _ if line.is_empty() => String::new(),
                _ => format!("  {line}"),
            })
            .collect();
        let own = own.join("\n");
        let is_open = text.matches("\n~~~").count() == 1;
        let closed = format!("{own}{}", if is_open { "\n  ~~~" } else { "" });
        assert_eq!(doc.at(1).body, text);
        assert_eq!(doc.block_source(1), own);
        assert_eq!(doc.closed_source(1), closed);
        assert_eq!(
            doc.to_string(),
            format!("- Pies\n{closed}\n\t- Ryba\n- Kot\n")
        );
        assert_reads_back(&doc, text);
    }

    let open = "Żółw\n~~~js\nlet ż = 1;";
    assert!(doc.set_body(1, open).changed());
    let text = "- Pies\n- Żółw\n  ~~~js\n  let ż = 1;\n  ~~~\n\t- Ryba\n- Kot\n";
    assert_eq!(doc.to_string(), text);
    let lines: Vec<Option<usize>> = (0..7).map(|line| doc.index_at_line(line)).collect();
    assert_eq!(lines, [0, 1, 1, 1, 1, 2, 3].map(Some));
    assert_eq!(
        blocks_markdown(&doc, &[1]),
        "- Żółw\n  ~~~js\n  let ż = 1;\n  ~~~\n\t- Ryba"
    );
    // The note read again, after a change elsewhere: the code can still be being typed. A line of
    // the same kind that was typed is the block's, also beside a block that has it from the document.
    for change in ["- Kot", "- Kotek\n- Mysz"] {
        let mut doc = doc.clone();
        let changed = text.replace("- Kot", change);
        doc.reread(&changed);
        assert_eq!(doc.to_string(), changed);
        assert_eq!(doc.at(1).body, open, "{change}");
        assert!(doc.set_body(1, &format!("{open}\n\nlet ó = 2;")).changed());
        let longer = "let ż = 1;\n\n  let ó = 2;\n";
        assert_eq!(doc.to_string(), changed.replace("let ż = 1;\n", longer));
        assert!(doc.set_body(1, &format!("{open}\n~~~")).changed());
        doc.reread(&changed);
        assert_eq!(doc.at(1).body, format!("{open}\n~~~"), "{change}");
    }
    let mut twice = BlockDocument::new("- Żółw\n\t- Ryba\n- Żółw\n\t- Kot\n");
    assert!(twice.set_body(0, open).changed());
    assert!(twice.set_body(2, &format!("{open}\n~~~")).changed());
    let source = twice.to_string();
    assert_eq!(twice.closed_source(0), twice.block_source(2));
    twice.reread(&source);
    assert_eq!(twice.at(2).body, format!("{open}\n~~~"));
    assert_eq!(twice.to_string(), source);
    assert_eq!(BlockDocument::new(text).at(1).body, format!("{open}\n~~~"));

    // So it is beside a block whose code, with the same text, has the note's line.
    let mut twins =
        BlockDocument::new("- Żółw\n  ```\n  kod\n  ```\n\t- Ryba\n- Żółw\n\t- Pies\n- Kot\n");
    assert!(twins.set_body(2, "Żółw\n```\nkod").changed());
    twins.reread(&twins.to_string().replace("- Kot", "- Kotek"));
    assert_eq!(twins.at(0).body, "Żółw\n```\nkod\n```");
    assert_eq!(twins.at(2).body, "Żółw\n```\nkod");

    // An undo step of the text with the line is none of the text without it.
    let mut other = doc.clone();
    let before = other.version();
    assert!(other.set_body(1, &format!("{open} // ó")).changed());
    let step = other.diff_from(&before);
    assert!(other.outdent(2).changed());
    assert!(other.revert(&step).is_none());

    let uid = doc.at(1).uid;
    let shown = entries(&doc);
    let edits: [(&str, Edit, &str); 6] = [
        (
            "Tab",
            |d| d.indent(1),
            "- Pies\n\t- Żółw\n\t  ~~~js\n\t  let ż = 1;\n\t  ~~~\n\t\t- Ryba\n- Kot\n",
        ),
        (
            "a move",
            |d| d.move_up(1),
            "- Żółw\n  ~~~js\n  let ż = 1;\n  ~~~\n\t- Ryba\n- Pies\n- Kot\n",
        ),
        (
            "Enter at its end",
            |d| d.split(1, d.at(1).body.len(), false),
            "- Pies\n- Żółw\n  ~~~js\n  let ż = 1;\n  ~~~\n\t- \n\t- Ryba\n- Kot\n",
        ),
        (
            "typing in its child",
            |d| d.set_body(2, "Rybka"),
            "- Pies\n- Żółw\n  ~~~js\n  let ż = 1;\n  ~~~\n\t- Rybka\n- Kot\n",
        ),
        // Without a child nothing needs it.
        (
            "its child taken out",
            |d| d.outdent(2),
            "- Pies\n- Żółw\n  ~~~js\n  let ż = 1;\n- Ryba\n- Kot\n",
        ),
        (
            "its child deleted",
            |d| d.remove(2, true),
            "- Pies\n- Żółw\n  ~~~js\n  let ż = 1;\n- Kot\n",
        ),
    ];
    for (what, edit, expected) in edits {
        let mut doc = doc.clone();
        let before = doc.version();
        assert!(edit(&mut doc).changed(), "{what}");
        assert_eq!(doc.to_string(), expected, "{what}");
        assert_reads_back(&doc, what);
        let i = doc.index_of_uid(uid).expect(what);
        assert_eq!(doc.at(i).body, open, "{what}");
        let after = entries(&doc);
        let delta = doc.diff_from(&before);
        assert!(doc.revert(&delta).is_some(), "undo of {what}");
        assert_eq!(doc.to_string(), text, "undo of {what}");
        assert_eq!(entries(&doc), shown, "undo of {what}");
        assert!(doc.reapply(&delta).is_some(), "redo of {what}");
        assert_eq!(doc.to_string(), expected, "redo of {what}");
        assert_eq!(entries(&doc), after, "redo of {what}");
    }
}

/// The line that closes the code is part of a step of the undo: of its size, and of the note it is
/// a step of.
#[test]
fn a_line_that_closes_code_is_part_of_a_step() {
    let mut doc = BlockDocument::new("- Żółw\n\t- Ryba\n- Kot\n");
    let before = doc.version();
    assert!(doc.set_body(0, "Żółw\n```js").changed());
    let typed = doc.diff_from(&before);
    assert_eq!(typed.size(), "\n  ```js\n  ```".len());

    let before = doc.version();
    assert!(doc.outdent(1).changed());
    assert_eq!(doc.to_string(), "- Żółw\n  ```js\n- Ryba\n- Kot\n");
    let outdent = doc.diff_from(&before);
    assert!(
        doc.revert(&typed).is_none(),
        "it is of a note with the line"
    );
    assert!(doc.revert(&outdent).is_some());

    let source = "- Żółw\n  ```js\n  ```\n\t- Ryba\n";
    assert_eq!(doc.to_string(), format!("{source}- Kot\n"));
    let before = doc.version();
    assert!(doc.remove(0, true).changed());
    assert_eq!(doc.diff_from(&before).size(), source.len());
}

/// Another program changes the note while code is open in it, and nothing needs the line that
/// closed the code any more: it is text of the block then, shown, and no edit of another block
/// takes it out of the file.
#[test]
fn a_line_that_closes_code_is_text_once_nothing_needs_it() {
    let open = "Żółw\n```js\nlet ż = 1;";
    let code = "- Żółw\n  ```js\n  let ż = 1;\n  ```\n";
    let cases = [
        // (what is found around it, and whether the line is the document's still)
        ("", "\t- Pies\n- Kot\n", true),
        ("- Mysz\n", "  - Ryba\n", true),
        ("", "- Ryba\n- Kot\n", false),
        ("- Mysz\n", "\n## Kot\n", false),
        ("", "", false),
    ];
    for eol in ["\n", "\r\n"] {
        for (above, below, documents) in cases {
            let mut doc = BlockDocument::new(&"- Żółw\n\t- Ryba\n- Kot\n".replace('\n', eol));
            assert!(doc.set_body(0, open).changed());
            let written = format!("{code}\t- Ryba\n- Kot\n").replace('\n', eol);
            assert_eq!(doc.to_string(), written);

            let found = format!("{above}{code}{below}").replace('\n', eol);
            doc.reread(&found);
            assert_eq!(doc.to_string(), found);
            let i = usize::from(!above.is_empty());
            let line = if documents { "" } else { "\n```" };
            assert_eq!(doc.at(i).body, format!("{open}{line}"), "{found:?}");
            for k in (0..doc.count()).filter(|&k| k != i) {
                let mut doc = doc.clone();
                let was = doc.at(k).body.clone();
                let typed = format!("{was} źdźbło");
                assert!(doc.set_body(k, &typed).changed());
                assert_eq!(doc.to_string(), found.replace(&was, &typed));
            }
        }
    }
}

/// Whether a `%%` begins a comment is a question to the note, not to the item it stands in: code
/// that an item leaves open goes on, for comments, behind the item. A fence that the item alone
/// has in a comment can open its code there, and the next one close it.
#[test]
fn a_fence_behind_a_comment_is_read_as_the_note_has_it() {
    for (item, eol) in [
        (
            "- Notatka\n  %% ```\n  ukryte ąż\n  %% ```\n  jawne\n",
            "\n",
        ),
        (
            "- Notatka\n  %% ```\n  ukryte ąż\n  %% ```\n  jawne\n",
            "\r\n",
        ),
        (
            "- Notatka\n  %% ukryte\n  ```\n  ąż %%\n  ```\n  jawne\n",
            "\n",
        ),
        (
            "- Notatka\n  %% ukryte\n  ```\n  ąż %%\n  ```\n  jawne\n",
            "\r\n",
        ),
    ] {
        let note = format!("- Skrypt\n  ```sh\n  ls\n{item}\t- dziecko\n\t- drugie\n- Koniec\n");
        for (row, text) in [(0, "ls"), (1, "jawne"), (2, "dziecko"), (4, "Koniec")] {
            let mut expected = note.replace('\n', eol);
            let mut doc = BlockDocument::new(&expected);
            assert_eq!(doc.count(), 5);
            // (Twice: the second letter takes the short way where there is one.)
            for _ in 0..2 {
                let typed = |to: &str| to.replacen(text, &format!("{text}!"), 1);
                let body = typed(&doc.at(row).body);
                assert!(doc.set_body(row, &body).changed());
                expected = typed(&expected);
                assert_eq!(doc.to_string(), expected);
            }
        }

        // With no code open above it the item has its comment, and its code would take in a child.
        let mut doc = BlockDocument::new(&format!("{item}- Koniec\n").replace('\n', eol));
        assert!(doc.indent(1).changed());
        let expected = format!("{item}  ```\n\t- Koniec\n").replace('\n', eol);
        assert_eq!(doc.to_string(), expected);
        assert_reads_back(&doc, item);
    }
}

/// Which fences of a note count, and where an item ends, can depend on its comments: a line that
/// closes code is written where the code would go on with them, and nowhere else.
#[test]
fn comments_decide_where_code_left_open_ends() {
    let edits: [EditCase<'_>; 9] = [
        (
            "behind a comment between two blocks the code goes on",
            |d| d.remove_lifting_children(0),
            "- Kot\n  - ~~~\n  ```\n%% ąę %%\n  ```\n",
            "- ~~~\n  ```\n  ~~~\n%% ąę %%\n  ```\n",
        ),
        (
            "the fence is in a comment now",
            |d| {
                d.set_body(1, "Żółw\n```");
                d.set_body(0, "Kot %");
                assert_eq!(
                    d.to_string(),
                    "- Kot %\n- Żółw\n  ```\n  ```\n  - %% ąę %%\n"
                );
                d.set_body(0, "Kot %%")
            },
            "- Kot\n- Żółw\n  - %% ąę %%\n",
            "- Kot %%\n- Żółw\n  ```\n  - %% ąę %%\n",
        ),
        (
            "the comment that hides the fence ends in the item's next row",
            |d| d.set_body(0, "Kot\n%% ąę %% %%"),
            "- Kot\n\t- ```\n  - %% ąę %%\n",
            "- Kot\n  %% ąę %% %%\n\t- ```\n  - %% ąę %%\n",
        ),
        (
            "a letter typed behind the end of a comment that begins two blocks after the code",
            |d| {
                d.set_body(2, "Żółw %%");
                assert_eq!(d.to_string(), "- ```\n%% ąę\n\n- Żółw %%\n");
                d.set_body(2, "Żółw %% ą")
            },
            "- ```\n%% ąę\n\n- Żółw\n",
            "- ```\n  ```\n%% ąę\n\n- Żółw %% ą\n",
        ),
        (
            "the code goes on over a row that is in a comment",
            |d| d.set_body(0, "Kot\n```\n```"),
            "- Kot\n  ```\n- ~~~\n\n%% ąę %%\n\n%% ąę\n\t- ąę %%\n  - Żółw\n",
            "- Kot\n  ```\n  ```\n- ~~~\n  ~~~\n\n%% ąę %%\n\n%% ąę\n\t- ąę %%\n  - Żółw\n",
        ),
        (
            "typed, the end of the comment hides the rows between the code and the next one",
            |d| {
                d.set_body(3, "ą %");
                assert_eq!(d.to_string(), "- ~~~\n%% ąę\n- Kot\n- ą %\n  - Żółw\n");
                d.set_body(3, "ą %%")
            },
            "- ~~~\n%% ąę\n- Kot\n- ą\n  - Żółw\n",
            "- ~~~\n  ~~~\n%% ąę\n- Kot\n- ą %%\n  - Żółw\n",
        ),
        (
            "the text that ended the code behind hidden rows is deleted",
            |d| {
                d.set_body(2, "ą %%");
                d.set_body(3, "Ż");
                assert_eq!(d.to_string(), "- ~~~\n%% ąę\n\n- ą %%\n\nŻ\n\n  - Kot\n");
                d.set_body(3, "")
            },
            "- ~~~\n%% ąę\n- ą\n\nŻółw\n\n  - Kot\n",
            "- ~~~\n  ~~~\n%% ąę\n\n- ą %%\n\n\n\n  - Kot\n",
        ),
        (
            "an item ends before a line whose tabs are in a comment",
            |d| d.move_range_up(2, 2),
            "- Kot\n\t\t- Żółw\n  - Żółw\n%% ąę\n%% ąę %% ```\n\t- ~~~\n\t```\n- Żółw\n",
            "- Kot\n\t\t- Żółw\n\t\t  %% ąę\n\t\t  %% ąę %% ```\n\t\t  - ~~~\n\t\t  ```\n\t\t  ```\n  - Żółw\n- Żółw\n",
        ),
        (
            "`%%` in code is no comment: the item above has not ended, and its code ends here",
            |d| d.set_body(5, "Żółw %%"),
            "- Kot\n  ```\n- %% ```\n  - Żółw\n  - %% ąę %% ```\n%% ąę\n\t- ~~~\n\t```\n- Żółw\n",
            "- Kot\n  ```\n- %% ```\n  - Żółw\n  - %% ąę %% ```\n%% ąę\n\t- ~~~\n\t```\n- Żółw %%\n",
        ),
    ];
    for (what, edit, source, expected) in edits {
        let mut doc = BlockDocument::new(source);
        assert!(edit(&mut doc).changed(), "{what}");
        assert_eq!(doc.to_string(), expected, "{what}");
    }
}

/// A comment that begins in an earlier row can hide the marker of an item. In the note its lines are
/// the earlier item's then, and a line that closes code there would open some, up to the note's end.
#[test]
fn an_item_whose_marker_a_comment_hides_gets_no_line_that_closes_code() {
    for (note, row, typed, last) in [
        (
            "- Ala\n- ma\n  %%\n  ```sh\n  stary kod\n%%\n- Kot `x`\n- Pies\n- Koń\n",
            0,
            ["Ala %", "Ala %%"],
            "Koń",
        ),
        (
            "- Ala\n- ma\n  %% stare\n  ```\n  kod\n\n%%\n\n- Kot 5%\n\t- mały\n- Pies\n",
            0,
            ["Ala %", "Ala %%"],
            "Pies",
        ),
        (
            "- Ala\n- ma %% x\n  ```\n  kod\n- 100%\n",
            0,
            ["Ala %", "Ala %%"],
            "100%",
        ),
        // (The row after the hidden one stands in the same earlier item.)
        (
            "- Ala\n- ma %% x\n- Kot\n  ```\n  kod\n- 100%\n",
            0,
            ["Ala %", "Ala %%"],
            "100%",
        ),
        // (Here "10." is behind the end of the comment and cannot end that text: it is no marker.)
        (
            "- Kot\n- `%%` ąę\n10. %% ąę %% ```\n\t- Żółw\n- Ryba\n",
            0,
            ["Kot %", "Kot %%"],
            "Ryba",
        ),
    ] {
        for shortcut in [true, false] {
            let mut doc = BlockDocument::new(note);
            doc.set_typing_shortcut(shortcut);
            for body in typed {
                doc.set_body(row, body);
            }
            let first = note.lines().next().unwrap();
            let is_now = note.replacen(first, &format!("{first} %%"), 1);
            assert_eq!(doc.to_string(), is_now, "{note:?}, {shortcut}");
            let read = BlockDocument::new(&is_now);
            assert_eq!(read.at(read.count() - 1).body, last, "{note:?}");
        }
    }
    // Enter in a comment over two lines.
    let note = "- Ala\n  %%uwaga\n  dalej%%\n  ```sh\n  echo ż\n- Ryba, 100%% pewne\n- Kot\n\t- mały\n\
        - Pies, 50%% szans\n- Koń\n";
    let mut doc = BlockDocument::new(note);
    doc.split(0, "Ala\n%%uwaga".len(), false);
    assert_eq!(doc.to_string(), note.replace("  dalej", "- dalej"));
}

/// The code of an item can be an earlier one's where a comment hides the marker between them. The
/// line that closes it is the same whether the comment is typed letter by letter or put there.
#[test]
fn typing_a_comment_over_items_closes_the_code_that_its_text_closes() {
    let table = "- Żółw\n%%\n    - | a | b |\n      10. ~~~~\n      ```\n\t- $$ y\n      - | a | b |\n  - ---\n";
    for (note, row, typed, is_now) in [
        (
            "- Ala\n   + %%b\n     - c\n     ```\n\n   - d\n     ```\n",
            0,
            vec!["Al", "Al %%x"],
            "- Al %%x\n   + %%b\n     - c\n     ```\n     ```\n\n   - d\n     ```\n",
        ),
        (
            "- Ala\n   + %%b\n     - c\n     ```\n\n   - d\n     ```\n",
            0,
            vec!["Al", "Al %%x", "Al %%x%%"],
            "- Al %%x%%\n   + %%b\n     - c\n     ```\n\n   - d\n     ```\n",
        ),
        (
            "- Kot\n  - %%\n    - Ryba\n    ~~~\n  - Pies\n",
            0,
            vec!["Kot %", "Kot %%"],
            "- Kot %%\n  - %%\n    - Ryba\n    ~~~\n    ~~~\n  - Pies\n",
        ),
        // A `%%` that is taken back leaves no line behind.
        (
            "- ~~~\n%% ąę\n- Kot\n- ą\n  - Żółw\n",
            3,
            vec!["ą %", "ą %%", "ą %", "ą"],
            "- ~~~\n%% ąę\n- Kot\n- ą\n  - Żółw\n",
        ),
        // A paragraph without text ends no list.
        (
            "- Kot\n\nxy\n\n\t- kod\n\tRyba\n\t\t```js\n  - Pies\n",
            1,
            vec!["x", ""],
            "- Kot\n\n\n\n\t- kod\n\tRyba\n\t\t```js\n\t\t```\n  - Pies\n",
        ),
        (
            table,
            1,
            vec!["`| a | b |", "`%| a | b |", "`%%| a | b |"],
            "",
        ),
    ] {
        let texts = [true, false].map(|shortcut| {
            let mut doc = BlockDocument::new(note);
            doc.set_typing_shortcut(shortcut);
            for body in &typed {
                doc.set_body(row, body);
            }
            doc.to_string()
        });
        assert_eq!(texts[0], texts[1], "{note:?}");
        if !is_now.is_empty() {
            assert_eq!(texts[0], is_now, "{note:?}");
        }
    }
}

/// Outside lists code left open goes on to the end of the note, as Markdown has it: there the
/// blocks typed after its first line are its next lines, so the note gets no line of ours.
#[test]
fn code_left_open_outside_lists_goes_on() {
    let edits: [(&str, Edit, &str, &str); 4] = [
        (
            "its first line typed",
            |d| d.set_body(0, "```py"),
            "Żółw\n\n- Ryba\n",
            "```py\n\n- Ryba\n",
        ),
        (
            "a new block",
            |d| d.insert_after(Some(0), "if ż:", 0, false),
            "```py\n",
            "```py\nif ż:\n",
        ),
        (
            "a block moved behind it",
            |d| d.move_down(0),
            "Żółw\n\n```py\nif ż:\n",
            "```py\nif ż:\n\nŻółw\n",
        ),
        (
            "an item made a paragraph: the line that closed its code goes",
            |d| {
                d.set_body(0, "```py");
                assert_eq!(d.to_string(), "- ```py\n  ```\n\t- Ryba\n");
                d.convert_to_paragraph(0)
            },
            "- Żółw\n\t- Ryba\n",
            "```py\n- Ryba\n",
        ),
    ];
    for (what, edit, source, expected) in edits {
        let mut doc = BlockDocument::new(source);
        assert!(edit(&mut doc).changed(), "{what}");
        assert_eq!(doc.to_string(), expected, "{what}");
    }
}

/// A text belongs to the innermost item it stands behind, a line without indentation to the one
/// it goes on from: an edit that leaves that item where it is, or takes all of it along, hands no
/// property or link in the text to another item.
#[test]
fn a_text_stays_with_its_item() {
    let edits: [(&str, Edit, &str, &str, &str); 6] = [
        (
            "Tab: a line without indentation would go to the parent",
            |d| d.indent(1),
            "- Żółw\n- Ryba\nkolor:: złoty\n",
            "- Żółw\n\t- Ryba\n\t  kolor:: złoty\n",
            "Ryba",
        ),
        (
            "nine to ten: a line without indentation stays the child's",
            |d| d.insert_after(Some(0), "Nowy", 0, true),
            "8. Kot\n9. Żółw\n   - Ryba\nkolor:: złoty\n",
            "8. Kot\n9. Nowy\n10. Żółw\n    - Ryba\nkolor:: złoty\n",
            "Ryba",
        ),
        (
            "nine to ten: one behind a child stays the item's",
            |d| d.insert_after(Some(0), "Nowy", 0, true),
            "8. Kot\n9. Żółw\n   - Ryba\n   kolor:: złoty\n",
            "8. Kot\n9. Nowy\n10. Żółw\n    - Ryba\n    kolor:: złoty\n",
            "Żółw",
        ),
        (
            "ten to nine: also where the child stays",
            |d| d.move_up(1),
            "9. Kot\n10. Żółw\n     - Ryba\n     kolor:: złoty\n",
            "9. Żółw\n     - Ryba\n    kolor:: złoty\n10. Kot\n",
            "Żółw",
        ),
        (
            "its parent deleted",
            |d| d.remove_lifting_children(0),
            "- Kot\n  - Żółw\n    - Ryba\n\n    kolor:: złoty\n",
            "- Żółw\n  - Ryba\n\n  kolor:: złoty\n",
            "Żółw",
        ),
        (
            "a range: the item behind it",
            |d| d.indent_range(1, 1),
            "9. Kot\n10. Pies\n11. Żółw\n    - Ryba\n    kolor:: złoty\n",
            "9. Kot\n    1. Pies\n10. Żółw\n    - Ryba\n    kolor:: złoty\n",
            "Żółw",
        ),
    ];
    for (what, edit, before, after, owner) in edits {
        assert_edits(&[(what, edit, before, after)]);
        for text in [before, after] {
            let note = parse_note("a.md", text, &VaultConfig::default(), &TimeZone::UTC);
            let owners: Vec<&str> = note
                .blocks
                .iter()
                .filter(|b| !b.properties.is_empty())
                .map(|b| b.text.lines().next().unwrap_or_default())
                .collect();
            assert_eq!(owners, [owner], "{what}: {text}");
        }
    }
}

#[test]
fn move_mixed_top_level_blocks() {
    let mut doc = BlockDocument::new("# Tytuł\n\n- a\n- b\n\nAkapit\n");
    doc.move_up(3);
    assert_eq!(doc.to_string(), "# Tytuł\n\n- a\n\nAkapit\n\n- b\n");
    assert_eq!(
        entries(&doc),
        strs(&["h:0:|# Tytuł", "li:0:- |a", "p:0:|Akapit", "li:0:- |b"])
    );
}

// --- ranges (a block selection) ------------------------------------------------------------------

#[test]
fn range_tops() {
    let doc = BlockDocument::new("---\na: 1\n---\n- a\n\t- b\n\t\t- c\n\t- d\n- e\n");
    assert_eq!(doc.range_tops(1, 5), vec![1, 5]);
    assert_eq!(doc.range_tops(3, 5), vec![3, 4, 5]);
    assert_eq!(doc.range_tops(0, 1), vec![1]);
    assert_eq!(doc.range_tops(2, 1), Vec::<usize>::new());
    assert_eq!(doc.range_tops(usize::MAX, 3), Vec::<usize>::new()); // (-1, 3)
    assert_eq!(doc.range_tops(4, 99), Vec::<usize>::new());
}

#[test]
fn remove_ranges() {
    let mut doc = BlockDocument::new("- a\n\t- a1\n- b\n- c\n");
    let before = uids(&doc);
    let r = doc.remove_range(1, 2);
    assert_eq!(doc.to_string(), "- a\n- c\n");
    assert_eq!(describe(&r.changes), "removed 1+2, changed 0+1");
    assert_replays(&before, &uids(&doc), &r.changes, "");
    assert_eq!(r.focus, Some(0));
    // A parent goes with its whole subtree, also when only it is in the range.
    let mut tree = BlockDocument::new("- a\n\t- a1\n\t- a2\n- b\n");
    tree.remove_range(0, 0);
    assert_eq!(tree.to_string(), "- b\n");
    let mut numbered = BlockDocument::new("1. a\n2. b\n3. c\n4. d\n");
    numbered.remove_range(1, 2);
    assert_eq!(numbered.to_string(), "1. a\n2. d\n");
    let mut nested = BlockDocument::new("1. a\n\t1. x\n\t2. y\n\t3. z\n2. b\n");
    nested.remove_range(2, 4);
    assert_eq!(nested.to_string(), "1. a\n\t1. x\n");
    let mut paras = BlockDocument::new("Akapit 1\n\nAkapit 2\n\nAkapit 3\n");
    paras.remove_range(1, 1);
    assert_eq!(paras.to_string(), "Akapit 1\n\nAkapit 3\n");
    let mut all = BlockDocument::new("Akapit 1\n\n- a\n");
    let r = all.remove_range(0, 1);
    assert_eq!(all.to_string(), "");
    assert_eq!(r.focus, None);
    let mut no_final = BlockDocument::new("- a\n- b\n- c");
    no_final.remove_range(1, 2);
    assert_eq!(no_final.to_string(), "- a");
    let mut crlf = BlockDocument::new("Zażółć\r\n\r\n- gęślą\r\n- jaźń\r\n");
    crlf.remove_range(1, 1);
    assert_eq!(crlf.to_string(), "Zażółć\r\n\r\n- jaźń\r\n");
    // A paragraph that would join the list before it gets its blank line.
    let mut join = BlockDocument::new("- a\n- b\n\nAkapit\n");
    join.remove_range(1, 1);
    assert_eq!(join.to_string(), "- a\n\nAkapit\n");
    assert!(!join.remove_range(1, 0).changed());
    assert!(!join.remove_range(0, 5).changed());
}

#[test]
fn indent_ranges() {
    let mut doc = BlockDocument::new("- a\n- b\n- c\n- d\n");
    let before = uids(&doc);
    let r = doc.indent_range(1, 2);
    assert_eq!(doc.to_string(), "- a\n\t- b\n\t- c\n- d\n");
    assert_replays(&before, &uids(&doc), &r.changes, "");
    assert_eq!(r.focus, Some(1));
    // All or nothing: the first item of a list has no previous sibling.
    let mut first = BlockDocument::new("- a\n- b\n- c\n");
    assert!(!first.indent_range(0, 1).changed());
    assert_eq!(first.to_string(), "- a\n- b\n- c\n");
    let mut nested_first = BlockDocument::new("- a\n\t- b\n\t- c\n- d\n");
    assert!(!nested_first.indent_range(1, 3).changed());
    assert_eq!(nested_first.to_string(), "- a\n\t- b\n\t- c\n- d\n");
    // Each top item one level deeper, also in a range rising through levels.
    let mut rising = BlockDocument::new("- a\n\t- b\n\t- c\n- d\n- e\n");
    assert!(rising.indent_range(2, 3).changed());
    assert_eq!(rising.to_string(), "- a\n\t- b\n\t\t- c\n\t- d\n- e\n");
    // Children come along; numbering follows.
    let mut subtree = BlockDocument::new("- a\n- b\n  - b1\n- c\n");
    subtree.indent_range(1, 3);
    assert_eq!(subtree.to_string(), "- a\n  - b\n    - b1\n  - c\n");
    let mut numbered = BlockDocument::new("1. a\n2. b\n3. c\n4. d\n");
    numbered.indent_range(1, 2);
    assert_eq!(numbered.to_string(), "1. a\n\t1. b\n\t2. c\n2. d\n");
    // A paragraph after a non-list block cannot go deeper: nothing changes.
    let mut para = BlockDocument::new("# H\n\nAkapit\n");
    assert!(!para.indent_range(1, 1).changed());
    assert_eq!(para.to_string(), "# H\n\nAkapit\n");
    // A paragraph after a list item becomes its child (the outline's Tab).
    let mut outline = BlockDocument::new("- a\n\nAkapit\n");
    assert!(outline.indent_range(1, 1).changed());
    assert_eq!(outline.to_string(), "- a\n\n\t- Akapit\n");
}

#[test]
fn outdent_ranges() {
    let mut doc = BlockDocument::new("- a\n\t- b\n\t- c\n\t- d\n");
    let before = uids(&doc);
    let r = doc.outdent_range(1, 2);
    assert_eq!(doc.to_string(), "- a\n- b\n- c\n\t- d\n");
    assert_replays(&before, &uids(&doc), &r.changes, "");
    assert_eq!(
        entries(&doc),
        strs(&["li:0:- |a", "li:0:- |b", "li:0:- |c", "li:1:→- |d"])
    );
    let mut top = BlockDocument::new("- a\n- b\n");
    assert!(!top.outdent_range(0, 1).changed());
    // Items that cannot move out stay; the others do, in order.
    let mut mixed = BlockDocument::new("- a\n\t- b\n- c\n");
    assert!(mixed.outdent_range(1, 2).changed());
    assert_eq!(mixed.to_string(), "- a\n- b\n- c\n");
    let mut numbered = BlockDocument::new("1. a\n\t1. x\n\t2. y\n");
    numbered.outdent_range(1, 2);
    assert_eq!(numbered.to_string(), "1. a\n2. x\n3. y\n");
}

#[test]
fn move_ranges() {
    let mut doc = BlockDocument::new("- a\n- b\n- c\n- d\n");
    let before = uids(&doc);
    let r = doc.move_range_up(2, 3);
    assert_eq!(doc.to_string(), "- a\n- c\n- d\n- b\n");
    assert_eq!(describe(&r.changes), "moved 2+2->1");
    assert_eq!(r.focus, Some(1));
    assert_replays(&before, &uids(&doc), &r.changes, "");
    let before = uids(&doc);
    let r = doc.move_range_down(1, 2);
    assert_eq!(doc.to_string(), "- a\n- b\n- c\n- d\n");
    assert_replays(&before, &uids(&doc), &r.changes, "");
    assert_eq!(r.focus, Some(2));
    assert!(!doc.move_range_up(0, 1).changed());
    assert!(!doc.move_range_down(2, 3).changed());
    // With subtrees.
    let mut tree = BlockDocument::new("- a\n- b\n\t- b1\n- c\n- d\n");
    tree.move_range_down(1, 3);
    assert_eq!(tree.to_string(), "- a\n- d\n- b\n\t- b1\n- c\n");
    // Not consecutive siblings (rising through levels): nothing.
    let mut rising = BlockDocument::new("- a\n\t- b\n- c\n- d\n");
    assert!(!rising.move_range_up(1, 2).changed());
    assert!(!rising.move_range_down(1, 2).changed());
    // Ordered lists are renumbered, separators stay in place.
    let mut numbered = BlockDocument::new("1. a\n2. b\n3. c\n");
    numbered.move_range_up(1, 2);
    assert_eq!(numbered.to_string(), "1. b\n2. c\n3. a\n");
    let mut paras = BlockDocument::new("Akapit 1\n\nAkapit 2\n\nAkapit 3\n");
    paras.move_range_down(0, 1);
    assert_eq!(paras.to_string(), "Akapit 3\n\nAkapit 1\n\nAkapit 2\n");
    let mut crlf = BlockDocument::new("# T\r\n\r\n- x\r\n- y\r\n- z\r\n");
    crlf.move_range_up(2, 3);
    assert_eq!(crlf.to_string(), "# T\r\n\r\n- y\r\n- z\r\n- x\r\n");
    // The frontmatter never moves and nothing goes above it.
    let mut pinned = BlockDocument::new("---\na: 1\n---\n- x\n- y\n");
    assert!(!pinned.move_range_up(1, 2).changed());
    assert!(!pinned.move_range_up(0, 2).changed());
    assert!(pinned.move_range_down(0, 1).changed());
    assert_eq!(pinned.to_string(), "---\na: 1\n---\n- y\n- x\n");
}

#[test]
fn ranges_keep_untouched_bytes() {
    // Blocks outside the range keep their exact bytes (mixed indentation, trailing spaces).
    let head = "Wstęp  \n\n";
    let tail = "\n\nKoniec z\u{a0}twardą spacją \t\n";
    let mut doc = BlockDocument::new(&format!("{head}- a\n  - b\n- c\n- d{tail}"));
    doc.move_range_down(1, 2);
    assert!(doc.to_string().starts_with(head));
    assert!(doc.to_string().ends_with(tail));
    doc.indent_range(3, 3);
    assert!(doc.to_string().starts_with(head));
    assert!(doc.to_string().ends_with(tail));
    doc.remove_range(1, 1);
    assert!(doc.to_string().starts_with(head));
    assert!(doc.to_string().ends_with(tail));
}

#[test]
fn frontmatter_stays_at_the_top() {
    // Review regression: the YAML frontmatter and Logseq page properties only work at the very
    // top, so nothing may move above them and they never move down.
    let src = "---\na: 1\n---\ntype:: plan\n\n- x\n- y\n";
    let mut up = BlockDocument::new(src);
    assert!(!up.move_up(2).changed());
    assert!(!up.move_up(1).changed());
    assert!(!up.move_down(0).changed());
    assert!(!up.move_down(1).changed());
    assert_eq!(up.to_string(), src);
    let mut first = BlockDocument::new(src);
    let r = first.insert_after(None, "nowy", 0, true);
    assert_eq!(
        first.to_string(),
        "---\na: 1\n---\ntype:: plan\n\n- nowy\n- x\n- y\n"
    );
    assert_eq!(r.focus, Some(2));
    let mut between = BlockDocument::new(src);
    between.insert_after(Some(0), "akapit", 0, false);
    assert_eq!(
        between.to_string(),
        "---\na: 1\n---\ntype:: plan\n\nakapit\n\n- x\n- y\n"
    );
    let mut item = BlockDocument::new(src);
    item.insert_after(Some(0), "punkt", 0, true);
    assert_eq!(
        item.to_string(),
        "---\na: 1\n---\ntype:: plan\n\n- punkt\n- x\n- y\n"
    );
    // Moves below the frontmatter still work.
    let mut below = BlockDocument::new(src);
    assert!(below.move_up(3).changed());
    assert_eq!(
        below.to_string(),
        "---\na: 1\n---\ntype:: plan\n\n- y\n- x\n"
    );
}

#[test]
fn positional_kinds_follow_edits() {
    // Page properties are only page properties at the top: the model follows the text when an
    // edit changes what comes before them.
    let mut doc = BlockDocument::new("---\na: 1\n---\ntype:: plan\n\nTekst\n");
    assert_eq!(doc.at(1).kind, BlockKind::Frontmatter);
    doc.set_body(0, "Wstęp");
    assert_eq!(doc.to_string(), "Wstęp\n\ntype:: plan\n\nTekst\n");
    assert_eq!(entries(&doc), reread_entries(&doc));
    let mut removed = BlockDocument::new("Wstęp\n\nkey:: value\n\n- a\n");
    assert_eq!(removed.at(1).kind, BlockKind::Paragraph);
    let r = removed.remove(0, true);
    assert_eq!(removed.to_string(), "key:: value\n\n- a\n");
    assert_eq!(removed.at(0).kind, BlockKind::Frontmatter);
    assert_eq!(describe(&r.changes), "removed 0+1, changed 0+1");
    assert_eq!(entries(&removed), reread_entries(&removed));
}

#[test]
fn rule_never_opens_frontmatter() {
    // Review regression: a `---` rule that becomes the first line, with another `---` line below
    // it, would turn everything between them into YAML frontmatter on reload.
    let mut moved = BlockDocument::new("Wstęp\n\n---\n\nTytuł\n---\n");
    assert_eq!(moved.at(1).kind, BlockKind::Rule);
    assert!(moved.move_up(1).changed());
    assert_eq!(moved.to_string(), "\n---\n\nWstęp\n\nTytuł\n---\n");
    assert_eq!(entries(&moved), reread_entries(&moved));
    assert_eq!(moved.at(0).line, 1);
    let mut typed = BlockDocument::new("Akapit\n\n- a\n\n***\n");
    typed.set_body(2, "---");
    typed.set_body(0, "---");
    assert_eq!(typed.to_string(), "\n---\n\n- a\n\n---\n");
    assert_eq!(entries(&typed), reread_entries(&typed));
    let mut removed = BlockDocument::new("Wstęp\n\n---\n\nTekst\n\n---\n");
    removed.remove(0, true);
    assert_eq!(removed.to_string(), "\n---\n\nTekst\n\n---\n");
    assert_eq!(entries(&removed), reread_entries(&removed));
    // A real frontmatter stays one.
    let mut fm = BlockDocument::new("---\na: 1\n---\n\nTekst\n");
    fm.set_body(1, "Inny tekst");
    assert_eq!(fm.to_string(), "---\na: 1\n---\n\nInny tekst\n");
}

#[test]
fn indented_blocks_after_lists_stay_top_level() {
    // Review regression: an indented paragraph after a list item (e.g. the text after the cursor
    // when splitting "# H" before the space) would continue that item on reload.
    let mut doc = BlockDocument::new("# H\n");
    doc.split(0, 1, false);
    assert_eq!(doc.to_string(), "#\n H\n");
    doc.convert_to_list(0);
    assert_eq!(doc.to_string(), "- #\n\nH\n");
    assert_eq!(entries(&doc), reread_entries(&doc));
    let mut moved = BlockDocument::new("  Wcięty akapit\n  druga linia\n\n- a\n");
    moved.move_down(0);
    assert_eq!(moved.to_string(), "- a\n\nWcięty akapit\ndruga linia\n");
    assert_eq!(entries(&moved), reread_entries(&moved));
}

#[test]
fn split_drops_empty_edge_lines() {
    // Enter on an empty line of a multi-line block starts the new block there instead of leaving
    // blank lines at the edges of both blocks.
    let mut doc = BlockDocument::new("- a\n\n  b\n");
    assert_eq!(doc.at(0).body, "a\n\nb");
    doc.split(0, 2, false);
    assert_eq!(doc.to_string(), "- a\n- b\n");
    assert_eq!(entries(&doc), reread_entries(&doc));
    let mut para = BlockDocument::new("Setext\n===\n");
    para.split(0, 6, false);
    assert_eq!(para.to_string(), "Setext\n\n===\n");
    assert_eq!(entries(&para), reread_entries(&para));
}

// --- tasks ---------------------------------------------------------------------------------------

#[test]
fn toggle_tasks() {
    let mut doc = BlockDocument::new("- [ ] a\n- b\n");
    let r = doc.toggle_task(0, today(), 0);
    assert_eq!(doc.to_string(), "- [x] a ✅ 2026-10-14\n- b\n");
    assert_eq!(describe(&r.changes), "changed 0+1");
    assert_eq!(doc.at(0).task_status, Some(TaskStatus::Done));
    doc.toggle_task(1, today(), 0);
    assert_eq!(doc.to_string(), "- [x] a ✅ 2026-10-14\n- [ ] b\n");
    doc.set_task_status(1, TaskStatus::Doing, today(), 0);
    assert_eq!(doc.at(1).task_status, Some(TaskStatus::Doing));
    let mut para = BlockDocument::new("Zrób to\n");
    para.set_task_status(0, TaskStatus::Doing, today(), 0);
    assert_eq!(para.to_string(), "- [/] Zrób to\n");
    assert_eq!(para.at(0).kind, BlockKind::ListItem);
    assert!(
        !BlockDocument::new("```\n- [ ] x\n```")
            .toggle_task(0, today(), 0)
            .changed()
    );
}

#[test]
fn recurring_task_inserts_block() {
    let mut doc = BlockDocument::new("- [ ] Podlać 🔁 every day 📅 2026-10-14\n- inne\n");
    let r = doc.toggle_task(0, today(), 0);
    assert_eq!(
        doc.to_string(),
        "- [ ] Podlać 🔁 every day 📅 2026-10-15\n- [x] Podlać 🔁 every day 📅 2026-10-14 ✅ 2026-10-14\n- inne\n"
    );
    assert_eq!(describe(&r.changes), "inserted 0+1, changed 1+1");
    assert_eq!(r.focus, Some(1));
    assert_eq!(doc.at(0).task_status, Some(TaskStatus::Todo));
    assert_eq!(doc.at(1).task_status, Some(TaskStatus::Done));
}

#[test]
fn recurring_task_in_quote_stays_one_block() {
    let mut doc = BlockDocument::new("> - [ ] x 🔁 every day 📅 2026-10-14\n");
    assert_eq!(doc.at(0).kind, BlockKind::Quote);
    doc.toggle_task(0, today(), 0);
    assert_eq!(
        doc.to_string(),
        "> - [ ] x 🔁 every day 📅 2026-10-15\n> - [x] x 🔁 every day 📅 2026-10-14 ✅ 2026-10-14\n"
    );
    assert_eq!(doc.count(), 1);
}

#[test]
fn tasks_inside_callouts() {
    let mut doc = BlockDocument::new("> [!todo] Dziś\n> - [ ] a\n");
    assert!(!doc.toggle_task(0, today(), 0).changed());
    doc.toggle_task(0, today(), 1);
    assert_eq!(doc.to_string(), "> [!todo] Dziś\n> - [x] a ✅ 2026-10-14\n");
}

// --- block ids / conversion ----------------------------------------------------------------------

#[test]
fn ensure_block_ids() {
    let mut doc = BlockDocument::new("- a\n- b ^istn\n");
    assert_eq!(doc.ensure_block_id(1, None).id, "istn");
    let r = doc.ensure_block_id(0, None);
    assert!(
        r.id.len() == 6
            && r.id
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()),
        "{}",
        r.id
    );
    assert_eq!(doc.to_string(), format!("- a ^{}\n- b ^istn\n", r.id));
    assert_eq!(describe(&r.edit.changes), "changed 0+1");
    assert_eq!(doc.at(0).block_id, r.id);
    assert_eq!(doc.ensure_block_id(0, None).id, r.id);
    let mut code = BlockDocument::new("```\nx\n```\nPo\n");
    let c = code.ensure_block_id(0, None);
    assert_eq!(code.to_string(), format!("```\nx\n```\n^{}\nPo\n", c.id));
    let n = parse_note(
        "a.md",
        &code.to_string(),
        &VaultConfig::default(),
        &TimeZone::UTC,
    );
    assert_eq!(n.blocks[n.block_ids[&c.id]].kind, BlockKind::Code);
    assert_eq!(&*n.blocks.last().unwrap().text, "Po");
    assert!(
        BlockDocument::new("---\na: 1\n---\n")
            .ensure_block_id(0, None)
            .id
            .is_empty()
    );
    // Ids used elsewhere in the vault are avoided too.
    let mut other = BlockDocument::new("- x\n");
    let asked = std::cell::Cell::new(0);
    let taken = |_: &str| {
        asked.set(asked.get() + 1);
        asked.get() < 4
    };
    let avoided = other.ensure_block_id(0, Some(&taken));
    assert_eq!(asked.get(), 4);
    assert!(!avoided.id.is_empty());
}

#[test]
fn an_id_on_its_own_line_takes_the_documents_line_ending() {
    // A rule and a line of HTML are one line: nothing in their own text says CRLF.
    let mut rule = BlockDocument::new("Zażółć\r\n\r\n---\r\n\r\ngęślą\r\n");
    let r = rule.ensure_block_id(1, None);
    assert_eq!(r.id.len(), 6);
    assert_eq!(
        rule.to_string(),
        format!("Zażółć\r\n\r\n---\r\n^{}\r\n\r\ngęślą\r\n", r.id)
    );
    assert_eq!(rule.at(1).kind, BlockKind::Rule);
    assert_eq!(rule.at(1).block_id, r.id);
    let mut html = BlockDocument::new("a\r\n\r\n<div>jaźń</div>\r\n\r\nb\r\n");
    let h = html.ensure_block_id(1, None);
    assert_eq!(
        html.to_string(),
        format!("a\r\n\r\n<div>jaźń</div>\r\n\r\n^{}\r\n\r\nb\r\n", h.id)
    );
    // The last block of a note without a final line break: the document's terminator.
    let mut last = BlockDocument::new("a\r\n\r\n---");
    let l = last.ensure_block_id(1, None);
    assert_eq!(last.to_string(), format!("a\r\n\r\n---\r\n^{}", l.id));
    // Old Mac line endings.
    let mut mac = BlockDocument::new("a\r\r---\r\rb\r");
    let m = mac.ensure_block_id(1, None);
    assert_eq!(mac.to_string(), format!("a\r\r---\r^{}\r\rb\r", m.id));
    // A block that has line breaks of its own keeps them (a table in a note that mixes them).
    let mut table = BlockDocument::new("a\r\n\r\n| x |\n|---|\n| 1 |\r\n\r\nb\r\n");
    let t = table.ensure_block_id(1, None);
    assert_eq!(
        table.to_string(),
        format!("a\r\n\r\n| x |\n|---|\n| 1 |\n^{}\r\n\r\nb\r\n", t.id)
    );
}

#[test]
fn a_recurring_task_in_a_one_line_quote_takes_the_documents_line_ending() {
    // The next occurrence stays in the quote: its line break is the document's, not a bare LF.
    let source = "Zażółć\r\n\r\n> - [ ] gęślą 🔁 every day 📅 2026-10-14\r\n\r\nkoniec\r\n";
    let expected = "Zażółć\r\n\r\n> - [ ] gęślą 🔁 every day 📅 2026-10-15\r\n> - [x] gęślą 🔁 every day 📅 2026-10-14 ✅ 2026-10-14\r\n\r\nkoniec\r\n";
    let mut doc = BlockDocument::new(source);
    assert_eq!(doc.at(1).kind, BlockKind::Quote);
    doc.toggle_task(1, today(), 0);
    assert_eq!(doc.to_string(), expected);
    assert_eq!(doc.count(), 3);
    let mut set = BlockDocument::new(source);
    set.set_task_status(1, TaskStatus::Done, today(), 0);
    assert_eq!(set.to_string(), expected);
    // Old Mac line endings, the quote the note's last block without a final line break.
    let mut mac = BlockDocument::new("a\r\r> - [ ] x 🔁 every day 📅 2026-10-14");
    mac.toggle_task(1, today(), 0);
    assert_eq!(
        mac.to_string(),
        "a\r\r> - [ ] x 🔁 every day 📅 2026-10-15\r> - [x] x 🔁 every day 📅 2026-10-14 ✅ 2026-10-14"
    );
}

#[test]
fn convert_to_list() {
    let mut doc = BlockDocument::new("Akapit\ndruga\n");
    let r = doc.convert_to_list(0);
    assert_eq!(doc.to_string(), "- Akapit\n  druga\n");
    assert_eq!(describe(&r.changes), "changed 0+1");
    let mut code = BlockDocument::new("```\nx\n\ny\n```\n");
    code.convert_to_list(0);
    assert_eq!(code.to_string(), "- ```\n  x\n\n  y\n  ```\n");
    assert_eq!(code.at(0).kind, BlockKind::ListItem);
    let mut heading = BlockDocument::new("# T\n\nPo\n");
    heading.convert_to_list(0);
    assert_eq!(heading.to_string(), "- # T\n\nPo\n");
    assert!(!BlockDocument::new("***\n").convert_to_list(0).changed());
    assert!(!BlockDocument::new("- x\n").convert_to_list(0).changed());
}

#[test]
fn convert_to_paragraph() {
    let rows: &[(&str, &str, usize, &str, &[&str])] = &[
        (
            "middle of a list",
            "- jabłka\n- gruszki\n- śliwki\n",
            1,
            "- jabłka\n\ngruszki\n\n- śliwki\n",
            &["li:0:- |jabłka", "p:0:|gruszki", "li:0:- |śliwki"],
        ),
        (
            "first item",
            "- Zażółć\n- gęślą\n",
            0,
            "Zażółć\n\n- gęślą\n",
            &["p:0:|Zażółć", "li:0:- |gęślą"],
        ),
        (
            "last item, no final newline",
            "- a\n- ostatni",
            1,
            "- a\n\nostatni",
            &["li:0:- |a", "p:0:|ostatni"],
        ),
        (
            "task checkbox goes too",
            "- [ ] Kupić mleko 📅 2026-10-16\n",
            0,
            "Kupić mleko 📅 2026-10-16\n",
            &["p:0:|Kupić mleko 📅 2026-10-16"],
        ),
        (
            "logseq task",
            "- TODO zadzwonić\n",
            0,
            "zadzwonić\n",
            &["p:0:|zadzwonić"],
        ),
        (
            "empty item",
            "- a\n- \n",
            1,
            "- a\n\n\n",
            &["li:0:- |a", "p:0:|"],
        ),
        (
            "children move out",
            "- rodzic\n\t- dziecko\n\t\t- wnuk\n- dalej\n",
            0,
            "rodzic\n\n- dziecko\n\t- wnuk\n- dalej\n",
            &[
                "p:0:|rodzic",
                "li:0:- |dziecko",
                "li:1:→- |wnuk",
                "li:0:- |dalej",
            ],
        ),
        (
            "children with spaces",
            "- a\n  - b\n    - c\n",
            0,
            "a\n\n- b\n  - c\n",
            &["p:0:|a", "li:0:- |b", "li:1:  - |c"],
        ),
        (
            "continuation lines, crlf",
            "- pierwsza\r\n  druga\r\n- b\r\n",
            0,
            "pierwsza\r\ndruga\r\n\r\n- b\r\n",
            &["p:0:|pierwsza⏎druga", "li:0:- |b"],
        ),
        (
            "numbered list keeps its numbers",
            "1. a\n2. b\n3. c\n",
            1,
            "1. a\n\nb\n\n3. c\n",
            &["li:0:1. |a", "p:0:|b", "li:0:3. |c"],
        ),
        (
            "numbered children join the list",
            "1. a\n   1. x\n   2. y\n2. b\n",
            0,
            "a\n\n1. x\n2. y\n3. b\n",
            &["p:0:|a", "li:0:1. |x", "li:0:2. |y", "li:0:3. |b"],
        ),
        (
            "heading text",
            "- # Tytuł\n- b\n",
            0,
            "# Tytuł\n- b\n",
            &["h:0:|# Tytuł", "li:0:- |b"],
        ),
        (
            "after frontmatter",
            "---\nbrulion: document\n---\n- punkt\n",
            1,
            "---\nbrulion: document\n---\npunkt\n",
            &["fm:0:|---⏎brulion: document⏎---", "p:0:|punkt"],
        ),
        (
            "after a nested item",
            "- a\n\t- a1\n- b\n",
            2,
            "- a\n\t- a1\n\nb\n",
            &["li:0:- |a", "li:1:→- |a1", "p:0:|b"],
        ),
    ];
    for &(name, content, block, expected, kinds) in rows {
        let mut doc = BlockDocument::new(content);
        let before = uids(&doc);
        let uid = doc.at(block).uid;
        let r = doc.convert_to_paragraph(block);
        assert!(r.changed(), "{name}");
        assert_eq!(doc.to_string(), expected, "{name}");
        assert_eq!(entries(&doc), strs(kinds), "{name}");
        assert_eq!(r.focus, doc.index_of_uid(uid), "{name}");
        assert_eq!(r.cursor, Some(0), "{name}");
        assert_replays(&before, &uids(&doc), &r.changes, name);
        // The text parses back to the same blocks (only empty paragraphs are an in-memory state).
        if !expected.contains("\n\n\n") {
            assert_eq!(reread_entries(&doc), strs(kinds), "{name}");
        }
    }
}

#[test]
fn convert_to_paragraph_leaves_others() {
    // Nested items, paragraphs and other blocks are not list items to leave.
    for (content, block) in [
        ("- a\n\t- b\n", 1),
        ("Akapit\n", 0),
        ("# H\n", 0),
        ("---\na: 1\n---\n", 0),
        ("- a\n", 5),
        ("- a\n", usize::MAX), // (-1)
    ] {
        let mut doc = BlockDocument::new(content);
        assert!(!doc.convert_to_paragraph(block).changed(), "{content}");
        assert_eq!(doc.to_string(), content);
    }
    // Untouched blocks keep their bytes.
    let src = "*   odstępy   \r\n\r\n+ inny\r\n+ trzeci  \r\n\r\nKoniec  ";
    let mut doc = BlockDocument::new(src);
    doc.convert_to_paragraph(1);
    assert_eq!(
        doc.to_string(),
        "*   odstępy   \r\n\r\ninny\r\n\r\n+ trzeci  \r\n\r\nKoniec  "
    );
    // Undo-like round trip: the paragraph made a list again is the original list item.
    let mut again = BlockDocument::new("- jeden\n- dwa\n");
    again.convert_to_paragraph(1);
    again.convert_to_list(1);
    assert_eq!(again.to_string(), "- jeden\n\n- dwa\n");
}

#[test]
fn convert_to_paragraph_never_makes_frontmatter() {
    // "+ ---" is a list item holding a rule (not a rule itself, unlike "- ---"): as the first
    // block it would become a `---` line that, with another one below, reads as YAML frontmatter
    // on reload — everything between them would turn into properties.
    for content in [
        "+ ---\n\nŻółta łódź\n\n---\n",
        "+ ---\r\n- b\r\n\r\n---\r\n",
    ] {
        let mut doc = BlockDocument::new(content);
        assert_eq!(doc.at(0).kind, BlockKind::ListItem);
        assert!(doc.convert_to_paragraph(0).changed());
        let out = doc.to_string();
        assert!(find_frontmatter(&out).is_none(), "{out}");
        let reloaded = BlockDocument::new(&out);
        assert_eq!(reloaded.count(), doc.count());
        for i in 0..reloaded.count() {
            assert_eq!(reloaded.at(i).kind, doc.at(i).kind);
        }
        assert_ne!(reloaded.at(0).kind, BlockKind::Frontmatter);
    }
}

// --- performance ---------------------------------------------------------------------------------

/// A thousand levels, one item each, every indentation another mixture of tabs and spaces: each
/// level is written anew, and that is done once a level.
#[test]
fn a_deep_mixed_list_comes_out_in_time() {
    let mut note = String::from("- Żaby\n  - Ropuchy\n");
    let mut random = 7u64;
    for level in 1..=1000 {
        let mut indent = String::new();
        let mut column = 0;
        while column < 4 * level {
            random = random
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            if (random >> 40) & 1 == 0 {
                indent.push('\t');
                column += 4 - column % 4;
            } else {
                indent.push_str("  ");
                column += 2;
            }
        }
        note += &format!("{indent}- {level}\n");
    }
    let mut doc = BlockDocument::new(&note);
    let t = Instant::now();
    assert!(doc.outdent(1).changed());
    let taken = t.elapsed();
    assert!(taken < budget(1000), "{taken:?}");
    let read = BlockDocument::new(&doc.to_string());
    assert_eq!(read.at(1).depth, 0);
    for row in 2..read.count() {
        assert_eq!(read.at(row).depth, row - 1);
    }
}

#[test]
fn large_document() {
    let mut src = String::new();
    for n in 0..1000 {
        src.push_str(&format!(
            "## Sekcja {n}\n\n- [ ] Zadanie [[Strona]] #tag 📅 2026-10-15 ^id{n}\n\t- podpunkt `kod`\n\t  ciąg\n\n"
        ));
        src.push_str("Akapit z ((abc123)) i [link](Strona%20B.md)\n\n");
    }
    let t = Instant::now();
    let mut doc = BlockDocument::new(&src);
    assert_eq!(doc.to_string(), src);
    assert_eq!(doc.count(), 4000);
    for k in 0..20 {
        doc.set_body(1 + 4 * k, "zmienione");
        doc.split(2 + 4 * k, 3, false);
        doc.indent(5 + 4 * k);
    }
    assert!(t.elapsed() < budget(10_000), "{:?}", t.elapsed());
}

// --- untouched blocks stay byte-identical --------------------------------------------------------

#[test]
fn untouched_blocks_keep_bytes() {
    let src = "---\r\na:   1\r\n---\r\n\r\n#   Tytuł   \r\n\r\n*   odstępy\r\n\t\t*  głęboko\r\n+ inny\r\n\r\n| a |b|\r\n|-|-|\r\n\r\nKoniec  ";
    let mut doc = BlockDocument::new(src);
    assert_eq!(doc.to_string(), src);
    doc.set_body(4, "inny tekst");
    assert_eq!(
        doc.to_string(),
        "---\r\na:   1\r\n---\r\n\r\n#   Tytuł   \r\n\r\n*   odstępy\r\n\t\t*  głęboko\r\n+ inny tekst\r\n\r\n| a |b|\r\n|-|-|\r\n\r\nKoniec  "
    );
    doc.move_up(4);
    assert_eq!(
        doc.to_string(),
        "---\r\na:   1\r\n---\r\n\r\n#   Tytuł   \r\n\r\n+ inny tekst\r\n*   odstępy\r\n\t\t*  głęboko\r\n\r\n| a |b|\r\n|-|-|\r\n\r\nKoniec  "
    );
}

// A fenced code block's lines without its fences: an unclosed one to its end, tildes too, a body
// without fences as it is.
#[test]
fn fenced_code_rows() {
    let rows: &[(&str, &str, &str)] = &[
        (
            "closed",
            "```cpp\nint x;\nreturn x;\n```",
            "int x;\nreturn x;",
        ),
        ("unclosed", "```\nbez końca", "bez końca"),
        ("tildes", "~~~\nżółw\n~~~", "żółw"),
        ("indented fences", "  ```\nx\n  ```", "x"),
        ("no fences", "zwykły tekst", "zwykły tekst"),
        ("empty", "", ""),
    ];
    for &(name, body, code) in rows {
        assert_eq!(fenced_code(body), code, "{name}");
    }
}

// --- Rust only -----------------------------------------------------------------------------------

/// Uids stay unique across many documents made at once (the process-wide counter).
#[test]
fn uids_unique_in_the_process() {
    let docs: Vec<BlockDocument> = (0..50)
        .map(|_| BlockDocument::new("- a\n- b\n\t- c\n"))
        .collect();
    let mut seen = BTreeSet::new();
    for d in &docs {
        for u in uids(d) {
            assert!(seen.insert(u));
        }
    }
}

/// A split's cursor inside a character moves back to its start (known difference: byte offsets).
#[test]
fn split_cursor_inside_a_character() {
    let mut doc = BlockDocument::new("- żółw\n");
    // "ż" is two bytes: 1 is inside it, so the cursor is 0 (an empty block above).
    let r = doc.split(0, 1, false);
    assert_eq!(doc.to_string(), "- \n- żółw\n");
    assert_eq!((r.focus, r.cursor), (Some(1), Some(0)));
}

/// Removing a parent takes every block under it one level up and leaves their order and nesting
/// alone, whatever mix of tabs and spaces the levels are written with: a tab is worth more
/// columns than the two spaces that go, and dropping it whole made a grandchild a sibling.
#[test]
fn removing_a_parent_keeps_the_nesting_below_it_with_mixed_tabs_and_spaces() {
    let mut doc = BlockDocument::new("- Rodzic\n  - Dziecko\n\t- Wnuk ąę\n\t  dalej\n- Drugi\n");
    doc.remove_lifting_children(0);
    assert_eq!(
        doc.to_string(),
        "- Dziecko\n  - Wnuk ąę\n    dalej\n- Drugi\n"
    );

    // A second paragraph stays in its item, code keeps its own tabs, and each child goes by its own
    // indentation.
    for (parent, source, expected) in [
        (
            1,
            "- A\n  - Rodzic\n    - Dziecko\n    \t- Wnuk\n\n    \t  drugi akapit\n",
            "- A\n  - Dziecko\n      - Wnuk\n\n        drugi akapit\n",
        ),
        (
            0,
            "- Rodzic\n  - Kod\n    ```go\n    \tif x {\n    ```\n",
            "- Kod\n  ```go\n  \tif x {\n  ```\n",
        ),
        (
            0,
            "- Rodzic\n\t- Dziecko 1\n  - Dziecko 2\n\t- Wnuk 2\n",
            "- Dziecko 1\n- Dziecko 2\n  - Wnuk 2\n",
        ),
    ] {
        let mut doc = BlockDocument::new(source);
        doc.remove_lifting_children(parent);
        assert_eq!(doc.to_string(), expected, "{source:?}");
    }

    let shape = |doc: &BlockDocument| -> Vec<(String, usize)> {
        (0..doc.count())
            .map(|i| (doc.at(i).body.clone(), doc.at(i).depth))
            .collect()
    };
    let level1 = ["  ", "    ", "\t", "   "];
    let level2 = ["\t", "    ", "      ", "\t  ", "\t\t", "  \t", "        "];
    let level3 = ["\t\t", "        ", "\t  ", "\t\t  ", "      ", "\t\t\t"];
    let mut checked = 0;
    for a in level1 {
        for b in level2 {
            for c in level3 {
                let source = format!(
                    "- Przed\n- Rodzic\n{a}- Dziecko\n{b}- Wnuk\n{c}- Prawnuk\n{a}- Drugie\n- Po\n"
                );
                let mut doc = BlockDocument::new(&source);
                let mut expected = shape(&doc);
                // Only the notes that read as four levels: the others are other trees.
                let depths: Vec<usize> = expected.iter().map(|(_, d)| *d).collect();
                if depths != [0, 0, 1, 2, 3, 1, 0] {
                    continue;
                }
                expected.remove(1);
                for row in &mut expected[1..=4] {
                    row.1 -= 1;
                }
                doc.remove_lifting_children(1);
                assert_eq!(shape(&doc), expected, "{source:?}");
                let written = doc.to_string();
                assert_eq!(
                    shape(&BlockDocument::new(&written)),
                    expected,
                    "{source:?} -> {written:?}"
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 40, "{checked}");
}

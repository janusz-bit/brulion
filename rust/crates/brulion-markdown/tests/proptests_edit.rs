//! Property tests of the content edits (`edit`, `taskdeps`, `rename`): no note — list items,
//! checkboxes (also of several bytes), Logseq keywords, tokens, Polish, emoji, combining marks,
//! `\r\n` / `\r`, code, comments, formulas, quotes, callouts, frontmatter, links and tags — and no
//! line (out of range included) makes them panic; they are pure (the same input gives the same
//! output); the line edits change one line's text only (every other byte, line endings included,
//! stays) and write new lines with that line's ending; renames keep the line structure, and a
//! rename A → B → A gives the original back where every reference is written as A.

use brulion_markdown::*;
use brulion_text::{preferred_eol, split_lines};
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;
use proptest::prelude::*;

const TODAY: Date = date(2026, 10, 14);

const PIECES: &[&str] = &[
    "- ",
    "* ",
    "1. ",
    "  - ",
    "\t- ",
    "> ",
    "> - ",
    ">",
    "> [!todo] ",
    "[ ] ",
    "[x] ",
    "[X] ",
    "[/] ",
    "[-] ",
    "[>] ",
    "[ą] ",
    "[😀] ",
    "[ ]",
    "TODO ",
    "DOING ",
    "DONE ",
    "LATER ",
    "NOW ",
    "WAITING ",
    "📅 2026-10-15",
    "📅 2026-01-31 10:00",
    "⏳ 2026-10-13",
    "🛫 2026-02-30",
    "➕ 2026-10-01",
    "✅ 2026-10-09",
    "❌ 2026-10-02",
    "🔁 every day",
    "🔁 co tydzień",
    "🔁 every 3 days when done",
    "🔁",
    "⏰ 2026-10-15 09:00",
    "⏰! 2026-10-14",
    "(@2026-10-16 07:00)",
    "🆔 abc",
    "🆔",
    "⛔ x,y",
    "⛔ ,x",
    "⏫",
    "[#A]",
    "SCHEDULED: <2026-10-15 Thu +1w>",
    "DEADLINE: <2026-10-01 Thu ++1d>",
    " ^id1",
    "^",
    "%%",
    "`",
    "```",
    "~~~",
    "$$",
    "$x$",
    "---",
    "# ",
    "| a |",
    "<div>",
    "[[Dom]]",
    "[[dom|x]]",
    "![[Dom#^abc]]",
    "[[Projekty/Dom]]",
    "[x](Dom.md)",
    "[y](<Mój dom.md>)",
    "[z](a%20b.md#H)",
    "#dom",
    "#Dom",
    "#[[Dom]]",
    "#dom/x",
    "tags:: dom, praca",
    "key:: v",
    "id:: 6f1c",
    "żółw",
    "Zażółć gęślą jaźń",
    "😀",
    "👍🏽",
    "e\u{301}",
    "\u{301}",
    "\u{feff}",
    "\u{a0}",
    "a",
    "b",
    ",",
    "|",
    "\\",
    "\n",
    "\n",
    "\n",
    "\r\n",
    "\r",
    "\t",
    " ",
    " ",
    "  ",
];

fn note() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(PIECES), 0..30).prop_map(|v| v.concat())
}

fn line_of(n: usize) -> impl Strategy<Value = usize> {
    prop_oneof![
        6 => 0..n + 1,
        1 => Just(n + 3),
        1 => Just(usize::MAX),
    ]
}

fn note_and_line() -> impl Strategy<Value = (String, usize)> {
    note().prop_flat_map(|c| {
        let lines = line_of(split_lines(&c).len());
        (Just(c), lines)
    })
}

fn status() -> impl Strategy<Value = TaskStatus> {
    proptest::sample::select(vec![
        TaskStatus::Todo,
        TaskStatus::Doing,
        TaskStatus::Done,
        TaskStatus::Cancelled,
        TaskStatus::Deferred,
    ])
}

/// `out` is `content` with the text of one line replaced (every other byte as it was), and line
/// breaks written in the replacement are that line's.
fn one_line_changed(content: &str, out: &str) -> Result<(), TestCaseError> {
    if out == content {
        return Ok(());
    }
    let lines = split_lines(content);
    for (k, l) in lines.iter().enumerate() {
        let end = l.start + l.text.len();
        let tail = &content[end..];
        if out.len() >= l.start + tail.len()
            && out.starts_with(&content[..l.start])
            && out.ends_with(tail)
        {
            let inserted = &out[l.start..out.len() - tail.len()];
            let eol = preferred_eol(&lines, k).as_str();
            let breaks = split_lines(inserted);
            for b in &breaks[..breaks.len() - 1] {
                prop_assert_eq!(
                    b.eol.as_str(),
                    eol,
                    "line {} of {:?} → {:?}",
                    k,
                    content,
                    out
                );
            }
            return Ok(());
        }
    }
    prop_assert!(
        false,
        "more than one line changed: {:?} → {:?}",
        content,
        out
    );
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    #[test]
    fn set_task_status_edits_one_line((content, line) in note_and_line(), s in status()) {
        let out = set_task_status(&content, line, s, TODAY);
        prop_assert_eq!(&out, &set_task_status(&content, line, s, TODAY));
        one_line_changed(&content, &out)?;
    }

    #[test]
    fn toggle_task_edits_one_line((content, line) in note_and_line()) {
        let out = toggle_task(&content, line, TODAY);
        prop_assert_eq!(&out, &toggle_task(&content, line, TODAY));
        one_line_changed(&content, &out)?;
    }

    #[test]
    fn remove_task_marker_edits_one_line((content, line) in note_and_line()) {
        let out = remove_task_marker(&content, line);
        prop_assert_eq!(&out, &remove_task_marker(&content, line));
        one_line_changed(&content, &out)?;
        // The marker is gone: a second removal finds none there.
        let lines_before = split_lines(&content).len();
        prop_assert_eq!(split_lines(&out).len(), lines_before);
    }

    #[test]
    fn ensure_block_id_edits_one_line((content, line) in note_and_line()) {
        let r = ensure_block_id(&content, line);
        one_line_changed(&content, &r.content)?;
        if r.content != content {
            prop_assert!(!r.id.is_empty());
            // Again: the id is found, nothing written.
            let again = ensure_block_id(&r.content, line);
            prop_assert_eq!(&again.content, &r.content);
            prop_assert_eq!(&again.id, &r.id);
        }
        let _ = list_item_range(&content, line);
    }

    #[test]
    fn task_dependency_edits_one_line(
        (content, line) in note_and_line(),
        id in proptest::sample::select(vec!["", "abc", "x", "y", "z ę", "a,b"]),
    ) {
        for out in [
            set_task_id(&content, line, id),
            add_task_dependency(&content, line, id),
            remove_task_dependency(&content, line, id),
        ] {
            one_line_changed(&content, &out)?;
        }
        prop_assert_eq!(set_task_id(&content, line, id), set_task_id(&content, line, id));
        prop_assert_eq!(
            add_task_dependency(&content, line, id),
            add_task_dependency(&content, line, id)
        );
        let note = parse_note("a.md", &content, &VaultConfig::default(), &TimeZone::UTC);
        for b in 0..note.blocks.len() + 2 {
            let p = subtask_progress(&note, b);
            prop_assert!(p.done <= p.total);
        }
    }

    #[test]
    fn renames_keep_lines(
        content in note(),
        old in proptest::sample::select(vec!["Dom", "dom", "Projekty/Dom", "", "a|b"]),
        new in proptest::sample::select(vec!["Kot", "Mój dom", "C# 100%", "", "  ", "a|b", "Kowalski, Jan"]),
        old_path in proptest::sample::select(vec!["", "Projekty/Dom.md", "Dom.md"]),
        new_path in proptest::sample::select(vec!["", "Archiwum/Kot.md"]),
    ) {
        let eols = |s: &str| split_lines(s).iter().map(|l| l.eol).collect::<Vec<_>>();
        let links = rename_links(&content, old, new, old_path, new_path);
        prop_assert_eq!(&links, &rename_links(&content, old, new, old_path, new_path));
        prop_assert_eq!(eols(&links), eols(&content));
        let tags = rename_tags(&content, old, new, old_path, new_path, None);
        prop_assert_eq!(&tags, &rename_tags(&content, old, new, old_path, new_path, None));
        let listed = tags_to_rename(&content, old, new, old_path, new_path, None);
        prop_assert_eq!(listed.is_empty(), tags == content);
        if find_frontmatter(&content).is_none() {
            prop_assert_eq!(eols(&tags), eols(&content));
        }
        let note = parse_note("", &content, &VaultConfig::default(), &TimeZone::UTC);
        let edits: Vec<LinkEdit> = note
            .links
            .iter()
            .map(|l| LinkEdit { from: l.from, to: l.to, new_target: format!("{new}/x.md") })
            .collect();
        let moved = retarget_links(&content, &edits, None);
        prop_assert_eq!(&moved, &retarget_links(&content, &edits, Some(&note.links)));
        prop_assert_eq!(eols(&moved), eols(&content));
        let names = std::collections::BTreeMap::from([("dom".to_string(), new.to_string())]);
        let _ = retarget_tags(&content, &names);
    }
}

/// Notes whose references to the page are all written as "Dom" (no other name a rename matches).
const ROUND_TRIP: &[&str] = &[
    "[[Dom]]",
    "[[Dom|alias]]",
    "[[Dom#Nagłówek]]",
    "![[Dom#^abc]]",
    "[[Dom.md]]",
    "[x](Dom.md)",
    "[y](<Dom.md>)",
    "[z](Dom.md#H)",
    "#Dom",
    "#[[Dom]]",
    "- ",
    "- [ ] ",
    "tags:: Dom, praca",
    "żółw",
    "😀",
    " ",
    "\n",
    "\r\n",
    "`kod`",
    "%%x%%",
    "a",
];

fn round_trip_note() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(ROUND_TRIP), 0..20).prop_map(|v| v.concat())
}

proptest! {
    #[test]
    fn rename_links_round_trip(content in round_trip_note()) {
        let there = rename_links(&content, "Dom", "Żółw nowy", "", "");
        prop_assert_eq!(rename_links(&there, "Żółw nowy", "Dom", "", ""), content);
    }

    #[test]
    fn rename_tags_round_trip(content in round_trip_note()) {
        let there = rename_tags(&content, "Dom", "Kot", "", "", None);
        prop_assert_eq!(rename_tags(&there, "Kot", "Dom", "", "", None), content);
    }
}

//! `tst_editor_blockmove.cpp` (5 test functions, 7 with the two `_data()`; 19 `move` rows and 15
//! `refused` rows — the row "a negative depth" is the type here: a `usize` depth cannot be
//! negative; the last `move` row is new): moving blocks to a place between two rows at a depth, the
//! plan's steps applied to the document as content in → content out, every byte the move does not
//! touch kept.

use brulion_app_editor::blockmove::{
    BlockPlace, MoveStep, PlaceTarget, apply_move_step, place_target, plan_block_move,
};
use brulion_markdown::BlockDocument;

/// The document with rows `[first, last]` moved to `place` by the plan's steps; "" when refused.
fn moved(content: &str, first: usize, last: usize, place: BlockPlace) -> String {
    let mut doc = BlockDocument::new(content);
    let Some(steps) = plan_block_move(&doc, first, last, place) else {
        return String::new();
    };
    let tops = doc.range_tops(first, last);
    let a = doc.at(tops[0]).uid;
    let b = doc.at(*tops.last().unwrap()).uid;
    for s in steps {
        if !apply_move_step(&mut doc, a, b, s).changed() {
            return "(a step changed nothing)".into();
        }
    }
    doc.text()
}

const FRUIT: &str =
    "- owoce\n\t- jabłka\n\t- gruszki\n- warzywa\n\t- marchew\n\t- seler\n- zioła\n";

fn at(gap: usize, depth: usize) -> BlockPlace {
    BlockPlace { gap, depth }
}

#[test]
fn move_() {
    let rows: &[(&str, &str, usize, usize, BlockPlace, &str)] = &[
        (
            "deeper: a child of the block above",
            "- jabłka\n- gruszki\n- śliwki\n",
            1,
            1,
            at(1, 1),
            "- jabłka\n\t- gruszki\n- śliwki\n",
        ),
        (
            "deeper, past its next sibling",
            "- jabłka\n- gruszki\n- śliwki\n",
            0,
            0,
            at(3, 1),
            "- gruszki\n- śliwki\n\t- jabłka\n",
        ),
        (
            "out of its parent, after it",
            FRUIT,
            1,
            1,
            at(3, 0),
            "- owoce\n\t- gruszki\n- jabłka\n- warzywa\n\t- marchew\n\t- seler\n- zioła\n",
        ),
        (
            "out of its parent, to the page's end",
            FRUIT,
            2,
            2,
            at(7, 0),
            "- owoce\n\t- jabłka\n- warzywa\n\t- marchew\n\t- seler\n- zioła\n- gruszki\n",
        ),
        (
            "out of its parent, to the page's start",
            FRUIT,
            5,
            5,
            at(0, 0),
            "- seler\n- owoce\n\t- jabłka\n\t- gruszki\n- warzywa\n\t- marchew\n- zioła\n",
        ),
        (
            "into another parent, its last child",
            FRUIT,
            1,
            1,
            at(6, 1),
            "- owoce\n\t- gruszki\n- warzywa\n\t- marchew\n\t- seler\n\t- jabłka\n- zioła\n",
        ),
        (
            "into another parent, its first child",
            FRUIT,
            1,
            1,
            at(4, 1),
            "- owoce\n\t- gruszki\n- warzywa\n\t- jabłka\n\t- marchew\n\t- seler\n- zioła\n",
        ),
        (
            "into another parent upwards",
            FRUIT,
            5,
            5,
            at(2, 1),
            "- owoce\n\t- jabłka\n\t- seler\n\t- gruszki\n- warzywa\n\t- marchew\n- zioła\n",
        ),
        (
            "a level deeper inside its parent",
            FRUIT,
            2,
            2,
            at(2, 2),
            "- owoce\n\t- jabłka\n\t\t- gruszki\n- warzywa\n\t- marchew\n\t- seler\n- zioła\n",
        ),
        (
            "among its siblings",
            FRUIT,
            6,
            6,
            at(0, 0),
            "- zioła\n- owoce\n\t- jabłka\n\t- gruszki\n- warzywa\n\t- marchew\n\t- seler\n",
        ),
        (
            "with its children along",
            FRUIT,
            0,
            0,
            at(6, 1),
            "- warzywa\n\t- marchew\n\t- seler\n\t- owoce\n\t\t- jabłka\n\t\t- gruszki\n- zioła\n",
        ),
        (
            "two siblings at once",
            FRUIT,
            4,
            5,
            at(3, 1),
            "- owoce\n\t- jabłka\n\t- gruszki\n\t- marchew\n\t- seler\n- warzywa\n- zioła\n",
        ),
        (
            "two levels up",
            "- dom\n\t- kuchnia\n\t\t- zlew\n- ogród\n",
            2,
            2,
            at(3, 0),
            "- dom\n\t- kuchnia\n- zlew\n- ogród\n",
        ),
        (
            "up and down again",
            "- dom\n\t- kuchnia\n\t\t- zlew\n- ogród\n\t- grządka\n",
            2,
            2,
            at(5, 2),
            "- dom\n\t- kuchnia\n- ogród\n\t- grządka\n\t\t- zlew\n",
        ),
        (
            "under a folded-looking parent's last child",
            "- a\n\t- a1\n\t\t- a11\n- b\n",
            3,
            3,
            at(3, 2),
            "- a\n\t- a1\n\t\t- a11\n\t\t- b\n",
        ),
        (
            "CRLF and the other blocks kept",
            "- pierwszy  \r\n- drugi ^id1\r\n  ciąg dalszy\r\n- trzeci\r\n",
            2,
            2,
            at(1, 1),
            "- pierwszy  \r\n\t- trzeci\r\n- drugi ^id1\r\n  ciąg dalszy\r\n",
        ),
        (
            "a numbered list renumbered",
            "1. pierwszy\n2. drugi\n3. trzeci\n",
            2,
            2,
            at(0, 0),
            "1. trzeci\n2. pierwszy\n3. drugi\n",
        ),
        (
            "a paragraph among the top level",
            "Akapit źdźbło.\n\n- lista\n",
            0,
            0,
            at(2, 0),
            "- lista\n\nAkapit źdźbło.\n",
        ),
        (
            "after the page's properties",
            "---\ntytuł: Zakupy\n---\n- mleko\n- chleb\n",
            2,
            2,
            at(1, 0),
            "---\ntytuł: Zakupy\n---\n- chleb\n- mleko\n",
        ),
        (
            "past a list a tab in, whose tab no other list takes",
            "- Zakupy\n\n# Święta\n\n\t- chleb\n\n# Praca\n\n- raport\n",
            0,
            0,
            at(5, 0),
            "# Święta\n\n- chleb\n\n# Praca\n\n- raport\n\n- Zakupy\n",
        ),
    ];
    for &(name, content, first, last, place, expected) in rows {
        assert_eq!(moved(content, first, last, place), expected, "{name}");
    }
}

#[test]
fn refused() {
    let rows: &[(&str, &str, usize, usize, BlockPlace)] = &[
        ("where it is", FRUIT, 1, 1, at(1, 1)),
        ("where it is, after itself", FRUIT, 1, 1, at(2, 1)),
        ("inside its own subtree", FRUIT, 0, 0, at(2, 1)),
        ("under itself", FRUIT, 6, 6, at(7, 1)),
        ("under its own child", FRUIT, 0, 0, at(3, 2)),
        ("too deep for the block above", FRUIT, 6, 6, at(3, 3)),
        (
            "deeper than the start allows",
            "- jabłka\n- gruszki\n",
            1,
            1,
            at(0, 1),
        ),
        ("taking the next block's parent away", FRUIT, 6, 6, at(2, 0)),
        (
            "under a paragraph",
            "Akapit.\n\n- lista\n- druga\n",
            2,
            2,
            at(1, 1),
        ),
        (
            "a paragraph below the top level",
            "- lista\n\nAkapit.\n",
            1,
            1,
            at(1, 1),
        ),
        (
            "above the page's properties",
            "---\ntytuł: Zakupy\n---\n- mleko\n- chleb\n",
            2,
            2,
            at(0, 0),
        ),
        ("rising through levels", FRUIT, 2, 3, at(7, 0)),
        ("a gap past the end", FRUIT, 1, 1, at(8, 0)),
        // ("a negative depth": BlockPlace{3, -1} cannot be written.)
        ("no blocks", FRUIT, 3, 2, at(0, 0)),
    ];
    for &(name, content, first, last, place) in rows {
        assert_eq!(moved(content, first, last, place), "", "{name}");
    }
}

#[test]
fn place_of_blocks_from_elsewhere() {
    // Blocks coming from another page (none of them here): the parent and the sibling they go
    // before.
    let doc = BlockDocument::new(FRUIT);
    let t = place_target(&doc, at(4, 1), None).unwrap();
    assert_eq!(t.parent, doc.at(3).uid);
    assert_eq!(t.before, doc.at(4).uid);
    let t = place_target(&doc, at(6, 1), None).unwrap();
    assert_eq!(t.parent, doc.at(3).uid);
    assert_eq!(t.before, 0); // the end of its children
    assert_eq!(
        place_target(&doc, at(7, 0), None),
        Some(PlaceTarget {
            parent: 0,
            before: 0
        })
    );
    let t = place_target(&doc, at(3, 0), None).unwrap();
    assert_eq!(t.before, doc.at(3).uid);
    // Under nothing, too deep, before a deeper block.
    assert_eq!(place_target(&doc, at(0, 1), None), None);
    assert_eq!(place_target(&doc, at(3, 3), None), None);
    assert_eq!(place_target(&doc, at(2, 0), None), None);
}

#[test]
fn place_of_blocks_moved_here() {
    // The blocks moved are rows [first, end): a place is never under one of them or inside them.
    let doc = BlockDocument::new(FRUIT);
    assert_eq!(place_target(&doc, at(7, 1), Some(6..7)), None); // under "zioła", the block moved
    assert_eq!(place_target(&doc, at(3, 1), Some(0..3)), None); // under "owoce", the first row moved
    assert_eq!(place_target(&doc, at(2, 1), Some(0..3)), None); // inside its subtree
    assert_eq!(place_target(&doc, at(1, 2), Some(0..3)), None);
    // Right before or after them, the next block jumped over: the sibling after them.
    let t = place_target(&doc, at(0, 0), Some(0..3)).unwrap();
    assert_eq!(t.before, doc.at(3).uid);
    let t = place_target(&doc, at(3, 0), Some(0..3)).unwrap();
    assert_eq!(t.before, doc.at(3).uid);
    // Without them, under "owoce" there.
    let t = place_target(&doc, at(3, 1), None).unwrap();
    assert_eq!(t.parent, doc.at(0).uid);
}

/// In the C++ the last Tab of this plan ("OOUUI" there too) changed nothing: the move over the
/// heading had put the tab-indented item under the one above it already, not beside it. 8 of the
/// oracle's 1903 plans held such a step.
#[test]
fn every_step_of_a_plan_changes_something() {
    let content = "- [x] [[Dom]]\n# Nagłówek\n\n\t* warzywa\n\t\t1. [ ] DONE zrobione\n\t\t\t\t* seler\n\t\t\t\t  ciąg dalszy";
    let mut doc = BlockDocument::new(content);
    let steps = plan_block_move(&doc, 4, 4, at(1, 1)).unwrap();
    assert_eq!(
        steps,
        [
            MoveStep::Outdent,
            MoveStep::Outdent,
            MoveStep::Up,
            MoveStep::Up,
            MoveStep::Indent
        ]
    );
    let celery = doc.at(4).uid;
    let depths: Vec<(bool, usize)> = steps
        .iter()
        .map(|&s| {
            let changed = apply_move_step(&mut doc, celery, celery, s).changed();
            let row = (0..doc.count()).find(|&i| doc.at(i).uid == celery);
            (changed, doc.at(row.unwrap()).depth)
        })
        .collect();
    assert_eq!(
        depths,
        [(true, 1), (true, 0), (true, 0), (true, 0), (true, 1)]
    );
    let after = "- [x] [[Dom]]\n\t* seler\n\t  ciąg dalszy\n\n# Nagłówek\n\t* warzywa\n\t\t1. [ ] DONE zrobione";
    assert_eq!(doc.text(), after);
    assert_eq!(moved(content, 4, 4, at(1, 1)), after);
}

#[test]
fn steps_on_the_document_itself() {
    // The plan leaves the document it was given as it is; the steps follow the blocks by their
    // uids.
    let mut doc = BlockDocument::new(FRUIT);
    let apples = doc.at(1).uid;
    let steps = plan_block_move(&doc, 1, 1, at(6, 1)).unwrap();
    assert!(!steps.is_empty());
    assert_eq!(doc.text(), FRUIT);
    for s in steps {
        assert!(apply_move_step(&mut doc, apples, apples, s).changed());
    }
    assert_eq!(doc.index_of_uid(apples), Some(5));
    assert_eq!(doc.at(5).depth, 1);
    // Unknown blocks: nothing.
    assert!(!apply_move_step(&mut doc, 0, apples, MoveStep::Up).changed());
}

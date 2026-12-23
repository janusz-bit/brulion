//! Moving blocks to another place of their page (`blockmove.h`) — a drop of drag to move
//! (docs/ATRAMENT.md "The block editor in Atrament (M2)", step 4 "Drag to move"), the outliner's
//! way: between any two rows, as deep as the pointer's x says (a child of the block above, a
//! sibling of one of its ancestors).
//!
//! A move is planned as [`BlockDocument`]'s own range steps — Alt+↑ / Alt+↓
//! ([`BlockDocument::move_range_up`] / [`BlockDocument::move_range_down`]), Tab
//! ([`BlockDocument::indent_range`]) and Shift+Tab at the end of the siblings
//! ([`BlockDocument::outdent_range`], which then takes no sibling along) — tried on a copy of the
//! document first: so the blocks keep their uids (the selection, folds), every byte no step
//! touches stays as it was (line endings, the other blocks, a list's marker style and numbering as
//! the steps keep them), and the controller applies the steps as one undo step.
//!
//! ```
//! use brulion_app_editor::blockmove::{BlockPlace, apply_move_step, plan_block_move};
//! use brulion_markdown::BlockDocument;
//!
//! let mut doc = BlockDocument::new("- jabłka\n- gruszki\n- śliwki\n");
//! let pear = doc.at(1).uid;
//! let steps = plan_block_move(&doc, 1, 1, BlockPlace { gap: 1, depth: 1 }).unwrap();
//! for step in steps {
//!     apply_move_step(&mut doc, pear, pear, step);
//! }
//! assert_eq!(doc.text(), "- jabłka\n\t- gruszki\n- śliwki\n");
//! ```
//!
//! # Where it matches Qt on purpose
//!
//! Nothing of Qt is used: the steps are chosen as in the C++, in the same order (checked against
//! it on generated outlines: `tests/helpers_oracle.rs`), and a sibling not found among the siblings
//! is the C++'s `indexOf` −1 in the arithmetic that follows (a slide to "before the first" that
//! `arrived` then refuses).
//!
//! # Differences
//!
//! * The plan is another one where a step gave the C++'s document another outline than the one
//!   shown (tabs and spaces mixed): there the C++ refused the move, or planned steps to make up for
//!   it or that did nothing. `WRONG_MOVES` in `tests/helpers_oracle.rs` lists these moves.
//! * Rows, gaps and depths are `usize`: a negative gap or depth (refused by the C++) cannot be
//!   written; the C++'s −1 row is `None`, uid 0 still "none / the top level / the end".
//! * [`place_target`]'s blocks being moved are an `Option<Range<usize>>` (the C++'s `movedFirst`,
//!   `movedEnd` with −1, −1 for none).
//! * [`apply_move_step`] with an unknown uid changes nothing (the C++ passes row −1 to the
//!   document, which refuses it).

use std::ops::Range;

use brulion_markdown::{BlockDocument, BlockKind, EditResult};

/// A place between two rows of a document: before row `gap` (`count()`: at the end), `depth`
/// deep — a child of the last block before the gap that is `depth - 1` deep (depth 0: the top
/// level).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BlockPlace {
    /// The row the blocks go before (`count()`: the end).
    pub gap: usize,
    /// How deep they go (0: the top level).
    pub depth: usize,
}

/// Where a place puts blocks: its parent and the sibling they go before (uids; 0: the top level,
/// the end of the parent's children).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlaceTarget {
    /// The parent's uid (0: the top level).
    pub parent: u64,
    /// The uid of the sibling they go before (0: after the parent's last child).
    pub before: u64,
}

/// One of [`BlockDocument`]'s range operations (in the order of the C++'s table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveStep {
    /// Alt+↑: [`BlockDocument::move_range_up`].
    Up,
    /// Alt+↓: [`BlockDocument::move_range_down`].
    Down,
    /// Tab: [`BlockDocument::indent_range`].
    Indent,
    /// Shift+Tab: [`BlockDocument::outdent_range`].
    Outdent,
}

/// The blocks moved: their top blocks' first and last uids and how many tops there are.
#[derive(Clone, Copy)]
struct Moving {
    first: u64,
    last: u64,
    count: usize,
}

fn row_of(d: &BlockDocument, uid: u64) -> Option<usize> {
    if uid == 0 { None } else { d.index_of_uid(uid) }
}

/// The parent of row `r` (`None`: the top level, or no row).
fn parent_of(d: &BlockDocument, r: Option<usize>) -> Option<usize> {
    r.and_then(|r| d.parent(r))
}

/// Row `r` and its subtree's end (the row after its last descendant).
fn subtree_end(d: &BlockDocument, r: usize) -> usize {
    d.subtree_range(r).map_or(r + 1, |range| range.last() + 1)
}

/// Rows `[first, end)` of the blocks moved (`None`: blocks from elsewhere).
#[derive(Clone, Copy)]
struct Rows(Option<(usize, usize)>);

impl Rows {
    fn contains(self, row: usize) -> bool {
        self.0.is_some_and(|(first, end)| row >= first && row < end)
    }
    fn inside(self, gap: usize) -> bool {
        self.0.is_some_and(|(first, end)| gap > first && gap < end)
    }
}

/// The first of row `t`'s siblings (BlockDocument's own rule: the run of blocks of its depth and
/// parent, a shallower block ending it).
fn first_sibling(d: &BlockDocument, t: usize) -> usize {
    let own = d.at(t);
    let mut first = t;
    for j in (0..t).rev() {
        let e = d.at(j);
        if e.depth < own.depth || (e.depth == own.depth && e.parent != own.parent) {
            break;
        }
        if e.depth == own.depth {
            first = j;
        }
    }
    first
}

/// The siblings of row `t` in order, the page's properties left out.
fn siblings_of(d: &BlockDocument, t: usize) -> Vec<usize> {
    let own = d.at(t);
    let mut out = Vec::new();
    let mut j = first_sibling(d, t);
    while j < d.count() {
        let e = d.at(j);
        if e.depth != own.depth || e.parent != own.parent {
            break;
        }
        if e.kind != BlockKind::Frontmatter {
            out.push(j);
        }
        j = subtree_end(d, j);
    }
    out
}

/// The siblings of the blocks' first top block (none when it is gone).
fn siblings_of_moving(d: &BlockDocument, m: Moving) -> (Vec<usize>, Option<usize>) {
    match row_of(d, m.first) {
        Some(t) => (siblings_of(d, t), Some(t)),
        None => (Vec::new(), None),
    }
}

/// The C++'s `QList::indexOf`: −1 when not there.
fn index_of(list: &[usize], row: Option<usize>) -> isize {
    row.and_then(|r| list.iter().position(|&x| x == r))
        .map_or(-1, |i| i as isize)
}

/// The top blocks of `[first, last]` as consecutive siblings; `None` otherwise.
fn moving_tops(d: &BlockDocument, first: usize, last: usize) -> Option<Moving> {
    let tops = d.range_tops(first, last);
    let (&head, &tail) = (tops.first()?, tops.last()?);
    let siblings = siblings_of(d, head);
    let a = siblings.iter().position(|&s| s == head)?;
    let end = (a + tops.len()).min(siblings.len());
    if siblings[a..end] != tops[..] {
        return None;
    }
    Some(Moving {
        first: d.at(head).uid,
        last: d.at(tail).uid,
        count: tops.len(),
    })
}

// (A step BlockDocument refuses leaves the blocks short of the place: arrived() tells.)
fn step(d: &mut BlockDocument, m: Moving, s: MoveStep, steps: &mut Vec<MoveStep>) {
    apply_move_step(d, m.first, m.last, s);
    steps.push(s);
}

/// Moves the blocks among their siblings until they start at sibling `gap` of the list as it is
/// now (the blocks in it; its size: after the last one; −1, a sibling not found: before all).
fn slide_to(d: &mut BlockDocument, m: Moving, gap: isize, steps: &mut Vec<MoveStep>) {
    let (siblings, t) = siblings_of_moving(d, m);
    let a = index_of(&siblings, t);
    let count = m.count as isize;
    let n = if gap < a {
        a - gap
    } else {
        (gap - (a + count)).max(0)
    };
    for _ in 0..n {
        step(
            d,
            m,
            if gap < a {
                MoveStep::Up
            } else {
                MoveStep::Down
            },
            steps,
        );
    }
}

/// Whether `a` (`None`: the top level) is an ancestor of `b`.
fn is_ancestor(d: &BlockDocument, a: Option<usize>, b: Option<usize>) -> bool {
    let Some(b) = b else {
        return false;
    };
    let mut r = d.parent(b);
    loop {
        if r == a {
            return true;
        }
        let Some(row) = r else {
            return false;
        };
        r = d.parent(row);
    }
}

/// The ancestor of `target` (or itself) that is a child of `parent` (`None`: the top level).
fn child_on_path(d: &BlockDocument, parent: Option<usize>, target: Option<usize>) -> Option<usize> {
    let mut r = target;
    while let Some(row) = r {
        if d.parent(row) == parent {
            break;
        }
        r = d.parent(row);
    }
    r
}

/// One level from the blocks' parent `current` towards `target` (`None`: the top level): deeper
/// by sliding after the child of their parent on the way and Tab, shallower by sliding to the end
/// of their siblings and Shift+Tab (no sibling after them to take along).
fn level_towards(
    d: &mut BlockDocument,
    m: Moving,
    current: Option<usize>,
    target: Option<usize>,
    steps: &mut Vec<MoveStep>,
) {
    let (siblings, _) = siblings_of_moving(d, m);
    if is_ancestor(d, current, target) {
        let gap = index_of(&siblings, child_on_path(d, current, target)) + 1;
        slide_to(d, m, gap, steps);
        step(d, m, MoveStep::Indent, steps);
    } else {
        slide_to(d, m, siblings.len() as isize, steps);
        step(d, m, MoveStep::Outdent, steps);
    }
}

/// Level by level until the blocks are children of `parent` (0: the top level) — a level a pass,
/// and no outline is deeper than its rows.
fn reach_parent(d: &mut BlockDocument, m: Moving, parent: u64, steps: &mut Vec<MoveStep>) {
    for _ in 0..d.count() {
        let current = parent_of(d, row_of(d, m.first));
        let target = row_of(d, parent);
        if current == target {
            break;
        }
        level_towards(d, m, current, target, steps);
    }
}

/// Among their siblings, before `before` (0: after the last one).
fn slide_before(d: &mut BlockDocument, m: Moving, before: u64, steps: &mut Vec<MoveStep>) {
    let (siblings, _) = siblings_of_moving(d, m);
    let gap = if before != 0 {
        index_of(&siblings, row_of(d, before))
    } else {
        siblings.len() as isize
    };
    slide_to(d, m, gap, steps);
}

/// The blocks are where the place puts them: children of its parent, `depth` deep, right before
/// its sibling (none after them when it has none).
fn arrived(d: &BlockDocument, m: Moving, target: PlaceTarget, depth: usize) -> bool {
    let (Some(first), Some(last)) = (row_of(d, m.first), row_of(d, m.last)) else {
        return false;
    };
    let next = subtree_end(d, last);
    let after = if next < d.count() && d.at(next).depth == depth {
        d.at(next).uid
    } else {
        0
    };
    d.parent(first) == row_of(d, target.parent)
        && d.at(first).depth == depth
        && after == target.before
}

/// The parent of a place: the nearest block before the gap less deep than it — one level less, a
/// list item, none of the blocks moved (`Some(None)`: the top level); `None` when there is no such
/// block.
fn place_parent(doc: &BlockDocument, place: BlockPlace, moved: Rows) -> Option<Option<usize>> {
    if place.depth == 0 {
        return Some(None);
    }
    let r = (0..place.gap)
        .rev()
        .find(|&r| doc.at(r).depth < place.depth)?;
    let e = doc.at(r);
    if e.depth != place.depth - 1 || e.kind != BlockKind::ListItem || moved.contains(r) {
        return None;
    }
    Some(Some(r))
}

/// The sibling a place puts blocks before — the block after it, the moved ones jumped over — or 0
/// at the end of the parent's children; `None` when that block is deeper (its parent would
/// change) or the page's properties.
fn place_before(doc: &BlockDocument, place: BlockPlace, moved: Rows) -> Option<u64> {
    let next = match moved.0 {
        Some((first, end)) if place.gap == first => end,
        _ => place.gap,
    };
    if next >= doc.count() {
        return Some(0);
    }
    let e = doc.at(next);
    if e.depth > place.depth || e.kind == BlockKind::Frontmatter {
        return None;
    }
    // (As deep as the place: a child of its parent too — a block between them would be shallower.)
    Some(if e.depth == place.depth { e.uid } else { 0 })
}

/// Every top block of `rows` (each with its subtree) a list item.
fn list_items_only(doc: &BlockDocument, first: usize, end: usize) -> bool {
    let mut r = first;
    while r < end {
        if doc.at(r).kind != BlockKind::ListItem {
            return false;
        }
        r = subtree_end(doc, r);
    }
    true
}

/// Where `place` puts blocks: its parent and the sibling they go before. `moving` are the rows
/// `[first, end)` being moved there (`None` for blocks coming from elsewhere): the place may not
/// be inside them or under one of them. `None` when blocks cannot go there (past the end, under
/// nothing or a block that is no list item, too deep for the block above, before a deeper block
/// or the page's properties).
pub fn place_target(
    doc: &BlockDocument,
    place: BlockPlace,
    moving: Option<Range<usize>>,
) -> Option<PlaceTarget> {
    let moved = Rows(moving.map(|r| (r.start, r.end)));
    if place.gap > doc.count() || moved.inside(place.gap) {
        return None;
    }
    let parent = place_parent(doc, place, moved)?;
    let before = place_before(doc, place, moved)?;
    Some(PlaceTarget {
        parent: parent.map_or(0, |p| doc.at(p).uid),
        before,
    })
}

/// The steps that take the blocks of rows `[first, last]` — their top blocks
/// ([`BlockDocument::range_tops`]), consecutive siblings, each with its subtree — to `place`;
/// `None` when they cannot go there (inside themselves, under a block that is no list item, too
/// deep for the block above, above the page's properties, a paragraph anywhere but the top level,
/// a place that would take the next block's parent away) or are there already. The document is
/// left as it is (the plan runs on a copy).
pub fn plan_block_move(
    doc: &BlockDocument,
    first: usize,
    last: usize,
    place: BlockPlace,
) -> Option<Vec<MoveStep>> {
    let m = moving_tops(doc, first, last)?;
    let moved_first = row_of(doc, m.first)?;
    let moved_end = subtree_end(doc, row_of(doc, m.last)?);
    // (A paragraph, a heading, a table… stays at the top level.)
    if place.depth > 0 && !list_items_only(doc, moved_first, moved_end) {
        return None;
    }
    let target = place_target(doc, place, Some(moved_first..moved_end))?;
    let mut d = doc.clone();
    let mut steps = Vec::new();
    reach_parent(&mut d, m, target.parent, &mut steps);
    slide_before(&mut d, m, target.before, &mut steps);
    if steps.is_empty() || !arrived(&d, m, target, place.depth) {
        return None;
    }
    Some(steps)
}

/// One step on the blocks whose top blocks run from `first_top` to `last_top` (uids); an unknown
/// uid changes nothing.
pub fn apply_move_step(
    doc: &mut BlockDocument,
    first_top: u64,
    last_top: u64,
    step: MoveStep,
) -> EditResult {
    let (Some(first), Some(last)) = (row_of(doc, first_top), row_of(doc, last_top)) else {
        return EditResult::default();
    };
    match step {
        MoveStep::Up => doc.move_range_up(first, last),
        MoveStep::Down => doc.move_range_down(first, last),
        MoveStep::Indent => doc.indent_range(first, last),
        MoveStep::Outdent => doc.outdent_range(first, last),
    }
}

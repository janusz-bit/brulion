//! `tst_editor_undostack.cpp`'s functions (8 of 8): QUndoStack's behaviour for what
//! PageController uses — a pushed step done at once, the steps waiting to be redone dropped by a
//! push, steps of one id merged, undo and redo moving the index after the step, clear, the
//! signals (here the returned [`UndoState`]s).
//!
//! The C++ steps log the stack's index as they run ("undo b @2"); a step cannot borrow the stack
//! here, so the index each step saw is the one the test reads before the call (the module docs:
//! the index moves after the step), and the order of the steps is checked from the log.

use brulion_app_editor::undostack::{UndoCommand, UndoStack, UndoState};

/// What the steps did, in order.
#[derive(Default)]
struct Log(Vec<String>);

/// A step that writes what is done to it, with an id and words it merges.
struct Step {
    words: String,
    id: i32,
}

fn step(words: &str, id: i32) -> Step {
    Step {
        words: words.to_owned(),
        id,
    }
}

impl UndoCommand<Log> for Step {
    fn undo(&mut self, log: &mut Log) {
        log.0.push(format!("undo {}", self.words));
    }
    fn redo(&mut self, log: &mut Log) {
        log.0.push(format!("redo {}", self.words));
    }
    fn id(&self) -> i32 {
        self.id
    }
    fn merge_with(&mut self, other: &Self, _: &mut Log) -> bool {
        self.words += &other.words;
        true
    }
}

fn words(stack: &UndoStack<Step>, i: usize) -> &str {
    &stack.command(i).expect("a step").words
}

#[test]
fn push_does_the_step() {
    let mut log = Log::default();
    let mut stack = UndoStack::new();
    assert!(!stack.can_undo() && !stack.can_redo());
    stack.push(step("zażółć", -1), &mut log);
    assert_eq!(log.0, ["redo zażółć"]);
    assert_eq!(stack.index(), 1);
    assert_eq!(stack.count(), 1);
    assert!(stack.can_undo() && !stack.can_redo());
}

// The step runs before the index moves (PageController's undo token reads it there).
#[test]
fn undo_and_redo_move_after_the_step() {
    let mut log = Log::default();
    let mut stack = UndoStack::new();
    stack.push(step("a", -1), &mut log);
    stack.push(step("b", -1), &mut log);
    log.0.clear();
    let mut seen = Vec::new();
    for _ in 0..3 {
        seen.push(stack.index());
        stack.undo(&mut log); // the third: nothing left, nothing happens
    }
    assert_eq!(log.0, ["undo b", "undo a"]);
    assert_eq!(seen[..2], [2, 1]); // "undo b @2", "undo a @1"
    assert_eq!(stack.index(), 0);
    assert!(!stack.can_undo() && stack.can_redo());
    log.0.clear();
    seen.clear();
    for _ in 0..3 {
        seen.push(stack.index());
        stack.redo(&mut log); // the third: nothing to redo, nothing happens
    }
    assert_eq!(log.0, ["redo a", "redo b"]);
    assert_eq!(seen[..2], [0, 1]); // "redo a @0", "redo b @1"
    assert_eq!(stack.index(), 2);
}

#[test]
fn push_drops_what_waited_to_be_redone() {
    let mut log = Log::default();
    let mut stack = UndoStack::new();
    stack.push(step("a", -1), &mut log);
    stack.push(step("b", -1), &mut log);
    stack.undo(&mut log);
    stack.push(step("c", -1), &mut log);
    assert_eq!(stack.count(), 2);
    assert_eq!(words(&stack, 1), "c");
    assert!(!stack.can_redo());
}

// Typing: steps of one id (not -1) become one; another id or -1 stays a step of its own.
#[test]
fn steps_of_one_id_merge() {
    let mut log = Log::default();
    let mut stack = UndoStack::new();
    stack.push(step("g", 1), &mut log);
    stack.push(step("ę", 1), &mut log);
    stack.push(step("ś", 1), &mut log);
    assert_eq!(stack.count(), 1);
    assert_eq!(words(&stack, 0), "gęś");
    stack.push(step("x", 2), &mut log);
    stack.push(step("y", -1), &mut log);
    stack.push(step("z", -1), &mut log);
    assert_eq!(stack.count(), 4);
    // A step is never merged into an undone one: it goes, and the last done one (-1 here) takes
    // no merge.
    stack.undo(&mut log);
    stack.push(step("!", -1), &mut log);
    assert_eq!(stack.count(), 4);
    assert_eq!(words(&stack, 3), "!");
    // Back to "x" (id 2): the next step of id 2 merges into it, as QUndoStack's does.
    stack.undo(&mut log);
    stack.undo(&mut log);
    stack.push(step("?", 2), &mut log);
    assert_eq!(stack.count(), 2);
    assert_eq!(words(&stack, 1), "x?");
}

// Back several steps at once (PageController joins Vim's steps so): each undone in turn, the index
// moved once they are; clamped to the steps there are.
#[test]
fn set_index_walks_step_by_step() {
    let mut log = Log::default();
    let mut stack = UndoStack::new();
    for w in ["a", "b", "c"] {
        stack.push(step(w, -1), &mut log);
    }
    log.0.clear();
    stack.set_index(1, &mut log);
    assert_eq!(log.0, ["undo c", "undo b"]); // both "@3": the index moves once
    assert_eq!(stack.index(), 1);
    log.0.clear();
    stack.set_index(99, &mut log);
    assert_eq!(log.0, ["redo b", "redo c"]); // both "@1"
    assert_eq!(stack.index(), 3);
    // (setIndex(-5): a negative index cannot be written; 0 is where the C++ clamps it.)
    stack.set_index(0, &mut log);
    assert_eq!(stack.index(), 0);
}

#[test]
fn clear_forgets_everything() {
    let mut log = Log::default();
    let mut stack = UndoStack::new();
    stack.push(step("a", -1), &mut log);
    stack.push(step("b", -1), &mut log);
    stack.undo(&mut log);
    let told = stack.clear();
    assert_eq!(stack.count(), 0);
    assert_eq!(stack.index(), 0);
    assert_eq!(
        told,
        Some(UndoState {
            can_undo: false,
            can_redo: false
        })
    );
    assert_eq!(stack.clear(), None); // (already empty: nothing told)
}

// As QUndoStack: both told after every push, undo and redo (the editor's buttons follow).
#[test]
fn signals_after_every_change() {
    let mut log = Log::default();
    let mut stack = UndoStack::new();
    let told = [
        stack.push(step("a", 1), &mut log),
        stack.push(step("b", 1), &mut log), // merged: told too
        stack.undo(&mut log),
        stack.redo(&mut log),
    ];
    assert!(told.iter().all(Option::is_some));
    assert_eq!(
        told[2],
        Some(UndoState {
            can_undo: false,
            can_redo: true
        })
    );
    // Nothing to undo or redo: nothing told.
    stack.undo(&mut log);
    assert_eq!(stack.undo(&mut log), None);
    stack.redo(&mut log);
    assert_eq!(stack.redo(&mut log), None);
}

#[test]
fn commands_outside_are_null() {
    let mut stack: UndoStack<Step> = UndoStack::new();
    assert!(stack.command(0).is_none());
    assert!(stack.command(usize::MAX).is_none()); // (the C++'s -1)
    assert!(stack.command_mut(0).is_none());
}

// ---- property: random edits through the stack give back exact bytes ----------------------------

mod props {
    use super::*;
    use proptest::prelude::*;

    /// A replacement of `removed` at byte `at` by `inserted`; typing (id 1) merges an insertion
    /// right after it.
    #[derive(Debug, Clone)]
    struct Edit {
        at: usize,
        removed: String,
        inserted: String,
        id: i32,
    }

    impl UndoCommand<String> for Edit {
        fn undo(&mut self, text: &mut String) {
            text.replace_range(self.at..self.at + self.inserted.len(), &self.removed);
        }
        fn redo(&mut self, text: &mut String) {
            text.replace_range(self.at..self.at + self.removed.len(), &self.inserted);
        }
        fn id(&self) -> i32 {
            self.id
        }
        fn merge_with(&mut self, other: &Self, _: &mut String) -> bool {
            if !other.removed.is_empty() || other.at != self.at + self.inserted.len() {
                return false;
            }
            self.inserted += &other.inserted;
            true
        }
    }

    const PIECES: &[&str] = &[
        "zażółć",
        "gęślą",
        "jaźń",
        "ŁÓDŹ",
        "🦕",
        "👩‍👩‍👧",
        "🇵🇱",
        "a\u{301}",
        "e\u{328}\u{301}",
        " ",
        "\n",
        "\r\n",
        "x",
        "",
    ];

    #[derive(Debug, Clone)]
    enum Op {
        Edit {
            at: usize,
            len: usize,
            piece: usize,
            typing: bool,
        },
        Undo,
        Redo,
        SetIndex(usize),
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            4 => (any::<usize>(), 0usize..4, 0..PIECES.len(), any::<bool>())
                .prop_map(|(at, len, piece, typing)| Op::Edit { at, len, piece, typing }),
            2 => Just(Op::Undo),
            1 => Just(Op::Redo),
            1 => (0usize..12).prop_map(Op::SetIndex),
        ]
    }

    /// The character boundaries of `text` (its end included).
    fn boundaries(text: &str) -> Vec<usize> {
        text.char_indices()
            .map(|(i, _)| i)
            .chain([text.len()])
            .collect()
    }

    proptest! {
        #[test]
        fn edits_undo_and_redo_to_the_exact_bytes(
            start in 0..PIECES.len(),
            ops in prop::collection::vec(op(), 0..40),
        ) {
            let mut text = PIECES[start].repeat(2);
            // history[i]: the text with i steps done.
            let mut history = vec![text.clone()];
            let mut stack = UndoStack::new();
            for op in ops {
                match op {
                    Op::Edit { at, len, piece, typing } => {
                        let b = boundaries(&text);
                        let first = at % b.len();
                        let last = (first + len).min(b.len() - 1);
                        let edit = Edit {
                            at: b[first],
                            removed: text[b[first]..b[last]].to_owned(),
                            inserted: PIECES[piece].to_owned(),
                            id: if typing { 1 } else { -1 },
                        };
                        let index = stack.index();
                        history.truncate(index + 1);
                        stack.push(edit, &mut text);
                        if stack.index() == index + 1 {
                            history.push(text.clone());
                        } else {
                            // Merged into the last done step: it now ends here.
                            prop_assert_eq!(stack.index(), index);
                            history[index] = text.clone();
                        }
                    }
                    Op::Undo => {
                        stack.undo(&mut text);
                    }
                    Op::Redo => {
                        stack.redo(&mut text);
                    }
                    Op::SetIndex(i) => {
                        stack.set_index(i, &mut text);
                    }
                }
                prop_assert_eq!(history.len(), stack.count() + 1);
                prop_assert_eq!(&text, &history[stack.index()]);
                prop_assert_eq!(stack.can_undo(), stack.index() > 0);
                prop_assert_eq!(stack.can_redo(), stack.index() < stack.count());
            }
            // All the way back: the text it started with, byte for byte; and forward again.
            stack.set_index(0, &mut text);
            prop_assert_eq!(&text, &history[0]);
            stack.set_index(usize::MAX, &mut text);
            prop_assert_eq!(&text, history.last().unwrap());
        }
    }
}

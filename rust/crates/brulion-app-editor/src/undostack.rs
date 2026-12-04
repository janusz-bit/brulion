//! The editor's history (`undostack.h`): `QUndoStack`'s behaviour for what `PageController`
//! uses, as a plain generic struct.
//!
//! [`UndoStack::push`] runs the step's [`UndoCommand::redo`], drops the steps that waited to be
//! redone, and merges the step into the last one when their ids match (not -1);
//! [`UndoStack::undo`] and [`UndoStack::redo`] move through the steps; [`UndoStack::set_index`]
//! walks to an index step by step; [`UndoStack::clear`] forgets everything.
//!
//! ```
//! use brulion_app_editor::undostack::{UndoCommand, UndoStack};
//!
//! struct Typed(String);
//! impl UndoCommand<String> for Typed {
//!     fn undo(&mut self, text: &mut String) {
//!         text.truncate(text.len() - self.0.len());
//!     }
//!     fn redo(&mut self, text: &mut String) {
//!         text.push_str(&self.0);
//!     }
//!     fn id(&self) -> i32 {
//!         1
//!     }
//!     fn merge_with(&mut self, other: &Self, _: &mut String) -> bool {
//!         self.0.push_str(&other.0);
//!         true
//!     }
//! }
//!
//! let mut text = String::new();
//! let mut stack = UndoStack::new();
//! stack.push(Typed("gę".into()), &mut text);
//! stack.push(Typed("ś".into()), &mut text); // merged: one step
//! assert_eq!((text.as_str(), stack.count()), ("gęś", 1));
//! stack.undo(&mut text);
//! assert_eq!(text, "");
//! ```
//!
//! The steps run against a context `C` the caller lends to every call that runs them (the
//! controller that owns the stack: it takes the stack out of itself and passes itself).
//!
//! # Where it matches Qt on purpose
//!
//! * A push runs the step's `redo()` first, then drops what waited to be redone, then tries the
//!   merge — into the last *done* step only, never into an undone one (it is gone by then).
//! * The merge needs equal ids other than -1, and the older step's `merge_with` saying yes; the
//!   merged step is dropped.
//! * Undo and redo move the index *after* the step ran; `set_index` clamps, runs each step in turn
//!   and moves the index once at the end.
//! * `QUndoStack`'s `canUndoChanged` and `canRedoChanged` are told after every push (merged or
//!   not), undo, redo and `set_index` that runs, and after a `clear` that had something to clear:
//!   here those calls return [`Some`]`(`[`UndoState`]`)` — the values the two signals carried —,
//!   and [`None`] where the C++ tells nothing (an undo with nothing to undo, a redo with nothing
//!   to redo, a clear of an empty stack).
//!
//! # Differences
//!
//! * Indices are `usize` and `command(i)` takes a `usize`: the C++'s negative `i` (null) has no
//!   counterpart; an index past the steps is [`None`].
//! * `set_index` takes a `usize` (a negative index, clamped to 0 in the C++, is 0 here).
//! * A step cannot read the stack while it runs (the stack is borrowed): the C++'s step that reads
//!   `index()` sees the index from before the call (undo, redo) or from before the walk
//!   (`set_index`) — the caller reads [`UndoStack::index`] before the call for that.
//! * The signals are return values ([`UndoState`]), not emissions.

/// One step of an [`UndoStack`]: the part of `QUndoCommand` the editor uses, run against a context
/// `C` the stack's caller lends.
pub trait UndoCommand<C: ?Sized> {
    /// Takes the step back.
    fn undo(&mut self, ctx: &mut C);
    /// Does the step (again); also run as the step is pushed.
    fn redo(&mut self, ctx: &mut C);
    /// Steps of the same id other than -1 may merge ([`UndoCommand::merge_with`]).
    fn id(&self) -> i32 {
        -1
    }
    /// Takes `other`, pushed right after this step (and already done), into this step; false: the
    /// two stay steps of their own.
    fn merge_with(&mut self, other: &Self, ctx: &mut C) -> bool
    where
        Self: Sized,
    {
        let _ = (other, ctx);
        false
    }
}

/// What `canUndoChanged` and `canRedoChanged` told after a change of the stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UndoState {
    /// `canUndoChanged`'s value: a step to undo.
    pub can_undo: bool,
    /// `canRedoChanged`'s value: a step to redo.
    pub can_redo: bool,
}

/// The editor's history (see the module docs).
#[derive(Debug, Clone)]
pub struct UndoStack<T> {
    commands: Vec<T>,
    index: usize,
}

impl<T> Default for UndoStack<T> {
    fn default() -> Self {
        UndoStack {
            commands: Vec::new(),
            index: 0,
        }
    }
}

impl<T> UndoStack<T> {
    /// An empty stack.
    pub fn new() -> Self {
        Self::default()
    }

    /// Runs `command`'s `redo()`, drops the steps that waited to be redone and merges the step into
    /// the last done one when their ids match (not -1) and it agrees; else the step is the newest.
    /// Always tells the state.
    pub fn push<C: ?Sized>(&mut self, mut command: T, ctx: &mut C) -> Option<UndoState>
    where
        T: UndoCommand<C>,
    {
        command.redo(ctx);
        // What waited to be redone goes (QUndoStack: before it tries to merge).
        self.commands.truncate(self.index);
        if let Some(last) = self.index.checked_sub(1).map(|i| &mut self.commands[i]) {
            let id = last.id();
            if id != -1 && id == command.id() && last.merge_with(&command, ctx) {
                return self.changed();
            }
        }
        self.commands.push(command);
        self.index += 1;
        self.changed()
    }

    /// Undoes the last done step (the index moves after it); [`None`] with nothing to undo.
    pub fn undo<C: ?Sized>(&mut self, ctx: &mut C) -> Option<UndoState>
    where
        T: UndoCommand<C>,
    {
        if self.index == 0 {
            return None;
        }
        // (The index moves after the step, as QUndoStack's: the step sees where it was.)
        self.commands[self.index - 1].undo(ctx);
        self.index -= 1;
        self.changed()
    }

    /// Redoes the next undone step (the index moves after it); [`None`] with nothing to redo.
    pub fn redo<C: ?Sized>(&mut self, ctx: &mut C) -> Option<UndoState>
    where
        T: UndoCommand<C>,
    {
        if self.index == self.count() {
            return None;
        }
        self.commands[self.index].redo(ctx);
        self.index += 1;
        self.changed()
    }

    /// Undoes or redoes the steps up to `index` (clamped to [`UndoStack::count`]), one by one; the
    /// index moves once they are done, as `QUndoStack::setIndex()`. Always tells the state.
    pub fn set_index<C: ?Sized>(&mut self, index: usize, ctx: &mut C) -> Option<UndoState>
    where
        T: UndoCommand<C>,
    {
        let index = index.min(self.count());
        let mut at = self.index;
        while at < index {
            self.commands[at].redo(ctx);
            at += 1;
        }
        while at > index {
            at -= 1;
            self.commands[at].undo(ctx);
        }
        self.index = index;
        self.changed()
    }

    /// Every step gone; [`None`] when there was none (nothing told).
    pub fn clear(&mut self) -> Option<UndoState> {
        if self.commands.is_empty() && self.index == 0 {
            return None;
        }
        self.commands.clear();
        self.index = 0;
        self.changed()
    }

    /// A step to undo.
    pub fn can_undo(&self) -> bool {
        self.index > 0
    }

    /// A step to redo.
    pub fn can_redo(&self) -> bool {
        self.index < self.count()
    }

    /// How many steps are done (the next to undo is `index() - 1`).
    pub fn index(&self) -> usize {
        self.index
    }

    /// How many steps there are, done and undone.
    pub fn count(&self) -> usize {
        self.commands.len()
    }

    /// The `i`-th step (0 the oldest), or [`None`].
    pub fn command(&self, i: usize) -> Option<&T> {
        self.commands.get(i)
    }

    /// The `i`-th step (0 the oldest), or [`None`], to change.
    pub fn command_mut(&mut self, i: usize) -> Option<&mut T> {
        self.commands.get_mut(i)
    }

    /// The state the two signals tell.
    pub fn state(&self) -> UndoState {
        UndoState {
            can_undo: self.can_undo(),
            can_redo: self.can_redo(),
        }
    }

    fn changed(&self) -> Option<UndoState> {
        Some(self.state())
    }
}

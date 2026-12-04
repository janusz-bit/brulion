//! Input rules in source mode (`sourceinputrules.h`): the logic of `SourceInputRules`, which
//! watches source mode's text edit and replaces what a rule matches as it is typed — here a state
//! machine over plain text changes, without a `QTextDocument`. The host owns the text, its undo
//! and the event loop:
//!
//! * [`SourceInputRules::begin_typing`] as a key's event (or an input method's commit) is
//!   delivered to the text edit, [`SourceInputRules::end_typing`] once the event loop's next turn
//!   comes (the C++'s queued decrement); a change of the text between the two is typing, any other
//!   change (find and replace, a spelling correction, the toolbar's inserts, Vim's commands) never
//!   fires a rule;
//! * [`SourceInputRules::changed`] after every change of the text: cheap per keystroke, the match
//!   on the caret's line alone ([`input_rule_match`]); the whole text is read (fences, code
//!   spans, formulas, the frontmatter: [`source_input_rule_protected`]) only when a rule matched.
//!   It returns true when a replacement is pending;
//! * [`SourceInputRules::apply_pending`] after the key's event (the C++ queues it behind the
//!   typing's end): the replacement to make as one step of the text's own undo, or nothing when
//!   the text is no longer what the rule saw.
//!
//! ```
//! use brulion_app_editor::inputrules::InputRule;
//! use brulion_app_editor::sourceinputrules::SourceInputRules;
//!
//! let rules = [InputRule::new("->", "→")];
//! let mut text = String::from("Pół -");
//! let mut watch = SourceInputRules::new(&text);
//! watch.begin_typing();
//! text.push('>'); // the key's text, at the caret (byte 7)
//! assert!(watch.changed(&text, 7, 0, 1, &rules));
//! watch.end_typing();
//! let edit = watch.apply_pending(&text).expect("a replacement");
//! assert_eq!(edit.applied(&text), "Pół →");
//! ```
//!
//! # Where it matches Qt on purpose
//!
//! * Typing is counted (nested events), and the count never goes below 0.
//! * A change that removed anything is no typing; a pending replacement stays pending through
//!   changes that are no typing, and [`SourceInputRules::apply_pending`] then checks the length
//!   of the text and the matched text at its place, as the C++ does.
//! * The edit is the C++'s order of edits in one edit block: the replacement inserted first, then
//!   the typed text removed ([`SourceInputRuleEdit`]).
//!
//! # Differences
//!
//! * Positions and counts are bytes (R5). The C++'s check that the document is as long as the
//!   rule saw counts UTF-16 units (`characterCount()`); here the text's bytes: an edit elsewhere
//!   that keeps the UTF-16 length but not the byte length ("a" → "ą" before the match) cancels the
//!   replacement here, where the C++ applies it.
//! * `removed` is the caller's count of the change: the C++ derives it from the document's
//!   lengths because Qt's `contentsChange` counts a change at the end with the last paragraph
//!   separator — plain text has no such separator.
//! * Lines are split at `\n` only: the host's plain text (`documentPlainText`) has its paragraph
//!   separators as `\n` and no `\r`, as a `QTextDocument`'s blocks.
//! * The rules are passed to each change (the C++ reads the host's `inputRules()`; no host: no
//!   rules).

use crate::inputrules::{InputRule, input_rule_match, source_input_rule_protected};

/// The replacement to make once the key's event is over: `[from, to)` holding `match`, in a text
/// of `length` bytes (what the rule saw).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pending {
    from: usize,
    to: usize,
    matched: String,
    replace: String,
    length: usize,
}

/// What [`SourceInputRules::apply_pending`] asks the host to do, as one step of the text's own
/// undo (one edit block): insert `replace` at `from`, then remove the typed text, now
/// `[from + replace.len(), to + replace.len())`. The order matters for `QTextDocument`'s undo: a
/// block that ends with a removal stays a step of its own, so the next typed text is another
/// step. The caret, after the typed text, follows both edits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceInputRuleEdit {
    /// Where the typed text that matched starts (bytes).
    pub from: usize,
    /// Where it ends (bytes, before the edit).
    pub to: usize,
    /// What it becomes.
    pub replace: String,
}

impl SourceInputRuleEdit {
    /// `text` with the edit made.
    pub fn applied(&self, text: &str) -> String {
        let mut out = text.to_owned();
        out.replace_range(self.from..self.to, &self.replace);
        out
    }
}

/// The state of source mode's input rules (see the module docs).
#[derive(Debug, Clone, Default)]
pub struct SourceInputRules {
    pending: Option<Pending>,
    /// The text's length (bytes) after the last change.
    length: usize,
    /// Key or input-method events being delivered to the text edit.
    typing: usize,
}

impl SourceInputRules {
    /// Watching `text`.
    pub fn new(text: &str) -> Self {
        SourceInputRules {
            pending: None,
            length: text.len(),
            typing: 0,
        }
    }

    /// Another document (`setDocument`): a pending replacement is dropped.
    pub fn set_document(&mut self, text: &str) {
        self.pending = None;
        self.length = text.len();
    }

    /// A key's event or an input method's commit is on its way to the text edit.
    pub fn begin_typing(&mut self) {
        self.typing += 1;
    }

    /// The event loop's next turn after [`SourceInputRules::begin_typing`]: that event is over.
    pub fn end_typing(&mut self) {
        self.typing = self.typing.saturating_sub(1);
    }

    /// An event is being delivered: a change now is typing.
    pub fn is_typing(&self) -> bool {
        self.typing > 0
    }

    /// A replacement waits for [`SourceInputRules::apply_pending`].
    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// The text changed to `text`: `removed` bytes at `position` replaced by `added` bytes. True
    /// when the change was typing that a rule matched outside code, math, comments, link targets
    /// and the frontmatter: a replacement is pending (call [`SourceInputRules::apply_pending`]
    /// after the key's event).
    pub fn changed(
        &mut self,
        text: &str,
        position: usize,
        removed: usize,
        added: usize,
        rules: &[InputRule],
    ) -> bool {
        self.length = text.len();
        if self.typing == 0 || removed != 0 || rules.is_empty() {
            return false;
        }
        // The match on the caret's line alone: what every keystroke costs.
        let cursor = position + added;
        // (Positions inside a character: no change of a real text gives them.)
        if !text.is_char_boundary(position) || !text.is_char_boundary(cursor.min(text.len())) {
            return false;
        }
        let line_start = text[..position].rfind('\n').map_or(0, |i| i + 1);
        let line_end = text[position..]
            .find('\n')
            .map_or(text.len(), |i| position + i);
        if cursor > line_end {
            return false; // past the line's text: a line break typed, no match
        }
        let line = &text[line_start..cursor];
        let Some(hit) = input_rule_match(line, line.len(), added, rules) else {
            return false;
        };
        // A rule matched: is the place code, math, a comment, a link's target or the frontmatter?
        // Only now the whole text.
        let from = line_start + hit.from;
        if source_input_rule_protected(text, from) {
            return false;
        }
        let to = line_start + hit.to;
        self.pending = Some(Pending {
            from,
            to,
            matched: text[from..to].to_owned(),
            replace: hit.replace,
            length: self.length,
        });
        true
    }

    /// The pending replacement, once the key's event is over: the edit to make, or `None` when
    /// none waits or the text (`text`, as it is now) is no longer what the rule saw. Either way
    /// nothing waits afterwards.
    pub fn apply_pending(&mut self, text: &str) -> Option<SourceInputRuleEdit> {
        let pending = self.pending.take()?;
        if text.len() != pending.length
            || text.get(pending.from..pending.to) != Some(&pending.matched)
        {
            return None;
        }
        Some(SourceInputRuleEdit {
            from: pending.from,
            to: pending.to,
            replace: pending.replace,
        })
    }
}

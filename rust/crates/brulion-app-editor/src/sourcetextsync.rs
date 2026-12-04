//! [`SourceTextSync`] — source mode's text editor and [`PageController::source_text`] kept in step
//! one edit at a time (`sourcetextsync.h`, its logic without the `QTextDocument`): each edit of
//! the editor's text is handed over as it happens ([`PageController::edit_source_text`]), O(edit)
//! instead of the whole text on every keystroke.
//!
//! Safety net: an edit the controller refuses or cannot place switches the rest of the session
//! back to handing over the whole text ([`PageController::set_source_text`]), and so does a change
//! of the controller's text while an edit was being handed over. After a pause in typing
//! ([`SourceTextSync::VERIFY_DELAY_MS`]: the owner's timer, [`SourceTextSync::fire_verify_timer`])
//! and before the controller saves the text or leaves source mode with it (the owner calls
//! [`SourceTextSync::verify`]; the C++: the controller's `sourceTextWanted`), the
//! controller's text is compared with the editor's once: a difference (none is known) is counted,
//! the editor's text taken, and the session hands over whole texts from then on.
//!
//! The [`ControllerEvent::SourceTextChanged`] events the controller records inside
//! [`SourceTextSync::contents_change`] and [`SourceTextSync::verify`] are the echoes of what the
//! sync handed over (the C++'s `pushing`): the owner loads the controller's text into the editor
//! only for the others (deactivating the sync while it does).
//!
//! # Differences
//!
//! * The editor's change comes as the byte offset, the removed byte count and the inserted text
//!   (in the editor's text, every line break "\n"): the C++'s bookkeeping of `QTextDocument`'s
//!   lengths (its last paragraph separator counted in a change that reaches the end) and its
//!   reading of the inserted text from the document are the editor's business.
//! * A difference found is counted, not logged (the crate has no logger).
//! * The C++ compares inside the controller's `sourceTextWanted`, which `save()` and leaving
//!   source mode emit before they take the text; here that signal is an event, recorded after
//!   them: the owner calls [`SourceTextSync::verify`] before it saves the page (its save timer,
//!   [`PageController::save`]) or leaves source mode.

use crate::controller::{ControllerEvent, PageController, SourceEditResult};

/// See the module docs.
#[derive(Debug, Default, Clone)]
pub struct SourceTextSync {
    active: bool,
    whole: bool,
    unverified: bool,
    verify_due: bool,
    edits: usize,
    whole_texts: usize,
    differences: usize,
}

/// The controller's [`ControllerEvent::SourceTextChanged`] events not taken yet.
fn source_text_changes(page: &PageController) -> usize {
    page.events()
        .iter()
        .filter(|e| matches!(e, ControllerEvent::SourceTextChanged))
        .count()
}

impl SourceTextSync {
    /// The controller's text is compared with the editor's this long after the last edit —
    /// before the autosave (the controller's default delay is 400 ms) writes it.
    pub const VERIFY_DELAY_MS: u32 = 250;

    pub fn new() -> Self {
        Self::default()
    }

    /// Edits are handed over only while active: off while the editor is filled from the
    /// controller.
    pub fn active(&self) -> bool {
        self.active
    }

    pub fn set_active(&mut self, active: bool) {
        if self.active == active {
            return;
        }
        self.active = active;
        // Switched off while the editor is filled from the controller, on once it holds that
        // text: nothing to compare until the next edit.
        self.restart();
    }

    /// Another editor text or controller: a new session (edits one by one, nothing to compare).
    pub fn restart(&mut self) {
        self.verify_due = false;
        self.whole = false;
        self.unverified = false;
    }

    /// The editor's text changed: `removed` bytes at `from` (of its text before the change)
    /// replaced by `inserted`; `document` is its whole text after the change (every line break
    /// "\n"), asked for only when the whole text is handed over.
    pub fn contents_change(
        &mut self,
        page: &mut PageController,
        from: usize,
        removed: usize,
        inserted: &str,
        document: impl FnOnce() -> String,
    ) {
        if !self.active {
            return;
        }
        if self.whole {
            self.push_whole(page, &document());
            return;
        }
        self.edits += 1;
        let before = source_text_changes(page);
        let result = page.edit_source_text(from, removed, inserted);
        let echoes = source_text_changes(page).saturating_sub(before);
        // An edit is echoed once (its own SourceTextChanged); another change of the controller's
        // text while it was handed over (a file changed on disk merged in by the save it started)
        // was not loaded into the editor: from now on the editor's whole text, as before.
        let expected = usize::from(result == SourceEditResult::Applied);
        if echoes != expected {
            self.whole = true;
            return;
        }
        match result {
            SourceEditResult::Applied => {
                self.unverified = true;
                self.verify_due = true;
            }
            SourceEditResult::Unchanged => {}
            // The editor keeps the refused edit (as with set_source_text): later edits hand over
            // the whole text, refused again while the page stays read-only.
            SourceEditResult::Refused => self.whole = true,
            SourceEditResult::Unfit => {
                self.whole = true;
                self.push_whole(page, &document());
            }
        }
    }

    fn push_whole(&mut self, page: &mut PageController, text: &str) {
        self.whole_texts += 1;
        page.set_source_text(text);
    }

    /// The comparison is due when the owner's timer of [`Self::VERIFY_DELAY_MS`] fires (started
    /// again by every edit handed over).
    pub fn verify_timer_active(&self) -> bool {
        self.verify_due
    }

    /// The verify timer fired: [`Self::verify`] with the editor's text.
    pub fn fire_verify_timer(&mut self, page: &mut PageController, document: &str) {
        if self.verify_due {
            self.verify(page, document);
        }
    }

    /// If an edit came since the last comparison: compare the controller's text with the
    /// editor's `document` now (the timer and the controller's `SourceTextWanted` do this; a
    /// difference is counted and repaired).
    pub fn verify(&mut self, page: &mut PageController, document: &str) {
        self.verify_due = false;
        if !std::mem::take(&mut self.unverified)
            || self.whole
            || !self.active
            || !page.source_mode()
        {
            return;
        }
        if crate::blocktext::shown_text(&page.source_text()) == document {
            return;
        }
        self.differences += 1;
        self.whole = true;
        self.push_whole(page, document);
    }

    /// Edits handed over one by one.
    pub fn edits(&self) -> usize {
        self.edits
    }

    /// Whole texts handed over.
    pub fn whole_texts(&self) -> usize {
        self.whole_texts
    }

    /// Differences found by [`Self::verify`].
    pub fn differences(&self) -> usize {
        self.differences
    }

    /// True once the session hands over whole texts (after a refused or misplaced edit).
    pub fn hands_over_whole_text(&self) -> bool {
        self.whole
    }
}

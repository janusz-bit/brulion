//! `tst_editor_sourceinputrules.cpp` through the state machine: the test's `FakeTextEdit` (a key's
//! text inserted at its caret while the key's event is delivered) is the `Fixture` here — the
//! event's start and end are `begin_typing`/`end_typing`, the queued replacement
//! `apply_pending` after them. Ported: 10 of the 11 functions with all their checks of the text
//! and the caret; `aRealTextEdit` needs QtQuick's `TextEdit` (the host's). The undo checks
//! (`doc.undo()`, one undo bringing the typed text back) are `QTextDocument`'s own undo of the
//! edit block the host makes: here the text the replacement replaced (what that undo returns to)
//! and the edit's order are checked.

use brulion_app_editor::inputrules::InputRule;
use brulion_app_editor::sourceinputrules::{SourceInputRuleEdit, SourceInputRules};

struct Fixture {
    text: String,
    /// The caret (bytes), as a TextEdit keeps it: moved by others' edits.
    caret: usize,
    rules: Vec<InputRule>,
    watch: SourceInputRules,
    /// The text before each replacement: what one undo of it brings back.
    before_replacements: Vec<String>,
}

impl Fixture {
    fn new(text: &str) -> Self {
        Fixture {
            text: text.to_owned(),
            caret: text.len(),
            rules: vec![
                InputRule::new("->", "→"),
                InputRule::new("-->", "⟶"),
                InputRule::word("zolw", "żółw"),
            ],
            watch: SourceInputRules::new(text),
            before_replacements: Vec::new(),
        }
    }

    /// An edit of the text at the caret (the key's text, or code's edit there).
    fn insert(&mut self, s: &str) {
        let at = self.caret;
        self.text.insert_str(at, s);
        self.caret += s.len();
        self.watch.changed(&self.text, at, 0, s.len(), &self.rules);
    }

    /// An edit by code at the end of the text (not at the caret, which follows only when there).
    fn insert_at_end(&mut self, s: &str) {
        let at = self.text.len();
        self.text.push_str(s);
        if self.caret == at {
            self.caret += s.len();
        }
        self.watch.changed(&self.text, at, 0, s.len(), &self.rules);
    }

    /// The key's event delivered with `text` (or an input method's commit).
    fn key(&mut self, s: &str) {
        self.watch.begin_typing();
        self.insert(s);
    }

    /// The event loop's next turn: the typing's end, then the queued replacement.
    fn process_events(&mut self) {
        while self.watch.is_typing() {
            self.watch.end_typing();
        }
        if let Some(edit) = self.watch.apply_pending(&self.text) {
            self.apply(&edit);
        }
    }

    fn apply(&mut self, edit: &SourceInputRuleEdit) {
        self.before_replacements.push(self.text.clone());
        // The replacement first, then the typed text out; the caret after the typed text
        // follows both.
        let added = edit.replace.len();
        self.text.insert_str(edit.from, &edit.replace);
        if self.caret >= edit.from {
            self.caret += added;
        }
        let removed = edit.from + added..edit.to + added;
        self.text.replace_range(removed.clone(), "");
        if self.caret >= removed.end {
            self.caret -= removed.len();
        } else if self.caret > removed.start {
            self.caret = removed.start;
        }
    }

    /// Types `s` one key at a time, each key's event followed by the event loop's turn.
    fn type_text(&mut self, s: &str) {
        for c in s.chars() {
            self.key(c.encode_utf8(&mut [0; 4]));
            self.process_events();
        }
    }
}

#[test]
fn typing_replaces_and_undo_brings_the_typed_text_back() {
    let mut f = Fixture::new("# Notatka\n\n- Dom ");
    f.type_text("->");
    assert_eq!(f.text, "# Notatka\n\n- Dom →");
    // One undo: the typed text back.
    assert_eq!(f.before_replacements, ["# Notatka\n\n- Dom ->"]);
}

#[test]
fn typing_after_the_replacement_is_a_step_of_its_own() {
    let mut f = Fixture::new("a ");
    f.type_text("-> b");
    assert_eq!(f.text, "a → b");
    assert_eq!(f.before_replacements, ["a ->"]);
}

#[test]
fn the_longest_wins_and_the_caret_follows() {
    let mut f = Fixture::new("x ");
    f.type_text("--> y");
    // At ">" both "->" and "-->" end at the caret: the longer one replaces.
    assert_eq!(f.text, "x ⟶ y");
    assert_eq!(f.caret, f.text.len());
}

#[test]
fn whole_word_keeps_the_character_typed() {
    let mut f = Fixture::new("Mój ");
    f.type_text("zolw jest");
    assert_eq!(f.text, "Mój żółw jest");
    let mut inside = Fixture::new("Mój ");
    inside.type_text("zolwik ");
    assert_eq!(inside.text, "Mój zolwik ");
}

#[test]
fn never_in_code_math_the_frontmatter_or_a_comment() {
    let mut fence = Fixture::new("Tekst\n\n```luau\nprint(1 ");
    fence.type_text("->");
    assert_eq!(fence.text, "Tekst\n\n```luau\nprint(1 ->");

    let mut front = Fixture::new("---\ntytuł: a\n---\nTreść\n");
    front.caret = "---\ntytuł: a".len(); // after "tytuł: a" (UTF-16 12, bytes 13)
    front.type_text(" ->");
    assert_eq!(front.text, "---\ntytuł: a ->\n---\nTreść\n");

    let mut span = Fixture::new("Akapit `kod\ndalej ");
    span.type_text("->");
    assert_eq!(span.text, "Akapit `kod\ndalej ->");

    let mut after = Fixture::new("```\nkod\n```\nza nim ");
    after.type_text("->");
    assert_eq!(after.text, "```\nkod\n```\nza nim →");
}

#[test]
fn never_on_a_paste_or_an_edit_of_code() {
    let mut paste = Fixture::new("a ");
    paste.key("b ->"); // more typed at once than the match
    paste.process_events();
    assert_eq!(paste.text, "a b ->");

    // An edit no key made (find and replace, a spelling correction, the toolbar's insert).
    let mut code = Fixture::new("a -");
    code.insert_at_end(">");
    code.process_events();
    assert_eq!(code.text, "a ->");
}

#[test]
fn typing_ends_with_its_event() {
    // Keys typed earlier: a later edit by code (another turn of the event loop) is no typing.
    let mut f = Fixture::new("a ");
    f.type_text("x -");
    f.insert_at_end(">");
    f.process_events();
    assert_eq!(f.text, "a x ->");
    // Nor is an edit while another kind of event reaches the TextEdit (no begin_typing for it).
    let mut other = Fixture::new("a -");
    other.insert(">");
    other.process_events();
    assert_eq!(other.text, "a ->");
}

#[test]
fn another_document_drops_a_pending_replacement() {
    let mut f = Fixture::new("a -");
    let second = "ą ->"; // as long as the first in UTF-16, "->" where the rule saw it
    f.key(">"); // a replacement pending in the first …
    assert!(f.watch.has_pending());
    f.watch.set_document(second); // … which is no longer watched
    f.process_events();
    assert_eq!(f.text, "a ->");
    assert_eq!(f.watch.apply_pending(second), None);
}

#[test]
fn an_input_methods_commit_is_typing() {
    let mut f = Fixture::new("a -");
    f.key(">"); // (the commit string, delivered as the key's text is)
    f.process_events();
    assert_eq!(f.text, "a →");
}

#[test]
fn text_changed_before_the_replacement_is_left_alone() {
    // The replacement comes after the key's event: an edit in between (the text no longer what the
    // rule saw) cancels it.
    let mut f = Fixture::new("a -");
    f.key(">");
    f.watch.end_typing();
    f.insert_at_end("!");
    f.process_events();
    assert_eq!(f.text, "a ->!");
}

#[test]
fn no_rules_no_host_nothing() {
    let mut f = Fixture::new("a ");
    f.rules.clear();
    f.type_text("->");
    assert_eq!(f.text, "a ->");
}

// ---- the state machine's own edges --------------------------------------------------------------

#[test]
fn the_edit_inserts_first_then_removes_the_typed_text() {
    let mut w = SourceInputRules::new("Pół -");
    let rules = [InputRule::new("->", "→")];
    w.begin_typing();
    assert!(w.changed("Pół ->", 7, 0, 1, &rules));
    w.end_typing();
    let edit = w.apply_pending("Pół ->").unwrap();
    assert_eq!(
        edit,
        SourceInputRuleEdit {
            from: 6,
            to: 8,
            replace: "→".into()
        }
    );
    assert_eq!(edit.applied("Pół ->"), "Pół →");
    assert!(!w.has_pending()); // taken
    assert_eq!(w.apply_pending("Pół ->"), None);
}

#[test]
fn a_removal_or_a_line_break_fires_nothing() {
    let rules = [InputRule::new("->", "→")];
    let mut w = SourceInputRules::new("a ->x");
    w.begin_typing();
    assert!(!w.changed("a ->", 4, 1, 0, &rules)); // a deletion leaving "->" before the caret
    assert!(!w.changed("a ->\n", 4, 0, 1, &rules)); // a line break typed
    assert!(!w.changed("a ->\nb", 4, 0, 2, &rules));
    assert!(!w.has_pending());
}

#[test]
fn the_length_check_counts_bytes() {
    // An edit elsewhere that keeps the UTF-16 length but not the bytes ("a" → "ą"): the C++
    // applies the replacement (its positions are still right in UTF-16 units), here it is dropped
    // (the byte positions moved).
    let rules = [InputRule::new("->", "→")];
    let mut w = SourceInputRules::new("a -");
    w.begin_typing();
    assert!(w.changed("a ->", 3, 0, 1, &rules));
    w.end_typing();
    assert!(!w.changed("ą ->", 0, 1, 1, &rules));
    assert_eq!(w.apply_pending("ą ->"), None);
}

#[test]
fn typing_counts_nested_events() {
    let mut w = SourceInputRules::default();
    w.end_typing(); // never below 0
    assert!(!w.is_typing());
    w.begin_typing();
    w.begin_typing();
    w.end_typing();
    assert!(w.is_typing());
    w.end_typing();
    assert!(!w.is_typing());
}

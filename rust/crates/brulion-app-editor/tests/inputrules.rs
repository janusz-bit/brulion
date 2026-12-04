//! `tst_editor_inputrules.cpp`'s pure functions with every row: `hits` (46 rows),
//! `caretInTheMiddle`, `laterRuleWinsATie`, `emptyReplacementRemovesTheMatch`, `matchIgnoresProtection`,
//! `aLongerRuleDeclaredFirstStillWins`, `sourceProtected` (30 rows) — 7 of the file's 14. The other
//! seven (`typingReplacesAndUndoBringsTheTextBack`, `typingAfterTheReplacementIsAStepOfItsOwn`,
//! `wordRuleKeepsTheCharacterTyped`, `headingsAndParagraphs`, `notInCodeOrWhenDeleting`,
//! `noRulesNoChange`, `tagsTintTheirBlocks`) drive `PageController` and wait for its port; what of
//! them is the rules' logic (the hit on each keystroke) is in `controller_typing_logic` below.
//! Positions are bytes: the C++'s UTF-16 positions of these rows are ASCII, the same numbers.

use brulion_app_editor::inputrules::{
    InputRule, InputRuleHit, input_rule_hit, input_rule_match, input_rule_protected,
    source_input_rule_protected,
};

fn rules() -> Vec<InputRule> {
    vec![
        InputRule::new("->", "→"),
        InputRule::new("<-", "←"),
        InputRule::new("-->", "⟶"),
        InputRule::new("(c)", "©"),
        InputRule::word("teh", "the"),
        InputRule::word("zolw", "żółw"),
        InputRule::new("ż>", "ż→"),
    ]
}

fn hit(from: usize, to: usize, replace: &str) -> Option<InputRuleHit> {
    Some(InputRuleHit {
        from,
        to,
        replace: replace.to_owned(),
    })
}

#[test]
fn hits() {
    // (name, text, typed in UTF-16 units — every row's typed text is ASCII or the whole text, so
    // the same in bytes but for "a match with a Polish letter", typed 1 = ">" —, expected; "" =
    // nothing fires)
    let rows: &[(&str, &str, usize, &str)] = &[
        ("arrow", "a ->", 1, "a →"),
        ("arrow at the start", "->", 1, "→"),
        (
            "left arrow, Polish text",
            "zażółć gęślą <-",
            1,
            "zażółć gęślą ←",
        ),
        ("the longest match wins", "x -->", 1, "x ⟶"),
        ("three characters", "(c)", 1, "©"),
        ("a match with a Polish letter", "ż>", 1, "ż→"),
        ("nothing typed", "a ->", 0, ""),
        ("a paste: more than the match", "a ->", 3, ""),
        ("the match typed at once", "a ->", 2, "a →"),
        ("no match", "a -", 1, ""),
        // Whole words.
        ("word: a space after it", "teh ", 1, "the "),
        ("word: punctuation after it", "o teh,", 1, "o the,"),
        ("word: Polish replacement", "mój zolw.", 1, "mój żółw."),
        ("word: not yet ended", "teh", 1, ""),
        ("word: a letter after it", "tehx", 1, ""),
        ("word: a Polish letter after it", "tehą", 1, ""),
        ("word: inside a word", "xteh ", 1, ""),
        ("word: after a Polish letter", "żteh ", 1, ""),
        ("word: after a digit", "2teh ", 1, ""),
        ("word: committed with its space", "teh ", 4, "the "),
        ("word: more than the word", " teh ", 5, ""),
        // Code.
        ("open code span", "`a ->", 1, ""),
        ("open double code span", "``a ` ->", 1, ""),
        ("after a closed code span", "`kod` ->", 1, "`kod` →"),
        ("escaped backtick", "\\` ->", 1, "\\` →"),
        ("fenced code in the text", "tekst\n```\nx ->", 1, ""),
        ("on the fence line", "```js ->", 1, ""),
        (
            "after a closed fence",
            "```\nx\n```\nżółw ->",
            1,
            "```\nx\n```\nżółw →",
        ),
        (
            "a code span ends at a blank line",
            "`a\n\nb ->",
            1,
            "`a\n\nb →",
        ),
        // Math.
        ("open formula", "$x ->", 1, ""),
        ("closed formula before", "$x$ ->", 1, "$x$ →"),
        ("display formula lines", "$$\na ->", 1, ""),
        ("open display formula", "$$a ->", 1, ""),
        ("money is no formula", "5 $ i 10 $ ->", 1, "5 $ i 10 $ →"),
        // Comments, links, URLs.
        ("comment", "%%uwaga ->", 1, ""),
        ("after a comment", "%%uwaga%% ->", 1, "%%uwaga%% →"),
        ("wiki link target", "[[Strona ->", 1, ""),
        ("embed target", "![[Plik ->", 1, ""),
        ("after a wiki link", "[[Strona]] ->", 1, "[[Strona]] →"),
        ("Markdown link destination", "[tekst](plik ->", 1, ""),
        ("Markdown link text", "[tekst ->", 1, "[tekst →"),
        ("after a Markdown link", "[a](b) ->", 1, "[a](b) →"),
        ("URL", "https://example.com/a->", 1, ""),
        ("www", "www.example.com/a->", 1, ""),
        (
            "after a URL",
            "https://example.com ->",
            1,
            "https://example.com →",
        ),
        ("a wiki link in code opens nothing", "`[[` ->", 1, "`[[` →"),
    ];
    let rules = rules();
    for &(name, text, typed, expected) in rows {
        let found = input_rule_hit(text, text.len(), typed, &rules);
        if expected.is_empty() {
            assert_eq!(found, None, "{name}");
            continue;
        }
        let found = found.unwrap_or_else(|| panic!("{name}: no hit"));
        let replaced = format!(
            "{}{}{}",
            &text[..found.from],
            found.replace,
            &text[found.to..]
        );
        assert_eq!(replaced, expected, "{name}");
    }
}

#[test]
fn caret_in_the_middle() {
    let rules = rules();
    // Typed before other text: the rule looks at the text before the caret only.
    assert_eq!(input_rule_hit("a -> b", 4, 1, &rules), hit(2, 4, "→"));
    // Inside a closed code span, typed in its middle.
    assert_eq!(input_rule_hit("`a -> b`", 5, 1, &rules), None);
    // Inside a closed formula.
    assert_eq!(input_rule_hit("$a -> b$", 5, 1, &rules), None);
    // Out of range, no rules.
    assert_eq!(input_rule_hit("->", 3, 1, &rules), None);
    assert_eq!(input_rule_hit("->", 2, 1, &[]), None);
}

#[test]
fn later_rule_wins_a_tie() {
    let rules = [InputRule::new("->", "→"), InputRule::new("->", "⇒")];
    assert_eq!(input_rule_hit("->", 2, 1, &rules).unwrap().replace, "⇒");
    let other = [InputRule::new("->", "⇒"), InputRule::new("->", "→")];
    assert_eq!(input_rule_hit("->", 2, 1, &other).unwrap().replace, "→");
}

#[test]
fn empty_replacement_removes_the_match() {
    let rules = [InputRule::new("!!", "")];
    assert_eq!(input_rule_hit("tak!!", 5, 1, &rules), hit(3, 5, ""));
}

#[test]
fn match_ignores_protection() {
    // The match alone: source mode finds it on the caret's line, then asks the whole text.
    let rules = [InputRule::new("->", "→"), InputRule::word("zolw", "żółw")];
    assert_eq!(input_rule_match("`a ->", 5, 1, &rules), hit(3, 5, "→"));
    assert_eq!(input_rule_hit("`a ->", 5, 1, &rules), None);
    // ("mój zolw ": UTF-16 9 → bytes 10; the hit {4, 8} → {5, 9}.)
    assert_eq!(
        input_rule_match("mój zolw ", 10, 1, &rules),
        hit(5, 9, "żółw")
    );
    assert_eq!(input_rule_match("a -", 3, 1, &rules), None);
    assert_eq!(input_rule_match("a ->", 4, 3, &rules), None); // more typed than the match: a paste
}

#[test]
fn a_longer_rule_declared_first_still_wins() {
    // The rules are tried from the last declared: a shorter one found first does not hide a longer
    // one declared before it.
    let rules = [InputRule::new("-->", "⟶"), InputRule::new("->", "→")];
    assert_eq!(input_rule_hit("a -->", 5, 1, &rules), hit(2, 5, "⟶"));
}

#[test]
fn source_protected() {
    // The whole source; "‸" marks where a rule would start replacing, just typed.
    let rows: &[(&str, &str, bool)] = &[
        ("a paragraph", "Akapit ‸", false),
        ("a list item", "# Nagłówek\n\n- [ ] zadanie ‸\n", false),
        ("a heading", "## Zażółć ‸", false),
        ("in the frontmatter", "---\ntytuł: a ‸\n---\nTreść\n", true),
        (
            "after the frontmatter",
            "---\ntytuł: a\n---\nTreść ‸",
            false,
        ),
        (
            "the body's first character",
            "---\ntytuł: a\n---\n‸->",
            false,
        ),
        (
            "the frontmatter's last character",
            "---\ntytuł: a‸\n---\n",
            true,
        ),
        (
            "frontmatter never closed: text",
            "---\ntytuł: a ‸\nTreść\n",
            false,
        ),
        (
            "a fence lines above",
            "Tekst\n\n```luau\nlocal x = 1\nprint(x ‸)\n```\n",
            true,
        ),
        ("after a closed fence", "```\nkod\n```\nza nim ‸", false),
        ("a code span over two lines", "Akapit `kod\ndalej ‸", true),
        (
            "a code span cut by a blank line",
            "Akapit `kod\n\nnowy ‸",
            false,
        ),
        ("a display formula", "$$\nx = ‸\n$$\n", true),
        // A code span ends where a Markdown block does: the next list item, a heading, a quote.
        (
            "a code span open in the item above",
            "- Strzałka `a->\n- Zwykły blok ‸\n",
            false,
        ),
        ("a numbered item after it", "1. `kod\n2. dalej ‸", false),
        ("a heading after it", "Tekst `kod\n## Nagłówek ‸", false),
        ("a quote after it", "Tekst `kod\n> cytat ‸", false),
        ("open in the same item", "- `kod ‸\n- dalej\n", true),
        (
            "after a closed display formula",
            "$$\nx\n$$\npo nim ‸",
            false,
        ),
        (
            "a display formula with a blank line",
            "$$\n\nx = ‸\n$$\n",
            true,
        ),
        ("a tilde fence lines above", "~~~\nkod ‸\n~~~\n", true),
        (
            "a fence after a first empty line",
            "\n~~~\nkod ‸\n~~~\n",
            true,
        ),
        ("a backslash at the caret", "Akapit \\‸", false),
        ("a percent sign at the caret", "Akapit %‸", false),
        ("a backtick at the caret", "Akapit `‸", true),
        (
            "a backtick in a closed comment",
            "a %% x ` y %% dalej ‸",
            false,
        ),
        ("a link destination from the start", "](cel ‸", true),
        ("the very start", "‸`kod` dalej", false),
        ("a one-letter code span closed", "`a` dalej ‸", false),
        ("right after a formula's opening $", "$‸x$ dalej", true),
    ];
    for &(name, marked, expected) in rows {
        let at = marked.find('‸').unwrap();
        let text = marked.replacen('‸', "", 1);
        assert_eq!(source_input_rule_protected(&text, at), expected, "{name}");
    }
}

/// The controller's typing tests (`typingReplacesAndUndoBringsTheTextBack`,
/// `typingAfterTheReplacementIsAStepOfItsOwn`, `wordRuleKeepsTheCharacterTyped`,
/// `headingsAndParagraphs`, `notInCodeOrWhenDeleting`): each keystroke's text through the rules as
/// `PageController::setEditText` hands it (a block's edit text, the caret at its end, one
/// character typed) — the replacements they expect; the undo steps are the controller's.
#[test]
fn controller_typing_logic() {
    let rules = rules();
    /// Types `typed` at the end of `text` one character at a time, each hit replaced.
    fn type_into(text: &str, typed: &str, rules: &[InputRule]) -> String {
        let mut text = text.to_owned();
        for c in typed.chars() {
            text.push(c);
            if let Some(h) = input_rule_hit(&text, text.len(), c.len_utf8(), rules) {
                text.replace_range(h.from..h.to, &h.replace);
            }
        }
        text
    }
    assert_eq!(type_into("zadanie", " ->", &rules), "zadanie →");
    assert_eq!(type_into("a", " -> zażółć", &rules), "a → zażółć");
    assert_eq!(type_into("Mój", " zolw teh.", &rules), "Mój żółw the.");
    assert_eq!(type_into("Tytuł", " ->", &rules), "Tytuł →");
    assert_eq!(type_into("Akapit", " <-", &rules), "Akapit ←");
    // A code block's text stays code (its edit text is the fence's body: the controller does not
    // ask the rules in a code block); an open code span in a list item.
    assert_eq!(type_into("`x", " ->", &rules), "`x ->");
    // Typed on after an undo ("a ->" back): " b" fires nothing.
    assert_eq!(type_into("a ->", " b", &rules), "a -> b");
    // A deletion that leaves "->" before the caret: nothing typed, nothing replaced.
    assert_eq!(input_rule_hit("y ->", 4, 0, &rules), None);
    // No rules: no change.
    assert_eq!(type_into("a", " ->", &[]), "a ->");
}

// ---- the places where the UTF-16 count and bytes part ------------------------------------------

#[test]
fn longest_counts_utf16_units() {
    // A whole-word rule "ąb" (2 units, 3 bytes) and "b," (2 units, 2 bytes), both ending at the
    // caret's ",": a tie in UTF-16 units, so the rule declared last wins (in bytes "ąb" would be
    // the longer).
    let rules = [InputRule::word("ąb", "X"), InputRule::new("b,", "Y")];
    assert_eq!(input_rule_hit("ąb,", 4, 1, &rules), hit(2, 4, "Y"));
    let rules = [InputRule::new("b,", "Y"), InputRule::word("ąb", "X")];
    assert_eq!(input_rule_hit("ąb,", 4, 1, &rules), hit(0, 3, "X"));
}

#[test]
fn positions_inside_a_character() {
    let rules = rules();
    // A caret inside "ż" matches nothing; a place inside it reads as its start.
    assert_eq!(input_rule_hit("ż>", 1, 1, &rules), None);
    assert_eq!(input_rule_protected("`ż", 2), input_rule_protected("`ż", 1));
    // Past the end: the end.
    assert!(input_rule_protected("`kod", 99));
}

#[test]
fn block_starts_as_the_regular_expression() {
    // A code span open on the line above ends at a line that starts a block.
    let rows: &[(&str, bool)] = &[
        ("- a", false),
        ("-", false),
        ("-\r", true), // `$` is not before "\r"
        ("-x", true),
        ("+\ta", false),
        ("* a", false),
        ("123456789. a", false),
        ("1234567890. a", true), // more than nine digits
        ("12) a", false),
        ("12a", true),
        ("٣. a", true), // `\d` is ASCII
        ("###### a", false),
        ("####### a", true),
        ("#a", true),
        (">x", false),
        ("  \t> x", false),
    ];
    for &(line, protected) in rows {
        let text = format!("Tekst `kod\n{line} ");
        assert_eq!(
            input_rule_protected(&text, text.len()),
            protected,
            "{line:?}"
        );
    }
}

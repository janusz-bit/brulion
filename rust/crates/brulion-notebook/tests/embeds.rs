//! `tst_notebook_embeds`: a block placed right after the block that embeds an attachment — the PDF
//! viewer's "Draw on this page" puts the new drawing under the PDF it was drawn on, in a note no
//! editor has open. Outlines (nested, spaces, other markers, ordered lists), document-mode
//! paragraphs, CRLF, a missing final newline, frontmatter, stale line hints, two embeds, fragments
//! and percent-encoded destinations, and embeds that do not count (code, frontmatter, links,
//! malformed ones).

use brulion_notebook::{insert_block_after_embed, insert_block_before_embed};

struct Row {
    name: &'static str,
    content: &'static str,
    hint: i64,
    pdf: &'static str,
    body: &'static str,
    expected: &'static str,
    line: usize,
    after_embed: bool,
}

const DRAWING: &str = "![[wykład s. 2.svg]]";
const TWO: &str = "- ![[w.pdf]] pierwszy\n- a\n- b\n- c\n- ![[w.pdf]] drugi\n- d\n";

#[allow(clippy::too_many_arguments)]
fn row(
    name: &'static str,
    content: &'static str,
    hint: i64,
    pdf: &'static str,
    body: &'static str,
    expected: &'static str,
    line: usize,
    after_embed: bool,
) -> Row {
    Row {
        name,
        content,
        hint,
        pdf,
        body,
        expected,
        line,
        after_embed,
    }
}

#[test]
fn insert_block_after_embed_rows() {
    let rows = vec![
        row(
            "outline",
            "- Wykład ![[Fizyka – wykład 3.pdf]]\n- Dalej\n",
            0,
            "Fizyka – wykład 3.pdf",
            "![[Fizyka – wykład 3 s. 4.svg]]",
            "- Wykład ![[Fizyka – wykład 3.pdf]]\n- ![[Fizyka – wykład 3 s. 4.svg]]\n- Dalej\n",
            1,
            true,
        ),
        row(
            "nested with tabs",
            "- Przedmiot\n\t- Slajdy ![[wykład.pdf]]\n- Inny\n",
            1,
            "wykład.pdf",
            DRAWING,
            "- Przedmiot\n\t- Slajdy ![[wykład.pdf]]\n\t- ![[wykład s. 2.svg]]\n- Inny\n",
            2,
            true,
        ),
        row(
            "spaces and stars",
            "* Temat\n  * Slajdy ![[wykład.pdf]]\n* Inny\n",
            1,
            "wykład.pdf",
            DRAWING,
            "* Temat\n  * Slajdy ![[wykład.pdf]]\n  * ![[wykład s. 2.svg]]\n* Inny\n",
            2,
            true,
        ),
        row(
            "after the item's children",
            "- Slajdy ![[wykład.pdf]]\n\t- uwaga\n- Inny\n",
            0,
            "wykład.pdf",
            DRAWING,
            "- Slajdy ![[wykład.pdf]]\n\t- uwaga\n- ![[wykład s. 2.svg]]\n- Inny\n",
            2,
            true,
        ),
        // The later items are numbered on, as the editor's Enter does.
        row(
            "ordered list",
            "1. ![[a.pdf]]\n2. Dalej\n",
            0,
            "a.pdf",
            DRAWING,
            "1. ![[a.pdf]]\n2. ![[wykład s. 2.svg]]\n3. Dalej\n",
            1,
            true,
        ),
        row(
            "document paragraphs",
            "Slajdy:\n\n![[wykład.pdf]]\n\nKoniec\n",
            2,
            "wykład.pdf",
            DRAWING,
            "Slajdy:\n\n![[wykład.pdf]]\n\n![[wykład s. 2.svg]]\n\nKoniec\n",
            4,
            true,
        ),
        row(
            "CRLF",
            "- A ![[w.pdf]]\r\n- B\r\n",
            0,
            "w.pdf",
            DRAWING,
            "- A ![[w.pdf]]\r\n- ![[wykład s. 2.svg]]\r\n- B\r\n",
            1,
            true,
        ),
        row(
            "no final newline",
            "- A ![[w.pdf]]",
            0,
            "w.pdf",
            DRAWING,
            "- A ![[w.pdf]]\n- ![[wykład s. 2.svg]]",
            1,
            true,
        ),
        row(
            "frontmatter",
            "---\ntytuł: Wykład\n---\n- ![[w.pdf]]\n",
            3,
            "w.pdf",
            DRAWING,
            "---\ntytuł: Wykład\n---\n- ![[w.pdf]]\n- ![[wykład s. 2.svg]]\n",
            4,
            true,
        ),
        row(
            "stale hint",
            "- Nowy\n- Drugi\n- Slajdy ![[w.pdf]]\n",
            0,
            "w.pdf",
            DRAWING,
            "- Nowy\n- Drugi\n- Slajdy ![[w.pdf]]\n- ![[wykład s. 2.svg]]\n",
            3,
            true,
        ),
        row(
            "no hint",
            "- Nowy\n- Slajdy ![[w.pdf]]\n",
            -1,
            "w.pdf",
            DRAWING,
            "- Nowy\n- Slajdy ![[w.pdf]]\n- ![[wykład s. 2.svg]]\n",
            2,
            true,
        ),
        row(
            "two embeds, the nearer",
            TWO,
            3,
            "w.pdf",
            DRAWING,
            "- ![[w.pdf]] pierwszy\n- a\n- b\n- c\n- ![[w.pdf]] drugi\n- ![[wykład s. 2.svg]]\n- d\n",
            5,
            true,
        ),
        row(
            "two embeds, a tie: the earlier",
            TWO,
            2,
            "w.pdf",
            DRAWING,
            "- ![[w.pdf]] pierwszy\n- ![[wykład s. 2.svg]]\n- a\n- b\n- c\n- ![[w.pdf]] drugi\n- d\n",
            1,
            true,
        ),
        row(
            "page fragment",
            "- ![[wykład.pdf#page=3]]\n",
            0,
            "wykład.pdf",
            DRAWING,
            "- ![[wykład.pdf#page=3]]\n- ![[wykład s. 2.svg]]\n",
            1,
            true,
        ),
        row(
            "percent-encoded Markdown picture",
            "- ![slajd](assets/wyk%C5%82ad.pdf)\n",
            0,
            "wykład.pdf",
            DRAWING,
            "- ![slajd](assets/wyk%C5%82ad.pdf)\n- ![[wykład s. 2.svg]]\n",
            1,
            true,
        ),
        row(
            "Polish name, a body with | and #",
            "- Źródła ![[Ćwiczenia – źródła ąę.pdf]]\n",
            0,
            "Ćwiczenia – źródła ąę.pdf",
            "![[Ćwiczenia – źródła ąę s. 2.svg|szkic #1]]",
            "- Źródła ![[Ćwiczenia – źródła ąę.pdf]]\n- ![[Ćwiczenia – źródła ąę s. 2.svg|szkic #1]]\n",
            1,
            true,
        ),
        row(
            "in a quote",
            "> Slajdy ![[w.pdf]]\n\nKoniec\n",
            0,
            "w.pdf",
            DRAWING,
            "> Slajdy ![[w.pdf]]\n\n![[wykład s. 2.svg]]\n\nKoniec\n",
            2,
            true,
        ),
        // Appended: no block embeds it (any more).
        row(
            "empty note",
            "",
            0,
            "w.pdf",
            DRAWING,
            "- ![[wykład s. 2.svg]]\n",
            0,
            false,
        ),
        row(
            "only a heading",
            "# Wykład\n",
            0,
            "w.pdf",
            DRAWING,
            "# Wykład\n![[wykład s. 2.svg]]\n",
            1,
            false,
        ),
        row(
            "in a code block",
            "```\n![[w.pdf]]\n```\n- Inny\n",
            1,
            "w.pdf",
            DRAWING,
            "```\n![[w.pdf]]\n```\n- Inny\n- ![[wykład s. 2.svg]]\n",
            4,
            false,
        ),
        row(
            "in inline code",
            "Tekst `![[w.pdf]]`\n",
            0,
            "w.pdf",
            DRAWING,
            "Tekst `![[w.pdf]]`\n\n![[wykład s. 2.svg]]\n",
            2,
            false,
        ),
        row(
            "in the frontmatter",
            "---\nobraz: \"![[w.pdf]]\"\n---\nTekst\n",
            1,
            "w.pdf",
            DRAWING,
            "---\nobraz: \"![[w.pdf]]\"\n---\nTekst\n\n![[wykład s. 2.svg]]\n",
            5,
            false,
        ),
        row(
            "a link, not an embed",
            "- [[w.pdf]]\n",
            0,
            "w.pdf",
            DRAWING,
            "- [[w.pdf]]\n- ![[wykład s. 2.svg]]\n",
            1,
            false,
        ),
        row(
            "unclosed embed",
            "- ![[wykład.pdf\n- B\n",
            0,
            "wykład.pdf",
            DRAWING,
            "- ![[wykład.pdf\n- B\n- ![[wykład s. 2.svg]]\n",
            2,
            false,
        ),
        row(
            "another PDF",
            "- ![[inny.pdf]]\n",
            0,
            "wykład.pdf",
            DRAWING,
            "- ![[inny.pdf]]\n- ![[wykład s. 2.svg]]\n",
            1,
            false,
        ),
        row(
            "hint far beyond the end",
            "Tekst\n",
            999,
            "w.pdf",
            DRAWING,
            "Tekst\n\n![[wykład s. 2.svg]]\n",
            2,
            false,
        ),
    ];
    for r in rows {
        let in_folder = format!("/{}", r.pdf);
        let embeds_it = |target: &str| target == r.pdf || target.ends_with(&in_folder);
        let out = insert_block_after_embed(r.content, r.hint, Some(&embeds_it), r.body);
        assert_eq!(out.content, r.expected, "{}", r.name);
        assert_eq!(out.line, Some(r.line), "{}", r.name);
        assert_eq!(out.after_embed, r.after_embed, "{}", r.name);
        // The inserted block is on that line.
        let lines: Vec<&str> = out.content.split('\n').collect();
        assert!(r.line < lines.len(), "{}", r.name);
        assert!(
            lines[r.line].contains(r.body),
            "{}: {}",
            r.name,
            lines[r.line]
        );
    }
}

#[test]
fn insert_block_before_embed_rows() {
    // (name, content, hint, expected, line, after_embed)
    let rows: Vec<(&str, &str, i64, &str, usize, bool)> = vec![
        (
            "outline",
            "- Wstęp\n- ![[wykład s. 4.svg]]\n- Dalej\n",
            1,
            "- Wstęp\n- ![[wykład s. 3.svg]]\n- ![[wykład s. 4.svg]]\n- Dalej\n",
            1,
            true,
        ),
        (
            "first block",
            "- ![[wykład s. 4.svg]]\n",
            0,
            "- ![[wykład s. 3.svg]]\n- ![[wykład s. 4.svg]]\n",
            0,
            true,
        ),
        (
            "with its children",
            "- Temat\n\t- ![[wykład s. 4.svg]]\n\t\t- uwaga ąę\n- Inny\n",
            1,
            "- Temat\n\t- ![[wykład s. 3.svg]]\n\t- ![[wykład s. 4.svg]]\n\t\t- uwaga ąę\n- Inny\n",
            1,
            true,
        ),
        (
            "document paragraphs",
            "Slajdy:\n\n![[wykład s. 4.svg]]\n\nKoniec\n",
            2,
            "Slajdy:\n\n![[wykład s. 3.svg]]\n\n![[wykład s. 4.svg]]\n\nKoniec\n",
            2,
            true,
        ),
        (
            "CRLF",
            "- A\r\n- ![[wykład s. 4.svg]]\r\n",
            1,
            "- A\r\n- ![[wykład s. 3.svg]]\r\n- ![[wykład s. 4.svg]]\r\n",
            1,
            true,
        ),
        (
            "frontmatter",
            "---\ntytuł: W\n---\n- ![[wykład s. 4.svg]]\n",
            3,
            "---\ntytuł: W\n---\n- ![[wykład s. 3.svg]]\n- ![[wykład s. 4.svg]]\n",
            3,
            true,
        ),
        (
            "not embedded: appended",
            "- A\n",
            0,
            "- A\n- ![[wykład s. 3.svg]]\n",
            1,
            false,
        ),
    ];
    let embeds_it = |target: &str| target == "wykład s. 4.svg";
    for (name, content, hint, expected, line, after_embed) in rows {
        let out =
            insert_block_before_embed(content, hint, Some(&embeds_it), "![[wykład s. 3.svg]]");
        assert_eq!(out.content, expected, "{name}");
        assert_eq!(out.line, Some(line), "{name}");
        assert_eq!(out.after_embed, after_embed, "{name}");
    }
}

#[test]
fn no_predicate() {
    // Without a predicate nothing embeds the file: appended.
    let out = insert_block_after_embed("- A\n", 0, None, "![[b.svg]]");
    assert_eq!(out.content, "- A\n- ![[b.svg]]\n");
    assert!(!out.after_embed);
}

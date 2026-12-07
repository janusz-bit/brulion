//! The exporters' renderers and the vault they read (`tst_io_html.cpp`'s clipboard functions,
//! `tst_io_pandoc.cpp`'s inline rows, `tst_io_export.cpp`'s `webPictureTargets` and clipboard rows,
//! `tst_io_robust.cpp`'s renderer rows) and tests of `ExportVault`, `ordered_notes` and the inline
//! values `prepare_export_input` puts in the documents, which the C++ tests reach through the
//! exporters (part C's).

mod common;

use brulion_io::FileEntry;
use brulion_io::clipboardhtml::{CLIPBOARD_HTML_MARKER, ClipboardHtmlOptions, clipboard_html};
use brulion_io::exporter::{ExportInput, prepare_export_input, web_picture_targets};
use brulion_io::exportutil::{ExportVault, ordered_notes};
use brulion_io::htmlrender::{HtmlLinks, HtmlRenderer, tint_style};
use brulion_io::pandocrender::PandocRenderer;
use brulion_markdown::{BlockKind, TagStyle, VaultConfig, parse_note};
use jiff::civil::date;
use jiff::tz::TimeZone;

fn text(path: &str, content: &str) -> FileEntry {
    FileEntry::new(path, content.as_bytes().to_vec())
}

fn parse(path: &str, content: &str) -> brulion_markdown::ParsedNote {
    parse_note(path, content, &VaultConfig::default(), &TimeZone::UTC)
}

// --- the clipboard's HTML ---------------------------------------------------------------------

// The clipboard's HTML of copied blocks (io/clipboardhtml.h): semantic, escaped, no links into the
// notebook, pictures as links (never data: URLs), block references as their text.
#[test]
fn clipboard_html_of_blocks() {
    let options = ClipboardHtmlOptions {
        attachment_url: Some(Box::new(|target: &str| {
            let url = match target {
                "zdjęcie.png" => "file:///notatki/zdjęcie.png",
                "inline.png" => "data:image/png;base64,AAAA",
                _ => "",
            };
            url.to_owned()
        })),
        block_text: Some(Box::new(|id: &str| {
            if id == "abc123" {
                "Treść **bloku**".to_owned()
            } else {
                String::new()
            }
        })),
        ..ClipboardHtmlOptions::default()
    };
    let html = clipboard_html(
        "# Zakupy\n\n- [ ] Kupić żółć i\u{a0}źdźbło #dom\n\t- [x] mleko\n- [[Strona]] i ((abc123)) ((brak))\n\n\
         ![[zdjęcie.png]] ![[inline.png]] ![x](https://example.com/a.png)\n\n<script>alert(1)</script>\n",
        &options,
    );
    assert!(
        html.starts_with(&format!("<meta charset=\"utf-8\">{CLIPBOARD_HTML_MARKER}")),
        "{html}"
    );
    assert!(html.contains("<h1") && html.contains("Zakupy"), "{html}");
    assert!(
        html.contains("<ul") && html.contains("type=\"checkbox\""),
        "{html}"
    );
    assert!(
        html.contains("Kupić żółć i\u{a0}źdźbło") || html.contains("Kupić żółć i&nbsp;źdźbło"),
        "{html}"
    );
    assert!(
        !html.contains("href=\"page") && html.contains("Strona"),
        "{html}"
    );
    assert!(
        html.contains("Treść <strong>bloku</strong>") && html.contains("((brak))"),
        "{html}"
    );
    assert!(
        html.contains("href=\"file:///notatki/zdjęcie.png\"") && !html.contains("<img"),
        "{html}"
    );
    assert!(
        !html.contains("data:") && html.contains("inline.png"),
        "{html}"
    );
    assert!(
        html.contains("href=\"https://example.com/a.png\""),
        "{html}"
    );
    assert!(
        !html.contains("<script") && html.contains("&lt;script&gt;"),
        "{html}"
    );
    assert_eq!(
        clipboard_html("  \n", &ClipboardHtmlOptions::default()),
        String::new()
    );
}

// A copied ```mermaid block is its source in the HTML too (mail and office apps seldom show inline
// SVG); the export draws it.
#[test]
fn clipboard_html_of_diagram() {
    let html = clipboard_html(
        "```mermaid\ngraph TD\n  A --> B\n```\n",
        &ClipboardHtmlOptions::default(),
    );
    assert!(
        html.contains("<pre><code class=\"language-mermaid\">graph TD\n  A --&gt; B</code></pre>"),
        "{html}"
    );
    assert!(!html.contains("<svg"));
}

// Dates, recurrence and priority stay in the HTML of blocks that are no tasks (a mail or an office
// app pastes it: the Markdown flavour has them).
#[test]
fn clipboard_html_keeps_tokens() {
    let rows: [(&str, &str, &[&str]); 8] = [
        (
            "a list item's due date",
            "- Punkt 📅 2026-10-20",
            &["Punkt", "📅 2026-10-20"],
        ),
        (
            "scheduled and recurrence",
            "- Punkt ⏳ 2026-10-21 🔁 every week",
            &["⏳ 2026-10-21", "🔁 every week"],
        ),
        (
            "a paragraph",
            "Zadanie 📅 2026-10-20 🛫 2026-10-18",
            &["<p>Zadanie", "📅 2026-10-20", "🛫 2026-10-18"],
        ),
        ("a priority", "Akapit ⏫ ważny", &["Akapit", "ważny", "⏫"]),
        (
            "a heading",
            "## Termin 📅 2026-11-01",
            &["Termin", "📅 2026-11-01"],
        ),
        (
            "a reminder's recurrence once",
            "- Leki ⏰ 2026-10-20 08:00 🔁 every day",
            &["⏰ 2026-10-20 08:00 🔁 every day"],
        ),
        (
            "a task as before",
            "- [ ] Zrobić ⏫ 📅 2026-10-20",
            &["Zrobić", "📅 2026-10-20", "⏫"],
        ),
        (
            "code is not a date",
            "- `📅 2026-10-20` w kodzie",
            &["<code>📅 2026-10-20</code>"],
        ),
    ];
    for (name, markdown, expected) in rows {
        let html = clipboard_html(markdown, &ClipboardHtmlOptions::default());
        for part in expected {
            assert!(html.contains(part), "{name}: {part} not in {html}");
        }
        assert_eq!(
            html.matches('📅').count(),
            markdown.matches('📅').count(),
            "{name}"
        );
        assert_eq!(
            html.matches('🔁').count(),
            markdown.matches('🔁').count(),
            "{name}"
        );
    }
}

// The clipboard's HTML links pictures (an office app or a mail would fetch them on paste).
#[test]
fn clipboard_web_picture_embed() {
    let html = clipboard_html(
        "![[https://example.com/kot.jpg|Mój kot]]",
        &ClipboardHtmlOptions::default(),
    );
    assert!(
        html.contains("href=\"https://example.com/kot.jpg\"") && html.contains("Mój kot"),
        "{html}"
    );
    assert!(!html.contains("<img"), "{html}");
}

// A copied ```chart block is its source (`tst_io_export` htmlChart's last rows).
#[test]
fn clipboard_chart_is_its_source() {
    let copied = clipboard_html(
        "```chart\ntype: bar\n```\n",
        &ClipboardHtmlOptions::default(),
    );
    assert!(
        copied.contains("<code class=\"language-chart\">type: bar</code>"),
        "{copied}"
    );
    assert!(!copied.contains("<svg"));
}

// --- Pandoc Markdown --------------------------------------------------------------------------

fn pandoc_inline(markdown: &str) -> String {
    PandocRenderer::default()
        .render_inline(markdown, false)
        .trim()
        .to_owned()
}

#[test]
fn pandoc_inline_text() {
    let rows: &[(&str, &str, &str)] = &[
        ("plain", "Zażółć gęślą jaźń", "Zażółć gęślą jaźń"),
        (
            "specials",
            "a*b_c `x` <y> [z] @w $1 ^ ~ & # |",
            "a\\*b\\_c `x` \\<y> \\[z\\] \\@w \\$1 \\^ \\~ \\& \\# \\|",
        ),
        (
            "emphasis",
            "**mocno** *lekko* __też__ ~~nie~~ ==to==",
            "**mocno** *lekko* **też** ~~nie~~ [to]{.mark}",
        ),
        ("unpaired", "2 * 3 = 6, ==sam", "2 \\* 3 = 6, ==sam"),
        // Coloured highlights (docs/SYNTAX.md §11): pandoc's highlight span with the palette's
        // class, never the note's CSS; an unpaired tag stays (escaped) text.
        (
            "coloured highlight",
            "<mark style=\"background: #FF5582A6;\">gęślą **jaźń**</mark>",
            "[gęślą **jaźń**]{.mark .hltr-red}",
        ),
        (
            "highlight class",
            "<mark class=\"hltr-blue\">a</mark> <mark>b</mark>",
            "[a]{.mark .hltr-blue} [b]{.mark}",
        ),
        (
            "hostile highlight css",
            "<mark style=\"background:url(x);position:fixed\">c</mark>",
            "[c]{.mark}",
        ),
        ("unpaired mark", "<mark>otwarte", "\\<mark>otwarte"),
        ("line breaks", "pierwsza\ndruga\n", "pierwsza\\\ndruga"),
        (
            "line starts",
            "a\n# b\n> c\n- d\n12. e\n: f\n=== g",
            "a\\\n\\# b\\\n\\> c\\\n\\- d\\\n12\\. e\\\n\\: f\\\n\\=== g",
        ),
        ("code with backticks", "`` a`b ``", "``a`b``"),
        ("code fence padding", "`` `x ``", "`` `x ``"),
        ("comment hidden", "widać %%ukryte%% dalej", "widać  dalej"),
        ("escape kept", "\\*nie kursywa\\*", "\\*nie kursywa\\*"),
        (
            "url",
            "zobacz https://example.com/a_b i <https://x.pl>",
            "zobacz <https://example.com/a_b> i <https://x.pl>",
        ),
        (
            "external link",
            "[strona **x**](https://example.com/a_b)",
            "[strona **x**](https://example.com/a_b)",
        ),
        (
            "unsafe link",
            "[x](javascript:alert(1))",
            "\\[x\\](javascript:alert(1))",
        ),
        (
            "image url",
            "![logo](https://example.com/l.png)",
            "![logo](https://example.com/l.png)",
        ),
        (
            "embedded picture url",
            "![[https://example.com/kot.jpg]]",
            "![](https://example.com/kot.jpg)",
        ),
        (
            "embedded picture url with alias",
            "![[https://example.com/kot.jpg|Mój kot]]",
            "![Mój kot](https://example.com/kot.jpg)",
        ),
        (
            "embedded picture url without extension",
            "![[https://example.com/zdjęcie?id=5]]",
            "![](https://example.com/zdjęcie?id=5)",
        ),
        (
            "tag",
            "zrób #zakupy/spożywcze",
            "zrób [#zakupy/spożywcze]{.tag}",
        ),
        ("math", "$x_1 + y$ i $$\\int f$$", "$x_1 + y$ i $$\\int f$$"),
        (
            "tokens",
            "📅 2026-10-20 🛫 2026-10-01 ❌ 2026-10-02 🔺",
            "[due: 2026-10-20]{.due} [starts: 2026-10-01]{.start} \
             [cancelled: 2026-10-02]{.cancelled} [priority: highest]{.priority}",
        ),
        ("block id hidden", "tekst ^abc123", "tekst"),
        ("footnote ref", "x[^a]", "x[^a]"),
        (
            "missing wiki link",
            "[[Strona|inna nazwa]]",
            "[inna nazwa]{.missing}",
        ),
    ];
    for (name, markdown, pandoc) in rows {
        assert_eq!(pandoc_inline(markdown), *pandoc, "{name}");
    }
}

// `![[javascript:…]]` and `![[data:…]]` name files (which do not exist), never a URL.
#[test]
fn pandoc_embedded_picture_schemes() {
    for (name, markdown) in [
        ("javascript", "![[javascript:alert(1).png]]"),
        ("data", "![[data:image/png;base64,AAAA]]"),
        ("ftp", "![[ftp://example.com/a.png]]"),
    ] {
        let out = pandoc_inline(markdown);
        assert!(!out.contains("]("), "{name}: {out}");
        assert!(out.contains("{.missing}"), "{name}: {out}");
    }
}

// --- the pictures from the internet -----------------------------------------------------------

#[test]
fn web_picture_targets_in_order() {
    let rows: [(&str, &str, Vec<&str>); 5] = [
        (
            "none",
            "Zwykły tekst [[Strona]] ![[assets/a.png]] ![](assets/b.png)",
            vec![],
        ),
        (
            "markdown and embeds, in order, once",
            "![[https://b.pl/ł.png|Łąka]] ![x](https://a.pl/kot.jpg) ![y](https://a.pl/kot.jpg)",
            vec!["https://b.pl/ł.png", "https://a.pl/kot.jpg"],
        ),
        (
            "no extension, query",
            "- ![](http://x.pl/foto?w=200)",
            vec!["http://x.pl/foto?w=200"],
        ),
        (
            "links, other schemes and code are no pictures",
            "[link](https://a.pl/a.png) https://a.pl/b.png ![](ftp://a.pl/c.png) \
             ![](data:image/png;base64,AA) `![](https://a.pl/d.png)`\n\n```\n![](https://a.pl/e.png)\n```\n",
            vec![],
        ),
        (
            "a table and a quote",
            "| a | b |\n| --- | --- |\n| ![](https://t.pl/t.png) | x |\n\n> ![](https://q.pl/q.gif)\n",
            vec!["https://t.pl/t.png", "https://q.pl/q.gif"],
        ),
    ];
    for (name, note, targets) in rows {
        let input = ExportInput {
            files: vec![
                text("A.md", note),
                text(".trash/B.md", "![](https://kosz.pl/k.png)"),
            ],
            ..ExportInput::default()
        };
        assert_eq!(web_picture_targets(&input), targets, "{name}");
    }
}

// --- renderers on a small stack ---------------------------------------------------------------

#[test]
fn deep_outlines_render_on_a_small_stack() {
    // The parser keeps an outline of 3000 levels; the renderers, which recurse once per level, nest
    // lists 100 levels deep and list the deeper items on the last one, in order — on a thread with
    // an Android thread's 1 MB stack.
    let mut src = String::new();
    for i in 0..3000 {
        src.push_str(&" ".repeat(i));
        src.push_str(&format!("- poziom {i}\n"));
    }
    let note = parse("Głęboko.md", &src);
    assert_eq!(note.blocks.last().map(|b| b.depth), Some(2999));
    let (html, pandoc) = std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(1024 * 1024)
            .spawn_scoped(scope, || {
                (
                    HtmlRenderer::default().render_note(&note),
                    PandocRenderer::default().render_note(&note),
                )
            })
            .expect("a thread")
            .join()
            .expect("the renderers finish")
    });

    let (mut depth, mut deepest) = (0i32, 0i32);
    for (i, _) in html.match_indices("ul>") {
        if i == 0 {
            continue;
        }
        depth += if html.as_bytes()[i - 1] == b'/' {
            -1
        } else {
            1
        };
        deepest = deepest.max(depth);
    }
    assert_eq!(deepest, 100);
    assert_eq!(depth, 0);
    assert_eq!(html.matches("<li>").count(), 3000);
    let mut at = 0;
    for i in 0..3000 {
        let found = html[at..].find(&format!("poziom {i}<")).expect("in order");
        at += found;
    }

    let lines: Vec<&str> = pandoc.split('\n').collect();
    assert_eq!(lines.len(), 3000);
    for (i, line) in lines.iter().enumerate() {
        assert_eq!(line.trim(), format!("- poziom {i}"));
        assert_eq!(line.find('-'), Some(2 * i.min(99)));
    }
}

#[test]
fn tables_end_at_the_same_row_everywhere() {
    // Rows are as wide as the header, so a table holds only as many cells as its lines have
    // characters, or 65 536 when that is more: 2000 columns end after 32 empty rows. The block
    // parser (the exports, the editor's blocks) and calc (the editor's cells, the calculator,
    // charts) end it at the same row; the other 8 lines are a paragraph.
    let src = format!(
        "{}\n|{}{}\n\nKoniec żółwia\n",
        "|".repeat(2001),
        "-|".repeat(2000),
        "\n|".repeat(40)
    );
    let note = parse("Tabela.md", &src);
    assert_eq!(note.blocks.len(), 3);
    assert_eq!(note.blocks[0].kind, BlockKind::Table);
    assert_eq!(note.blocks[1].kind, BlockKind::Paragraph);
    assert_eq!(note.blocks[1].line, 34);
    let model = brulion_calc::parse_table(&note.blocks[0].text).expect("a table");
    assert_eq!(model.header.len(), 2000);
    assert_eq!(model.rows.len(), 32);
    let spans = brulion_calc::find_tables(&src);
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0].end_line, 33);
    let html = HtmlRenderer::default().render_note(&note);
    assert_eq!(html.matches("<tr>").count(), 1 + 32);
    assert!(html.contains("<p>|<br>|"));
}

// --- HtmlRenderer ------------------------------------------------------------------------------

#[test]
fn html_anchors_and_escaping() {
    assert_eq!(
        HtmlRenderer::heading_anchor("Plan na jutro"),
        "plan-na-jutro"
    );
    assert_eq!(HtmlRenderer::heading_anchor("  Żółć & gęś!  "), "żółć-gęś");
    assert_eq!(HtmlRenderer::heading_anchor("***"), "section");
    assert_eq!(HtmlRenderer::block_anchor("abc"), "block-abc");
    assert_eq!(
        HtmlRenderer::escape("<a href=\"x\">'&'</a>"),
        "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;"
    );
}

#[test]
fn html_renders_blocks() {
    let note = parse(
        "Dom.md",
        "# Dom\n\nAkapit z **mocnym** i [[Strona]] oraz #tag ^id1\n\n- [x] zrobione 📅 2026-10-20\n\
         - zwykły\n\n1. pierwszy\n\n> [!warning] Uwaga\n> treść\n\n---\n",
    );
    let html = HtmlRenderer::default().render_note(&note);
    assert!(html.contains("<h1 id=\"dom\">Dom</h1>"), "{html}");
    assert!(html.contains("<p id=\"block-id1\">Akapit z <strong>mocnym</strong> i <span class=\"missing\">Strona</span> oraz <span class=\"tag\">#tag</span>"), "{html}");
    assert!(
        html.contains(
            "<li class=\"task done\"><input type=\"checkbox\" disabled checked> zrobione"
        ),
        "{html}"
    );
    assert!(
        html.contains("<span class=\"chip due\">📅 2026-10-20</span>"),
        "{html}"
    );
    assert!(html.contains("<ol><li>pierwszy</li></ol>"), "{html}");
    assert!(html.contains("callout callout-warning"), "{html}");
    assert!(html.contains("<hr>"), "{html}");
}

#[test]
fn html_links_are_resolved_by_the_callbacks() {
    let note = parse(
        "A.md",
        "[[Strona#Część]] ![[obraz.png]] [plik](dok.pdf) ((blk))\n",
    );
    let links = HtmlLinks {
        page: Some(Box::new(|target, heading, _| {
            (target == "Strona").then(|| format!("strona.html#{heading}"))
        })),
        attachment: Some(Box::new(|target| Some(format!("pliki/{target}")))),
        block: Some(Box::new(|id| {
            Some((format!("#b-{id}"), "Treść".to_owned()))
        })),
        id_prefix: "n1-".to_owned(),
        ..HtmlLinks::default()
    };
    let html = HtmlRenderer::new(links).render_note(&note);
    assert!(
        html.contains("<a class=\"internal\" href=\"strona.html#Część\">Strona › Część</a>"),
        "{html}"
    );
    assert!(
        html.contains("<img src=\"pliki/obraz.png\" alt=\"obraz.png\" loading=\"lazy\">"),
        "{html}"
    );
    assert!(
        html.contains("<a class=\"attachment\" href=\"pliki/dok.pdf\">plik</a>")
            || html.contains("href=\"pliki/dok.pdf\""),
        "{html}"
    );
    assert!(
        html.contains("<a class=\"block-ref\" href=\"#b-blk\">Treść</a>"),
        "{html}"
    );
}

#[test]
fn tints_are_the_palette_or_a_hex_colour() {
    let style = |tint: &str, fill, bar| TagStyle::new(tint, fill, bar);
    assert_eq!(
        tint_style(&style("accent", true, false)),
        " style=\"background-color:rgba(44,106,163,0.14)\""
    );
    assert_eq!(
        tint_style(&style("#AABBCC", false, true)),
        " style=\"border-left:3px solid #aabbcc;padding-left:.5em\""
    );
    assert_eq!(
        tint_style(&style("#AABBCC", true, true)),
        " style=\"background-color:rgba(170,187,204,0.14);border-left:3px solid #aabbcc;padding-left:.5em\""
    );
    // What reaches CSS is only a colour of ours.
    assert_eq!(tint_style(&style("url(x)", true, true)), "");
    assert_eq!(tint_style(&style("#12345", true, true)), "");
    assert_eq!(tint_style(&style("accent", false, false)), "");
}

// --- ExportVault -------------------------------------------------------------------------------

fn vault_input() -> ExportInput {
    ExportInput {
        files: vec![
            text("Zakupy.md", "Lista na [[Dom]] i [C#](C%23.md)\n"),
            text("Projekty/Dom.md", "# Dom\n\nPlan ^plan\n"),
            text("journals/2026-10-14.md", "- rano\n"),
            text("journals/2026-10-16.md", "- wieczór\n"),
            text("C#.md", "x\n"),
            FileEntry::new("assets/salon.png", b"\x89PNG-salon".to_vec()),
            text(".trash/Stara.md", "usunięta"),
        ],
        vault_name: "  Mój skarbiec ".to_owned(),
        now: Some(date(2026, 10, 15).at(12, 0, 0, 0)),
        ..ExportInput::default()
    }
}

#[test]
fn vault_lists_notes_and_attachments() {
    let vault = ExportVault::new(&vault_input());
    let notes: Vec<&str> = vault.notes().iter().map(|n| n.path.as_str()).collect();
    assert_eq!(
        notes,
        [
            "C#.md",
            "Projekty/Dom.md",
            "Zakupy.md",
            "journals/2026-10-14.md",
            "journals/2026-10-16.md"
        ]
    );
    let attachments: Vec<&str> = vault
        .attachments()
        .iter()
        .map(|a| a.path.as_str())
        .collect();
    assert_eq!(attachments, ["assets/salon.png"]);
    assert!(vault.is_attachment("assets/salon.png"));
    assert!(!vault.is_attachment("Zakupy.md"));
    assert!(vault.note("Zakupy.md").is_some_and(|n| n.parsed.is_some()));
    assert!(vault.note(".trash/Stara.md").is_none());
    assert_eq!(
        vault.attachment("assets/salon.png").map(|a| a.data.clone()),
        Some(b"\x89PNG-salon".to_vec())
    );
}

#[test]
fn vault_resolves_links_and_blocks() {
    let vault = ExportVault::new(&vault_input());
    assert_eq!(
        vault.resolve("Dom", "Zakupy.md").as_deref(),
        Some("Projekty/Dom.md")
    );
    assert_eq!(
        vault.resolve("assets/salon.png", "Zakupy.md").as_deref(),
        Some("assets/salon.png")
    );
    // A parsed Markdown target can hold a '#': it belongs to the file name.
    assert_eq!(
        vault.resolve("C#.md", "Zakupy.md").as_deref(),
        Some("C#.md")
    );
    assert_eq!(vault.resolve("C#", "Zakupy.md").as_deref(), Some("C#.md"));
    assert_eq!(vault.resolve("Nie ma", "Zakupy.md"), None);
    assert_eq!(vault.resolve("", "Zakupy.md"), None);
    let (path, block) = vault.block("plan").expect("the block");
    assert_eq!(path, "Projekty/Dom.md");
    assert_eq!(
        vault
            .note(&path)
            .and_then(|n| n.parsed.as_ref())
            .map(|p| p.blocks[block].id.clone()),
        Some("plan".to_owned())
    );
    assert!(vault.block("brak").is_none());
}

#[test]
fn vault_names_files_and_orders_notes() {
    let vault = ExportVault::new(&vault_input());
    assert_eq!(vault.vault_name(), "Mój skarbiec");
    assert_eq!(
        vault.file_name("pandoc", ".zip"),
        "Mój skarbiec-2026-10-15-pandoc.zip"
    );
    assert_eq!(vault.file_name("", ".json"), "Mój skarbiec-2026-10-15.json");
    let nameless = ExportVault::new(&ExportInput::default());
    assert_eq!(nameless.vault_name(), "Brulion");
    assert_eq!(nameless.file_name("", ".json"), "Brulion.json");
    // Pages by path, then journals newest first.
    let ordered: Vec<&str> = ordered_notes(&vault)
        .iter()
        .map(|n| n.path.as_str())
        .collect();
    assert_eq!(
        ordered,
        [
            "C#.md",
            "Projekty/Dom.md",
            "Zakupy.md",
            "journals/2026-10-16.md",
            "journals/2026-10-14.md"
        ]
    );
    // The archive has the export time as every entry's modification time.
    let zip = vault.zip(&[FileEntry::new("a.md", b"x".to_vec())]);
    let mut warnings = Vec::new();
    let entries = brulion_io::read_zip(&zip, &mut warnings, &brulion_io::ZipReadOptions::default());
    assert_eq!(common::entry_paths(&entries), ["a.md"]);
}

#[test]
fn vault_makes_pictures_of_drawings_and_canvases() {
    let canvas = "{\"nodes\":[{\"id\":\"a\",\"type\":\"text\",\"text\":\"Cześć\",\"x\":0,\"y\":0,\"width\":200,\"height\":80}],\"edges\":[]}";
    let input = ExportInput {
        files: vec![
            // A drawing with the plugin's own export beside it.
            text(
                "Szkic.excalidraw.md",
                "---\nexcalidraw-plugin: parsed\n---\n",
            ),
            FileEntry::new("Szkic.excalidraw.svg", b"<svg/>".to_vec()),
            text("Plan.canvas", canvas),
            text("Zwykła.md", "tekst\n"),
        ],
        ..ExportInput::default()
    };
    let vault = ExportVault::new(&input);
    assert_eq!(
        vault.drawing_picture("Szkic.excalidraw.md").as_deref(),
        Some("Szkic.excalidraw.svg")
    );
    assert_eq!(vault.drawing_picture("Zwykła.md"), None);
    // The canvas's picture is made at `Plan.canvas.svg`: not among the attachments.
    assert_eq!(
        vault.drawing_picture("Plan.canvas").as_deref(),
        Some("Plan.canvas.svg")
    );
    let made: Vec<&str> = vault
        .made_pictures()
        .iter()
        .map(|m| m.path.as_str())
        .collect();
    assert_eq!(made, ["Plan.canvas.svg"]);
    assert!(!vault.is_attachment("Plan.canvas.svg"));
    let svg = vault.attachment("Plan.canvas.svg").expect("the picture");
    let svg = String::from_utf8_lossy(&svg.data).into_owned();
    assert!(svg.contains("<svg") && svg.contains("Cześć"), "{svg}");
}

// --- the inline values of the documents --------------------------------------------------------

// Inline calculations and inline Dataview queries (docs/SYNTAX.md §9, §10 "Inline queries"): the
// documents show their values, the calculator first; the Markdown exports keep the code
// (`tst_io_export` inlineValuesPerFormat, read from the prepared input instead of the HTML page).
#[test]
fn inline_values_per_format() {
    let note = "---\nbudżet: 1500\n---\n# Łąka\n\n\
        Nazwa `= this.file.name`, budżet `= budżet * 2`, za tydzień `= date(today) + dur(1 week)`.\n\
        Miasto: `= [[Żaneta]].miasto`, osoba `= [[Żaneta]]`, brak `= this.nic`, błąd `= 2 +`.\n\n\
        ```\n`= 1 + 1` w bloku kodu\n```\n";
    let mut input = vault_input();
    input.now = Some(date(2026, 10, 14).at(10, 0, 0, 0));
    input.files.push(text("Łąka.md", note));
    input.files.push(text("Żaneta.md", "miasto:: Kraków <b>\n"));
    let prepared = prepare_export_input("html-single", &input);
    let page = prepared
        .files
        .iter()
        .find(|f| f.path == "Łąka.md")
        .map(|f| String::from_utf8_lossy(&f.data).into_owned())
        .expect("the note");
    assert!(page.contains("Nazwa Łąka,"), "{page}");
    assert!(page.contains("budżet 3000,"), "{page}"); // the calculator's value (Polish locale)
    assert!(page.contains("za tydzień 2026-10-21."), "{page}");
    assert!(page.contains("Miasto: Kraków"), "{page}");
    assert!(!page.contains("`= [[Żaneta]].miasto`"), "{page}");
    assert!(!page.contains("`= [[Żaneta]]`"), "{page}");
    assert!(page.contains("brak `= this.nic`"), "{page}"); // no value: code
    assert!(page.contains("błąd `= 2 +`"), "{page}");
    assert!(page.contains("`= 1 + 1` w bloku kodu"), "{page}");
    // English numbers in an English UI.
    input.calc_locale = brulion_calc::CalcLocale::English;
    input.files.push(text("Liczby.md", "Połowa: `= 7 / 2`\n"));
    let english = prepare_export_input("html-single", &input);
    let numbers = english
        .files
        .iter()
        .find(|f| f.path == "Liczby.md")
        .map(|f| String::from_utf8_lossy(&f.data).into_owned())
        .expect("the note");
    assert!(numbers.contains("Połowa: 3.5"), "{numbers}");
    // The Markdown exports keep the note as written.
    for id in ["markdown-zip", "obsidian-zip", "logseq-zip", "json"] {
        let kept = prepare_export_input(id, &input);
        let again = kept
            .files
            .iter()
            .find(|f| f.path == "Łąka.md")
            .expect("the note");
        assert_eq!(String::from_utf8_lossy(&again.data), note, "{id}");
    }
}

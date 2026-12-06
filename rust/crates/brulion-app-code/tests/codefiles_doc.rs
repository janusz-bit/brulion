//! The file viewer's model, the table, the QML helpers and the code highlighter
//! (`tst_codefiles_app`'s document, table, links, helpers and highlighter tests).

mod support;

use brulion_app_code::document::{
    CodeFileDocument, DocEvent, LineSegment, MAX_ARCHIVE_LINES, MAX_LINE_LENGTH, archive_lines,
    line_html, line_segments,
};
use brulion_app_code::files;
use brulion_app_code::highlighter::{
    CodeHighlighter, NO_STATE, TextChange, Tint, TokenFormat, diff_tints,
};
use brulion_app_code::host::{ZipEntry, ZipListing};
use brulion_app_code::table::{CodeFileTable, MAX_CELL_LENGTH, MAX_ROWS, TableEvent, table_of};
use brulion_app_code::testing::FakeServices;
use brulion_codefiles::{CodeSpan, CodeToken};
use std::collections::HashMap;
use std::rc::Rc;
use support::{World, make_project, output, world};

fn new_world() -> World {
    world("", |_| output(1, b""))
}

fn document(w: &World) -> CodeFileDocument {
    CodeFileDocument::new(w.code_fs(), w.bg.clone(), Rc::new(FakeServices))
}

fn palette(entries: &[(&str, &str)]) -> HashMap<String, String> {
    entries
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn span(from: usize, length: usize, kind: CodeToken) -> CodeSpan {
    CodeSpan { from, length, kind }
}

#[test]
fn document_rows() {
    let w = new_world();
    make_project(&w.fs, "/p");
    let doc = document(&w);
    doc.set_palette(palette(&[
        ("keyword", "#ff0000"),
        ("comment", "#00ff00"),
        ("type", ""),
    ]));
    doc.set_folder("/p");
    doc.set_path("src/main.cpp");
    assert_eq!(doc.kind(), "loading");
    w.bg.run_pending();
    assert_eq!(doc.kind(), "text");
    assert_eq!(doc.line_count(), 4);
    assert_eq!(doc.language(), "cpp");
    assert_eq!(doc.row(0).unwrap().number, 1);
    assert_eq!(doc.row(2).unwrap().text, "\treturn zolw(); // Żółw <b>&");
    // Coloured, escaped, the tab as spaces (StyledText folds plain ones).
    let html = doc.row(2).unwrap().html;
    assert!(
        html.starts_with("&nbsp;&nbsp;&nbsp;&nbsp;<font color=\"#ff0000\">return</font>"),
        "{html}"
    );
    assert!(
        html.contains("<font color=\"#00ff00\">//&nbsp;Żółw&nbsp;&lt;b&gt;&amp;</font>"),
        "{html}"
    );
    assert!(!html.contains("<b>"));
    assert_eq!(doc.max_columns(), 31);
    assert_eq!(doc.lines_text(2, 1), "int main()\n{");
    assert_eq!(doc.lines_text(-5, 99).matches('\n').count(), 3);
    assert_eq!(doc.line_text(4), "}");
    assert_eq!(doc.line_text(5), "");
    assert_eq!(doc.absolute_path(), "/p/src/main.cpp");
    // A tab width of 2.
    doc.set_tab_width(2);
    w.bg.run_pending();
    assert_eq!(doc.kind(), "text");
    assert!(doc.row(2).unwrap().html.starts_with("&nbsp;&nbsp;<font"));
    // Pictures, binary and missing files, folders, paths that leave the folder.
    doc.set_path("logo.png");
    w.bg.run_pending();
    assert_eq!(doc.kind(), "picture");
    assert_eq!(doc.line_count(), 0);
    doc.set_path("data.bin");
    w.bg.run_pending();
    assert_eq!(doc.kind(), "binary");
    doc.set_path("nope.txt");
    w.bg.run_pending();
    assert_eq!(doc.kind(), "missing");
    doc.set_path("src");
    w.bg.run_pending();
    assert_eq!(doc.kind(), "folder");
    doc.set_path("../../etc/passwd");
    assert_eq!(doc.kind(), "outside");
    assert_eq!(doc.absolute_path(), "");
    doc.set_path("");
    assert_eq!(doc.kind(), "");
    // Read again after a change.
    doc.set_path("README.md");
    w.bg.run_pending();
    assert_eq!(doc.line_count(), 1);
    w.fs.write("/p/README.md", b"# A\n\nB\n");
    doc.reload();
    // (Its lines stay shown meanwhile: no "loading" for the same file.)
    assert_eq!(doc.kind(), "text");
    assert_eq!(doc.line_count(), 1);
    w.bg.run_pending();
    assert_eq!(doc.line_count(), 3);
}

#[test]
fn a_late_read_of_an_older_path_is_dropped() {
    let w = new_world();
    make_project(&w.fs, "/p");
    let doc = document(&w);
    doc.set_folder("/p");
    doc.set_path("README.md");
    doc.set_path("src/main.cpp");
    w.bg.run_pending();
    assert_eq!(doc.line_count(), 4);
    assert_eq!(doc.language(), "cpp");
}

#[test]
fn line_html_of_spans() {
    let mut colours: HashMap<CodeToken, String> = HashMap::new();
    colours.insert(CodeToken::String, "#123456".to_string());
    assert_eq!(
        line_html(
            "a \"b\"",
            &[span(2, 3, CodeToken::String)],
            &colours,
            4,
            &[],
            ""
        ),
        "a&nbsp;<font color=\"#123456\">&quot;b&quot;</font>"
    );
    // A kind without a colour: plain text; a span past the line: cut.
    assert_eq!(
        line_html(
            "x<y",
            &[
                span(0, 1, CodeToken::Keyword),
                span(2, 10, CodeToken::String)
            ],
            &colours,
            4,
            &[],
            ""
        ),
        "x&lt;<font color=\"#123456\">y</font>"
    );
    // Tabs to the next stop; control characters dropped; long lines cut.
    assert_eq!(
        line_html("ab\tc\u{1}", &[], &colours, 4, &[], ""),
        "ab&nbsp;&nbsp;c"
    );
    let long = "x".repeat(MAX_LINE_LENGTH + 10);
    assert!(line_html(&long, &[], &colours, 4, &[], "").ends_with("x…"));
    // Matches of the find bar: bold in the match colour, across a span's edge too (byte ranges:
    // "a \"ż" is 5 bytes, the string `"żółw"` 9 from the 3rd).
    assert_eq!(
        line_html(
            "a \"żółw\"",
            &[span(2, 9, CodeToken::String)],
            &colours,
            4,
            &[(0, 5)],
            "#ff0000"
        ),
        "<b><font color=\"#ff0000\">a&nbsp;</font></b><b><font color=\"#ff0000\">&quot;ż</font></b><font color=\"#123456\">ółw&quot;</font>"
    );
    // Without a colour: bold only; a match past the line's end cut.
    assert_eq!(
        line_html("abc", &[], &colours, 4, &[(1, 9)], ""),
        "a<b>bc</b>"
    );
}

#[test]
fn line_segments_in_pieces_of_one_colour() {
    let mut colours: HashMap<CodeToken, String> = HashMap::new();
    colours.insert(CodeToken::String, "#123456".to_string());
    let seg = |text: &str, colour: &str, matched: bool| LineSegment {
        text: text.to_string(),
        colour: colour.to_string(),
        matched,
    };
    assert_eq!(
        line_segments(
            "a \"b\"",
            &[span(2, 3, CodeToken::String)],
            &colours,
            4,
            &[],
            ""
        ),
        [seg("a ", "", false), seg("\"b\"", "#123456", false)]
    );
    // A tab from column 2 to the stop at 4; the control character gone but counted, so the
    // second tab goes from 6 to 8.
    assert_eq!(
        line_segments("ab\tc\u{1}\tź", &[], &colours, 4, &[], ""),
        [seg("ab  c  ź", "", false)]
    );
    // Matches: in the match colour, across a span's edge.
    assert_eq!(
        line_segments(
            "a \"żółw\"",
            &[span(2, 9, CodeToken::String)],
            &colours,
            4,
            &[(0, 5)],
            "#ff0000"
        ),
        [
            seg("a ", "#ff0000", true),
            seg("\"ż", "#ff0000", true),
            seg("ółw\"", "#123456", false)
        ]
    );
    // A long line: cut, then "…".
    let long = "x".repeat(MAX_LINE_LENGTH + 10);
    let cut = line_segments(&long, &[], &colours, 4, &[], "");
    assert_eq!(cut.len(), 2);
    assert_eq!(cut[0].text.chars().count(), MAX_LINE_LENGTH);
    assert_eq!(cut[1], seg("…", "", false));
    // A document's line as its role gives it.
    let w = new_world();
    w.fs.write("/d/a.md", "Żółw je.\n".as_bytes());
    let doc = document(&w);
    doc.set_folder("/d");
    doc.set_path("a.md");
    w.bg.run_pending();
    assert_eq!(doc.line_count(), 1);
    doc.find("je", false, true, false);
    let segments = doc.row(0).unwrap().segments;
    assert_eq!(segments.len(), 3);
    assert_eq!(segments[1].text, "je");
    assert!(segments[1].matched);
    assert!(!segments[0].matched);
}

#[test]
fn edit_and_save() {
    let w = new_world();
    let mut original = b"\xef\xbb\xbf".to_vec();
    original.extend("Żółw\r\nje\r\n".as_bytes());
    w.fs.write("/e/a.txt", &original);
    let doc = document(&w);
    doc.set_folder("/e");
    doc.set_path("a.txt");
    w.bg.run_pending();
    assert_eq!(doc.line_count(), 2);
    assert!(doc.editable());
    assert_eq!(doc.edit_text(), "Żółw\nje\n");
    doc.take_events();
    assert_eq!(doc.save("Żółw\nje sałatę\nwolno"), "");
    let mut expected = b"\xef\xbb\xbf".to_vec();
    expected.extend("Żółw\r\nje sałatę\r\nwolno\r\n".as_bytes());
    assert_eq!(w.fs.read("/e/a.txt").unwrap(), expected);
    w.bg.run_pending();
    assert_eq!(doc.line_count(), 3);
    assert!(doc.take_events().contains(&DocEvent::Loaded));
    // Changed by someone else meanwhile: refused, the file left as it is.
    w.fs.write("/e/a.txt", b"inny\n");
    assert!(!doc.save("moje").is_empty());
    assert_eq!(w.fs.read("/e/a.txt").unwrap(), b"inny\n");
    // Read again: editable again.
    doc.reload();
    w.bg.run_pending();
    assert_eq!(doc.line_text(1), "inny");
    assert_eq!(doc.save("moje\n"), "");
    // Not text: nothing.
    w.fs.write("/e/b.bin", b"\0\0\0");
    doc.set_path("b.bin");
    w.bg.run_pending();
    assert_eq!(doc.kind(), "binary");
    assert!(!doc.editable());
    assert_eq!(doc.edit_text(), "");
    assert!(!doc.save("x").is_empty());
    // Invalid UTF-8: not offered (an edit would replace its bytes).
    w.fs.write("/e/c.txt", b"a\xff b\n");
    doc.set_path("c.txt");
    w.bg.run_pending();
    assert_eq!(doc.kind(), "text");
    assert!(!doc.editable());
}

#[test]
fn csv_as_a_table() {
    let w = new_world();
    w.fs.write(
        "/c/dane.csv",
        "imię;miasto\nŻaneta;\"Łódź,\nBałuty\"\nOla;Kraków\n".as_bytes(),
    );
    w.fs.write("/c/a.txt", b"a;b\n");
    let doc = document(&w);
    doc.set_folder("/c");
    doc.set_path("dane.csv");
    w.bg.run_pending();
    let mut table = CodeFileTable::new(Rc::new(FakeServices));
    table.read(Some(&doc));
    assert!(table.available());
    assert_eq!(table.rows(), 3);
    assert_eq!(table.columns(), 2);
    assert_eq!(table.display(0, 0), "imię");
    assert_eq!(table.display(1, 1), "Łódź, Bałuty");
    assert_eq!(table.display(2, 1), "Kraków");
    assert_eq!(table.display(9, 9), "");
    assert!(!table.cut());
    doc.set_path("a.txt");
    w.bg.run_pending();
    table.read(Some(&doc));
    assert!(!table.available());
    assert_eq!(table.rows(), 0);
    assert!(table.take_events().contains(&TableEvent::Changed));
    // Rows and cells beyond the limits.
    let big = "x,y\n".repeat(MAX_ROWS + 5);
    let (rows, cut) = table_of(&FakeServices, "b.csv", &big);
    assert_eq!(rows.len(), MAX_ROWS);
    assert!(cut);
    let (wide, cut) = table_of(&FakeServices, "c.tsv", &"z".repeat(MAX_CELL_LENGTH + 9));
    assert!(!cut);
    assert_eq!(wide[0][0].chars().count(), MAX_CELL_LENGTH + 1);
    assert!(table_of(&FakeServices, "d.md", "a,b").0.is_empty());
}

#[test]
fn markdown_and_html_rendered() {
    let w = new_world();
    w.fs.write("/m/README.md", "# Żółw\n\nTekst **gruby**\n".as_bytes());
    w.fs.write("/m/a.txt", b"# nie\n");
    w.fs.write(
        "/m/strona.html",
        "<html><body><h2>Zażółć</h2><p>Tekst <b>gruby</b></p></body></html>".as_bytes(),
    );
    let doc = document(&w);
    doc.set_folder("/m");
    doc.set_path("README.md");
    w.bg.run_pending();
    assert_eq!(doc.kind(), "text");
    assert!(doc.renderable());
    assert_eq!(
        doc.rendered_html(),
        "<rendered># Żółw\n\nTekst **gruby**</rendered>"
    );
    doc.set_path("a.txt");
    w.bg.run_pending();
    assert!(!doc.renderable());
    assert_eq!(doc.rendered_html(), "");
    // An HTML file: through Markdown first.
    doc.set_path("strona.html");
    w.bg.run_pending();
    assert!(doc.renderable());
    assert_eq!(
        doc.rendered_html(),
        "<rendered>ZażółćTekst gruby</rendered>"
    );
}

#[test]
fn a_zip_archive_lists_its_files() {
    let w = new_world();
    w.fs.write("/z/paczka.zip", b"PK\x03\x04\0\0\0\x01");
    w.fs.add_zip(
        "/z/paczka.zip",
        ZipListing {
            entries: vec![
                ZipEntry {
                    path: "Notatka ąćę.md".to_string(),
                    size: 3,
                    encrypted: false,
                },
                ZipEntry {
                    path: "src/b.cpp".to_string(),
                    size: 2048,
                    encrypted: true,
                },
            ],
            cut: false,
        },
    );
    w.fs.write("/z/zepsuta.zip", b"PK\x03\x04\0\0\0\x01\x02zepsuta");
    let doc = document(&w);
    doc.set_folder("/z");
    doc.set_path("paczka.zip");
    w.bg.run_pending();
    assert_eq!(doc.kind(), "text");
    assert!(doc.archive());
    assert!(!doc.editable());
    assert!(!doc.renderable());
    assert_eq!(doc.line_count(), 2);
    let first = doc.line_text(1);
    assert!(
        first.ends_with("  Notatka ąćę.md") && first.contains("3 bytes"),
        "{first}"
    );
    let second = doc.line_text(2);
    assert!(
        second.contains("2.0 kB") && second.ends_with(" (encrypted)"),
        "{second}"
    );
    assert_eq!(
        first.find("3 bytes"),
        Some(3),
        "right-aligned in 10 columns"
    );
    // One that does not read is a binary file.
    doc.set_path("zepsuta.zip");
    w.bg.run_pending();
    assert_eq!(doc.kind(), "binary");
    assert!(!doc.archive());
    assert!(!doc.pdf());
    // A PDF: binary, its pages shown by the panel.
    w.fs.write("/z/Raport.PDF", b"%PDF-1.4\n\0\x01\x02\x03 binarne");
    doc.set_path("Raport.PDF");
    w.bg.run_pending();
    assert_eq!(doc.kind(), "binary");
    assert!(doc.pdf());
    // (One all of text — a PDF may be —: its pages too.)
    w.fs.write("/z/tekst.pdf", b"%PDF-1.4\n1 0 obj\n<< >>\nendobj\n");
    doc.set_path("tekst.pdf");
    w.bg.run_pending();
    assert_eq!(doc.kind(), "text");
    assert!(doc.pdf());
    assert!(!doc.editable());
    // More files than shown: a last line says so.
    let many = ZipListing {
        entries: (0..MAX_ARCHIVE_LINES)
            .map(|i| ZipEntry {
                path: format!("p{i}.txt"),
                size: 1,
                encrypted: false,
            })
            .collect(),
        cut: true,
    };
    let lines = archive_lines(&many);
    assert_eq!(lines.len(), MAX_ARCHIVE_LINES + 1);
    assert!(lines.last().unwrap().starts_with('…'));
}

#[test]
fn find_in_the_file() {
    let w = new_world();
    w.fs.write("/f/a.md", "Żółw je.\nnic\nŻÓŁW i żółw\n".as_bytes());
    let doc = document(&w);
    doc.set_folder("/f");
    doc.set_path("a.md");
    w.bg.run_pending();
    assert_eq!(doc.line_count(), 3);
    doc.take_events();
    doc.find("żółw", false, false, false);
    assert_eq!(doc.match_count(), 3);
    assert_eq!(doc.find_error(), "");
    assert_eq!(doc.match_line(0), 1);
    assert_eq!(doc.match_line(2), 3);
    assert_eq!(doc.match_line(3), 0);
    assert_eq!(doc.match_line(-1), 0);
    // The next one from a line, either way, wrapping around.
    assert_eq!(doc.next_match(1, 1), 2);
    assert_eq!(doc.next_match(1, -1), 0);
    assert_eq!(doc.next_match(2, 1), 0);
    assert_eq!(doc.next_match(0, -1), 2);
    assert!(doc.row(2).unwrap().html.contains("<b>"));
    assert!(!doc.row(1).unwrap().html.contains("<b>"));
    // Case and whole words; a regular expression, a broken one.
    doc.find("żółw", true, false, false);
    assert_eq!(doc.match_count(), 1);
    doc.find("je", false, true, false);
    assert_eq!(doc.match_count(), 1);
    // Only the match itself bold, not the rest of the line after it.
    assert_eq!(doc.row(0).unwrap().html, "Żółw&nbsp;<b>je</b>.");
    doc.find("Ż\\w+", true, false, true);
    assert_eq!(doc.match_count(), 2);
    doc.find("([", false, false, true);
    assert_eq!(doc.match_count(), 0);
    assert!(!doc.find_error().is_empty());
    doc.find("", false, false, false);
    assert_eq!(doc.match_count(), 0);
    assert_eq!(doc.find_error(), "");
    assert!(!doc.row(0).unwrap().html.contains("<b>"));
    let found = doc
        .take_events()
        .iter()
        .filter(|e| **e == DocEvent::FindChanged)
        .count();
    assert!(found >= 6);
    assert_eq!(doc.next_match(0, 1), -1);
    // The file read again: the matches of the new text.
    doc.find("żółw", false, false, false);
    w.fs.write("/f/a.md", "żółw\n".as_bytes());
    doc.reload();
    w.bg.run_pending();
    assert_eq!(doc.line_count(), 1);
    assert_eq!(doc.match_count(), 1);
}

// ---- The QML helpers ------------------------------------------------------------------------------

#[test]
fn links_of_the_answers() {
    let w = new_world();
    make_project(&w.fs, "/p");
    let fs = &*w.fs;
    let t = files::link_target(fs, "/p", "page:src%2Fmain.cpp#L3").unwrap();
    assert_eq!(t.path, "src/main.cpp");
    assert_eq!(t.line, 3);
    assert!(!t.is_folder);
    let t = files::link_target(fs, "/p", "page:%2Fp%2Fdocs%2F%C5%BC%C3%B3%C5%82w.md:1").unwrap();
    assert_eq!(t.path, "docs/żółw.md");
    assert_eq!(t.line, 1);
    assert!(
        files::link_target(fs, "/p", "file:///p/src")
            .unwrap()
            .is_folder
    );
    assert_eq!(files::link_path(fs, "/p", "page:README.md"), "README.md");
    assert_eq!(files::link_line(fs, "/p", "page:README.md:9"), 9);
    // The notebook's pages, web addresses, files not there or outside: none.
    assert!(files::link_target(fs, "/p", "page:Dom").is_none());
    assert!(files::link_target(fs, "/p", "ext:https://example.com/README.md").is_none());
    assert!(files::link_target(fs, "/p", "tag:README.md").is_none());
    assert!(files::link_target(fs, "/p", "page:..%2Fsecret.txt").is_none());
    assert!(files::link_target(fs, "/p", "page:%2Fetc%2Fpasswd").is_none());
    assert!(files::link_target(fs, "", "page:README.md").is_none());
    assert_eq!(
        files::relative_paths(
            "/p",
            &[
                "/p/src/main.cpp".to_string(),
                "/etc/passwd".to_string(),
                "src/main.cpp".to_string()
            ]
        ),
        ["src/main.cpp"]
    );
    assert_eq!(
        files::absolute_path("/p", "src/../README.md"),
        "/p/README.md"
    );
    assert_eq!(files::absolute_path("/p", "../x"), "");
}

#[test]
fn helpers_of_the_composer() {
    use brulion_codefiles::{
        language_for_path, mention_at, mention_end, review_comment, with_mention,
    };
    let at = mention_at("Popraw @src/ma", 14);
    assert_eq!(at.start, Some(7));
    assert_eq!(at.query, "src/ma");
    assert_eq!(
        with_mention("Popraw @src/ma", 14, "src/main.cpp").as_deref(),
        Some("Popraw @src/main.cpp ")
    );
    assert_eq!(mention_end("Popraw @src/ma", 14, "src/main.cpp"), 21);
    assert_eq!(
        review_comment("a.py", 1, 2, "x = 1\ny = 2", "Dlaczego?"),
        "a.py:1-2\n```python\nx = 1\ny = 2\n```\nDlaczego?"
    );
    let abc: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
    assert_eq!(files::with_recent(&abc, "b", 2), ["b", "a"]);
    assert_eq!(files::with_recent(&[], "x", 5), ["x"]);
    assert!(files::recent_key("/a/b").starts_with("code/recentFiles/"));
    assert_eq!(files::recent_key("/a/b"), files::recent_key("/a/b/"));
    assert_ne!(files::recent_key("/a/b"), files::recent_key("/a/c"));
    assert_eq!(
        files::recent_key("/a/b").len(),
        "code/recentFiles/".len() + 16
    );
    assert_eq!(files::file_icon("a/b.png", false), "image");
    assert_eq!(files::file_icon("a/b", true), "folder");
    assert_eq!(files::file_icon("a/b.rs", false), "code");
    assert_eq!(files::file_icon("notes.md", false), "file-text");
    assert_eq!(language_for_path("x.tsx"), "tsx");
}

// ---- The code highlighter -------------------------------------------------------------------------

/// What Qt's `QSyntaxHighlighter` does with a `QTextDocument`: the blocks from the first changed
/// one are highlighted again (here: to the end — the text only grows or is replaced), each in the
/// state the block before it left.
#[derive(Default)]
struct Blocks {
    text: String,
    states: Vec<i32>,
    spans: Vec<Vec<(CodeSpan, TokenFormat)>>,
}

impl Blocks {
    fn block_count(&self) -> usize {
        self.text.split('\n').count()
    }

    fn highlight_from(&mut self, h: &mut CodeHighlighter, first: usize) {
        let lines: Vec<String> = self.text.split('\n').map(str::to_string).collect();
        self.states.resize(lines.len(), NO_STATE);
        self.spans.resize(lines.len(), Vec::new());
        for (b, line) in lines.iter().enumerate().skip(first) {
            let previous = if b == 0 { NO_STATE } else { self.states[b - 1] };
            let (spans, state) = h.highlight_block(line, previous);
            self.states[b] = state;
            self.spans[b] = spans;
        }
    }

    fn apply(&mut self, h: &mut CodeHighlighter, change: TextChange) {
        match change {
            TextChange::None => {}
            TextChange::Append(more) => {
                let first = self.block_count() - 1;
                self.text.push_str(&more);
                self.highlight_from(h, first);
            }
            TextChange::Replace(text) => {
                self.text = text;
                self.states.clear();
                self.spans.clear();
                self.highlight_from(h, 0);
            }
        }
    }

    fn colour_at(&self, line: usize, byte: usize) -> Option<String> {
        self.spans[line]
            .iter()
            .find(|(s, _)| byte >= s.from && byte < s.from + s.length)
            .and_then(|(_, f)| f.colour.clone())
    }

    fn italic_at(&self, line: usize, byte: usize) -> bool {
        self.spans[line]
            .iter()
            .any(|(s, f)| byte >= s.from && byte < s.from + s.length && f.italic)
    }
}

#[test]
fn a_code_block_is_coloured_as_it_streams() {
    let mut h = CodeHighlighter::new();
    let mut doc = Blocks::default();
    assert!(h.set_palette(palette(&[
        ("keyword", "#c3a6ff"),
        ("string", "#9bd8a9"),
        ("comment", "#85858e"),
    ])));
    assert!(h.set_language("py"));
    assert_eq!(h.lexer(), "python");
    let change = h.attach("");
    doc.apply(&mut h, change);
    let change = h.set_text("def żółw():\n    return \"ok\"  # dobrze");
    assert_eq!(
        change,
        TextChange::Replace("def żółw():\n    return \"ok\"  # dobrze".to_string())
    );
    doc.apply(&mut h, change);
    assert_eq!(doc.text, h.text());
    assert_eq!(doc.colour_at(0, 0).as_deref(), Some("#c3a6ff")); // def
    assert_eq!(doc.colour_at(1, 11).as_deref(), Some("#9bd8a9")); // "ok"
    assert_eq!(doc.colour_at(1, 18).as_deref(), Some("#85858e")); // # dobrze
    assert!(doc.italic_at(1, 18));
    // Streaming: 200 lines in chunks of a few characters lex about one line per chunk each.
    let mut text = h.text().to_string();
    let before = h.lines_lexed();
    let mut chunks = 0;
    for _ in 0..200 {
        for piece in ["\nx = ", "\"a", "b\" ", "if", " y"] {
            text.push_str(piece);
            let change = h.set_text(&text);
            assert!(matches!(change, TextChange::Append(_)));
            doc.apply(&mut h, change);
            chunks += 1;
        }
    }
    assert_eq!(doc.text, text);
    assert_eq!(doc.block_count(), 202);
    let lexed = h.lines_lexed() - before;
    assert!(
        lexed <= 2 * chunks,
        "{lexed} lines lexed for {chunks} chunks"
    );
    assert_eq!(doc.colour_at(201, 4).as_deref(), Some("#9bd8a9")); // "ab"
    assert_eq!(doc.colour_at(201, 9).as_deref(), Some("#c3a6ff")); // if
    // A state carried over lines: a triple-quoted string opened above colours the next line.
    let change = h.set_text("s = \"\"\"\nżółw\n\"\"\"\nreturn");
    assert!(matches!(change, TextChange::Replace(_)));
    doc.apply(&mut h, change);
    assert_eq!(doc.block_count(), 4);
    assert_eq!(doc.colour_at(1, 0).as_deref(), Some("#9bd8a9"));
    assert_eq!(doc.colour_at(3, 0).as_deref(), Some("#c3a6ff"));
    // An unknown language: no colours, the text as it is.
    assert!(h.set_language("text"));
    assert!(h.lexer().is_empty());
    let same = h.text().to_string();
    doc.apply(&mut h, TextChange::Replace(same));
    assert!(doc.colour_at(3, 0).is_none());
    assert!(h.tints().is_empty());
    // A diff: its added and removed lines as runs to tint, the file headers not.
    assert!(h.set_language("diff"));
    let diff = "--- a/units.py\n+++ b/units.py\n@@ -1,3 +1,4 @@\n ML = 1\n-TSP = 5\n+TSP = 4.93\n+TBSP = 14.79\n end";
    let change = h.set_text(diff);
    doc.apply(&mut h, change);
    assert_eq!(
        h.tints(),
        [
            Tint {
                from: 4,
                count: 1,
                kind: "deleted"
            },
            Tint {
                from: 5,
                count: 2,
                kind: "inserted"
            }
        ]
    );
    assert_eq!(
        diff_tints("diff", "+a\n+b\n-c\n"),
        [
            Tint {
                from: 0,
                count: 2,
                kind: "inserted"
            },
            Tint {
                from: 2,
                count: 1,
                kind: "deleted"
            }
        ]
    );
    assert!(diff_tints("python", "+a").is_empty());
    assert!(diff_tints("diff", "").is_empty());
}

#[test]
fn a_palette_colour_that_is_no_colour_keeps_the_text_colour() {
    let mut h = CodeHighlighter::new();
    assert!(h.set_palette(palette(&[
        ("keyword", "nie kolor"),
        ("string", "#80ff0000")
    ])));
    assert!(!h.set_palette(palette(&[
        ("keyword", "nie kolor"),
        ("string", "#80ff0000")
    ])));
    assert!(h.format_of(CodeToken::Keyword).is_none());
    assert_eq!(
        h.format_of(CodeToken::String).unwrap().colour.as_deref(),
        Some("#80ff0000")
    );
    // Comments are italic even without a colour.
    assert!(h.format_of(CodeToken::Comment).unwrap().italic);
}

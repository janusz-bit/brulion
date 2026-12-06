//! Tables in the editor — the C++'s `tests/app/editor/tst_editor_tables.cpp` (all but the
//! chart's: `chartData` is the model's chart role, not in Rust yet, and `chartView` draws) and the
//! table functions of `tst_editor_controller.cpp` (`tables`, `tableRowsAndColumnsInPlace`,
//! `theAlignmentAColumnHasChangesNothing`, `aTableKeepsItsLastColumnAndStaysATableWithoutRows`,
//! `aTableInCrlfNoteKeepsItsLineEndings`, `typingAfterAStructuralEditIsItsOwnStep`,
//! `tableCellsAreRendered`, `tableCellTokens`, `tableCellTokensKeepTheTable`,
//! `tableCellDayLinksArePageLinks`, `tableCellTypingIsSavedAndOneUndoStep`), every row. Plus the
//! browser's CSV picker and download (the C++ runs them only in the browser build), and property
//! tests: random table edits keep the block a table and undo gives the exact bytes back.

use std::rc::Rc;
use std::sync::LazyLock;

use brulion_app_editor::clipboard::{self, Clipboard, ClipboardMode, MemoryClipboard};
use brulion_app_editor::controller::{ControllerEvent, PageController};
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::{EditorHost, HostEvent, PickedFile, ValueMap};
use brulion_app_editor::model::{ModelEvent, TableData};
use brulion_markdown::Value;
use proptest::prelude::*;
use regex::Regex;

// --- The fixtures ---------------------------------------------------------------------------------

struct Fixture {
    host: Rc<FakeEditorHost>,
    page: PageController,
    path: String,
}

impl Fixture {
    fn at(content: &str, path: &str, now: &str) -> Self {
        let host = Rc::new(FakeEditorHost::new());
        host.set_file(path, content);
        let mut page = PageController::new();
        page.set_now(now);
        page.set_save_delay(0);
        page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
        page.set_path(path);
        Fixture {
            host,
            page,
            path: path.to_owned(),
        }
    }

    /// tst_editor_tables' fixture: "Tabele.md" on 2026-11-03.
    fn tables(content: &str) -> Self {
        Self::at(content, "Tabele.md", "2026-11-03 10:00")
    }

    /// tst_editor_controller's fixture: "Notatki/Strona.md" on 2026-10-15, with "Inna.md".
    fn controller(content: &str) -> Self {
        let f = Self::at(content, "Notatki/Strona.md", "2026-10-15 10:00");
        f.host.set_file(
            "Inna.md",
            "- Blok z innej strony #inne ^inny1\n- Drugi blok\n",
        );
        f
    }

    fn text(&self) -> String {
        self.page.text()
    }

    fn file(&self) -> String {
        self.host.file(&self.path)
    }

    fn view(&self, row: usize) -> &'static str {
        self.page.blocks().row(row).unwrap().view
    }

    fn row_of(&self, view: &str) -> isize {
        (0..self.page.blocks().count())
            .find(|&r| self.view(r) == view)
            .map_or(-1, |r| r as isize)
    }

    fn table(&self, row: isize) -> TableData {
        self.page
            .blocks()
            .table_data_at(row as usize)
            .expect("a table")
    }

    fn first_column(&self, row: isize) -> Vec<String> {
        self.table(row)
            .rows
            .iter()
            .map(|r| r[0].text.clone())
            .collect()
    }

    fn row_texts(&self, row: isize, r: usize) -> Vec<String> {
        self.table(row).rows[r]
            .iter()
            .map(|c| c.text.clone())
            .collect()
    }

    /// The host's signals pumped into the page (QTRY on host signals).
    fn pump(&mut self) {
        for e in self.host.take_events() {
            self.page.handle_host_event(&e);
        }
    }
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| (*x).to_owned()).collect()
}

/// A clipboard of this test's thread (`installQtClipboard()` over the offscreen platform).
fn install_clipboard() -> Rc<MemoryClipboard> {
    let board = Rc::new(MemoryClipboard::new());
    clipboard::set_clipboard(Some(board.clone() as Rc<dyn Clipboard>));
    board
}

/// Only "\r\n" line breaks (`!contains(QRegularExpression("[^\r]\n"))`).
fn only_crlf(text: &str) -> bool {
    let b = text.as_bytes();
    (1..b.len()).all(|i| b[i] != b'\n' || b[i - 1] == b'\r')
}

fn undo_times(page: &mut PageController, n: usize) {
    for _ in 0..n {
        page.undo();
    }
}

const CONTENT: &str = "# Zakupy\n\n| Pozycja | Ilość | Cena |\n|:--|--:|--:|\n| Żółta farba | 2 | 40 |\n\
                       | Wałek \\| mały | 3 | 12,50 |\n| Ćwieki | 100 | 0,10 |\n| Łata | 1 | 89 |\n\
                       | Suma | | =sum(above) |\n\nKoniec strony.\n";

// --- tst_editor_tables ----------------------------------------------------------------------------

/// `<br>` in a cell (GFM's line break, also `<br/>`, `<br />`, any case): a header's lines one
/// under the other — the header row as tall as its most, up to three —, a body cell's one after
/// another; the file keeps the tags.
#[test]
fn line_breaks_in_cells() {
    let content = "| Imię i<br>nazwisko | 1<br/>Nd | 2<BR />Pn<br>x<br>y |\n|---|---|---|\n| Żółć<br>Gęś | x | 8 |\n";
    let f = Fixture::tables(content);
    let row = f.row_of("table");
    assert!(row >= 0);
    let table = f.table(row);
    assert_eq!(table.header_lines, 3); // "2 / Pn / x / y": four lines, three shown
    assert!(
        table.header_html[0].contains("Imię i<br/>nazwisko"),
        "{}",
        table.header_html[0]
    );
    assert!(
        table.header_html[1].contains("1<br/>Nd"),
        "{}",
        table.header_html[1]
    );
    assert!(!table.header_html[0].contains("&lt;br"));
    let body = &table.rows[0][0];
    assert_eq!(body.text, "Żółć<br>Gęś");
    assert!(!body.html.contains("br"), "{}", body.html);
    assert_eq!(body.plain, "Żółć Gęś");
    assert_eq!(f.text(), content);
    // A table without one: a header of one line.
    let plain = Fixture::tables("| A | B |\n|---|---|\n| 1 | 2 |\n");
    assert_eq!(plain.table(plain.row_of("table")).header_lines, 1);
}

#[test]
fn sort() {
    let mut f = Fixture::tables(CONTENT);
    let row = f.row_of("table");
    assert!(row >= 0);
    assert!(f.page.sort_table(row, 0, false));
    assert_eq!(
        f.first_column(row),
        s(&["Ćwieki", "Łata", "Wałek | mały", "Żółta farba", "Suma"])
    );
    // The rows keep their lines (the escaped pipe too), the rest of the page is as it was.
    assert_eq!(
        f.text(),
        "# Zakupy\n\n| Pozycja | Ilość | Cena |\n|:--|--:|--:|\n| Ćwieki | 100 | 0,10 |\n\
         | Łata | 1 | 89 |\n| Wałek \\| mały | 3 | 12,50 |\n| Żółta farba | 2 | 40 |\n\
         | Suma | | =sum(above) |\n\nKoniec strony.\n"
    );
    // Numbers by value, descending.
    assert!(f.page.sort_table(row, 2, true));
    assert_eq!(
        f.first_column(row),
        s(&["Łata", "Żółta farba", "Wałek | mały", "Ćwieki", "Suma"])
    );
    assert!(!f.page.sort_table(row, 2, true)); // in that order already
    assert!(!f.page.sort_table(row, 7, false));
    assert!(!f.page.sort_table(row, -1, false)); // (Rust: a negative column)
    assert!(!f.page.sort_table(0, 0, false)); // the heading is no table
    // Each sort one undo step; back byte for byte.
    undo_times(&mut f.page, 2);
    assert_eq!(f.text(), CONTENT);
}

#[test]
fn sort_crlf() {
    let crlf = CONTENT.replace('\n', "\r\n");
    let mut f = Fixture::tables(&crlf);
    let row = f.row_of("table");
    assert!(f.page.sort_table(row, 1, false));
    assert!(f.text().contains(
        "| Łata | 1 | 89 |\r\n| Żółta farba | 2 | 40 |\r\n| Wałek \\| mały | 3 | 12,50 |"
    ));
    assert!(only_crlf(&f.text()));
    f.page.undo();
    assert_eq!(f.text(), crlf);
}

#[test]
fn filters() {
    let mut f = Fixture::tables(CONTENT);
    let row = f.row_of("table");
    assert!(!f.table(row).filtering);
    assert_eq!(f.table(row).shown_count, 5);
    f.page.set_table_filter_open(row, true);
    assert!(f.table(row).filtering);
    f.page.set_table_filter(row, 2, "> 20");
    assert_eq!(f.table(row).shown, vec![true, false, false, true, true]); // the summary row stays
    assert_eq!(f.table(row).shown_count, 3);
    assert_eq!(f.table(row).filters, s(&["", "", "> 20"]));
    f.page.set_table_filter(row, 0, "zolta");
    assert_eq!(f.table(row).shown_count, 2);
    // Nothing written, nothing to undo.
    assert_eq!(f.text(), CONTENT);
    assert!(!f.page.can_undo());
    // The filters last through edits of the table; closing the row clears them.
    f.page.set_table_cell(row, 2, 2, "25", false);
    assert_eq!(f.table(row).shown_count, 2);
    f.page.set_table_filter_open(row, false);
    assert_eq!(f.table(row).shown_count, 5);
    assert_eq!(f.table(row).filters, s(&["", "", ""]));
    // Out of range: nothing.
    f.page.set_table_filter(-1, 0, "x");
    f.page.set_table_filter(row, -1, "x");
    assert_eq!(f.table(row).filters, s(&["", "", ""]));
}

#[test]
fn cell_range() {
    let board = install_clipboard();
    let mut f = Fixture::tables(CONTENT);
    let row = f.row_of("table");
    assert!(row >= 0);
    // Copy: TSV (the formula's result), Markdown (a table of its own); nothing is written.
    assert_eq!(
        f.page.table_cells_text(row, &[1, 2], 1, 2, "tsv"),
        "3\t12,50\n100\t0,10"
    );
    assert_eq!(
        f.page.table_cells_text(row, &[-1, 0], 0, 0, "tsv"),
        "Pozycja\nŻółta farba"
    );
    let sum = f.page.table_cells_text(row, &[4], 0, 2, "tsv");
    assert!(sum.starts_with("Suma\t\t141"), "{sum}");
    assert_eq!(
        f.page.table_cells_text(row, &[0, 1], 0, 1, "markdown"),
        "| Pozycja       | Ilość |\n| :------------ | ----: |\n| Żółta farba   |     2 |\n| Wałek \\| mały |     3 |"
    );
    assert!(f.page.table_cells_text(0, &[0], 0, 0, "tsv").is_empty()); // the heading is no table
    assert!(f.page.table_cells_text(row, &[], 0, 0, "tsv").is_empty());
    assert!(f.page.copy_table_cells(row, &[0, 1], 0, 1, "tsv", false).ok);
    assert_eq!(
        board.text(ClipboardMode::Clipboard),
        "Żółta farba\t2\nWałek | mały\t3"
    );
    assert_eq!(f.text(), CONTENT);
    assert!(!f.page.can_undo());

    // Cut: copied, then emptied, one undo step.
    assert!(f.page.copy_table_cells(row, &[2, 3], 1, 2, "tsv", true).ok);
    assert_eq!(board.text(ClipboardMode::Clipboard), "100\t0,10\n1\t89");
    assert!(
        !f.text().contains("0,10") && !f.text().contains("89") && f.text().contains("| Ćwieki"),
        "{}",
        f.text()
    );
    f.page.undo();
    assert_eq!(f.text(), CONTENT);

    // Clear.
    assert_eq!(f.page.clear_table_cells(row, &[0, 1], 1, 2), 4);
    assert_eq!(f.page.clear_table_cells(row, &[0, 1], 1, 2), 0); // nothing left: no new step
    f.page.undo();
    assert_eq!(f.text(), CONTENT);
    assert!(!f.page.can_undo());

    // Paste: TSV from the top-left cell, one undo step; rows are added for the rest.
    let r = f.page.paste_table_cells(
        row,
        &[3, 4],
        0,
        1,
        1,
        "Młotek\t4\t30\nPiła\t1\t99\nŻelazko\t2\t50\n",
    );
    assert!(r.ok);
    assert_eq!(r.cells, 9);
    assert_eq!(r.rows_added, 1);
    assert_eq!(r.rows, 3);
    assert_eq!(r.columns, 3);
    let t = f.text();
    assert!(
        t.contains("| Młotek") && t.contains("| Piła") && t.contains("| Żelazko"),
        "{t}"
    );
    assert!(t.ends_with("\n\nKoniec strony.\n"));
    f.page.undo();
    assert_eq!(f.text(), CONTENT);
    // A column too many is left out and said; a Markdown table is read as a grid.
    let r = f.page.paste_table_cells(
        row,
        &[0],
        1,
        1,
        1,
        "| a | b | c |\n| --- | --- | --- |\n| 1 | 2 | 3 |",
    );
    assert_eq!(r.columns_cut, 1);
    assert_eq!(r.cells, 4);
    f.page.undo();
    // One value over a selection fills it.
    let r = f.page.paste_table_cells(row, &[0, 1], 1, 2, 2, "7");
    assert_eq!(r.cells, 4);
    f.page.undo();
    assert_eq!(f.text(), CONTENT);
    // Nothing to paste, no such cell: nothing written.
    assert!(!f.page.paste_table_cells(row, &[0], 0, 1, 1, "").ok);
    assert!(!f.page.paste_table_cells(row, &[0], 9, 1, 1, "x").ok);
    assert!(!f.page.paste_table_cells(0, &[0], 0, 1, 1, "x").ok);
    assert!(
        !f.page
            .paste_table_cells(row, &[0], 0, 1, 1, "Żółta farba")
            .ok
    ); // the same text
    assert_eq!(f.text(), CONTENT);
    assert!(!f.page.can_undo());
    assert_eq!(f.page.pasted_cell_count("a\tb\nc\td"), 4);
    assert_eq!(f.page.pasted_cell_count("jedna linia"), 1);
    assert_eq!(f.page.pasted_cell_count(""), 0);
}

#[test]
fn cell_range_crlf() {
    let crlf = CONTENT.replace('\n', "\r\n");
    let mut f = Fixture::tables(&crlf);
    let row = f.row_of("table");
    let rows = [0, 1];
    assert!(
        f.page
            .paste_table_cells(row, &rows, 1, 1, 1, "8\t9\n10\t11")
            .ok
    );
    assert!(
        f.text()
            .contains("| Wałek \\| mały |    10 |          11 |\r\n"),
        "{}",
        f.text()
    );
    assert!(only_crlf(&f.text()));
    f.page.undo();
    assert_eq!(f.text(), crlf);
    assert_eq!(f.page.clear_table_cells(row, &rows, 0, 0), 2);
    assert!(only_crlf(&f.text()));
    f.page.undo();
    assert_eq!(f.text(), crlf);
}

#[test]
fn cell_range_read_only() {
    install_clipboard();
    let mut f = Fixture::tables(CONTENT);
    f.page.set_read_only(true);
    let row = f.row_of("table");
    assert_eq!(f.page.clear_table_cells(row, &[0], 0, 0), 0);
    let r = f.page.paste_table_cells(row, &[0], 0, 1, 1, "x");
    assert!(!r.ok);
    assert!(r.read_only);
    assert!(!f.page.copy_table_cells(row, &[0], 0, 0, "tsv", true).ok);
    assert_eq!(
        f.page.copy_table_cells(row, &[0], 0, 0, "tsv", true).reason,
        "readingMode"
    );
    assert_eq!(f.text(), CONTENT);
    // Copying is not writing.
    assert!(f.page.copy_table_cells(row, &[0], 0, 0, "tsv", false).ok);
}

#[test]
fn csv_out() {
    let board = install_clipboard();
    let mut f = Fixture::tables(CONTENT);
    let row = f.row_of("table");
    let csv = f.page.table_csv(row);
    assert!(
        csv.starts_with("Pozycja,Ilość,Cena\r\nŻółta farba,2,40\r\nWałek | mały,3,\"12,50\"\r\n"),
        "{csv}"
    );
    assert!(csv.contains("Suma,,\"141,")); // the formula's result (40 + 12,5 + 0,1 + 89)
    assert!(f.page.table_csv(0).is_empty());
    assert!(f.page.copy_table_csv(row));
    assert_eq!(board.text(ClipboardMode::Clipboard), csv);
    assert_eq!(f.page.table_csv_file_name(row), "Tabele.csv");
    f.host.add_user_folder("file:///tmp/eksport");
    let url = "file:///tmp/eksport/tabela.csv";
    assert!(f.page.save_table_csv(row, url));
    let data = f.host.user_file(url).unwrap();
    assert!(data.starts_with(b"\xEF\xBB\xBF")); // spreadsheets read UTF-8 with it
    assert_eq!(String::from_utf8(data[3..].to_vec()).unwrap(), csv);
    assert!(!f.page.save_table_csv(0, url));
    assert!(
        !f.page
            .save_table_csv(row, "file:///tmp/eksport/nie/ma/takiego.csv")
    );
    assert!(!f.page.save_table_csv(row, "")); // (Rust: no URL)
    assert!(!f.page.download_table_csv(row)); // (the browser only)
    // (A clipboard that refuses: not copied.)
    clipboard::set_clipboard(Some(Rc::new({
        let b = MemoryClipboard::new();
        b.set_refuses(true);
        b
    }) as Rc<dyn Clipboard>));
    assert!(!f.page.copy_table_csv(row));
    clipboard::set_clipboard(None);
    assert!(!f.page.copy_table_csv(row));
    f.pump();
}

#[test]
fn csv_out_in_the_browser() {
    let f = Fixture::tables(CONTENT);
    f.host.set_browser(true);
    let row = f.row_of("table");
    assert!(f.page.download_table_csv(row));
    let downloads = f.host.downloads();
    assert_eq!(downloads.len(), 1);
    assert_eq!(downloads[0].0, "Tabele.csv");
    assert!(
        downloads[0]
            .1
            .starts_with(b"\xEF\xBB\xBFPozycja,Ilo\xC5\x9B\xC4\x87,Cena\r\n")
    );
    assert!(!f.page.download_table_csv(0)); // no table
    // A page without a title: sanitizeFileName() gives "Untitled" (the C++'s "Tabela" / "Table"
    // for an empty name is never reached; kept as it is).
    let mut untitled = Fixture::at("| a |\n|---|\n", ".md", "2026-11-03 10:00");
    assert_eq!(untitled.page.table_csv_file_name(0), "Untitled.csv");
    untitled.page.set_locale("en");
    assert_eq!(untitled.page.table_csv_file_name(0), "Untitled.csv");
}

#[test]
fn csv_in() {
    let mut f = Fixture::tables("# Import\n\n- \n");
    let empty = 1;
    let r = f.page.insert_csv_table(
        empty,
        "\u{feff}Miasto;Ludność\r\nŁódź;\"655 279\"\r\nGdańsk;486 345\r\n",
    );
    assert!(r.row >= 0);
    assert!(!r.truncated);
    let row = f.row_of("table");
    assert!(row >= 0);
    assert_eq!(f.first_column(row), s(&["Łódź", "Gdańsk"]));
    // One undo step back.
    f.page.undo();
    assert_eq!(f.text(), "# Import\n\n- \n");
    // A file, read as UTF-8 or windows-1250.
    let url = "file:///tmp/import/dane.csv";
    f.host.set_user_file(
        url,
        b"Imi\xea,Miasto\nJ\xf3zef,\xa3\xf3d\x9f\n\xafaneta,Gda\xf1sk\n",
    ); // ę ó Ł ź Ż ń
    assert!(f.page.insert_csv_file(empty, url).row >= 0);
    assert!(f.text().contains("| Imię   | Miasto |"), "{}", f.text());
    assert!(f.text().contains("| Józef  | Łódź   |"));
    assert!(f.text().contains("| Żaneta | Gdańsk |"));
    // Nothing to read: nothing inserted.
    let before = f.text();
    assert_eq!(f.page.insert_csv_table(empty, "\n\n").row, -1);
    assert_eq!(
        f.page
            .insert_csv_file(empty, "file:///tmp/import/brak.csv")
            .row,
        -1
    );
    assert_eq!(f.page.insert_csv_file(empty, "").row, -1);
    // (Rust: a file above the bound is not read.)
    let big = "file:///tmp/import/duży.csv";
    f.host.set_user_file(
        big,
        &vec![b'a'; brulion_app_editor::controller::tables::MAX_CSV_FILE_BYTES as usize + 1],
    );
    assert_eq!(f.page.insert_csv_file(empty, big).row, -1);
    assert_eq!(f.text(), before);
    assert!(!f.page.pick_csv_in_browser(empty));
    // Reading mode: refused.
    f.page.set_read_only(true);
    assert_eq!(
        f.page.insert_csv_table(empty, "a,b\n1,2\n").reason,
        "readingMode"
    );
    assert_eq!(f.page.insert_csv_file(empty, url).reason, "readingMode");
    assert_eq!(f.text(), before);
}

/// (The C++ runs the picker only in the browser build: `pickCsvInBrowser` and its callback.)
#[test]
fn csv_in_through_the_browsers_picker() {
    let mut f = Fixture::tables("# Import\n\n- pierwszy\n- \n");
    f.host.set_browser(true);
    f.page.take_events();
    // Picked: inserted after the block the picker was opened for, even when it moved meanwhile.
    assert!(f.page.pick_csv_in_browser(1));
    let ticket = f.host.open_picks()[0];
    f.page.set_edit_text(1, "pierwszy blok", -1);
    f.host.answer_pick(
        ticket,
        vec![PickedFile {
            name: "Miasta.csv".into(),
            data: Some("Miasto,Kod\nŁódź,90\n".as_bytes().to_vec()),
        }],
    );
    f.pump();
    let inserted = f
        .page
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            ControllerEvent::CsvTableInserted { row, truncated } => Some((row, truncated)),
            _ => None,
        })
        .expect("inserted");
    assert!(inserted.0 >= 0 && !inserted.1);
    assert!(f.text().contains("| Łódź   | 90  |"), "{}", f.text());
    // A file not read (too large): failed, named.
    assert!(f.page.pick_csv_in_browser(1));
    let ticket = f.host.open_picks()[0];
    f.host.answer_pick(
        ticket,
        vec![PickedFile {
            name: "Ogromny.csv".into(),
            data: None,
        }],
    );
    f.pump();
    assert!(
        f.page
            .take_events()
            .contains(&ControllerEvent::CsvTableFailed("Ogromny.csv".into()))
    );
    // Nothing in it: failed too.
    assert!(f.page.pick_csv_in_browser(1));
    let ticket = f.host.open_picks()[0];
    f.host.answer_pick(
        ticket,
        vec![PickedFile {
            name: "Pusty.csv".into(),
            data: Some(b"\n".to_vec()),
        }],
    );
    f.pump();
    assert!(
        f.page
            .take_events()
            .contains(&ControllerEvent::CsvTableFailed("Pusty.csv".into()))
    );
    // Cancelled: nothing.
    let before = f.text();
    assert!(f.page.pick_csv_in_browser(1));
    let ticket = f.host.open_picks()[0];
    f.host.answer_pick(ticket, Vec::new());
    f.pump();
    assert!(!f.page.take_events().iter().any(|e| matches!(
        e,
        ControllerEvent::CsvTableInserted { .. } | ControllerEvent::CsvTableFailed(_)
    )));
    // Another picker's answer, or one already given: nothing.
    f.page.handle_host_event(&HostEvent::FilesPicked {
        ticket,
        files: vec![PickedFile {
            name: "x.csv".into(),
            data: Some(b"a,b\n".to_vec()),
        }],
    });
    assert_eq!(f.text(), before);
    // Reading mode: no picker.
    f.page.set_read_only(true);
    assert!(!f.page.pick_csv_in_browser(1));
    assert!(f.host.open_picks().is_empty());
}

// --- tst_editor_controller ------------------------------------------------------------------------

#[test]
fn tables() {
    let mut f = Fixture::controller(
        "Przed\n\n| Pozycja | Cena |\n| --- | ---: |\n| Płytki | 89 |\n| Suma | =sum(above) |\n\nPo\n",
    );
    assert_eq!(f.view(1), "table");
    assert_eq!(f.table(1).rows[1][1].display, "89");
    f.page.set_table_cell(1, 0, 1, "100", false);
    assert_eq!(f.table(1).rows[1][1].display, "100");
    assert!(f.text().starts_with("Przed\n\n"));
    assert!(f.text().ends_with("\n\nPo\n"));
    f.page.add_table_row(1);
    f.page.add_table_column(1);
    let data = f.table(1);
    assert_eq!(data.header, s(&["Pozycja", "Cena", "Kolumna 3"]));
    assert_eq!(data.rows.len(), 3);
    f.page.set_table_cell(1, -1, 0, "Rzecz", false);
    assert_eq!(f.table(1).header[0], "Rzecz");
    f.page.remove_table_row(1, 2);
    assert_eq!(f.table(1).rows.len(), 2);
    f.page.set_table_cell(1, 99, 0, "x", false); // out of range: nothing
    undo_times(&mut f.page, 5);
    assert_eq!(
        f.text(),
        "Przed\n\n| Pozycja | Cena |\n| --- | ---: |\n| Płytki | 89 |\n| Suma | =sum(above) |\n\nPo\n"
    );
}

#[test]
fn table_rows_and_columns_in_place() {
    let content = "Przed\n\n| Pozycja | Cena |\n| --- | ---: |\n| Płytki | 89 |\n| Żółta farba | =B1*2 |\n\nPo\n";
    let mut f = Fixture::controller(content);

    f.page.insert_table_row(1, 0);
    assert_eq!(f.row_texts(1, 0), s(&["", ""]));
    assert_eq!(f.row_texts(1, 2), s(&["Żółta farba", "=B2*2"])); // follows "Płytki"
    assert_eq!(f.table(1).rows[2][1].display, "178");

    f.page.move_table_row(1, 1, 2);
    assert_eq!(f.row_texts(1, 1), s(&["Żółta farba", "=B3*2"]));
    assert_eq!(f.row_texts(1, 2), s(&["Płytki", "89"]));

    f.page.insert_table_column(1, 0);
    assert_eq!(f.table(1).header, s(&["Kolumna 3", "Pozycja", "Cena"]));
    assert_eq!(f.row_texts(1, 1), s(&["", "Żółta farba", "=C3*2"]));

    f.page.move_table_column(1, 0, 2);
    assert_eq!(f.table(1).header, s(&["Pozycja", "Cena", "Kolumna 3"]));
    assert_eq!(f.table(1).aligns, s(&["", "right", ""]));
    assert_eq!(f.row_texts(1, 1), s(&["Żółta farba", "=B3*2", ""]));

    // A name that is free: "Kolumna 3" is taken after one column less.
    f.page.remove_table_column(1, 0);
    assert_eq!(f.table(1).header, s(&["Cena", "Kolumna 3"]));
    f.page.add_table_column(1);
    assert_eq!(f.table(1).header, s(&["Cena", "Kolumna 3", "Kolumna 4"]));

    f.page.set_table_column_align(1, 1, "center");
    assert_eq!(f.table(1).aligns, s(&["right", "center", ""]));
    f.page.set_table_column_align(1, 1, "center"); // nothing new: no undo step
    f.page.set_table_column_align(1, 0, "");
    assert_eq!(f.table(1).aligns, s(&["", "center", ""]));

    // Out of range: nothing, and no undo step.
    f.page.insert_table_row(1, 99);
    f.page.move_table_row(1, 0, 99);
    f.page.insert_table_column(1, 99);
    f.page.remove_table_column(1, 99);
    f.page.move_table_column(1, 0, 99);
    f.page.set_table_column_align(1, 99, "left");
    f.page.set_table_column_align(1, -1, "left"); // (Rust: a negative column)
    f.page.insert_table_row(0, 0); // a paragraph: nothing

    assert!(f.text().starts_with("Przed\n\n"));
    assert!(f.text().ends_with("\n\nPo\n"));
    undo_times(&mut f.page, 8); // each edit above is one step
    assert_eq!(f.text(), content);
    for _ in 0..8 {
        f.page.redo();
    }
    assert_eq!(f.table(1).aligns, s(&["", "center", ""]));
}

#[test]
fn the_alignment_a_column_has_changes_nothing() {
    let content = "| A | B |\n|---|---:|\n| 1 | 2 |\n"; // not as Brulion lays tables out
    let mut f = Fixture::controller(content);
    f.page.set_table_column_align(0, 1, "right");
    f.page.set_table_column_align(0, 0, "");
    assert_eq!(f.text(), content);
    assert!(!f.page.can_undo());
}

#[test]
fn a_table_keeps_its_last_column_and_stays_a_table_without_rows() {
    let content = "| Jedna |\n| --- |\n| ą |\n";
    let mut f = Fixture::controller(content);
    f.page.remove_table_column(0, 0);
    assert_eq!(f.text(), content);
    f.page.remove_table_row(0, 0);
    assert_eq!(f.view(0), "table");
    assert_eq!(f.table(0).rows.len(), 0);
    f.page.insert_table_row(0, 0);
    assert_eq!(f.table(0).rows.len(), 1);
}

#[test]
fn a_table_in_crlf_note_keeps_its_line_endings() {
    let mut f =
        Fixture::controller("Przed\r\n\r\n| A | B |\r\n| --- | --- |\r\n| 1 | 2 |\r\n\r\nPo\r\n");
    f.page.move_table_column(1, 0, 1);
    let saved = f.text();
    assert!(only_crlf(&saved), "{saved}");
    assert!(saved.contains("| B   | A   |"));
}

#[test]
fn typing_after_a_structural_edit_is_its_own_step() {
    let mut f = Fixture::controller("| A | B |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |\n");
    f.page.set_table_cell(0, 0, 0, "1a", true);
    f.page.move_table_row(0, 0, 1);
    f.page.set_table_cell(0, 0, 0, "3a", true);
    f.page.cancel_table_cell(0, 0, 0);
    let first = |f: &Fixture| f.table(0).rows[0][0].text.clone();
    assert_eq!(first(&f), "3"); // only the typing went, the row stays moved
    f.page.undo();
    assert_eq!(first(&f), "1a");
}

#[test]
fn table_cells_are_rendered() {
    let mut f = Fixture::controller(
        "| Rzecz | Cena |\n| --- | ---: |\n| **Płytki** z [[Inna]] #zakupy | 89 |\n| <b>x</b> ⏰ 2026-10-16 09:00 | =2*3 |\n| Brak [[Nie ma]] | =1+ |\n",
    );
    let data = f.table(0);
    let tiles = &data.rows[0][0];
    let html = &tiles.html;
    assert!(
        html.contains("<b>Płytki</b>")
            && html.contains("href=\"page:Inna\"")
            && html.contains("tag:zakupy"),
        "{html}"
    );
    // The visible text measures the column; the raw text stays what the cell editor edits.
    // "z" keeps the next word on its line (a no-break space, measured as such), and the tag's
    // tint pads it with a no-break space on both sides, which the column's width includes.
    assert_eq!(tiles.plain, "Płytki z\u{a0}Inna \u{a0}#zakupy\u{a0}");
    assert_eq!(tiles.text, "**Płytki** z [[Inna]] #zakupy");
    // Note text that looks like HTML stays text; chips render.
    let hostile = &data.rows[1][0].html;
    assert!(
        hostile.contains("&lt;b&gt;x&lt;/b&gt;") && !hostile.contains("<b>x"),
        "{hostile}"
    );
    assert!(hostile.contains("⏰&nbsp;jutro&nbsp;09:00"), "{hostile}");
    // Formula results are values (escaped), not Markdown.
    let six = &data.rows[1][1];
    assert_eq!(six.html, "6");
    assert_eq!(six.plain, "6");
    assert!(!data.rows[2][1].error.is_empty());
    assert_eq!(
        data.rows[2][1].html,
        brulion_qt::to_html_escaped(&data.rows[2][1].display)
    );
    // Header cells are rendered too.
    assert_eq!(data.header_html.len(), 2);
    assert_eq!(data.header_html[0], "Rzecz");
    // Theme colours and the index re-render the cells (a page that appears resolves its link).
    assert!(
        data.rows[2][0].html.to_lowercase().contains("#7a5ea3"),
        "{}",
        data.rows[2][0].html
    );
    f.page.take_model_events();
    let mut palette = ValueMap::new();
    palette.insert("link".into(), Value::from("#102030"));
    palette.insert("tagFg".into(), Value::from("#405060"));
    f.page.set_palette(palette);
    assert!(
        f.page
            .take_model_events()
            .iter()
            .any(|e| matches!(e, ModelEvent::Changed { .. }))
    );
    let data = f.table(0);
    assert!(data.rows[0][0].html.contains("#102030"));
    f.host.set_file("Nie ma.md", "- teraz jest\n");
    f.page.handle_host_event(&HostEvent::IndexChanged);
    let data = f.table(0);
    assert!(
        data.rows[2][0].html.contains("#102030"),
        "{}",
        data.rows[2][0].html
    );
}

static DATE_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"href="(date:\d+-\d+)""#).unwrap());
static TOKEN_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"href="((?:date|reminder|prio):\d+-\d+)""#).unwrap());

#[test]
fn table_cell_tokens() {
    let mut f =
        Fixture::controller("| Co | Kiedy |\n| --- | --- |\n| Przegląd | 📅 2026-10-20 |\n");
    let cell_html = f.table(0).rows[0][1].html.clone();
    let url = DATE_LINK
        .captures(&cell_html)
        .map(|c| c[1].to_owned())
        .unwrap_or_default();
    assert_eq!(url, "date:0-13"); // the cell's own range (UTF-16 units of the rendered text)
    let chip = f.page.table_cell_chip(0, 0, 1, &url).expect("a chip");
    assert_eq!(chip.chip.kind, "due");
    assert_eq!((chip.chip.from, chip.chip.to), (0, "📅 2026-10-20".len())); // (bytes of the cell)
    assert!(chip.dialog_at.is_none() && chip.context.is_none());
    assert!(f.page.table_cell_chip(0, 0, 0, &url).is_none()); // no date in that cell
    assert!(f.page.table_cell_chip(0, 0, 9, &url).is_none()); // (no such cell)
    assert!(f.page.table_cell_chip(0, 5, 1, &url).is_none());
    assert!(f.page.table_cell_chip(7, 0, 1, &url).is_none());
    assert!(f.page.table_cell_chip(0, 0, 1, "day:0-13").is_none()); // a day link is a page link
    assert!(f.page.apply_table_cell_token(
        0,
        0,
        1,
        chip.chip.from,
        chip.chip.to,
        "shift",
        &Value::from(7i64),
        &Value::from(0i64)
    ));
    assert_eq!(
        f.text(),
        "| Co | Kiedy |\n| --- | --- |\n| Przegląd | 📅 2026-10-27 |\n"
    );
    f.page.undo();
    assert_eq!(
        f.text(),
        "| Co | Kiedy |\n| --- | --- |\n| Przegląd | 📅 2026-10-20 |\n"
    );
    // (Nothing changes: false, no step.)
    assert!(!f.page.apply_table_cell_token(
        0,
        0,
        0,
        0,
        3,
        "shift",
        &Value::from(1i64),
        &Value::from(0i64)
    ));
    assert!(!f.page.apply_table_cell_token(
        0,
        3,
        1,
        0,
        3,
        "shift",
        &Value::from(1i64),
        &Value::from(0i64)
    ));
}

#[test]
fn table_cell_reminder_chips_carry_the_dialogs_data() {
    // (tableCellChip's addReminderDialogData: the default time for a reminder without one.)
    let f = Fixture::controller(
        "| Co | Kiedy |\n| --- | --- |\n| Zadzwonić do Łucji | ⏰ 2026-10-20 |\n| B | ⏰ 2026-10-21 18:30 #dom |\n",
    );
    for (r, at, context) in [
        (0usize, "2026-10-20 09:00", ""),
        (1, "2026-10-21 18:30", "#dom"),
    ] {
        let html = f.table(0).rows[r][1].html.clone();
        let url = TOKEN_LINK
            .captures(&html)
            .map(|c| c[1].to_owned())
            .unwrap_or_else(|| panic!("{html}"));
        let chip = f
            .page
            .table_cell_chip(0, r as i32, 1, &url)
            .expect("a chip");
        assert_eq!(chip.chip.kind, "reminder");
        assert_eq!(chip.dialog_at.as_deref(), Some(at));
        assert_eq!(chip.context.as_deref(), Some(context));
    }
}

#[test]
fn table_cell_tokens_keep_the_table() {
    // A hand-written table keeps its spacing: only the token's bytes change.
    let compact = "|Zadanie|Termin|\n|-|-|\n|Faktura|📅 2026-10-20|\n|Raport|x|\n";
    let aligned = "| Co       | Kiedy                |\n| -------- | -------------------- |\n| Przegląd | jutro 📅 2026-10-20 ⏫ |\n";
    let after_lunch = aligned.replace("📅 2026-10-20", "po obiedzie");
    let header = "Plan 📅 2026-10-20 | b\n--- | ---\nx | y\n";
    let escaped = "| a \\| b ⏰ 2026-10-20 09:00 | c |\n| --- | --- |\n| x | y |\n";
    let rows: Vec<(&str, String, i32, i32, &str, Value, String)> = vec![
        (
            "compact, a day later",
            compact.into(),
            0,
            1,
            "shift",
            Value::from(1i64),
            "|Zadanie|Termin|\n|-|-|\n|Faktura|📅 2026-10-21|\n|Raport|x|\n".into(),
        ),
        (
            "compact, removed",
            compact.into(),
            0,
            1,
            "remove",
            Value::Null,
            "|Zadanie|Termin|\n|-|-|\n|Faktura||\n|Raport|x|\n".into(),
        ),
        (
            "aligned, a week later",
            aligned.into(),
            0,
            1,
            "shift",
            Value::from(7i64),
            aligned.replace("20 ⏫", "27 ⏫"),
        ),
        (
            "aligned, priority",
            after_lunch.clone(),
            0,
            1,
            "priority",
            Value::from("low"),
            after_lunch.replace('⏫', "🔽"),
        ),
        (
            "header without outer pipes",
            header.into(),
            -1,
            0,
            "shift",
            Value::from(1i64),
            "Plan 📅 2026-10-21 | b\n--- | ---\nx | y\n".into(),
        ),
        (
            "escaped pipe in the cell",
            escaped.into(),
            -1,
            0,
            "alarm",
            Value::from(true),
            escaped.replace("⏰ ", "⏰! "),
        ),
    ];
    for (name, table, table_row, column, action, a, expected) in rows {
        let mut f = Fixture::controller(&table);
        let data = f.table(0);
        let html = if table_row < 0 {
            data.header_html[column as usize].clone()
        } else {
            data.rows[table_row as usize][column as usize].html.clone()
        };
        let url = TOKEN_LINK
            .captures(&html)
            .map(|c| c[1].to_owned())
            .unwrap_or_default();
        assert!(!url.is_empty(), "{name}: {html}");
        let chip = f
            .page
            .table_cell_chip(0, table_row, column, &url)
            .unwrap_or_else(|| panic!("{name}"));
        assert!(
            f.page.apply_table_cell_token(
                0,
                table_row,
                column,
                chip.chip.from,
                chip.chip.to,
                action,
                &a,
                &Value::from(0i64)
            ),
            "{name}"
        );
        assert_eq!(f.text(), expected, "{name}");
        f.page.undo();
        assert_eq!(f.text(), table, "{name}");
    }
}

#[test]
fn table_cell_day_links_are_page_links() {
    // A [[day]] in a cell opens the daily note (a page link with the link menu): its range would
    // name the cell's text, not the table's.
    let f = Fixture::controller("| Dzień | Notatka |\n|---|---|\n| [[2026-10-20]] | x |\n");
    let html = f.table(0).rows[0][0].html.clone();
    assert!(
        html.contains("href=\"page:2026-10-20\"") && !html.contains("day:"),
        "{html}"
    );
}

#[test]
fn table_cell_typing_is_saved_and_one_undo_step() {
    // A cell being typed in reaches the document (and the debounced save) at once — an app
    // suspended or closed with the cell still open loses nothing — and its typing is one undo
    // step per cell.
    let content = "| Pozycja | Cena |\n| --- | ---: |\n| Płytki | 89 |\n";
    let mut f = Fixture::controller(content);
    f.page.set_table_cell(0, 0, 0, "Ł", true);
    f.page.set_table_cell(0, 0, 0, "Łą", true);
    f.page.set_table_cell(0, 0, 0, "Łąka", true);
    assert!(f.file().contains("Łąka"), "{}", f.file());
    f.page.set_table_cell(0, 0, 1, "90", true); // another cell: another step
    f.page.set_table_cell(0, 0, 1, "901", true);
    assert!(f.file().contains("901"));
    f.page.undo();
    assert!(f.text().contains("Łąka"));
    assert!(f.text().contains("89"));
    f.page.undo();
    assert_eq!(f.text(), content);
    assert!(!f.page.can_undo());
    // Esc: the cell's typing is undone exactly (the table is reformatted by typing).
    f.page.set_table_cell(0, -1, 1, "Cena zł", true);
    f.page.set_table_cell(0, 0, 1, "9", true);
    f.page.set_table_cell(0, 0, 1, "99", true);
    f.page.cancel_table_cell(0, 0, 1);
    assert!(f.text().contains("Cena zł"));
    assert!(f.text().contains("89 |") && !f.text().contains("99"));
    f.page.cancel_table_cell(0, 0, 1); // nothing typed in this cell any more: no undo
    f.page.cancel_table_cell(0, -1, 0);
    assert!(f.text().contains("Cena zł"));
    f.page.undo();
    assert_eq!(f.text(), content);
}

#[test]
fn table_edits_are_refused_in_reading_mode() {
    // (Every table edit is refused with editRefused in reading mode; nothing written.)
    let content = "| A | B |\n| --- | --- |\n| 1 | 2 |\n";
    let mut f = Fixture::controller(content);
    f.page.set_read_only(true);
    f.page.take_events();
    f.page.set_table_cell(0, 0, 0, "x", false);
    f.page.set_table_cell(0, 0, 0, "x", true);
    f.page.add_table_row(0);
    f.page.add_table_column(0);
    f.page.insert_table_row(0, 0);
    f.page.remove_table_row(0, 0);
    f.page.move_table_row(0, 0, 0);
    f.page.insert_table_column(0, 0);
    f.page.remove_table_column(0, 0);
    f.page.move_table_column(0, 0, 1);
    f.page.set_table_column_align(0, 0, "left");
    assert!(!f.page.sort_table(0, 0, true));
    assert!(
        !f.page
            .apply_table_cell_token(0, 0, 0, 0, 1, "remove", &Value::Null, &Value::Null)
    );
    let refused = f
        .page
        .take_events()
        .iter()
        .filter(|e| **e == ControllerEvent::EditRefused)
        .count();
    assert_eq!(refused, 13);
    assert_eq!(f.text(), content);
    assert!(!f.page.can_undo());
}

#[test]
fn clipboard_cells() {
    // (pasteClipboardCells / clipboardCellCount: the paste of the clipboard's text.)
    let board = install_clipboard();
    let mut f = Fixture::tables(CONTENT);
    let row = f.row_of("table");
    assert_eq!(f.page.clipboard_cell_count(), 0);
    assert!(!f.page.paste_clipboard_cells(row, &[0], 0, 1, 1).ok);
    board.set_text("Młotek\t4\nPiła\t1", ClipboardMode::Clipboard);
    assert_eq!(f.page.clipboard_cell_count(), 4);
    let r = f.page.paste_clipboard_cells(row, &[0, 1], 0, 1, 1);
    assert!(r.ok && r.cells == 4 && !r.truncated);
    assert!(f.text().contains("| Młotek") && f.text().contains("| Piła"));
    f.page.undo();
    assert_eq!(f.text(), CONTENT);
    // Rust: the clipboard's text flavour only — another application's HTML is not converted to
    // Markdown first (the C++'s clipboardText() asks the host's htmlToMarkdown()).
    board.set_mime_data(
        brulion_app_editor::clipboard::MimeData::with_html(
            "a\tb",
            "<table><tr><td>x</td></tr></table>",
        ),
        ClipboardMode::Clipboard,
    );
    assert_eq!(f.page.clipboard_cell_count(), 2);
    // No clipboard: nothing.
    clipboard::set_clipboard(None);
    assert_eq!(f.page.clipboard_cell_count(), 0);
    assert!(!f.page.paste_clipboard_cells(row, &[0], 0, 1, 1).ok);
}

#[test]
fn table_cell_text() {
    // (BlockListModel::tableCellText: the styled runs a cell is drawn with.)
    let f =
        Fixture::controller("| Rzecz | Cena |\n| --- | ---: |\n| **Płytki** z [[Inna]] | 89 |\n");
    let runs = f.page.blocks().table_cell_text(0, "**Płytki** z [[Inna]]");
    assert!(runs.valid);
    assert!(runs.text.starts_with("Płytki z"), "{}", runs.text);
    assert!(runs.text.contains("Inna"));
    assert!(!runs.runs.is_empty());
    assert_eq!(
        f.page.blocks().table_cell_text(0, "   "),
        brulion_markdown::RenderedText::default()
    );
    assert_eq!(
        f.page.blocks().table_cell_text(9, "x"),
        brulion_markdown::RenderedText::default()
    );
}

// --- Properties -----------------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Edit {
    Cell(i32, i32, String, bool),
    Cancel(i32, i32),
    AddRow,
    AddColumn,
    InsertRow(i32),
    RemoveRow(i32),
    MoveRow(i32, i32),
    InsertColumn(i32),
    RemoveColumn(i32),
    MoveColumn(i32, i32),
    Align(i32, &'static str),
    Sort(i32, bool),
    Clear(Vec<i32>, i32, i32),
    Paste(Vec<i32>, i32, String),
}

fn cell_value() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        "[a-ząćęłńóśźżA-ZŁŻ0-9 |\\\\=<>*]{0,10}",
        Just("Żółć<br>gęś".to_owned()),
        Just("a | b".to_owned()),
        Just("😀 📅 2026-10-20".to_owned()),
        Just("=sum(above)".to_owned()),
        Just("12,50".to_owned()),
        Just("linia\r\ndruga".to_owned()),
    ]
}

fn edit() -> impl Strategy<Value = Edit> {
    let i = -1i32..5;
    prop_oneof![
        (-2i32..5, i.clone(), cell_value(), any::<bool>())
            .prop_map(|(r, c, v, t)| Edit::Cell(r, c, v, t)),
        (-1i32..4, i.clone()).prop_map(|(r, c)| Edit::Cancel(r, c)),
        Just(Edit::AddRow),
        Just(Edit::AddColumn),
        i.clone().prop_map(Edit::InsertRow),
        i.clone().prop_map(Edit::RemoveRow),
        (i.clone(), i.clone()).prop_map(|(a, b)| Edit::MoveRow(a, b)),
        i.clone().prop_map(Edit::InsertColumn),
        i.clone().prop_map(Edit::RemoveColumn),
        (i.clone(), i.clone()).prop_map(|(a, b)| Edit::MoveColumn(a, b)),
        (
            i.clone(),
            prop_oneof![Just("left"), Just("center"), Just("right"), Just("")]
        )
            .prop_map(|(c, a)| Edit::Align(c, a)),
        (i.clone(), any::<bool>()).prop_map(|(c, d)| Edit::Sort(c, d)),
        (prop::collection::vec(-2i32..5, 0..4), i.clone(), i.clone())
            .prop_map(|(r, a, b)| Edit::Clear(r, a, b)),
        (
            prop::collection::vec(-1i32..5, 1..4),
            i,
            prop::collection::vec(cell_value(), 1..5)
        )
            .prop_map(|(r, c, v)| Edit::Paste(r, c, v.join("\t"))),
    ]
}

fn run(page: &mut PageController, row: isize, e: &Edit) {
    match e {
        Edit::Cell(r, c, v, t) => page.set_table_cell(row, *r, *c, v, *t),
        Edit::Cancel(r, c) => page.cancel_table_cell(row, *r, *c),
        Edit::AddRow => page.add_table_row(row),
        Edit::AddColumn => page.add_table_column(row),
        Edit::InsertRow(a) => page.insert_table_row(row, *a),
        Edit::RemoveRow(a) => page.remove_table_row(row, *a),
        Edit::MoveRow(a, b) => page.move_table_row(row, *a, *b),
        Edit::InsertColumn(a) => page.insert_table_column(row, *a),
        Edit::RemoveColumn(a) => page.remove_table_column(row, *a),
        Edit::MoveColumn(a, b) => page.move_table_column(row, *a, *b),
        Edit::Align(c, a) => page.set_table_column_align(row, *c, a),
        Edit::Sort(c, d) => {
            page.sort_table(row, *c, *d);
        }
        Edit::Clear(r, a, b) => {
            page.clear_table_cells(row, r, *a, *b);
        }
        Edit::Paste(r, c, t) => {
            page.paste_table_cells(row, r, *c, 1, 1, t);
        }
    }
}

/// A cell that is a backslash and a pipe (`\|`) is written `\\|`, and the block stays a table
/// (the proptest's minimal case: `AddColumn`, then `Cell(-1, 0, "\\|")`).
#[test]
fn backslash_before_escaped_pipe_keeps_the_table() {
    let content = "Przed ąę\n\n| Pozycja | Ilość | Cena |\n|:--|--:|--:|\n| Żółta farba | 2 | 40 |\n\nPo 😀\n";
    let mut f = Fixture::controller(content);
    run(&mut f.page, 1, &Edit::AddColumn);
    run(&mut f.page, 1, &Edit::Cell(-1, 0, "\\|".to_owned(), false));
    assert_eq!(f.view(1), "table", "{}", f.text());
    assert!(f.text().contains("| \\\\| "), "{}", f.text());
    assert_eq!(f.page.table_cells_text(1, &[-1], 0, 0, "tsv"), "\\|");
    run(&mut f.page, 1, &Edit::Cell(0, 0, "a\\".to_owned(), false));
    assert_eq!(f.view(1), "table", "{}", f.text());
    assert_eq!(f.page.table_cells_text(1, &[0], 0, 0, "tsv"), "a\\");
    while f.page.can_undo() {
        f.page.undo();
    }
    assert_eq!(f.text(), content);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// Random table edits keep the block one parseable table with the rest of the page byte for
    /// byte; undoing all of them gives the exact bytes back, redoing all gives the edited text.
    #[test]
    fn random_table_edits_keep_a_table_and_undo_exactly(edits in prop::collection::vec(edit(), 1..12), crlf in any::<bool>()) {
        let mut content = "Przed ąę\n\n| Pozycja | Ilość | Cena |\n|:--|--:|--:|\n| Żółta farba | 2 | 40 |\n| Wałek \\| mały | 3 | 12,50 |\n| Suma | | =sum(above) |\n\nPo 😀\n".to_owned();
        if crlf {
            content = content.replace('\n', "\r\n");
        }
        let mut f = Fixture::controller(&content);
        let eol = if crlf { "\r\n" } else { "\n" };
        for e in &edits {
            run(&mut f.page, 1, e);
            let text = f.text();
            prop_assert_eq!(f.view(1), "table", "{:?}\n{}", e, text);
            prop_assert!(text.starts_with(&format!("Przed ąę{eol}{eol}")), "{}", text);
            prop_assert!(text.ends_with(&format!("{eol}{eol}Po 😀{eol}")), "{}", text);
            prop_assert!(!crlf || only_crlf(&text), "{}", text);
            let body = f.page.blocks().row(1).unwrap().body;
            prop_assert!(brulion_calc::parse_table(&body).is_some(), "{}", body);
        }
        // (An Esc that undid a cell's typing leaves that typing to redo: redoing all gives the
        // text as it was before the Esc, so only a history without one is compared after redo.)
        let edited = f.text();
        let redone_is_edited = !f.page.can_redo();
        while f.page.can_undo() {
            f.page.undo();
        }
        prop_assert_eq!(f.text(), content);
        while f.page.can_redo() {
            f.page.redo();
        }
        if redone_is_edited {
            prop_assert_eq!(f.text(), edited);
        }
    }
}

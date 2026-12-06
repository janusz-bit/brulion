//! CSV, Airtable and Todoist importers (`tst_io_import_csv.cpp`): reading (encodings with and
//! without a BOM, windows-1250 / ISO-8859-2 of Polish exports, UTF-16, separators, Excel's "sep=",
//! the header row, quoting and line breaks in cells, ragged rows), the mapping (titles from a
//! column or a template, folders, the body column, inferred property types, lists, tags, links
//! between rows, attachments, duplicate and illegal titles), the base and the table page;
//! Airtable's CSV export and its API download; Todoist's CSV template and the Sync API's JSON;
//! malformed input. Fixtures are built in code after real exports (Excel, Google Sheets, Airtable,
//! Todoist). The detection rows are in `registry.rs`.

mod imp;

use brulion_io::csvimport::{
    CsvColumnOptions, CsvColumnType, CsvFlavor, CsvImportMode, CsvImportOptions,
    MAX_CSV_IMPORT_CELL_LENGTH, MAX_CSV_IMPORT_COLUMNS, analyze_csv, csv_attachment_input_path,
    csv_cell_value, csv_column_type_from_name, csv_column_type_name,
};
use brulion_io::importers::builtin_registry;
use brulion_markdown::Value;
use brulion_text::TextEncoding;
use imp::*;
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::json;

fn csv_options(folder: &str) -> brulion_io::importer::ImportOptions {
    let mut o = options(folder);
    o.now = Some(date(2026, 11, 20).at(18, 30, 0, 0));
    o
}

fn analysis(
    files: &[brulion_io::InputFile],
    o: &CsvImportOptions,
) -> brulion_io::csvimport::CsvAnalysis {
    analyze_csv(files, o, CsvFlavor::Generic, &TimeZone::UTC)
}

fn utf16le(s: &str, bom: bool) -> Vec<u8> {
    let mut out = if bom { vec![0xFF, 0xFE] } else { Vec::new() };
    for unit in s.encode_utf16() {
        out.extend(unit.to_le_bytes());
    }
    out
}

fn detected_id(files: &[brulion_io::InputFile]) -> Option<String> {
    builtin_registry()
        .detect_importer(files, false)
        .map(|i| i.id().to_owned())
}

const BOOKS: &str = "Tytuł,Autor,Rok,Cena,Przeczytana,Gatunki,Data zakupu\n\
Pan Tadeusz,Adam Mickiewicz,1834,\"29,99\",tak,\"epopeja, klasyka\",2026-03-15\n\
Lalka,Bolesław Prus,1890,\"34,50\",nie,\"powieść, klasyka\",15.04.2026\n\
Quo vadis,Henryk Sienkiewicz,1896,\"19,90\",tak,\"powieść, historyczna\",20 listopada 2025\n";

// ---- Reading -----------------------------------------------------------------------------------

#[test]
fn encodings() {
    let csv = "Nazwa;Miasto\nŻółć;Łódź\nźdźbło;Gdańsk\n";
    let mut bom = b"\xEF\xBB\xBF".to_vec();
    bom.extend(csv.as_bytes());
    let rows: Vec<(&str, Vec<u8>, &str)> = vec![
        ("utf-8", csv.as_bytes().to_vec(), "utf-8"),
        ("utf-8 bom", bom, "utf-8"),
        ("utf-16le bom", utf16le(csv, true), "utf-16le"),
        ("utf-16le without bom", utf16le(csv, false), "utf-16le"),
        (
            "windows-1250",
            legacy(csv, TextEncoding::Windows1250),
            "windows-1250",
        ),
        (
            "iso-8859-2",
            legacy(csv, TextEncoding::Iso8859_2),
            "iso-8859-2",
        ),
    ];
    for (name, data, encoding) in rows {
        let a = analysis(&[bytes("miasta.csv", &data)], &CsvImportOptions::default());
        assert_eq!(a.files.len(), 1, "{name}");
        assert_eq!(a.files[0].encoding, encoding, "{name}");
        assert_eq!(a.files[0].separator, ';', "{name}");
        assert_eq!(
            a.files[0].rows.first(),
            Some(&strings(&["Żółć", "Łódź"])),
            "{name}"
        );
        assert_eq!(
            a.files[0].rows.get(1),
            Some(&strings(&["źdźbło", "Gdańsk"])),
            "{name}"
        );
    }
    // A chosen encoding wins.
    let o = CsvImportOptions {
        encoding: "cp1252".to_owned(),
        ..CsvImportOptions::default()
    };
    let forced = analysis(
        &[bytes(
            "miasta.csv",
            &legacy("A;B\nż;ł\n", TextEncoding::Windows1250),
        )],
        &o,
    );
    assert_eq!(forced.files[0].rows[0][0], "¿");
}

#[test]
fn separators() {
    let rows: [(&str, &str, char); 6] = [
        ("comma", "a,b,c\n1,2,3\n", ','),
        (
            "semicolon with commas in text",
            "Imię;Opis\nJan;Kowalski, Jan\nAnna;Nowak, Anna\n",
            ';',
        ),
        ("tab", "a\tb\n1\t2\n", '\t'),
        ("pipe", "a|b|c\n1|2|3\n", '|'),
        ("excel sep line", "sep=;\na;b\n1,5;2,5\n", ';'),
        ("quoted separators", "\"a;b\",c\n\"1;2\",3\n", ','),
    ];
    for (name, csv, separator) in rows {
        let a = analysis(&[text("t.csv", csv)], &CsvImportOptions::default());
        assert_eq!(a.files.len(), 1, "{name}");
        assert_eq!(a.files[0].separator, separator, "{name}");
        assert!(a.files[0].columns.len() >= 2, "{name}");
    }
}

#[test]
fn header_detection() {
    let rows: [(&str, &str, bool); 5] = [
        (
            "names over numbers",
            "Nazwa,Ilość\nJabłka,3\nGruszki,5\n",
            true,
        ),
        ("data only", "Jabłka,3\nGruszki,5\nŚliwki,7\n", false),
        (
            "names over dates",
            "Zadanie,Termin\nRaport,2026-11-20\nFaktura,2026-11-25\n",
            true,
        ),
        ("repeated first row values", "x,x\na,b\n", false),
        (
            "text over text",
            "Imię,Nazwisko\nJan,Kowalski\nAnna,Nowak\n",
            true,
        ),
    ];
    for (name, csv, header) in rows {
        let a = analysis(&[text("t.csv", csv)], &CsvImportOptions::default());
        assert_eq!(a.files[0].header, header, "{name}");
        if !header {
            assert_eq!(a.files[0].columns[0].name, "Column 1", "{name}");
        }
    }
}

#[test]
fn quoting_and_multiline() {
    let csv = "Nazwa,Notatki\r\n\"Zakupy\",\"Mleko\r\nChleb, \"\"razowy\"\"\"\r\nPusty,\r\n";
    let a = analysis(&[text("t.csv", csv)], &CsvImportOptions::default());
    assert_eq!(a.files[0].row_count, 2);
    assert_eq!(a.files[0].rows[0][1], "Mleko\r\nChleb, \"razowy\"");
    let r = import_with("csv", &[text("Lista.csv", csv)], &csv_options("Import/CSV"));
    // A multi-line "Notatki" column is the page's text.
    assert_eq!(
        text_at(&r, "Import/CSV/Zakupy.md"),
        "Mleko\nChleb, \"razowy\"\n"
    );
    assert_eq!(text_at(&r, "Import/CSV/Pusty.md"), "");
}

// ---- Types -------------------------------------------------------------------------------------

#[test]
fn cell_values() {
    let d = |y, m, dd| Some(Value::Date(date(y, m, dd)));
    let s = |t: &str| Some(Value::String(t.to_owned()));
    let rows: Vec<(&str, &str, &str, Option<Value>)> = vec![
        ("integer", "1834", "number", Some(Value::Int(1834))),
        (
            "decimal comma",
            "29,99",
            "number",
            Some(Value::Double(29.99)),
        ),
        (
            "spaced thousands",
            "1 234,5",
            "number",
            Some(Value::Double(1234.5)),
        ),
        (
            "nbsp thousands",
            "12 000",
            "number",
            Some(Value::Int(12000)),
        ),
        (
            "us thousands",
            "1,234,567.25",
            "number",
            Some(Value::Double(1234567.25)),
        ),
        (
            "dot thousands",
            "1.234,56",
            "number",
            Some(Value::Double(1234.56)),
        ),
        ("leading zero is text", "007", "number", None),
        ("phone is text", "+48 600 100 200", "number", None),
        ("iso date", "2026-11-20", "date", d(2026, 11, 20)),
        ("polish date", "20.11.2026", "date", d(2026, 11, 20)),
        (
            "polish month name",
            "20 listopada 2026",
            "date",
            d(2026, 11, 20),
        ),
        (
            "english month name",
            "Nov 20, 2026",
            "date",
            d(2026, 11, 20),
        ),
        ("short year", "20.11.26", "date", d(2026, 11, 20)),
        ("bad date", "31.02.2026", "date", None),
        (
            "date-time",
            "2026-11-20 14:30",
            "datetime",
            s("2026-11-20T14:30"),
        ),
        (
            "date-time pm",
            "11/20/2026 2:30pm",
            "datetime",
            s("2026-11-20T14:30"),
        ),
        // An instant: converted to the zone (Warsaw is UTC+1 in November).
        (
            "utc instant",
            "2026-11-20T13:30:00.000Z",
            "datetime",
            s("2026-11-20T14:30"),
        ),
        (
            "offset instant",
            "2026-11-20T23:30:00-02:00",
            "date",
            d(2026, 11, 21),
        ),
        ("tak", "tak", "checkbox", Some(Value::Bool(true))),
        ("checked", "checked", "checkbox", Some(Value::Bool(true))),
        ("empty checkbox", "", "checkbox", Some(Value::Bool(false))),
        ("Nie", "Nie", "checkbox", Some(Value::Bool(false))),
        (
            "list",
            "epopeja, klasyka,  ,klasyka",
            "list",
            Some(Value::StringList(strings(&["epopeja", "klasyka"]))),
        ),
        ("text keeps lines", " a\r\nb ", "text", s("a\nb")),
    ];
    for (name, cell, kind, expected) in rows {
        let t = csv_column_type_from_name(kind).expect("a column type");
        assert_eq!(
            csv_cell_value(cell, t, ", ", &warsaw(), true),
            expected,
            "{name}"
        );
    }
}

#[test]
fn inferred_types() {
    let a = analysis(&[text("Książki.csv", BOOKS)], &CsvImportOptions::default());
    assert_eq!(a.files.len(), 1);
    let f = &a.files[0];
    assert_eq!(f.title_column, "Tytuł");
    let types: Vec<String> = f
        .columns
        .iter()
        .map(|c| format!("{}={}", c.name, csv_column_type_name(c.kind)))
        .collect();
    assert_eq!(
        types,
        [
            "Tytuł=text",
            "Autor=text",
            "Rok=number",
            "Cena=number",
            "Przeczytana=checkbox",
            "Gatunki=list",
            "Data zakupu=date"
        ]
    );
    assert_eq!(
        f.titles[..3],
        strings(&["Pan Tadeusz", "Lalka", "Quo vadis"])[..]
    );
    assert_eq!(
        f.sample_page,
        "---\nAutor: Adam Mickiewicz\nRok: 1834\nCena: 29.99\nPrzeczytana: true\nGatunki:\n  - epopeja\n  - klasyka\nData zakupu: 2026-03-15\n---\n"
    );
}

// ---- Pages -------------------------------------------------------------------------------------

#[test]
fn pages_with_properties() {
    let r = import_with(
        "csv",
        &[text("Książki.csv", BOOKS)],
        &csv_options("Biblioteka"),
    );
    assert_eq!(
        paths_of(&r),
        [
            "Biblioteka/Książki.base",
            "Biblioteka/Lalka.md",
            "Biblioteka/Pan Tadeusz.md",
            "Biblioteka/Quo vadis.md"
        ]
    );
    assert_eq!(
        text_at(&r, "Biblioteka/Lalka.md"),
        "---\nAutor: Bolesław Prus\nRok: 1890\nCena: 34.5\nPrzeczytana: false\nGatunki:\n  - powieść\n  - klasyka\nData zakupu: 2026-04-15\n---\n"
    );
    assert!(text_at(&r, "Biblioteka/Quo vadis.md").contains("Data zakupu: 2025-11-20"));
    assert_eq!(
        text_at(&r, "Biblioteka/Książki.base"),
        "filters:\n  and:\n    - file.inFolder(\"Biblioteka\")\n    - file.ext == \"md\"\nviews:\n  - name: Książki\n    order:\n      - file.name\n      - Autor\n      - Rok\n      - Cena\n      - Przeczytana\n      - Gatunki\n      - Data zakupu\n    type: table\n"
    );
    assert!(r.warnings.is_empty());
}

#[test]
fn chosen_mapping() {
    let mut o = csv_options("Import/CSV");
    o.csv.title_template = "{{Autor}} – {{tytuł}}".to_owned();
    o.csv.folder_template = "{{Rok}}".to_owned();
    o.csv.columns.insert(
        "Rok".to_owned(),
        CsvColumnOptions {
            property: "Rok wydania".to_owned(),
            kind: CsvColumnType::Text,
        },
    );
    o.csv.columns.insert(
        "Cena".to_owned(),
        CsvColumnOptions {
            property: String::new(),
            kind: CsvColumnType::Skip,
        },
    );
    o.csv.columns.insert(
        "Gatunki".to_owned(),
        CsvColumnOptions {
            property: String::new(),
            kind: CsvColumnType::Tags,
        },
    );
    o.csv.base = false;
    let r = import_with("csv", &[text("Książki.csv", BOOKS)], &o);
    assert_eq!(
        text_at(&r, "Import/CSV/1834/Adam Mickiewicz – Pan Tadeusz.md"),
        "---\nTytuł: Pan Tadeusz\nAutor: Adam Mickiewicz\nRok wydania: \"1834\"\nPrzeczytana: true\nData zakupu: 2026-03-15\ntags:\n  - epopeja\n  - klasyka\n---\n"
    );
    assert!(file_at(&r, "Import/CSV/Książki.base").is_none());
}

#[test]
fn titles_that_need_care() {
    let csv = "Nazwa,Ilość\nZakupy: dom/ogród?,1\nZakupy: dom/ogród?,2\n,3\nCON,4\n";
    let r = import_with("csv", &[text("Lista.csv", csv)], &csv_options("Import/CSV"));
    let paths = paths_of(&r);
    assert!(
        paths.contains(&"Import/CSV/Zakupy dom ogród.md".to_owned()),
        "{paths:?}"
    );
    assert!(paths.contains(&"Import/CSV/Zakupy dom ogród 2.md".to_owned()));
    assert!(paths.contains(&"Import/CSV/Lista 3.md".to_owned()));
    assert!(paths.contains(&"Import/CSV/CON_.md".to_owned()));
    assert!(
        text_at(&r, "Import/CSV/Zakupy dom ogród.md")
            .contains("aliases:\n  - \"Zakupy: dom/ogród?\"")
    );
    assert!(r.warnings.join("\n").contains("no title"));
    assert!(r.warnings.join("\n").contains("same title"));
}

#[test]
fn links_between_rows() {
    let people = "Imię i nazwisko,Zespół\nJan Kowalski,Backend\nAnna Nowak,Frontend\n";
    let projects = "Projekt,Osoby,Status\nPortal,\"Jan Kowalski, Anna Nowak\",w toku\nSklep,Anna Nowak,gotowe\n";
    let r = import_with(
        "csv",
        &[text("Osoby.csv", people), text("Projekty.csv", projects)],
        &csv_options("Import/CSV"),
    );
    assert_eq!(
        text_at(&r, "Import/CSV/Projekty/Portal.md"),
        "---\nOsoby:\n  - \"[[Jan Kowalski]]\"\n  - \"[[Anna Nowak]]\"\nStatus: w toku\n---\n"
    );
    assert!(file_at(&r, "Import/CSV/Osoby/Jan Kowalski.md").is_some());
    assert!(file_at(&r, "Import/CSV/Projekty/Projekty.base").is_some());
}

#[test]
fn table_page() {
    let mut o = csv_options("Import/CSV");
    o.csv.mode = CsvImportMode::Table;
    let csv = "Nazwa;Wzór;Opis\nA;\"=SUMA(1;2)\";x | y\nB;3;\"dwie\nlinie\"\n";
    let r = import_with("csv", &[text("Arkusz.csv", csv)], &o);
    assert_eq!(paths_of(&r), ["Import/CSV/Arkusz.md"]);
    assert_eq!(
        text_at(&r, "Import/CSV/Arkusz.md"),
        "| Nazwa | Wzór        | Opis          |\n| ----- | ----------- | ------------- |\n| A     | \\=SUMA(1;2) | x \\| y        |\n| B     | 3           | dwie<br>linie |\n"
    );
}

#[test]
fn ragged_and_hostile_input() {
    let rows: [(&str, &[u8], usize); 6] = [
        ("empty", b"", 0),
        ("header only", b"a,b,c\n", 0),
        ("binary", b"\x00\x01\x02\xFF\xFE\x00garbage", 0),
        ("ragged rows", b"a,b\n1\n2,3,4,5\n", 1),
        ("unclosed quote", b"a,b\n\"1,2\n3,4\n", 1),
        ("blank lines and separators", b"a,b\n\n1,2\n,,\n;;\n", 1),
    ];
    for (name, data, files) in rows {
        let a = analysis(&[bytes("x.csv", data)], &CsvImportOptions::default());
        assert_eq!(a.files.len(), files, "{name}");
        let r = import_with("csv", &[bytes("x.csv", data)], &csv_options("Import/CSV"));
        for f in &r.files {
            assert!(f.path.starts_with("Import/CSV/"), "{name}: {}", f.path);
        }
    }
}

#[test]
fn bounds() {
    let mut csv = String::from("Nazwa,Tekst\n");
    csv.push_str(&format!(
        "a,{}\n",
        "x".repeat(MAX_CSV_IMPORT_CELL_LENGTH + 500)
    ));
    for i in 0..300 {
        csv.push_str(&format!("b{i},"));
    }
    csv.push('\n');
    let a = analysis(&[text("duzy.csv", &csv)], &CsvImportOptions::default());
    assert_eq!(a.files.len(), 1);
    assert!(a.files[0].truncated);
    assert!(a.files[0].columns.len() <= MAX_CSV_IMPORT_COLUMNS);
    assert!(
        a.warnings
            .join("\n")
            .contains("larger than Brulion imports")
    );
}

// ---- Airtable ----------------------------------------------------------------------------------

#[test]
fn airtable_csv() {
    let csv = "Nazwa,Zdjęcia,Gotowe,Autor,Notatki\n\
Kampania jesienna,\"plakat.png (https://v5.airtableusercontent.com/v3/u/1/abc/plakat.png),brief (wersja 2).pdf (https://v5.airtableusercontent.com/v3/u/1/def/brief.pdf)\",checked,Ola,\"Plan:\n- druk\"\n\
Kampania zimowa,,,Jan,\n";
    let mut files = vec![text("Kampanie-Grid view.csv", csv)];
    assert_eq!(detected_id(&files).as_deref(), Some("airtable"));
    // Not downloaded: the addresses stay in the property.
    let plain = import_with("airtable", &files, &csv_options("Import/Airtable"));
    assert_eq!(
        text_at(&plain, "Import/Airtable/Kampania jesienna.md"),
        "---\nZdjęcia:\n  - https://v5.airtableusercontent.com/v3/u/1/abc/plakat.png\n  - https://v5.airtableusercontent.com/v3/u/1/def/brief.pdf\nGotowe: true\nAutor: Ola\nsource: Airtable\n---\nPlan:\n- druk\n"
    );
    assert_eq!(
        text_at(&plain, "Import/Airtable/Kampania zimowa.md"),
        "---\nGotowe: false\nAutor: Jan\nsource: Airtable\n---\n"
    );
    assert!(file_at(&plain, "Import/Airtable/Kampanie.base").is_some());
    let a = analyze_csv(
        &files,
        &CsvImportOptions::default(),
        CsvFlavor::Airtable,
        &TimeZone::UTC,
    );
    assert_eq!(a.files[0].name, "Kampanie");
    assert_eq!(a.files[0].attachments.len(), 2);
    assert_eq!(a.files[0].attachments[1].name, "brief (wersja 2).pdf");
    // Downloaded: attachments embedded.
    files.push(bytes(
        &csv_attachment_input_path(&a.files[0].attachments[0].url, "plakat.png"),
        b"PNG",
    ));
    files.push(bytes(
        &csv_attachment_input_path(&a.files[0].attachments[1].url, "brief (wersja 2).pdf"),
        b"%PDF",
    ));
    let r = import_with("airtable", &files, &csv_options("Import/Airtable"));
    assert_eq!(
        text_at(&r, "Import/Airtable/Kampania jesienna.md"),
        "---\nZdjęcia:\n  - \"[[assets/Airtable/plakat.png]]\"\n  - \"[[assets/Airtable/brief (wersja 2).pdf]]\"\nGotowe: true\nAutor: Ola\nsource: Airtable\n---\nPlan:\n- druk\n\n![[assets/Airtable/plakat.png]]\n\n![[assets/Airtable/brief (wersja 2).pdf]]\n"
    );
    assert_eq!(
        file_at(&r, "assets/Airtable/plakat.png").unwrap().data,
        b"PNG"
    );
}

#[test]
fn airtable_api_bundle() {
    let field = |id: &str, name: &str, kind: &str| json!({"id": id, "name": name, "type": kind});
    let people = json!({
        "id": "tblP",
        "name": "Osoby",
        "primaryFieldId": "fldN",
        "fields": [field("fldN", "Imię", "singleLineText")],
        "records": [
            {"id": "recA", "fields": {"Imię": "Żaneta"}},
            {"id": "recB", "fields": {"Imię": "Łukasz"}},
        ],
    });
    let tasks = json!({
        "id": "tblT",
        "name": "Zadania",
        "primaryFieldId": "fldT",
        "fields": [
            field("fldS", "Stan", "singleSelect"),
            field("fldT", "Zadanie", "singleLineText"),
            field("fldO", "Osoby", "multipleRecordLinks"),
            field("fldD", "Termin", "date"),
            field("fldG", "Etykiety", "multipleSelects"),
            field("fldC", "Zrobione", "checkbox"),
            field("fldK", "Koszt", "currency"),
            field("fldB", "Przycisk", "button"),
        ],
        "records": [{
            "id": "rec1",
            "fields": {
                "Zadanie": "Wysłać fakturę",
                "Stan": "w toku",
                "Osoby": ["recA", "recB"],
                "Termin": "2026-11-25",
                "Etykiety": ["pilne, ważne", "finanse"],
                "Zrobione": true,
                "Koszt": 1250.5,
                "Przycisk": {"label": "Otwórz"},
            },
        }],
    });
    let bundle = json!({
        "brulion": "airtable-export",
        "version": 1,
        "bases": [{"id": "appX", "name": "Biuro", "tables": [people, tasks]}],
    });
    let files = vec![bytes("airtable.json", bundle.to_string().as_bytes())];
    assert_eq!(detected_id(&files).as_deref(), Some("airtable"));
    let r = import_with("airtable", &files, &csv_options("Import/Airtable"));
    assert_eq!(
        text_at(&r, "Import/Airtable/Zadania/Wysłać fakturę.md"),
        "---\nStan: w toku\nOsoby:\n  - \"[[Żaneta]]\"\n  - \"[[Łukasz]]\"\nTermin: 2026-11-25\nEtykiety:\n  - pilne, ważne\n  - finanse\nZrobione: true\nKoszt: 1250.5\nsource: Airtable\n---\n"
    );
    assert!(file_at(&r, "Import/Airtable/Osoby/Żaneta.md").is_some());
    assert!(file_at(&r, "Import/Airtable/Zadania/Zadania.base").is_some());
}

// ---- Todoist -----------------------------------------------------------------------------------

#[test]
fn todoist_template() {
    let csv = "TYPE,CONTENT,DESCRIPTION,PRIORITY,INDENT,AUTHOR,RESPONSIBLE,DATE,DATE_LANG,TIMEZONE,DURATION,DURATION_UNIT,DEADLINE,DEADLINE_LANG\n\
note,Plan remontu mieszkania,,,,,,,,,,,,\n\
task,Kupić farbę @zakupy @remont,Biała matowa,1,1,Jan (123),,jutro o 9,pl,Europe/Warsaw,,,,\n\
task,Sprawdzić odcień,,4,2,Jan (123),,,,,,,,\n\
note,Wzornik w szufladzie,,,,,,,,,,,,\n\
section,Łazienka,,,,,,,,,,,,\n\
task,Wymienić silikon,,2,1,Jan (123),,every 2 weeks on saturday,en,Europe/Warsaw,30,minute,2026-12-01,en\n\
task,Podlać kwiaty #1,,3,1,Jan (123),,co tydzień,pl,Europe/Warsaw,,,,\n\
meta,view_style=list,,,,,,,,,,,,\n";
    let files = vec![text("Remont [2203306141].csv", csv)];
    assert_eq!(detected_id(&files).as_deref(), Some("todoist"));
    let r = import_with("todoist", &files, &csv_options("Import/Todoist"));
    assert_eq!(
        text_at(&r, "Import/Todoist/Remont.md"),
        "---\nsource: Todoist\n---\nPlan remontu mieszkania\n\n- [ ] Kupić farbę #zakupy #remont 🔺 📅 2026-11-21 09:00\n  Biała matowa\n  - [ ] Sprawdzić odcień\n    - Wzornik w szufladzie\n\n## Łazienka\n\n- [ ] Wymienić silikon ⏫ ⏳ 2026-11-21 📅 2026-12-01 🔁 every 2 weeks on Saturday\n- [ ] Podlać kwiaty \\#1 🔼 📅 2026-11-20 🔁 every week\n"
    );
    assert!(r.warnings.join("\n").contains("durations"));
}

#[test]
fn todoist_sync_json() {
    let url = "https://files.todoist.com/abc/szablon.xlsx";
    let sync = json!({
        "brulion": "todoist-export",
        "full_sync": true,
        "sync_token": "abc",
        "projects": [
            {"id": "p1", "name": "Praca", "child_order": 1},
            {"id": "p2", "name": "Klienci", "parent_id": "p1"},
            {"id": "p3", "name": "Stare", "is_deleted": true},
        ],
        "sections": [{"id": "s1", "name": "Na później", "project_id": "p1", "section_order": 1}],
        "items": [
            {"id": "i1", "project_id": "p1", "content": "Raport kwartalny", "priority": 4,
             "child_order": 2, "labels": ["biuro"],
             "due": {"date": "2026-11-24T08:00:00Z", "timezone": "Europe/Warsaw",
                     "string": "24 lis 9:00", "is_recurring": false}},
            {"id": "i2", "project_id": "p1", "content": "Stand-up", "priority": 1, "child_order": 1,
             "due": {"date": "2026-11-23T09:30:00", "string": "every weekday at 9:30",
                     "is_recurring": true}},
            {"id": "i3", "project_id": "p1", "parent_id": "i1", "content": "Zebrać dane",
             "checked": true, "completed_at": "2026-11-19T22:30:00.000000Z"},
            {"id": "i4", "project_id": "p1", "section_id": "s1", "content": "Przegląd umów",
             "description": "Zakres:\n\nwszystkie z 2026", "deadline": {"date": "2026-12-31"}},
            {"id": "i5", "project_id": "p2", "content": "Oferta dla ACME"},
        ],
        "notes": [{"id": "n1", "item_id": "i1", "content": "Szablon w dziale",
                   "file_attachment": {"file_name": "szablon.xlsx", "file_url": url}}],
        "reminders": [{"id": "r1", "item_id": "i1", "type": "relative", "minute_offset": 30}],
    });
    let files = vec![
        bytes("todoist.json", sync.to_string().as_bytes()),
        bytes(&csv_attachment_input_path(url, "szablon.xlsx"), b"XLSX"),
    ];
    assert_eq!(detected_id(&files).as_deref(), Some("todoist"));
    let r = import_with("todoist", &files, &csv_options("Import/Todoist"));
    assert_eq!(
        text_at(&r, "Import/Todoist/Praca.md"),
        "---\nsource: Todoist\n---\n- [ ] Stand-up 📅 2026-11-23 09:30 🔁 every weekday\n- [ ] Raport kwartalny #biuro 🔺 📅 2026-11-24 09:00 ⏰ 2026-11-24 08:30\n  - Szablon w dziale [[assets/Todoist/szablon.xlsx|szablon.xlsx]]\n  - [x] Zebrać dane ✅ 2026-11-19\n\n## Na później\n\n- [ ] Przegląd umów 📅 2026-12-31\n  Zakres:\n\n  wszystkie z 2026\n"
    );
    assert_eq!(
        text_at(&r, "Import/Todoist/Praca/Klienci.md"),
        "---\nsource: Todoist\n---\n- [ ] Oferta dla ACME\n"
    );
    assert!(file_at(&r, "Import/Todoist/Stare.md").is_none());
    assert_eq!(
        file_at(&r, "assets/Todoist/szablon.xlsx").unwrap().data,
        b"XLSX"
    );
}

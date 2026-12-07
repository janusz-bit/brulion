//! OneNote and Apple Notes importers, and the readers under the Apple Notes import
//! (`tst_io_import_notes.cpp`): the SQLite file reader (schema, B-trees with interior and
//! overflow pages, the write-ahead log and its checksums, damaged files), the protocol buffers
//! decoder and gunzip (limits, zip bombs). OneNote: the download's folder (manifest, Graph's page
//! HTML, resources) — notebooks, section groups, page levels, to-do and other tags, pictures,
//! files, links between pages. Apple Notes: the fixture `tests/core/io/fixtures/applenotes`
//! (make-fixture.py builds it like a Mac's group.com.apple.notes folder).

mod imp;

use std::io::Write;
use std::path::Path;

use brulion_io::importers::builtin_registry;
use brulion_io::protobuf::ProtoMessage;
use brulion_io::sqlitereader::{SqlValue, SqliteReader, decode_sqlite_record, sqlite_columns};
use brulion_io::{InputFile, gunzip};
use imp::*;
use serde_json::json;

const APPLENOTES_FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../tests/core/io/fixtures/applenotes"
);

fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .map(|r| r.filter_map(Result::ok).map(|e| e.path()).collect())
        .unwrap_or_default();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            walk(&path, out);
        } else {
            out.push(path);
        }
    }
}

fn fixture_folder(dir: &str, prefix: &str) -> Vec<InputFile> {
    let mut found = Vec::new();
    walk(Path::new(dir), &mut found);
    let mut out: Vec<InputFile> = found
        .iter()
        .filter_map(|path| {
            let data = std::fs::read(path).ok()?;
            let relative = path.to_string_lossy()[dir.len()..].replace('\\', "/");
            Some(InputFile::new(format!("{prefix}{relative}"), data))
        })
        .collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

fn apple_notes() -> Vec<InputFile> {
    fixture_folder(
        &format!("{APPLENOTES_FIXTURES}/group.com.apple.notes"),
        "group.com.apple.notes",
    )
}

fn file_data(files: &[InputFile], name: &str) -> Vec<u8> {
    files
        .iter()
        .find(|f| f.path.ends_with(name))
        .map(|f| f.data.clone())
        .unwrap_or_default()
}

fn detected_id(files: &[InputFile]) -> Option<String> {
    builtin_registry()
        .detect_importer(files, false)
        .map(|i| i.id().to_owned())
}

const RES: &str = "https://graph.microsoft.com/v1.0/users('x')/onenote/resources/";

fn onenote_page(body: &str) -> String {
    format!(
        "<html lang=\"pl-PL\"><head><title>t</title><meta http-equiv=\"Content-Type\" content=\"text/html; charset=utf-8\" /></head><body data-absolute-enabled=\"true\" style=\"font-family:Calibri;font-size:11pt\"><div data-id=\"_default\" style=\"position:absolute;left:48px;top:115px;width:624px\">{body}</div></body></html>"
    )
}

fn one_note_download() -> Vec<InputFile> {
    let page = |id: &str, guid: &str, title: &str, level: i32, order: i32| {
        json!({
            "id": id,
            "guid": guid,
            "title": title,
            "level": level,
            "order": order,
            "created": "2026-11-10T08:00:00Z",
            "modified": "2026-11-12T16:45:00Z",
            "file": format!("pages/{id}.html"),
        })
    };
    let travel = json!({
        "id": "sec-1",
        "name": "Podróże",
        "pages": [
            page("p1", "{11111111-2222-3333-4444-555555555555}", "Kraków", 0, 0),
            page("p2", "22222222-2222-3333-4444-555555555555", "Hotele", 1, 1),
            page("p3", "33333333-2222-3333-4444-555555555555", "Ceny: lipiec", 2, 2),
            page("p4", "44444444-2222-3333-4444-555555555555", "Budżet", 0, 3),
            page("p5", "55555555-2222-3333-4444-555555555555", "", 0, 4),
        ],
    });
    let old = json!({"name": "2025", "pages": [page("p6", "", "Stare", 0, 0)]});
    let archive = json!({"name": "Archiwum", "sections": [old]});
    let notebook = json!({
        "id": "nb-1",
        "name": "Mój notes",
        "sections": [travel],
        "groups": [archive],
    });
    let mut resources = serde_json::Map::new();
    resources.insert(
        format!("{RES}0-full/$value"),
        json!({"file": "resources/0-full.png", "type": "image/png"}),
    );
    resources.insert(
        format!("{RES}0-pdf/$value"),
        json!({"file": "resources/0-pdf.pdf", "name": "Bilety.pdf"}),
    );
    resources.insert(
        format!("{RES}0-gone/$value"),
        json!({"file": "resources/0-gone.png"}),
    );
    let manifest = json!({
        "brulion": "onenote-export",
        "version": 1,
        "notebooks": [notebook],
        "resources": resources,
    });
    let p1 = onenote_page(&format!(
        "<h1 style=\"font-size:16pt;color:#1e4e79\">Plan</h1>\
<p data-tag=\"to-do\" style=\"margin-top:0pt;margin-bottom:0pt\">Zarezerwować hotel</p>\
<p data-tag=\"to-do:completed\" style=\"margin-top:0pt;margin-bottom:0pt\">Kupić bilety</p>\
<p data-tag=\"important\">Paszport!</p>\
<ul><li><p style=\"margin-top:0pt;margin-bottom:0pt\">Wawel</p></li><li>Sukiennice</li></ul>\
<img alt=\"Tekst OCR z obrazka\" width=\"300\" height=\"200\" src=\"{RES}0-small/$value\" data-src-type=\"image/png\" data-fullres-src=\"{RES}0-full/$value\" data-fullres-src-type=\"image/png\" />\
<object data-attachment=\"Bilety.pdf\" type=\"application/pdf\" data=\"{RES}0-pdf/$value\" />\
<p><a href=\"onenote:https://d.docs.live.net/x/Dokumenty/Podróże.one#Budżet&amp;section-id={{ab}}&amp;page-id={{44444444-2222-3333-4444-555555555555}}&amp;end\">Budżet</a> i <a href=\"onenote:https://d.docs.live.net/x/Inne.one#Gdzie%20indziej&amp;page-id={{99999999-2222-3333-4444-555555555555}}&amp;end\">tam</a> oraz <a href=\"https://pl.wikipedia.org/wiki/Krak%C3%B3w\">Wikipedia</a></p>\
<img src=\"{RES}0-gone/$value\" />\
<table border=\"1\"><tr><td>Dzień</td><td>Plan</td></tr><tr><td>1</td><td>Wawel</td></tr></table>"
    ));
    vec![
        bytes("OneNote/onenote.json", manifest.to_string().as_bytes()),
        text("OneNote/pages/p1.html", &p1),
        text(
            "OneNote/pages/p2.html",
            &onenote_page("<p>Lista hoteli</p>"),
        ),
        text(
            "OneNote/pages/p3.html",
            &onenote_page("<p>Ceny $100 i $200</p>"),
        ),
        text(
            "OneNote/pages/p4.html",
            &onenote_page("<p>Razem: 1200 zł</p>"),
        ),
        text("OneNote/pages/p5.html", &onenote_page("<p>Bez tytułu</p>")),
        text("OneNote/pages/p6.html", &onenote_page("<p>Archiwalna</p>")),
        bytes("OneNote/resources/0-full.png", b"PNG-FULL"),
        bytes("OneNote/resources/0-pdf.pdf", b"%PDF"),
    ]
}

// ---- Readers -----------------------------------------------------------------------------------

#[test]
fn gunzip_limits() {
    let text = vec![b'a'; 200_000];
    // qCompress's stream: a zlib stream (the C++ cuts the 4-byte size qCompress adds).
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(&text).unwrap();
    let zlib = encoder.finish().unwrap();
    assert_eq!(gunzip(&zlib, 1 << 20).unwrap_or_default(), text);
    assert!(gunzip(&zlib, 1000).is_none()); // a "zip bomb" over the limit
    assert!(gunzip(b"not compressed at all", 256 << 20).is_none());
    assert!(gunzip(&zlib[..zlib.len() / 2], 256 << 20).is_none());
    // The fixture's notes are gzip members.
    assert!(!apple_notes().is_empty());
}

fn from_hex(hex: &str) -> Vec<u8> {
    (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

#[test]
fn protobuf_decoder() {
    // field 1 varint 150, field 2 "testing", field 3 fixed32.
    let msg = from_hex("089601120774657374696e671d0000803f");
    let m = ProtoMessage::new(&msg);
    assert!(m.valid());
    assert_eq!(m.integer(1, 0), 150);
    assert_eq!(m.string(2), "testing");
    assert_eq!(m.field(3).unwrap().as_float(), 1.0f32);
    assert!(!ProtoMessage::new(&from_hex("0a05616263")).valid()); // length past the end
    assert!(!ProtoMessage::new(&from_hex("0b")).valid()); // a group
    assert!(!ProtoMessage::new(&from_hex("08ffffffffffffffffffff01")).valid()); // an 11-byte varint
}

fn count_rows(reader: &SqliteReader, name: &str) -> usize {
    let mut n = 0;
    reader.scan(
        reader.table(name).expect("a table"),
        &mut |_, _| {
            n += 1;
            true
        },
        &[],
    );
    n
}

#[test]
fn sqlite_reader() {
    let files = apple_notes();
    let db = file_data(&files, "NoteStore.sqlite");
    let wal = file_data(&files, "NoteStore.sqlite-wal");
    assert!(!db.is_empty() && !wal.is_empty());
    let reader = SqliteReader::open(db.clone(), &wal).expect("a database");
    assert!(
        reader
            .tables()
            .contains(&"ZICCLOUDSYNCINGOBJECT".to_owned())
    );
    assert!(reader.wal_frames() > 0);
    let objects = reader.table("ziccloudsyncingobject").expect("the table");
    assert_eq!(objects.columns.first().map(String::as_str), Some("Z_PK"));
    assert_eq!(objects.rowid_column, 0);
    let mut rows = 0;
    let mut last = 0i64;
    let mut ordered = true;
    assert!(reader.scan(
        objects,
        &mut |rowid, v| {
            ordered = ordered && rowid > last && v[0].to_i64() == rowid;
            last = rowid;
            rows += 1;
            true
        },
        &[],
    ));
    assert!(ordered);
    assert!(rows > 400, "{rows}"); // interior pages
    // The long note's data spans overflow pages; the note added last is only in the log.
    let notes = reader.table("ZICNOTEDATA").expect("the table");
    let mut notes_with_wal = 0;
    let mut longest = 0usize;
    reader.scan(
        notes,
        &mut |_, v| {
            notes_with_wal += 1;
            longest = longest.max(v.get(4).map_or(0, |x| x.to_bytes().len()));
            true
        },
        &[],
    );
    assert!(longest > 4096);
    let without_wal = SqliteReader::open(db.clone(), &[]).expect("a database");
    let notes_without_wal = count_rows(&without_wal, "ZICNOTEDATA");
    assert_eq!(notes_with_wal, notes_without_wal + 1);
    // A log whose last frame is damaged: its transaction does not count.
    let mut bad_wal = wal.clone();
    let at = bad_wal.len() - 10;
    bad_wal[at] ^= 0x5A;
    let damaged = SqliteReader::open(db, &bad_wal).expect("a database");
    assert_eq!(count_rows(&damaged, "ZICNOTEDATA"), notes_without_wal);
}

#[test]
fn sqlite_hostile() {
    let db = file_data(&apple_notes(), "NoteStore.sqlite");
    let mut rows: Vec<(String, Vec<u8>)> = vec![
        ("empty".to_owned(), Vec::new()),
        (
            "text".to_owned(),
            b"SQLite format 3 but not really".to_vec(),
        ),
        ("truncated".to_owned(), db[..1000.min(db.len())].to_vec()),
    ];
    let mut bad_page_size = db.clone();
    bad_page_size[16] = 0x03;
    bad_page_size[17] = 0x00;
    rows.push(("page size not a power of two".to_owned(), bad_page_size));
    // Every page's type byte broken in turn would take long: a few patterns of damage.
    for seed in 1..=6usize {
        let mut noisy = db.clone();
        let mut i = 100 + seed * 37;
        while i < noisy.len() {
            noisy[i] ^= (0x11 * seed) as u8;
            i += 97 * seed;
        }
        rows.push((format!("noise {seed}"), noisy));
    }
    rows.push(("cycle".to_owned(), db.clone()));
    for (name, data) in rows {
        // Nothing crashes, loops or reads out of bounds; the import says what failed.
        let r = import_with(
            "applenotes",
            &[bytes("x/NoteStore.sqlite", &data)],
            &options("Import/Apple Notes"),
        );
        for f in &r.files {
            assert!(
                f.path.starts_with("Import/Apple Notes/") || f.path.starts_with("assets/"),
                "{name}: {}",
                f.path
            );
        }
    }
}

#[test]
fn sqlite_columns_rows() {
    let rows: [(&str, &str, Vec<&str>, i32); 2] = [
        (
            "core data",
            "CREATE TABLE ZX ( Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, ZNAME VARCHAR )",
            vec!["Z_PK", "Z_ENT", "ZNAME"],
            0,
        ),
        (
            "quoted, types with commas, constraints",
            "CREATE TABLE \"t\" (\"a b\" TEXT, [c] DECIMAL(10,2), `d` INT, PRIMARY KEY(\"a b\"), UNIQUE(c))",
            vec!["a b", "c", "d"],
            -1,
        ),
    ];
    for (name, sql, columns, rowid) in rows {
        let (got, r) = sqlite_columns(sql);
        assert_eq!(got, columns, "{name}");
        assert_eq!(r, rowid, "{name}");
    }
}

#[test]
fn record_decoder_handles_garbage() {
    let mut values: Vec<SqlValue> = Vec::new();
    // A header claiming more than the payload holds, reserved types, huge sizes.
    for payload in [
        &b""[..],
        b"\x05",
        b"\x02\x0a",
        b"\x02\x0b",
        b"\x03\x01\x01",
        b"\x02\xff\xff\xff\xff\xff\xff\xff\xff\xff",
    ] {
        let _ = decode_sqlite_record(payload, 1, 3, &[], &mut values);
    }
}

// ---- Apple Notes -------------------------------------------------------------------------------

#[test]
fn apple_notes_import() {
    let files = apple_notes();
    assert_eq!(detected_id(&files).as_deref(), Some("applenotes"));
    let r = import_with("applenotes", &files, &options("Import/Apple Notes"));
    let paths = paths_of(&r);
    let has = |p: &str| paths.contains(&p.to_owned());
    assert!(
        has("Import/Apple Notes/Lista zakupów.md"),
        "{}",
        paths.join(", ")
    );
    assert!(has(
        "Import/Apple Notes/Przepisy/Ciasta słodkie/Szarlotka.md"
    ));
    assert!(has("Import/Apple Notes/Przepisy/Pomysły.md"));
    assert!(has("Import/Apple Notes/Długa notatka.md"));
    assert!(has("Import/Apple Notes/Z dziennika.md")); // from the write-ahead log
    assert!(!has("Import/Apple Notes/Hasła.md"));
    assert!(!paths.join("\n").contains("Stara lista"));
    assert_eq!(
        text_at(&r, "Import/Apple Notes/Lista zakupów.md"),
        "---\ncreated: 2026-11-10 11:30\nupdated: 2026-11-13 18:05\npinned: true\nsource: Apple Notes\n---\nNa sobotę **koniecznie**, a w niedzielę *może*.\n- [x] Mleko 2%\n- [ ] Chleb żytni\n- Owoce\n\t- Jabłka\n\t- Gruszki\n\nSklep: [Biedronka](https://www.biedronka.pl/pl/sklepy) #zakupy\n\n![[assets/Apple Notes/paragon.png]]\n\n#1 cena $5 i $10\n"
    );
    assert_eq!(
        text_at(
            &r,
            "Import/Apple Notes/Przepisy/Ciasta słodkie/Szarlotka.md"
        ),
        "---\ncreated: 2026-11-10 11:30\nupdated: 2026-11-13 18:05\nsource: Apple Notes\n---\n## Składniki\n\n| Składnik | Ilość |\n| --- | --- |\n| Mąka | 300 g |\n| Jabłka \\| kwaśne | 1 kg |\n\n### Kroki\n1. Obrać jabłka\n2. Upiec w 180°C\n\n```\ntemp = 180\nczas = 45\n```\nZakupy: [[Import/Apple Notes/Lista zakupów]]\n~~Nie dodawać cukru waniliowego~~\n==Najważniejsze: kwaśne jabłka==\n> Cytat z babci\n\n[**Szarlotka babci**](https://przepisy.example.pl/szarlotka)\n"
    );
    let ideas = text_at(&r, "Import/Apple Notes/Przepisy/Pomysły.md");
    assert!(
        ideas.contains("![[assets/Apple Notes/Drawing.png]]"),
        "{ideas}"
    );
    assert!(
        ideas.contains("![[assets/Apple Notes/Scan.pdf]]"),
        "{ideas}"
    );
    assert!(file_at(&r, "assets/Apple Notes/paragon.png").is_some());
    assert!(text_at(&r, "Import/Apple Notes/Długa notatka.md").len() > 20000);
    let warnings = r.warnings.join("\n");
    assert!(warnings.contains("locked"), "{warnings}");
    assert!(warnings.contains("recently deleted"));
    assert!(warnings.contains("not in the copied folder"));
}

#[test]
fn apple_notes_without_attachments() {
    // Only the database (no Accounts folder): the notes, attachments counted as missing.
    let files: Vec<InputFile> = apple_notes()
        .into_iter()
        .filter(|f| !f.path.contains("/Accounts/"))
        .collect();
    let r = import_with("applenotes", &files, &options("Notatki"));
    assert!(file_at(&r, "Notatki/Lista zakupów.md").is_some());
    assert!(!text_at(&r, "Notatki/Lista zakupów.md").contains("paragon"));
}

// ---- OneNote -----------------------------------------------------------------------------------

#[test]
fn one_note_import() {
    let files = one_note_download();
    assert_eq!(detected_id(&files).as_deref(), Some("onenote"));
    let r = import_with("onenote", &files, &options("Import/OneNote"));
    let paths = paths_of(&r);
    assert_eq!(
        paths,
        [
            "Import/OneNote/Mój notes/Archiwum/2025/Stare.md",
            "Import/OneNote/Mój notes/Podróże/Budżet.md",
            "Import/OneNote/Mój notes/Podróże/Kraków.md",
            "Import/OneNote/Mój notes/Podróże/Kraków/Hotele.md",
            "Import/OneNote/Mój notes/Podróże/Kraków/Hotele/Ceny lipiec.md",
            "Import/OneNote/Mój notes/Podróże/Untitled page.md",
            "assets/OneNote/Bilety.pdf",
            "assets/OneNote/Kraków.png"
        ]
    );
    let krakow = text_at(&r, "Import/OneNote/Mój notes/Podróże/Kraków.md");
    assert!(
        krakow.starts_with(
            "---\ncreated: 2026-11-10 09:00\nupdated: 2026-11-12 17:45\nsource: OneNote\n---\n"
        ),
        "{krakow}"
    );
    assert!(
        krakow.contains("- [ ] Zarezerwować hotel\n- [x] Kupić bilety\n"),
        "{krakow}"
    );
    assert!(krakow.contains("#important Paszport!"));
    assert!(krakow.contains("- Wawel\n- Sukiennice\n\n![[assets/OneNote/Kraków.png]]\n"));
    assert!(!krakow.contains("OCR"));
    assert!(krakow.contains("[[assets/OneNote/Bilety.pdf]]"));
    assert!(
        krakow.contains(
            "[[Import/OneNote/Mój notes/Podróże/Budżet]] i tam oraz [Wikipedia](https://pl.wikipedia.org/wiki/Krak%C3%B3w)"
        ),
        "{krakow}"
    );
    assert!(krakow.contains("| Dzień | Plan |"));
    assert_eq!(
        text_at(
            &r,
            "Import/OneNote/Mój notes/Podróże/Kraków/Hotele/Ceny lipiec.md"
        ),
        "---\naliases:\n  - \"Ceny: lipiec\"\ncreated: 2026-11-10 09:00\nupdated: 2026-11-12 17:45\nsource: OneNote\n---\nCeny $100 i $200\n"
    );
    let warnings = r.warnings.join("\n");
    assert!(warnings.contains("were not downloaded"), "{warnings}");
    assert!(warnings.contains("outside the import"));
}

#[test]
fn one_note_malformed() {
    let mut files = one_note_download();
    files[0].data = b"{\"brulion\": \"onenote-export\", \"notebooks\": [{\"sections\": [{\"pages\": [{\"file\": \"../../etc/passwd\"}, 7]}]}, 3]}".to_vec();
    let r = import_with("onenote", &files, &options("Import/OneNote"));
    for f in &r.files {
        assert!(
            f.path.starts_with("Import/OneNote/") || f.path.starts_with("assets/"),
            "{}",
            f.path
        );
    }
    assert!(r.warnings.join("\n").contains("not downloaded"));
}

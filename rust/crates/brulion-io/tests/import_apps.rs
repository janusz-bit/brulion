//! Importers of other apps' exports: Notion, Evernote, Google Keep, Joplin, Simplenote, Roam
//! (`tst_io_import_apps.cpp`). The C++ test runs in a system zone with DST
//! (`useCentralEuropeanTime`); the Rust importers convert to `ImportOptions::time_zone` only.

mod common;
mod imp;

use std::time::Instant;

use brulion_io::importer::{ImportOptions, ImportResult, prepare_import_files};
use brulion_io::md5::md5_hex;
use brulion_io::{InputFile, ZipReadOptions, bytes_of};
use brulion_markdown::Value;
use common::{TempDir, member, saved, tar_archive};
use imp::*;
use std::cell::Cell;
use std::rc::Rc;

/// JSON written with single quotes.
fn json(single_quoted: &str) -> Vec<u8> {
    single_quoted.replace('\'', "\"").into_bytes()
}

fn md5(data: &[u8]) -> String {
    md5_hex(data)
}

fn list(note: &str, key: &str) -> Vec<String> {
    frontmatter_of(note)
        .get(key)
        .map(Value::to_string_list)
        .unwrap_or_default()
}

fn scalar(note: &str, key: &str) -> String {
    frontmatter_of(note)
        .get(key)
        .map(Value::to_qstring)
        .unwrap_or_default()
}

// Notion ids used in the fixtures.
const PROJ_ID: &str = "0123456789abcdef0123456789abcdef";
const DOM_ID: &str = "11112222333344445555666677778888";
const DB_ID: &str = "fedcba9876543210fedcba9876543210";
const ROW_ID: &str = "aaaabbbbccccddddeeeeffff00001111";

fn notion_export() -> Vec<u8> {
    let proj = format!("Projekty {PROJ_ID}");
    let enc = format!("Projekty%20{PROJ_ID}");
    let part = zip_bytes(&[
        entry(
            &format!("{proj}.md"),
            format!(
                "# Projekty\n\nLista: [Zadania]({enc}/Zadania%20{DB_ID}.csv)\n\n[Dom]({enc}/Dom%20{DOM_ID}.md)\n\n![szkic]({enc}/szkic.png)\n\nLink: [Dom online](https://www.notion.so/Dom-{DOM_ID})\n"
            )
            .as_bytes(),
        ),
        entry(
            &format!("{proj}/Dom {DOM_ID}.md"),
            "# Dom\n\nOpis domu ąę\n".as_bytes(),
        ),
        entry(&format!("{proj}/szkic.png"), b"PNG"),
        entry(
            &format!("{proj}/Zadania {DB_ID}.csv"),
            b"Name,Status\nKup farb\xC4\x99,Done\n",
        ),
        entry(
            &format!("{proj}/Zadania {DB_ID}_all.csv"),
            "Name,Status,Tags\nKup farbę,Done,\"dom, remont\"\nPomaluj|ściany,Todo,\n".as_bytes(),
        ),
        entry(
            &format!("{proj}/Zadania {DB_ID}/Kup farbę {ROW_ID}.md"),
            "# Kup farbę\n\nStatus: Done\nTags: dom, remont\n\nTreść zadania\n".as_bytes(),
        ),
    ]);
    zip_bytes(&[entry("Export-1234-Part-1.zip", &part)])
}

fn enex() -> Vec<u8> {
    let h1 = md5(b"PNGDATA");
    let h2 = md5(b"%PDF-1.4");
    let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE en-export SYSTEM \"http://xml.evernote.com/pub/evernote-export4.dtd\">\n\
<en-export export-date=\"20261014T101010Z\" application=\"Evernote\" version=\"10.0\">\n\
<note><title>Zakupy na weekend</title><created>20261014T080000Z</created>\
<updated>20261015T093000Z</updated><tag>dom</tag><tag>lista zakupów</tag>\
<note-attributes><author>Jan</author><source-url>https://example.com/przepis</source-url>\
<reminder-time>20261016T070000Z</reminder-time></note-attributes>\
<content><![CDATA[<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
<!DOCTYPE en-note SYSTEM \"http://xml.evernote.com/pub/enml2.dtd\">\n\
<en-note><div>Lista <b>ważna</b>:</div><div><en-todo checked=\"true\"/>mleko</div>\
<div><en-todo/>chleb</div><div><en-media hash=\"HASH1\" type=\"image/png\"/></div>\
<div><en-media hash=\"HASH2\" type=\"application/pdf\"></en-media></div>\
<div style=\"--en-codeblock:true;\"><div>int x = 1;</div><div>&lt;b&gt;</div></div>\
<en-crypt cipher=\"AES\">c2VjcmV0</en-crypt>\
<div><a href=\"evernote:///view/1/s1/abc/abc/\">Inna notatka</a></div></en-note>]]></content>\
<resource><data encoding=\"base64\">UE5HREFU\nQQ==</data><mime>image/png</mime>\
<resource-attributes><file-name>zdjęcie.png</file-name></resource-attributes></resource>\
<resource><data encoding=\"base64\">JVBERi0xLjQ=</data><mime>application/pdf</mime></resource>\
<resource><data encoding=\"base64\">dW51c2Vk</data><mime>text/plain</mime>\
<resource-attributes><file-name>notatki.txt</file-name></resource-attributes></resource>\
</note>\n\
<note><title>Inna notatka</title><content><![CDATA[<en-note>Treść</en-note>]]></content>\
<task><title>Zadzwoń</title><taskStatus>open</taskStatus><dueDate>20261020T100000Z</dueDate></task>\
<task><title>Zrobione</title><taskStatus>completed</taskStatus></task></note>\n\
</en-export>\n";
    xml.replace("HASH1", &h1).replace("HASH2", &h2).into_bytes()
}

fn joplin_item(title: &str, body: &str, meta: &[String]) -> String {
    let mut out = String::new();
    if !title.is_empty() {
        out.push_str(&format!("{title}\n\n"));
    }
    if !body.is_empty() {
        out.push_str(&format!("{body}\n\n"));
    }
    out.push_str(&meta.join("\n"));
    out
}

fn meta(items: &[&str]) -> Vec<String> {
    strings(items)
}

fn jex() -> Vec<u8> {
    let (f1, f2) = (
        "f0000000000000000000000000000001",
        "f0000000000000000000000000000002",
    );
    let (n1, n2) = (
        "a0000000000000000000000000000001",
        "a0000000000000000000000000000002",
    );
    let (r1, r2) = (
        "b0000000000000000000000000000001",
        "b0000000000000000000000000000002",
    );
    let (t1, nt) = (
        "c0000000000000000000000000000001",
        "d0000000000000000000000000000001",
    );
    let item = |name: &str, content: String| member(name, content.as_bytes(), b'0', "");
    tar_archive(&[
        item(
            &format!("{f1}.md"),
            joplin_item(
                "Praca",
                "",
                &meta(&[&format!("id: {f1}"), "parent_id: ", "type_: 2"]),
            ),
        ),
        item(
            &format!("{f2}.md"),
            joplin_item(
                "Projekty",
                "",
                &meta(&[
                    &format!("id: {f2}"),
                    &format!("parent_id: {f1}"),
                    "type_: 2",
                ]),
            ),
        ),
        item(
            &format!("{n1}.md"),
            joplin_item(
                "Spotkanie",
                &format!(
                    "Notatka ze spotkania ąę.\n\n![wykres.png](:/{r1})\n\nZobacz [Plan](:/{n2}) i [plik](:/{r2}).\n\n<img src=\":/{r1}\" width=\"100\"/>"
                ),
                &meta(&[
                    &format!("id: {n1}"),
                    &format!("parent_id: {f2}"),
                    "created_time: 2026-10-14T08:00:00.000Z",
                    "updated_time: 2026-10-14T09:00:00.000Z",
                    "is_todo: 0",
                    "source_url: https://example.com",
                    "type_: 1",
                ]),
            ),
        ),
        item(
            &format!("{n2}.md"),
            joplin_item(
                "Plan",
                "Kroki.",
                &meta(&[
                    &format!("id: {n2}"),
                    &format!("parent_id: {f1}"),
                    "is_todo: 1",
                    "todo_due: 1792134000000",
                    "todo_completed: 0",
                    "type_: 1",
                ]),
            ),
        ),
        item(
            &format!("{r1}.md"),
            joplin_item(
                "wykres.png",
                "",
                &meta(&[
                    &format!("id: {r1}"),
                    "mime: image/png",
                    "filename: ",
                    "file_extension: png",
                    "type_: 4",
                ]),
            ),
        ),
        item(&format!("resources/{r1}.png"), "PNG".to_owned()),
        item(
            &format!("{r2}.md"),
            joplin_item(
                "raport.pdf",
                "",
                &meta(&[
                    &format!("id: {r2}"),
                    "mime: application/pdf",
                    "filename: raport.pdf",
                    "file_extension: pdf",
                    "type_: 4",
                ]),
            ),
        ),
        item(&format!("resources/{r2}.pdf"), "%PDF".to_owned()),
        item(
            &format!("{t1}.md"),
            joplin_item("ważne", "", &meta(&[&format!("id: {t1}"), "type_: 5"])),
        ),
        item(
            &format!("{nt}.md"),
            joplin_item(
                "",
                "",
                &meta(&[
                    &format!("id: {nt}"),
                    &format!("note_id: {n1}"),
                    &format!("tag_id: {t1}"),
                    "type_: 6",
                ]),
            ),
        ),
    ])
}

fn import_default(id: &str, files: &[InputFile]) -> ImportResult {
    import_with(id, files, &options(""))
}

// --- Notion -------------------------------------------------------------------------------------

#[test]
fn notion() {
    let r = import_with(
        "notion",
        &[bytes("Export-1234.zip", &notion_export())],
        &options("Notion"),
    );
    assert_eq!(
        paths_of(&r),
        [
            "Notion/Projekty.md",
            "Notion/Projekty/Dom.md",
            "Notion/Projekty/Zadania.md",
            "Notion/Projekty/Zadania/Kup farbę.md",
            "assets/Notion/Projekty/szkic.png"
        ]
    );
    assert_eq!(
        text_at(&r, "Notion/Projekty.md"),
        "Lista: [[Zadania]]\n\n[[Dom]]\n\n![szkic](../assets/Notion/Projekty/szkic.png)\n\nLink: [[Dom|Dom online]]\n"
    );
    assert_eq!(text_at(&r, "Notion/Projekty/Dom.md"), "Opis domu ąę\n");
    let row = text_at(&r, "Notion/Projekty/Zadania/Kup farbę.md");
    assert_eq!(scalar(&row, "Status"), "Done");
    assert_eq!(list(&row, "tags"), ["dom", "remont"]);
    assert_eq!(body_of(&row), "Treść zadania\n");
    assert_eq!(
        text_at(&r, "Notion/Projekty/Zadania.md"),
        "| Name | Status | Tags |\n| --- | --- | --- |\n| [[Kup farbę]] | Done | dom, remont |\n| Pomaluj\\|ściany | Todo |  |\n"
    );
    assert!(r.warnings.is_empty());
}

#[test]
fn notion_duplicate_titles() {
    let zip = zip_bytes(&[
        entry("Untitled 11111111111111111111111111111111.md", b"a"),
        entry("Untitled 22222222222222222222222222222222.md", b"b"),
        entry(
            "Indeks 33333333333333333333333333333333.md",
            b"[x](Untitled%2022222222222222222222222222222222.md)",
        ),
    ]);
    let r = import_default("notion", &[bytes("n.zip", &zip)]);
    assert_eq!(paths_of(&r), ["Indeks.md", "Untitled 2.md", "Untitled.md"]);
    assert_eq!(text_at(&r, "Indeks.md"), "[[Untitled 2|x]]\n");
}

#[test]
fn notion_plain_page_keeps_colon_lines() {
    let zip = zip_bytes(&[entry(
        "Notatka 44444444444444444444444444444444.md",
        "# Notatka\n\nUwaga: ważne\nKolor: zielony\n".as_bytes(),
    )]);
    let r = import_default("notion", &[bytes("n.zip", &zip)]);
    assert_eq!(text_at(&r, "Notatka.md"), "Uwaga: ważne\nKolor: zielony\n");
}

// --- Evernote -----------------------------------------------------------------------------------

#[test]
fn md5_known_values() {
    // RFC 1321's test suite.
    assert_eq!(md5(b""), "d41d8cd98f00b204e9800998ecf8427e");
    assert_eq!(md5(b"a"), "0cc175b9c0f1b6a831c399e269772661");
    assert_eq!(md5(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
    assert_eq!(md5(b"message digest"), "f96b697d7cb7938d525a2f31aaf161d0");
    assert_eq!(
        md5(b"abcdefghijklmnopqrstuvwxyz"),
        "c3fcd3d76192e4007dfb496cca67e13b"
    );
    assert_eq!(
        md5(b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"),
        "57edf4a22be3c955ac49da2e2107b67a"
    );
}

#[test]
fn evernote() {
    let r = import_default("evernote", &[bytes("Moje notatki.enex", &enex())]);
    let pdf = format!("assets/Evernote/attachment-{}.pdf", &md5(b"%PDF-1.4")[..8]);
    let mut expected = vec![
        "Inna notatka.md".to_owned(),
        "Zakupy na weekend.md".to_owned(),
        pdf.clone(),
        "assets/Evernote/notatki.txt".to_owned(),
        "assets/Evernote/zdjęcie.png".to_owned(),
    ];
    expected.sort();
    assert_eq!(paths_of(&r), expected);
    let note = text_at(&r, "Zakupy na weekend.md");
    assert_eq!(scalar(&note, "created"), "2026-10-14 10:00");
    assert_eq!(scalar(&note, "updated"), "2026-10-15 11:30");
    assert_eq!(list(&note, "tags"), ["dom", "lista-zakupów"]);
    assert_eq!(scalar(&note, "source"), "https://example.com/przepis");
    assert_eq!(scalar(&note, "author"), "Jan");
    assert_eq!(
        body_of(&note),
        format!(
            "- [ ] Zakupy na weekend ⏰ 2026-10-16 09:00\n\nLista **ważna**:\n\n- [x] mleko\n- [ ] chleb\n\n![[assets/Evernote/zdjęcie.png]]\n![[{pdf}]]\n\n```\nint x = 1;\n<b>\n```\n\n[[Inna notatka]]\n\n[[assets/Evernote/notatki.txt|notatki.txt]]\n"
        )
    );
    assert_eq!(
        file_at(&r, "assets/Evernote/zdjęcie.png").unwrap().data,
        b"PNGDATA"
    );
    assert_eq!(
        text_at(&r, "Inna notatka.md"),
        "Treść\n\n- [ ] Zadzwoń 📅 2026-10-20 12:00\n- [x] Zrobione\n"
    );
    assert_eq!(r.warnings.len(), 1); // encrypted part
}

#[test]
fn evernote_code_blocks() {
    // Code blocks are converted in one pass; nested code blocks belong to the outer one, the
    // attribute is case-insensitive, and an unbalanced code block is left as it is.
    let note = "<en-export><note><title>Kod</title><content><![CDATA[<en-note><div>Przed</div>\
<div style=\"--en-codeblock:true;\"><div>a &lt; b</div><div style=\"-en-codeblock:true\">\
<div>wewnątrz</div></div><div>koniec</div></div><div>Środek</div>\
<DIV Style=\"-EN-CODEBLOCK : TRUE\">x = 1</DIV><div>Po</div>\
<div style=\"-en-codeblock:true\"><div>niezamknięty</en-note>]]></content></note></en-export>";
    let r = import_default("evernote", &[text("a.enex", note)]);
    assert_eq!(
        body_of(&text_at(&r, "Kod.md")),
        "Przed\n\n```\na < b\nwewnątrz\nkoniec\n```\n\nŚrodek\n\n```\nx = 1\n```\n\nPo\nniezamknięty\n"
    );
}

#[test]
fn evernote_many_code_blocks() {
    let mut body = String::new();
    for b in 0..3000 {
        body.push_str(&format!(
            "<div>Przykład {b}:</div><div style=\"--en-codeblock:true;\"><div>int x = {b};</div><div>return x;</div></div>"
        ));
    }
    let note = format!(
        "<en-export><note><title>Kod</title><content><![CDATA[<en-note>{body}</en-note>]]></content></note></en-export>"
    );
    let started = Instant::now();
    let r = import_default("evernote", &[text("a.enex", &note)]);
    let elapsed = started.elapsed();
    assert!(elapsed.as_millis() < 10_000, "{elapsed:?}");
    let md = body_of(&text_at(&r, "Kod.md"));
    assert_eq!(md.matches("```\nint x = ").count(), 3000);
    assert!(md.contains("Przykład 2999:\n\n```\nint x = 2999;\nreturn x;\n```"));
}

#[test]
fn evernote_malformed() {
    let full = enex();
    let needle = b"<note><title>Inna";
    let cut = full
        .windows(needle.len())
        .position(|w| w == needle)
        .expect("the second note");
    let truncated = &full[..cut];
    let mut r = import_default("evernote", &[bytes("a.enex", truncated)]);
    let md: Vec<String> = paths_of(&r)
        .into_iter()
        .filter(|p| p.contains(".md"))
        .collect();
    assert_eq!(md, ["Zakupy na weekend.md"]);
    assert_eq!(r.warnings.len(), 2); // incomplete file, encrypted part
    r = import_default(
        "evernote",
        &[bytes(
            "b.enex",
            b"<en-export><note><title>A</title><x></note>",
        )],
    );
    assert_eq!(r.warnings.len(), 1);
    r = import_default("evernote", &[bytes("c.enex", b"not xml at all <<< &&")]);
    assert_eq!(r.files.len(), 0);
    assert_eq!(r.warnings.len(), 1);
}

#[test]
fn evernote_utc_times_in_local_dst_gap() {
    // 02:30 on 2026-03-29 does not exist as a Warsaw wall-clock time (spring forward); as UTC it
    // is 04:30 CEST.
    let note = "<en-export><note><title>Zmiana czasu</title><created>20260329T023000Z</created>\
<updated>20261025T023000Z</updated>\
<content><![CDATA[<en-note>x</en-note>]]></content></note></en-export>";
    let r = import_default("evernote", &[text("a.enex", note)]);
    let note = text_at(&r, "Zmiana czasu.md");
    assert_eq!(scalar(&note, "created"), "2026-03-29 04:30");
    assert_eq!(scalar(&note, "updated"), "2026-10-25 03:30");
}

#[test]
fn sanitised_titles_become_aliases() {
    // A title that cannot be a file name ("/", ":", "?") is kept as an alias.
    let note = "<en-export><note><title>Plan: A/B?</title><content><![CDATA[<en-note>x</en-note>]]>\
</content></note><note><title>Zwykły</title><content><![CDATA[<en-note>y</en-note>]]>\
</content></note></en-export>";
    let r = import_default("evernote", &[text("a.enex", note)]);
    assert_eq!(list(&text_at(&r, "Plan A B.md"), "aliases"), ["Plan: A/B?"]);
    assert!(!frontmatter_of(&text_at(&r, "Zwykły.md")).contains_key("aliases"));
    let k = import_default(
        "keep",
        &[bytes(
            "Keep/a.json",
            &json(
                "{'title':'Co? Gdzie?','textContent':'x','isTrashed':false,'userEditedTimestampUsec':1}",
            ),
        )],
    );
    assert_eq!(list(&text_at(&k, "Co Gdzie.md"), "aliases"), ["Co? Gdzie?"]);
}

#[test]
fn evernote_notebooks() {
    let note = "<en-export><note><title>Notatka</title><content><![CDATA[<en-note>x</en-note>]]>\
</content></note></en-export>";
    let r = import_default(
        "evernote",
        &[text("Praca.enex", note), text("Dom.enex", note)],
    );
    assert_eq!(paths_of(&r), ["Dom/Notatka.md", "Praca/Notatka.md"]);
}

// --- Google Keep --------------------------------------------------------------------------------

#[test]
fn keep() {
    let files = [
        bytes(
            "Takeout/Keep/Zakupy.json",
            &json(
                "{'color':'YELLOW','isTrashed':false,'isPinned':true,'isArchived':false,'title':'Zakupy','userEditedTimestampUsec':1792060200000000,'createdTimestampUsec':1791964800000000,'listContent':[{'text':'mleko','isChecked':true},{'text':'chleb\\nrazowy','isChecked':false}],'labels':[{'name':'Dom'},{'name':'Moje zakupy'}],'attachments':[{'filePath':'zdjecie.jpg','mimetype':'image/jpeg'}],'annotations':[{'description':'','source':'WEBLINK','title':'Przepis','url':'https://example.com/p'}]}",
            ),
        ),
        bytes("Takeout/Keep/zdjecie.jpeg", b"JPEG"),
        bytes(
            "Takeout/Keep/bez tytułu.json",
            &json(
                "{'textContent':'Pierwsza linia notatki\\nDruga','title':'','isTrashed':false,'isArchived':true,'color':'DEFAULT','userEditedTimestampUsec':1792060200000000}",
            ),
        ),
        bytes(
            "Takeout/Keep/kosz.json",
            &json("{'textContent':'usunięte','isTrashed':true,'userEditedTimestampUsec':1}"),
        ),
        text("Takeout/Keep/zly.json", "{not json"),
        text("Takeout/Keep/Labels.txt", "Dom\n"),
        bytes(
            "Takeout/Keep/brak.json",
            &json(
                "{'title':'Brak','textContent':'x','attachments':[{'filePath':'nie-ma.png'}],'isTrashed':false}",
            ),
        ),
    ];
    let r = import_with("keep", &files, &options("Keep"));
    assert_eq!(
        paths_of(&r),
        [
            "Keep/Brak.md",
            "Keep/Pierwsza linia notatki.md",
            "Keep/Zakupy.md",
            "assets/Keep/zdjecie.jpeg"
        ]
    );
    let zakupy = text_at(&r, "Keep/Zakupy.md");
    let fm = frontmatter_of(&zakupy);
    assert_eq!(scalar(&zakupy, "created"), "2026-10-14 10:00");
    assert_eq!(scalar(&zakupy, "updated"), "2026-10-15 12:30");
    assert_eq!(list(&zakupy, "tags"), ["Dom", "Moje-zakupy"]);
    assert_eq!(fm.get("pinned"), Some(&Value::Bool(true)));
    assert_eq!(scalar(&zakupy, "color"), "yellow");
    assert!(!fm.contains_key("archived"));
    assert_eq!(
        body_of(&zakupy),
        "- [x] mleko\n- [ ] chleb\n  razowy\n\n![[assets/Keep/zdjecie.jpeg]]\n\n- [Przepis](https://example.com/p)\n"
    );
    let other = text_at(&r, "Keep/Pierwsza linia notatki.md");
    assert_eq!(
        frontmatter_of(&other).get("archived"),
        Some(&Value::Bool(true))
    );
    assert!(!frontmatter_of(&other).contains_key("color"));
    assert_eq!(body_of(&other), "Pierwsza linia notatki\nDruga\n");
    assert_eq!(r.warnings.len(), 2); // invalid JSON, missing attachment
}

// --- Dollars of plain text ----------------------------------------------------------------------

// Notes of these apps hold no formulas: their dollars are text (SYNTAX §11). Imported, the note
// shows them as written in the editor and in the HTML export; only the dollars that would pair
// into a formula are escaped, prices that pair with nothing stay byte for byte.
#[test]
fn dollars_show_as_written() {
    struct Row {
        name: &'static str,
        importer: &'static str,
        files: Vec<InputFile>,
        path: &'static str,
        shown: Vec<&'static str>,
        written: Vec<&'static str>,
    }
    let rows = vec![
        Row {
            name: "evernote",
            importer: "evernote",
            files: vec![text(
                "Ceny.enex",
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<en-export><note><title>Ceny</title><content><![CDATA[<en-note><div>Cena $10, <b>Netflix</b> 15$</div><div>Wzór $x$ i kod <code>$y$</code></div><div><br/></div><div>$5 i $10</div></en-note>]]></content><task><title>Zapłacić $5, nie 10$</title><taskStatus>open</taskStatus></task></note></en-export>\n",
            )],
            path: "Ceny.md",
            shown: vec![
                "Cena $10, Netflix 15$",
                "Wzór $x$ i kod $y$",
                "$5 i $10",
                "Zapłacić $5, nie 10$",
            ],
            written: vec![
                "Cena \\$10, **Netflix** 15$\nWzór \\$x$ i kod `$y$`\n\n$5 i $10\n",
                "- [ ] Zapłacić \\$5, nie 10$",
            ],
        },
        Row {
            name: "keep",
            importer: "keep",
            files: vec![bytes(
                "Takeout/Keep/Ceny.json",
                &json(
                    "{'title':'Ceny','isTrashed':false,'userEditedTimestampUsec':1792060200000000,'textContent':'Bilet $10\\nparking 5$\\nKurs $1 i `$x$` w kodzie','listContent':[{'text':'Wzór $x$','isChecked':false},{'text':'$5 i $10','isChecked':true}]}",
                ),
            )],
            path: "Ceny.md",
            shown: vec![
                "Bilet $10",
                "parking 5$",
                "Kurs $1 i $x$ w kodzie",
                "Wzór $x$",
                "$5 i $10",
            ],
            written: vec![
                "Bilet \\$10\nparking 5$\nKurs $1 i `$x$` w kodzie\n\n- [ ] Wzór \\$x$\n- [x] $5 i $10\n",
            ],
        },
        Row {
            name: "notion database",
            importer: "notion",
            files: vec![bytes(
                "n.zip",
                &zip_bytes(&[entry(
                    &format!("Ceny {DB_ID}.csv"),
                    "Nazwa $x$,Kwota\nBilet $10 i parking 5$,$15\n$y$,10$\n".as_bytes(),
                )]),
            )],
            path: "Ceny.md",
            shown: vec![
                "Nazwa $x$ | Kwota",
                "Bilet $10 i parking 5$ | $15",
                "$y$ | 10$",
            ],
            written: vec![
                "| Nazwa \\$x$ | Kwota |",
                "| Bilet \\$10 i parking 5$ | $15 |",
                "| \\$y$ | 10$ |",
            ],
        },
    ];
    for row in rows {
        let note = text_at(&import_default(row.importer, &row.files), row.path);
        for w in &row.written {
            assert!(note.contains(w), "{}: {note}", row.name);
        }
        for exported in [false, true] {
            let shown = shown_text(&note, exported);
            for line in &row.shown {
                assert!(shown.contains(line), "{} ({exported}): {shown}", row.name);
            }
        }
    }
}

// --- Joplin -------------------------------------------------------------------------------------

#[test]
fn joplin_jex() {
    let r = import_default("joplin", &[bytes("eksport.jex", &jex())]);
    assert_eq!(
        paths_of(&r),
        [
            "Praca/Plan.md",
            "Praca/Projekty/Spotkanie.md",
            "assets/Joplin/raport.pdf",
            "assets/Joplin/wykres.png"
        ]
    );
    let note = text_at(&r, "Praca/Projekty/Spotkanie.md");
    assert_eq!(scalar(&note, "created"), "2026-10-14 10:00");
    assert_eq!(scalar(&note, "updated"), "2026-10-14 11:00");
    assert_eq!(list(&note, "tags"), ["ważne"]);
    assert_eq!(scalar(&note, "source"), "https://example.com");
    assert_eq!(
        body_of(&note),
        "Notatka ze spotkania ąę.\n\n![[assets/Joplin/wykres.png]]\n\nZobacz [[Plan]] i [[assets/Joplin/raport.pdf|plik]].\n\n![[assets/Joplin/wykres.png]]\n"
    );
    assert_eq!(
        text_at(&r, "Praca/Plan.md"),
        "- [ ] Plan ⏰ 2026-10-16 09:00\n\nKroki.\n"
    );
    assert_eq!(
        file_at(&r, "assets/Joplin/wykres.png").unwrap().data,
        b"PNG"
    );
}

#[test]
fn joplin_jex_on_disk_is_read_in_pieces() {
    // A JEX picked from the disk: read header by header, a large attachment in it copied into the
    // staging folder in pieces — never the whole archive in memory —, the notes as from the same
    // archive in memory.
    let work = TempDir::new();
    let staging = TempDir::new();
    let film: Vec<u8> = (0..5i64 << 20)
        .map(|i| ((i * 131 + 7) & 0xff) as u8)
        .collect();
    let mut tar = jex();
    tar.truncate(tar.len() - 1024); // (the end blocks: one more member follows)
    tar.extend(tar_archive(&[member(
        "resources/film.mp4",
        &film,
        b'0',
        "",
    )]));
    let archive = saved(&work, "eksport.jex", &tar);
    let largest = Rc::new(Cell::new(0i64));
    let seen = Rc::clone(&largest);
    let limits = ZipReadOptions {
        staging_folder: staging.path(),
        on_staged_piece: Some(Rc::new(move |bytes: i64| seen.set(seen.get().max(bytes)))),
        ..Default::default()
    };
    let size = std::fs::metadata(&archive).unwrap().len() as i64;
    let mut warnings = Vec::new();
    let prepared = prepare_import_files(
        &[InputFile::on_disk_file("eksport.jex", &archive, size)],
        &mut warnings,
        &limits,
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    let staged = prepared
        .iter()
        .find(|f| f.path == "resources/film.mp4")
        .expect("the film");
    assert!(staged.on_disk());
    assert!(bytes_of(staged) == film);
    assert!(largest.get() > 0 && largest.get() <= 256 * 1024);
    let o = ImportOptions {
        input_prepared: true,
        ..options("")
    };
    let from_disk = import_with("joplin", &prepared, &o);
    let from_memory = import_default("joplin", &[bytes("eksport.jex", &jex())]);
    assert_eq!(
        text_at(&from_disk, "Praca/Projekty/Spotkanie.md"),
        text_at(&from_memory, "Praca/Projekty/Spotkanie.md")
    );
    assert_eq!(
        file_at(&from_disk, "assets/Joplin/wykres.png")
            .unwrap()
            .data,
        b"PNG"
    );
}

#[test]
fn joplin_markdown_export() {
    let files = [
        text(
            "export/Praca/Zadanie.md",
            "---\ntitle: Zadanie\nupdated: 2026-10-14 08:00:00Z\ncreated: 2026-10-13 08:00:00Z\ntags:\n  - praca\nlatitude: 0.00000000\ncompleted?: no\ndue: 2026-10-16 07:00:00Z\n---\n\nOpis ![](../_resources/foto.jpg)\n",
        ),
        bytes("export/_resources/foto.jpg", b"JPG"),
    ];
    let r = import_default("joplin", &files);
    assert_eq!(paths_of(&r), ["Praca/Zadanie.md", "assets/Joplin/foto.jpg"]);
    let note = text_at(&r, "Praca/Zadanie.md");
    let fm = frontmatter_of(&note);
    assert_eq!(scalar(&note, "updated"), "2026-10-14 10:00");
    assert_eq!(scalar(&note, "created"), "2026-10-13 10:00");
    assert_eq!(list(&note, "tags"), ["praca"]);
    assert!(!fm.contains_key("title"));
    assert!(!fm.contains_key("latitude"));
    assert_eq!(
        body_of(&note),
        "- [ ] Zadanie ⏰ 2026-10-16 09:00\n\nOpis ![](../assets/Joplin/foto.jpg)\n"
    );
}

#[test]
fn joplin_trash_skipped() {
    // Joplin 3 keeps deleted notes and notebooks with a deleted_time (the trash).
    let f = "f0000000000000000000000000000009";
    let item = |name: &str, content: String| member(name, content.as_bytes(), b'0', "");
    let tar = tar_archive(&[
        item(
            &format!("{f}.md"),
            joplin_item(
                "Kosz",
                "",
                &meta(&[
                    &format!("id: {f}"),
                    "deleted_time: 1792134000000",
                    "type_: 2",
                ]),
            ),
        ),
        item(
            "a0000000000000000000000000000007.md",
            joplin_item(
                "W koszu",
                "x",
                &meta(&[
                    "id: a0000000000000000000000000000007",
                    "deleted_time: 1792134000000",
                    "type_: 1",
                ]),
            ),
        ),
        item(
            "a0000000000000000000000000000008.md",
            joplin_item(
                "W usuniętym notatniku",
                "y",
                &meta(&[
                    "id: a0000000000000000000000000000008",
                    &format!("parent_id: {f}"),
                    "deleted_time: 0",
                    "type_: 1",
                ]),
            ),
        ),
        item(
            "a0000000000000000000000000000006.md",
            joplin_item(
                "Zostaje",
                "z",
                &meta(&[
                    "id: a0000000000000000000000000000006",
                    "deleted_time: 0",
                    "type_: 1",
                ]),
            ),
        ),
    ]);
    let r = import_default("joplin", &[bytes("a.jex", &tar)]);
    assert_eq!(paths_of(&r), ["Zostaje.md"]);
}

#[test]
fn joplin_malformed_items() {
    let r = import_default(
        "joplin",
        &[
            text(
                "0123456789abcdef0123456789abcdef.md",
                "Tylko tytuł bez metadanych",
            ),
            text(
                "a0000000000000000000000000000009.md",
                "Sierota\n\nTreść\n\nid: a0000000000000000000000000000009\nparent_id: ffffffffffffffffffffffffffffffff\ntype_: 1",
            ),
        ],
    );
    assert_eq!(paths_of(&r), ["Sierota.md"]);
}

// --- Simplenote ---------------------------------------------------------------------------------

#[test]
fn simplenote() {
    let data = json(
        "{'activeNotes':[{'id':'x1','content':'Lista zadań\\r\\n\\r\\n- mleko\\r\\n- #dom tag','creationDate':'2026-10-14T08:00:00.000Z','lastModified':'2026-10-15T08:00:00.000Z','tags':['dom','praca'],'pinned':true},{'id':'x2','content':'','creationDate':'2026-10-14T08:00:00.000Z'}],'trashedNotes':[{'id':'x3','content':'kosz'}]}",
    );
    let r = import_default(
        "simplenote",
        &[
            bytes("source/notes.json", &data),
            text("source/notes/Lista zadań.txt", "ignored"),
        ],
    );
    assert_eq!(
        paths_of(&r),
        ["Lista zadań.md", "Simplenote 2026-10-14 10-00.md"]
    );
    let note = text_at(&r, "Lista zadań.md");
    let fm = frontmatter_of(&note);
    assert_eq!(scalar(&note, "created"), "2026-10-14 10:00");
    assert_eq!(scalar(&note, "updated"), "2026-10-15 10:00");
    assert_eq!(list(&note, "tags"), ["dom", "praca"]);
    assert_eq!(fm.get("pinned"), Some(&Value::Bool(true)));
    assert_eq!(body_of(&note), "- mleko\n- #dom tag\n");
    assert!(r.warnings.is_empty());
    assert_eq!(
        import_default("simplenote", &[text("notes.json", "{broken")])
            .warnings
            .len(),
        2
    );
}

#[test]
fn simplenote_first_line_never_lost() {
    // The title is the first line shortened to 80 characters; the line itself must stay in the
    // note when it is longer than the title or is not a plain title line (a task).
    let long_line = format!("{}koniec pierwszej linii", "Zażółć gęślą jaźń ".repeat(6));
    let data = json(&format!(
        "{{'activeNotes':[{{'id':'a1','content':'{long_line}\\ndruga linia'}},{{'id':'a2','content':'- [ ] kup mleko\\n- [x] chleb'}},{{'id':'a3','content':'# Nagłówek\\ntreść'}}]}}"
    ));
    let r = import_default("simplenote", &[bytes("notes.json", &data)]);
    assert_eq!(r.files.len(), 3);
    let mut saw_long = false;
    for f in &r.files {
        let body = body_of(&String::from_utf8_lossy(&f.data));
        if f.path.starts_with("Zażółć") {
            saw_long = true;
            assert_eq!(body, format!("{long_line}\ndruga linia\n"));
        }
    }
    assert!(saw_long);
    assert_eq!(
        body_of(&text_at(&r, "kup mleko.md")),
        "- [ ] kup mleko\n- [x] chleb\n"
    );
    assert_eq!(body_of(&text_at(&r, "Nagłówek.md")), "treść\n");
}

#[test]
fn titles_never_split_surrogate_pairs() {
    // 1 + 60 emoji (2 UTF-16 code units each): cutting at 80 code units would split a pair.
    let content = format!("a{}", "😀".repeat(60));
    let data = json(&format!(
        "{{'activeNotes':[{{'id':'e1','content':'{content}'}}]}}"
    ));
    let r = import_default("simplenote", &[bytes("notes.json", &data)]);
    assert_eq!(r.files.len(), 1);
    assert_eq!(r.files[0].path, format!("a{}.md", "😀".repeat(39)));
}

#[test]
fn long_names_fit_file_systems() {
    // ext4 / F2FS / exFAT allow 255 bytes per file name; Polish letters take 2 bytes in UTF-8,
    // emoji 4. Every segment (with room for a " 2" suffix and the extension) must fit.
    let polish = "Zażółć gęślą jaźń ".repeat(12).trim().to_owned();
    let emoji = "😀".repeat(100);
    let data = json(&format!(
        "[{{'title':'{polish}','children':[{{'string':'a','uid':'u0000001'}}]}},{{'title':'{emoji}/{polish}','children':[{{'string':'b','uid':'u0000002'}}]}}]"
    ));
    let r = import_default("roam", &[bytes("g.json", &data)]);
    assert_eq!(r.files.len(), 2);
    for f in &r.files {
        for segment in f.path.split('/') {
            // name <= 200 bytes, plus ".md"
            assert!(segment.len() <= 203, "{segment}");
        }
        assert!(f.path.ends_with(".md"));
    }
}

// --- Roam ---------------------------------------------------------------------------------------

#[test]
fn roam() {
    let data = json(
        "[{'title':'Projekty/Dom','create-time':1,'children':[{'string':'{{[[TODO]]}} Kup farbę ^^ważne^^','uid':'abc_DEF12','children':[{'string':'__kursywa__ i [[October 14th, 2026]]','uid':'child0001'}]},{'string':'Nagłówek','uid':'head00001','heading':2},{'string':'Kod:\\n```js\\nlet x = __y__;\\n```','uid':'code00001'},{'string':'[alias]([[Inna strona]]) i ((abc_DEF12))','uid':'ref000001'}]},{'title':'October 14th, 2026','uid':'10-14-2026','children':[{'string':'{{[[DONE]]}} rano','uid':'day000001'},{'string':'{{embed: ((abc_DEF12))}}','uid':'day000002'}]},{'title':'October 15th, 2026','uid':'10-15-2026','children':[]},{'title':'Pusta'},{'title':'Co? Jak?','children':[{'string':'x','uid':'q00000001'}]}]",
    );
    let r = import_with(
        "roam",
        &[bytes("roam-export.json", &data)],
        &options("Roam"),
    );
    assert_eq!(
        paths_of(&r),
        [
            "Roam/Co Jak.md",
            "Roam/Projekty/Dom.md",
            "Roam/Pusta.md",
            "journals/2026-10-14.md"
        ]
    );
    assert_eq!(
        text_at(&r, "Roam/Projekty/Dom.md"),
        "- [ ] Kup farbę ==ważne== ^abc-DEF12\n\t- *kursywa* i [[2026-10-14]]\n- ## Nagłówek\n- Kod:\n  ```js\n  let x = __y__;\n  ```\n- [[Inna strona|alias]] i ((abc-DEF12))\n"
    );
    assert_eq!(
        text_at(&r, "journals/2026-10-14.md"),
        "- [x] rano\n- !((abc-DEF12))\n"
    );
    assert_eq!(
        list(&text_at(&r, "Roam/Co Jak.md"), "aliases"),
        ["Co? Jak?"]
    );
    assert_eq!(text_at(&r, "Roam/Pusta.md"), "");
    assert_eq!(
        import_default("roam", &[text("x.json", "[{\"title\": broken")])
            .warnings
            .len(),
        1
    );
}

//! `search.query` finds the text of the notebook's attachments — PDFs page by page, DOCX, PPTX,
//! ODT and EPUB (and the old DOC and PPT) by their parts and slides —, narrows the results with
//! `in:` filters, keeps what it read in the device's cache outside the notebook (in memory when
//! the host has no data folder) and reads a file again only when it changed.

use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_app_shell::{
    AppShell, DeviceStateConfig, ExternalChange, ExternalChangeKind, PlatformKind, ShellConfig,
    UiLanguage,
};
use brulion_attachments::{Kind, Page, PageSource, Record, decode_record, encode_record};
use brulion_host::Clock;
use brulion_vault::VaultFs;
use brulion_vault::memfs::MemFs;
use flate2::write::DeflateEncoder;
use flate2::{Compression, Crc};
use jiff::civil::{DateTime, date};
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const VAULT: &str = "/notatnik";
const APP_DATA: &str = "/dane-aplikacji";

const WYKLAD_PDF: &[u8] = include_bytes!("../../../../tests/data/pdf/wyklad.pdf");
const SPIS_PDF: &[u8] = include_bytes!("../../../../tests/data/pdf/spis.pdf");
const LOCKED_PDF: &[u8] = include_bytes!("../../../../tests/data/pdf/zaszyfrowany.pdf");
const STARY_DOC: &[u8] = include_bytes!("../../../../tests/data/office/stary.doc");
const SLAJDY_PPT: &[u8] = include_bytes!("../../../../tests/data/office/slajdy.ppt");

// ---- A clock the reading of attachments is timed by --------------------------------------------

/// Stands still (a query then reads every attachment), or moves on by `step` each time it is
/// read (a query then reads one file and reports the rest as pending).
struct StepClock {
    now: AtomicU64,
    step: AtomicU64,
}

impl StepClock {
    fn new(step: u64) -> Arc<Self> {
        Arc::new(Self {
            now: AtomicU64::new(1_000),
            step: AtomicU64::new(step),
        })
    }
}

impl Clock for StepClock {
    fn now_utc_ms(&self) -> i64 {
        1_797_163_200_000
    }

    fn now_local(&self) -> DateTime {
        date(2026, 12, 14).at(9, 0, 0, 0)
    }

    fn monotonic_ms(&self) -> u64 {
        self.now
            .fetch_add(self.step.load(Ordering::SeqCst), Ordering::SeqCst)
    }
}

// ---- Documents made here: a ZIP archive of the parts each format reads -------------------------

/// Packs `entries` (path, data) into a deflated ZIP archive.
fn zip(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (path, data) in entries {
        let name = path.as_bytes();
        let mut crc = Crc::new();
        crc.update(data);
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(data).expect("deflate");
        let packed = encoder.finish().expect("deflate");
        let offset = out.len() as u32;
        let header = |out: &mut Vec<u8>| {
            out.extend_from_slice(&20u16.to_le_bytes()); // version needed
            out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 names
            out.extend_from_slice(&8u16.to_le_bytes()); // deflate
            out.extend_from_slice(&[0; 4]); // time, date
            out.extend_from_slice(&crc.sum().to_le_bytes());
            out.extend_from_slice(&(packed.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // extra
        };
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        header(&mut out);
        out.extend_from_slice(name);
        out.extend_from_slice(&packed);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&0x0314u16.to_le_bytes()); // made by
        header(&mut central);
        central.extend_from_slice(&[0; 10]); // comment, disk, attributes
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name);
    }
    let directory = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&directory.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn xml_text(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;")
}

fn docx(paragraphs: &[&str]) -> Vec<u8> {
    const W: &str = "xmlns:w='http://schemas.openxmlformats.org/wordprocessingml/2006/main'";
    let body: String = paragraphs
        .iter()
        .map(|p| {
            format!(
                "<w:p><w:r><w:t xml:space='preserve'>{}</w:t></w:r></w:p>",
                xml_text(p)
            )
        })
        .collect();
    zip(&[
        (
            "[Content_Types].xml",
            b"<Types xmlns='http://schemas.openxmlformats.org/package/2006/content-types'/>"
                .to_vec(),
        ),
        (
            "_rels/.rels",
            b"<Relationships xmlns='http://schemas.openxmlformats.org/package/2006/relationships'>\
              <Relationship Id='rId1' Type='http://schemas.openxmlformats.org/officeDocument/2006/\
relationships/officeDocument' Target='word/document.xml'/></Relationships>"
                .to_vec(),
        ),
        (
            "word/document.xml",
            format!(
                "<?xml version='1.0' encoding='UTF-8'?><w:document {W}><w:body>{body}</w:body>\
                 </w:document>"
            )
            .into_bytes(),
        ),
    ])
}

/// A presentation of one slide per text, in this order.
fn pptx(slides: &[&str]) -> Vec<u8> {
    const A: &str = "xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main' \
                     xmlns:p='http://schemas.openxmlformats.org/presentationml/2006/main' \
                     xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships'";
    let mut ids = String::new();
    let mut relations = String::new();
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    for (i, text) in slides.iter().enumerate() {
        let n = i + 1;
        ids.push_str(&format!("<p:sldId id='{}' r:id='rId{n}'/>", 255 + n));
        relations.push_str(&format!(
            "<Relationship Id='rId{n}' Type='x/slide' Target='slides/slide{n}.xml'/>"
        ));
        parts.push((
            format!("ppt/slides/slide{n}.xml"),
            format!(
                "<p:sld {A}><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>{}</a:t></a:r></a:p>\
                 </p:txBody></p:sp></p:spTree></p:cSld></p:sld>",
                xml_text(text)
            )
            .into_bytes(),
        ));
    }
    let mut entries: Vec<(&str, Vec<u8>)> = vec![
        (
            "ppt/presentation.xml",
            format!("<p:presentation {A}><p:sldIdLst>{ids}</p:sldIdLst></p:presentation>")
                .into_bytes(),
        ),
        (
            "ppt/_rels/presentation.xml.rels",
            format!(
                "<Relationships xmlns='http://schemas.openxmlformats.org/package/2006/\
relationships'>{relations}</Relationships>"
            )
            .into_bytes(),
        ),
    ];
    for (path, data) in &parts {
        entries.push((path, data.clone()));
    }
    zip(&entries)
}

fn odt(paragraphs: &[&str]) -> Vec<u8> {
    const ODF: &str = "xmlns:office='urn:oasis:names:tc:opendocument:xmlns:office:1.0' \
                       xmlns:text='urn:oasis:names:tc:opendocument:xmlns:text:1.0'";
    let body: String = paragraphs
        .iter()
        .map(|p| format!("<text:p>{}</text:p>", xml_text(p)))
        .collect();
    zip(&[
        (
            "mimetype",
            b"application/vnd.oasis.opendocument.text".to_vec(),
        ),
        (
            "content.xml",
            format!(
                "<office:document-content {ODF}><office:body><office:text>{body}</office:text>\
                 </office:body></office:document-content>"
            )
            .into_bytes(),
        ),
        ("META-INF/manifest.xml", b"<manifest/>".to_vec()),
    ])
}

/// A book of one file per chapter, in this order.
fn epub(chapters: &[&str]) -> Vec<u8> {
    let mut items = String::new();
    let mut spine = String::new();
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    for (i, text) in chapters.iter().enumerate() {
        let n = i + 1;
        items.push_str(&format!(
            "<item id='ch{n}' href='text/ch{n}.xhtml' media-type='application/xhtml+xml'/>"
        ));
        spine.push_str(&format!("<itemref idref='ch{n}'/>"));
        parts.push((
            format!("OEBPS/text/ch{n}.xhtml"),
            format!(
                "<html xmlns='http://www.w3.org/1999/xhtml'><body><p>{}</p></body></html>",
                xml_text(text)
            )
            .into_bytes(),
        ));
    }
    let mut entries: Vec<(&str, Vec<u8>)> = vec![
        ("mimetype", b"application/epub+zip".to_vec()),
        (
            "META-INF/container.xml",
            b"<container xmlns='urn:oasis:names:tc:opendocument:xmlns:container'><rootfiles>\
              <rootfile full-path='OEBPS/content.opf' media-type='application/oebps-package+xml'/>\
              </rootfiles></container>"
                .to_vec(),
        ),
        (
            "OEBPS/content.opf",
            format!(
                "<package xmlns='http://www.idpf.org/2007/opf'><manifest>{items}</manifest>\
                 <spine>{spine}</spine></package>"
            )
            .into_bytes(),
        ),
    ];
    for (path, data) in &parts {
        entries.push((path, data.clone()));
    }
    zip(&entries)
}

// ---- The notebook ------------------------------------------------------------------------------

/// Notes and attachments that all say "żółw" somewhere, and a few that do not.
fn notebook() -> MemFs {
    let fs = MemFs::new();
    fs.mkdir_p(VAULT);
    let put = |path: &str, bytes: &[u8]| {
        assert!(
            fs.write_file(&format!("{VAULT}/{path}"), bytes, None),
            "{path}"
        );
    };
    put(
        "Gady.md",
        "# Gady\n\n- Żółw błotny mieszka w stawie\n".as_bytes(),
    );
    put("Ssaki.md", "# Ssaki\n\n- Jeż śpi zimą\n".as_bytes());
    put(
        "journals/2026_12_13.md",
        "- W zoo: stary żółw olbrzymi\n".as_bytes(),
    );
    put("zasoby/wyklad.pdf", WYKLAD_PDF);
    put("zasoby/spis.pdf", SPIS_PDF);
    put("zasoby/zaszyfrowany.pdf", LOCKED_PDF);
    put("zasoby/stary.doc", STARY_DOC);
    put("zasoby/slajdy.ppt", SLAJDY_PPT);
    put(
        "zasoby/Raport.docx",
        &docx(&[
            "Raport z terenu",
            "Na brzegu wygrzewał się żółw, a obok rosła trzcina.",
        ]),
    );
    put(
        "zasoby/Prezentacja.pptx",
        &pptx(&["Plan zajęć", "Ssaki leśne", "Gady: żółw, wąż i jaszczurka"]),
    );
    put(
        "zasoby/Notatki.odt",
        &odt(&["Zeszyt przyrodnika", "Żółw stepowy zapada w sen zimowy."]),
    );
    put(
        "zasoby/Atlas.epub",
        &epub(&[
            "Rozdział pierwszy opisuje ptaki wodne.",
            "Rozdział drugi: żółw czerwonolicy pochodzi z Ameryki.",
        ]),
    );
    put("zasoby/żółw na plaży.png", b"\x89PNG\r\n\x1a\n no pixels");
    put("zasoby/dźwięk.mp3", b"ID3 no text");
    fs
}

fn open(fs: &MemFs, clock: Arc<dyn Clock>, device_state: Option<DeviceStateConfig>) -> AppShell {
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some(VAULT.to_owned()),
            time_zone: TimeZone::get("Europe/Warsaw").expect("zone"),
            device_state,
            ..ShellConfig::default()
        },
    );
    assert_eq!(
        shell.active_vault_path(),
        Some(VAULT),
        "the notebook opened"
    );
    shell
}

/// A shell whose cache of attachments is in memory (no data folder: the browser build).
fn open_in_memory(fs: &MemFs) -> AppShell {
    open(fs, StepClock::new(0), None)
}

/// A shell with a data folder of its own (the desktop app).
fn open_with_data_folder(fs: &MemFs) -> AppShell {
    open(
        fs,
        StepClock::new(0),
        Some(DeviceStateConfig::in_app_data(APP_DATA)),
    )
}

fn search_with(shell: &mut AppShell, params: Value) -> Value {
    shell
        .handle_rpc("search.query", params)
        .unwrap_or_else(|e| panic!("search.query: {e}"))
}

fn search(shell: &mut AppShell, query: &str) -> Value {
    search_with(shell, json!({ "query": query }))
}

fn results(answer: &Value) -> &Vec<Value> {
    answer["results"].as_array().expect("results")
}

/// The results that are attachments, by path.
fn attachments(answer: &Value) -> Vec<&Value> {
    let mut found: Vec<&Value> = results(answer)
        .iter()
        .filter(|r| r["kind"] == "attachment")
        .collect();
    found.sort_by_key(|r| {
        r["attachment"]["path"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    });
    found
}

fn attachment_paths(answer: &Value) -> Vec<String> {
    attachments(answer)
        .iter()
        .map(|r| {
            r["attachment"]["path"]
                .as_str()
                .unwrap_or_default()
                .to_owned()
        })
        .collect()
}

/// The results that are notes: page ids in the order given.
fn note_ids(answer: &Value) -> Vec<String> {
    results(answer)
        .iter()
        .filter(|r| r["kind"] != "attachment")
        .map(|r| r["pageId"].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn attachment<'a>(answer: &'a Value, path: &str) -> &'a Value {
    attachments(answer)
        .into_iter()
        .find(|r| r["attachment"]["path"] == path)
        .unwrap_or_else(|| panic!("{path} is not among {:?}", attachment_paths(answer)))
}

const ALL_WITH_THE_WORD: [&str; 8] = [
    "zasoby/Atlas.epub",
    "zasoby/Notatki.odt",
    "zasoby/Prezentacja.pptx",
    "zasoby/Raport.docx",
    "zasoby/spis.pdf",
    "zasoby/stary.doc",
    "zasoby/wyklad.pdf",
    "zasoby/żółw na plaży.png",
];

// ---- Finding ------------------------------------------------------------------------------------

#[test]
fn a_word_is_found_in_every_kind_of_attachment_with_its_page_and_a_snippet() {
    let fs = notebook();
    let mut shell = open_in_memory(&fs);
    let answer = search(&mut shell, "żółw");

    // The notes are found as before, and come first.
    assert_eq!(note_ids(&answer), ["journals/2026_12_13.md", "Gady.md"]);
    let kinds: Vec<&str> = results(&answer)
        .iter()
        .map(|r| r["kind"].as_str().unwrap())
        .collect();
    let first_attachment = kinds.iter().position(|k| *k == "attachment").unwrap();
    assert!(
        kinds[first_attachment..].iter().all(|k| *k == "attachment"),
        "{kinds:?}"
    );
    assert_eq!(attachment_paths(&answer), ALL_WITH_THE_WORD);
    assert_eq!(answer["total"], 2 + ALL_WITH_THE_WORD.len());
    assert!(answer.get("attachmentsPending").is_none(), "{answer}");

    // A PDF: the page the word is on, of how many.
    let lecture = attachment(&answer, "zasoby/wyklad.pdf");
    assert_eq!(lecture["attachment"]["format"], "pdf");
    assert_eq!(lecture["attachment"]["page"], 3);
    assert_eq!(lecture["attachment"]["pageCount"], 3);
    assert_eq!(lecture["snippet"], "Strona trzecia: żółw");
    assert_eq!(lecture["pageTitle"], "wyklad.pdf");
    assert_eq!(lecture["pageId"], "zasoby/wyklad.pdf");
    assert_eq!(lecture["folderName"], "zasoby");
    assert_eq!(lecture["matchedTerms"], json!(["żółw"]));
    assert_eq!(lecture["extraMatches"], 0);
    assert!(lecture.get("line").is_none());
    let contents = attachment(&answer, "zasoby/spis.pdf");
    assert_eq!(contents["attachment"]["page"], 2);
    assert_eq!(contents["snippet"], "Rozdział 2: żółw");

    // Documents: the part, the slide, the chapter.
    let report = attachment(&answer, "zasoby/Raport.docx");
    assert_eq!(report["attachment"]["format"], "docx");
    assert_eq!(report["attachment"]["page"], 1);
    assert!(
        report["snippet"]
            .as_str()
            .unwrap()
            .contains("wygrzewał się żółw"),
        "{report}"
    );
    let slides = attachment(&answer, "zasoby/Prezentacja.pptx");
    assert_eq!(slides["attachment"]["format"], "pptx");
    assert_eq!(slides["attachment"]["page"], 3);
    assert_eq!(slides["attachment"]["pageCount"], 3);
    assert_eq!(slides["snippet"], "Gady: żółw, wąż i jaszczurka");
    let notes = attachment(&answer, "zasoby/Notatki.odt");
    assert_eq!(notes["attachment"]["format"], "odt");
    assert!(notes["snippet"].as_str().unwrap().contains("Żółw stepowy"));
    let book = attachment(&answer, "zasoby/Atlas.epub");
    assert_eq!(book["attachment"]["format"], "epub");
    assert_eq!(book["attachment"]["page"], 2);
    assert!(
        book["snippet"]
            .as_str()
            .unwrap()
            .contains("żółw czerwonolicy")
    );
    let old = attachment(&answer, "zasoby/stary.doc");
    assert_eq!(old["attachment"]["format"], "doc");
    assert!(
        old["snippet"]
            .as_str()
            .unwrap()
            .contains("żółw przechodzi przez łąkę")
    );

    // A picture is found by its name: no page.
    let picture = attachment(&answer, "zasoby/żółw na plaży.png");
    assert_eq!(picture["attachment"]["format"], "picture");
    assert!(picture["attachment"].get("page").is_none(), "{picture}");
}

#[test]
fn the_words_are_found_without_their_diacritics_and_in_any_case() {
    let fs = notebook();
    let mut shell = open_in_memory(&fs);
    assert_eq!(
        attachment_paths(&search(&mut shell, "zolw")),
        ALL_WITH_THE_WORD
    );
    assert_eq!(
        attachment_paths(&search(&mut shell, "ŻÓŁW")),
        ALL_WITH_THE_WORD
    );
    // Two words: both on the page.
    let answer = search(&mut shell, "gesla jazn");
    assert_eq!(
        attachment_paths(&answer),
        [
            "zasoby/slajdy.ppt",
            "zasoby/spis.pdf",
            "zasoby/stary.doc",
            "zasoby/wyklad.pdf"
        ]
    );
    assert_eq!(
        attachment(&answer, "zasoby/wyklad.pdf")["attachment"]["page"],
        1
    );
    assert_eq!(
        attachment(&answer, "zasoby/spis.pdf")["attachment"]["page"],
        3
    );
    let old_slides = attachment(&answer, "zasoby/slajdy.ppt");
    assert_eq!(old_slides["attachment"]["format"], "ppt");
    assert_eq!(old_slides["attachment"]["page"], 1);
    assert_eq!(old_slides["attachment"]["pageCount"], 3);
    // A word on two pages of a file: the best one, and how many more.
    let answer = search(&mut shell, "rozdział");
    let contents = attachment(&answer, "zasoby/spis.pdf");
    assert_eq!(contents["extraMatches"], 1, "{contents}");
    let book = attachment(&answer, "zasoby/Atlas.epub");
    assert_eq!(book["extraMatches"], 1, "{book}");
}

#[test]
fn a_file_whose_text_cannot_be_read_is_found_by_its_name() {
    let fs = notebook();
    let mut shell = open_in_memory(&fs);
    let answer = search(&mut shell, "zaszyfrowany");
    let locked = attachment(&answer, "zasoby/zaszyfrowany.pdf");
    assert_eq!(locked["attachment"]["format"], "pdf");
    assert!(locked["attachment"].get("page").is_none(), "{locked}");
    assert!(locked["attachment"].get("pageCount").is_none(), "{locked}");
    assert_eq!(locked["snippet"], "zaszyfrowany.pdf");
    // Its text (the lecture's, encrypted) is not found in it.
    assert!(
        !attachment_paths(&search(&mut shell, "trzecia"))
            .contains(&"zasoby/zaszyfrowany.pdf".to_owned())
    );
    // Sound has no text and no place in this search.
    assert!(results(&search(&mut shell, "dźwięk")).is_empty());
}

#[test]
fn a_file_too_large_to_read_is_found_by_its_name_and_never_taken_into_memory() {
    let fs = notebook();
    // 300 MB that take no memory here (a file the test double only says the size of).
    assert!(fs.write_sparse(&format!("{VAULT}/zasoby/ogromny skan.pdf"), 300 << 20));
    let mut shell = open_in_memory(&fs);
    let answer = search(&mut shell, "ogromny");
    let huge = attachment(&answer, "zasoby/ogromny skan.pdf");
    assert_eq!(huge["attachment"]["format"], "pdf");
    assert!(huge["attachment"].get("page").is_none(), "{huge}");
    // The other files are read as ever.
    assert_eq!(
        attachment_paths(&search(&mut shell, "żółw")),
        ALL_WITH_THE_WORD
    );
}

// ---- Filters ------------------------------------------------------------------------------------

#[test]
fn in_filters_narrow_the_results_to_kinds_of_files() {
    let fs = notebook();
    let mut shell = open_in_memory(&fs);
    let everything = search(&mut shell, "żółw");
    let notes = note_ids(&everything);

    let pdfs = search(&mut shell, "in:pdf żółw");
    assert_eq!(
        attachment_paths(&pdfs),
        ["zasoby/spis.pdf", "zasoby/wyklad.pdf"]
    );
    assert!(note_ids(&pdfs).is_empty());
    assert_eq!(pdfs["total"], 2);
    // The filter is no word of the search: what is highlighted is the word alone.
    assert_eq!(
        attachment(&pdfs, "zasoby/spis.pdf")["matchedTerms"],
        json!(["żółw"])
    );
    assert_eq!(pdfs["query"], "in:pdf żółw");

    let files = search(&mut shell, "żółw in:attachments");
    assert_eq!(attachment_paths(&files), ALL_WITH_THE_WORD);
    assert!(note_ids(&files).is_empty());

    let documents = search(&mut shell, "in:documents żółw");
    assert_eq!(
        attachment_paths(&documents),
        [
            "zasoby/Atlas.epub",
            "zasoby/Notatki.odt",
            "zasoby/Prezentacja.pptx",
            "zasoby/Raport.docx",
            "zasoby/stary.doc",
        ]
    );
    let pictures = search(&mut shell, "type:pictures żółw");
    assert_eq!(attachment_paths(&pictures), ["zasoby/żółw na plaży.png"]);

    // Notes alone: exactly the notes of the unfiltered search, in their order.
    let only_notes = search(&mut shell, "in:notes żółw");
    assert_eq!(note_ids(&only_notes), notes);
    assert!(attachment_paths(&only_notes).is_empty());
    assert_eq!(only_notes["total"], notes.len());
    // Polish names of the filters and their values, with or without diacritics.
    assert_eq!(
        note_ids(&search(&mut shell, "w:dziennik żółw")),
        ["journals/2026_12_13.md"]
    );
    assert_eq!(note_ids(&search(&mut shell, "in:pages żółw")), ["Gady.md"]);
    assert_eq!(
        attachment_paths(&search(&mut shell, "typ:Załączniki żółw")),
        ALL_WITH_THE_WORD
    );
    // Two filters: either kind.
    let both = search(&mut shell, "in:journals in:pdf żółw");
    assert_eq!(note_ids(&both), ["journals/2026_12_13.md"]);
    assert_eq!(
        attachment_paths(&both),
        ["zasoby/spis.pdf", "zasoby/wyklad.pdf"]
    );

    // What names no kind of file is no filter (its words are searched, in notes and files
    // alike), and a filter alone finds nothing.
    let no_filter = search(&mut shell, "in:nigdzie żółw");
    assert!(!note_ids(&no_filter).is_empty(), "{no_filter}");
    assert!(!attachment_paths(&no_filter).is_empty(), "{no_filter}");
    assert!(results(&search(&mut shell, "in:pdf")).is_empty());
}

#[test]
fn a_search_about_notes_alone_finds_no_attachment() {
    let fs = notebook();
    let mut shell = open_in_memory(&fs);
    for params in [
        json!({ "query": "żółw", "regex": true }),
        json!({ "query": "żółw", "caseSensitive": true }),
        json!({ "query": "path:Gady żółw" }),
        json!({ "query": "\"żółw błotny\"" }),
    ] {
        let answer = search_with(&mut shell, params.clone());
        assert!(attachment_paths(&answer).is_empty(), "{params}: {answer}");
        assert!(!note_ids(&answer).is_empty(), "{params}: {answer}");
    }
    // Before any attachment was looked at, nothing of them was read.
    assert!(fs.files_below("/").iter().all(|f| !f.ends_with(".bat")));
}

#[test]
fn a_notebook_without_attachments_answers_as_it_always_did() {
    let fs = MemFs::new();
    fs.mkdir_p(VAULT);
    fs.write_file(
        &format!("{VAULT}/Gady.md"),
        "# Gady\n\n- Żółw błotny\n".as_bytes(),
        None,
    );
    let mut shell = open_in_memory(&fs);
    let answer = search(&mut shell, "żółw");
    assert_eq!(answer["total"], 1);
    let only = &results(&answer)[0];
    assert_eq!(only["kind"], "block");
    assert!(only.get("attachment").is_none());
    assert!(answer.get("attachmentsPending").is_none());
}

#[test]
fn the_limit_and_the_order_take_the_attachments_in() {
    let fs = notebook();
    let mut shell = open_in_memory(&fs);
    let few = search_with(&mut shell, json!({ "query": "żółw", "limit": 2 }));
    assert_eq!(note_ids(&few).len(), 2);
    assert_eq!(attachment_paths(&few).len(), 2);

    let by_name = search_with(&mut shell, json!({ "query": "żółw", "sort": "nameAsc" }));
    let titles: Vec<&str> = results(&by_name)
        .iter()
        .map(|r| r["pageTitle"].as_str().unwrap())
        .collect();
    assert_eq!(titles.len(), 2 + ALL_WITH_THE_WORD.len());
    // Notes and files in one order of names: "Atlas.epub" before the note "Gady".
    let place = |title: &str| titles.iter().position(|t| *t == title).unwrap();
    assert!(place("Atlas.epub") < place("Gady"), "{titles:?}");
    assert!(place("Gady") < place("Notatki.odt"), "{titles:?}");
    assert!(place("Raport.docx") < place("wyklad.pdf"), "{titles:?}");
    let reversed = search_with(&mut shell, json!({ "query": "żółw", "sort": "nameDesc" }));
    let mut back: Vec<&str> = results(&reversed)
        .iter()
        .map(|r| r["pageTitle"].as_str().unwrap())
        .collect();
    back.reverse();
    assert_eq!(back, titles);
}

// ---- The cache ----------------------------------------------------------------------------------

fn cache_files(fs: &MemFs, suffix: &str) -> Vec<String> {
    // (Absolute paths, as the shell names them.)
    let mut files: Vec<String> = fs
        .files_below("/")
        .into_iter()
        .filter(|f| f.ends_with(suffix))
        .map(|f| format!("/{}", f.trim_start_matches('/')))
        .collect();
    files.sort();
    files
}

#[test]
fn without_a_data_folder_the_texts_are_kept_in_memory_and_nothing_is_written() {
    let fs = notebook();
    let before = fs.files_below("/");
    let mut shell = open_in_memory(&fs);
    let opened = fs.files_below("/");
    assert_eq!(
        attachment_paths(&search(&mut shell, "żółw")),
        ALL_WITH_THE_WORD
    );
    assert_eq!(
        attachment_paths(&search(&mut shell, "in:pdf trzecia")),
        ["zasoby/wyklad.pdf"]
    );
    // Searching wrote no file: not into the notebook, not anywhere.
    assert_eq!(fs.files_below("/"), opened);
    assert!(cache_files(&fs, ".bat").is_empty());
    assert!(cache_files(&fs, ".manifest").is_empty());
    assert!(opened.len() >= before.len());
}

#[test]
fn with_a_data_folder_the_cache_is_there_and_never_in_the_notebook() {
    let fs = notebook();
    let mut shell = open_with_data_folder(&fs);
    assert_eq!(
        attachment_paths(&search(&mut shell, "żółw")),
        ALL_WITH_THE_WORD
    );

    let state = shell.device_state_dir().expect("a state folder").to_owned();
    assert!(state.starts_with(&format!("{APP_DATA}/vaults/")), "{state}");
    let records = cache_files(&fs, ".bat");
    // One record for each file that was read: PDFs (the locked one too), documents — the
    // picture and the sound have none.
    assert_eq!(records.len(), 9, "{records:?}");
    let manifests = cache_files(&fs, ".manifest");
    assert_eq!(manifests.len(), 1, "{manifests:?}");
    for file in records.iter().chain(&manifests) {
        assert!(file.starts_with(&format!("{state}/attachments/")), "{file}");
        assert!(!file.starts_with(&format!("{VAULT}/")), "{file}");
    }
    assert!(manifests[0].starts_with(&format!("{state}/attachments/notebooks/")));
    // A record is what `brulion-attachments` reads back: the lecture's has its three pages.
    let lecture = records
        .iter()
        .filter_map(|file| decode_record(&fs.file(file)?))
        .find(|record| {
            record.kind == Kind::Pdf
                && record
                    .pages
                    .first()
                    .is_some_and(|p| p.text.contains("Wykład"))
        })
        .expect("the lecture's record");
    assert_eq!(lecture.page_count, 3);
    assert_eq!(lecture.pages[2].text, "Strona trzecia: żółw");
}

/// Every record of the cache rewritten to say `text` on its first page.
fn rewrite_records(fs: &MemFs, text: &str) {
    for file in cache_files(fs, ".bat") {
        let mut record: Record = decode_record(&fs.file(&file).unwrap()).expect("a record");
        if record.locked || record.unreadable {
            continue;
        }
        record.page_count = 1;
        record.pages = vec![Page {
            source: PageSource::TextLayer,
            text: text.to_owned(),
            ..Page::default()
        }];
        assert!(fs.write_file(&file, &encode_record(&record), None));
    }
}

#[test]
fn a_file_read_once_is_taken_from_the_cache_until_it_changes() {
    let fs = notebook();
    {
        let mut shell = open_with_data_folder(&fs);
        assert_eq!(
            attachment_paths(&search(&mut shell, "żółw")),
            ALL_WITH_THE_WORD
        );
    }
    // The records now say something the files never did: a shell started afterwards finds
    // that, so it read the cache and not the files.
    rewrite_records(&fs, "W pamięci podręcznej siedzi kameleon.");
    let mut shell = open_with_data_folder(&fs);
    let from_cache = search(&mut shell, "kameleon");
    assert_eq!(
        attachment_paths(&from_cache),
        [
            "zasoby/Atlas.epub",
            "zasoby/Notatki.odt",
            "zasoby/Prezentacja.pptx",
            "zasoby/Raport.docx",
            "zasoby/slajdy.ppt",
            "zasoby/spis.pdf",
            "zasoby/stary.doc",
            "zasoby/wyklad.pdf",
        ]
    );
    assert_eq!(
        attachment_paths(&search(&mut shell, "in:attachments żółw")),
        ["zasoby/żółw na plaży.png"]
    );

    // A file changes (another size, another time): it alone is read again. (Its new content
    // is the table of contents with a comment after its end: content the cache has no record
    // of — a record goes by the content's hash, whatever the file's name.)
    let later = 1_800_000_000_000;
    let changed_pdf = [SPIS_PDF, b"% a later edition\n"].concat();
    assert!(fs.write_file(
        &format!("{VAULT}/zasoby/wyklad.pdf"),
        &changed_pdf,
        Some(later)
    ));
    shell
        .apply_external_changes(&[ExternalChange::new(
            ExternalChangeKind::Modified,
            "zasoby/wyklad.pdf",
        )])
        .expect("the change is followed");
    let after = search(&mut shell, "skrypt");
    assert_eq!(attachment_paths(&after), ["zasoby/wyklad.pdf"]);
    assert_eq!(
        attachment(&after, "zasoby/wyklad.pdf")["attachment"]["page"],
        1
    );
    let still_cached = attachment_paths(&search(&mut shell, "kameleon"));
    assert_eq!(still_cached.len(), 7, "{still_cached:?}");
    assert!(!still_cached.contains(&"zasoby/wyklad.pdf".to_owned()));

    // A new file is found, a deleted one is gone.
    assert!(fs.write_file(
        &format!("{VAULT}/zasoby/Nowy.docx"),
        &docx(&["Kameleon jemeński zmienia barwy."]),
        Some(later),
    ));
    assert!(fs.remove_file(&format!("{VAULT}/zasoby/Raport.docx")));
    shell
        .apply_external_changes(&[
            ExternalChange::new(ExternalChangeKind::Created, "zasoby/Nowy.docx"),
            ExternalChange::new(ExternalChangeKind::Removed, "zasoby/Raport.docx"),
        ])
        .expect("the changes are followed");
    let changed = attachment_paths(&search(&mut shell, "kameleon"));
    assert!(
        changed.contains(&"zasoby/Nowy.docx".to_owned()),
        "{changed:?}"
    );
    assert!(
        !changed.contains(&"zasoby/Raport.docx".to_owned()),
        "{changed:?}"
    );
    assert_eq!(changed.len(), 7);
}

#[test]
fn a_cache_that_is_damaged_or_gone_is_made_again_from_the_files() {
    let fs = notebook();
    {
        let mut shell = open_with_data_folder(&fs);
        assert_eq!(
            attachment_paths(&search(&mut shell, "żółw")),
            ALL_WITH_THE_WORD
        );
    }
    let records = cache_files(&fs, ".bat");
    // Half of the records are cut short, the others deleted; the manifest still names them.
    for (i, file) in records.iter().enumerate() {
        if i % 2 == 0 {
            let bytes = fs.file(file).unwrap();
            assert!(fs.write_file(file, &bytes[..bytes.len() / 2], None));
        } else {
            assert!(fs.remove_file(file));
        }
    }
    let mut shell = open_with_data_folder(&fs);
    assert_eq!(
        attachment_paths(&search(&mut shell, "żółw")),
        ALL_WITH_THE_WORD
    );
    assert_eq!(cache_files(&fs, ".bat").len(), records.len());
    // And with the manifest gone too.
    drop(shell);
    for file in cache_files(&fs, ".manifest") {
        assert!(fs.remove_file(&file));
    }
    let mut shell = open_with_data_folder(&fs);
    assert_eq!(
        attachment_paths(&search(&mut shell, "żółw")),
        ALL_WITH_THE_WORD
    );
    assert_eq!(cache_files(&fs, ".manifest").len(), 1);
}

#[test]
fn a_query_reads_for_a_while_and_says_what_is_left() {
    let fs = notebook();
    // Each look at the clock is a second on: a query reads one file and answers.
    let mut shell = open(&fs, StepClock::new(1_000), None);
    let mut found = 0;
    let mut pending = usize::MAX;
    let mut rounds = 0;
    loop {
        let answer = search(&mut shell, "in:attachments żółw");
        let now = attachment_paths(&answer).len();
        assert!(now >= found, "a file found stays found");
        found = now;
        rounds += 1;
        match answer.get("attachmentsPending").and_then(Value::as_u64) {
            Some(left) => {
                let left = left as usize;
                assert!(left > 0 && left < pending, "{left} after {pending}");
                pending = left;
            }
            None => break,
        }
        assert!(rounds < 50, "the reading ends");
    }
    assert!(
        rounds > 3,
        "the files were read over several queries: {rounds}"
    );
    assert_eq!(found, ALL_WITH_THE_WORD.len());
    // Nothing is left: the next query reads nothing and finds the same.
    let again = search(&mut shell, "in:attachments żółw");
    assert!(again.get("attachmentsPending").is_none());
    assert_eq!(attachment_paths(&again), ALL_WITH_THE_WORD);
}

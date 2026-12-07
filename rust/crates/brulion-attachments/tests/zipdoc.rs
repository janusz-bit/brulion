//! `tst_documenttext`'s rows of the ZIP document formats (DOCX, PPTX, XLSX, ODT, ODS, ODP, EPUB),
//! their pictures and `read_document_picture`, hostile and damaged archives / XML, limits,
//! records and full-text search.

use std::io::{self, Cursor, Read, Seek, SeekFrom, Write};
use std::time::Instant;

use brulion_attachments::*;
use brulion_qt::to_html_escaped;
use brulion_util::strings::utf16_len;
use flate2::write::DeflateEncoder;
use flate2::{Compression, Crc};

const W: &str = "xmlns:w='http://schemas.openxmlformats.org/wordprocessingml/2006/main' \
                 xmlns:mc='http://schemas.openxmlformats.org/markup-compatibility/2006'";
const A: &str = "xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main' \
                 xmlns:p='http://schemas.openxmlformats.org/presentationml/2006/main' \
                 xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships'";
const RELS: &str = "xmlns='http://schemas.openxmlformats.org/package/2006/relationships'";
const ODF: &str = "xmlns:office='urn:oasis:names:tc:opendocument:xmlns:office:1.0' \
                   xmlns:text='urn:oasis:names:tc:opendocument:xmlns:text:1.0' \
                   xmlns:dc='http://purl.org/dc/elements/1.1/'";

#[derive(Clone)]
struct FileEntry {
    path: String,
    data: Vec<u8>,
}

fn entry(path: &str, xml: &str) -> FileEntry {
    FileEntry {
        path: path.to_owned(),
        data: xml.as_bytes().to_vec(),
    }
}

fn raw_entry(path: &str, data: Vec<u8>) -> FileEntry {
    FileEntry {
        path: path.to_owned(),
        data,
    }
}

/// Packs `entries` into a standard deflated ZIP archive (UTF-8 filenames, CRC-32).
fn zip(entries: &[FileEntry]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for item in entries {
        let name = item.path.as_bytes();
        let mut crc = Crc::new();
        crc.update(&item.data);
        let crc_sum = crc.sum();

        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(&item.data).expect("deflate write");
        let compressed = encoder.finish().expect("deflate finish");

        let local_offset = out.len() as u32;
        let comp_len = compressed.len() as u32;
        let uncomp_len = item.data.len() as u32;
        let name_len = name.len() as u16;

        // Local file header (30 bytes + name + data).
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
        out.extend_from_slice(&8u16.to_le_bytes()); // deflate
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc_sum.to_le_bytes());
        out.extend_from_slice(&comp_len.to_le_bytes());
        out.extend_from_slice(&uncomp_len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name);
        out.extend_from_slice(&compressed);

        // Central directory header (46 bytes + name).
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&0x0314u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
        central.extend_from_slice(&8u16.to_le_bytes()); // deflate
        central.extend_from_slice(&0u16.to_le_bytes()); // mod time
        central.extend_from_slice(&0u16.to_le_bytes()); // mod date
        central.extend_from_slice(&crc_sum.to_le_bytes());
        central.extend_from_slice(&comp_len.to_le_bytes());
        central.extend_from_slice(&uncomp_len.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central.extend_from_slice(&0u16.to_le_bytes()); // disk number start
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&local_offset.to_le_bytes());
        central.extend_from_slice(name);
    }

    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);

    // End of central directory record (22 bytes).
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // disk
    out.extend_from_slice(&0u16.to_le_bytes()); // central dir disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len
    out
}

fn read(
    bytes: &[u8],
    format: DocumentFormat,
    limits: &DocumentLimits,
    cancelled: &mut dyn FnMut() -> bool,
) -> Option<DocumentText> {
    extract_document_text(&mut Cursor::new(bytes), format, limits, cancelled)
}

fn must_read(bytes: &[u8], format: DocumentFormat) -> DocumentText {
    read(bytes, format, &DocumentLimits::default(), &mut || false).unwrap_or_default()
}

fn must_read_with(bytes: &[u8], format: DocumentFormat, limits: &DocumentLimits) -> DocumentText {
    read(bytes, format, limits, &mut || false).unwrap_or_default()
}

fn docx_body(body: &str) -> String {
    format!(
        "<?xml version='1.0' encoding='UTF-8' standalone='yes'?><w:document {W}><w:body>{body}</w:body></w:document>"
    )
}

fn para(text: &str) -> String {
    format!(
        "<w:p><w:r><w:t xml:space='preserve'>{}</w:t></w:r></w:p>",
        to_html_escaped(text)
    )
}

fn docx(body: &str, more: &[FileEntry]) -> Vec<u8> {
    let mut entries = vec![
        entry(
            "[Content_Types].xml",
            "<Types xmlns='http://schemas.openxmlformats.org/package/2006/content-types'/>",
        ),
        entry(
            "_rels/.rels",
            &format!(
                "<Relationships {RELS}><Relationship Id='rId1' Type='http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument' Target='word/document.xml'/></Relationships>"
            ),
        ),
        entry("word/document.xml", &docx_body(body)),
        raw_entry("word/media/image1.png", vec![0x7f; 2000]),
    ];
    entries.extend_from_slice(more);
    zip(&entries)
}

fn slide(paragraphs: &[&str]) -> String {
    let mut body = String::new();
    for p in paragraphs {
        body.push_str("<a:p><a:r><a:t>");
        body.push_str(&to_html_escaped(p));
        body.push_str("</a:t></a:r></a:p>");
    }
    format!(
        "<p:sld {A}><p:cSld><p:spTree><p:sp><p:txBody>{body}</p:txBody></p:sp></p:spTree></p:cSld></p:sld>"
    )
}

fn slide_entries() -> Vec<FileEntry> {
    // Listed in the order 2, 10, 1 (the reading order is the list's, not the file names').
    vec![
        entry(
            "ppt/presentation.xml",
            &format!(
                "<p:presentation {A}><p:sldIdLst><p:sldId id='256' r:id='rId5'/><p:sldId id='257' r:id='rId9'/><p:sldId id='258' r:id='rId3'/></p:sldIdLst></p:presentation>"
            ),
        ),
        entry(
            "ppt/_rels/presentation.xml.rels",
            &format!(
                "<Relationships {RELS}><Relationship Id='rId3' Type='x/slide' Target='slides/slide1.xml'/>\
                 <Relationship Id='rId5' Type='x/slide' Target='slides/slide2.xml'/>\
                 <Relationship Id='rId9' Type='x/slide' Target='/ppt/slides/slide10.xml'/></Relationships>"
            ),
        ),
        entry(
            "ppt/slides/slide1.xml",
            &slide(&["Pierwszy slajd", "Żółć i gęślą"]),
        ),
        entry(
            "ppt/slides/slide2.xml",
            &slide(&["Drugi slajd", "Zażółć gęślą jaźń"]),
        ),
        entry(
            "ppt/slides/slide10.xml",
            &format!(
                "<p:sld {A}><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>Dziesiąty</a:t></a:r><a:br/><a:r><a:t>po łamaniu</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"
            ),
        ),
    ]
}

fn odt(body: &str, more: &[FileEntry]) -> Vec<u8> {
    let mut entries = vec![
        raw_entry(
            "mimetype",
            b"application/vnd.oasis.opendocument.text".to_vec(),
        ),
        entry(
            "content.xml",
            &format!(
                "<office:document-content {ODF}><office:body><office:text>{body}</office:text></office:body></office:document-content>"
            ),
        ),
        entry("META-INF/manifest.xml", "<manifest/>"),
    ];
    entries.extend_from_slice(more);
    zip(&entries)
}

fn epub(more: &[FileEntry], spine: &str) -> Vec<u8> {
    let itemrefs = if spine.is_empty() {
        "<itemref idref='ch1'/><itemref idref='ncx'/><itemref idref='ch2'/>"
    } else {
        spine
    };
    let mut entries = vec![
        raw_entry("mimetype", b"application/epub+zip".to_vec()),
        entry(
            "META-INF/container.xml",
            "<container xmlns='urn:oasis:names:tc:opendocument:xmlns:container'><rootfiles>\
             <rootfile full-path='OEBPS/content.opf' media-type='application/oebps-package+xml'/>\
             </rootfiles></container>",
        ),
        entry(
            "OEBPS/content.opf",
            &format!(
                "<package xmlns='http://www.idpf.org/2007/opf'><manifest>\
                 <item id='ch2' href='text/ch2.xhtml' media-type='application/xhtml+xml'/>\
                 <item id='ch1' href='text/rozdzia%C5%82%201.xhtml#start' media-type='application/xhtml+xml'/>\
                 <item id='ncx' href='toc.ncx' media-type='application/x-dtbncx+xml'/>\
                 <item id='css' href='style.css' media-type='text/css'/></manifest><spine toc='ncx'>{itemrefs}</spine></package>"
            ),
        ),
        entry(
            "OEBPS/text/ch2.xhtml",
            "<html xmlns='http://www.w3.org/1999/xhtml'><body><h1>Rozdział drugi</h1><p>Wąż i jeż.</p></body></html>",
        ),
        entry(
            "OEBPS/text/rozdział 1.xhtml",
            "<?xml version='1.0'?><!DOCTYPE html PUBLIC '-//W3C//DTD XHTML 1.1//EN' 'http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd'>\
             <html xmlns='http://www.w3.org/1999/xhtml'><head><title>Tytuł głowy</title>\
             <style>p { color: red }</style><script>var ukryte = 'skrypt';</script></head>\
             <body><h1>Rozdział pierwszy</h1><p>Zażółć&#160;gęślą <b>jaźń</b> i&#322;&#261;ka.</p>\
             <p>Druga<br/>linia</p><svg><text>napis svg</text></svg></body></html>",
        ),
        entry(
            "OEBPS/toc.ncx",
            "<ncx><navMap><navLabel><text>Spis</text></navLabel></navMap></ncx>",
        ),
        entry("OEBPS/style.css", "p { color: blue }"),
    ];
    // (`more` replaces a file of the same name.)
    for e in more {
        entries.retain(|old| old.path != e.path);
    }
    entries.extend_from_slice(more);
    zip(&entries)
}

/// Patches every central directory header whose entry name equals `name`.
fn patch_central(zip_bytes: &mut [u8], name: &[u8], mut patch: impl FnMut(&mut [u8])) {
    let mut at = 0usize;
    let mut found = false;
    while at + 46 <= zip_bytes.len() {
        let Some(rel) = zip_bytes[at..].windows(4).position(|w| w == b"PK\x01\x02") else {
            break;
        };
        at += rel;
        if at + 46 > zip_bytes.len() {
            break;
        }
        let len = usize::from(u16::from_le_bytes([zip_bytes[at + 28], zip_bytes[at + 29]]));
        if at + 46 + len <= zip_bytes.len() && &zip_bytes[at + 46..at + 46 + len] == name {
            patch(&mut zip_bytes[at..]);
            found = true;
        }
        at += 4;
    }
    assert!(
        found,
        "central header not found: {}",
        String::from_utf8_lossy(name)
    );
}

fn put_u32(slice: &mut [u8], v: u32) {
    slice[..4].copy_from_slice(&v.to_le_bytes());
}

fn rfind_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).rposition(|w| w == needle)
}

fn s(items: &[&str]) -> Vec<String> {
    items.iter().map(|x| (*x).to_owned()).collect()
}

// ---- DOCX ---------------------------------------------------------------------------------------

#[test]
fn docx_text() {
    let body = "<w:p><w:r><w:t>Zażółć gęślą jaźń</w:t></w:r><w:r><w:tab/><w:t xml:space='preserve'>Żółw </w:t></w:r>\
                <w:r><w:t>idzie</w:t></w:r></w:p>\
                <w:p><w:r><w:t>Pierwsza linia</w:t><w:br/><w:t>druga linia</w:t><w:noBreakHyphen/><w:t>x</w:t></w:r></w:p>\
                <w:p><w:r><mc:AlternateContent><mc:Choice><w:drawing><w:txbxContent><w:p><w:r><w:t>Napis w ramce</w:t></w:r></w:p>\
                </w:txbxContent></w:drawing></mc:Choice><mc:Fallback><w:pict><w:txbxContent><w:p><w:r><w:t>Napis w ramce</w:t></w:r></w:p>\
                </w:txbxContent></w:pict></mc:Fallback></mc:AlternateContent></w:r></w:p>\
                <w:p><w:del><w:r><w:delText>usunięte słowo</w:delText></w:r></w:del><w:r><w:instrText>PAGE</w:instrText></w:r>\
                <w:ins><w:r><w:t>Zostało</w:t></w:r></w:ins></w:p>\
                <w:p/><w:p><w:r><w:t>   </w:t></w:r></w:p>";
    let file = docx(
        body,
        &[
            entry(
                "word/footnotes.xml",
                &format!(
                    "<w:footnotes {W}><w:footnote w:type='separator'><w:p><w:r><w:separator/></w:r></w:p></w:footnote>\
                     <w:footnote w:id='1'><w:p><w:r><w:t>Przypis o łące</w:t></w:r></w:p></w:footnote></w:footnotes>"
                ),
            ),
            entry(
                "word/endnotes.xml",
                &format!(
                    "<w:endnotes {W}><w:endnote w:id='1'><w:p><w:r><w:t>Przypis końcowy</w:t></w:r></w:p></w:endnote></w:endnotes>"
                ),
            ),
        ],
    );
    let text = must_read(&file, DocumentFormat::Docx);
    assert_eq!(text.status, DocumentStatus::Ok);
    assert!(!text.truncated);
    assert_eq!(
        text.pages,
        s(&[
            "Zażółć gęślą jaźń\tŻółw idzie\nPierwsza linia\ndruga linia-x\nNapis w ramce\nZostało\n\
             Przypis o łące\nPrzypis końcowy"
        ])
    );
}

#[test]
fn docx_main_part_from_relationships() {
    // `_rels/.rels` names the main part: not always `word/document.xml`.
    let entries = [
        entry(
            "_rels/.rels",
            &format!(
                "<Relationships {RELS}><Relationship Id='r' Type='http://purl.oclc.org/ooxml/officeDocument/relationships/officeDocument' Target='/word/główny.xml'/></Relationships>"
            ),
        ),
        entry("word/główny.xml", &docx_body(&para("Tekst w innym pliku"))),
        entry("word/document.xml", &docx_body(&para("Nie ten"))),
    ];
    assert_eq!(
        must_read(&zip(&entries), DocumentFormat::Docx).pages,
        s(&["Tekst w innym pliku"])
    );
}

#[test]
fn docx_headers_footers_comments() {
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
    let entries = [
        entry("word/document.xml", &docx_body(&para("Treść umowy"))),
        entry(
            "word/_rels/document.xml.rels",
            &format!(
                "<Relationships {RELS}>\
                 <Relationship Id='h1' Type='{rel}header' Target='header1.xml'/>\
                 <Relationship Id='h2' Type='{rel}header' Target='header1.xml'/>\
                 <Relationship Id='f1' Type='{rel}footer' Target='footer1.xml'/>\
                 <Relationship Id='c1' Type='{rel}comments' Target='comments.xml'/>\
                 <Relationship Id='s' Type='{rel}styles' Target='styles.xml'/></Relationships>"
            ),
        ),
        entry(
            "word/header1.xml",
            &format!("<w:hdr {W}><w:p><w:r><w:t>Nagłówek: Spółka Żółw</w:t></w:r></w:p></w:hdr>"),
        ),
        entry(
            "word/footer1.xml",
            &format!("<w:ftr {W}><w:p><w:r><w:t>Stopka — strona</w:t></w:r></w:p></w:ftr>"),
        ),
        entry(
            "word/comments.xml",
            &format!(
                "<w:comments {W}><w:comment w:id='0' w:author='Łucja'><w:p><w:r><w:t>Sprawdzić termin</w:t></w:r></w:p></w:comment></w:comments>"
            ),
        ),
        entry(
            "word/styles.xml",
            &format!("<w:styles {W}><w:p><w:r><w:t>nie tekst</w:t></w:r></w:p></w:styles>"),
        ),
    ];
    assert_eq!(
        must_read(&zip(&entries), DocumentFormat::Docx).pages,
        s(&["Treść umowy\nSprawdzić termin\nNagłówek: Spółka Żółw\nStopka — strona"])
    );
}

#[test]
fn docx_parts() {
    let mut body = String::new();
    for i in 0..100 {
        body.push_str(&para(&format!(
            "Akapit numer {i}: zażółć gęślą jaźń, wąż i jeż w łące."
        )));
    }
    let file = docx(&body, &[]);
    let limits = DocumentLimits {
        part_chars: 1000,
        ..DocumentLimits::default()
    };
    let text = must_read_with(&file, DocumentFormat::Docx, &limits);
    assert_eq!(text.status, DocumentStatus::Ok);
    assert!(
        (5..=10).contains(&text.pages.len()),
        "pages: {}",
        text.pages.len()
    );
    let all = text.pages.join("\n");
    for i in 0..100 {
        assert!(all.contains(&format!("Akapit numer {i}: zażółć")));
    }
    assert!(all.find("numer 7:").unwrap() < all.find("numer 8:").unwrap());
    for page in &text.pages {
        assert!(!page.is_empty());
    }
    assert!(must_read(&file, DocumentFormat::Docx).pages.len() < text.pages.len());
}

#[test]
fn docx_no_text() {
    let text = must_read(&docx("<w:p/>", &[]), DocumentFormat::Docx);
    assert_eq!(text.status, DocumentStatus::Ok);
    assert!(text.pages.is_empty());
}

#[test]
fn docx_missing_main_part() {
    let file = zip(&[entry("word/other.xml", "<x/>")]);
    assert_eq!(
        must_read(&file, DocumentFormat::Docx).status,
        DocumentStatus::Unreadable
    );
}

// ---- PPTX ---------------------------------------------------------------------------------------

#[test]
fn pptx_slides_in_the_lists_order() {
    let text = must_read(&zip(&slide_entries()), DocumentFormat::Pptx);
    assert_eq!(text.status, DocumentStatus::Ok);
    assert_eq!(
        text.pages,
        s(&[
            "Drugi slajd\nZażółć gęślą jaźń",
            "Dziesiąty\npo łamaniu",
            "Pierwszy slajd\nŻółć i gęślą",
        ])
    );
}

#[test]
fn pptx_slides_by_number() {
    // No slide list: slide1, slide2, slide10 (not slide1, slide10, slide2).
    let entries = slide_entries();
    let text = must_read(&zip(&entries[2..]), DocumentFormat::Pptx);
    assert_eq!(text.status, DocumentStatus::Ok);
    assert_eq!(
        text.pages,
        s(&[
            "Pierwszy slajd\nŻółć i gęślą",
            "Drugi slajd\nZażółć gęślą jaźń",
            "Dziesiąty\npo łamaniu",
        ])
    );
}

#[test]
fn pptx_empty_slide_keeps_its_place() {
    let mut entries = slide_entries();
    entries[2] = entry("ppt/slides/slide1.xml", &slide(&[]));
    let text = must_read(&zip(&entries), DocumentFormat::Pptx);
    assert_eq!(text.pages.len(), 3);
    assert_eq!(text.pages[2], "");
}

#[test]
fn pptx_speaker_notes() {
    let mut entries = slide_entries();
    entries.push(entry(
        "ppt/slides/_rels/slide2.xml.rels",
        &format!(
            "<Relationships {RELS}><Relationship Id='rId1' Type='http://x/relationships/notesSlide' \
             Target='../notesSlides/notesSlide7.xml'/></Relationships>"
        ),
    ));
    entries.push(entry(
        "ppt/notesSlides/notesSlide7.xml",
        &format!(
            "<p:notes {A}><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>Powiedzieć o żółwiu</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:notes>"
        ),
    ));
    let text = must_read(&zip(&entries), DocumentFormat::Pptx);
    assert_eq!(
        text.pages[0],
        "Drugi slajd\nZażółć gęślą jaźń\n\nPowiedzieć o żółwiu"
    );
    assert_eq!(text.pages[2], "Pierwszy slajd\nŻółć i gęślą");
}

#[test]
fn pptx_presentation_from_relationships() {
    let mut entries = slide_entries();
    entries[0] = entry(
        "deck/main.xml",
        &format!(
            "<p:presentation {A}><p:sldIdLst><p:sldId id='256' r:id='rId5'/><p:sldId id='257' r:id='rId5'/></p:sldIdLst></p:presentation>"
        ),
    );
    entries[1] = entry(
        "deck/_rels/main.xml.rels",
        &format!(
            "<Relationships {RELS}><Relationship Id='rId5' Type='x/slide' Target='../ppt/slides/slide2.xml'/></Relationships>"
        ),
    );
    entries.push(entry(
        "_rels/.rels",
        &format!(
            "<Relationships {RELS}><Relationship Id='rId0' Type='x/metadata/core-properties' Target='docProps/core.xml'/>\
             <Relationship Id='rId1' Type='http://x/relationships/officeDocument' Target='/deck/main.xml'/></Relationships>"
        ),
    ));
    assert_eq!(
        must_read(&zip(&entries), DocumentFormat::Pptx).pages,
        s(&["Drugi slajd\nZażółć gęślą jaźń"])
    );
}

#[test]
fn pptx_not_a_presentation() {
    assert_eq!(
        must_read(&zip(&[entry("x.xml", "<x/>")]), DocumentFormat::Pptx).status,
        DocumentStatus::Unreadable
    );
}

// ---- ODT / ODS / ODP / XLSX ---------------------------------------------------------------------

#[test]
fn odt_text() {
    let text = must_read(
        &odt(
            "<text:h text:outline-level='1'>Rozdział pierwszy</text:h>\
             <text:p>Zażółć<text:s text:c='3'/>gęślą<text:tab/>jaźń<text:line-break/>nowa linia<text:s/>koniec</text:p>\
             <text:tracked-changes><text:changed-region><text:deletion><text:p>skasowane</text:p></text:deletion>\
             </text:changed-region></text:tracked-changes>\
             <text:p>Przypis<text:note text:note-class='footnote'><text:note-citation>1</text:note-citation>\
             <text:note-body><text:p>Treść przypisu o łące</text:p></text:note-body></text:note> dalej</text:p>\
             <text:p><office:annotation><dc:creator>Jan Kowalski</dc:creator><dc:date>2024-01-01T10:00:00</dc:date>\
             <text:p>Uwaga recenzenta</text:p></office:annotation>Po uwadze</text:p>\
             <text:list><text:list-item><text:p>Punkt listy</text:p></text:list-item></text:list>",
            &[],
        ),
        DocumentFormat::Odt,
    );
    assert_eq!(text.status, DocumentStatus::Ok);
    assert_eq!(
        text.pages,
        s(&[
            "Rozdział pierwszy\nZażółć   gęślą\tjaźń\nnowa linia koniec\nTreść przypisu o łące\n\
             Przypis dalej\nUwaga recenzenta\nPo uwadze\nPunkt listy"
        ])
    );
}

#[test]
fn odt_headers_and_footers() {
    let styles = format!(
        "<office:document-styles {ODF} xmlns:style='urn:oasis:names:tc:opendocument:xmlns:style:1.0'>\
         <office:master-styles><style:master-page style:name='Standard'>\
         <style:header><text:p>Nagłówek firmy Żółw</text:p></style:header>\
         <style:footer><text:p>Stopka — poufne</text:p></style:footer>\
         </style:master-page></office:master-styles></office:document-styles>"
    );
    assert_eq!(
        must_read(
            &odt("<text:p>Treść</text:p>", &[entry("styles.xml", &styles)]),
            DocumentFormat::Odt
        )
        .pages,
        s(&["Treść\nNagłówek firmy Żółw\nStopka — poufne"])
    );
    // No styles.xml: the text alone.
    assert_eq!(
        must_read(&odt("<text:p>Treść</text:p>", &[]), DocumentFormat::Odt).pages,
        s(&["Treść"])
    );
}

#[test]
fn ods_and_odp() {
    let cells = "<office:spreadsheet><table:table table:name='Budżet'><table:table-row>\
                 <table:table-cell><text:p>Czynsz</text:p></table:table-cell>\
                 <table:table-cell office:value-type='float' office:value='1200'><text:p>1200</text:p></table:table-cell>\
                 </table:table-row></table:table></office:spreadsheet>";
    let mut ods = [
        raw_entry(
            "mimetype",
            b"application/vnd.oasis.opendocument.spreadsheet".to_vec(),
        ),
        entry(
            "content.xml",
            &format!(
                "<office:document-content {ODF} xmlns:table='urn:oasis:names:tc:opendocument:xmlns:table:1.0'>\
                 <office:body>{cells}</office:body></office:document-content>"
            ),
        ),
        entry("META-INF/manifest.xml", "<manifest/>"),
    ];
    assert_eq!(
        must_read(&zip(&ods), DocumentFormat::Ods).pages,
        s(&["Czynsz\n1200"])
    );

    let mut odp = [
        raw_entry(
            "mimetype",
            b"application/vnd.oasis.opendocument.presentation".to_vec(),
        ),
        entry(
            "content.xml",
            &format!(
                "<office:document-content {ODF} xmlns:draw='urn:oasis:names:tc:opendocument:xmlns:drawing:1.0'>\
                 <office:body><office:presentation><draw:page><draw:frame><draw:text-box>\
                 <text:p>Slajd o łące</text:p></draw:text-box></draw:frame></draw:page>\
                 </office:presentation></office:body></office:document-content>"
            ),
        ),
        entry("META-INF/manifest.xml", "<manifest/>"),
    ];
    assert_eq!(
        must_read(&zip(&odp), DocumentFormat::Odp).pages,
        s(&["Slajd o łące"])
    );

    // Each sheet and each slide a page of its own, an empty one none.
    let two = "<office:spreadsheet><table:table table:name='A'><table:table-row><table:table-cell>\
               <text:p>Pierwszy arkusz</text:p></table:table-cell></table:table-row></table:table>\
               <table:table table:name='Pusty'/>\
               <table:table table:name='B'><table:table-row><table:table-cell><text:p>Drugi arkusz</text:p>\
               </table:table-cell></table:table-row></table:table></office:spreadsheet>";
    ods[1] = entry(
        "content.xml",
        &format!(
            "<office:document-content {ODF} xmlns:table='urn:oasis:names:tc:opendocument:xmlns:table:1.0'>\
             <office:body>{two}</office:body></office:document-content>"
        ),
    );
    assert_eq!(
        must_read(&zip(&ods), DocumentFormat::Ods).pages,
        s(&["Pierwszy arkusz", "Drugi arkusz"])
    );

    odp[1] = entry(
        "content.xml",
        &format!(
            "<office:document-content {ODF} xmlns:draw='urn:oasis:names:tc:opendocument:xmlns:drawing:1.0'>\
             <office:body><office:presentation>\
             <draw:page><draw:frame><draw:text-box><text:p>Slajd 1</text:p></draw:text-box></draw:frame></draw:page>\
             <draw:page><draw:frame><draw:text-box><text:p>Slajd 2</text:p></draw:text-box></draw:frame></draw:page>\
             </office:presentation></office:body></office:document-content>"
        ),
    );
    assert_eq!(
        must_read(&zip(&odp), DocumentFormat::Odp).pages,
        s(&["Slajd 1", "Slajd 2"])
    );

    // A text's tables stay in its text.
    assert_eq!(
        must_read(
            &odt(
                "<text:p>Przed</text:p><table:table xmlns:table='urn:oasis:names:tc:opendocument:xmlns:table:1.0'>\
                 <table:table-row><table:table-cell><text:p>Komórka</text:p></table:table-cell></table:table-row>\
                 </table:table><text:p>Po</text:p>",
                &[]
            ),
            DocumentFormat::Odt
        )
        .pages,
        s(&["Przed\nKomórka\nPo"])
    );
    assert_eq!(kind_name(kind_of(DocumentFormat::Odp)), "document");
    assert_eq!(kind_name(kind_of(DocumentFormat::Xlsx)), "document");
}

#[test]
fn xlsx_sheets() {
    let ns = "xmlns='http://schemas.openxmlformats.org/spreadsheetml/2006/main' \
              xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships'";
    let entries = [
        entry(
            "xl/workbook.xml",
            &format!(
                "<workbook {ns}><sheets><sheet name='Druga' sheetId='2' r:id='rId2'/>\
                 <sheet name='Pierwsza' sheetId='1' r:id='rId1'/></sheets></workbook>"
            ),
        ),
        entry(
            "xl/_rels/workbook.xml.rels",
            &format!(
                "<Relationships {RELS}>\
                 <Relationship Id='rId1' Type='x/worksheet' Target='worksheets/sheet1.xml'/>\
                 <Relationship Id='rId2' Type='x/worksheet' Target='worksheets/sheet2.xml'/></Relationships>"
            ),
        ),
        entry(
            "xl/sharedStrings.xml",
            &format!(
                "<sst {ns}><si><t>Zażółć</t></si><si><r><t>gęślą </t></r><r><t>jaźń</t></r></si>\
                 <si><t>Łąka</t><rPh><t>fonetyka</t></rPh></si></sst>"
            ),
        ),
        entry(
            "xl/worksheets/sheet1.xml",
            &format!(
                "<worksheet {ns}><sheetData>\
                 <row r='1'><c r='A1' t='s'><v>0</v></c><c r='B1' t='s'><v>1</v></c></row>\
                 <row r='2'><c r='A2'><v>42.5</v></c><c r='B2' t='inlineStr'><is><t>w linii</t></is></c>\
                 <c r='C2'><f>A2*2</f><v>85</v></c><c r='D2' t='s'><v>99</v></c></row></sheetData></worksheet>"
            ),
        ),
        entry(
            "xl/worksheets/sheet2.xml",
            &format!(
                "<worksheet {ns}><sheetData><row r='1'><c r='A1' t='s'><v>2</v></c></row></sheetData></worksheet>"
            ),
        ),
    ];
    let text = must_read(&zip(&entries), DocumentFormat::Xlsx);
    assert_eq!(text.status, DocumentStatus::Ok);
    assert_eq!(
        text.pages,
        s(&["Łąka", "Zażółć\tgęślą jaźń\n42.5\tw linii\t85"])
    );
    assert_eq!(
        must_read(&zip(&[entry("x.xml", "<x/>")]), DocumentFormat::Xlsx).status,
        DocumentStatus::Unreadable
    );

    // Shared strings / sheet with a DOCTYPE declaring entities: refused, workbook still reads.
    let mut hostile = entries;
    hostile[2] = entry(
        "xl/sharedStrings.xml",
        &format!(
            "<!DOCTYPE sst [<!ENTITY a 'ha'><!ENTITY b '&a;&a;&a;&a;'>]><sst {ns}><si><t>&b;</t></si></sst>"
        ),
    );
    hostile[4] = entry(
        "xl/worksheets/sheet2.xml",
        &format!(
            "<!DOCTYPE worksheet [<!ENTITY x 'y'>]><worksheet {ns}><sheetData><row><c t='inlineStr'><is><t>&x;</t></is></c></row></sheetData></worksheet>"
        ),
    );
    let guarded = must_read(&zip(&hostile), DocumentFormat::Xlsx);
    assert_eq!(guarded.status, DocumentStatus::Ok);
    assert_eq!(guarded.pages, s(&["", "42.5\tw linii\t85"]));

    // A record of these kinds survives the cache.
    for f in [
        DocumentFormat::Xlsx,
        DocumentFormat::Ods,
        DocumentFormat::Odp,
    ] {
        let r = document_record(f, &text, 3);
        assert_eq!(decode_record(&encode_record(&r)).unwrap().kind, kind_of(f));
    }
}

#[test]
fn odt_encrypted() {
    let entries = [
        raw_entry(
            "mimetype",
            b"application/vnd.oasis.opendocument.text".to_vec(),
        ),
        entry(
            "META-INF/manifest.xml",
            "<manifest xmlns:manifest='urn:oasis:names:tc:opendocument:xmlns:manifest:1.0'>\
             <manifest:file-entry><manifest:encryption-data manifest:checksum='x'/></manifest:file-entry></manifest>",
        ),
        raw_entry("content.xml", b"\x01\x02garbage".to_vec()),
    ];
    let text = must_read(&zip(&entries), DocumentFormat::Odt);
    assert_eq!(text.status, DocumentStatus::Locked);
    assert!(text.pages.is_empty());
}

// ---- EPUB ---------------------------------------------------------------------------------------

#[test]
fn epub_spine_order() {
    let text = must_read(&epub(&[], ""), DocumentFormat::Epub);
    assert_eq!(text.status, DocumentStatus::Ok);
    assert_eq!(
        text.pages,
        s(&[
            "Rozdział pierwszy\nZażółć gęślą jaźń iłąka.\nDruga\nlinia",
            "Rozdział drugi\nWąż i jeż.",
        ])
    );
}

#[test]
fn epub_named_entities() {
    let entries = [
        raw_entry("mimetype", b"application/epub+zip".to_vec()),
        entry(
            "META-INF/container.xml",
            "<container><rootfiles><rootfile full-path='o.opf'/></rootfiles></container>",
        ),
        entry(
            "o.opf",
            "<package><manifest><item id='a' href='a.xhtml' media-type='application/xhtml+xml'/></manifest>\
             <spine><itemref idref='a'/></spine></package>",
        ),
        entry(
            "a.xhtml",
            "<?xml version='1.0'?><!DOCTYPE html PUBLIC '-//W3C//DTD XHTML 1.0 Strict//EN' 'http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd'>\
             <html xmlns='http://www.w3.org/1999/xhtml'><body><p>Zażółć&nbsp;gęślą &mdash; &eacute;lan &hellip; &unknownentity; koniec</p></body></html>",
        ),
    ];
    let text = must_read(&zip(&entries), DocumentFormat::Epub);
    assert_eq!(text.status, DocumentStatus::Ok);
    assert_eq!(text.pages, s(&["Zażółć gęślą — élan … koniec"]));
}

#[test]
fn epub_without_package_reads_files_by_name() {
    let entries = [
        raw_entry("mimetype", b"application/epub+zip".to_vec()),
        entry("b.xhtml", "<html><body><p>Drugi plik</p></body></html>"),
        entry("a.html", "<html><body><p>Pierwszy plik</p></body></html>"),
    ];
    let text = must_read(&zip(&entries), DocumentFormat::Epub);
    assert_eq!(text.status, DocumentStatus::Ok);
    assert_eq!(text.pages, s(&["Pierwszy plik", "Drugi plik"]));
}

#[test]
fn epub_long_file_is_cut() {
    let mut body = String::new();
    for i in 0..60 {
        body.push_str(&format!(
            "<p>Akapit {i} o zażółconej gęślej jaźni, długi akapit wypełniający stronę tekstem.</p>"
        ));
    }
    let entries = [
        raw_entry("mimetype", b"application/epub+zip".to_vec()),
        entry(
            "META-INF/container.xml",
            "<container><rootfiles><rootfile full-path='o.opf'/></rootfiles></container>",
        ),
        entry(
            "o.opf",
            "<package><manifest><item id='a' href='a.xhtml' media-type='application/xhtml+xml'/></manifest>\
             <spine><itemref idref='a'/></spine></package>",
        ),
        entry("a.xhtml", &format!("<html><body>{body}</body></html>")),
    ];
    let limits = DocumentLimits {
        epub_unit_chars: 1000,
        ..DocumentLimits::default()
    };
    let text = must_read_with(&zip(&entries), DocumentFormat::Epub, &limits);
    assert!(text.pages.len() >= 4);
    assert!(text.pages.join("\n").contains("Akapit 59 o zażółconej"));
}

#[test]
fn epub_missing_file_is_skipped() {
    let text = must_read(
        &epub(
            &[],
            "<itemref idref='ch1'/><itemref idref='ghost'/><itemref idref='ch2'/>",
        ),
        DocumentFormat::Epub,
    );
    assert_eq!(text.pages.len(), 2);
}

// ---- Hostile and damaged files ------------------------------------------------------------------

#[test]
fn not_a_zip() {
    let mut empty_archive = b"PK\x05\x06".to_vec();
    empty_archive.extend(std::iter::repeat_n(0u8, 18));
    let mut ole2 = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1".to_vec();
    ole2.extend(std::iter::repeat_n(0u8, 600));
    let mut x: u64 = 7;
    let random: Vec<u8> = (0u32..4000)
        .map(|i| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x as u8) ^ ((i * 31) as u8)
        })
        .collect();
    let cases: [(&str, Vec<u8>); 7] = [
        ("empty", Vec::new()),
        (
            "text",
            "To nie jest archiwum ZIP, tylko tekst z ąęś."
                .as_bytes()
                .to_vec(),
        ),
        ("PK only", b"PK\x03\x04".to_vec()),
        ("an empty archive", empty_archive),
        ("OLE2", ole2),
        ("zeros", vec![0u8; 5000]),
        ("random", random),
    ];
    for (label, bytes) in cases {
        for format in [
            DocumentFormat::Docx,
            DocumentFormat::Pptx,
            DocumentFormat::Odt,
            DocumentFormat::Epub,
        ] {
            let text = must_read(&bytes, format);
            assert_eq!(
                text.status,
                DocumentStatus::Unreadable,
                "{label} {format:?}"
            );
            assert!(text.pages.is_empty(), "{label} {format:?}");
        }
    }
}

#[test]
fn truncated_archive() {
    let file = docx(&para("Zażółć gęślą jaźń"), &[]);
    for keep in [file.len() / 2, file.len() - 30, 10] {
        assert_eq!(
            must_read(&file[..keep], DocumentFormat::Docx).status,
            DocumentStatus::Unreadable
        );
    }
}

#[test]
fn truncated_xml_keeps_what_was_read() {
    let body = format!(
        "{}<w:r><w:t>Luźny tekst</w:t></w:r>{}<w:p><w:r><w:t>Trzeci akapit</w:t></w:r><w:r><w:t>urw",
        para("Pierwszy akapit"),
        para("Drugi akapit")
    );
    let text = must_read(&docx(&body, &[]), DocumentFormat::Docx);
    assert_eq!(text.status, DocumentStatus::Ok);
    assert!(!text.pages.is_empty());
    assert_eq!(
        text.pages[0],
        "Pierwszy akapit\nLuźny tekst\nDrugi akapit\nTrzeci akapiturw"
    );

    // An e-book's text after its body (kept, at the end), and a container naming no package.
    let book = must_read(
        &epub(
            &[entry(
                "OEBPS/text/ch2.xhtml",
                "<html xmlns='http://www.w3.org/1999/xhtml'><body><h1>Rozdział</h1></body>Ogon</html>",
            )],
            "",
        ),
        DocumentFormat::Epub,
    );
    assert_eq!(book.pages.len(), 2);
    assert_eq!(book.pages[1], "Rozdział\nOgon");

    let by_name = must_read(
        &epub(
            &[entry(
                "META-INF/container.xml",
                "<container><rootfiles/></container>",
            )],
            "",
        ),
        DocumentFormat::Epub,
    );
    assert_eq!(by_name.status, DocumentStatus::Ok);
    assert_eq!(by_name.pages.len(), 2);
}

#[test]
fn not_xml() {
    let text = must_read(
        &zip(&[entry("word/document.xml", "to nie jest XML ąęś")]),
        DocumentFormat::Docx,
    );
    assert!(text.pages.is_empty());
}

#[test]
fn zip_bomb_part() {
    // A part that unpacks to 64 MB of 'a' (some 64 KB packed): over the part limit — never unpacked.
    let mut xml = docx_body("");
    let pos = xml.find("<w:body>").unwrap() + "<w:body>".len();
    let payload = format!("<w:p><w:r><w:t>{}</w:t></w:r></w:p>", "a".repeat(64 << 20));
    xml.insert_str(pos, &payload);
    let file = zip(&[entry("word/document.xml", &xml)]);
    assert!(file.len() < 1 << 20, "the fixture is not a bomb");
    let start = Instant::now();
    let text = must_read(&file, DocumentFormat::Docx);
    assert_eq!(text.status, DocumentStatus::Unreadable);
    assert!(text.pages.is_empty());
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}

#[test]
fn forged_size() {
    // The header says 2 GB for a few bytes: refused before memory is set aside for it.
    let mut file = docx(&para("Zażółć gęślą jaźń"), &[]);
    patch_central(&mut file, b"word/document.xml", |h| {
        put_u32(&mut h[24..], 0x7FFF_FFFF);
    });
    assert_eq!(
        must_read(&file, DocumentFormat::Docx).status,
        DocumentStatus::Unreadable
    );
    // A size under the limit but more than any deflate stream gives (a small part claiming 20 MB).
    let mut small = docx(&para("Zażółć"), &[]);
    patch_central(&mut small, b"word/document.xml", |h| {
        put_u32(&mut h[24..], 20 << 20);
    });
    assert_eq!(
        must_read(&small, DocumentFormat::Docx).status,
        DocumentStatus::Unreadable
    );
}

#[test]
fn forged_smaller_size() {
    // A size smaller than the real one: the part is damaged, not cut quietly into something else.
    let body = format!(
        "{}{}",
        para("Zażółć gęślą jaźń, wąż i jeż"),
        para(&"x".repeat(500))
    );
    let mut file = docx(&body, &[]);
    patch_central(&mut file, b"word/document.xml", |h| {
        put_u32(&mut h[24..], 40);
    });
    let text = must_read(&file, DocumentFormat::Docx);
    assert!(text.pages.is_empty() || !text.pages.join("").contains("xxxxxxxxxx"));
}

#[test]
fn too_many_entries() {
    let mut entries = vec![entry("word/document.xml", &docx_body(&para("Tekst")))];
    for i in 0..100 {
        entries.push(raw_entry(&format!("junk/{i}.bin"), b"x".to_vec()));
    }
    let file = zip(&entries);
    let limits = DocumentLimits {
        max_entries: 50,
        ..DocumentLimits::default()
    };
    assert_eq!(
        must_read_with(&file, DocumentFormat::Docx, &limits).status,
        DocumentStatus::Unreadable
    );
    assert_eq!(
        must_read(&file, DocumentFormat::Docx).status,
        DocumentStatus::Ok
    );

    // The directory's own size in the end record: far more than the file holds.
    let end = rfind_bytes(&file, b"PK\x05\x06").expect("EOCD");
    let mut forged = file.clone();
    put_u32(&mut forged[end + 12..], 0x7FFF_FFFF);
    assert_eq!(
        must_read(&forged, DocumentFormat::Docx).status,
        DocumentStatus::Unreadable
    );

    // ZIP64 markers: not one of these formats' files.
    let mut zip64 = file;
    zip64[end + 10] = 0xff;
    zip64[end + 11] = 0xff;
    assert_eq!(
        must_read(&zip64, DocumentFormat::Docx).status,
        DocumentStatus::Unreadable
    );
}

#[test]
fn file_too_large() {
    let file = docx(&para("Tekst"), &[]);
    let mut limits = DocumentLimits {
        max_file_bytes: file.len() as u64 - 1,
        ..DocumentLimits::default()
    };
    assert_eq!(
        must_read_with(&file, DocumentFormat::Docx, &limits).status,
        DocumentStatus::TooLarge
    );
    limits.max_file_bytes = file.len() as u64;
    assert_eq!(
        must_read_with(&file, DocumentFormat::Docx, &limits).status,
        DocumentStatus::Ok
    );
}

#[test]
fn total_unpacked_limit() {
    // Slides of 1 MB each (before their unpacking they are tiny): the sum stops at 3.5 MB.
    let mut entries = Vec::new();
    let mut list = String::new();
    let mut rels = String::new();
    let filler = "z".repeat(1 << 20);
    for i in 1..=6 {
        let name = format!("ppt/slides/slide{i}.xml");
        let text = format!("Slajd {i} {filler}");
        entries.push(entry(&name, &slide(&[&text])));
        list.push_str(&format!("<p:sldId id='{i}' r:id='r{i}'/>"));
        rels.push_str(&format!(
            "<Relationship Id='r{i}' Target='slides/slide{i}.xml'/>"
        ));
    }
    entries.push(entry(
        "ppt/presentation.xml",
        &format!("<p:presentation {A}><p:sldIdLst>{list}</p:sldIdLst></p:presentation>"),
    ));
    entries.push(entry(
        "ppt/_rels/presentation.xml.rels",
        &format!("<Relationships {RELS}>{rels}</Relationships>"),
    ));
    let limits = DocumentLimits {
        max_total_bytes: 3_500_000,
        ..DocumentLimits::default()
    };
    let text = must_read_with(&zip(&entries), DocumentFormat::Pptx, &limits);
    assert_eq!(text.status, DocumentStatus::Ok);
    assert!(text.truncated);
    assert_eq!(text.pages.len(), 6);
    assert!(text.pages[0].starts_with("Slajd 1 "));
    assert!(text.pages[5].is_empty());
}

#[test]
fn text_limit() {
    let mut body = String::new();
    for i in 0..200 {
        body.push_str(&para(&format!("Zażółć gęślą jaźń numer {i} — wąż i jeż.")));
    }
    let limits = DocumentLimits {
        max_text_chars: 1500,
        ..DocumentLimits::default()
    };
    let text = must_read_with(&docx(&body, &[]), DocumentFormat::Docx, &limits);
    assert_eq!(text.status, DocumentStatus::Ok);
    assert!(text.truncated);
    let total: usize = text.pages.iter().map(|p| utf16_len(p)).sum();
    assert!(total <= 1500 + 1, "total UTF-16 units: {total}");
    assert!(total > 1000, "total UTF-16 units: {total}");
    let joined = text.pages.join("");
    assert!(joined.contains("numer 0 "));
    assert!(!joined.contains("numer 199"));
}

#[test]
fn encrypted_entry() {
    let mut file = docx(&para("Tajne"), &[]);
    patch_central(&mut file, b"word/document.xml", |h| h[8] |= 1);
    let text = must_read(&file, DocumentFormat::Docx);
    assert_eq!(text.status, DocumentStatus::Locked);
    assert!(text.pages.is_empty());
}

#[test]
fn unsupported_compression() {
    // Method 12 (bzip2): not deflate — the entry is skipped.
    let mut file = docx(&para("Tekst"), &[]);
    patch_central(&mut file, b"word/document.xml", |h| {
        h[10] = 12;
        h[11] = 0;
    });
    let text = must_read(&file, DocumentFormat::Docx);
    assert_eq!(text.status, DocumentStatus::Unreadable);
    assert!(text.pages.is_empty());
}

#[test]
fn entities_never_expand() {
    let mut bomb = String::from("<!DOCTYPE w:document [");
    bomb.push_str("<!ENTITY a0 'lol lol lol lol lol lol lol lol lol lol'>");
    for i in 1..=9 {
        let prev = i - 1;
        bomb.push_str(&format!(
            "<!ENTITY a{i} '&a{prev};&a{prev};&a{prev};&a{prev};&a{prev};&a{prev};&a{prev};&a{prev};&a{prev};&a{prev};'>"
        ));
    }
    bomb.push_str("]>");
    let cases = [
        ("billion laughs", bomb.as_str(), "&a9;"),
        (
            "a file",
            "<!DOCTYPE w:document [<!ENTITY x SYSTEM 'file:///etc/passwd'>]>",
            "&x;",
        ),
        (
            "a file, public",
            "<!DOCTYPE w:document [<!ENTITY x PUBLIC 'a' 'file:///etc/hostname'>]>",
            "&x;",
        ),
        (
            "a web address",
            "<!DOCTYPE w:document [<!ENTITY x SYSTEM 'http://127.0.0.1:1/x'>]>",
            "&x;",
        ),
        (
            "a parameter entity",
            "<!DOCTYPE w:document [<!ENTITY % p SYSTEM 'file:///etc/passwd'> %p;]>",
            "x",
        ),
        (
            "small own entity",
            "<!DOCTYPE w:document [<!ENTITY x 'ukryte'>]>",
            "&x;",
        ),
    ];
    for (label, doctype, reference) in cases {
        let xml = format!(
            "<?xml version='1.0'?>{doctype}<w:document {W}><w:body>\
             <w:p><w:r><w:t>Przed</w:t></w:r></w:p>\
             <w:p><w:r><w:t>{reference}</w:t></w:r></w:p></w:body></w:document>"
        );
        let start = Instant::now();
        let text = must_read(
            &zip(&[entry("word/document.xml", &xml)]),
            DocumentFormat::Docx,
        );
        assert!(
            start.elapsed().as_secs() < 10,
            "{label}: {:?}",
            start.elapsed()
        );
        let all = text.pages.join("\n");
        assert!(utf16_len(&all) < 200, "{label}: {}", utf16_len(&all));
        assert!(!all.contains("root:"), "{label}");
        assert!(!all.contains("lol"), "{label}");
        assert!(!all.contains("ukryte"), "{label}");

        // The same in an EPUB's XHTML.
        let xhtml = format!(
            "<?xml version='1.0'?>{}<html><body><p>Przed</p><p>{reference}</p></body></html>",
            doctype.replace("w:document", "html")
        );
        let book = must_read(
            &zip(&[
                raw_entry("mimetype", b"application/epub+zip".to_vec()),
                entry("a.xhtml", &xhtml),
            ]),
            DocumentFormat::Epub,
        );
        let book_text = book.pages.join("\n");
        assert!(
            utf16_len(&book_text) < 200
                && !book_text.contains("root:")
                && !book_text.contains("lol"),
            "{label}"
        );
    }
}

#[test]
fn random_damage() {
    let files = [
        (
            DocumentFormat::Docx,
            docx(
                &format!("{}{}", para("Zażółć gęślą jaźń"), para("Wąż i jeż w łące")),
                &[],
            ),
        ),
        (DocumentFormat::Pptx, zip(&slide_entries())),
        (
            DocumentFormat::Odt,
            odt("<text:p>Zażółć gęślą jaźń</text:p>", &[]),
        ),
        (DocumentFormat::Epub, epub(&[], "")),
    ];
    let mut x: u64 = 20_261_123;
    let mut next = |n: usize| -> usize {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x % n as u64) as usize
    };
    for (format, original) in &files {
        for round in 0usize..150 {
            let mut bytes = original.clone();
            let flips = 1 + next(6);
            for _ in 0..flips {
                let at = next(bytes.len());
                bytes[at] = next(256) as u8;
            }
            if round.is_multiple_of(5) {
                let len = next(bytes.len());
                bytes.truncate(len);
            }
            let text = must_read(&bytes, *format);
            let total: usize = text.pages.iter().map(|p| utf16_len(p)).sum();
            assert!(total < 10_000, "{format:?} round {round}: {total}");
        }
    }
}

#[test]
fn damaged_xml_inside_a_valid_archive() {
    let good = docx_body(&format!(
        "{}{}",
        para("Zażółć gęślą jaźń"),
        para("Wąż i jeż w łące")
    ));
    let mut x: u64 = 7;
    let mut next = |n: usize| -> usize {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x % n as u64) as usize
    };
    for round in 0usize..200 {
        let mut xml = good.as_bytes().to_vec();
        let flips = 1 + next(5);
        for _ in 0..flips {
            let at = next(xml.len());
            xml[at] = next(256) as u8;
        }
        if round.is_multiple_of(4) {
            let len = next(xml.len());
            xml.truncate(len);
        }
        let text = must_read(
            &zip(&[raw_entry("word/document.xml", xml)]),
            DocumentFormat::Docx,
        );
        assert!(utf16_len(&text.pages.join("")) < 1000);
    }
}

#[test]
fn cancelled() {
    let mut body = String::new();
    for _ in 0..20_000 {
        body.push_str(&para("Zażółć gęślą jaźń"));
    }
    let file = docx(&body, &[]);
    let mut asked = 0usize;
    let text = read(
        &file,
        DocumentFormat::Docx,
        &DocumentLimits::default(),
        &mut || {
            asked += 1;
            asked > 2
        },
    );
    assert!(text.is_none());
    assert!(asked >= 3);
    // Already cancelled before it begins to read the parts.
    assert!(
        read(
            &docx(&para("x"), &[]),
            DocumentFormat::Docx,
            &DocumentLimits::default(),
            &mut || true
        )
        .is_none()
    );
    assert!(
        read(
            &file,
            DocumentFormat::Docx,
            &DocumentLimits::default(),
            &mut || false
        )
        .is_some()
    );
}

#[test]
fn unusable_devices() {
    struct FailingDevice {
        fail_seek: bool,
    }
    impl Read for FailingDevice {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "unreadable",
            ))
        }
    }
    impl Seek for FailingDevice {
        fn seek(&mut self, _pos: SeekFrom) -> io::Result<u64> {
            if self.fail_seek {
                Err(io::Error::new(io::ErrorKind::Unsupported, "unseekable"))
            } else {
                Ok(100)
            }
        }
    }
    let mut unseekable = FailingDevice { fail_seek: true };
    assert_eq!(
        extract_document_text(
            &mut unseekable,
            DocumentFormat::Docx,
            &DocumentLimits::default(),
            &mut || false
        )
        .unwrap()
        .status,
        DocumentStatus::Unreadable
    );
    let mut write_only = FailingDevice { fail_seek: false };
    assert_eq!(
        extract_document_text(
            &mut write_only,
            DocumentFormat::Docx,
            &DocumentLimits::default(),
            &mut || false
        )
        .unwrap()
        .status,
        DocumentStatus::Unreadable
    );
    assert!(
        read_document_picture(
            &mut write_only,
            "word/media/a.png",
            &DocumentLimits::default()
        )
        .is_none()
    );
}

// ---- Records and search -------------------------------------------------------------------------

#[test]
fn record() {
    let text = must_read(&zip(&slide_entries()), DocumentFormat::Pptx);
    let rec = document_record(DocumentFormat::Pptx, &text, 7);
    assert_eq!(rec.kind, Kind::Pptx);
    assert_eq!(rec.extractor, 7);
    assert_eq!(rec.page_count, 3);
    assert!(!rec.locked && !rec.unreadable);
    assert_eq!(rec.pages.len(), 3);
    assert_eq!(rec.pages[0].source, PageSource::TextLayer);
    assert_eq!(rec.pages[0].text, text.pages[0]);

    let bytes = encode_record(&rec);
    let back = decode_record(&bytes).expect("decoded record");
    assert_eq!(back, rec);
    assert_eq!(decode_record_page(&bytes, 2).unwrap().text, text.pages[1]);
    assert_eq!(decode_record_info(&bytes).unwrap().kind, Kind::Pptx);
}

#[test]
fn record_kinds_round_trip() {
    for kind in [
        Kind::Docx,
        Kind::Pptx,
        Kind::Odt,
        Kind::Epub,
        Kind::Doc,
        Kind::Ppt,
    ] {
        let r = Record {
            kind,
            page_count: 1,
            pages: vec![Page {
                source: PageSource::TextLayer,
                text: "Zażółć".to_owned(),
                ..Page::default()
            }],
            ..Record::default()
        };
        assert_eq!(decode_record(&encode_record(&r)).unwrap().kind, kind);
    }
    // Mutating the kind byte invalidates the record; kinds past the known ones are invalid.
    let r = Record {
        kind: Kind::Epub,
        ..Record::default()
    };
    let mut bytes = encode_record(&r);
    bytes[12] = 7;
    assert!(decode_record(&bytes).is_none());
    assert!(Kind::from_u8(13).is_none());
}

#[test]
fn record_of_bad_files() {
    let locked = DocumentText {
        status: DocumentStatus::Locked,
        ..DocumentText::default()
    };
    let l = document_record(DocumentFormat::Odt, &locked, 1);
    assert!(l.locked && !l.unreadable && l.pages.is_empty() && l.page_count == 0);

    let broken = DocumentText::default();
    let b = document_record(DocumentFormat::Docx, &broken, 1);
    assert!(!b.locked && b.unreadable && b.pages.is_empty());

    // A page is cut at the record's limit.
    let big = DocumentText {
        status: DocumentStatus::Ok,
        pages: vec!["a".repeat(MAX_PAGE_TEXT + 500)],
        ..DocumentText::default()
    };
    assert_eq!(
        utf16_len(&document_record(DocumentFormat::Epub, &big, 1).pages[0].text),
        MAX_PAGE_TEXT
    );
}

#[test]
fn search() {
    let mut idx = AttachmentSearch::new();
    let slides = must_read(&zip(&slide_entries()), DocumentFormat::Pptx);
    idx.set(AttachmentSearch::prepare(
        "wykłady/Algebra.pptx",
        &document_record(DocumentFormat::Pptx, &slides, 1),
    ));
    let doc = must_read(
        &docx(&para("Umowa o dzieło: żółw zielony"), &[]),
        DocumentFormat::Docx,
    );
    idx.set(AttachmentSearch::prepare(
        "umowy/Umowa.docx",
        &document_record(DocumentFormat::Docx, &doc, 1),
    ));
    let pdf = Record {
        kind: Kind::Pdf,
        page_count: 1,
        pages: vec![Page {
            source: PageSource::TextLayer,
            text: "Żółw w pliku PDF".to_owned(),
            ..Page::default()
        }],
        ..Record::default()
    };
    idx.set(AttachmentSearch::prepare("a.pdf", &pdf));

    let page_text = |path: &str, page: usize| -> Option<Page> {
        let text = match path {
            "wykłady/Algebra.pptx" => slides.pages.get(page.checked_sub(1)?),
            "umowy/Umowa.docx" => doc.pages.get(page.checked_sub(1)?),
            _ => return None,
        };
        Some(Page {
            source: PageSource::TextLayer,
            text: text.cloned().unwrap_or_default(),
            ..Page::default()
        })
    };

    // The slide's page, its excerpt and what the viewer would search for (diacritics optional).
    let slide_hits = idx.search("zazolc gesla", 10, SCOPE_DOCUMENTS, Some(&page_text));
    assert_eq!(slide_hits.len(), 1);
    assert_eq!(slide_hits[0].path, "wykłady/Algebra.pptx");
    assert_eq!(slide_hits[0].kind, Kind::Pptx);
    assert_eq!(slide_hits[0].page, 1);
    assert_eq!(slide_hits[0].page_count, 3);
    assert!(slide_hits[0].excerpt.contains("Zażółć gęślą"));

    // The kinds: documents are not PDFs.
    let paths = |kinds: Scopes| -> Vec<String> {
        idx.search("zolw", 10, kinds, Some(&page_text))
            .into_iter()
            .map(|h| h.path)
            .collect()
    };
    let doc_paths = paths(SCOPE_DOCUMENTS);
    assert!(doc_paths.iter().any(|p| p == "umowy/Umowa.docx"));
    assert!(!doc_paths.iter().any(|p| p == "a.pdf"));
    assert_eq!(paths(SCOPE_PDF), s(&["a.pdf"]));
    let all_paths = paths(ATTACHMENT_SCOPES);
    assert!(all_paths.iter().any(|p| p == "a.pdf"));
    assert!(all_paths.iter().any(|p| p == "umowy/Umowa.docx"));
    assert!(paths(SCOPE_PICTURES).is_empty());

    // The file's name.
    let by_name = idx.search("algebra", 10, SCOPE_DOCUMENTS, Some(&page_text));
    assert_eq!(by_name.len(), 1);
    assert!(by_name[0].name_only);
}

#[test]
fn name_only_for_an_unreadable_file() {
    let mut idx = AttachmentSearch::new();
    let broken = DocumentText::default();
    idx.set(AttachmentSearch::prepare(
        "Zepsuty plik.docx",
        &document_record(DocumentFormat::Docx, &broken, 1),
    ));
    let hits = idx.search("zepsuty", 10, ALL_KINDS, None);
    assert_eq!(hits.len(), 1);
    assert!(hits[0].name_only);
    assert_eq!(hits[0].kind, Kind::Docx);
}

// ---- Pictures in documents ----------------------------------------------------------------------

#[test]
fn docx_pictures() {
    let drawing = |id: &str, label: &str| {
        format!(
            "<w:p><w:r><w:drawing><wp:inline xmlns:wp='http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing'>\
             <a:graphic xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main'><a:graphicData>\
             <pic:pic xmlns:pic='http://schemas.openxmlformats.org/drawingml/2006/picture'><pic:blipFill>\
             <a:blip xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships' r:embed='{id}'/>\
             </pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>\
             <w:r><w:t>Rysunek {label}</w:t></w:r></w:p>"
        )
    };
    let vml = "<w:p><w:r><w:pict><v:shape xmlns:v='urn:schemas-microsoft-com:vml'>\
               <v:imagedata xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships' r:id='rOld'/>\
               <v:fill xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships' r:id='rFill'/>\
               </v:shape></w:pict></w:r></w:p>";
    let body = format!(
        "{}{}{}{}{}{}{}",
        para("Wstęp o żółwiach, który zajmuje całą pierwszą część."),
        drawing("rImg", "1"),
        drawing("rImg", "1 jeszcze raz"),
        vml,
        drawing("rLink", "2"),
        drawing("rEmf", "3"),
        drawing("rBrak", "4"),
    );
    let rels = format!(
        "<Relationships {RELS}>\
         <Relationship Id='rImg' Type='x/image' Target='media/image1.png'/>\
         <Relationship Id='rOld' Type='x/image' Target='media/stary.JPEG'/>\
         <Relationship Id='rFill' Type='x/image' Target='media/wypelnienie.png'/>\
         <Relationship Id='rLink' Type='x/image' Target='https://example.pl/a.png' TargetMode='External'/>\
         <Relationship Id='rEmf' Type='x/image' Target='media/image3.emf'/>\
         <Relationship Id='rHead' Type='x/header' Target='header1.xml'/></Relationships>"
    );
    let header = format!("<w:hdr {W}>{}</w:hdr>", drawing("rLogo", "logo"));
    let header_rels = format!(
        "<Relationships {RELS}><Relationship Id='rLogo' Type='x/image' Target='media/logo.png'/></Relationships>"
    );
    let limits = DocumentLimits {
        part_chars: 20,
        ..DocumentLimits::default()
    };
    let text = must_read_with(
        &docx(
            &body,
            &[
                entry("word/_rels/document.xml.rels", &rels),
                entry("word/header1.xml", &header),
                entry("word/_rels/header1.xml.rels", &header_rels),
                raw_entry("word/media/stary.JPEG", vec![b'j'; 10]),
                raw_entry("word/media/logo.png", vec![b'l'; 10]),
            ],
        ),
        DocumentFormat::Docx,
        &limits,
    );
    assert_eq!(text.status, DocumentStatus::Ok);
    assert!(text.pages[1].starts_with("Rysunek 1"));
    assert_eq!(text.pages.len(), 4);
    assert_eq!(text.pages[3], "Rysunek logo");
    assert_eq!(
        text.pictures,
        [
            DocumentPicture {
                page: 2,
                entry: "word/media/image1.png".to_owned(),
            },
            DocumentPicture {
                page: 3,
                entry: "word/media/stary.JPEG".to_owned(),
            },
        ]
    );
}

#[test]
fn docx_pictures_only() {
    let drawing = "<w:p><w:r><w:drawing><a:blip xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main' \
                   xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships' r:embed='rImg'/>\
                   </w:drawing></w:r></w:p>";
    let rels = format!(
        "<Relationships {RELS}><Relationship Id='rImg' Type='x/image' Target='media/image1.png'/></Relationships>"
    );
    let bytes = docx(drawing, &[entry("word/_rels/document.xml.rels", &rels)]);
    let text = must_read(&bytes, DocumentFormat::Docx);
    assert_eq!(text.pages, s(&[""]));
    assert_eq!(
        text.pictures,
        [DocumentPicture {
            page: 1,
            entry: "word/media/image1.png".to_owned(),
        }]
    );

    // Its record: the page waits for OCR; a page without pictures is the file's own text.
    let rec = document_record(DocumentFormat::Docx, &text, 3);
    assert_eq!(rec.page_count, 1);
    assert_eq!(rec.pages[0].source, PageSource::NeedsOcr);
    let text_only = must_read(&docx(&para("Tekst"), &[]), DocumentFormat::Docx);
    assert_eq!(
        document_record(DocumentFormat::Docx, &text_only, 3).pages[0].source,
        PageSource::TextLayer
    );

    // The picture itself: its bytes from the archive; another entry, a missing one, one over
    // the limit — none.
    let mut device = Cursor::new(bytes.as_slice());
    let defaults = DocumentLimits::default();
    assert_eq!(
        read_document_picture(&mut device, "word/media/image1.png", &defaults),
        Some(vec![0x7f; 2000])
    );
    assert_eq!(
        read_document_picture(&mut device, "word/document.xml", &defaults),
        None
    );
    assert_eq!(
        read_document_picture(&mut device, "word/media/brak.png", &defaults),
        None
    );
    let mut exact = DocumentLimits {
        max_file_bytes: bytes.len() as u64,
        ..DocumentLimits::default()
    };
    assert!(read_document_picture(&mut device, "word/media/image1.png", &exact).is_some());
    exact.max_file_bytes = bytes.len() as u64 - 1;
    assert_eq!(
        read_document_picture(&mut device, "word/media/image1.png", &exact),
        None
    );
    let small = DocumentLimits {
        max_part_bytes: 1000,
        ..DocumentLimits::default()
    };
    assert_eq!(
        read_document_picture(&mut device, "word/media/image1.png", &small),
        None
    );
    let mut not_zip = Cursor::new(b"nie zip".as_slice());
    assert_eq!(
        read_document_picture(&mut not_zip, "word/media/image1.png", &defaults),
        None
    );
}

#[test]
fn pptx_pictures() {
    let mut entries = slide_entries();
    let pic = "<p:pic><p:blipFill><a:blip r:embed='rP'/></p:blipFill></p:pic>";
    entries[3] = entry(
        "ppt/slides/slide2.xml",
        &format!("<p:sld {A}><p:cSld><p:spTree>{pic}</p:spTree></p:cSld></p:sld>"),
    );
    entries.push(entry(
        "ppt/slides/_rels/slide2.xml.rels",
        &format!(
            "<Relationships {RELS}><Relationship Id='rP' Type='x/image' Target='../media/image7.jpg'/></Relationships>"
        ),
    ));
    entries.push(entry(
        "ppt/slides/_rels/slide1.xml.rels",
        &format!(
            "<Relationships {RELS}><Relationship Id='rP' Type='x/image' Target='../media/image9.png'/></Relationships>"
        ),
    ));
    let text = must_read(&zip(&entries), DocumentFormat::Pptx);
    assert_eq!(text.pages.len(), 3);
    assert_eq!(
        text.pictures,
        [DocumentPicture {
            page: 1,
            entry: "ppt/media/image7.jpg".to_owned(),
        }]
    );
}

#[test]
fn odt_pictures() {
    let draw = " xmlns:draw='urn:oasis:names:tc:opendocument:xmlns:drawing:1.0' \
                xmlns:xlink='http://www.w3.org/1999/xlink'";
    let body = format!(
        "<text:p{draw}>Zdjęcie tablicy<draw:frame><draw:image xlink:href='Pictures/tablica.png'/></draw:frame></text:p>\
         <text:p{draw}><draw:frame><draw:image xlink:href='https://example.pl/x.png'/></draw:frame>Dalej</text:p>"
    );
    let text = must_read(&odt(&body, &[]), DocumentFormat::Odt);
    assert_eq!(text.pages, s(&["Zdjęcie tablicy\nDalej"]));
    assert_eq!(
        text.pictures,
        [DocumentPicture {
            page: 1,
            entry: "Pictures/tablica.png".to_owned(),
        }]
    );
}

#[test]
fn epub_pictures() {
    let more = [entry(
        "OEBPS/text/ch2.xhtml",
        "<html xmlns='http://www.w3.org/1999/xhtml'><body><h1>Rozdział drugi</h1>\
         <p>Wykres:<img src='../images/wykres%201.png' alt=''/></p><img src='okładka.gif'/></body></html>",
    )];
    let text = must_read(&epub(&more, ""), DocumentFormat::Epub);
    assert_eq!(text.pages.len(), 2);
    assert!(text.pages[1].starts_with("Rozdział drugi"));
    assert_eq!(
        text.pictures,
        [DocumentPicture {
            page: 2,
            entry: "OEBPS/images/wykres 1.png".to_owned(),
        }]
    );
}

#[test]
fn pictures_limit() {
    let mut body = String::new();
    let mut rels = String::new();
    for i in 0..30 {
        body.push_str(&format!(
            "<w:p><w:r><w:t>Strona {i}</w:t></w:r><w:r><w:drawing>\
             <a:blip xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main' \
             xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships' r:embed='r{i}'/>\
             </w:drawing></w:r></w:p>"
        ));
        rels.push_str(&format!(
            "<Relationship Id='r{i}' Type='x/image' Target='media/image{i}.png'/>"
        ));
    }
    let limits = DocumentLimits {
        max_pictures: 12,
        ..DocumentLimits::default()
    };
    let text = must_read_with(
        &docx(
            &body,
            &[entry(
                "word/_rels/document.xml.rels",
                &format!("<Relationships {RELS}>{rels}</Relationships>"),
            )],
        ),
        DocumentFormat::Docx,
        &limits,
    );
    assert_eq!(text.pictures.len(), 12);
    assert_eq!(
        text.pictures.last().unwrap().entry,
        "word/media/image11.png"
    );
}

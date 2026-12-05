//! `tst_documenttext`'s rows of the formats without an archive: names and kinds, RTF, and the
//! old binary Office files (DOC, PPT) in compound files — LibreOffice's fixtures, compound files
//! built here, damage of every kind.

use std::collections::HashMap;
use std::io::Cursor;
use std::time::Instant;

use brulion_attachments::*;

const STARY_DOC: &[u8] = include_bytes!("../../../../tests/data/office/stary.doc");
const ASCII_DOC: &[u8] = include_bytes!("../../../../tests/data/office/ascii.doc");
const SLAJDY_PPT: &[u8] = include_bytes!("../../../../tests/data/office/slajdy.ppt");

fn read(
    bytes: &[u8],
    format: DocumentFormat,
    limits: &DocumentLimits,
    cancelled: bool,
) -> Option<DocumentText> {
    extract_document_text(
        &mut Cursor::new(bytes.to_vec()),
        format,
        limits,
        &mut || cancelled,
    )
}

fn must_read(bytes: &[u8], format: DocumentFormat) -> DocumentText {
    read(bytes, format, &DocumentLimits::default(), false).unwrap_or_default()
}

fn must_read_with(bytes: &[u8], format: DocumentFormat, limits: &DocumentLimits) -> DocumentText {
    read(bytes, format, limits, false).unwrap_or_default()
}

fn put_le(b: &mut [u8], at: usize, value: u32, size: usize) {
    for i in 0..size {
        b[at + i] = (value >> (8 * i)) as u8;
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// A compound file of 512-byte sectors with `streams` in its root storage, all in regular sectors;
/// `first` gets each stream's first sector.
fn compound_file(streams: &[(String, Vec<u8>)], first: &mut Vec<u32>) -> Vec<u8> {
    const END: u32 = 0xFFFF_FFFE;
    let mut data: Vec<Vec<u8>> = Vec::new();
    let (mut starts, mut lengths) = (Vec::new(), Vec::new());
    for (_, bytes) in streams {
        starts.push(data.len() as u32);
        for chunk in bytes.chunks(512) {
            let mut s = chunk.to_vec();
            s.resize(512, 0);
            data.push(s);
        }
        lengths.push(bytes.len().div_ceil(512) as u32);
    }
    let dir_sectors = (streams.len() as u32 + 1).div_ceil(4);
    let (mut fat, mut difat) = (1u32, 0u32);
    loop {
        let total = fat + difat + dir_sectors + data.len() as u32;
        let needed_fat = total.div_ceil(128);
        let needed_difat = if needed_fat > 109 {
            (needed_fat - 109).div_ceil(127)
        } else {
            0
        };
        if needed_fat == fat && needed_difat == difat {
            break;
        }
        fat = needed_fat;
        difat = needed_difat;
    }
    let dir_start = fat + difat;
    let data_start = dir_start + dir_sectors;
    let mut table = vec![0xFFFF_FFFFu32; (fat * 128) as usize];
    for i in 0..fat {
        table[i as usize] = 0xFFFF_FFFD;
    }
    for i in 0..difat {
        table[(fat + i) as usize] = 0xFFFF_FFFC;
    }
    for i in 0..dir_sectors {
        table[(dir_start + i) as usize] = if i + 1 < dir_sectors {
            dir_start + i + 1
        } else {
            END
        };
    }
    for k in 0..starts.len() {
        for i in 0..lengths[k] {
            table[(data_start + starts[k] + i) as usize] = if i + 1 < lengths[k] {
                data_start + starts[k] + i + 1
            } else {
                END
            };
        }
        first.push(if lengths[k] > 0 {
            data_start + starts[k]
        } else {
            END
        });
    }
    let mut header = vec![0u8; 512];
    header[..8].copy_from_slice(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
    put_le(&mut header, 24, 0x3E, 2);
    put_le(&mut header, 26, 3, 2);
    put_le(&mut header, 28, 0xFFFE, 2);
    put_le(&mut header, 30, 9, 2);
    put_le(&mut header, 32, 6, 2);
    put_le(&mut header, 44, fat, 4);
    put_le(&mut header, 48, dir_start, 4);
    put_le(&mut header, 56, 0, 4);
    put_le(&mut header, 60, END, 4);
    put_le(&mut header, 68, if difat > 0 { fat } else { END }, 4);
    put_le(&mut header, 72, difat, 4);
    for i in 0..109u32 {
        put_le(
            &mut header,
            76 + i as usize * 4,
            if i < fat { i } else { 0xFFFF_FFFF },
            4,
        );
    }
    let mut out = header;
    for i in 0..fat {
        let mut sector = vec![0u8; 512];
        for k in 0..128 {
            put_le(&mut sector, k * 4, table[(i * 128) as usize + k], 4);
        }
        out.extend(sector);
    }
    for d in 0..difat {
        let mut sector = vec![0xFFu8; 512];
        for k in 0..127u32 {
            let index = 109 + d * 127 + k;
            put_le(
                &mut sector,
                k as usize * 4,
                if index < fat { index } else { 0xFFFF_FFFF },
                4,
            );
        }
        put_le(
            &mut sector,
            127 * 4,
            if d + 1 < difat { fat + d + 1 } else { END },
            4,
        );
        out.extend(sector);
    }
    let mut dir = vec![0u8; dir_sectors as usize * 512];
    let mut entry = |index: usize, name: &str, kind: u8, start: u32, size: u32| {
        let at = index * 128;
        let units: Vec<u16> = name.encode_utf16().collect();
        for (i, u) in units.iter().enumerate() {
            put_le(&mut dir, at + i * 2, u32::from(*u), 2);
        }
        put_le(&mut dir, at + 64, (units.len() as u32 + 1) * 2, 2);
        dir[at + 66] = kind;
        put_le(&mut dir, at + 68, 0xFFFF_FFFF, 4);
        put_le(&mut dir, at + 72, 0xFFFF_FFFF, 4);
        put_le(&mut dir, at + 76, 0xFFFF_FFFF, 4);
        put_le(&mut dir, at + 116, start, 4);
        put_le(&mut dir, at + 120, size, 4);
        put_le(&mut dir, at + 124, 0xDEAD_BEEF, 4);
    };
    entry(0, "Root Entry", 5, END, 0);
    for (k, (name, bytes)) in streams.iter().enumerate() {
        let start = if lengths[k] > 0 {
            data_start + starts[k]
        } else {
            END
        };
        entry(k + 1, name, 2, start, bytes.len() as u32);
    }
    out.extend(dir);
    for s in data {
        out.extend(s);
    }
    out
}

fn compound(streams: &[(String, Vec<u8>)]) -> Vec<u8> {
    compound_file(streams, &mut Vec::new())
}

fn set_fat(file: &mut [u8], sector: u32, next: u32) {
    put_le(file, 512 + sector as usize * 4, next, 4);
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// A Word 97 file's two streams (see the C++ test's `wordStreams`).
fn word_streams(
    text: &str,
    main: i32,
    footnotes: i32,
    split: usize,
    table: &str,
    flags: u16,
    footnotes_at: usize,
) -> Vec<(String, Vec<u8>)> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut word = vec![0u8; 1024];
    put_le(&mut word, 0, 0xA5EC, 2);
    put_le(&mut word, 2, 0xC1, 2);
    put_le(
        &mut word,
        10,
        u32::from(flags) | if table == "1Table" { 0x0200 } else { 0 },
        2,
    );
    put_le(&mut word, 32, 14, 2);
    let rg_lw = 34 + 28 + 2;
    put_le(&mut word, rg_lw - 2, 22, 2);
    put_le(&mut word, rg_lw + 12, main as u32, 4);
    put_le(&mut word, rg_lw + footnotes_at, footnotes as u32, 4);
    let rg_fc_lcb = rg_lw + 88 + 2;
    put_le(&mut word, rg_fc_lcb - 2, 93, 2);
    let utf16_at = word.len() as u32;
    word.extend(units[split..].iter().flat_map(|u| u.to_le_bytes()));
    let eight_bit_at = word.len() as u32;
    word.extend(units[..split].iter().map(|&u| u as u8));
    let le = |v: u32| v.to_le_bytes().to_vec();
    let mut clx = vec![1u8, 3, 0, 0xAA, 0xBB, 0xCC];
    let mut plc = Vec::new();
    plc.extend(le(0));
    plc.extend(le(split as u32));
    plc.extend(le(units.len() as u32));
    for (fc, compressed) in [(eight_bit_at, true), (utf16_at, false)] {
        plc.extend([0, 0]);
        plc.extend(le(if compressed {
            (fc * 2) | 0x4000_0000
        } else {
            fc
        }));
        plc.extend([0, 0]);
    }
    clx.push(2);
    clx.extend(le(plc.len() as u32));
    clx.extend(plc);
    let mut table_stream = vec![0u8; 64];
    put_le(&mut word, rg_fc_lcb + 33 * 8, table_stream.len() as u32, 4);
    put_le(&mut word, rg_fc_lcb + 33 * 8 + 4, clx.len() as u32, 4);
    table_stream.extend(clx);
    vec![("WordDocument".into(), word), (table.into(), table_stream)]
}

fn ppt_record(kind: u16, body: &[u8], container: bool, instance: u16) -> Vec<u8> {
    let mut h = vec![0u8; 8];
    put_le(
        &mut h,
        0,
        (u32::from(instance) << 4) | if container { 0xF } else { 0 },
        2,
    );
    put_le(&mut h, 2, u32::from(kind), 2);
    put_le(&mut h, 4, body.len() as u32, 4);
    h.extend_from_slice(body);
    h
}

fn le32s(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

#[test]
fn formats() {
    let rows: &[(&str, Option<DocumentFormat>)] = &[
        ("zał/Umowa.docx", Some(DocumentFormat::Docx)),
        ("UMOWA.DOCX", Some(DocumentFormat::Docx)),
        ("Wykład 3.pptx", Some(DocumentFormat::Pptx)),
        ("a/b.odt", Some(DocumentFormat::Odt)),
        ("książka.epub", Some(DocumentFormat::Epub)),
        (".docx", None),
        ("stare.doc", Some(DocumentFormat::Doc)),
        ("Wykład.PPT", Some(DocumentFormat::Ppt)),
        ("szablon.dot", None),
        ("makro.docm", None),
        ("arkusz.xlsx", Some(DocumentFormat::Xlsx)),
        ("Budżet.ODS", Some(DocumentFormat::Ods)),
        ("slajdy/Wykład.odp", Some(DocumentFormat::Odp)),
        ("makro.xlsm", None),
        ("Notatka.md", None),
        ("docx/Notatka.md", None),
        ("", None),
    ];
    for (path, format) in rows {
        let f = document_format_of(path);
        assert_eq!(f, *format, "{path}");
        if let Some(f) = f {
            assert_eq!(document_format_of_kind(kind_of(f)), Some(f));
            assert!(is_document_kind(kind_of(f)));
        }
    }
    assert!(!is_document_kind(Kind::Pdf));
    assert!(!is_document_kind(Kind::Picture));
}

#[test]
fn doc_text() {
    let text = must_read(STARY_DOC, DocumentFormat::Doc);
    assert_eq!(text.status, DocumentStatus::Ok);
    assert_eq!(
        text.pages,
        [
            "Sprawozdanie roczne\nZażółć gęślą jaźń — żółw przechodzi przez łąkę.\nDruga linia akapitu.\nPrzypis tutaj i dalej.\nKomórka jeden\tKomórka dwa\nStrona: 1 koniec.\nTreść przypisu o wężu\nNagłówek urzędu"
        ]
    );
    assert_eq!(
        must_read(ASCII_DOC, DocumentFormat::Doc).pages,
        ["Plain report about turtles.\nSecond paragraph, cafe and naive."]
    );
    assert_eq!(kind_name(Kind::Doc), "document");
    let mut limits = DocumentLimits {
        part_chars: 40,
        ..DocumentLimits::default()
    };
    assert_eq!(
        must_read_with(STARY_DOC, DocumentFormat::Doc, &limits)
            .pages
            .len(),
        3
    );
    limits.max_text_chars = 30;
    let cut = must_read_with(STARY_DOC, DocumentFormat::Doc, &limits);
    assert!(cut.truncated);
    assert_eq!(cut.pages.join("\n"), "Sprawozdanie roczne\nZażółć gęś");
}

#[test]
fn ppt_text() {
    let text = must_read(SLAJDY_PPT, DocumentFormat::Ppt);
    assert_eq!(text.status, DocumentStatus::Ok);
    assert_eq!(
        text.pages,
        [
            "Wstęp do algebry\nZażółć gęślą jaźń\n\nNotatka prelegenta o łące",
            "Macierze i wyznaczniki",
            "Plain ASCII slide three"
        ]
    );
    assert_eq!(kind_name(Kind::Ppt), "presentation");
    let limits = DocumentLimits {
        max_text_chars: 20,
        ..DocumentLimits::default()
    };
    let cut = must_read_with(SLAJDY_PPT, DocumentFormat::Ppt, &limits);
    assert!(cut.truncated);
    assert_eq!(cut.pages[0], "Wstęp do algebry\nZaż");
}

#[test]
fn binary_office_damaged() {
    let fib = find(STARY_DOC, b"\xEC\xA5").unwrap();
    let mut locked = STARY_DOC.to_vec();
    locked[fib + 11] |= 0x01;
    assert_eq!(
        must_read(&locked, DocumentFormat::Doc).status,
        DocumentStatus::Locked
    );
    let mut slides = SLAJDY_PPT.to_vec();
    let token = find(&slides, b"\x5F\xC0\x91\xE3").unwrap();
    slides[token..token + 4].copy_from_slice(b"\xDF\xC4\xD1\xF3");
    assert_eq!(
        must_read(&slides, DocumentFormat::Ppt).status,
        DocumentStatus::Locked
    );
    assert_eq!(
        must_read(b"to nie jest dokument Worda", DocumentFormat::Doc).status,
        DocumentStatus::Unreadable
    );
    assert_eq!(
        must_read(STARY_DOC, DocumentFormat::Ppt).status,
        DocumentStatus::Unreadable
    );
    assert_eq!(
        must_read(SLAJDY_PPT, DocumentFormat::Doc).status,
        DocumentStatus::Unreadable
    );
    // (A ZIP — a DOCX — is no compound file.)
    assert_eq!(
        must_read(
            b"PK\x03\x04\x14\x00\x00\x00word/document.xml",
            DocumentFormat::Doc
        )
        .status,
        DocumentStatus::Unreadable
    );
    let start = Instant::now();
    let mut x: u64 = 20_261_129;
    let mut next = |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x % n as u64) as usize
    };
    for (bytes, format) in [
        (STARY_DOC, DocumentFormat::Doc),
        (SLAJDY_PPT, DocumentFormat::Ppt),
    ] {
        let mut size = 0;
        while size < bytes.len() {
            assert!(read(&bytes[..size], format, &DocumentLimits::default(), false).is_some());
            size += 509;
        }
        for _ in 0..300 {
            let mut damaged = bytes.to_vec();
            for _ in 0..8 {
                let i = next(damaged.len());
                damaged[i] = next(256) as u8;
            }
            assert!(read(&damaged, format, &DocumentLimits::default(), false).is_some());
        }
    }
    assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
}

#[test]
fn compound_files() {
    let text = "Plain cafe\rŻółw drugi\r";
    let n = text.encode_utf16().count() as i32;
    let mut first = Vec::new();
    let file = compound_file(&word_streams(text, n, 0, 11, "1Table", 0, 16), &mut first);
    let expected = ["Plain cafe\nŻółw drugi"];
    assert_eq!(must_read(&file, DocumentFormat::Doc).pages, expected);
    let mut big = word_streams(text, n, 0, 11, "1Table", 0, 16);
    big.insert(0, ("Wypełnienie".into(), vec![b'x'; 240 * 128 * 512]));
    assert_eq!(
        must_read(&compound(&big), DocumentFormat::Doc).pages,
        expected
    );
    let mut looped = file.clone();
    set_fat(&mut looped, first[0] + 1, first[0]);
    assert_eq!(
        must_read(&looped, DocumentFormat::Doc).status,
        DocumentStatus::Unreadable
    );
    let mut outside = file.clone();
    set_fat(&mut outside, first[0], 0x00FF_FFFF);
    assert_eq!(
        must_read(&outside, DocumentFormat::Doc).status,
        DocumentStatus::Unreadable
    );
    let mut shift = file.clone();
    put_le(&mut shift, 30, 10, 2);
    assert_eq!(
        must_read(&shift, DocumentFormat::Doc).status,
        DocumentStatus::Unreadable
    );
    let mut fat = file.clone();
    put_le(&mut fat, 44, 100_000, 4);
    assert_eq!(
        must_read(&fat, DocumentFormat::Doc).status,
        DocumentStatus::Unreadable
    );
    let mut limits = DocumentLimits {
        max_part_bytes: 600,
        ..DocumentLimits::default()
    };
    assert_eq!(
        must_read_with(&file, DocumentFormat::Doc, &limits).status,
        DocumentStatus::Unreadable
    );
    limits.max_part_bytes = word_streams(text, n, 0, 11, "1Table", 0, 16)[0].1.len() as u64;
    assert_eq!(
        must_read_with(&file, DocumentFormat::Doc, &limits).pages,
        expected
    );
}

#[test]
fn word_marks() {
    let main = "Plain cafe\rŻółw \x13 PAGE \x13 wewnątrz \x14x\x15 \x14 3\x15 dalej\x07komórka\x07\x07\x0bkoniec\x1epo\x1fłam\x01\r";
    let footnote = "Przypis\r";
    let text = format!("{main}{footnote}Ukryte poza historiami\r");
    let len = |s: &str| s.encode_utf16().count() as i32;
    let read = must_read(
        &compound(&word_streams(
            &text,
            len(main),
            len(footnote),
            11,
            "0Table",
            0,
            40,
        )),
        DocumentFormat::Doc,
    );
    assert_eq!(read.status, DocumentStatus::Ok);
    assert_eq!(
        read.pages,
        ["Plain cafe\nŻółw  3 dalej\tkomórka\nkoniec-połam\nPrzypis"]
    );
    let mut old = word_streams(&text, len(main), 0, 11, "1Table", 0, 16);
    put_le(&mut old[0].1, 2, 0x65, 2);
    assert_eq!(
        must_read(&compound(&old), DocumentFormat::Doc).status,
        DocumentStatus::Unreadable
    );
    assert_eq!(
        must_read(
            &compound(&word_streams(&text, len(main), 0, 11, "1Table", 0x8000, 16)),
            DocumentFormat::Doc
        )
        .status,
        DocumentStatus::Locked
    );
    let mut outside = word_streams(&text, len(main), 0, 11, "1Table", 0, 16);
    put_le(&mut outside[0].1, 64 + 88 + 2 + 33 * 8 + 4, 100_000, 4);
    assert_eq!(
        must_read(&compound(&outside), DocumentFormat::Doc).status,
        DocumentStatus::Unreadable
    );
    let mut no_pieces = word_streams(&text, len(main), 0, 11, "1Table", 0, 16);
    no_pieces[1].1[64 + 6] = 3;
    let none = must_read(&compound(&no_pieces), DocumentFormat::Doc);
    assert_eq!(none.status, DocumentStatus::Ok);
    assert!(none.pages.is_empty());
    let mut wrong_table = word_streams(&text, len(main), 0, 11, "0Table", 0, 16);
    wrong_table[1].0 = "1Table".into();
    assert_eq!(
        must_read(&compound(&wrong_table), DocumentFormat::Doc).status,
        DocumentStatus::Unreadable
    );
}

#[test]
fn power_point_records() {
    let slide = |text: Vec<u8>, notes_id: u32| {
        let mut atom = vec![0u8; 24];
        put_le(&mut atom, 16, notes_id, 4);
        let textbox = ppt_record(0xF00D, &text, true, 0);
        let drawing = ppt_record(0x040C, &ppt_record(0xF002, &textbox, true, 0), true, 0);
        ppt_record(
            0x03EE,
            &[ppt_record(0x03EF, &atom, false, 0), drawing].concat(),
            true,
            0,
        )
    };
    let mut s: Vec<u8> = Vec::new();
    let mut at: HashMap<u32, u32> = HashMap::new();
    fn add(s: &mut Vec<u8>, at: &mut HashMap<u32, u32>, persist: u32, record: Vec<u8>) {
        at.insert(persist, s.len() as u32);
        s.extend(record);
    }
    add(
        &mut s,
        &mut at,
        3,
        slide(ppt_record(0x0FA8, b"Plain slide A", false, 0), 600),
    );
    add(
        &mut s,
        &mut at,
        4,
        slide(ppt_record(0x0FA0, &utf16("STARY"), false, 0), 0),
    );
    add(
        &mut s,
        &mut at,
        5,
        ppt_record(
            0x03F0,
            &ppt_record(
                0xF00D,
                &ppt_record(0x0FA0, &utf16("Notatka o łące"), false, 0),
                true,
                0,
            ),
            true,
            0,
        ),
    );
    let slides = [
        ppt_record(0x03F3, &le32s(&[4, 0, 0, 256, 0]), false, 0),
        ppt_record(0x03F3, &le32s(&[3, 0, 0, 257, 0]), false, 0),
        ppt_record(0x03F3, &le32s(&[9, 0, 0, 258, 0]), false, 0),
    ]
    .concat();
    let notes = ppt_record(0x03F3, &le32s(&[5, 0, 0, 600, 0]), false, 0);
    add(
        &mut s,
        &mut at,
        1,
        ppt_record(
            0x03E8,
            &[
                ppt_record(0x0FF0, &slides, true, 0),
                ppt_record(0x0FF0, &notes, true, 2),
            ]
            .concat(),
            true,
            0,
        ),
    );
    let edit = |s: &mut Vec<u8>, entries: &[(u32, u32)], last: u32| {
        let mut dir = Vec::new();
        for &(persist, offset) in entries {
            dir.extend(le32s(&[persist | (1 << 20), offset]));
        }
        let dir_at = s.len() as u32;
        s.extend(ppt_record(0x1772, &dir, false, 0));
        let edit_at = s.len() as u32;
        s.extend(ppt_record(
            0x0FF5,
            &le32s(&[0, 0, last, dir_at, 1, 0, 0]),
            false,
            0,
        ));
        edit_at
    };
    let older = edit(
        &mut s,
        &[(1, at[&1]), (3, at[&3]), (4, at[&4]), (5, at[&5])],
        0,
    );
    add(
        &mut s,
        &mut at,
        4,
        slide(
            ppt_record(0x0FA0, &utf16("Slajd Bę\rDruga\x0bLinia"), false, 0),
            0,
        ),
    );
    let newer = edit(&mut s, &[(4, at[&4])], older);
    let file = |current: u32, stream: &[u8]| {
        let user = ppt_record(0x0FF6, &le32s(&[20, 0xE391_C05F, current, 0, 0]), false, 0);
        compound(&[
            ("Current User".into(), user),
            ("PowerPoint Document".into(), stream.to_vec()),
        ])
    };
    let read = must_read(&file(newer, &s), DocumentFormat::Ppt);
    assert_eq!(read.status, DocumentStatus::Ok);
    assert_eq!(
        read.pages,
        [
            "Slajd Bę\nDruga\nLinia",
            "Plain slide A\n\nNotatka o łące",
            ""
        ]
    );
    let nested = |depth: usize| {
        let mut record = ppt_record(0x0FA8, b"gleboko", false, 0);
        for _ in 1..depth {
            record = ppt_record(0xF003, &record, true, 0);
        }
        ppt_record(0x03EE, &record, true, 0)
    };
    for depth in [32, 33] {
        let mut deep = s.clone();
        let slide_at = deep.len() as u32;
        deep.extend(nested(depth));
        let dir_at = deep.len() as u32;
        deep.extend(ppt_record(
            0x1772,
            &le32s(&[4 | (1 << 20), slide_at]),
            false,
            0,
        ));
        let edit_at = deep.len() as u32;
        deep.extend(ppt_record(
            0x0FF5,
            &le32s(&[0, 0, newer, dir_at, 1, 0, 0]),
            false,
            0,
        ));
        let expected = if depth == 32 { "gleboko" } else { "" };
        assert_eq!(
            must_read(&file(edit_at, &deep), DocumentFormat::Ppt).pages[0],
            expected
        );
    }
    assert_eq!(
        must_read(&file(older, &s), DocumentFormat::Ppt).pages[0],
        "STARY"
    );
    let mut looped = s.clone();
    put_le(&mut looped, older as usize + 8 + 8, newer, 4);
    assert_eq!(
        must_read(&file(newer, &looped), DocumentFormat::Ppt)
            .pages
            .len(),
        3
    );
    assert_eq!(
        must_read(&file(at[&3], &s), DocumentFormat::Ppt).status,
        DocumentStatus::Unreadable
    );
    let mut no_document = s.clone();
    put_le(&mut no_document, at[&1] as usize + 2, 0x03E9, 2);
    assert_eq!(
        must_read(&file(newer, &no_document), DocumentFormat::Ppt).status,
        DocumentStatus::Unreadable
    );
}

#[test]
fn binary_office_cancelled() {
    assert!(
        read(
            STARY_DOC,
            DocumentFormat::Doc,
            &DocumentLimits::default(),
            true
        )
        .is_none()
    );
    assert!(
        read(
            SLAJDY_PPT,
            DocumentFormat::Ppt,
            &DocumentLimits::default(),
            true
        )
        .is_none()
    );
}

#[test]
fn rtf_text() {
    let deep = [b"{\\rtf1".as_slice(), &[b'{'; 5000], b" x"].concat();
    let rows: Vec<(&str, Vec<u8>, Vec<&str>)> = vec![
        (
            "paragraphs, groups, a font table left out",
            b"{\\rtf1\\ansi\\ansicpg1250\\deff0{\\fonttbl{\\f0\\fswiss Arial;}}{\\colortbl;\\red0\\green0\\blue0;}\\pard\\f0\\fs24 Pierwszy {\\b pogrubiony} akapit.\\par\nDrugi\\tab po tabulatorze\\line nowa linia\\par}".to_vec(),
            vec!["Pierwszy pogrubiony akapit.\nDrugi\tpo tabulatorze\nnowa linia"],
        ),
        (
            "windows-1250 bytes",
            b"{\\rtf1\\ansi\\ansicpg1250 Za\\'bf\\'f3\\'b3\\'e6 g\\'ea\\'9cl\\'b9 ja\\'9f\\'f1\\par}".to_vec(),
            vec!["Zażółć gęślą jaźń"],
        ),
        ("windows-1252 by default", b"{\\rtf1\\ansi Caf\\'e9 na\\'efve\\par}".to_vec(), vec!["Café naïve"]),
        (
            "unicode with its fallback skipped",
            b"{\\rtf1\\ansi\\uc1 \\u380?\\u243?\\u322?w \\uc2 \\u8212??x\\uc1 \\u-10179?\\u-8704?\\par}".to_vec(),
            vec!["żółw —x😀"],
        ),
        (
            "escapes, an optional hyphen, a non-breaking space",
            b"{\\rtf1 a\\{b\\}c\\\\d e\\-f g\\~h\\_i\\par}".to_vec(),
            vec!["a{b}c\\d ef g\u{a0}h\u{2011}i"],
        ),
        (
            "skipped destinations",
            b"{\\rtf1{\\info{\\title Tytu\\'b3}{\\author Jan}}{\\*\\generator Word;}{\\pict\\pngblip 89504e47}{\\field{\\*\\fldinst HYPERLINK \"x\"}{\\fldrslt link}} tekst\\par}".to_vec(),
            vec!["link tekst"],
        ),
        ("a stray closing brace", b"{\\rtf1 a}} b\\par}".to_vec(), vec!["a b"]),
        ("a backslash at the end", b"{\\rtf1 a\\".to_vec(), vec!["a"]),
        ("a number of too many digits", b"{\\rtf1 \\fs1234567890123x\\par}".to_vec(), vec!["23x"]),
        ("a byte at the very end", b"{\\rtf1 x\\'41".to_vec(), vec!["xA"]),
        ("no fallback after \\u", b"{\\rtf1\\uc0 \\u380 x\\par}".to_vec(), vec!["żx"]),
        ("a fallback written as a byte", b"{\\rtf1\\uc1 \\u380\\'bfa\\par}".to_vec(), vec!["ża"]),
        ("not RTF", "Zwykły tekst".as_bytes().to_vec(), vec![]),
        ("unclosed, nested too deep", deep, vec!["x"]),
    ];
    for (name, rtf, pages) in rows {
        let text = must_read(&rtf, DocumentFormat::Rtf);
        if pages.is_empty() {
            assert_eq!(text.status, DocumentStatus::Unreadable, "{name}");
            continue;
        }
        assert_eq!(text.status, DocumentStatus::Ok, "{name}");
        assert_eq!(text.pages, pages, "{name}");
    }
}

#[test]
fn rtf_limits() {
    let mut limits = DocumentLimits {
        max_text_chars: 10,
        ..DocumentLimits::default()
    };
    let rtf = b"{\\rtf1 abcdef\\par ghijkl\\par mnop\\par}";
    let text = must_read_with(rtf, DocumentFormat::Rtf, &limits);
    assert_eq!(text.status, DocumentStatus::Ok);
    assert!(text.truncated);
    assert_eq!(text.pages, ["abcdef\nghi"]);
    limits.max_text_chars = 100;
    let whole = must_read_with(rtf, DocumentFormat::Rtf, &limits);
    assert!(!whole.truncated);
    assert_eq!(whole.pages, ["abcdef\nghijkl\nmnop"]);
    assert!(
        read(
            b"{\\rtf1 abc\\par}",
            DocumentFormat::Rtf,
            &DocumentLimits::default(),
            true
        )
        .is_none()
    );
}

#[test]
fn rtf_format() {
    assert_eq!(document_format_of("Umowa.RTF"), Some(DocumentFormat::Rtf));
    assert_eq!(kind_name(kind_of(DocumentFormat::Rtf)), "document");
    assert!(is_document_kind(Kind::Rtf));
}

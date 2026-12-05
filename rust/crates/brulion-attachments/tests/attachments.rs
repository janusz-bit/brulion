//! `tst_attachments`: the device cache's record of a file (round trips, one page read alone,
//! malformed and hostile bytes), the manifest, the OCR text helpers, the attachments' full-text
//! search with excerpts and the viewer's search text, and the search field's `in:` filters.

use std::io::Cursor;

use brulion_attachments::*;
use brulion_qt::geom::Rect;
use sha2::{Digest, Sha256};

fn text_page(text: &str, source: PageSource) -> Page {
    Page {
        source,
        text: text.to_owned(),
        ..Page::default()
    }
}

fn tl(text: &str) -> Page {
    text_page(text, PageSource::TextLayer)
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| (*x).to_owned()).collect()
}

/// An OCR page of `words` on one line each, boxes in a column.
fn ocr_page(words: &[&str]) -> Page {
    let mut boxes: Vec<Word> = (0..words.len())
        .map(|i| Word {
            bounds: Rect::new(0.1, 0.05 + 0.1 * i as f64, 0.5, 0.05),
            ..Word::default()
        })
        .collect();
    let lines: Vec<i32> = (0..words.len() as i32).collect();
    let blocks = vec![0; words.len()];
    let text = join_ocr_words(&s(words), &lines, &blocks, &mut boxes);
    Page {
        source: PageSource::Ocr,
        ocr_languages: "pol+eng".into(),
        text,
        words: boxes,
    }
}

fn lecture() -> Record {
    Record {
        kind: Kind::Pdf,
        extractor: 3,
        page_count: 4,
        pages: vec![
            tl("Wykład 3 — Zażółć gęślą jaźń. Wstęp do algebry liniowej."),
            tl("Macierze i wyznaczniki. Żółw idzie powoli przez łąkę."),
            text_page("12", PageSource::NeedsOcr),
            ocr_page(&["Skan", "notatek:", "źdźbło", "trawy"]),
        ],
        ..Record::default()
    }
}

fn sha(data: &[u8]) -> Vec<u8> {
    Sha256::digest(data).to_vec()
}

fn hit_paths(hits: &[Hit]) -> Vec<String> {
    hits.iter().map(|h| h.path.clone()).collect()
}

fn search(s: &AttachmentSearch, q: &str, limit: usize) -> Vec<Hit> {
    s.search(q, limit, ALL_KINDS, None)
}

#[test]
fn record_round_trip() {
    let r = lecture();
    let bytes = encode_record(&r);
    let back = decode_record(&bytes).expect("record");
    assert_eq!(back.kind, Kind::Pdf);
    assert_eq!(back.extractor, 3);
    assert_eq!(back.page_count, 4);
    assert_eq!(back.pages.len(), 4);
    assert_eq!(back.pages[0].text, r.pages[0].text);
    assert_eq!(back.pages[2].source, PageSource::NeedsOcr);
    assert_eq!(back.pages[3].source, PageSource::Ocr);
    assert_eq!(back.pages[3].ocr_languages, "pol+eng");
    assert_eq!(back.pages[3].words.len(), 4);
    let b = back.pages[3].words[2].bounds;
    assert!(
        (b.left() - 0.1).abs() < 1e-4
            && (b.top() - 0.25).abs() < 1e-4
            && (b.width() - 0.5).abs() < 1e-4
    );
    assert_eq!(back.pages[3].words[2].start, r.pages[3].words[2].start);
    assert_eq!(encode_record(&back), bytes);
}

#[test]
fn record_flags() {
    let locked = Record {
        locked: true,
        ..Record::default()
    };
    let back = decode_record(&encode_record(&locked)).unwrap();
    assert!(back.locked && !back.unreadable && back.pages.is_empty() && back.page_count == 0);
    let picture = Record {
        kind: Kind::Picture,
        unreadable: true,
        page_count: 1,
        pages: vec![Page::default()],
        ..Record::default()
    };
    let p = decode_record(&encode_record(&picture)).unwrap();
    assert!(p.kind == Kind::Picture && p.unreadable && p.pages.len() == 1);
    assert_eq!(p.pages[0].source, PageSource::Unread);
}

#[test]
fn one_page() {
    let bytes = encode_record(&lecture());
    let second = decode_record_page(&bytes, 2).unwrap();
    assert!(second.text.contains("Żółw"));
    assert!(decode_record_page(&bytes, 0).is_none());
    assert!(decode_record_page(&bytes, 5).is_none());
    let mut device = Cursor::new(bytes.clone());
    let fourth = read_record_page(&mut device, 4).unwrap();
    assert_eq!(fourth.words.len(), 4);
    let info = read_record_info(&mut device).unwrap();
    assert_eq!(
        info.sources,
        [
            PageSource::TextLayer,
            PageSource::TextLayer,
            PageSource::NeedsOcr,
            PageSource::Ocr
        ]
    );
    assert_eq!(decode_record_info(&bytes).unwrap().page_count, 4);
}

#[test]
fn malformed_records() {
    let good = encode_record(&lecture());
    let mut rows: Vec<(&str, Vec<u8>)> = vec![
        ("empty", Vec::new()),
        ("magic only", b"BRAT".to_vec()),
        ("wrong magic", [b"BRAX".as_slice(), &good[4..]].concat()),
        ("cut header", good[..30].to_vec()),
        ("cut page", good[..good.len() - 3].to_vec()),
    ];
    let mut format = good.clone();
    format[4] = 99;
    rows.push(("other format", format));
    let mut table = good.clone();
    table[30] ^= 0x40;
    rows.push(("page table", table));
    let mut text = good.clone();
    let n = text.len();
    text[n - 20] ^= 0x01;
    rows.push(("page bytes", text));
    let mut huge = good.clone();
    huge[20] = 0xFF;
    huge[21] = 0xFF;
    rows.push(("huge page count", huge));
    rows.push(("garbage", vec![0x5A; 4096]));
    for (name, bytes) in rows {
        assert!(decode_record(&bytes).is_none(), "{name}");
        let page = read_record_page(&mut Cursor::new(bytes.clone()), 4);
        assert!(page.is_none_or(|p| p.words.len() == 4), "{name}");
    }
}

#[test]
fn random_bytes_never_crash() {
    let good = encode_record(&lecture());
    let mut x: u64 = 20_261_120;
    let mut next = |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x % n as u64) as usize
    };
    for _ in 0..300 {
        let mut bytes = good.clone();
        for _ in 0..4 {
            let i = next(bytes.len());
            bytes[i] = next(256) as u8;
        }
        if next(4) == 0 {
            let len = next(bytes.len());
            bytes.truncate(len);
        }
        if let Some(r) = decode_record(&bytes) {
            for p in &r.pages {
                let units = p.text.encode_utf16().count() as i64;
                for w in &p.words {
                    assert!(w.start >= 0 && i64::from(w.start) + i64::from(w.length) <= units);
                }
            }
        }
        let _ = decode_record_page(&bytes, 1 + next(5));
    }
}

#[test]
fn caps_on_write() {
    let mut p = tl(&"ą".repeat(MAX_PAGE_TEXT + 500));
    p.words = vec![
        Word {
            start: 0,
            length: 3,
            bounds: Rect::new(0.0, 0.0, 0.1, 0.1),
        },
        Word {
            start: MAX_PAGE_TEXT as i32 + 10,
            length: 4,
            bounds: Rect::default(),
        },
    ];
    let r = Record {
        page_count: 1,
        pages: vec![p],
        ..Record::default()
    };
    let back = decode_record(&encode_record(&r)).unwrap();
    assert_eq!(back.pages[0].text.encode_utf16().count(), MAX_PAGE_TEXT);
    assert_eq!(back.pages[0].words.len(), 1);
}

#[test]
fn ocr_text() {
    let mut words: Vec<Word> = (0..5)
        .map(|i| Word {
            bounds: Rect::new(0.1 * f64::from(i), 0.2, 0.08, 0.03),
            ..Word::default()
        })
        .collect();
    let text = join_ocr_words(
        &s(&["Zażółć", "gęślą", "jaźń", "Druga", "linia"]),
        &[0, 0, 0, 1, 1],
        &[0, 0, 0, 0, 0],
        &mut words,
    );
    assert_eq!(text, "Zażółć gęślą jaźń\nDruga linia");
    assert_eq!(words[1].start, 7);
    assert_eq!(words[1].length, 5);
    assert_eq!(
        join_ocr_words(&s(&["a", "b"]), &[0, 1], &[0, 1], &mut words),
        "a\n\nb"
    );
    let mut two = vec![
        Word {
            bounds: Rect::new(0.0, 0.5, 0.4, 0.1),
            ..Word::default()
        },
        Word {
            bounds: Rect::new(0.5, 0.5, 0.2, 0.1),
            ..Word::default()
        },
    ];
    let text = join_ocr_words(&s(&["żółw", "ab"]), &[0, 0], &[0, 0], &mut two);
    let page = Page {
        source: PageSource::Ocr,
        text,
        words: two,
        ..Page::default()
    };
    let boxes = ocr_char_boxes(&page);
    assert_eq!(boxes.len(), page.text.encode_utf16().count());
    assert!((boxes[1].left() - 0.1).abs() < 1e-9 && (boxes[1].width() - 0.1).abs() < 1e-9);
    assert!(boxes[4].is_null());
    assert!((boxes[6].left() - 0.6).abs() < 1e-9);
    assert!(ocr_char_boxes(&tl("bez słów")).is_empty());
}

#[test]
fn manifest_round_trip() {
    let mut m = Manifest::new();
    m.insert(
        "assets/Wykład – ćwiczenia.pdf".into(),
        ManifestEntry {
            size: 123_456,
            mtime: 1_763_600_000_123,
            hash: sha(b"a"),
        },
    );
    m.insert(
        "zdjęcia/tablica.jpg".into(),
        ManifestEntry {
            size: 42,
            mtime: -5,
            hash: sha(b"b"),
        },
    );
    let bytes = encode_manifest(&m);
    let back = decode_manifest(&bytes).unwrap();
    assert_eq!(back, m);
    assert_eq!(encode_manifest(&back), bytes);
    let mut bad = m.clone();
    bad.insert(
        "x.pdf".into(),
        ManifestEntry {
            size: 1,
            mtime: 1,
            hash: b"short".to_vec(),
        },
    );
    assert_eq!(decode_manifest(&encode_manifest(&bad)).unwrap().len(), 2);
    assert!(
        decode_manifest(&encode_manifest(&Manifest::new()))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn malformed_manifest() {
    let mut m = Manifest::new();
    m.insert(
        "a.pdf".into(),
        ManifestEntry {
            size: 1,
            mtime: 2,
            hash: sha(b"x"),
        },
    );
    let bytes = encode_manifest(&m);
    assert!(decode_manifest(&bytes).is_some());
    assert!(decode_manifest(&bytes[..bytes.len() - 1]).is_none());
    let mut flipped = bytes.clone();
    flipped[14] ^= 1;
    assert!(decode_manifest(&flipped).is_none());
    assert!(decode_manifest(b"BRAM").is_none());
    assert!(decode_manifest(&[b'x'; 100]).is_none());
}

#[test]
fn hashing() {
    let mut data = vec![b'z'; 3 * 1024 * 1024 + 17];
    data[12345] = 0xC5;
    assert_eq!(
        hash_file(&mut Cursor::new(&data), &mut || false),
        Some(sha(&data))
    );
    let mut asked = 0;
    assert!(
        hash_file(&mut Cursor::new(&data), &mut || {
            asked += 1;
            asked > 1
        })
        .is_none()
    );
    assert_eq!(record_file_name(&sha(b"a")).len(), 64 + 4);
    assert!(record_file_name(&sha(b"a")).ends_with(".bat"));
    assert!(manifest_file_name("Mój notatnik").starts_with("notebooks/"));
}

#[test]
fn search_pages() {
    let mut s = AttachmentSearch::new();
    s.set(AttachmentSearch::prepare("assets/Wykład 3.pdf", &lecture()));
    let photo = Record {
        kind: Kind::Picture,
        page_count: 1,
        pages: vec![ocr_page(&["Tablica", "żółw", "zielony"])],
        ..Record::default()
    };
    s.set(AttachmentSearch::prepare("zdjęcia/tablica.jpg", &photo));
    assert_eq!(s.file_count(), 2);
    assert_eq!(s.page_count(), 5);
    assert_eq!(s.indexed_pages("assets/Wykład 3.pdf"), 4);
    let hits = search(&s, "zolw", 10);
    assert_eq!(hits.len(), 2);
    let pdf = hits.iter().find(|h| h.kind == Kind::Pdf).unwrap();
    assert_eq!(pdf.page, 2);
    assert_eq!(pdf.matched_pages, 1);
    assert_eq!(pdf.page_count, 4);
    assert!(!pdf.ocr && !pdf.name_only);
    let picture = hits.iter().find(|h| h.kind == Kind::Picture).unwrap();
    assert!(picture.ocr);
    assert_eq!(picture.page, 1);
    let hits = search(&s, "zdzblo", 10);
    assert_eq!(hit_paths(&hits), ["assets/Wykład 3.pdf"]);
    assert_eq!(hits[0].page, 4);
    assert!(hits[0].ocr);
    let hits = search(&s, "wyzn", 10);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].page, 2);
    let hits = search(&s, "wyklad", 10);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].page, 1);
    assert_eq!(
        hit_paths(&search(&s, "tablica", 10)),
        ["zdjęcia/tablica.jpg"]
    );
    assert_eq!(
        hit_paths(&s.search("zolw", 10, SCOPE_PICTURES, None)),
        ["zdjęcia/tablica.jpg"]
    );
    assert_eq!(
        hit_paths(&s.search("zolw", 10, SCOPE_PDF, None)),
        ["assets/Wykład 3.pdf"]
    );
    assert!(s.search("zolw", 10, SCOPE_PAGES, None).is_empty());
    assert_eq!(search(&s, "zolw", 1).len(), 1);
    assert!(search(&s, "   ", 10).is_empty());
    assert!(search(&s, "nieistniejące", 10).is_empty());
}

#[test]
fn name_only_hit() {
    let mut s = AttachmentSearch::new();
    let r = Record {
        page_count: 2,
        pages: vec![
            tl("Pierwsza strona tekstu."),
            tl("Druga strona: notatki z laboratorium."),
        ],
        ..Record::default()
    };
    s.set(AttachmentSearch::prepare("Raport końcowy.pdf", &r));
    let name = search(&s, "raport", 5);
    assert_eq!(name.len(), 1);
    assert!(name[0].name_only);
    assert_eq!(name[0].matched_pages, 0);
    assert_eq!(name[0].page, 1);
    let both = search(&s, "raport laboratorium", 5);
    assert_eq!(both.len(), 1);
    assert_eq!(both[0].page, 2);
    assert!(!both[0].name_only);
}

#[test]
fn many_pages_one_hit() {
    let mut s = AttachmentSearch::new();
    let pages = (1..=300)
        .map(|i| {
            tl(&if i % 3 == 0 {
                format!("Strona {i}: całka oznaczona i pole pod wykresem.")
            } else {
                format!("Strona {i}: inne zagadnienia.")
            })
        })
        .collect();
    let r = Record {
        page_count: 300,
        pages,
        ..Record::default()
    };
    s.set(AttachmentSearch::prepare("skrypt.pdf", &r));
    let hits = search(&s, "calka", 10);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].matched_pages, 100);
    assert_eq!(hits[0].page % 3, 0);
}

#[test]
fn set_page_and_rename() {
    let mut s = AttachmentSearch::new();
    let r = Record {
        page_count: 2,
        pages: vec![
            tl("Spis treści i wstęp do kursu"),
            text_page("7", PageSource::NeedsOcr),
        ],
        ..Record::default()
    };
    s.set(AttachmentSearch::prepare("kurs.pdf", &r));
    assert!(search(&s, "pochodna", 5).is_empty());
    s.set_page(
        "kurs.pdf",
        AttachmentSearch::prepare_page(2, &ocr_page(&["Pochodna", "funkcji"]), Kind::Pdf),
    );
    let hits = search(&s, "pochodna", 5);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].page, 2);
    assert!(hits[0].ocr);
    s.set_page(
        "kurs.pdf",
        AttachmentSearch::prepare_page(2, &tl(""), Kind::Pdf),
    );
    assert!(search(&s, "pochodna", 5).is_empty());
    assert_eq!(s.indexed_pages("kurs.pdf"), 1);
    s.set_page(
        "inny.pdf",
        AttachmentSearch::prepare_page(1, &tl("pochodna"), Kind::Pdf),
    );
    assert!(!s.contains("inny.pdf"));
    let before = s.revision();
    s.rename("kurs.pdf", "Archiwum/Analiza matematyczna.pdf");
    assert_ne!(s.revision(), before);
    assert!(!s.contains("kurs.pdf"));
    assert_eq!(
        hit_paths(&search(&s, "wstep", 5)),
        ["Archiwum/Analiza matematyczna.pdf"]
    );
    assert_eq!(
        hit_paths(&search(&s, "analiza", 5)),
        ["Archiwum/Analiza matematyczna.pdf"]
    );
    assert_eq!(search(&s, "kurs", 5).len(), 1);
    s.remove("Archiwum/Analiza matematyczna.pdf");
    assert_eq!(s.file_count(), 0);
    assert!(search(&s, "wstep", 5).is_empty());
}

#[test]
fn set_replaces() {
    let mut s = AttachmentSearch::new();
    let mut a = Record {
        page_count: 1,
        pages: vec![tl("stara treść o kotach")],
        ..Record::default()
    };
    s.set(AttachmentSearch::prepare("a.pdf", &a));
    a.pages = vec![tl("nowa treść o psach")];
    s.set(AttachmentSearch::prepare("a.pdf", &a));
    assert!(search(&s, "kotach", 5).is_empty());
    assert_eq!(search(&s, "psach", 5).len(), 1);
    assert_eq!(s.file_count(), 1);
}

#[test]
fn excerpts_and_find() {
    let mut s = AttachmentSearch::new();
    s.set(AttachmentSearch::prepare("assets/Wykład 3.pdf", &lecture()));
    let r = lecture();
    let page_text = |_: &str, page: usize| -> Option<Page> {
        (page >= 1 && page <= r.pages.len()).then(|| r.pages[page - 1].clone())
    };
    let hits = s.search("zolw", 5, ALL_KINDS, Some(&page_text));
    assert_eq!(hits.len(), 1);
    assert!(
        hits[0].excerpt.contains("Żółw idzie powoli"),
        "{}",
        hits[0].excerpt
    );
    assert_eq!(hits[0].find, "Żółw");
    let hits = s.search("zolw idzie", 5, ALL_KINDS, Some(&page_text));
    assert_eq!(hits[0].find, "zolw idzie");
    let hits = s.search("lake zolw", 5, ALL_KINDS, Some(&page_text));
    assert_eq!(hits[0].find, "łąkę");
    let mut long = String::new();
    for i in 0..40 {
        long += &format!("słowo{i} ");
    }
    long += "\n\n  szukany   żółw  ";
    for i in 0..40 {
        long += &format!("dalej{i} ");
    }
    let e = excerpt(&long, &s_(&["zolw"]), 80);
    assert!(e.starts_with("… ") && e.ends_with(" …"), "{e}");
    assert!(e.contains("szukany żółw dalej0"), "{e}");
    assert!(e.encode_utf16().count() <= 84);
    let two_text = format!("kot tutaj. {} kot i pies razem", "x".repeat(300));
    let two = excerpt(&two_text, &s_(&["kot", "pies"]), 60);
    assert!(two.contains("kot i pies"), "{two}");
    let token_text = format!("kotlet {} mój kot", "y".repeat(200));
    let token = excerpt(&token_text, &s_(&["kot"]), 40);
    assert!(token.contains("mój kot"), "{token}");
    assert_eq!(excerpt("  Krótki\ttekst  ", &[], 160), "Krótki tekst");
    assert_eq!(excerpt("", &s_(&["x"]), 160), "");
    assert_eq!(excerpt("gęś\u{AD}lą", &[], 160), "gęślą");
}

fn s_(v: &[&str]) -> Vec<String> {
    s(v)
}

#[test]
fn find_text_fallbacks() {
    assert_eq!(
        find_text("ZAŻÓŁĆ GĘŚLĄ jaźń", "gesla", &s(&["gesla"])),
        "GĘŚLĄ"
    );
    assert_eq!(
        find_text("ZAŻÓŁĆ GĘŚLĄ jaźń", "gesla jazn", &s(&["gesla", "jazn"])),
        "gesla jazn"
    );
    assert_eq!(find_text("Ala ma kota", "psa", &s(&["kotem"])), "kotem");
    assert_eq!(find_text("Ala ma kota", "  ala   ma ", &[]), "ala ma");
    assert_eq!(
        find_text("ﬁlm o żubrach", "zubr", &s(&["zubrach"])),
        "żubrach"
    );
}

#[test]
fn hostile_query() {
    let mut s = AttachmentSearch::new();
    s.set(AttachmentSearch::prepare("a.pdf", &lecture()));
    let paste: String = (0..200).map(|i| format!("wyraz{i} ")).collect();
    let _ = search(&s, &paste, 10);
    let _ = search(&s, &"ż".repeat(10_000), 10);
    assert!(search(&s, "zolw", 0).is_empty());
}

#[test]
fn filters() {
    let all = ALL_SCOPES;
    let att = ATTACHMENT_SCOPES;
    let rows: &[(&str, &str, &str, Scopes, bool)] = &[
        ("none", "żółw zielony", "żółw zielony", all, false),
        ("in:attachments", "in:attachments żółw", "żółw", att, true),
        (
            "type:attachments",
            "żółw type:attachments",
            "żółw",
            att,
            true,
        ),
        ("w:załączniki", "w:załączniki żółw", "żółw", att, true),
        ("w:zalaczniki", "W:ZALACZNIKI żółw", "żółw", att, true),
        ("in:pdf", "in:pdf całka", "całka", SCOPE_PDF, true),
        (
            "in:pictures",
            "in:pictures tablica",
            "tablica",
            SCOPE_PICTURES,
            true,
        ),
        (
            "typ:zdjęcie",
            "typ:zdjęcie tablica",
            "tablica",
            SCOPE_PICTURES,
            true,
        ),
        (
            "in:documents",
            "in:documents umowa",
            "umowa",
            SCOPE_DOCUMENTS,
            true,
        ),
        (
            "w:dokumenty",
            "W:Dokumenty umowa",
            "umowa",
            SCOPE_DOCUMENTS,
            true,
        ),
        (
            "type:docs",
            "umowa type:docs",
            "umowa",
            SCOPE_DOCUMENTS,
            true,
        ),
        (
            "pdf + documents",
            "in:pdf in:dokument x",
            "x",
            SCOPE_PDF | SCOPE_DOCUMENTS,
            true,
        ),
        (
            "pdf + pictures",
            "in:pdf in:obrazy x",
            "x",
            SCOPE_PDF | SCOPE_PICTURES,
            true,
        ),
        ("all three", "in:pdf in:obrazy in:docs x", "x", att, true),
        ("in:notes", "in:notes x", "x", NOTE_SCOPES, true),
        ("in:dziennik", "w:dziennik x", "x", SCOPE_JOURNALS, true),
        ("in:strony", "w:strony x", "x", SCOPE_PAGES, true),
        ("unknown value", "in:xyz kot", "in:xyz kot", all, false),
        ("a time", "spotkanie 12:30", "spotkanie 12:30", all, false),
        (
            "an address",
            "https://example.org",
            "https://example.org",
            all,
            false,
        ),
        ("empty value", "in: kot", "in: kot", all, false),
        ("only a filter", "in:pdf", "", SCOPE_PDF, true),
        (
            "spaces",
            "  in:pdf   całka   oznaczona  ",
            "całka oznaczona",
            SCOPE_PDF,
            true,
        ),
        ("empty", "", "", all, false),
    ];
    for (name, query, text, scopes, filtered) in rows {
        let f = parse_search_filters(query);
        assert_eq!(f.text, *text, "{name}");
        assert_eq!(f.scopes, *scopes, "{name}");
        assert_eq!(f.filtered, *filtered, "{name}");
    }
}

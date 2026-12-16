//! Hostile cross-reference streams, PNG predictors and object streams, each branch on its own:
//! /W and /Index that claim the impossible, predictors on streams too short for a row, object
//! streams with a /First or /N out of any range, streams inside themselves and one another, and
//! "obj" at the file's first byte — never a panic, never a hang, never more than the limits allow
//! (and a valid file next to each, its Polish title read back).

mod common;

use std::io::{Read, Write};
use std::time::{Duration, Instant};

use brulion_pdfoutline::{Limits, read_annotations, read_outline};
use common::bytes;
use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use proptest::prelude::*;

const TITLE: &str = "Zażółć gęślą jaźń";

/// Generous for an unoptimised build; a hang or a gigabyte loop takes far longer.
const TIME: Duration = Duration::from_secs(10);

fn zlib(data: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).expect("compress");
    encoder.finish().expect("compress")
}

fn unzlib(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    ZlibDecoder::new(data)
        .read_to_end(&mut out)
        .expect("decompress");
    out
}

/// `text` as a PDF hexadecimal UTF-16BE string with its byte order mark.
fn utf16_hex(text: &str) -> String {
    let mut hex = String::from("<FEFF");
    for unit in text.encode_utf16() {
        hex.push_str(&format!("{unit:04X}"));
    }
    hex.push('>');
    hex
}

/// Objects 1…5: a catalog, one page and an outline of one entry titled [`TITLE`].
fn outline_objects() -> Vec<Vec<u8>> {
    vec![
        b"<< /Type /Catalog /Pages 2 0 R /Outlines 4 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 595 842] >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R >>".to_vec(),
        b"<< /Type /Outlines /First 5 0 R /Last 5 0 R /Count 1 >>".to_vec(),
        format!(
            "<< /Title {} /Parent 4 0 R /Dest [3 0 R /XYZ 0 421 0] >>",
            utf16_hex(TITLE)
        )
        .into_bytes(),
    ]
}

/// The decoded data of an object stream of `objects` (numbers 1…) and its /First.
fn object_stream_data(objects: &[Vec<u8>]) -> (Vec<u8>, usize) {
    let mut header = Vec::new();
    let mut body = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        header.extend(format!("{} {} ", i + 1, body.len()).into_bytes());
        body.extend_from_slice(o);
        body.push(b'\n');
    }
    let first = header.len();
    (bytes(&[&header, &body]), first)
}

/// One row of /W [1 4 2].
fn row(kind: u8, a: u32, b: u16) -> Vec<u8> {
    let mut r = vec![kind];
    r.extend(a.to_be_bytes());
    r.extend(b.to_be_bytes());
    r
}

fn paeth(a: i32, b: i32, c: i32) -> i32 {
    let p = a + b - c;
    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// `rows` (each `columns` long) under PNG's five filters in turn, as /Predictor 12 writes them.
fn png_predicted(rows: &[u8], columns: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut above = vec![0u8; columns];
    for (n, r) in rows.chunks(columns).enumerate() {
        let filter = n % 5;
        out.push(filter as u8);
        for k in 0..columns {
            let x = i32::from(r[k]);
            let left = if k > 0 { i32::from(r[k - 1]) } else { 0 };
            let up = i32::from(above[k]);
            let up_left = if k > 0 { i32::from(above[k - 1]) } else { 0 };
            let by = [0, left, up, (left + up) / 2, paeth(left, up, up_left)];
            out.push((x - by[filter]) as u8);
        }
        above = r.to_vec();
    }
    out
}

/// A file of objects 1…5 in object stream 6 and cross-reference stream 7: `objstm_dict` and
/// `objstm_raw` the object stream's dictionary (without /Length) and stream bytes; `xref_dict`
/// the cross-reference stream's (without /Type and /Length); `xref_raw` its stream bytes from
/// the offsets of objects 6 and 7.
fn file(
    objstm_dict: &str,
    objstm_raw: &[u8],
    xref_dict: &str,
    xref_raw: impl FnOnce(usize, usize) -> Vec<u8>,
) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let objstm_at = out.len();
    out.extend(bytes(&[
        format!(
            "6 0 obj\n<< {objstm_dict} /Length {} >>\nstream\n",
            objstm_raw.len()
        )
        .as_bytes(),
        objstm_raw,
        b"\nendstream\nendobj\n",
    ]));
    let xref_at = out.len();
    let raw = xref_raw(objstm_at, xref_at);
    out.extend(bytes(&[
        format!(
            "7 0 obj\n<< /Type /XRef {xref_dict} /Length {} >>\nstream\n",
            raw.len()
        )
        .as_bytes(),
        &raw,
        format!("\nendstream\nendobj\nstartxref\n{xref_at}\n%%EOF\n").as_bytes(),
    ]));
    out
}

/// The decoded rows of the valid file's cross-reference stream (/W [1 4 2]).
fn valid_rows(objstm_at: usize, xref_at: usize) -> Vec<u8> {
    let mut rows = row(0, 0, 0xffff);
    for i in 0..5 {
        rows.extend(row(2, 6, i));
    }
    rows.extend(row(1, objstm_at as u32, 0));
    rows.extend(row(1, xref_at as u32, 0));
    rows
}

const VALID_XREF: &str = "/Size 8 /W [1 4 2] /Root 1 0 R /Filter /FlateDecode /DecodeParms << /Predictor 12 /Columns 7 >>";

fn valid_objstm() -> (String, Vec<u8>) {
    let (data, first) = object_stream_data(&outline_objects());
    (
        format!("/Type /ObjStm /N 5 /First {first} /Filter /FlateDecode"),
        zlib(&data),
    )
}

/// The valid file: its outline is one entry, [`TITLE`] on page 1.
fn valid() -> Vec<u8> {
    let (objstm_dict, objstm_raw) = valid_objstm();
    file(&objstm_dict, &objstm_raw, VALID_XREF, |a, b| {
        zlib(&png_predicted(&valid_rows(a, b), 7))
    })
}

/// The valid file's cross-reference stream with `dict` and its decoded data from `rows`.
fn with_xref(dict: &str, rows: impl FnOnce(usize, usize) -> Vec<u8>) -> Vec<u8> {
    let (objstm_dict, objstm_raw) = valid_objstm();
    file(&objstm_dict, &objstm_raw, dict, rows)
}

/// The valid file's object stream with `dict` (its stream as written).
fn with_objstm(dict: &str) -> Vec<u8> {
    let (_, objstm_raw) = valid_objstm();
    file(dict, &objstm_raw, VALID_XREF, |a, b| {
        zlib(&png_predicted(&valid_rows(a, b), 7))
    })
}

fn small() -> Limits {
    Limits {
        max_items: 20,
        max_depth: 4,
        max_objects: 500,
        max_stream_bytes: 1 << 20,
        max_pages: 50,
    }
}

/// `pdf` read under `limits` on a thread of a 2 MiB stack within [`TIME`]: its outline's titles.
fn read_bounded(pdf: Vec<u8>, limits: Limits) -> Vec<String> {
    let started = Instant::now();
    let titles = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            let outline = read_outline(&pdf, &limits);
            assert!(outline.len() <= limits.max_items);
            assert!(outline.iter().all(|e| e.level < limits.max_depth));
            let _ = read_annotations(&pdf, &limits);
            outline.into_iter().map(|e| e.title).collect::<Vec<_>>()
        })
        .expect("thread")
        .join()
        .expect("no panic and no stack overflow");
    assert!(started.elapsed() < TIME, "took {:?}", started.elapsed());
    titles
}

fn check(pdf: Vec<u8>) -> Vec<String> {
    read_bounded(pdf, small())
}

#[test]
fn the_valid_file_has_its_polish_title() {
    assert_eq!(check(valid()), vec![TITLE.to_string()]);
    assert_eq!(
        read_bounded(valid(), Limits::default()),
        vec![TITLE.to_string()]
    );
}

#[test]
fn widths_out_of_range_on_a_one_byte_stream() {
    for w in [
        "[8 8 8]",
        "[0 0 0]",
        "[99 99 99]",
        "[-1 -8 -2147483648]",
        "[1 4]",
        "[1 4 2 1]",
        "[]",
        "[/W (x) 1.5]",
        "1",
        "[1e30 4 2]",
        "[99999999999999999999 4 2]",
    ] {
        let dict = format!("/Size 8 /W {w} /Root 1 0 R");
        assert!(check(with_xref(&dict, |_, _| vec![1])).is_empty(), "{w}");
        // The same on full rows of the valid file (its widths say otherwise).
        let dict = format!("/Size 8 /W {w} /Root 1 0 R /Filter /FlateDecode");
        let _ = check(with_xref(&dict, |a, b| zlib(&valid_rows(a, b))));
    }
}

/// Rows of /W [8 8 8]: types, offsets and stream numbers of all 64 bits.
#[test]
fn eight_byte_fields_of_every_sign() {
    for value in [
        0u64,
        1,
        6,
        u64::MAX,
        1 << 63,
        i64::MAX as u64,
        u32::MAX as u64,
    ] {
        let mut rows = Vec::new();
        for kind in [0u64, 1, 2, 3, value] {
            rows.extend(kind.to_be_bytes());
            rows.extend(value.to_be_bytes());
            rows.extend(value.to_be_bytes());
        }
        let dict = "/Size 8 /W [8 8 8] /Root 1 0 R";
        let _ = check(with_xref(dict, |_, _| rows));
    }
}

#[test]
fn widths_of_eight_read_the_valid_file() {
    // The valid rows in /W [8 8 8]: the outline read as with [1 4 2].
    let dict = "/Size 8 /W [8 8 8] /Root 1 0 R /Filter /FlateDecode";
    let pdf = with_xref(dict, |a, b| {
        let mut rows = Vec::new();
        for r in valid_rows(a, b).chunks(7) {
            rows.extend(u64::from(r[0]).to_be_bytes());
            rows.extend(u64::from(u32::from_be_bytes([r[1], r[2], r[3], r[4]])).to_be_bytes());
            rows.extend(u64::from(u16::from_be_bytes([r[5], r[6]])).to_be_bytes());
        }
        zlib(&rows)
    });
    assert_eq!(check(pdf), vec![TITLE.to_string()]);
}

#[test]
fn index_pairs_out_of_range() {
    let mut many = String::from("[");
    for i in 0..5000 {
        many.push_str(&format!("{} 1 ", i * 7 + 1));
    }
    many.push(']');
    for index in [
        "[0 2147483647]",
        "[-5 10]",
        "[2147483647 2147483647]",
        "[-2147483648 8]",
        "[0 -8]",
        "[0 8 5]",
        "[0]",
        "[]",
        "[0 1e30 1 -1e30]",
        "[(x) /y 0 8]",
        "7",
        &many,
    ] {
        let dict = format!(
            "/Size 8 /Index {index} /W [1 4 2] /Root 1 0 R /Filter /FlateDecode /DecodeParms << /Predictor 12 /Columns 7 >>"
        );
        let _ = check(with_xref(&dict, |a, b| {
            zlib(&png_predicted(&valid_rows(a, b), 7))
        }));
    }
    // A huge count over the valid rows reads them as from 0.
    let dict = "/Size 8 /Index [0 2147483647] /W [1 4 2] /Root 1 0 R /Filter /FlateDecode /DecodeParms << /Predictor 12 /Columns 7 >>";
    let pdf = with_xref(dict, |a, b| zlib(&png_predicted(&valid_rows(a, b), 7)));
    assert_eq!(check(pdf), vec![TITLE.to_string()]);
}

/// A few kilobytes of Flate that unpack to millions of one-byte rows, under an /Index of
/// 2^31 − 1: no more entries than the limits' objects (it was one per row, tens of millions of
/// them, gigabytes of memory).
#[test]
fn millions_of_rows_from_a_small_stream_stay_within_the_limits() {
    let limits = Limits {
        max_stream_bytes: 64 << 20,
        ..small()
    };
    for (w, byte) in [("[1 0 0]", 1u8), ("[1 0 0]", 2), ("[0 1 0]", 9)] {
        let ones = vec![byte; 48 << 20];
        let dict = format!(
            "/Size 2147483647 /Index [0 2147483647] /W {w} /Root 1 0 R /Filter /FlateDecode"
        );
        let packed = zlib(&ones);
        assert!(packed.len() < 1 << 20);
        let _ = read_bounded(with_xref(&dict, move |_, _| packed), limits.clone());
    }
}

#[test]
fn predictors_on_streams_too_short_for_a_row() {
    for predictor in [
        "2", "10", "11", "12", "13", "14", "15", "16", "255", "-12", "1e30", "/Up",
    ] {
        for columns in ["65536", "2147483647", "0", "-7", "1", "7", "1e30"] {
            let parms = format!("<< /Predictor {predictor} /Columns {columns} >>");
            for data in [&[][..], &[2][..], &[2, 0xff, 0x80][..], &[9; 10][..]] {
                // Unpacked and packed.
                let dict = format!("/Size 8 /W [1 4 2] /Root 1 0 R /DecodeParms {parms}");
                let _ = check(with_xref(&dict, |_, _| data.to_vec()));
                let dict = format!(
                    "/Size 8 /W [1 4 2] /Root 1 0 R /Filter /FlateDecode /DecodeParms {parms}"
                );
                let _ = check(with_xref(&dict, |_, _| zlib(data)));
            }
            // The valid rows cut in the middle of the second.
            let dict =
                format!("/Size 8 /W [1 4 2] /Root 1 0 R /Filter /FlateDecode /DecodeParms {parms}");
            let _ = check(with_xref(&dict, |a, b| {
                let mut p = png_predicted(&valid_rows(a, b), 7);
                p.truncate(11);
                zlib(&p)
            }));
        }
    }
}

/// Rows whose filter byte is no PNG filter (5…255) read as filter 0, None.
#[test]
fn unknown_row_filters_are_none() {
    let dict = VALID_XREF;
    let pdf = with_xref(dict, |a, b| {
        let mut out = Vec::new();
        for (n, r) in valid_rows(a, b).chunks(7).enumerate() {
            out.push([5u8, 6, 99, 200, 255][n % 5]);
            out.extend_from_slice(r);
        }
        zlib(&out)
    });
    assert_eq!(check(pdf), vec![TITLE.to_string()]);
}

/// /Columns 65536 over a megabyte (its limit) of rows: memory and time in proportion to the
/// stream, not to rows × columns.
#[test]
fn wide_columns_over_a_full_stream() {
    for columns in [1, 7, 65536] {
        let data = vec![2u8; 1 << 20];
        let dict = format!(
            "/Size 8 /W [1 4 2] /Root 1 0 R /Filter /FlateDecode /DecodeParms << /Predictor 12 /Columns {columns} >>"
        );
        let packed = zlib(&data);
        let _ = check(with_xref(&dict, move |_, _| packed));
    }
}

#[test]
fn object_streams_with_first_out_of_range() {
    let (data, first) = object_stream_data(&outline_objects());
    for f in [
        "-5",
        "1e30",
        "0",
        "-1e30",
        "99999999999999999999",
        "2147483648",
        "-2147483649",
        "(x)",
        &(data.len() + 1).to_string(),
        &(data.len() * 1000).to_string(),
        &(first - 1).to_string(),
    ] {
        let dict = format!("/Type /ObjStm /N 5 /First {f} /Filter /FlateDecode");
        let _ = check(with_objstm(&dict));
    }
    for n in ["-5", "0", "2147483647", "-2147483648", "1e30", "6", "(x)"] {
        let dict = format!("/Type /ObjStm /N {n} /First {first} /Filter /FlateDecode");
        let titles = check(with_objstm(&dict));
        if n == "6" || n == "2147483647" || n == "1e30" {
            // More objects claimed than written: the five there are still read.
            assert_eq!(titles, vec![TITLE.to_string()], "/N {n}");
        }
    }
}

#[test]
fn object_offsets_out_of_range_in_an_object_stream() {
    for offsets in [
        "1 -5 2 -2147483648 3 9223372036854775807 4 -9223372036854775808 5 99999999999999999999 ",
        "1 1e30 2 0 3 0 4 0 5 0 ",
        "1 0 1 0 1 0 1 0 1 0 ",
        "-1 0 -2 0 2147483647 0 -2147483648 0 0 0 ",
        "1 0 2 ",
        "",
    ] {
        let body = b"<< /Type /Catalog /Pages 2 0 R /Outlines 4 0 R >>\n";
        let data = bytes(&[offsets.as_bytes(), body]);
        let dict = format!(
            "/Type /ObjStm /N 5 /First {} /Filter /FlateDecode",
            offsets.len()
        );
        let raw = zlib(&data);
        let pdf = file(&dict, &raw, VALID_XREF, |a, b| {
            zlib(&png_predicted(&valid_rows(a, b), 7))
        });
        let _ = check(pdf);
    }
}

/// The cross-reference puts object stream 6 inside itself (and 7 inside 6).
#[test]
fn an_object_stream_inside_itself() {
    let pdf = with_xref(VALID_XREF, |a, b| {
        let mut rows = valid_rows(a, b);
        rows[6 * 7..7 * 7].copy_from_slice(&row(2, 6, 0));
        rows[7 * 7..8 * 7].copy_from_slice(&row(2, 6, 1));
        zlib(&png_predicted(&rows, 7))
    });
    assert!(check(pdf).is_empty());
}

/// Object streams 6 and 8 each inside the other; the outline's objects in 6.
#[test]
fn object_streams_inside_one_another() {
    let pdf = with_xref(
        "/Size 9 /W [1 4 2] /Root 1 0 R /Filter /FlateDecode /DecodeParms << /Predictor 12 /Columns 7 >>",
        |a, b| {
            let mut rows = valid_rows(a, b);
            rows[6 * 7..7 * 7].copy_from_slice(&row(2, 8, 0));
            rows.extend(row(2, 6, 5));
            zlib(&png_predicted(&rows, 7))
        },
    );
    assert!(check(pdf).is_empty());
}

/// A chain of object streams, each object inside the next one: n inside n + 1, …, for more
/// objects than the stack has room for frames (it overflowed the stack: four frames a link, a
/// link per object, up to the limits' million objects).
#[test]
fn a_chain_of_object_streams_does_not_overflow_the_stack() {
    let links: u32 = 200_000;
    // From object 10 on (6 and 7, the file's own streams, would end the chain).
    let dict = format!(
        "/Size {} /W [1 4 0] /Root 10 0 R /Filter /FlateDecode",
        links + 1
    );
    let pdf = with_xref(&dict, move |_, _| {
        let mut rows = vec![0u8; 10 * 5];
        for n in 10..=links {
            rows.push(2);
            rows.extend((n + 1).to_be_bytes());
        }
        zlib(&rows)
    });
    assert!(read_bounded(pdf, Limits::default()).is_empty());
}

/// "obj" at the file's first byte (its header found backwards from offset 0), and an object
/// "1 0 obj" there: scanned, no table.
#[test]
fn obj_at_the_first_byte() {
    for start in [
        &b"obj"[..],
        b"obj obj",
        b"0 obj",
        b"1 0 obj",
        b" 1 0 obj",
        b"99999999999 0 obj",
        b"1 99999999999 obj",
    ] {
        let pdf = bytes(&[
            start,
            b" << /Type /Catalog >>\nendobj\n%PDF-1.4\ntrailer\n<< /Root 1 0 R >>\n",
        ]);
        let _ = check(pdf);
    }
    let objects = outline_objects();
    let mut pdf = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        pdf.extend(bytes(&[
            format!("{} 0 obj\n", i + 1).as_bytes(),
            o,
            b"\nendobj\n",
        ]));
    }
    pdf.extend(b"%PDF-1.4\ntrailer\n<< /Root 1 0 R >>\n%%EOF\n");
    assert_eq!(check(pdf), vec![TITLE.to_string()]);
}

/// Where the valid file's cross-reference stream (7) has its dictionary and stream bytes.
fn xref_parts(pdf: &[u8]) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
    let find = |needle: &[u8], from: usize| {
        pdf[from..]
            .windows(needle.len())
            .position(|w| w == needle)
            .map(|p| p + from)
            .expect("in the valid file")
    };
    let obj = find(b"7 0 obj\n", 0);
    let dict_end = find(b"stream\n", obj);
    let data = dict_end + b"stream\n".len();
    let end = find(b"\nendstream", data);
    (obj..dict_end, data..end)
}

#[derive(Debug, Clone)]
enum Mutation {
    /// Bytes of the dictionary (/W, /Index, /DecodeParms…) changed.
    Dictionary(Vec<(prop::sample::Index, u8)>),
    /// Bytes of the Flate data as written changed.
    Packed(Vec<(prop::sample::Index, u8)>),
    /// Bytes of the predicted rows changed, packed again with a /Length that fits.
    Rows(Vec<(prop::sample::Index, u8)>, Option<prop::sample::Index>),
}

fn changes() -> impl Strategy<Value = Vec<(prop::sample::Index, u8)>> {
    prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..10)
}

fn mutation() -> impl Strategy<Value = Mutation> {
    prop_oneof![
        changes().prop_map(Mutation::Dictionary),
        changes().prop_map(Mutation::Packed),
        (changes(), prop::option::of(any::<prop::sample::Index>()))
            .prop_map(|(c, cut)| Mutation::Rows(c, cut)),
    ]
}

fn mutated(m: &Mutation) -> Vec<u8> {
    let pdf = valid();
    let (dict, data) = xref_parts(&pdf);
    match m {
        Mutation::Dictionary(changes) => {
            let mut pdf = pdf;
            for (at, byte) in changes {
                pdf[dict.start + at.index(dict.len())] = *byte;
            }
            pdf
        }
        Mutation::Packed(changes) => {
            let mut pdf = pdf;
            for (at, byte) in changes {
                pdf[data.start + at.index(data.len())] = *byte;
            }
            pdf
        }
        Mutation::Rows(changes, cut) => {
            let mut rows = unzlib(&pdf[data.clone()]);
            for (at, byte) in changes {
                let i = at.index(rows.len());
                rows[i] = *byte;
            }
            if let Some(n) = cut {
                rows.truncate(n.index(rows.len() + 1));
            }
            let packed = zlib(&rows);
            // The new length in place of the old (the offsets before it are unchanged).
            let head = String::from_utf8_lossy(&pdf[dict.clone()]).into_owned();
            let length = format!("/Length {}", data.len());
            assert!(head.contains(&length));
            let head = head.replace(&length, &format!("/Length {}", packed.len()));
            bytes(&[
                &pdf[..dict.start],
                head.as_bytes(),
                b"stream\n",
                &packed,
                &pdf[data.end..],
            ])
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn changed_bytes_in_the_cross_reference_stream(m in mutation()) {
        let titles = check(mutated(&m));
        // Whatever is read is at most the one entry, its title where one is read whole.
        prop_assert!(titles.len() <= 1);
    }
}

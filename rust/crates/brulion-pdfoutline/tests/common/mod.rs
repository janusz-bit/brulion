//! PDFs built object by object for the tests (the C++ test's `pdfOf` and `withOutline`).

#![allow(dead_code)]
#![allow(clippy::needless_range_loop)]

use std::io::Write;

use brulion_pdfoutline::Entry;
use flate2::Compression;
use flate2::write::ZlibEncoder;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Xref {
    Table,
    WrongOffsets,
    None,
    Stream,
}

/// How a cross-reference stream's PDF is broken on purpose ("" each: as it should be).
#[derive(Default)]
pub struct StreamFaults {
    /// The object stream's /Length as written.
    pub obj_stm_length: Vec<u8>,
    /// The xref stream's /W.
    pub widths: Vec<u8>,
}

pub fn b(text: &str) -> Vec<u8> {
    text.as_bytes().to_vec()
}

pub fn bytes(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

fn zlib(data: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).expect("compress");
    encoder.finish().expect("compress")
}

fn number(n: usize) -> Vec<u8> {
    n.to_string().into_bytes()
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

/// One row of /W [1 4 2]: type, field 2, field 3.
fn row(kind: u8, a: u32, b: u16) -> [u8; 7] {
    let mut r = [0u8; 7];
    r[0] = kind;
    r[1..5].copy_from_slice(&a.to_be_bytes());
    r[5..7].copy_from_slice(&b.to_be_bytes());
    r
}

fn stream_pdf(objects: &[Vec<u8>], trailer_extra: &[u8], faults: &StreamFaults) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
    // Objects 1… in an object stream (number objects.len() + 1), the xref stream after it.
    let obj_stm = objects.len() + 1;
    let xref_num = obj_stm + 1;
    let mut header = Vec::new();
    let mut body = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        header.extend(bytes(&[&number(i + 1), b" ", &number(body.len()), b" "]));
        body.extend_from_slice(o);
        body.push(b'\n');
    }
    let data = bytes(&[&header, &body]);
    let packed = zlib(&data);
    let obj_stm_at = out.len();
    let length = if faults.obj_stm_length.is_empty() {
        number(packed.len())
    } else {
        faults.obj_stm_length.clone()
    };
    out.extend(bytes(&[
        &number(obj_stm),
        b" 0 obj\n<< /Type /ObjStm /N ",
        &number(objects.len()),
        b" /First ",
        &number(header.len()),
        b" /Filter /FlateDecode /Length ",
        &length,
        b" >>\nstream\r\n",
        &packed,
        b"\nendstream\nendobj\n",
    ]));
    let xref_at = out.len();
    let mut rows: Vec<[u8; 7]> = vec![row(0, 0, 0xffff)];
    for i in 0..objects.len() {
        rows.push(row(2, obj_stm as u32, i as u16));
    }
    rows.push(row(1, obj_stm_at as u32, 0));
    rows.push(row(1, xref_at as u32, 0));
    // Each row with the next of PNG's five filters (None, Sub, Up, Average, Paeth).
    let mut predicted = Vec::new();
    let mut above = [0u8; 7];
    for (n, r) in rows.iter().enumerate() {
        let filter = n % 5;
        predicted.push(filter as u8);
        for k in 0..7 {
            let x = i32::from(r[k]);
            let left = if k > 0 { i32::from(r[k - 1]) } else { 0 };
            let up = i32::from(above[k]);
            let up_left = if k > 0 { i32::from(above[k - 1]) } else { 0 };
            let by = [0, left, up, (left + up) / 2, paeth(left, up, up_left)];
            predicted.push((x - by[filter]) as u8);
        }
        above = *r;
    }
    let xref_data = zlib(&predicted);
    let widths = if faults.widths.is_empty() {
        b("[1 4 2]")
    } else {
        faults.widths.clone()
    };
    out.extend(bytes(&[
        &number(xref_num),
        b" 0 obj\n<< /Type /XRef /Size ",
        &number(xref_num + 1),
        b" /W ",
        &widths,
        b" /Root 1 0 R ",
        trailer_extra,
        b" /Filter /FlateDecode /DecodeParms << /Predictor 12 /Columns 7 >> /Length ",
        &number(xref_data.len()),
        b" >>\nstream\n",
        &xref_data,
        b"\nendstream\nendobj\n",
    ]));
    out.extend(bytes(&[b"startxref\n", &number(xref_at), b"\n%%EOF\n"]));
    out
}

/// A PDF of `objects` (object n is objects[n-1]; a stream object holds its own "stream" part),
/// its trailer naming /Root 1 0 R (`trailer_extra` more of it).
pub fn pdf_with(
    objects: &[Vec<u8>],
    xref: Xref,
    trailer_extra: &[u8],
    faults: &StreamFaults,
) -> Vec<u8> {
    if xref == Xref::Stream {
        return stream_pdf(objects, trailer_extra, faults);
    }
    let mut out = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(bytes(&[&number(i + 1), b" 0 obj\n", o, b"\nendobj\n"]));
    }
    let size = number(objects.len() + 1);
    if xref == Xref::None {
        out.extend(bytes(&[
            b"trailer\n<< /Size ",
            &size,
            b" /Root 1 0 R ",
            trailer_extra,
            b" >>\n%%EOF\n",
        ]));
        return out;
    }
    let xref_at = out.len();
    out.extend(bytes(&[b"xref\n0 ", &size, b"\n0000000000 65535 f \n"]));
    for at in offsets {
        let written = if xref == Xref::WrongOffsets {
            at + 7
        } else {
            at
        };
        out.extend(format!("{written:010} 00000 n \n").into_bytes());
    }
    out.extend(bytes(&[
        b"trailer\n<< /Size ",
        &size,
        b" /Root 1 0 R ",
        trailer_extra,
        b" >>\nstartxref\n",
        &number(xref_at),
        b"\n%%EOF\n",
    ]));
    out
}

pub fn pdf_of(objects: &[Vec<u8>], xref: Xref) -> Vec<u8> {
    pdf_with(objects, xref, b"", &StreamFaults::default())
}

/// Three A4 pages (842 pt high: objects 3, 4, 5), the outline at object 6, its entries from 7 on.
pub fn with_outline(entries: &[Vec<u8>], catalog_extra: &str) -> Vec<Vec<u8>> {
    let mut objects = vec![
        b(&format!(
            "<< /Type /Catalog /Pages 2 0 R /Outlines 6 0 R {catalog_extra} >>"
        )),
        b("<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 /MediaBox [0 0 595 842] >>"),
        b("<< /Type /Page /Parent 2 0 R >>"),
        b("<< /Type /Page /Parent 2 0 R >>"),
        b("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 842 595] >>"),
        b("<< /Type /Outlines /First 7 0 R /Last 7 0 R >>"),
    ];
    objects.extend(entries.iter().cloned());
    objects
}

pub fn lines(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .map(|e| {
            let top = if e.top >= 0.0 {
                format!(" @{:.2}", e.top)
            } else {
                String::new()
            };
            format!("{}{} → {}{top}", " ".repeat(e.level * 2), e.title, e.page)
        })
        .collect()
}

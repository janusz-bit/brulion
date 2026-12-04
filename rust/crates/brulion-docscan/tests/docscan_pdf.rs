//! The port of `tests/core/docscan/tst_docscan_pdf.cpp`: a JPEG's frame header read (colour, gray,
//! after other segments; no JPEG, one cut short), the page sizes (A4's longer side, the picture's
//! proportions), and the PDF itself read back by its own structure — as many pages as pictures in
//! their order, each MediaBox in the picture's proportions, the pictures' bytes as they are with
//! their colour space, a cross-reference table whose offsets point at their objects.

use brulion_docscan::*;
use regex::bytes::Regex;

/// The head of a JPEG: SOI, an APP0 segment, a frame header SOF`frame` of width × height with
/// `components`, then a few bytes of "scan" data (enough for jpeg_info(), not for a decoder).
fn jpeg_with(width: i32, height: i32, components: i32, frame: u8, tail: &[u8]) -> Vec<u8> {
    let mut b = vec![0xff, 0xd8];
    b.extend_from_slice(b"\xff\xe0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00");
    b.extend_from_slice(&[0xff, frame]);
    let length = 8 + 3 * components;
    b.extend_from_slice(&[(length >> 8) as u8, (length & 0xff) as u8, 8]);
    b.extend_from_slice(&[(height >> 8) as u8, (height & 0xff) as u8]);
    b.extend_from_slice(&[(width >> 8) as u8, (width & 0xff) as u8, components as u8]);
    for _ in 0..components {
        b.extend_from_slice(b"\x01\x11\x00");
    }
    b.extend_from_slice(tail);
    b.extend_from_slice(&[0xff, 0xd9]);
    b
}

fn jpeg(width: i32, height: i32) -> Vec<u8> {
    jpeg_with(width, height, 3, 0xc0, b"data")
}

struct PdfPage {
    width: f64,
    height: f64,
    image: Vec<u8>,
    colour_space: String,
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The pages of `pdf` in the order of its page tree, read from its objects; and the tree's count.
fn pages_of(pdf: &[u8]) -> (Vec<PdfPage>, i32) {
    let count_re = Regex::new(r"/Type /Pages /Kids \[([^\]]*)\] /Count (\d+)").unwrap();
    let Some(tree) = count_re.captures(pdf) else {
        return (Vec::new(), -1);
    };
    let count: i32 = text(&tree[2]).parse().unwrap();
    let mut out = Vec::new();
    for kid in text(&tree[1]).split(" 0 R").filter(|k| !k.is_empty()) {
        let n = kid.trim();
        let page_re = Regex::new(&format!(
            r"\n{n} 0 obj\n<< /Type /Page /Parent 3 0 R /MediaBox \[0 0 ([\d.]+) ([\d.]+)\] /Resources << /XObject << /Im0 (\d+) 0 R"
        ))
        .unwrap();
        let Some(page) = page_re.captures(pdf) else {
            return (Vec::new(), count);
        };
        let image_re = Regex::new(&format!(
            r"\n{} 0 obj\n<< /Type /XObject /Subtype /Image /Width \d+ /Height \d+ /ColorSpace (/\w+) /BitsPerComponent 8 /Filter /DCTDecode /Length (\d+) >>\nstream\n",
            text(&page[3])
        ))
        .unwrap();
        let Some(image) = image_re.captures(pdf) else {
            return (Vec::new(), count);
        };
        let at = image.get(0).unwrap().end();
        let length: usize = text(&image[2]).parse().unwrap();
        out.push(PdfPage {
            width: text(&page[1]).parse().unwrap(),
            height: text(&page[2]).parse().unwrap(),
            image: pdf[at..at + length].to_vec(),
            colour_space: text(&image[1]),
        });
    }
    (out, count)
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn jpeg_headers() {
    let colour = jpeg_info(&jpeg(2480, 3508)).expect("a JPEG");
    assert_eq!(
        (colour.width, colour.height, colour.components),
        (2480, 3508, 3)
    );
    let gray = jpeg_info(&jpeg_with(640, 480, 1, 0xc2, b"data")).expect("a JPEG"); // (progressive)
    assert_eq!(gray.width, 640);
    assert_eq!(gray.components, 1);
    assert_eq!(
        jpeg_info(&jpeg_with(10, 20, 4, 0xc1, b"data"))
            .unwrap()
            .components,
        4
    );
    // Not a frame: DHT, JPG, DAC — no frame header follows, so nothing.
    for marker in [0xc4u8, 0xc8, 0xcc] {
        assert!(
            jpeg_info(&jpeg_with(10, 20, 3, marker, b"")).is_none(),
            "{marker:x}"
        );
    }
    assert!(jpeg_info(&jpeg_with(10, 20, 3, 0xcf, b"data")).is_some());
    // No JPEG, one cut short, a broken segment, a zero size.
    assert!(jpeg_info(b"").is_none());
    assert!(jpeg_info(b"\x89PNG\r\n\x1a\n").is_none());
    assert!(jpeg_info(&jpeg(10, 20)[..24]).is_none());
    assert!(jpeg_info(&jpeg(10, 20)[..29]).is_none());
    assert!(jpeg_info(&jpeg(10, 20)[..30]).is_some());
    let mut broken = jpeg(10, 20);
    broken[2] = b'x';
    assert!(jpeg_info(&broken).is_none());
    assert!(jpeg_info(&jpeg(0, 20)).is_none());
    assert_eq!(
        jpeg_info(&jpeg_with(1, 1, 1, 0xc0, b"data")).unwrap().width,
        1
    );
    assert_eq!(
        jpeg_info(&jpeg_with(1, 1, 1, 0xc0, b"data"))
            .unwrap()
            .height,
        1
    );
    assert!(jpeg_info(&jpeg(20, 0)).is_none());
    assert!(jpeg_info(&jpeg_with(20, 10, 0, 0xc0, b"data")).is_none());
}

#[test]
fn page_sizes() {
    assert!((PDF_LONG_SIDE - 841.89).abs() < 0.01);
    // A4 portrait: 595 × 842 points.
    let a4 = pdf_page_size(2480, 3508);
    assert_eq!(a4.height, PDF_LONG_SIDE);
    assert!((a4.width - 595.2).abs() < 0.1);
    let landscape = pdf_page_size(400, 100);
    assert_eq!(landscape.width, PDF_LONG_SIDE);
    assert_eq!(landscape.height, PDF_LONG_SIDE / 4.0);
    assert_eq!(
        pdf_page_size(300, 300),
        SizeF::new(PDF_LONG_SIDE, PDF_LONG_SIDE)
    );
    assert_eq!(
        pdf_page_size(1, 2),
        SizeF::new(PDF_LONG_SIDE / 2.0, PDF_LONG_SIDE)
    );
    assert_eq!(
        pdf_page_size(2, 1),
        SizeF::new(PDF_LONG_SIDE, PDF_LONG_SIDE / 2.0)
    );
    assert_eq!(pdf_page_size(0, 10), SizeF::default());
    assert_eq!(pdf_page_size(10, 0), SizeF::default());
    assert_eq!(pdf_page_size(10, -1), SizeF::default());
}

#[test]
fn pages_of_a_scan() {
    let pictures = vec![
        jpeg(2480, 3508),
        jpeg_with(1000, 500, 1, 0xc0, "inny ąę".as_bytes()),
        jpeg_with(800, 800, 3, 0xc2, b"trzeci"),
    ];
    let pdf = scan_pdf(&pictures);
    assert!(pdf.starts_with(b"%PDF-1.4\n"));
    assert!(pdf.ends_with(b"%%EOF\n"));
    let (pages, count) = pages_of(&pdf);
    assert_eq!(count, 3);
    assert_eq!(pages.len(), 3);
    for i in 0..3 {
        assert_eq!(pages[i].image, pictures[i]);
        let info = jpeg_info(&pictures[i]).unwrap();
        assert!(
            (pages[i].width / pages[i].height - f64::from(info.width) / f64::from(info.height))
                .abs()
                < 0.01
        );
        assert!((pages[i].width.max(pages[i].height) - PDF_LONG_SIDE).abs() < 0.01);
    }
    assert_eq!(pages[0].colour_space, "/DeviceRGB");
    assert_eq!(pages[1].colour_space, "/DeviceGray");
    assert!(contains(&pdf, b"/MediaBox [0 0 595.18 841.89]"));
    assert!(contains(&pdf, b"/MediaBox [0 0 841.89 420.94]"));
    assert!(contains(&pdf, b"/MediaBox [0 0 841.89 841.89]"));
    assert!(contains(&pdf, b"q 595.18 0 0 841.89 0 0 cm /Im0 Do Q"));
    let cmyk = scan_pdf(&[jpeg_with(10, 10, 4, 0xc0, b"data")]);
    assert_eq!(cmyk.windows(11).filter(|w| *w == b"/DeviceCMYK").count(), 1);
    // The cross-reference table: one entry per object, each offset at "n 0 obj".
    let xref_at = pdf.windows(6).rposition(|w| w == b"\nxref\n").unwrap() + 1;
    let start = pdf.windows(10).rposition(|w| w == b"startxref\n").unwrap();
    let start_text = text(&pdf[start + 10..]);
    assert_eq!(
        start_text.lines().next().unwrap().parse::<usize>().unwrap(),
        xref_at
    );
    let table = text(&pdf[xref_at..]);
    let lines: Vec<&str> = table.split('\n').collect();
    assert_eq!(lines[1], "0 13");
    assert_eq!(lines[2], "0000000000 65535 f ");
    for n in 1..13 {
        let entry = lines[2 + n];
        assert!(entry.ends_with(" 00000 n "));
        let offset: usize = entry[..10].parse().unwrap();
        assert!(
            pdf[offset..].starts_with(format!("{n} 0 obj\n").as_bytes()),
            "{n}"
        );
    }
    assert!(contains(
        &pdf,
        b"trailer\n<< /Size 13 /Root 1 0 R /Info 2 0 R >>"
    ));
    // The stream lengths: the content's as written.
    assert!(contains(
        &pdf,
        b"<< /Length 36 >>\nstream\nq 595.18 0 0 841.89 0 0 cm /Im0 Do Q\nendstream"
    ));
}

#[test]
fn pdf_bytes_are_the_cs() {
    // The whole file of one small page, byte for byte as the C++ writes it.
    let picture = jpeg_with(2, 1, 1, 0xc0, b"x");
    let pdf = scan_pdf(std::slice::from_ref(&picture));
    let mut expected = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::new();
    let mut object = |expected: &mut Vec<u8>, n: usize, body: &[u8]| {
        offsets.push(expected.len());
        expected.extend_from_slice(format!("{n} 0 obj\n").as_bytes());
        expected.extend_from_slice(body);
        expected.extend_from_slice(b"\nendobj\n");
    };
    object(&mut expected, 1, b"<< /Type /Catalog /Pages 3 0 R >>");
    object(&mut expected, 2, b"<< /Producer (Brulion) >>");
    object(
        &mut expected,
        3,
        b"<< /Type /Pages /Kids [4 0 R] /Count 1 >>",
    );
    object(
        &mut expected,
        4,
        b"<< /Type /Page /Parent 3 0 R /MediaBox [0 0 841.89 420.94] /Resources << /XObject << /Im0 6 0 R >> >> /Contents 5 0 R >>",
    );
    object(
        &mut expected,
        5,
        b"<< /Length 36 >>\nstream\nq 841.89 0 0 420.94 0 0 cm /Im0 Do Q\nendstream",
    );
    let mut image = format!(
        "<< /Type /XObject /Subtype /Image /Width 2 /Height 1 /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
        picture.len()
    )
    .into_bytes();
    image.extend_from_slice(&picture);
    image.extend_from_slice(b"\nendstream");
    object(&mut expected, 6, &image);
    let xref = expected.len();
    expected.extend_from_slice(b"xref\n0 7\n0000000000 65535 f \n");
    for o in offsets {
        expected.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    expected.extend_from_slice(
        format!("trailer\n<< /Size 7 /Root 1 0 R /Info 2 0 R >>\nstartxref\n{xref}\n%%EOF\n")
            .as_bytes(),
    );
    assert_eq!(pdf, expected);
}

#[test]
fn no_pdf_without_pictures() {
    assert!(scan_pdf::<Vec<u8>>(&[]).is_empty());
    assert!(scan_pdf(&[jpeg(10, 10), b"no jpeg".to_vec()]).is_empty());
    let (pages, count) = pages_of(&scan_pdf(&[jpeg(7, 9)]));
    assert_eq!(pages.len(), 1);
    assert_eq!(count, 1);
}

mod properties {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn any_bytes_are_safe(bytes in proptest::collection::vec(any::<u8>(), 0..64)) {
            let _ = jpeg_info(&bytes);
            let mut with_soi = vec![0xff, 0xd8];
            with_soi.extend(bytes);
            let _ = jpeg_info(&with_soi);
            let _ = scan_pdf(&[with_soi]);
        }
    }
}

#[test]
fn eight_pages_as_the_cs() {
    // `qt_scan.pdf` is what the C++ scanPdf() wrote for these eight pictures (sizes, gray, CMYK,
    // a picture of 2 × 1 and of 4000 × 3): the same bytes.
    let pictures: Vec<Vec<u8>> = [
        (2480, 3508, 3),
        (1000, 500, 1),
        (800, 800, 3),
        (10, 10, 4),
        (2, 1, 1),
        (1, 8, 3),
        (333, 777, 3),
        (4000, 3, 1),
    ]
    .iter()
    .enumerate()
    .map(|(i, &(w, h, c))| jpeg_with(w, h, c, 0xc0, "ąę".repeat(i).as_bytes()))
    .collect();
    assert_eq!(scan_pdf(&pictures), include_bytes!("qt_scan.pdf"));
}

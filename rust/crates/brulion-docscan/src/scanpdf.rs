//! Scanned pages as one PDF: each page a JPEG picture as it is (DCTDecode — no second
//! compression, the file as small as the pictures), on a page as large as A4's longer side allows
//! for its proportions. Written by hand (a catalogue, the pages, a content stream and a picture
//! each, the cross-reference table), so every byte is known — the same bytes as the C++ writes.

use crate::SizeF;

/// A page's longer side in a scan's PDF: A4's, 297 mm in points (1/72 inch).
pub const PDF_LONG_SIDE: f64 = 297.0 / 25.4 * 72.0;

/// What a JPEG file says of its picture (its frame header).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JpegInfo {
    pub width: i32,
    pub height: i32,
    /// 1 gray, 3 colour (YCbCr), 4 CMYK.
    pub components: i32,
}

fn be16(data: &[u8], at: usize) -> i32 {
    (i32::from(data[at]) << 8) | i32::from(data[at + 1])
}

/// A start-of-frame marker (SOF0 … SOF15; not DHT C4, JPG C8 or DAC CC).
fn is_frame(marker: u8) -> bool {
    (0xc0..=0xcf).contains(&marker) && marker != 0xc4 && marker != 0xc8 && marker != 0xcc
}

/// The frame header at `at` (its marker): the picture's size and components; `None` when it is
/// cut short or says nothing.
fn frame_at(jpeg: &[u8], at: usize) -> Option<JpegInfo> {
    if at + 10 > jpeg.len() {
        return None;
    }
    let info = JpegInfo {
        width: be16(jpeg, at + 7),
        height: be16(jpeg, at + 5),
        components: i32::from(jpeg[at + 9]),
    };
    (info.width > 0 && info.height > 0 && info.components > 0).then_some(info)
}

/// The picture's size and components from a JPEG's frame header (SOF0 … SOF15); `None` for what
/// is no JPEG, or one cut short before its frame.
pub fn jpeg_info(jpeg: &[u8]) -> Option<JpegInfo> {
    if jpeg.len() < 4 || jpeg[0] != 0xff || jpeg[1] != 0xd8 {
        return None;
    }
    let mut at = 2;
    while at + 4 <= jpeg.len() {
        if jpeg[at] != 0xff {
            return None;
        }
        let marker = jpeg[at + 1];
        let length = be16(jpeg, at + 2) as usize;
        if is_frame(marker) {
            return frame_at(jpeg, at);
        }
        at += 2 + length;
    }
    None
}

/// The size of a page for a picture of `width` × `height` (points): its longer side
/// [`PDF_LONG_SIDE`]; an empty size for no picture.
pub fn pdf_page_size(width: i32, height: i32) -> SizeF {
    if width <= 0 || height <= 0 {
        return SizeF::default();
    }
    let (w, h) = (f64::from(width), f64::from(height));
    if width >= height {
        SizeF::new(PDF_LONG_SIDE, PDF_LONG_SIDE * h / w)
    } else {
        SizeF::new(PDF_LONG_SIDE * w / h, PDF_LONG_SIDE)
    }
}

/// A number as PDF writes it: two decimals (a hundredth of a point), as
/// `QByteArray::number(v, 'f', 2)` writes it — an exact tie (x.125) away from zero, a zero never
/// negative.
pub(crate) fn number(v: f64) -> String {
    if v == 0.0 {
        return "0.00".to_owned();
    }
    // A tie at two decimals is a value of eighths (x.125, x.375, …): Rust rounds it to even, Qt
    // away from zero.
    let eighths = v * 8.0;
    let tie = v.is_finite()
        && eighths.fract() == 0.0
        && eighths.abs() < 9.0e15
        && (eighths as i64) % 2 != 0;
    if !tie {
        return format!("{v:.2}");
    }
    let exact = format!("{:.3}", v.abs()); // (exact: it ends in 5)
    let mut digits: Vec<u8> = exact[..exact.len() - 1].bytes().collect();
    // Add one hundredth to the digits (the point skipped), carrying.
    let mut i = digits.len();
    loop {
        if i == 0 {
            digits.insert(0, b'1');
            break;
        }
        i -= 1;
        match digits[i] {
            b'.' => continue,
            b'9' => digits[i] = b'0',
            d => {
                digits[i] = d + 1;
                break;
            }
        }
    }
    let text = String::from_utf8(digits).unwrap_or_default();
    if v < 0.0 { format!("-{text}") } else { text }
}

/// The PDF being written, with the offset of each object.
struct Writer {
    out: Vec<u8>,
    /// Object n at offsets[n − 1].
    offsets: Vec<usize>,
}

impl Writer {
    fn object(&mut self, n: usize, body: &[u8]) {
        if self.offsets.len() < n {
            self.offsets.resize(n, 0);
        }
        self.offsets[n - 1] = self.out.len();
        self.out
            .extend_from_slice(format!("{n} 0 obj\n").as_bytes());
        self.out.extend_from_slice(body);
        self.out.extend_from_slice(b"\nendobj\n");
    }

    fn stream(&mut self, n: usize, dictionary: &str, data: &[u8]) {
        let mut body = Vec::with_capacity(data.len() + 64);
        body.extend_from_slice(b"<< ");
        if !dictionary.is_empty() {
            body.extend_from_slice(dictionary.as_bytes());
            body.push(b' ');
        }
        body.extend_from_slice(format!("/Length {} >>\nstream\n", data.len()).as_bytes());
        body.extend_from_slice(data);
        body.extend_from_slice(b"\nendstream");
        self.object(n, &body);
    }

    fn finish(&mut self) {
        let xref = self.out.len();
        let size = self.offsets.len() + 1;
        let mut tail = format!("xref\n0 {size}\n0000000000 65535 f \n");
        for o in &self.offsets {
            tail.push_str(&format!("{o:010} 00000 n \n"));
        }
        tail.push_str(&format!(
            "trailer\n<< /Size {size} /Root 1 0 R /Info 2 0 R >>\n"
        ));
        tail.push_str(&format!("startxref\n{xref}\n%%EOF\n"));
        self.out.extend_from_slice(tail.as_bytes());
    }
}

/// The JPEG pictures `pages` (in order) as a PDF of as many pages; empty when there is none or one
/// is no JPEG ([`jpeg_info`]).
pub fn scan_pdf<P: AsRef<[u8]>>(pages: &[P]) -> Vec<u8> {
    let Some(infos) = pages
        .iter()
        .map(|p| jpeg_info(p.as_ref()))
        .collect::<Option<Vec<_>>>()
    else {
        return Vec::new();
    };
    if infos.is_empty() {
        return Vec::new();
    }
    // 1 the catalogue, 2 the information, 3 the page tree; then a page, its content and its
    // picture for each page.
    let mut w = Writer {
        out: b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec(),
        offsets: Vec::new(),
    };
    w.object(1, b"<< /Type /Catalog /Pages 3 0 R >>");
    w.object(2, b"<< /Producer (Brulion) >>");
    let kids: Vec<String> = (0..infos.len())
        .map(|i| format!("{} 0 R", 4 + 3 * i))
        .collect();
    w.object(
        3,
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            infos.len()
        )
        .as_bytes(),
    );
    for (i, info) in infos.iter().enumerate() {
        let size = pdf_page_size(info.width, info.height);
        let page = 4 + 3 * i;
        let (width, height) = (number(size.width), number(size.height));
        w.object(
            page,
            format!(
                "<< /Type /Page /Parent 3 0 R /MediaBox [0 0 {width} {height}] /Resources << /XObject << /Im0 {} 0 R >> >> /Contents {} 0 R >>",
                page + 2,
                page + 1
            )
            .as_bytes(),
        );
        let content = format!("q {width} 0 0 {height} 0 0 cm /Im0 Do Q");
        w.stream(page + 1, "", content.as_bytes());
        let space = match info.components {
            1 => "/DeviceGray",
            4 => "/DeviceCMYK",
            _ => "/DeviceRGB",
        };
        w.stream(
            page + 2,
            &format!(
                "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace {space} /BitsPerComponent 8 /Filter /DCTDecode",
                info.width, info.height
            ),
            pages[i].as_ref(),
        );
    }
    w.finish();
    w.out
}

#[cfg(test)]
mod tests {
    use super::number;

    #[test]
    fn numbers_as_qt_writes_them() {
        // QByteArray::number(v, 'f', 2), from the Qt oracle.
        let rows = [
            (0.125, "0.13"),
            (0.375, "0.38"),
            (0.625, "0.63"),
            (0.875, "0.88"),
            (2.5, "2.50"),
            (0.005, "0.01"),
            (1.005, "1.00"),
            (2.675, "2.67"),
            (-0.125, "-0.13"),
            (-0.001, "-0.00"),
            (420.9448818897638, "420.94"),
            (595.1757553290017, "595.18"),
            (1e20, "100000000000000000000.00"),
            (0.0, "0.00"),
            (-0.0, "0.00"),
            (9.995, "9.99"),
            (99.875, "99.88"),
            (999.995, "1000.00"),
            (9.875, "9.88"),
            (99.995, "100.00"),
        ];
        for (v, text) in rows {
            assert_eq!(number(v), text, "{v}");
        }
    }
}

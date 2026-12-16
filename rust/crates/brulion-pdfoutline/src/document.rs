//! The objects of a PDF file: its cross-reference tables (with /Prev and /XRefStm) and streams,
//! streams (Flate, PNG predictors) and the objects inside object streams; a broken or missing
//! table: the file scanned for "n g obj" (the last one of a number wins, as a viewer's repair
//! does). Every step bounded by the [`Limits`].

use std::collections::{HashMap, HashSet};

use brulion_io::zip::gunzip;
use brulion_qt::{bytes_to_i32, bytes_to_i64};

use crate::Limits;
use crate::object::{Dict, Object, get};
use crate::parser::{Parser, is_digit, is_space};

/// `data.indexOf(needle, from)`.
pub(crate) fn find(data: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from > data.len() || needle.is_empty() {
        return None;
    }
    data[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}

/// `data.lastIndexOf(needle)`.
pub(crate) fn rfind(data: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    data.windows(needle.len()).rposition(|w| w == needle)
}

/// Where an object is: at an offset of the file, or in an object stream (found by its number in
/// the stream's header).
#[derive(Debug, Clone, Copy)]
struct Location {
    offset: i64,
    stream: i32,
}

/// Objects being loaded at once, one inside another (an object in an object stream, its
/// /Length…): a file's chain of object streams each inside the next is cut there, not followed
/// down the stack.
const MAX_LOADING: usize = 32;

const NOWHERE: Location = Location {
    offset: -1,
    stream: 0,
};

/// /W of a cross-reference stream: the width of each field and of a row.
struct XrefWidths {
    w: [usize; 3],
    row: usize,
}

pub(crate) struct Document<'a> {
    data: &'a [u8],
    limits: Limits,
    xref: HashMap<i32, Location>,
    scanned: HashMap<i32, usize>,
    scanned_done: bool,
    cache: HashMap<i32, Object>,
    /// Stream object → its data's offset.
    streams: HashMap<i32, usize>,
    loading: HashSet<i32>,
    trailer: Object,
}

impl<'a> Document<'a> {
    pub fn new(data: &'a [u8], limits: &Limits) -> Self {
        let mut doc = Document {
            data,
            limits: limits.clone(),
            xref: HashMap::new(),
            scanned: HashMap::new(),
            scanned_done: false,
            cache: HashMap::new(),
            streams: HashMap::new(),
            loading: HashSet::new(),
            trailer: Object::Null,
        };
        doc.read_xref();
        doc
    }

    /// The trailer's dictionary (null when there is none).
    pub fn trailer(&self) -> Object {
        self.trailer.clone()
    }

    /// `o` with its references followed (a chain of them at most a few long); null when none.
    pub fn resolve(&mut self, o: &Object) -> Object {
        let mut current = o.clone();
        let mut depth = 0;
        loop {
            let Some(r) = current.reference() else {
                return current;
            };
            if depth > 8 {
                return Object::Null;
            }
            current = self.object_number(r.num);
            depth += 1;
        }
    }

    pub fn object_number(&mut self, num: i32) -> Object {
        if let Some(o) = self.cache.get(&num) {
            return o.clone();
        }
        if self.cache.len() >= self.limits.max_objects
            || self.loading.len() >= MAX_LOADING
            || self.loading.contains(&num)
        {
            return Object::Null;
        }
        self.loading.insert(num);
        let o = self.load(num);
        self.loading.remove(&num);
        self.cache.insert(num, o.clone());
        o
    }

    fn load(&mut self, num: i32) -> Object {
        let at = self.xref.get(&num).copied().unwrap_or(NOWHERE);
        if at.stream > 0 {
            return self.object_from_stream(at.stream, num);
        }
        if at.offset >= 0
            && let Some(o) = self.object_at(at.offset, num)
        {
            return o;
        }
        // The table is wrong (or there is none): the file's own "n g obj".
        self.scan_once();
        if let Some(&offset) = self.scanned.get(&num)
            && i64::try_from(offset).ok() != Some(at.offset)
            && let Some(o) = self.object_at(offset as i64, num)
        {
            return o;
        }
        Object::Null
    }

    /// The object "num g obj …" at `offset` (`None` when that is not there); a stream's data
    /// offset remembered for [`Self::stream_data`].
    fn object_at(&mut self, offset: i64, num: i32) -> Option<Object> {
        let mut p = Parser::new(self.data, offset);
        if bytes_to_i32(p.word(false)) != Some(num) {
            return None;
        }
        p.word(false); // the generation
        if p.word(false) != b"obj" {
            return None;
        }
        let o = p.object(0);
        if let Some(object) = &o
            && object.dict().is_some()
            && p.word(true) == b"stream"
        {
            p.word(false);
            let start = self.after_eol(p.pos());
            self.streams.insert(num, start);
        }
        o
    }

    /// `at` past one end of line (CR LF, LF or CR).
    fn after_eol(&self, mut at: usize) -> usize {
        if self.data.get(at) == Some(&b'\r') {
            at += 1;
        }
        if self.data.get(at) == Some(&b'\n') {
            at += 1;
        }
        at
    }

    fn scan_once(&mut self) {
        if self.scanned_done {
            return;
        }
        self.scanned_done = true;
        // "n g obj" at the start of a line (or the file): the last one of a number wins.
        let mut from = find(self.data, b"obj", 0);
        while let Some(at) = from {
            if self.scanned.len() > self.limits.max_objects {
                break;
            }
            if let Some((num, start)) = self.object_header_before(at) {
                self.scanned.insert(num, start);
            }
            from = find(self.data, b"obj", at + 3);
        }
        if self.trailer.dict().is_none() {
            self.scan_trailer();
        }
    }

    /// Back from the "obj" at `at` over "num gen ": the number and where it starts.
    fn object_header_before(&self, at: usize) -> Option<(i32, usize)> {
        let back = |mut s: isize, what: fn(u8) -> bool| {
            while s >= 0 && what(self.data[s as usize]) {
                s -= 1;
            }
            s
        };
        // spaces, the generation, spaces
        let mut s = back(at as isize - 1, is_space);
        s = back(s, is_digit);
        s = back(s, is_space);
        let num_end = s + 1;
        s = back(s, is_digit);
        let num = bytes_to_i32(&self.data[(s + 1) as usize..num_end as usize])?;
        (s < 0 || is_space(self.data[s as usize])).then_some((num, (s + 1) as usize))
    }

    fn scan_trailer(&mut self) {
        if let Some(at) = rfind(self.data, b"trailer") {
            let mut p = Parser::new(self.data, at as i64 + 7);
            if let Some(o) = p.object(0)
                && o.dict().is_some()
            {
                self.trailer = o;
            }
        }
    }

    /// The decoded data of stream object `num` (its /Filter FlateDecode or none, a PNG
    /// predictor); `None` when it cannot be read.
    pub fn stream_data(&mut self, num: i32) -> Option<Vec<u8>> {
        let o = self.object_number(num);
        let d = o.dict()?;
        let start = *self.streams.get(&num)?;
        let length = self.stream_length(d, start)?;
        let filter = self.resolve(&get(Some(d), "Filter"));
        let raw = self.decoded(&self.data[start..start + length], &filter)?;
        let parms = self.resolve(&get(Some(d), "DecodeParms"));
        Some(unpredicted(raw, parms.dict()))
    }

    /// A stream's length: its /Length, else up to "endstream" (`None`: neither fits the file).
    fn stream_length(&mut self, d: &Dict, start: usize) -> Option<usize> {
        let length = self
            .resolve(&get(Some(d), "Length"))
            .number()
            .map_or(-1, |n| n as i64);
        if let Ok(length) = usize::try_from(length)
            && start
                .checked_add(length)
                .is_some_and(|end| end <= self.data.len())
        {
            return Some(length);
        }
        find(self.data, b"endstream", start).map(|end| end - start)
    }

    /// `raw` through `filter` (none, or FlateDecode alone); `None` for any other filter.
    fn decoded(&self, raw: &[u8], filter: &Object) -> Option<Vec<u8>> {
        let mut f = filter.name();
        if let Some(list) = filter.array()
            && list.len() == 1
        {
            f = list[0].name();
        }
        if f == Some(b"FlateDecode".as_slice()) {
            return gunzip(raw, self.limits.max_stream_bytes);
        }
        filter.is_null().then(|| raw.to_vec())
    }

    fn object_from_stream(&mut self, stream: i32, num: i32) -> Object {
        let data = self.stream_data(stream);
        let o = self.object_number(stream);
        let (Some(data), Some(d)) = (data, o.dict()) else {
            return Object::Null;
        };
        let count = get(Some(d), "N").number().unwrap_or(0.0) as i32;
        let Some(at) = offset_in_object_stream(&data, count, num) else {
            return Object::Null;
        };
        let first = get(Some(d), "First").number().unwrap_or(0.0) as i64;
        Parser::new(&data, first.saturating_add(at))
            .object(0)
            .unwrap_or_default()
    }

    fn read_xref(&mut self) {
        let tail = self.data.len().saturating_sub(1024);
        let mut seen: HashSet<i64> = HashSet::new();
        if let Some(at) = rfind(self.data, b"startxref")
            && at >= tail
        {
            let mut p = Parser::new(self.data, at as i64 + 9);
            let mut offset = bytes_to_i64(p.word(false));
            while let Some(off) = offset
                && off >= 0
                && (off as u64) < self.data.len() as u64
                && !seen.contains(&off)
                && seen.len() < 64
            {
                seen.insert(off);
                offset = self.read_section(off);
            }
        }
        if self.trailer.dict().is_none() {
            self.scan_once();
        }
    }

    /// The table or stream at `offset` into the cross-reference (entries already known stay:
    /// newer first); its /Prev (`None`: none or unreadable).
    fn read_section(&mut self, offset: i64) -> Option<i64> {
        let mut p = Parser::new(self.data, offset);
        let read = if p.word(true) == b"xref" {
            self.table_section(&mut p)
        } else {
            self.read_stream_at(offset)
        }?;
        if self.trailer.dict().is_none() {
            self.trailer = read.clone();
        }
        get(read.dict(), "Prev").number().map(|prev| prev as i64)
    }

    /// A classic table and its trailer (whose /XRefStm, a hybrid file's stream, is read too).
    fn table_section(&mut self, p: &mut Parser<'_>) -> Option<Object> {
        p.word(false);
        if !self.read_table(p) || p.word(false) != b"trailer" {
            return None;
        }
        let t = p.object(0)?;
        t.dict()?;
        if let Some(stm) = get(t.dict(), "XRefStm").number() {
            self.read_stream_at(stm as i64);
        }
        Some(t)
    }

    fn read_table(&mut self, p: &mut Parser<'_>) -> bool {
        loop {
            let Some(start) = bytes_to_i32(p.word(true)) else {
                return true; // "trailer"
            };
            p.word(false);
            let Some(count) = bytes_to_i32(p.word(false)) else {
                return false;
            };
            if count < 0
                || count as usize > self.limits.max_objects
                || !self.read_table_rows(p, start, count)
            {
                return false;
            }
        }
    }

    /// `count` rows "offset generation n|f" of a table section from object `start` on.
    fn read_table_rows(&mut self, p: &mut Parser<'_>, start: i32, count: i32) -> bool {
        for i in 0..count {
            let offset = bytes_to_i64(p.word(false));
            p.word(false); // generation
            let kind = p.word(false);
            let Some(offset) = offset else {
                return false;
            };
            let num = start.wrapping_add(i);
            if kind == b"n"
                && !self.xref.contains_key(&num)
                && self.xref.len() < self.limits.max_objects
            {
                self.xref.insert(num, Location { offset, stream: 0 });
            }
        }
        true
    }

    /// The cross-reference stream at `offset`: its entries into the cross-reference, its
    /// dictionary.
    fn read_stream_at(&mut self, offset: i64) -> Option<Object> {
        let (num, o) = self.xref_stream_object(offset)?;
        let data = self.stream_data(num);
        let widths = xref_widths(o.dict());
        let (data, widths) = (data?, widths?);
        let index = xref_index(o.dict());
        // At most the limits' objects of rows (a few kilobytes of Flate unpack to millions).
        let mut rows = 0;
        let mut at = 0;
        'pairs: for &[first, count] in index.as_chunks::<2>().0 {
            let mut i = 0;
            while i < count && at + widths.row <= data.len() {
                if rows >= self.limits.max_objects || self.xref.len() >= self.limits.max_objects {
                    break 'pairs;
                }
                self.add_xref_row(first.wrapping_add(i), &data, at, &widths);
                rows += 1;
                i += 1;
                at += widths.row;
            }
        }
        Some(o)
    }

    /// The object at `offset` when it is a cross-reference stream (/Type /XRef): its number and
    /// dictionary, cached.
    fn xref_stream_object(&mut self, offset: i64) -> Option<(i32, Object)> {
        let num = bytes_to_i32(Parser::new(self.data, offset).word(true))?;
        let o = self.object_at(offset, num)?;
        let kind = get(o.dict(), "Type");
        if kind.name() != Some(b"XRef".as_slice()) {
            return None;
        }
        self.cache.insert(num, o.clone());
        Some((num, o))
    }

    /// The row of object `n` at `at` into the cross-reference (an entry already known stays:
    /// newer first).
    fn add_xref_row(&mut self, n: i32, data: &[u8], at: usize, w: &XrefWidths) {
        let kind = xref_field(data, at, w, 0, 1);
        if self.xref.contains_key(&n) {
            return;
        }
        match kind {
            1 => {
                self.xref.insert(
                    n,
                    Location {
                        offset: xref_field(data, at, w, 1, 0),
                        stream: 0,
                    },
                );
            }
            2 => {
                self.xref.insert(
                    n,
                    Location {
                        offset: -1,
                        stream: xref_field(data, at, w, 1, 0) as i32,
                    },
                );
            }
            _ => {}
        }
    }
}

/// Where object `num` starts among the `count` objects of an object stream's `data` (its header
/// of "number offset" pairs; `None`: not there).
fn offset_in_object_stream(data: &[u8], count: i32, num: i32) -> Option<i64> {
    let mut header = Parser::new(data, 0);
    for _ in 0..count.max(0) {
        let n = bytes_to_i32(header.word(false));
        let at = bytes_to_i64(header.word(false));
        let (Some(n), Some(at)) = (n, at) else {
            return None;
        };
        if n == num {
            return Some(at);
        }
    }
    None
}

/// /W of a cross-reference stream (each field 0…8 bytes); `None` when it is none.
fn xref_widths(d: Option<&Dict>) -> Option<XrefWidths> {
    let w = get(d, "W");
    let w = w.array().filter(|w| w.len() == 3)?;
    let mut out = XrefWidths { w: [0; 3], row: 0 };
    for (i, item) in w.iter().enumerate() {
        out.w[i] = (item.number().unwrap_or(0.0) as i32).clamp(0, 8) as usize;
        out.row += out.w[i];
    }
    (out.row > 0).then_some(out)
}

/// /Index of a cross-reference stream: pairs of first number and count (default: 0 and /Size).
fn xref_index(d: Option<&Dict>) -> Vec<i32> {
    let index = get(d, "Index");
    match index.array() {
        None => vec![0, get(d, "Size").number().unwrap_or(0.0) as i32],
        Some(items) => items
            .iter()
            .map(|v| v.number().unwrap_or(0.0) as i32)
            .collect(),
    }
}

/// Field `which` of the row at `at` (big-endian; a field of no bytes: `fallback`).
fn xref_field(data: &[u8], at: usize, w: &XrefWidths, which: usize, fallback: i64) -> i64 {
    if w.w[which] == 0 {
        return fallback;
    }
    let from = at + w.w[..which].iter().sum::<usize>();
    data[from..from + w.w[which]]
        .iter()
        .fold(0i64, |v, &b| (v << 8) | i64::from(b))
}

/// `data` without its PNG predictor (/Predictor 10…15, /Columns).
fn unpredicted(data: Vec<u8>, parms: Option<&Dict>) -> Vec<u8> {
    let predictor = get(parms, "Predictor").number().unwrap_or(1.0) as i32;
    if predictor < 10 {
        return data;
    }
    let columns = (get(parms, "Columns").number().unwrap_or(1.0) as i32).clamp(1, 1 << 16) as usize;
    let mut out = Vec::with_capacity(data.len());
    let mut above = vec![0u8; columns];
    let mut row = vec![0u8; columns];
    let mut at = 0;
    while at < data.len() {
        row.fill(0);
        if let Some(rest) = data.get(at + 1..) {
            let n = rest.len().min(columns);
            row[..n].copy_from_slice(&rest[..n]);
        }
        unpredict_row(&mut row, &above, data[at]);
        out.extend_from_slice(&row);
        std::mem::swap(&mut above, &mut row);
        at += columns + 1;
    }
    out
}

/// One row of PNG filter `kind` (0 None, 1 Sub, 2 Up, 3 Average, 4 Paeth) back to its bytes.
#[allow(clippy::needless_range_loop)] // (the row, the one above it and the left neighbour)
fn unpredict_row(row: &mut [u8], above: &[u8], kind: u8) {
    for i in 0..row.len() {
        let left = if i > 0 { i32::from(row[i - 1]) } else { 0 };
        let up_left = if i > 0 { i32::from(above[i - 1]) } else { 0 };
        let predicted = match kind {
            1 => left,
            2 => i32::from(above[i]),
            3 => (left + i32::from(above[i])) / 2,
            4 => paeth(left, i32::from(above[i]), up_left),
            _ => 0,
        };
        row[i] = row[i].wrapping_add(predicted as u8);
    }
}

fn paeth(left: i32, up: i32, up_left: i32) -> i32 {
    let p = left + up - up_left;
    let (pa, pb, pc) = ((p - left).abs(), (p - up).abs(), (p - up_left).abs());
    if pa <= pb && pa <= pc {
        left
    } else if pb <= pc {
        up
    } else {
        up_left
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zlib_stored(data: &[u8]) -> Vec<u8> {
        // A zlib stream of stored blocks (no compressor in the library's own dependencies).
        let mut out = vec![0x78, 0x01];
        let chunks: Vec<&[u8]> = data.chunks(0xffff).collect();
        for (i, chunk) in chunks.iter().enumerate() {
            out.push(u8::from(i + 1 == chunks.len()));
            let len = chunk.len() as u16;
            out.extend(len.to_le_bytes());
            out.extend((!len).to_le_bytes());
            out.extend_from_slice(chunk);
        }
        if chunks.is_empty() {
            out.extend([1, 0, 0, 0xff, 0xff]);
        }
        let (mut a, mut b) = (1u32, 0u32);
        for &x in data {
            a = (a + u32::from(x)) % 65521;
            b = (b + a) % 65521;
        }
        out.extend(((b << 16) | a).to_be_bytes());
        out
    }

    /// A cross-reference stream of more one-byte rows than the limits' objects: no more entries
    /// than those (it was one per row).
    #[test]
    fn rows_of_a_cross_reference_stream_stay_within_the_limits() {
        let packed = zlib_stored(&vec![1u8; 100_000]);
        let mut pdf = format!(
            "%PDF-1.5\n5 0 obj\n<< /Type /XRef /Size 2147483647 /Index [0 2147483647] /W [1 0 0] /Filter /FlateDecode /Length {} >>\nstream\n",
            packed.len()
        )
        .into_bytes();
        pdf.extend(&packed);
        pdf.extend(b"\nendstream\nendobj\nstartxref\n9\n%%EOF\n");
        let limits = Limits {
            max_objects: 500,
            ..Limits::default()
        };
        let doc = Document::new(&pdf, &limits);
        assert_eq!(doc.xref.len(), 500);
    }

    /// The same for a classic table's rows.
    #[test]
    fn rows_of_a_table_stay_within_the_limits() {
        // Four sections of 250 rows (each within the limits on its own).
        let mut pdf = b"%PDF-1.4\nxref\n".to_vec();
        for section in 0..4 {
            pdf.extend(format!("{} 250\n", section * 250).into_bytes());
            for _ in 0..250 {
                pdf.extend(b"0000000009 00000 n \n");
            }
        }
        pdf.extend(b"trailer\n<< /Size 1000 >>\nstartxref\n9\n%%EOF\n");
        let limits = Limits {
            max_objects: 500,
            ..Limits::default()
        };
        let doc = Document::new(&pdf, &limits);
        assert_eq!(doc.xref.len(), 500);
        assert!(doc.trailer.dict().is_some());
    }

    /// "obj" at the file's first byte: no header before it, no panic going back past offset 0.
    #[test]
    fn an_object_header_before_offset_zero() {
        for (data, at, want) in [
            (&b"obj"[..], 0, None),
            (b"1 0 obj", 4, Some((1, 0))),
            (b"0 obj", 2, None),
            (b" 7 0 obj", 5, Some((7, 1))),
            (b"x7 0 obj", 5, None),
        ] {
            let doc = Document::new(data, &Limits::default());
            assert_eq!(doc.object_header_before(at), want, "{data:?}");
        }
    }

    fn parms(predictor: i32, columns: i64) -> Dict {
        let mut d = Dict::new();
        d.insert(b"Predictor".to_vec(), Object::Number(f64::from(predictor)));
        d.insert(b"Columns".to_vec(), Object::Number(columns as f64));
        d
    }

    /// PNG predictors over data shorter than a row, wide columns and filter bytes of no PNG
    /// filter: the output a row per (columns + 1) bytes, never more.
    #[test]
    fn unpredicted_is_bounded_by_its_rows() {
        for predictor in [1, 2, 10, 11, 12, 13, 14, 15, 99] {
            for columns in [-5, 0, 1, 7, 65536, 1 << 40] {
                for data in [&[][..], &[2][..], &[4, 9, 9][..], &[255; 100][..]] {
                    let p = parms(predictor, columns);
                    let out = unpredicted(data.to_vec(), Some(&p));
                    if predictor < 10 {
                        assert_eq!(out, data);
                        continue;
                    }
                    let columns = columns.clamp(1, 1 << 16) as usize;
                    assert_eq!(out.len(), data.len().div_ceil(columns + 1) * columns);
                }
            }
        }
        // Up (2) over two rows; an unknown filter (7) as None.
        let p = parms(12, 2);
        assert_eq!(unpredicted(vec![0, 1, 2, 2, 1, 1], Some(&p)), [1, 2, 2, 3]);
        assert_eq!(unpredicted(vec![7, 1, 2, 7, 5], Some(&p)), [1, 2, 5, 0]);
    }

    #[test]
    fn xref_widths_and_fields() {
        let w = |items: &[f64]| {
            let mut d = Dict::new();
            let array = items.iter().map(|&n| Object::Number(n)).collect();
            d.insert(b"W".to_vec(), Object::Array(std::rc::Rc::new(array)));
            xref_widths(Some(&d)).map(|w| (w.w, w.row))
        };
        assert_eq!(w(&[8.0, 8.0, 8.0]), Some(([8, 8, 8], 24)));
        assert_eq!(w(&[99.0, -1.0, 1e30]), Some(([8, 0, 8], 16)));
        assert_eq!(w(&[0.0, 0.0, 0.0]), None);
        assert_eq!(w(&[1.0, 4.0]), None);
        let widths = XrefWidths {
            w: [8, 8, 8],
            row: 24,
        };
        let row = [0xffu8; 24];
        assert_eq!(xref_field(&row, 0, &widths, 2, 0), -1);
        let widths = XrefWidths {
            w: [0, 2, 0],
            row: 2,
        };
        assert_eq!(xref_field(&[1, 2], 0, &widths, 0, 1), 1);
        assert_eq!(xref_field(&[1, 2], 0, &widths, 1, 0), 0x102);
    }

    #[test]
    fn offsets_in_object_streams_out_of_range() {
        let data = b"1 -5 2 99999999999999999999 3 9223372036854775807 ";
        assert_eq!(offset_in_object_stream(data, 3, 1), Some(-5));
        assert_eq!(offset_in_object_stream(data, 3, 2), None);
        assert_eq!(offset_in_object_stream(data, i32::MAX, 9), None);
        assert_eq!(offset_in_object_stream(data, -5, 1), None);
    }
}

//! A minimal read-only reader of SQLite database files (<https://www.sqlite.org/fileformat2.html>)
//! for the Apple Notes import (NoteStore.sqlite): the schema (sqlite_master), and full scans of
//! table B-trees with their records, overflow pages and a write-ahead log (the "-wal" file next to
//! the database, whose committed frames replace pages of the main file). No SQL, no indexes, no
//! writes, no C library (docs/RUST.md "What replaces what"). The input is hostile: every page
//! number, offset and length is checked, cycles and depths are bounded, and a damaged file gives
//! an error or fewer rows — never a crash (`sqlitereader.cpp`, `sqlitereader_p.h`).

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use brulion_markdown::value::qt_number;
use brulion_qt::{eq_ignoring_case, from_utf8, string_to_i64, to_double};
use brulion_text::{TextEncoding, decode_text_as};
use brulion_tr::tr;
use regex::Regex;

/// Bounds: the largest record read (bytes)…
pub const MAX_RECORD_BYTES: i64 = 64 * 1024 * 1024;
/// … and the deepest B-tree.
pub const MAX_TREE_DEPTH: usize = 40;

/// A value of a row — what the C++'s `QVariant` held: NULL as invalid, integers as `qint64`, reals
/// as `double`, texts as `QString`, blobs as `QByteArray`.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum SqlValue {
    #[default]
    Null,
    Int(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl SqlValue {
    /// `QVariant::isValid()`.
    pub fn is_valid(&self) -> bool {
        !matches!(self, SqlValue::Null)
    }

    /// `QVariant::toLongLong()`.
    pub fn to_i64(&self) -> i64 {
        match self {
            SqlValue::Null => 0,
            SqlValue::Int(i) => *i,
            SqlValue::Real(d) => d.round() as i64,
            SqlValue::Text(s) => string_to_i64(s).unwrap_or(0),
            SqlValue::Blob(b) => string_to_i64(&from_utf8(b)).unwrap_or(0),
        }
    }

    /// `QVariant::toDouble()`.
    pub fn to_f64(&self) -> f64 {
        match self {
            SqlValue::Null => 0.0,
            SqlValue::Int(i) => *i as f64,
            SqlValue::Real(d) => *d,
            SqlValue::Text(s) => to_double(s).unwrap_or(0.0),
            SqlValue::Blob(b) => to_double(&from_utf8(b)).unwrap_or(0.0),
        }
    }

    /// `QVariant::toString()`.
    pub fn to_text(&self) -> String {
        match self {
            SqlValue::Null => String::new(),
            SqlValue::Int(i) => i.to_string(),
            SqlValue::Real(d) => qt_number(*d),
            SqlValue::Text(s) => s.clone(),
            SqlValue::Blob(b) => from_utf8(b),
        }
    }

    /// `QVariant::toByteArray()`.
    pub fn to_bytes(&self) -> Vec<u8> {
        match self {
            SqlValue::Null => Vec::new(),
            SqlValue::Int(i) => i.to_string().into_bytes(),
            SqlValue::Real(d) => qt_number(*d).into_bytes(),
            SqlValue::Text(s) => s.clone().into_bytes(),
            SqlValue::Blob(b) => b.clone(),
        }
    }
}

/// A table of the schema.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SqlTable {
    pub name: String,
    pub root_page: u32,
    pub columns: Vec<String>,
    /// The INTEGER PRIMARY KEY column (its value is the rowid), -1: none.
    pub rowid_column: i32,
}

fn be32(d: &[u8], at: usize) -> u32 {
    match d.get(at..at.wrapping_add(4)) {
        Some(b) => u32::from_be_bytes([b[0], b[1], b[2], b[3]]),
        None => 0,
    }
}

fn be16(d: &[u8], at: usize) -> u32 {
    match d.get(at..at.wrapping_add(2)) {
        Some(b) => (u32::from(b[0]) << 8) | u32::from(b[1]),
        None => 0,
    }
}

/// A SQLite varint (1–9 bytes, big-endian, 7 bits each but the ninth byte's 8): (its value, the
/// bytes used), `None` when it runs past the end.
fn varint(d: &[u8], at: usize) -> Option<(u64, usize)> {
    let mut v: u64 = 0;
    for i in 0..9 {
        let b = *d.get(at.checked_add(i)?)?;
        if i == 8 {
            v = (v << 8) | u64::from(b);
            return Some((v, 9));
        }
        v = (v << 7) | u64::from(b & 0x7F);
        if b & 0x80 == 0 {
            return Some((v, i + 1));
        }
    }
    None
}

fn decode_text(bytes: &[u8], encoding: i32) -> String {
    match encoding {
        2 => decode_text_as(bytes, TextEncoding::Utf16Le),
        3 => decode_text_as(bytes, TextEncoding::Utf16Be),
        _ => from_utf8(bytes),
    }
}

/// WAL checksum over `data` (multiples of 8 bytes), continuing s0/s1.
fn wal_checksum(data: &[u8], big_endian: bool, s0: &mut u32, s1: &mut u32) {
    for chunk in data.chunks_exact(8) {
        let word = |b: &[u8]| {
            let bytes = [b[0], b[1], b[2], b[3]];
            if big_endian {
                u32::from_be_bytes(bytes)
            } else {
                u32::from_le_bytes(bytes)
            }
        };
        let (x0, x1) = (word(&chunk[..4]), word(&chunk[4..]));
        *s0 = s0.wrapping_add(x0).wrapping_add(*s1);
        *s1 = s1.wrapping_add(x1).wrapping_add(*s0);
    }
}

/// Decode one record (<https://www.sqlite.org/fileformat2.html#record_format>) into `values`
/// (`wanted`: indexes to decode, empty = all). False when the header is malformed.
pub fn decode_sqlite_record(
    payload: &[u8],
    text_encoding: i32,
    column_count: usize,
    wanted: &[usize],
    values: &mut Vec<SqlValue>,
) -> bool {
    values.clear();
    values.resize(column_count, SqlValue::Null);
    let Some((header_size, n)) = varint(payload, 0) else {
        return false;
    };
    if header_size > payload.len() as u64 || header_size < n as u64 {
        return false;
    }
    let header_size = header_size as usize;
    let mut pos = n;
    let mut body = header_size;
    let mut col = 0usize;
    while pos < header_size {
        let Some((kind, n)) = varint(payload, pos) else {
            return false;
        };
        pos += n;
        let size: usize = match kind {
            0 | 8 | 9 => 0,
            1 => 1,
            2 => 2,
            3 => 3,
            4 => 4,
            5 => 6,
            6 | 7 => 8,
            // Reserved.
            10 | 11 => return false,
            _ => {
                if kind > (MAX_RECORD_BYTES as u64) * 2 + 13 {
                    return false;
                }
                ((kind - if kind % 2 == 1 { 13 } else { 12 }) / 2) as usize
            }
        };
        if body + size > payload.len() {
            return false;
        }
        let want = col < column_count && (wanted.is_empty() || wanted.contains(&col));
        if want {
            let bytes = &payload[body..body + size];
            let v = match kind {
                1..=6 => {
                    let mut i = i64::from(bytes[0] as i8);
                    for &b in &bytes[1..] {
                        i = (i << 8) | i64::from(b);
                    }
                    SqlValue::Int(i)
                }
                7 => {
                    let bits = bytes.iter().fold(0u64, |v, &b| (v << 8) | u64::from(b));
                    SqlValue::Real(f64::from_bits(bits))
                }
                8 => SqlValue::Int(0),
                9 => SqlValue::Int(1),
                k if k >= 12 && k % 2 == 0 => SqlValue::Blob(bytes.to_vec()),
                k if k >= 13 => SqlValue::Text(decode_text(bytes, text_encoding)),
                _ => SqlValue::Null,
            };
            if col < column_count {
                values[col] = v;
            }
        }
        body += size;
        col += 1;
    }
    true
}

/// The column names of a CREATE TABLE statement, and which one is the INTEGER PRIMARY KEY (-1:
/// none).
pub fn sqlite_columns(create_sql: &str) -> (Vec<String>, i32) {
    static CONSTRAINT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)^(?:CONSTRAINT|PRIMARY[ \t\n\x0B\x0C\r]+KEY|UNIQUE|CHECK|FOREIGN[ \t\n\x0B\x0C\r]+KEY)\b",
        )
        .expect("valid pattern")
    });
    static ROWID_TYPE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)^[^ \t\n\x0B\x0C\r]+[ \t\n\x0B\x0C\r]+INTEGER[ \t\n\x0B\x0C\r]+PRIMARY[ \t\n\x0B\x0C\r]+KEY\b",
        )
        .expect("valid pattern")
    });
    let mut rowid_column = -1;
    let (Some(open), Some(close)) = (create_sql.find('('), create_sql.rfind(')')) else {
        return (Vec::new(), rowid_column);
    };
    if close <= open {
        return (Vec::new(), rowid_column);
    }
    let inner = &create_sql[open + 1..close];
    // Split at top-level commas (types like DECIMAL(10,2), quoted names).
    let mut parts: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for c in inner.chars() {
        if let Some(q) = quote {
            current.push(c);
            if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' | '`' => quote = Some(c),
            '[' => quote = Some(']'),
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(current.trim().to_owned());
                current.clear();
                continue;
            }
            _ => {}
        }
        current.push(c);
    }
    if !current.trim().is_empty() {
        parts.push(current.trim().to_owned());
    }
    let mut columns: Vec<String> = Vec::new();
    for part in &parts {
        if CONSTRAINT.is_match(part) {
            continue;
        }
        let first = part.chars().next();
        let name = if let Some(f) = first.filter(|&f| matches!(f, '"' | '`' | '[')) {
            let end = if f == '[' { ']' } else { f };
            let rest = &part[f.len_utf8()..];
            match rest.find(end) {
                Some(e) => rest[..e].to_owned(),
                None => rest.to_owned(),
            }
        } else {
            part.split(|c: char| matches!(c, ' ' | '\t' | '\n' | '\x0B' | '\x0C' | '\r'))
                .next()
                .unwrap_or("")
                .to_owned()
        };
        if ROWID_TYPE.is_match(part) && rowid_column < 0 {
            rowid_column = columns.len() as i32;
        }
        columns.push(name);
    }
    (columns, rowid_column)
}

/// A database opened for reading.
#[derive(Debug, Clone, Default)]
pub struct SqliteReader {
    data: Vec<u8>,
    wal: Vec<u8>,
    /// Page → offset of its data in the log.
    wal_pages: HashMap<u32, usize>,
    page_size: u32,
    usable: u32,
    page_count: u32,
    /// 1 UTF-8, 2 UTF-16le, 3 UTF-16be.
    text_encoding: i32,
    wal_frames: i32,
    tables: Vec<SqlTable>,
}

impl SqliteReader {
    /// Open `database` (and its write-ahead log `wal`, may be empty). `Err` with the message when
    /// the data is no SQLite database or its first page is damaged.
    pub fn open(database: Vec<u8>, wal: &[u8]) -> Result<SqliteReader, String> {
        if database.len() < 512 || !database.starts_with(b"SQLite format 3\0") {
            return Err(tr!("IoMessages", "The file is no SQLite database."));
        }
        let mut r = SqliteReader {
            data: database,
            text_encoding: 1,
            ..SqliteReader::default()
        };
        let mut page_size = be16(&r.data, 16);
        if page_size == 1 {
            page_size = 65536;
        }
        if !(512..=65536).contains(&page_size) || !page_size.is_power_of_two() {
            return Err(tr!("IoMessages", "The database is damaged (page size)."));
        }
        r.page_size = page_size;
        let reserved = u32::from(r.data[20]);
        r.usable = page_size - reserved;
        if r.usable < 480 {
            return Err(tr!("IoMessages", "The database is damaged (page size)."));
        }
        r.text_encoding = be32(&r.data, 56) as i32;
        if !(1..=3).contains(&r.text_encoding) {
            r.text_encoding = 1;
        }
        r.page_count = (r.data.len() / page_size as usize) as u32;
        if !wal.is_empty() {
            r.apply_wal(wal);
        }
        r.read_schema()?;
        Ok(r)
    }

    fn apply_wal(&mut self, wal: &[u8]) {
        // Header: magic, version, page size, checkpoint, salt1, salt2, checksum1, checksum2.
        let magic = be32(wal, 0);
        if wal.len() < 32
            || (magic != 0x377f_0682 && magic != 0x377f_0683)
            || be32(wal, 8) != self.page_size
        {
            return;
        }
        let big_endian = magic == 0x377f_0683;
        let (mut s0, mut s1) = (0u32, 0u32);
        wal_checksum(&wal[..24], big_endian, &mut s0, &mut s1);
        if s0 != be32(wal, 24) || s1 != be32(wal, 28) {
            return;
        }
        let (salt1, salt2) = (be32(wal, 16), be32(wal, 20));
        let mut pending: HashMap<u32, usize> = HashMap::new();
        let mut committed_pages: u32 = 0;
        let page = self.page_size as usize;
        let frame_size = 24 + page;
        let mut at = 32usize;
        while at + frame_size <= wal.len() {
            let page_number = be32(wal, at);
            let commit = be32(wal, at + 4);
            if be32(wal, at + 8) != salt1 || be32(wal, at + 12) != salt2 || page_number == 0 {
                break;
            }
            wal_checksum(&wal[at..at + 8], big_endian, &mut s0, &mut s1);
            wal_checksum(&wal[at + 24..at + 24 + page], big_endian, &mut s0, &mut s1);
            if s0 != be32(wal, at + 16) || s1 != be32(wal, at + 20) {
                break;
            }
            pending.insert(page_number, at + 24);
            self.wal_frames += 1;
            if commit != 0 {
                // A transaction ends: its pages count.
                self.wal_pages.extend(pending.drain());
                committed_pages = commit;
            }
            at += frame_size;
        }
        // An unfinished transaction is not applied.
        self.wal_frames -= pending.len() as i32;
        if !self.wal_pages.is_empty() {
            self.wal = wal.to_vec();
            if committed_pages > 0 {
                self.page_count = committed_pages;
            }
        }
    }

    /// The bytes of page `number` (1-based), from the log when it has the page, else the file;
    /// `None` when out of range.
    fn page(&self, number: u32) -> Option<&[u8]> {
        if number == 0 || number > self.page_count {
            return None;
        }
        let size = self.page_size as usize;
        if let Some(&at) = self.wal_pages.get(&number) {
            return self.wal.get(at..at + size);
        }
        let at = (number as usize - 1) * size;
        self.data.get(at..at + size)
    }

    /// The payload of the table leaf cell at `cell` of `pg`: (rowid, payload), `None` when it is
    /// damaged.
    fn read_payload(&self, pg: &[u8], mut cell: usize) -> Option<(i64, Vec<u8>)> {
        let (size, n) = varint(pg, cell)?;
        cell += n;
        let (id, n) = varint(pg, cell)?;
        cell += n;
        let rowid = id as i64;
        if size > MAX_RECORD_BYTES as u64 {
            return None;
        }
        let size = size as i64;
        let u = i64::from(self.usable);
        let x = u - 35;
        let mut local = size;
        if local > x {
            let m = ((u - 12) * 32 / 255) - 23;
            let k = m + ((size - m) % (u - 4));
            local = if k <= x { k } else { m };
        }
        let local = local as usize;
        if cell + local > pg.len() {
            return None;
        }
        // (Never more than the file can hold: a damaged size must not allocate megabytes.)
        let mut payload: Vec<u8> = Vec::with_capacity((size as usize).min(self.data.len() + local));
        payload.extend_from_slice(&pg[cell..cell + local]);
        if local as i64 == size {
            return Some((rowid, payload));
        }
        let mut next = be32(pg, cell + local);
        let mut seen: HashSet<u32> = HashSet::new();
        while (payload.len() as i64) < size {
            if next == 0 || !seen.insert(next) {
                return None;
            }
            let over = self.page(next)?;
            let take = ((size - payload.len() as i64) as usize).min(u as usize - 4);
            payload.extend_from_slice(over.get(4..4 + take)?);
            next = be32(over, 0);
        }
        Some((rowid, payload))
    }

    fn walk(
        &self,
        number: u32,
        depth: usize,
        visited: &mut HashSet<u32>,
        leaf_cell: &mut dyn FnMut(i64, &[u8]) -> bool,
        stop: &mut bool,
    ) -> bool {
        if depth > MAX_TREE_DEPTH || !visited.insert(number) {
            return false;
        }
        let Some(pg) = self.page(number) else {
            return false;
        };
        let header = if number == 1 { 100 } else { 0 };
        let Some(&kind) = pg.get(header) else {
            return false;
        };
        let cells = be16(pg, header + 3) as usize;
        let leaf = kind == 0x0D;
        if kind != 0x0D && kind != 0x05 {
            return false;
        }
        let pointers = header + if leaf { 8 } else { 12 };
        if pointers + cells * 2 > pg.len() {
            return false;
        }
        let mut ok = true;
        let mut i = 0;
        while i < cells && !*stop {
            let cell = be16(pg, pointers + i * 2) as usize;
            if cell < pointers || cell >= pg.len() {
                return false;
            }
            if leaf {
                match self.read_payload(pg, cell) {
                    // One damaged cell: the others still come.
                    None => ok = false,
                    Some((rowid, payload)) => {
                        if !leaf_cell(rowid, &payload) {
                            *stop = true;
                        }
                    }
                }
            } else {
                let child = be32(pg, cell);
                ok = self.walk(child, depth + 1, visited, leaf_cell, stop) && ok;
            }
            i += 1;
        }
        if !leaf && !*stop {
            ok = self.walk(be32(pg, header + 8), depth + 1, visited, leaf_cell, stop) && ok;
        }
        ok
    }

    fn read_schema(&mut self) -> Result<(), String> {
        let master = SqlTable {
            name: "sqlite_master".to_owned(),
            root_page: 1,
            columns: ["type", "name", "tbl_name", "rootpage", "sql"]
                .map(String::from)
                .to_vec(),
            rowid_column: -1,
        };
        let mut any = false;
        let mut found: Vec<SqlTable> = Vec::new();
        let ok = self.scan(
            &master,
            &mut |_, v| {
                any = true;
                if v.first().map(SqlValue::to_text).as_deref() != Some("table") {
                    return true;
                }
                let (columns, rowid_column) =
                    sqlite_columns(&v.get(4).map(SqlValue::to_text).unwrap_or_default());
                let t = SqlTable {
                    name: v.get(1).map(SqlValue::to_text).unwrap_or_default(),
                    root_page: v.get(3).map_or(0, SqlValue::to_i64) as u32,
                    columns,
                    rowid_column,
                };
                if !t.name.is_empty() && t.root_page > 0 && !t.columns.is_empty() {
                    found.push(t);
                }
                true
            },
            &[],
        );
        self.tables = found;
        if !ok && !any {
            return Err(tr!("IoMessages", "The database is damaged (schema)."));
        }
        Ok(())
    }

    /// The tables of the schema (names as written).
    pub fn tables(&self) -> Vec<String> {
        self.tables.iter().map(|t| t.name.clone()).collect()
    }

    /// A table by name (case-insensitive), `None` when there is none.
    pub fn table(&self, name: &str) -> Option<&SqlTable> {
        self.tables.iter().find(|t| eq_ignoring_case(&t.name, name))
    }

    /// Every row of `table` in rowid order; the callback gets its rowid and its values in column
    /// order (NULL as [`SqlValue::Null`]; `columns` limits what is decoded: indexes into
    /// [`SqlTable::columns`], empty: all — other values stay NULL) and returns false to stop.
    /// False when the B-tree is damaged (the rows before the damage were delivered).
    pub fn scan(
        &self,
        table: &SqlTable,
        callback: &mut dyn FnMut(i64, &[SqlValue]) -> bool,
        columns: &[usize],
    ) -> bool {
        let mut visited: HashSet<u32> = HashSet::new();
        let mut stop = false;
        let mut values: Vec<SqlValue> = Vec::new();
        let count = table.columns.len();
        let ok = self.walk(
            table.root_page,
            0,
            &mut visited,
            &mut |rowid, payload| {
                if !decode_sqlite_record(payload, self.text_encoding, count, columns, &mut values) {
                    return true;
                }
                if table.rowid_column >= 0 && (table.rowid_column as usize) < count {
                    values[table.rowid_column as usize] = SqlValue::Int(rowid);
                }
                callback(rowid, &values)
            },
            &mut stop,
        );
        ok || stop
    }

    /// Pages of the database (with the log's).
    pub fn page_count(&self) -> u32 {
        self.page_count
    }

    /// Frames of the log that were applied (committed and valid).
    pub fn wal_frames(&self) -> i32 {
        self.wal_frames
    }
}

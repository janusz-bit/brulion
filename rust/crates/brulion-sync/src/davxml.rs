//! WebDAV XML (`davxml.h`): the PROPFIND request bodies and a tolerant 207 Multi-Status parser
//! (any namespace prefix or none, several propstat blocks, missing properties, entity-encoded
//! ETags) on `brulion-qxml` (Qt's `QXmlStreamReader`), the writer of such a document, and the
//! HTTP date parser used for `<getlastmodified>`.

use std::sync::LazyLock;

use brulion_qt::{date_time_from_iso, string_to_i32, string_to_i64, to_double};
use brulion_qxml::{ReadElementText, Reader};
use brulion_util::unicode::to_lower;
use regex::Regex;

use crate::cardmerge::days_from_civil;
use crate::url::normalize_etag;

/// One `<response>` of a multistatus document.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DavResource {
    /// Exactly as sent by the server (still percent-encoded).
    pub href: String,
    pub is_collection: bool,
    /// Normalised (no quotes, no W/); empty if missing.
    pub etag: String,
    /// ms since epoch; 0 if missing or unparsable.
    pub mtime: i64,
    /// Bytes; 0 if missing or invalid.
    pub size: i64,
    /// oc:fileid (Nextcloud, ownCloud), trimmed; empty if missing.
    pub file_id: String,
    /// nc:version-author of a file's version (Nextcloud), trimmed.
    pub version_author: String,
}

/// What [`parse_multistatus`] read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MultistatusResult {
    pub resources: Vec<DavResource>,
    /// Non-empty when the document is not a WebDAV multistatus.
    pub error: String,
}

impl MultistatusResult {
    pub fn ok(&self) -> bool {
        self.error.is_empty()
    }
}

fn text16(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

/// Element name without namespace prefix (namespace processing is off: prefixes may even be
/// undeclared, as some servers send them).
fn local_name(reader: &Reader) -> String {
    let name = reader.qualified_name();
    let start = name
        .iter()
        .rposition(|&u| u == u16::from(b':'))
        .map_or(0, |c| c + 1);
    text16(&name[start..])
}

fn is_success(status: &str) -> bool {
    if status.trim().is_empty() {
        return true;
    }
    parse_status_line(status).is_none_or(|code| (200..300).contains(&code))
}

/// Properties of one `<prop>`; a property element present but empty counts as present.
#[derive(Default)]
struct Props {
    etag: Option<String>,
    last_modified: Option<String>,
    content_length: Option<String>,
    file_id: Option<String>,
    version_author: Option<String>,
    collection: Option<bool>,
}

impl Props {
    fn merge_from(&mut self, other: Props) {
        fn take<T>(mine: &mut Option<T>, theirs: Option<T>) {
            if theirs.is_some() {
                *mine = theirs;
            }
        }
        take(&mut self.etag, other.etag);
        take(&mut self.last_modified, other.last_modified);
        take(&mut self.content_length, other.content_length);
        take(&mut self.collection, other.collection);
        take(&mut self.file_id, other.file_id);
        take(&mut self.version_author, other.version_author);
    }
}

fn element_text(reader: &mut Reader) -> String {
    text16(&reader.read_element_text(ReadElementText::IncludeChildElements))
}

fn read_resource_type(reader: &mut Reader) -> bool {
    let mut collection = false;
    while reader.read_next_start_element() {
        if local_name(reader) == "collection" {
            collection = true;
        }
        reader.skip_current_element();
    }
    collection
}

fn read_prop(reader: &mut Reader) -> Props {
    let mut props = Props::default();
    while reader.read_next_start_element() {
        match local_name(reader).as_str() {
            "getetag" => props.etag = Some(element_text(reader)),
            "getlastmodified" => props.last_modified = Some(element_text(reader)),
            "getcontentlength" => props.content_length = Some(element_text(reader)),
            "resourcetype" => props.collection = Some(read_resource_type(reader)),
            "fileid" => props.file_id = Some(element_text(reader)),
            "version-author" => props.version_author = Some(element_text(reader)),
            _ => reader.skip_current_element(),
        }
    }
    props
}

/// One `<propstat>`: its properties count only when its status is 2xx (or absent).
fn read_propstat(reader: &mut Reader) -> Option<Props> {
    let mut props = Props::default();
    let mut status = String::new();
    while reader.read_next_start_element() {
        match local_name(reader).as_str() {
            "prop" => props.merge_from(read_prop(reader)),
            "status" => status = element_text(reader),
            _ => reader.skip_current_element(),
        }
    }
    is_success(&status).then_some(props)
}

/// Byte count of `<getcontentlength>`: integers exactly (also beyond 2^53), fractions rounded
/// down; negative, non-finite and out-of-range values (>= 2^63) are invalid → 0.
fn parse_size(text: Option<&str>) -> i64 {
    let Some(text) = text else {
        return 0;
    };
    let trimmed = text.trim();
    if let Some(exact) = string_to_i64(trimmed) {
        return exact.max(0);
    }
    const BEYOND_I64: f64 = 9_223_372_036_854_775_808.0; // 2^63
    match to_double(trimmed) {
        Some(n) if (0.0..BEYOND_I64).contains(&n) => n.floor() as i64,
        _ => 0,
    }
}

fn read_response(reader: &mut Reader) -> Option<DavResource> {
    let mut href = String::new();
    let mut status = String::new();
    let mut props = Props::default();
    while reader.read_next_start_element() {
        match local_name(reader).as_str() {
            "href" => href = element_text(reader).trim().to_owned(),
            "status" => status = element_text(reader),
            "propstat" => {
                if let Some(ok) = read_propstat(reader) {
                    props.merge_from(ok);
                }
            }
            _ => reader.skip_current_element(),
        }
    }
    if href.is_empty() || !is_success(&status) {
        return None;
    }
    Some(DavResource {
        href,
        is_collection: props.collection.unwrap_or(false),
        etag: normalize_etag(props.etag.as_deref().unwrap_or("")),
        mtime: props.last_modified.as_deref().map_or(0, parse_http_date),
        size: parse_size(props.content_length.as_deref()),
        file_id: props.file_id.as_deref().unwrap_or("").trim().to_owned(),
        version_author: props
            .version_author
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_owned(),
    })
}

/// PROPFIND body asking for getetag, getlastmodified, getcontentlength, resourcetype and
/// oc:fileid (a server that does not know it answers it in a 404 propstat, which is dropped).
pub fn propfind_body() -> &'static [u8] {
    b"<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<d:propfind xmlns:d=\"DAV:\" xmlns:oc=\"http://owncloud.org/ns\">\n\
\x20 <d:prop>\n\
\x20   <d:getetag/>\n\
\x20   <d:getlastmodified/>\n\
\x20   <d:getcontentlength/>\n\
\x20   <d:resourcetype/>\n\
\x20   <oc:fileid/>\n\
\x20 </d:prop>\n\
</d:propfind>\n"
}

/// PROPFIND body for a Nextcloud file's versions: getlastmodified, getcontentlength,
/// resourcetype and nc:version-author.
pub fn versions_propfind_body() -> &'static [u8] {
    b"<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<d:propfind xmlns:d=\"DAV:\" xmlns:nc=\"http://nextcloud.org/ns\">\n\
\x20 <d:prop>\n\
\x20   <d:getlastmodified/>\n\
\x20   <d:getcontentlength/>\n\
\x20   <d:resourcetype/>\n\
\x20   <nc:version-author/>\n\
\x20 </d:prop>\n\
</d:propfind>\n"
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// (year, month, day) of days since 1970-01-01.
pub(crate) fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// An HTTP date (IMF-fixdate, "Tue, 14 Oct 2026 08:00:00 GMT") of ms since the epoch (years
/// 1 … 9999).
pub fn http_date(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let rest = ms.rem_euclid(86_400_000) / 1000;
    let (y, m, d) = civil_from_days(days);
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    format!(
        "{}, {d:02} {} {y:04} {:02}:{:02}:{:02} GMT",
        DAYS[days.rem_euclid(7) as usize],
        MONTHS[m as usize - 1],
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

/// A 207 Multi-Status body listing `resources` as a server answers PROPFIND: each href as given
/// (percent-encoded), the ETag quoted, getlastmodified when mtime is known, getcontentlength for
/// files, oc:fileid when known. [`parse_multistatus`] reads it back to the same resources.
pub fn write_multistatus(resources: &[DavResource]) -> Vec<u8> {
    let mut body = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<d:multistatus xmlns:d=\"DAV:\" xmlns:oc=\"http://owncloud.org/ns\">",
    );
    for res in resources {
        let mut props = String::new();
        if !res.etag.is_empty() {
            props += &format!(
                "<d:getetag>&quot;{}&quot;</d:getetag>",
                escape_xml(&res.etag)
            );
        }
        if res.mtime > 0 {
            props += &format!(
                "<d:getlastmodified>{}</d:getlastmodified>",
                http_date(res.mtime)
            );
        }
        if res.is_collection {
            props += "<d:resourcetype><d:collection/></d:resourcetype>";
        } else {
            props += &format!(
                "<d:resourcetype/><d:getcontentlength>{}</d:getcontentlength>",
                res.size
            );
        }
        if !res.file_id.is_empty() {
            props += &format!("<oc:fileid>{}</oc:fileid>", escape_xml(&res.file_id));
        }
        body += &format!(
            "<d:response><d:href>{}</d:href><d:propstat><d:prop>{props}</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>",
            escape_xml(&res.href)
        );
    }
    body += "</d:multistatus>";
    body.into_bytes()
}

/// Parse a 207 Multi-Status body. Responses with a non-2xx status or without `<href>` are
/// skipped; only properties of successful `<propstat>` blocks count. Element names are matched
/// by local name, so "d:", "D:", "lp1:" or no prefix all work. Malformed XML or a document
/// whose root is not `<multistatus>` (an HTML login page) gives an error. (The error's text
/// names the XML error's kind; the C++ gives Qt's message.)
pub fn parse_multistatus(xml: &[u8]) -> MultistatusResult {
    let mut result = MultistatusResult::default();
    let mut reader = Reader::from_bytes(xml);
    reader.set_namespace_processing(false);
    if !reader.read_next_start_element() {
        result.error = if reader.has_error() {
            format!("Invalid WebDAV XML: {:?}", reader.error())
        } else {
            "Invalid WebDAV response: empty document".to_owned()
        };
        return result;
    }
    if local_name(&reader) != "multistatus" {
        result.error = "Invalid WebDAV response: no <multistatus> element".to_owned();
        return result;
    }
    while reader.read_next_start_element() {
        if local_name(&reader) == "response" {
            if let Some(res) = read_response(&mut reader) {
                result.resources.push(res);
            }
        } else {
            reader.skip_current_element();
        }
    }
    // Consume the rest so that malformed trailing content is noticed too.
    while !reader.at_end() {
        reader.read_next();
    }
    if reader.has_error() {
        result.resources.clear();
        result.error = format!("Invalid WebDAV XML: {:?}", reader.error());
    }
    result
}

/// HTTP status code of a status line ("HTTP/1.1 404 Not Found" → 404): the first three digits
/// standing alone (PCRE's `\b(\d{3})\b`: `QRegularExpression` sets no UCP, so the digits and the
/// word boundary are ASCII's).
pub fn parse_status_line(line: &str) -> Option<i32> {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?-u)\b(\d{3})\b").expect("regex"));
    let m = RE.captures(line)?;
    Some(string_to_i32(&m[1]).unwrap_or(0))
}

/// `QString::toInt()` (0 when it is no number).
fn to_int(s: &str) -> i32 {
    string_to_i32(s).unwrap_or(0)
}

fn month_number(name: &str) -> i32 {
    let units: Vec<u16> = name.encode_utf16().take(3).collect();
    let key = to_lower(&String::from_utf16_lossy(&units));
    MONTHS
        .iter()
        .position(|m| m.eq_ignore_ascii_case(&key) && key.is_ascii())
        .map_or(0, |i| i as i32 + 1)
}

/// Seconds east of UTC of "GMT", "UTC", "Z", "+0200", "-05:30"; `None` if malformed.
fn zone_offset(zone: &str) -> Option<i32> {
    if zone.is_empty()
        || ["GMT", "UTC", "UT", "Z"]
            .iter()
            .any(|z| brulion_qt::eq_ignoring_case(zone, z))
    {
        return Some(0);
    }
    let units: Vec<u16> = zone.encode_utf16().skip(1).filter(|&u| u != 0x3a).collect();
    if units.len() != 4 {
        return None;
    }
    let hours = to_int(&String::from_utf16_lossy(&units[..2]));
    let minutes = to_int(&String::from_utf16_lossy(&units[2..]));
    let sign = if zone.starts_with('-') { -1 } else { 1 };
    Some(sign * (hours * 3600 + minutes * 60))
}

fn utc_msecs(
    year: i32,
    month: i32,
    day: i32,
    hour: i32,
    minute: i32,
    second: i32,
    offset: i32,
) -> i64 {
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    };
    // QDate: no year 0; QTime: 0 … 23, 0 … 59, 0 … 59.
    if year == 0
        || !(1..=days_in_month).contains(&day)
        || !(0..24).contains(&hour)
        || !(0..60).contains(&minute)
        || !(0..60).contains(&second)
    {
        return 0;
    }
    // (QDate's years before 1 count from -1: none reach here, the years are digits.)
    let days = days_from_civil(i64::from(year), i64::from(month), i64::from(day));
    days * 86_400_000
        + i64::from(hour) * 3_600_000
        + i64::from(minute) * 60_000
        + i64::from(second) * 1000
        - i64::from(offset) * 1000
}

fn full_year(year: i32, digits: usize) -> i32 {
    if digits > 2 {
        year
    } else if year < 70 {
        2000 + year
    } else {
        1900 + year
    }
}

/// HTTP date (RFC 9110 IMF-fixdate "Tue, 14 Oct 2026 08:00:00 GMT", obsolete RFC 850 and
/// asctime forms, numeric offsets) or ISO 8601, as ms since epoch; 0 when unparsable.
pub fn parse_http_date(text: &str) -> i64 {
    static IMF: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i-u)^(?:[A-Za-z]{3,9},?\s*)?(\d{1,2})[\s-]+([A-Za-z]{3})[A-Za-z]*[\s-]+(\d{2,4})\s+(\d{1,2}):(\d{2})(?::(\d{2}))?\s*(GMT|UTC|UT|Z|[+-]\d{2}:?\d{2})?\z",
        )
        .expect("regex")
    });
    static ASCTIME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^[A-Za-z]{3}\s+([A-Za-z]{3})\s+(\d{1,2})\s+(\d{1,2}):(\d{2}):(\d{2})\s+(\d{4})\z",
        )
        .expect("regex")
    });
    static ISO_ZONE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i-u)(?:Z|[+-]\d{2}:?\d{2})\z").expect("regex"));
    let s = text.trim();
    if s.is_empty() {
        return 0;
    }
    if let Some(m) = IMF.captures(s) {
        let month = month_number(&m[2]);
        let offset = zone_offset(m.get(7).map_or("", |z| z.as_str()));
        let (Some(offset), true) = (offset, month != 0) else {
            return 0;
        };
        let year = full_year(to_int(&m[3]), m[3].encode_utf16().count());
        let second = m.get(6).map_or(0, |s| to_int(s.as_str()));
        return utc_msecs(
            year,
            month,
            to_int(&m[1]),
            to_int(&m[4]),
            to_int(&m[5]),
            second,
            offset,
        );
    }
    if let Some(m) = ASCTIME.captures(s) {
        let month = month_number(&m[1]);
        if month == 0 {
            return 0;
        }
        return utc_msecs(
            to_int(&m[6]),
            month,
            to_int(&m[2]),
            to_int(&m[3]),
            to_int(&m[4]),
            to_int(&m[5]),
            0,
        );
    }
    // ISO 8601 (some servers use it); without a zone it is taken as UTC.
    let Some(iso) = date_time_from_iso(s) else {
        return 0;
    };
    let days = days_from_civil(
        i64::from(iso.year),
        i64::from(iso.month),
        i64::from(iso.day),
    );
    let ms = days * 86_400_000
        + i64::from(iso.hour) * 3_600_000
        + i64::from(iso.minute) * 60_000
        + i64::from(iso.second) * 1000
        + i64::from(iso.msec);
    if ISO_ZONE.is_match(s) {
        // (A local time here — a zone Qt did not read — is taken as UTC; the C++ takes the
        // system's zone.)
        return ms - i64::from(iso.offset_seconds().unwrap_or(0)) * 1000;
    }
    ms
}

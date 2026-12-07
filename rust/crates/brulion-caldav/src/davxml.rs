//! WebDAV / CalDAV XML of the client (`client.rs`): request bodies and a tolerant, namespace-aware
//! parser of 207 Multi-Status answers keeping every property of every `<response>` (the sync
//! module's parser keeps only what file sync needs) (`davxml_p.h`, `davxml.cpp`). The reader is
//! `brulion-qxml`'s, `QXmlStreamReader`'s port.

use std::collections::HashMap;

use brulion_qt::{string_to_i32, to_html_escaped};
use brulion_qxml::{ErrorKind, Reader, TokenType};
use brulion_util::unicode::to_upper;

pub const NS_DAV: &str = "DAV:";
pub const NS_CALDAV: &str = "urn:ietf:params:xml:ns:caldav";
pub const NS_CALENDAR_SERVER: &str = "http://calendarserver.org/ns/";
pub const NS_APPLE: &str = "http://apple.com/ns/ical/";

/// One property's value: its text (calendar-data, getetag, displayname …), the `<href>`s inside it
/// (current-user-principal, calendar-home-set), the local names of its child elements
/// (resourcetype: collection, calendar; current-user-privilege-set's privileges) and the `name`
/// attributes of `<comp>` children (supported-calendar-component-set).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PropValue {
    pub text: String,
    pub hrefs: Vec<String>,
    pub children: Vec<String>,
    pub components: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DavResponse {
    /// As sent (percent-encoded).
    pub href: String,
    /// The response's own `<status>` (sync-collection: 404 for a removed member); 0 none.
    pub status: i32,
    /// Properties of successful propstats, by "namespace|local-name".
    pub props: HashMap<String, PropValue>,
}

fn key(ns: &str, name: &str) -> String {
    format!("{ns}|{name}")
}

impl DavResponse {
    pub fn prop(&self, ns: &str, name: &str) -> Option<&PropValue> {
        self.props.get(&key(ns, name))
    }

    pub fn text(&self, ns: &str, name: &str) -> String {
        self.prop(ns, name)
            .map_or_else(String::new, |p| p.text.clone())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Multistatus {
    pub responses: Vec<DavResponse>,
    /// `<sync-token>` of a sync-collection answer.
    pub sync_token: String,
    /// Not a multistatus (an HTML page, broken XML): why.
    pub error: String,
    /// An answer of `<error>` (a refused sync token: valid-sync-token).
    pub error_conditions: Vec<String>,
}

impl Multistatus {
    pub fn ok(&self) -> bool {
        self.error.is_empty()
    }
}

fn text16(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

fn name_is(r: &Reader, name: &str) -> bool {
    r.name().iter().copied().eq(name.encode_utf16())
}

/// "HTTP/1.1 404 Not Found" → 404.
fn status_of(line: &str) -> i32 {
    let parts: Vec<&str> = line.trim().split(' ').filter(|p| !p.is_empty()).collect();
    if parts.len() < 2 {
        return 0;
    }
    string_to_i32(parts[1]).unwrap_or(0)
}

fn escape_xml(text: &str) -> String {
    to_html_escaped(text).into_owned()
}

/// Parse a multistatus (at most `max_responses` responses; more is an error).
pub fn parse_multistatus(xml: &[u8], max_responses: usize) -> Multistatus {
    let mut out = Multistatus::default();
    let mut r = Reader::from_bytes(xml);
    r.set_namespace_processing(true);
    // Find the root.
    while !r.at_end() && r.token_type() != TokenType::StartElement {
        r.read_next();
    }
    if r.has_error() || r.token_type() != TokenType::StartElement {
        out.error = "no XML document".to_owned();
        return out;
    }
    if name_is(&r, "error") {
        out.error_conditions = parse_error_conditions(xml);
        out.error = "the server answered an error".to_owned();
        return out;
    }
    if !name_is(&r, "multistatus") {
        out.error = format!("not a multistatus (<{}>)", text16(r.name()));
        return out;
    }
    // Depth below <multistatus>: 1 = response / sync-token, 2 = href, status, propstat, …
    let mut depth = 0i32;
    let mut current = DavResponse::default();
    let mut stat_props: HashMap<String, PropValue> = HashMap::new();
    let mut stat_status = 0;
    let mut in_propstat = false;
    let mut in_prop = false;
    // depth of the property element being read
    let mut prop_depth = 0i32;
    let mut prop_key = String::new();
    let mut prop = PropValue::default();
    let mut text: Vec<u16> = Vec::new();
    while !r.at_end() {
        let t = r.read_next();
        if t == TokenType::StartElement {
            depth += 1;
            text.clear();
            let name = text16(r.name());
            if depth == 1 && name == "response" {
                current = DavResponse::default();
            } else if depth == 2 && name == "propstat" {
                in_propstat = true;
                stat_props.clear();
                stat_status = 0;
            } else if depth == 3 && in_propstat && name == "prop" {
                in_prop = true;
            } else if in_prop && depth == 4 {
                prop_depth = depth;
                prop_key = key(&text16(r.namespace_uri()), &name);
                prop = PropValue::default();
            } else if in_prop && depth > 4 {
                if name == "comp" {
                    let comp_name = r
                        .attributes()
                        .iter()
                        .find(|a| a.qualified_name.iter().copied().eq("name".encode_utf16()))
                        .map_or_else(String::new, |a| to_upper(&text16(&a.value)));
                    if !comp_name.is_empty() {
                        prop.components.push(comp_name);
                    }
                } else if name != "href" {
                    prop.children.push(name);
                }
            }
        } else if t == TokenType::Characters {
            text.extend_from_slice(r.text());
        } else if t == TokenType::EndElement {
            let name = text16(r.name());
            let as_text = text16(&text);
            if in_prop && depth > prop_depth && name == "href" {
                prop.hrefs.push(as_text.trim().to_owned());
            } else if in_prop && depth == prop_depth {
                if prop.text.is_empty() {
                    prop.text = if prop.hrefs.is_empty() {
                        as_text.clone()
                    } else {
                        String::new()
                    };
                }
                stat_props.insert(prop_key.clone(), prop.clone());
                prop_depth = 0;
            } else if depth == 3 && name == "prop" {
                in_prop = false;
            } else if depth == 3 && in_propstat && name == "status" {
                stat_status = status_of(&as_text);
            } else if depth == 2 && name == "propstat" {
                in_propstat = false;
                if stat_status == 0 || (200..300).contains(&stat_status) {
                    for (k, v) in &stat_props {
                        current.props.insert(k.clone(), v.clone());
                    }
                }
            } else if depth == 2 && name == "href" && current.href.is_empty() {
                current.href = as_text.trim().to_owned();
            } else if depth == 2 && name == "status" {
                current.status = status_of(&as_text);
            } else if depth == 1 && name == "response" {
                if !current.href.is_empty() {
                    if out.responses.len() >= max_responses {
                        out.error = format!("more than {max_responses} responses");
                        return out;
                    }
                    out.responses.push(std::mem::take(&mut current));
                }
                current = DavResponse::default();
            } else if depth == 1 && name == "sync-token" {
                out.sync_token = as_text.trim().to_owned();
            }
            // Text of a property: what was read inside it, without its children's own elements.
            if in_prop && depth == prop_depth + 1 && name != "href" {
                text.clear();
            }
            depth -= 1;
        }
    }
    if r.has_error() && r.error() != ErrorKind::PrematureEnd {
        out.error = format!("broken XML: {}", error_text(r.error()));
    } else if r.has_error() {
        out.error = "the answer ends early".to_owned();
    }
    out
}

/// Qt keeps its own sentences of its errors; the reader here knows their kinds only.
fn error_text(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::None => "no error",
        ErrorKind::NotWellFormed => "not well-formed",
        ErrorKind::PrematureEnd => "premature end of document",
        ErrorKind::UnexpectedElement => "unexpected element",
    }
}

/// The precondition names of an `<error>` body ("valid-sync-token", "number-of-matches-within-limits").
pub fn parse_error_conditions(xml: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut r = Reader::from_bytes(xml);
    r.set_namespace_processing(true);
    let mut depth = 0;
    while !r.at_end() {
        let t = r.read_next();
        if t == TokenType::StartElement {
            depth += 1;
            if depth == 2 {
                out.push(text16(r.name()));
            }
        } else if t == TokenType::EndElement {
            depth -= 1;
        }
    }
    out
}

/// current-user-principal (+ resourcetype).
pub fn propfind_principal() -> Vec<u8> {
    b"<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<d:propfind xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:caldav\"><d:prop>\
<d:current-user-principal/><d:resourcetype/><c:calendar-home-set/></d:prop></d:propfind>"
        .to_vec()
}

/// calendar-home-set, displayname.
pub fn propfind_home_set() -> Vec<u8> {
    b"<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<d:propfind xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:caldav\"><d:prop>\
<c:calendar-home-set/><c:calendar-user-address-set/><c:schedule-outbox-URL/><d:displayname/>\
</d:prop></d:propfind>"
        .to_vec()
}

/// The calendars of a home: names, colours, components, tags.
pub fn propfind_calendars() -> Vec<u8> {
    b"<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<d:propfind xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:caldav\" \
xmlns:cs=\"http://calendarserver.org/ns/\" xmlns:a=\"http://apple.com/ns/ical/\"><d:prop>\
<d:resourcetype/><d:displayname/><a:calendar-color/><a:calendar-order/>\
<c:supported-calendar-component-set/><c:calendar-description/><cs:getctag/><d:sync-token/>\
<d:current-user-privilege-set/></d:prop></d:propfind>"
        .to_vec()
}

/// getetag, resourcetype (the ETag fallback).
pub fn propfind_etags() -> Vec<u8> {
    b"<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<d:propfind xmlns:d=\"DAV:\"><d:prop><d:getetag/><d:resourcetype/><d:getcontenttype/>\
</d:prop></d:propfind>"
        .to_vec()
}

/// getctag, sync-token of one calendar.
pub fn propfind_calendar_state() -> Vec<u8> {
    b"<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<d:propfind xmlns:d=\"DAV:\" xmlns:cs=\"http://calendarserver.org/ns/\"><d:prop>\
<cs:getctag/><d:sync-token/></d:prop></d:propfind>"
        .to_vec()
}

pub fn sync_collection(token: &str) -> Vec<u8> {
    let mut body = b"<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<d:sync-collection xmlns:d=\"DAV:\"><d:sync-token>"
        .to_vec();
    body.extend_from_slice(escape_xml(token).as_bytes());
    body.extend_from_slice(
        b"</d:sync-token><d:sync-level>1</d:sync-level><d:prop><d:getetag/></d:prop></d:sync-collection>",
    );
    body
}

pub fn calendar_multiget(hrefs: &[String]) -> Vec<u8> {
    let mut body = b"<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<c:calendar-multiget xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:caldav\">\
<d:prop><d:getetag/><c:calendar-data/></d:prop>"
        .to_vec();
    for href in hrefs {
        body.extend_from_slice(b"<d:href>");
        body.extend_from_slice(escape_xml(href).as_bytes());
        body.extend_from_slice(b"</d:href>");
    }
    body.extend_from_slice(b"</c:calendar-multiget>");
    body
}

/// PROPPATCH body setting the display name and colour of a calendar ("" leaves one out).
pub fn proppatch_calendar(name: &str, color: &str) -> Vec<u8> {
    let mut body = b"<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<d:propertyupdate xmlns:d=\"DAV:\" xmlns:a=\"http://apple.com/ns/ical/\"><d:set><d:prop>"
        .to_vec();
    if !name.is_empty() {
        body.extend_from_slice(
            format!("<d:displayname>{}</d:displayname>", escape_xml(name)).as_bytes(),
        );
    }
    if !color.is_empty() {
        body.extend_from_slice(
            format!("<a:calendar-color>{}</a:calendar-color>", escape_xml(color)).as_bytes(),
        );
    }
    body.extend_from_slice(b"</d:prop></d:set></d:propertyupdate>");
    body
}

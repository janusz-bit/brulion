//! Geographic coordinate parsing and map view configuration for Obsidian Bases (`type: map`).
//!
//! Pure, offline, finite-range-validated coordinate helpers (`lat ∈ [-90, 90]`,
//! `lon ∈ [-180, 180]`): supports YAML/Dataview `[lat, lon]` lists, `"lat, lon"` / `"lat° N, lon° E"`
//! / `"geo:lat,lon"` strings, `{ lat, lon }` objects, and separate latitude/longitude properties.

use std::collections::BTreeMap;

use brulion_dataview::Value as DvValue;
use brulion_dataview::context::Context as DvContext;
use brulion_markdown::Value;

/// Validated WGS-84 geographic coordinates (`lat ∈ [-90, 90]`, `lon ∈ [-180, 180]`, finite).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coordinates {
    pub lat: f64,
    pub lon: f64,
}

impl Coordinates {
    /// Construct validated coordinates, rejecting NaN, infinity, and out-of-range values.
    pub fn new(lat: f64, lon: f64) -> Option<Self> {
        if !lat.is_finite() || !lon.is_finite() {
            return None;
        }
        if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
            return None;
        }
        Some(Self {
            lat: if lat == 0.0 { 0.0 } else { lat },
            lon: if lon == 0.0 { 0.0 } else { lon },
        })
    }
}

/// Optional map-view settings parsed from a `.base` view entry.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BaseMapConfig {
    /// Combined coordinates property id (e.g. `note.coordinates`, `location`).
    pub coordinates: String,
    /// Separate latitude property id (e.g. `lat`, `latitude`).
    pub lat: String,
    /// Separate longitude property id (e.g. `lon`, `lng`, `longitude`).
    pub lon: String,
    /// Optional marker icon property id (`markerIcon`).
    pub marker_icon: String,
    /// Optional marker color property id or literal `#rrggbb` / preset (`markerColor`).
    pub marker_color: String,
    /// Optional initial zoom level (`defaultZoom`), finite and within `0.5..=20.0`.
    pub default_zoom: Option<f64>,
    /// Optional initial map center (`defaultCenter`), validated finite coordinates.
    pub default_center: Option<Coordinates>,
}

/// Default combined coordinate property names checked when a map view does not name `coordinates:`.
pub const DEFAULT_COORDINATE_KEYS: &[&str] = &[
    "coordinates",
    "location",
    "coords",
    "latlng",
    "geo",
    "współrzędne",
    "wspolrzedne",
    "lokalizacja",
];

/// Default separate latitude property names checked when a map view does not name `lat:` / `latitude:`.
pub const DEFAULT_LAT_KEYS: &[&str] = &["latitude", "lat", "szerokość", "szerokosc"];

/// Default separate longitude property names checked when a map view does not name `lon:` / `longitude:`.
pub const DEFAULT_LON_KEYS: &[&str] = &["longitude", "lon", "lng", "long", "długość", "dlugosc"];

/// Parse a single latitude (`is_lat = true`) or longitude (`is_lat = false`) scalar string.
///
/// Accepts plain finite decimals (`"52.2297"`, `"-74.0060"`), optional degree symbols (`"52.2297°"`),
/// and optional hemisphere letters (`"52.2297° N"`, `"33.8688 S"`, `"W 74.0060"`). Rejects wrong-axis
/// hemispheres, conflicting signs with hemispheres, non-finite literals, and out-of-range values.
pub fn parse_coordinate_scalar(raw: &str, is_lat: bool) -> Option<f64> {
    let mut s = raw.trim();
    if s.is_empty() {
        return None;
    }

    let mut hemi: Option<char> = None;
    // Leading hemisphere letter, e.g. "N 52.23" or "W74.01"
    if let Some(first) = s.chars().next()
        && matches!(first.to_ascii_uppercase(), 'N' | 'S' | 'E' | 'W')
    {
        hemi = Some(first.to_ascii_uppercase());
        s = s[first.len_utf8()..].trim();
    }
    // Trailing hemisphere letter, e.g. "52.23° N" or "21.01E"
    if let Some(last) = s.chars().next_back()
        && matches!(last.to_ascii_uppercase(), 'N' | 'S' | 'E' | 'W')
    {
        if hemi.is_some() {
            return None;
        }
        hemi = Some(last.to_ascii_uppercase());
        s = s[..s.len() - last.len_utf8()].trim();
    }

    // Optional trailing degree symbol
    if let Some(stripped) = s.strip_suffix('°') {
        s = stripped.trim();
    }
    if s.is_empty() {
        return None;
    }

    // Reject conflicting sign + hemisphere
    let has_explicit_sign = s.starts_with('+') || s.starts_with('-');
    if hemi.is_some() && has_explicit_sign {
        return None;
    }

    // Strict finite decimal/scientific ASCII number check (rejects "NaN", "inf", etc.)
    let bytes = s.as_bytes();
    let num_start = usize::from(has_explicit_sign);
    if num_start >= bytes.len()
        || !bytes[num_start..].iter().any(|b| b.is_ascii_digit())
        || !bytes[num_start..]
            .iter()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'))
    {
        return None;
    }

    let mut value: f64 = s.parse().ok()?;
    if !value.is_finite() {
        return None;
    }

    if let Some(dir) = hemi {
        match (is_lat, dir) {
            (true, 'N') | (false, 'E') => {}
            (true, 'S') | (false, 'W') => value = -value,
            _ => return None,
        }
    }

    let in_range = if is_lat {
        (-90.0..=90.0).contains(&value)
    } else {
        (-180.0..=180.0).contains(&value)
    };
    in_range.then_some(if value == 0.0 { 0.0 } else { value })
}

/// Parse a combined coordinate string such as `"52.2297, 21.0122"`, `"[52.2297, 21.0122]"`,
/// `"52.2297° N, 21.0122° E"`, `"geo:52.2297,21.0122"`, or `"52.2297; 21.0122"`.
pub fn parse_coordinates_str(raw: &str) -> Option<Coordinates> {
    let mut s = raw.trim();
    if s.is_empty() {
        return None;
    }

    let mut is_geo_uri = false;
    // `get` keeps a multi-byte character across byte 4 (as in "Gdańsk") from panicking.
    if let Some(rest) = s
        .get(..4)
        .filter(|p| p.eq_ignore_ascii_case("geo:"))
        .and_then(|_| s.get(4..))
    {
        is_geo_uri = true;
        s = rest;
        if let Some((before_q, _)) = s.split_once('?') {
            s = before_q;
        }
        if let Some((before_semi, _)) = s.split_once(';') {
            s = before_semi;
        }
        s = s.trim();
    }

    // Strip matching surrounding brackets/parentheses once
    if (s.starts_with('[') && s.ends_with(']')) || (s.starts_with('(') && s.ends_with(')')) {
        s = s[1..s.len() - 1].trim();
    }
    if s.is_empty() {
        return None;
    }

    let (lat_part, lon_part): (&str, &str) = if s.contains(',') {
        let parts: Vec<&str> = s.split(',').map(str::trim).collect();
        if parts.len() == 2
            || (is_geo_uri && parts.len() == 3 && parts[2].parse::<f64>().is_ok_and(f64::is_finite))
        {
            (parts[0], parts[1])
        } else {
            return None;
        }
    } else if s.contains(';') {
        let parts: Vec<&str> = s.split(';').map(str::trim).collect();
        if parts.len() != 2 {
            return None;
        }
        (parts[0], parts[1])
    } else {
        let tokens: Vec<&str> = s.split_whitespace().collect();
        if tokens.len() == 2 {
            (tokens[0], tokens[1])
        } else if tokens.len() == 4 {
            let a = format!("{} {}", tokens[0], tokens[1]);
            let b = format!("{} {}", tokens[2], tokens[3]);
            let lat = parse_coordinate_scalar(&a, true)?;
            let lon = parse_coordinate_scalar(&b, false)?;
            return Coordinates::new(lat, lon);
        } else {
            return None;
        }
    };

    let lat = parse_coordinate_scalar(lat_part, true)?;
    let lon = parse_coordinate_scalar(lon_part, false)?;
    Coordinates::new(lat, lon)
}

fn yaml_scalar_coord(v: &Value, is_lat: bool) -> Option<f64> {
    match v {
        Value::Double(d) => {
            if !d.is_finite() {
                return None;
            }
            let ok = if is_lat {
                (-90.0..=90.0).contains(d)
            } else {
                (-180.0..=180.0).contains(d)
            };
            ok.then_some(if *d == 0.0 { 0.0 } else { *d })
        }
        Value::Int(i) => yaml_scalar_coord(&Value::Double(*i as f64), is_lat),
        Value::String(s) => parse_coordinate_scalar(s, is_lat),
        _ => None,
    }
}

/// Parse coordinates from a parsed YAML [`Value`] (2-element list, string, or `{lat, lon}` map).
pub fn parse_coordinates_yaml_value(v: &Value) -> Option<Coordinates> {
    match v {
        Value::List(items) if items.len() == 2 => {
            let lat = yaml_scalar_coord(&items[0], true)?;
            let lon = yaml_scalar_coord(&items[1], false)?;
            Coordinates::new(lat, lon)
        }
        Value::StringList(items) if items.len() == 2 => {
            let lat = parse_coordinate_scalar(&items[0], true)?;
            let lon = parse_coordinate_scalar(&items[1], false)?;
            Coordinates::new(lat, lon)
        }
        Value::String(s) => parse_coordinates_str(s),
        Value::Map(m) => {
            let find = |keys: &[&str]| -> Option<&Value> {
                for &want in keys {
                    if let Some((_, val)) = m
                        .iter()
                        .find(|(k, _)| brulion_util::unicode::to_lower(k.trim()) == want)
                    {
                        return Some(val);
                    }
                }
                None
            };
            let lat = yaml_scalar_coord(find(DEFAULT_LAT_KEYS)?, true)?;
            let lon = yaml_scalar_coord(find(DEFAULT_LON_KEYS)?, false)?;
            Coordinates::new(lat, lon)
        }
        _ => None,
    }
}

/// Parse a single latitude or longitude value from a Dataview [`DvValue`].
pub fn parse_single_coord_dv_value(v: &DvValue, is_lat: bool) -> Option<f64> {
    match v {
        DvValue::Number(d) => {
            if !d.is_finite() {
                return None;
            }
            let ok = if is_lat {
                (-90.0..=90.0).contains(d)
            } else {
                (-180.0..=180.0).contains(d)
            };
            ok.then_some(if *d == 0.0 { 0.0 } else { *d })
        }
        DvValue::String(s) => parse_coordinate_scalar(s.as_str(), is_lat),
        _ => None,
    }
}

/// Parse combined coordinates from a Dataview [`DvValue`] (`[lat, lon]` list, string, or `{lat, lon}` object).
pub fn parse_coordinates_dv_value(v: &DvValue, ctx: &mut DvContext<'_>) -> Option<Coordinates> {
    match v {
        DvValue::List(list) if list.items.len() == 2 => {
            let lat = parse_single_coord_dv_value(&list.items[0], true)?;
            let lon = parse_single_coord_dv_value(&list.items[1], false)?;
            Coordinates::new(lat, lon)
        }
        DvValue::String(s) => parse_coordinates_str(s.as_str()),
        DvValue::Object(obj) => {
            let mut lat_val = None;
            for &key in DEFAULT_LAT_KEYS {
                if let Ok(Some(val)) = obj.field(key, ctx) {
                    lat_val = Some(val);
                    break;
                }
            }
            let mut lon_val = None;
            for &key in DEFAULT_LON_KEYS {
                if let Ok(Some(val)) = obj.field(key, ctx) {
                    lon_val = Some(val);
                    break;
                }
            }
            let lat = parse_single_coord_dv_value(lat_val.as_ref()?, true)?;
            let lon = parse_single_coord_dv_value(lon_val.as_ref()?, false)?;
            Coordinates::new(lat, lon)
        }
        _ => None,
    }
}

/// Parse `defaultZoom` from YAML (`0.5..=20.0`, finite).
pub fn parse_default_zoom(v: &Value) -> Option<f64> {
    let raw = match v {
        Value::Double(d) => *d,
        Value::Int(i) => *i as f64,
        Value::String(s) => s.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    if !raw.is_finite() || raw <= 0.0 {
        return None;
    }
    Some(raw.clamp(0.5, 20.0))
}

/// Validate a pin color from note/base data: accepts `#rgb`, `#rrggbb`, or known semantic preset
/// names (`1`..`6`, `red`, `orange`, `yellow`, `green`, `cyan`, `blue`, `purple`, `violet`,
/// `coral`, `amber`, `crimson`, `accent`, `link`, `success`, `warning`, `danger`, `agent`).
/// Any unsafe or arbitrary CSS string is rejected (`""`).
pub fn sanitize_marker_color(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some(hex) = trimmed.strip_prefix('#') {
        if (hex.len() == 3 || hex.len() == 6) && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return format!("#{}", hex.to_ascii_lowercase());
        }
        return String::new();
    }
    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "1" | "2" | "3" | "4" | "5" | "6" | "red" | "orange" | "yellow" | "green" | "cyan"
        | "blue" | "purple" | "violet" | "coral" | "amber" | "crimson" | "accent" | "link"
        | "success" | "warning" | "danger" | "agent" => lower,
        _ => String::new(),
    }
}

/// Sanitize a marker icon string (plain trimmed text without control chars, capped at 32 chars).
pub fn sanitize_marker_icon(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(32)
        .collect()
}

fn find_in<'a>(map: &'a BTreeMap<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    for &want in keys {
        if let Some((_, v)) = map
            .iter()
            .find(|(k, _)| brulion_util::unicode::to_lower(k.trim()) == want)
        {
            return Some(v);
        }
    }
    None
}

/// Extract coordinates from a note's YAML frontmatter and Logseq page properties using default
/// coordinate key names (combined first, then separate lat/lon pairs). Pure and allocation-light;
/// consumes zero Dataview evaluator steps.
pub fn extract_default_coordinates(
    frontmatter: &BTreeMap<String, Value>,
    properties: &BTreeMap<String, Value>,
) -> Option<Coordinates> {
    // 1. Combined coordinate property in frontmatter or page properties
    for map in [frontmatter, properties] {
        if let Some(v) = find_in(map, DEFAULT_COORDINATE_KEYS)
            && let Some(c) = parse_coordinates_yaml_value(v)
        {
            return Some(c);
        }
    }
    // 2. Separate latitude + longitude in frontmatter or page properties
    let lat = find_in(frontmatter, DEFAULT_LAT_KEYS)
        .and_then(|v| yaml_scalar_coord(v, true))
        .or_else(|| {
            find_in(properties, DEFAULT_LAT_KEYS).and_then(|v| yaml_scalar_coord(v, true))
        })?;
    let lon = find_in(frontmatter, DEFAULT_LON_KEYS)
        .and_then(|v| yaml_scalar_coord(v, false))
        .or_else(|| {
            find_in(properties, DEFAULT_LON_KEYS).and_then(|v| yaml_scalar_coord(v, false))
        })?;
    Coordinates::new(lat, lon)
}

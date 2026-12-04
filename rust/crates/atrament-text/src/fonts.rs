//! Fonts (`text/fonts.cpp`, docs/ATRAMENT.md "Text", D7): a collection of faces loaded from font
//! files' bytes — Brulion's bundled fonts (Inter, Literata, JetBrains Mono, Brulion Emoji, Brulion
//! Math) and, later, the system's — read with read-fonts' font model (what skrifa reads with, the
//! same `Font` HarfRust shapes). Faces are matched by family, weight and style as CSS does, and a
//! character a face lacks is found in the fallback families.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use harfrust::font::{Blob, Font, Format};
use harfrust::{GlyphId, Language, ShapePlan};
use read_fonts::TableProvider;
use read_fonts::types::NameId;

pub type FaceId = u32;
pub const NO_FACE: FaceId = u32::MAX;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FontStyle {
    #[default]
    Normal,
    Italic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FontWeight(pub u16);

impl FontWeight {
    pub const THIN: FontWeight = FontWeight(100);
    pub const LIGHT: FontWeight = FontWeight(300);
    pub const NORMAL: FontWeight = FontWeight(400);
    pub const MEDIUM: FontWeight = FontWeight(500);
    pub const SEMI_BOLD: FontWeight = FontWeight(600);
    pub const BOLD: FontWeight = FontWeight(700);
    pub const BLACK: FontWeight = FontWeight(900);
}

impl Default for FontWeight {
    fn default() -> Self {
        FontWeight::NORMAL
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FaceInfo {
    /// The typographic family (name ID 16) if present, else name ID 1.
    pub family: String,
    pub postscript_name: String,
    /// From OS/2 usWeightClass.
    pub weight: FontWeight,
    /// From OS/2 fsSelection / the subfamily name.
    pub style: FontStyle,
    /// post.isFixedPitch.
    pub monospace: bool,
}

/// In ems (multiply by the font size in pixels). Ascent and descent are positive distances above
/// and below the baseline (OS/2 typographic metrics when USE_TYPO_METRICS is set, else hhea).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FontMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub line_gap: f32,
    /// Below the baseline, positive down.
    pub underline_position: f32,
    pub underline_thickness: f32,
    /// Above the baseline, positive up.
    pub strikeout_position: f32,
    pub strikeout_thickness: f32,
    pub x_height: f32,
    pub cap_height: f32,
}

/// A font file's bytes (a font the browser fetched).
pub type FontBytes = Arc<Vec<u8>>;

/// A font to add: its file's bytes or the file's path.
#[derive(Clone, Debug)]
pub enum FontSource {
    Bytes(FontBytes),
    File(PathBuf),
}

/// Family names compare case-insensitively in ASCII (enough for the font names Brulion meets).
fn family_key(family: &str) -> String {
    family.to_ascii_lowercase()
}

fn read_name(font: &Font, id: NameId) -> String {
    font.names()
        .get(id)
        .and_then(|n| n.english_or_first())
        .map(|l| l.name().chars().collect())
        .unwrap_or_default()
}

fn weight_from_subfamily(subfamily: &str) -> u16 {
    // Longest first: "SemiBold" before "Bold", "ExtraLight" before "Light".
    const KEYWORDS: &[(&str, u16)] = &[
        ("thin", 100),
        ("extralight", 200),
        ("ultralight", 200),
        ("semibold", 600),
        ("demibold", 600),
        ("extrabold", 800),
        ("ultrabold", 800),
        ("light", 300),
        ("medium", 500),
        ("bold", 700),
        ("black", 900),
        ("heavy", 900),
    ];
    let key: String = family_key(subfamily)
        .chars()
        .filter(|&c| c != ' ' && c != '-')
        .collect();
    KEYWORDS
        .iter()
        .find(|(word, _)| key.contains(word))
        .map_or(FontWeight::NORMAL.0, |&(_, w)| w)
}

fn read_face_info(font: &Font) -> FaceInfo {
    let mut family = read_name(font, NameId::TYPOGRAPHIC_FAMILY_NAME);
    if family.is_empty() {
        family = read_name(font, NameId::FAMILY_NAME);
    }
    let postscript_name = read_name(font, NameId::POSTSCRIPT_NAME);
    let mut subfamily = read_name(font, NameId::TYPOGRAPHIC_SUBFAMILY_NAME);
    if subfamily.is_empty() {
        subfamily = read_name(font, NameId::SUBFAMILY_NAME);
    }
    let lowered = family_key(&subfamily);
    let mut italic = lowered.contains("italic") || lowered.contains("oblique");
    let mut weight = weight_from_subfamily(&subfamily);
    // OS/2's weight class and italic bits over what the subfamily's name says.
    let tables = font.tables();
    if let Ok(os2) = tables.os2() {
        let mut w = os2.us_weight_class();
        if (1..=9).contains(&w) {
            w *= 100; // the old 1–9 scale
        }
        if (1..=1000).contains(&w) {
            weight = w;
        }
        let selection = os2.fs_selection().bits();
        italic = selection & 0x0001 != 0 || selection & 0x0200 != 0; // ITALIC, OBLIQUE
    }
    let monospace = tables.post().is_ok_and(|p| p.is_fixed_pitch() != 0);
    FaceInfo {
        family,
        postscript_name,
        weight: FontWeight(weight),
        style: if italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        },
        monospace,
    }
}

/// The top and bottom of a glyph's outline in font units (y up), if it has one.
fn glyph_top_bottom(font: &Font, c: char) -> Option<(f32, f32)> {
    let glyph = font.charmap().map_unicode(c)?;
    let e = font.outline_glyphs().get(glyph)?.extents().ok()?;
    Some((e.y_bearing, e.y_bearing - e.height))
}

/// HarfBuzz's metrics with its fallbacks (`hb_ot_metrics_get_position_with_fallback`): OS/2's
/// typographic ascender, descender and line gap when USE_TYPO_METRICS is set, else hhea's;
/// underline from post, strikeout and x/cap heights from OS/2 (with fallbacks measured from the
/// glyphs); then the C++ engine's own corrections.
fn read_metrics(font: &Font, upem: f32) -> FontMetrics {
    let tables = font.tables();
    let os2 = tables.os2().ok();
    let hhea = tables.hhea().ok();
    let post = tables.post().ok();
    let typo = os2
        .as_ref()
        .filter(|o| o.fs_selection().bits() & 0x0080 != 0) // USE_TYPO_METRICS
        .map(|o| {
            (
                o.s_typo_ascender() as f32,
                o.s_typo_descender() as f32,
                o.s_typo_line_gap() as f32,
            )
        });
    let line = typo.or_else(|| {
        hhea.as_ref().map(|h| {
            (
                h.ascender().to_i16() as f32,
                h.descender().to_i16() as f32,
                h.line_gap().to_i16() as f32,
            )
        })
    });
    let (ascender, descender, line_gap) = line.unwrap_or((0.0, 0.0, 0.0));
    let underline_offset = post
        .as_ref()
        .map_or(-upem / 18.0, |p| p.underline_position().to_i16() as f32);
    let underline_size = post
        .as_ref()
        .map(|p| p.underline_thickness().to_i16() as f32)
        .filter(|&s| s != 0.0)
        .unwrap_or((upem / 18.0).trunc());
    let strikeout_offset = os2.as_ref().map_or((ascender.abs() / 2.0).trunc(), |o| {
        o.y_strikeout_position() as f32
    });
    let strikeout_size = os2
        .as_ref()
        .map(|o| o.y_strikeout_size() as f32)
        .filter(|&s| s != 0.0)
        .unwrap_or((upem / 18.0).trunc());
    let v2 = os2.as_ref().filter(|o| o.version() >= 2);
    let x_height = v2
        .and_then(|o| o.sx_height())
        .map(|v| v as f32)
        .or_else(|| glyph_top_bottom(font, 'x').map(|(top, _)| top))
        .unwrap_or((upem / 2.0).trunc());
    let cap_height = v2
        .and_then(|o| o.s_cap_height())
        .map(|v| v as f32)
        .or_else(|| glyph_top_bottom(font, 'O').map(|(top, bottom)| top + bottom))
        .unwrap_or((upem * 2.0 / 3.0).trunc());

    let mut m = FontMetrics {
        ascent: ascender.abs() / upem,
        descent: descender.abs() / upem,
        line_gap: (line_gap / upem).max(0.0),
        underline_position: -underline_offset / upem,
        underline_thickness: underline_size / upem,
        strikeout_position: strikeout_offset / upem,
        strikeout_thickness: strikeout_size / upem,
        x_height: x_height / upem,
        cap_height: cap_height / upem,
    };
    if m.ascent <= 0.0 && m.descent <= 0.0 {
        m.ascent = 0.8; // a font without vertical metrics: something sensible
        m.descent = 0.2;
    }
    if m.underline_thickness <= 0.0 {
        m.underline_thickness = 0.05;
    }
    // Some fonts put the underline at or above the baseline (Brulion Emoji's post table says
    // +1244 units): half the descent instead; a strikeout without a position goes through the
    // middle of the x-height.
    if m.underline_position <= 0.0 {
        m.underline_position = (m.descent / 2.0).max(m.underline_thickness);
    }
    if m.strikeout_position <= 0.0 {
        m.strikeout_position = if m.x_height > 0.0 {
            m.x_height / 2.0
        } else {
            m.ascent / 3.0
        };
    }
    if m.strikeout_thickness <= 0.0 {
        m.strikeout_thickness = m.underline_thickness;
    }
    m
}

struct Face {
    font: Font,
    info: FaceInfo,
    /// The family, lower-cased.
    key: String,
    metrics: FontMetrics,
    upem: i32,
    /// A `COLR` table or colour bitmaps (colour emoji).
    color: bool,
}

/// match()'s answers (the few families, weights and styles a UI asks for, each asked for every
/// run of text).
struct Matched {
    key: String,
    weight: FontWeight,
    style: FontStyle,
    face: FaceId,
}

/// A shaping plan's key: the face, the script, the language and the features.
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct PlanKey {
    pub face: FaceId,
    pub script: Option<harfrust::Script>,
    pub language: String,
    pub features: String,
}

/// The font files added, each with its faces: the same file again gives them again.
struct File {
    bytes: FontBytes,
    faces: Vec<FaceId>,
}

pub struct FontCollection {
    faces: Vec<Face>,
    fallback_keys: Vec<String>,
    fallback_cache: Mutex<HashMap<u64, FaceId>>,
    match_cache: Mutex<Vec<Matched>>,
    plans: Mutex<HashMap<PlanKey, Arc<ShapePlan>>>,
    files: Vec<File>,
    generation: u64,
}

impl std::fmt::Debug for FontCollection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontCollection")
            .field("faces", &self.faces.len())
            .field("fallback_keys", &self.fallback_keys)
            .field("generation", &self.generation)
            .finish()
    }
}

impl Default for FontCollection {
    fn default() -> Self {
        Self::new()
    }
}

/// CSS font matching among `candidates` (which all have the same family): the style first, then
/// the nearest weight.
fn best_match(candidates: &[(FaceId, &FaceInfo)], weight: FontWeight, style: FontStyle) -> FaceId {
    if candidates.is_empty() {
        return NO_FACE;
    }
    // The style first: faces of the requested style if there are any, else the others (CSS:
    // italic falls back to oblique, then normal; Brulion's faces are either normal or italic).
    let any_of_style = candidates.iter().any(|c| c.1.style == style);
    let desired = weight.0 as i32;
    let mut best = NO_FACE;
    let (mut best_tier, mut best_distance) = (0, 0);
    for &(id, info) in candidates {
        if any_of_style && info.style != style {
            continue;
        }
        let w = info.weight.0 as i32;
        // The nearest weight as CSS orders them: for 400–500 the heavier ones up to 500 first,
        // then the lighter ones, then the heavier ones above 500; below 400 lighter first; above
        // 500 heavier first.
        let tier = if (400..=500).contains(&desired) {
            if w >= desired && w <= 500 {
                0
            } else if w < desired {
                1
            } else {
                2
            }
        } else if desired < 400 {
            if w <= desired { 0 } else { 1 }
        } else if w >= desired {
            0
        } else {
            1
        };
        let distance = (w - desired).abs();
        if best == NO_FACE || tier < best_tier || (tier == best_tier && distance < best_distance) {
            best = id;
            best_tier = tier;
            best_distance = distance;
        }
    }
    best
}

/// A font file's name: .ttf, .otf or .ttc (a collection), in any case.
fn is_font_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc"))
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl FontCollection {
    pub fn new() -> Self {
        FontCollection {
            faces: Vec::new(),
            fallback_keys: Vec::new(),
            fallback_cache: Mutex::new(HashMap::new()),
            match_cache: Mutex::new(Vec::new()),
            plans: Mutex::new(HashMap::new()),
            files: Vec::new(),
            generation: 0,
        }
    }

    fn face(&self, id: FaceId) -> Option<&Face> {
        self.faces.get(id as usize)
    }

    fn known(&self, bytes: &[u8]) -> Option<&File> {
        self.files
            .iter()
            .find(|f| f.bytes.len() == bytes.len() && f.bytes.as_slice() == bytes)
    }

    /// Every face of a font file (a .ttc gives several). Empty when the bytes are not a font.
    pub fn add_font_data(&mut self, bytes: FontBytes) -> Vec<FaceId> {
        if bytes.is_empty() || bytes.len() > u32::MAX as usize {
            return Vec::new();
        }
        if let Some(file) = self.known(&bytes) {
            return file.faces.clone();
        }
        let count = Format::new(&bytes).map_or(0, |f| f.num_fonts());
        let shared: Arc<dyn AsRef<[u8]> + Send + Sync> = bytes.clone();
        let blob = Blob::from(shared);
        let mut added = Vec::new();
        for index in 0..count {
            let Some(font) = Font::new(blob.clone(), index) else {
                continue;
            };
            // Not a usable font without glyphs or a character map.
            if font.num_glyphs() == 0 || font.tables().cmap().is_err() {
                continue;
            }
            let upem = (font.units_per_em() as i32).max(1);
            let info = read_face_info(&font);
            let key = family_key(&info.family);
            let metrics = read_metrics(&font, upem as f32);
            let color = crate::color::has_color_glyphs(&font);
            added.push(self.faces.len() as FaceId);
            self.faces.push(Face {
                font,
                info,
                key,
                metrics,
                upem,
                color,
            });
        }
        if !added.is_empty() {
            self.files.push(File {
                bytes,
                faces: added.clone(),
            });
            lock(&self.fallback_cache).clear();
            lock(&self.match_cache).clear(); // a new face may match better
            self.generation += 1;
        }
        added
    }

    pub fn add_font_file(&mut self, path: impl AsRef<Path>) -> Vec<FaceId> {
        let path = path.as_ref();
        if !path.is_file() {
            return Vec::new();
        }
        match std::fs::read(path) {
            Ok(bytes) if !bytes.is_empty() => self.add_font_data(Arc::new(bytes)),
            _ => Vec::new(),
        }
    }

    /// The font files directly in a folder (.ttf, .otf, .ttc in any case; none when it is
    /// missing), added in the order of their names — a folder's listing has none, and the faces'
    /// ids must not depend on the file system: their faces.
    pub fn add_font_files_in(&mut self, dir: impl AsRef<Path>) -> Vec<FaceId> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| is_font_file(p))
            .collect();
        files.sort();
        let mut added = Vec::new();
        for file in files {
            added.extend(self.add_font_file(&file));
        }
        added
    }

    /// The faces of each source, in order. A font file the collection has already — the same
    /// bytes, by any way — gives the faces it gave then and adds nothing.
    pub fn add_fonts(&mut self, sources: &[FontSource]) -> Vec<FaceId> {
        let mut added = Vec::new();
        for source in sources {
            added.extend(match source {
                FontSource::Bytes(bytes) => self.add_font_data(bytes.clone()),
                FontSource::File(path) => self.add_font_file(path),
            });
        }
        added
    }

    /// Counts the changes that may change which face draws a text: an addition of faces, other
    /// fallback families. A cache of what was laid out or shaped keys on it; 0 for an empty
    /// collection, and a call that changes nothing leaves it.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn face_count(&self) -> usize {
        self.faces.len()
    }

    pub fn face_info(&self, face: FaceId) -> &FaceInfo {
        static NONE: FaceInfo = FaceInfo {
            family: String::new(),
            postscript_name: String::new(),
            weight: FontWeight::NORMAL,
            style: FontStyle::Normal,
            monospace: false,
        };
        self.face(face).map_or(&NONE, |f| &f.info)
    }

    /// CSS font matching (https://www.w3.org/TR/css-fonts-4/#font-style-matching) within a
    /// family (compared case-insensitively): the style first, then the nearest weight. `NO_FACE`
    /// when the family is unknown.
    pub fn match_family(&self, family: &str, weight: FontWeight, style: FontStyle) -> FaceId {
        let mut cache = lock(&self.match_cache);
        if let Some(m) = cache
            .iter()
            .find(|m| m.weight == weight && m.style == style && m.key.eq_ignore_ascii_case(family))
        {
            return m.face;
        }
        let key = family_key(family);
        let candidates: Vec<(FaceId, &FaceInfo)> = self
            .faces
            .iter()
            .enumerate()
            .filter(|(_, f)| f.key == key)
            .map(|(i, f)| (i as FaceId, &f.info))
            .collect();
        let face = best_match(&candidates, weight, style);
        const MAX_MATCHES: usize = 64;
        if cache.len() >= MAX_MATCHES {
            cache.clear();
        }
        cache.push(Matched {
            key,
            weight,
            style,
            face,
        });
        face
    }

    /// Families tried, in order, for a character the requested face lacks.
    pub fn set_fallback_families<S: AsRef<str>>(&mut self, families: &[S]) {
        let keys: Vec<String> = families.iter().map(|f| family_key(f.as_ref())).collect();
        if keys == self.fallback_keys {
            return;
        }
        self.fallback_keys = keys;
        lock(&self.fallback_cache).clear();
        self.generation += 1;
    }

    /// A face with a glyph for `c`: `preferred` if it has one, else the best match of
    /// `preferred`'s weight and style in the fallback families, else any face that has it;
    /// `NO_FACE` when none does. Results are cached.
    pub fn face_for(&self, c: char, preferred: FaceId) -> FaceId {
        let pref = self.face(preferred);
        if pref.is_some() && self.has_glyph(preferred, c) {
            return preferred;
        }
        let preferred = if pref.is_some() { preferred } else { NO_FACE };
        let key = (c as u64) << 32 | preferred as u64;
        if let Some(&face) = lock(&self.fallback_cache).get(&key) {
            return face;
        }
        let (weight, style) = pref.map_or((FontWeight::NORMAL, FontStyle::Normal), |f| {
            (f.info.weight, f.info.style)
        });
        let mut found = NO_FACE;
        for family in &self.fallback_keys {
            let candidates: Vec<(FaceId, &FaceInfo)> = self
                .faces
                .iter()
                .enumerate()
                .filter(|(i, f)| f.key == *family && self.has_glyph(*i as FaceId, c))
                .map(|(i, f)| (i as FaceId, &f.info))
                .collect();
            found = best_match(&candidates, weight, style);
            if found != NO_FACE {
                break;
            }
        }
        if found == NO_FACE {
            found = (0..self.faces.len() as FaceId)
                .find(|&f| self.has_glyph(f, c))
                .unwrap_or(NO_FACE);
        }
        lock(&self.fallback_cache).insert(key, found);
        found
    }

    pub fn has_glyph(&self, face: FaceId, c: char) -> bool {
        self.nominal_glyph(face, c).is_some()
    }

    /// The glyph the character map gives `c` (not .notdef).
    pub fn nominal_glyph(&self, face: FaceId, c: char) -> Option<u32> {
        let glyph = self.face(face)?.font.charmap().map_unicode(c)?;
        (glyph.to_u32() != 0).then_some(glyph.to_u32())
    }

    /// A glyph's advance in font units.
    pub fn h_advance(&self, face: FaceId, glyph: u32) -> f32 {
        self.face(face).map_or(0.0, |f| {
            f.font.glyph_metrics().h_advance(GlyphId::new(glyph))
        })
    }

    pub fn metrics(&self, face: FaceId) -> FontMetrics {
        self.face(face).map(|f| f.metrics).unwrap_or_default()
    }

    pub fn units_per_em(&self, face: FaceId) -> i32 {
        self.face(face).map_or(0, |f| f.upem)
    }

    /// Whether the face has colour glyphs (colour emoji: `COLR`, `CBDT` or `sbix`).
    pub fn has_color_glyphs(&self, face: FaceId) -> bool {
        self.face(face).is_some_and(|f| f.color)
    }

    /// The face's font: for the shaper and the glyph rasterizer (outlines in font units, no
    /// hinting).
    pub fn font(&self, face: FaceId) -> Option<&Font> {
        self.face(face).map(|f| &f.font)
    }

    /// The shaping plan for a face, script, language and features, made once (as HarfBuzz keeps
    /// one cached on its face).
    pub(crate) fn plan(
        &self,
        key: PlanKey,
        features: &[harfrust::Feature],
    ) -> Option<Arc<ShapePlan>> {
        let font = &self.face(key.face)?.font;
        let mut plans = lock(&self.plans);
        if let Some(plan) = plans.get(&key) {
            return Some(plan.clone());
        }
        let language = Language::new(&key.language);
        let plan = Arc::new(ShapePlan::new(
            font,
            harfrust::Direction::LeftToRight,
            key.script,
            language.as_ref(),
            features,
        ));
        plans.insert(key, plan.clone());
        Some(plan)
    }
}

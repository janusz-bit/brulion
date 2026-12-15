//! What a font's character codes say (ISO 32000-1 §9.6–9.10): a /ToUnicode CMap first, else a
//! simple font's encoding (Standard, WinAnsi, MacRoman and its /Differences by glyph name), and
//! the glyphs' widths, which tell a gap between two words from the kerning inside one.

use std::collections::HashMap;

use super::reader::{Dict, Document, Object, Parser, Token, get};

/// Entries of one CMap (a hostile one cannot ask for more).
const MAX_CMAP_ENTRIES: usize = 70_000;
/// Widths of one CID font.
const MAX_CID_WIDTHS: usize = 70_000;

/// A font as the text reader needs it.
#[derive(Debug, Default)]
pub(super) struct Font {
    /// A Type0 font: codes of more than one byte.
    composite: bool,
    /// The lengths of the codes a composite font's CMap names (empty: two bytes each).
    code_ranges: Vec<CodeRange>,
    /// Two-byte codes are UTF-16 already (a predefined "…-UCS2-H" / "…-UTF16-H" CMap).
    codes_are_utf16: bool,
    /// Code → its text.
    to_unicode: HashMap<u32, Box<str>>,
    /// A simple font's 256 codes (empty for a code the encoding has not).
    encoding: Vec<Box<str>>,
    widths: Widths,
}

#[derive(Debug, Clone, Copy)]
struct CodeRange {
    bytes: usize,
    low: u32,
    high: u32,
}

#[derive(Debug, Default)]
enum Widths {
    /// None given (one of the 14 standard fonts, a Type 3 font): about half an em each.
    #[default]
    Unknown,
    Simple {
        first: u32,
        widths: Vec<f32>,
        missing: f32,
    },
    Cid {
        default: f32,
        of: HashMap<u32, f32>,
    },
}

/// One code of a shown string.
pub(super) struct Glyph<'a> {
    pub text: &'a str,
    /// In thousandths of the font's size; `None` when the font gives no widths.
    pub width: Option<f32>,
    /// The single byte 32, which /Tw (word spacing) widens.
    pub is_space_code: bool,
}

impl Font {
    pub fn read(doc: &mut Document<'_>, font: &Dict) -> Font {
        let mut out = Font::default();
        let subtype = get(Some(font), "Subtype");
        out.composite = subtype.is_name("Type0");
        let to_unicode = get(Some(font), "ToUnicode");
        if let Some(r) = to_unicode.reference()
            && let Some(data) = doc.stream_data(r.num)
        {
            let cmap = CMap::parse(&data);
            out.to_unicode = cmap.to_unicode;
            if out.composite {
                out.code_ranges = cmap.code_ranges;
            }
        }
        if out.composite {
            out.read_composite(doc, font);
        } else {
            out.read_simple(doc, font, &subtype);
        }
        out
    }

    fn read_composite(&mut self, doc: &mut Document<'_>, font: &Dict) {
        let encoding = get(Some(font), "Encoding");
        if let Some(r) = encoding.reference() {
            match doc.resolve(&encoding) {
                Object::Name(name) => self.predefined_cmap(&name),
                _ => {
                    // An embedded CMap: its code space tells the codes' lengths.
                    if let Some(data) = doc.stream_data(r.num) {
                        let ranges = CMap::parse(&data).code_ranges;
                        if !ranges.is_empty() {
                            self.code_ranges = ranges;
                        }
                    }
                }
            }
        } else if let Some(name) = encoding.name() {
            self.predefined_cmap(name);
        }
        let descendants = doc.value(Some(font), "DescendantFonts");
        let first = descendants
            .array()
            .and_then(|a| a.first().cloned())
            .unwrap_or_default();
        let cid_font = doc.resolve(&first);
        let Some(cid) = cid_font.dict() else {
            return;
        };
        let default = doc
            .value(Some(cid), "DW")
            .number()
            .map_or(1000.0, |n| n as f32);
        let mut of = HashMap::new();
        let w = doc.value(Some(cid), "W");
        if let Some(items) = w.array() {
            let items: Vec<Object> = items.iter().map(|o| doc.resolve(o)).collect();
            let mut i = 0;
            while i < items.len() && of.len() < MAX_CID_WIDTHS {
                let Some(first) = items[i].number() else {
                    break;
                };
                let first = first.max(0.0) as u32;
                match items.get(i + 1) {
                    // c [w1 w2 …]
                    Some(Object::Array(list)) => {
                        for (k, width) in list.iter().enumerate() {
                            if of.len() >= MAX_CID_WIDTHS {
                                break;
                            }
                            if let Some(width) = doc.resolve(width).number() {
                                of.insert(first.saturating_add(k as u32), width as f32);
                            }
                        }
                        i += 2;
                    }
                    // c_first c_last w
                    Some(Object::Number(last)) => {
                        let last = last.max(0.0) as u32;
                        let width = items.get(i + 2).and_then(Object::number).unwrap_or(0.0);
                        for code in first..=last.min(first.saturating_add(MAX_CID_WIDTHS as u32)) {
                            if of.len() >= MAX_CID_WIDTHS {
                                break;
                            }
                            of.insert(code, width as f32);
                        }
                        i += 3;
                    }
                    _ => break,
                }
            }
        }
        self.widths = Widths::Cid { default, of };
    }

    /// A predefined CMap named by /Encoding: Identity and nearly all the others have two-byte
    /// codes; the Unicode ones are their own text.
    fn predefined_cmap(&mut self, name: &[u8]) {
        let name = String::from_utf8_lossy(name);
        self.codes_are_utf16 = name.contains("UCS2") || name.contains("UTF16");
    }

    fn read_simple(&mut self, doc: &mut Document<'_>, font: &Dict, subtype: &Object) {
        let encoding = doc.value(Some(font), "Encoding");
        let base_name = match &encoding {
            Object::Name(name) => Some(name.to_vec()),
            Object::Dict(d) => doc
                .value(Some(d), "BaseEncoding")
                .name()
                .map(<[u8]>::to_vec),
            _ => None,
        };
        let mut table = match base_name.as_deref() {
            Some(b"WinAnsiEncoding") => win_ansi(),
            Some(b"MacRomanEncoding") => mac_roman(),
            Some(b"StandardEncoding") => standard(),
            // No encoding named: a TrueType font's is the platform's, a Type 1 font's its own
            // (Standard for the Latin text fonts).
            _ if subtype.is_name("TrueType") => win_ansi(),
            _ => standard(),
        };
        if let Some(d) = encoding.dict() {
            let differences = doc.value(Some(d), "Differences");
            let mut code = 0usize;
            for item in differences.array().unwrap_or_default() {
                match doc.resolve(item) {
                    Object::Number(n) => code = n.max(0.0) as usize,
                    Object::Name(name) => {
                        if code < 256 {
                            table[code] = glyph_text(&name).into();
                        }
                        code += 1;
                    }
                    _ => {}
                }
            }
        }
        self.encoding = table;

        let widths = doc.value(Some(font), "Widths");
        if let Some(items) = widths.array() {
            let first = doc
                .value(Some(font), "FirstChar")
                .number()
                .map_or(0, |n| n.max(0.0) as u32);
            let descriptor = doc.value(Some(font), "FontDescriptor");
            let missing = doc
                .value(descriptor.dict(), "MissingWidth")
                .number()
                .map_or(0.0, |n| n as f32);
            // (A Type 3 font's widths are in its glyph space, not thousandths: not used.)
            if !subtype.is_name("Type3") {
                let widths: Vec<f32> = items
                    .iter()
                    .take(256)
                    .map(|w| doc.resolve(w).number().unwrap_or(0.0) as f32)
                    .collect();
                self.widths = Widths::Simple {
                    first,
                    widths,
                    missing,
                };
            }
        }
    }

    /// Every code of `bytes` in its order.
    pub fn glyphs(&self, bytes: &[u8], each: &mut dyn FnMut(Glyph<'_>)) {
        let mut at = 0;
        let mut utf16 = [0u8; 4];
        while at < bytes.len() {
            let (code, length) = self.code_at(&bytes[at..]);
            at += length;
            let width = self.width_of(code);
            let is_space_code = length == 1 && code == 32;
            if let Some(text) = self.to_unicode.get(&code) {
                each(Glyph {
                    text,
                    width,
                    is_space_code,
                });
                continue;
            }
            let text: &str = if self.composite {
                match char::from_u32(code).filter(|_| self.codes_are_utf16) {
                    Some(c) => c.encode_utf8(&mut utf16),
                    None => "",
                }
            } else {
                self.encoding.get(code as usize).map_or("", |t| &**t)
            };
            each(Glyph {
                text,
                width,
                is_space_code,
            });
        }
    }

    /// The code at the start of `bytes` and its length (at least one byte).
    fn code_at(&self, bytes: &[u8]) -> (u32, usize) {
        if !self.composite {
            return (u32::from(bytes[0]), 1);
        }
        let value = |n: usize| {
            bytes[..n]
                .iter()
                .fold(0u32, |v, &b| (v << 8) | u32::from(b))
        };
        for length in 1..=bytes.len().min(4) {
            let code = value(length);
            if self
                .code_ranges
                .iter()
                .any(|r| r.bytes == length && (r.low..=r.high).contains(&code))
            {
                return (code, length);
            }
        }
        let length = bytes.len().min(2);
        (value(length), length)
    }

    fn width_of(&self, code: u32) -> Option<f32> {
        match &self.widths {
            Widths::Unknown => None,
            Widths::Simple {
                first,
                widths,
                missing,
            } => Some(
                code.checked_sub(*first)
                    .and_then(|i| widths.get(i as usize).copied())
                    .unwrap_or(*missing),
            ),
            Widths::Cid { default, of } => Some(of.get(&code).copied().unwrap_or(*default)),
        }
    }
}

/// What a CMap stream says: the code space and, for a /ToUnicode one, each code's text.
#[derive(Debug, Default)]
struct CMap {
    code_ranges: Vec<CodeRange>,
    to_unicode: HashMap<u32, Box<str>>,
    /// Entries written so far, the ones written over too (ranges naming the same codes again
    /// and again must end).
    written: usize,
}

/// The section of a CMap being read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    CodeSpace,
    BfChar,
    BfRange,
}

fn code_of(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .take(4)
        .fold(0u32, |v, &b| (v << 8) | u32::from(b))
}

/// The text of a CMap's destination: UTF-16BE (a lone surrogate is left out).
fn utf16be(bytes: &[u8]) -> String {
    let units = bytes
        .chunks(2)
        .map(|pair| u16::from_be_bytes([pair[0], pair.get(1).copied().unwrap_or(0)]));
    char::decode_utf16(units).filter_map(Result::ok).collect()
}

impl CMap {
    fn parse(data: &[u8]) -> CMap {
        let mut out = CMap::default();
        let mut p = Parser::tokens(data);
        let mut operands: Vec<Object> = Vec::new();
        // Inside "begin… end…": which section.
        let mut section: Option<Section> = None;
        loop {
            match p.token() {
                Token::End => break,
                Token::Operand(o) => {
                    if operands.len() < 3 {
                        operands.push(o);
                    }
                    match section {
                        Some(Section::CodeSpace) if operands.len() == 2 => {
                            out.code_space(&mut operands);
                        }
                        Some(Section::BfChar) if operands.len() == 2 => out.bf_char(&mut operands),
                        Some(Section::BfRange) if operands.len() == 3 => {
                            out.bf_range(&mut operands);
                        }
                        _ => {}
                    }
                }
                Token::Operator(op) => {
                    section = match op {
                        b"begincodespacerange" => Some(Section::CodeSpace),
                        b"beginbfchar" => Some(Section::BfChar),
                        b"beginbfrange" => Some(Section::BfRange),
                        _ => None,
                    };
                    operands.clear();
                }
            }
        }
        out
    }

    fn code_space(&mut self, operands: &mut Vec<Object>) {
        if let (Some(low), Some(high)) = (operands[0].string(), operands[1].string())
            && !low.is_empty()
            && low.len() <= 4
            && self.code_ranges.len() < 256
        {
            self.code_ranges.push(CodeRange {
                bytes: low.len(),
                low: code_of(low),
                high: code_of(high),
            });
        }
        operands.clear();
    }

    /// False once the CMap's budget of entries is spent.
    fn insert(&mut self, code: u32, text: String) -> bool {
        if self.written >= 2 * MAX_CMAP_ENTRIES || self.to_unicode.len() >= MAX_CMAP_ENTRIES {
            return false;
        }
        self.written += 1;
        self.to_unicode.insert(code, text.into());
        true
    }

    fn bf_char(&mut self, operands: &mut Vec<Object>) {
        if let (Some(source), Some(text)) = (operands[0].string(), operands[1].string()) {
            self.insert(code_of(source), utf16be(text));
        }
        operands.clear();
    }

    fn bf_range(&mut self, operands: &mut Vec<Object>) {
        if let (Some(low), Some(high)) = (operands[0].string(), operands[1].string()) {
            let (low, high) = (code_of(low), code_of(high));
            let span = high.saturating_sub(low).min(MAX_CMAP_ENTRIES as u32);
            match &operands[2] {
                // <lo> <hi> <first text>: the last unit grows with the code.
                Object::Str(first) => {
                    let mut units: Vec<u16> = first
                        .chunks(2)
                        .map(|pair| {
                            u16::from_be_bytes([pair[0], pair.get(1).copied().unwrap_or(0)])
                        })
                        .collect();
                    if let Some(base) = units.last().copied() {
                        let last = units.len() - 1;
                        for i in 0..=span {
                            if high < low {
                                break;
                            }
                            units[last] = base.wrapping_add(i as u16);
                            let text: String = char::decode_utf16(units.iter().copied())
                                .filter_map(Result::ok)
                                .collect();
                            if !self.insert(low + i, text) {
                                break;
                            }
                        }
                    }
                }
                // <lo> <hi> [<text> <text> …]: one for each code.
                Object::Array(texts) => {
                    for (i, text) in texts.iter().enumerate().take(span as usize + 1) {
                        if let Some(text) = text.string()
                            && !self.insert(low.saturating_add(i as u32), utf16be(text))
                        {
                            break;
                        }
                    }
                }
                _ => {}
            }
        }
        operands.clear();
    }
}

// ---- Encodings --------------------------------------------------------------------------------

/// U+0020…U+007E by glyph name, in the order of the codes.
const ASCII_NAMES: &str = "space exclam quotedbl numbersign dollar percent ampersand quotesingle \
parenleft parenright asterisk plus comma hyphen period slash zero one two three four five six \
seven eight nine colon semicolon less equal greater question at A B C D E F G H I J K L M N O P \
Q R S T U V W X Y Z bracketleft backslash bracketright asciicircum underscore grave a b c d e f \
g h i j k l m n o p q r s t u v w x y z braceleft bar braceright asciitilde";

/// U+00A0…U+00FF by glyph name.
const LATIN1_NAMES: &str = "nbspace exclamdown cent sterling currency yen brokenbar section \
dieresis copyright ordfeminine guillemotleft logicalnot sfthyphen registered macron degree \
plusminus twosuperior threesuperior acute mu paragraph periodcentered cedilla onesuperior \
ordmasculine guillemotright onequarter onehalf threequarters questiondown Agrave Aacute \
Acircumflex Atilde Adieresis Aring AE Ccedilla Egrave Eacute Ecircumflex Edieresis Igrave Iacute \
Icircumflex Idieresis Eth Ntilde Ograve Oacute Ocircumflex Otilde Odieresis multiply Oslash \
Ugrave Uacute Ucircumflex Udieresis Yacute Thorn germandbls agrave aacute acircumflex atilde \
adieresis aring ae ccedilla egrave eacute ecircumflex edieresis igrave iacute icircumflex \
idieresis eth ntilde ograve oacute ocircumflex otilde odieresis divide oslash ugrave uacute \
ucircumflex udieresis yacute thorn ydieresis";

/// U+0100…U+017F by glyph name.
const LATIN_EXTENDED_A_NAMES: &str = "Amacron amacron Abreve abreve Aogonek aogonek Cacute cacute \
Ccircumflex ccircumflex Cdotaccent cdotaccent Ccaron ccaron Dcaron dcaron Dcroat dcroat Emacron \
emacron Ebreve ebreve Edotaccent edotaccent Eogonek eogonek Ecaron ecaron Gcircumflex \
gcircumflex Gbreve gbreve Gdotaccent gdotaccent Gcommaaccent gcommaaccent Hcircumflex \
hcircumflex Hbar hbar Itilde itilde Imacron imacron Ibreve ibreve Iogonek iogonek Idotaccent \
dotlessi IJ ij Jcircumflex jcircumflex Kcommaaccent kcommaaccent kgreenlandic Lacute lacute \
Lcommaaccent lcommaaccent Lcaron lcaron Ldot ldot Lslash lslash Nacute nacute Ncommaaccent \
ncommaaccent Ncaron ncaron napostrophe Eng eng Omacron omacron Obreve obreve Ohungarumlaut \
ohungarumlaut OE oe Racute racute Rcommaaccent rcommaaccent Rcaron rcaron Sacute sacute \
Scircumflex scircumflex Scedilla scedilla Scaron scaron Tcommaaccent tcommaaccent Tcaron tcaron \
Tbar tbar Utilde utilde Umacron umacron Ubreve ubreve Uring uring Uhungarumlaut uhungarumlaut \
Uogonek uogonek Wcircumflex wcircumflex Ycircumflex ycircumflex Ydieresis Zacute zacute \
Zdotaccent zdotaccent Zcaron zcaron longs";

/// U+0391…U+03C9 by glyph name ("-" where the block has no letter).
const GREEK_NAMES: &str = "Alpha Beta Gamma Deltagreek Epsilon Zeta Eta Theta Iota Kappa Lambda \
Mu Nu Xi Omicron Pi Rho - Sigma Tau Upsilon Phi Chi Psi Omegagreek Iotadieresis Upsilondieresis \
alphatonos epsilontonos etatonos iotatonos upsilondieresistonos alpha beta gamma delta epsilon \
zeta eta theta iota kappa lambda mugreek nu xi omicron pi rho sigma1 sigma tau upsilon phi chi \
psi omega";

/// The other names of the Adobe Glyph List that Latin text fonts use.
const OTHER_NAMES: [(&str, &str); 66] = [
    ("quoteright", "\u{2019}"),
    ("quoteleft", "\u{2018}"),
    ("quotedblleft", "\u{201C}"),
    ("quotedblright", "\u{201D}"),
    ("quotesinglbase", "\u{201A}"),
    ("quotedblbase", "\u{201E}"),
    ("endash", "\u{2013}"),
    ("emdash", "\u{2014}"),
    ("bullet", "\u{2022}"),
    ("ellipsis", "\u{2026}"),
    ("dagger", "\u{2020}"),
    ("daggerdbl", "\u{2021}"),
    ("perthousand", "\u{2030}"),
    ("guilsinglleft", "\u{2039}"),
    ("guilsinglright", "\u{203A}"),
    ("fraction", "\u{2044}"),
    ("Euro", "\u{20AC}"),
    ("euro", "\u{20AC}"),
    ("trademark", "\u{2122}"),
    ("minus", "\u{2212}"),
    ("fi", "fi"),
    ("fl", "fl"),
    ("ff", "ff"),
    ("ffi", "ffi"),
    ("ffl", "ffl"),
    ("florin", "\u{0192}"),
    ("circumflex", "\u{02C6}"),
    ("tilde", "\u{02DC}"),
    ("caron", "\u{02C7}"),
    ("breve", "\u{02D8}"),
    ("dotaccent", "\u{02D9}"),
    ("ring", "\u{02DA}"),
    ("ogonek", "\u{02DB}"),
    ("hungarumlaut", "\u{02DD}"),
    ("Scommaaccent", "\u{0218}"),
    ("scommaaccent", "\u{0219}"),
    ("Tcedilla", "\u{0162}"),
    ("tcedilla", "\u{0163}"),
    ("Gcedilla", "\u{0122}"),
    ("gcedilla", "\u{0123}"),
    ("Kcedilla", "\u{0136}"),
    ("kcedilla", "\u{0137}"),
    ("Lcedilla", "\u{013B}"),
    ("lcedilla", "\u{013C}"),
    ("Ncedilla", "\u{0145}"),
    ("ncedilla", "\u{0146}"),
    ("Rcedilla", "\u{0156}"),
    ("rcedilla", "\u{0157}"),
    ("Dslash", "\u{0110}"),
    ("dmacron", "\u{0111}"),
    ("Zdot", "\u{017B}"),
    ("zdot", "\u{017C}"),
    ("Idot", "\u{0130}"),
    ("nonbreakingspace", "\u{00A0}"),
    ("softhyphen", "\u{00AD}"),
    ("Delta", "\u{2206}"),
    ("Omega", "\u{2126}"),
    ("partialdiff", "\u{2202}"),
    ("summation", "\u{2211}"),
    ("product", "\u{220F}"),
    ("radical", "\u{221A}"),
    ("infinity", "\u{221E}"),
    ("approxequal", "\u{2248}"),
    ("notequal", "\u{2260}"),
    ("lessequal", "\u{2264}"),
    ("greaterequal", "\u{2265}"),
];

fn positional(names: &str, first: u32, name: &str) -> Option<char> {
    names
        .split_ascii_whitespace()
        .position(|n| n == name)
        .and_then(|i| char::from_u32(first + i as u32))
}

/// The text a glyph's name stands for (Adobe Glyph List Specification §2: "uniXXXX", "uXXXX",
/// parts joined by "_", a suffix after "."); empty for a name not known.
pub(super) fn glyph_text(name: &[u8]) -> String {
    let Ok(name) = std::str::from_utf8(name) else {
        return String::new();
    };
    let name = name.split('.').next().unwrap_or_default();
    name.split('_').filter_map(glyph_part).collect()
}

fn glyph_part(name: &str) -> Option<String> {
    if let Some((_, text)) = OTHER_NAMES.iter().find(|(n, _)| *n == name) {
        return Some((*text).to_owned());
    }
    if let Some(c) = positional(ASCII_NAMES, 0x20, name)
        .or_else(|| positional(LATIN1_NAMES, 0xA0, name))
        .or_else(|| positional(LATIN_EXTENDED_A_NAMES, 0x100, name))
        .or_else(|| positional(GREEK_NAMES, 0x391, name).filter(|_| name != "-"))
    {
        return Some(c.to_string());
    }
    let hex = |digits: &str| {
        (digits.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| u32::from_str_radix(digits, 16).ok())
            .flatten()
    };
    // "uni" and groups of four digits: UTF-16 units.
    if let Some(digits) = name.strip_prefix("uni")
        && !digits.is_empty()
        && digits.len() % 4 == 0
        && digits.is_ascii()
    {
        let units: Option<Vec<u16>> = (0..digits.len() / 4)
            .map(|i| hex(&digits[i * 4..i * 4 + 4]).map(|v| v as u16))
            .collect();
        return units.map(|u| {
            char::decode_utf16(u)
                .filter_map(Result::ok)
                .collect::<String>()
        });
    }
    // "u" and four to six digits: one character.
    if let Some(digits) = name.strip_prefix('u')
        && (4..=6).contains(&digits.len())
    {
        return hex(digits).and_then(char::from_u32).map(String::from);
    }
    None
}

fn ascii_table() -> Vec<Box<str>> {
    (0..256u32)
        .map(|code| match code {
            0x20..=0x7E => char::from_u32(code).map(String::from).unwrap_or_default(),
            _ => String::new(),
        })
        .map(String::into_boxed_str)
        .collect()
}

fn with_high_half(mut table: Vec<Box<str>>, first: usize, high: &str) -> Vec<Box<str>> {
    for (i, c) in high.chars().enumerate() {
        if first + i < 256 && c != '\u{FFFF}' {
            table[first + i] = c.to_string().into();
        }
    }
    table
}

/// WinAnsiEncoding: Windows code page 1252 (a code it leaves out is a bullet).
fn win_ansi() -> Vec<Box<str>> {
    const HIGH: &str = "\u{20AC}\u{2022}\u{201A}\u{0192}\u{201E}\u{2026}\u{2020}\u{2021}\u{02C6}\
\u{2030}\u{0160}\u{2039}\u{0152}\u{2022}\u{017D}\u{2022}\u{2022}\u{2018}\u{2019}\u{201C}\u{201D}\
\u{2022}\u{2013}\u{2014}\u{02DC}\u{2122}\u{0161}\u{203A}\u{0153}\u{2022}\u{017E}\u{0178}";
    let mut table = with_high_half(ascii_table(), 0x80, HIGH);
    for code in 0xA0..=0xFFu32 {
        table[code as usize] = char::from_u32(code)
            .map(String::from)
            .unwrap_or_default()
            .into();
    }
    table
}

/// MacRomanEncoding: Mac OS Roman.
fn mac_roman() -> Vec<Box<str>> {
    const HIGH: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø¿¡¬√ƒ≈∆«»…\u{00A0}\
ÀÃÕŒœ–—“”‘’÷◊ÿŸ⁄€‹›ﬁﬂ‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔ\u{FFFF}ÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ";
    let mut table = with_high_half(ascii_table(), 0x80, HIGH);
    table[0xDE] = "fi".into();
    table[0xDF] = "fl".into();
    table
}

/// StandardEncoding: Adobe's, of the Type 1 text fonts.
fn standard() -> Vec<Box<str>> {
    const HIGH: [(usize, &str); 50] = [
        (0x27, "\u{2019}"),
        (0x60, "\u{2018}"),
        (0xA1, "\u{00A1}"),
        (0xA2, "\u{00A2}"),
        (0xA3, "\u{00A3}"),
        (0xA4, "\u{2044}"),
        (0xA5, "\u{00A5}"),
        (0xA6, "\u{0192}"),
        (0xA7, "\u{00A7}"),
        (0xA8, "\u{00A4}"),
        (0xA9, "'"),
        (0xAA, "\u{201C}"),
        (0xAB, "\u{00AB}"),
        (0xAC, "\u{2039}"),
        (0xAD, "\u{203A}"),
        (0xAE, "fi"),
        (0xAF, "fl"),
        (0xB1, "\u{2013}"),
        (0xB2, "\u{2020}"),
        (0xB3, "\u{2021}"),
        (0xB4, "\u{00B7}"),
        (0xB6, "\u{00B6}"),
        (0xB7, "\u{2022}"),
        (0xB8, "\u{201A}"),
        (0xB9, "\u{201E}"),
        (0xBA, "\u{201D}"),
        (0xBB, "\u{00BB}"),
        (0xBC, "\u{2026}"),
        (0xBD, "\u{2030}"),
        (0xBF, "\u{00BF}"),
        (0xC1, "`"),
        (0xC2, "\u{00B4}"),
        (0xC3, "\u{02C6}"),
        (0xC4, "\u{02DC}"),
        (0xC5, "\u{00AF}"),
        (0xC6, "\u{02D8}"),
        (0xC7, "\u{02D9}"),
        (0xC8, "\u{00A8}"),
        (0xCA, "\u{02DA}"),
        (0xCB, "\u{00B8}"),
        (0xCD, "\u{02DD}"),
        (0xCE, "\u{02DB}"),
        (0xCF, "\u{02C7}"),
        (0xD0, "\u{2014}"),
        (0xE1, "\u{00C6}"),
        (0xE8, "\u{0141}"),
        (0xE9, "\u{00D8}"),
        (0xEA, "\u{0152}"),
        (0xF1, "\u{00E6}"),
        (0xF8, "\u{0142}"),
    ];
    let mut table = ascii_table();
    for (code, text) in HIGH {
        table[code] = text.into();
    }
    table[0xE3] = "\u{00AA}".into();
    table[0xEB] = "\u{00BA}".into();
    table[0xF5] = "\u{0131}".into();
    table[0xF9] = "\u{00F8}".into();
    table[0xFA] = "\u{0153}".into();
    table[0xFB] = "\u{00DF}".into();
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyph_names_give_their_text() {
        for (name, text) in [
            ("aogonek", "ą"),
            ("cacute", "ć"),
            ("eogonek", "ę"),
            ("lslash", "ł"),
            ("nacute", "ń"),
            ("oacute", "ó"),
            ("sacute", "ś"),
            ("zacute", "ź"),
            ("zdotaccent", "ż"),
            ("Zdotaccent", "Ż"),
            ("Lslash", "Ł"),
            ("germandbls", "ß"),
            ("udieresis", "ü"),
            ("space", " "),
            ("A", "A"),
            ("asciitilde", "~"),
            ("ydieresis", "ÿ"),
            ("longs", "ſ"),
            ("Ydieresis", "Ÿ"),
            ("omega", "ω"),
            ("Alpha", "Α"),
            ("Sigma", "Σ"),
            ("fi", "fi"),
            ("f_f_i", "ffi"),
            ("uni017C", "ż"),
            ("uni0041030A", "A\u{30A}"),
            ("u1F600", "😀"),
            ("a.sc", "a"),
            ("emdash", "—"),
            ("-", ""),
            ("nosuchglyph", ""),
            ("uniZZZZ", ""),
        ] {
            assert_eq!(glyph_text(name.as_bytes()), text, "{name}");
        }
    }

    #[test]
    fn the_name_lists_fill_their_blocks() {
        assert_eq!(ASCII_NAMES.split_ascii_whitespace().count(), 0x7F - 0x20);
        assert_eq!(LATIN1_NAMES.split_ascii_whitespace().count(), 0x100 - 0xA0);
        assert_eq!(
            LATIN_EXTENDED_A_NAMES.split_ascii_whitespace().count(),
            0x180 - 0x100
        );
        assert_eq!(GREEK_NAMES.split_ascii_whitespace().count(), 0x3CA - 0x391);
    }

    #[test]
    fn the_base_encodings_hold_their_letters() {
        let win = win_ansi();
        assert_eq!(&*win[0x41], "A");
        assert_eq!(&*win[0x80], "€");
        assert_eq!(&*win[0x9C], "œ");
        assert_eq!(&*win[0xF3], "ó");
        assert_eq!(&*win[0x27], "'");
        let mac = mac_roman();
        assert_eq!(&*mac[0x80], "Ä");
        assert_eq!(&*mac[0xA7], "ß");
        assert_eq!(&*mac[0xD0], "–");
        assert_eq!(&*mac[0xDE], "fi");
        assert_eq!(&*mac[0xFF], "ˇ");
        assert_eq!(&*mac[0xF0], "");
        let standard = standard();
        assert_eq!(&*standard[0x27], "’");
        assert_eq!(&*standard[0xF8], "ł");
        assert_eq!(&*standard[0xE8], "Ł");
        assert_eq!(&*standard[0xFB], "ß");
        assert_eq!(&*standard[0x80], "");
    }

    #[test]
    fn a_to_unicode_cmap_maps_chars_and_both_kinds_of_ranges() {
        let cmap = CMap::parse(
            b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n\
              1 begincodespacerange <0000> <FFFF> endcodespacerange\n\
              2 beginbfchar <0003> <0020> <0010> <00660066> endbfchar\n\
              2 beginbfrange\n<0001> <0003> [<0057> <0142> <017C>]\n<0041> <0043> <0061>\n\
              endbfrange\n1 beginbfrange <0050> <0051> <D83DDE00> endbfrange endcmap end end",
        );
        assert_eq!(cmap.code_ranges.len(), 1);
        assert_eq!(cmap.code_ranges[0].bytes, 2);
        let text = |code: u32| cmap.to_unicode.get(&code).map(|t| t.to_string());
        assert_eq!(text(1).as_deref(), Some("W"));
        assert_eq!(text(2).as_deref(), Some("ł"));
        // (The later of two entries for a code stands.)
        assert_eq!(text(3).as_deref(), Some("ż"));
        assert_eq!(text(0x10).as_deref(), Some("ff"));
        assert_eq!(text(0x42).as_deref(), Some("b"));
        assert_eq!(text(0x43).as_deref(), Some("c"));
        assert_eq!(text(0x50).as_deref(), Some("😀"));
        assert_eq!(text(0x51).as_deref(), Some("😁"));
        assert_eq!(text(0x44), None);
    }

    #[test]
    fn a_hostile_cmap_is_bounded() {
        let mut cmap = String::from("1 beginbfrange <00000000> <FFFFFFFF> <0041> endbfrange\n");
        cmap.push_str("1 beginbfrange <0005> <0001> <0041> endbfrange\n");
        let parsed = CMap::parse(cmap.as_bytes());
        assert!(parsed.to_unicode.len() <= MAX_CMAP_ENTRIES);
        assert!(!parsed.to_unicode.is_empty());
    }
}

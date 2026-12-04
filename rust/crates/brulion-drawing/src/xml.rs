//! The drawing module's XML (`svgwrite.cpp`'s `firstStartTag`, `palette.cpp`'s `darkSvg`) over
//! Qt's `QXmlStreamReader`/`QXmlStreamWriter` as [`brulion_qxml`] ports them: the first start tag
//! of a picture ([`first_start_tag`]) and the dark copy of an SVG ([`dark_svg`]). The differential
//! test against the C++ (`tests/qt_oracle_xml.rs`) is the judge.

use brulion_qxml::{Reader, TokenType, Writer};

/// An element's start tag: its (local) name, its attributes (qualified name, value) and the
/// character offset after it (UTF-16 units, the reader's `characterOffset()`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartTag {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub end: usize,
}

/// The first start tag `text` holds (after the prolog); `None` for none or a text that is not
/// well-formed before it (`svgwrite.cpp` `firstStartTag`: a `QXmlStreamReader` on the text,
/// namespaces processed).
pub fn first_start_tag(text: &[u16]) -> Option<StartTag> {
    let mut xml = Reader::from_utf16(text);
    while !xml.at_end() {
        if xml.read_next() == TokenType::StartElement {
            return Some(StartTag {
                name: String::from_utf16_lossy(xml.name()),
                attributes: xml
                    .attributes()
                    .iter()
                    .map(|a| {
                        (
                            String::from_utf16_lossy(&a.qualified_name),
                            String::from_utf16_lossy(&a.value),
                        )
                    })
                    .collect(),
                end: xml.character_offset(),
            });
        }
    }
    None
}

/// An SVG picture with its colours as the dark theme shows them (`palette.h` `darkSvg`): read
/// token by token (namespaces not processed: names as written) and written again, colour
/// attributes, `style` attributes and style sheets mapped by [`crate::palette::dark_rgba`];
/// `None` when the bytes are no well-formed XML.
pub fn dark_svg(svg: &[u8]) -> Option<Vec<u8>> {
    let mut input = Reader::from_bytes(svg);
    input.set_namespace_processing(false);
    let mut out = Writer::new();
    let mut in_style = false;
    while !input.at_end() {
        match input.read_next() {
            TokenType::StartDocument => {
                if let Some(version) = input.document_version().filter(|v| !v.is_empty()) {
                    out.write_start_document(version);
                }
            }
            TokenType::Dtd => out.write_dtd(input.text()),
            TokenType::StartElement => {
                let name = input.qualified_name().to_vec();
                out.write_start_element(&name);
                for a in input.attributes() {
                    let value = if is_color_attribute(&a.qualified_name) {
                        dark_value(&a.value)
                    } else if eq_ascii(&a.qualified_name, "style") {
                        dark_css(&a.value)
                    } else {
                        a.value.clone()
                    };
                    out.write_attribute(&a.qualified_name, &value);
                }
                in_style = eq_ascii(&name, "style") || ends_with_ascii(&name, ":style");
            }
            TokenType::EndElement => {
                in_style = false;
                out.write_end_element();
            }
            TokenType::Characters => {
                let text = input.text();
                let text = if in_style {
                    dark_css(text)
                } else {
                    text.to_vec()
                };
                if input.is_cdata() {
                    out.write_cdata(&text);
                } else {
                    out.write_characters(&text);
                }
            }
            TokenType::Comment => out.write_comment(input.text()),
            TokenType::ProcessingInstruction => {
                out.write_processing_instruction(input.pi_target(), input.pi_data())
            }
            TokenType::EntityReference => out.write_entity_reference(input.name()),
            TokenType::EndDocument => out.write_end_document(),
            TokenType::NoToken | TokenType::Invalid => {}
        }
    }
    if input.has_error() {
        return None;
    }
    Some(out.into_bytes())
}

// ---------------------------------------------------------------------------------------------
// The dark theme's colours in attributes and CSS (`palette.cpp`).

/// The colour of a presentation attribute in the dark theme; anything but a colour as it is.
fn dark_value(value: &[u16]) -> Vec<u16> {
    let Ok(text) = String::from_utf16(value) else {
        return value.to_vec(); // (a lone surrogate: no colour)
    };
    match crate::palette::parse_color(&text) {
        Some(c) => crate::palette::color_name(crate::palette::dark_rgba(c))
            .encode_utf16()
            .collect(),
        None => value.to_vec(),
    }
}

/// `\w` of PCRE2 without UCP (QRegularExpression's default): ASCII letters, digits, `_`.
fn is_word(c: u16) -> bool {
    c < 0x80 && (c as u8).is_ascii_alphanumeric() || c == u16::from(b'_')
}

/// `\s` of PCRE2 without UCP: space, \t, \n, \v, \f, \r.
fn is_pcre_space(c: u16) -> bool {
    matches!(c, 0x20 | 0x09..=0x0d)
}

/// The colours of CSS declarations (a style sheet, a `style` attribute) in the dark theme: the
/// C++'s regular expression
/// `(?<![\w-])(fill|stroke|stop-color|flood-color|lighting-color|color)(\s*:\s*)(#[0-9A-Fa-f]{3,8})(?![0-9A-Za-z_-])`
/// matched by hand (at a position at most one name matches, and the hex digits must be all the
/// run of them: a shorter match is always followed by one more digit).
fn dark_css(css: &[u16]) -> Vec<u16> {
    const NAMES: [&str; 6] = [
        "fill",
        "stroke",
        "stop-color",
        "flood-color",
        "lighting-color",
        "color",
    ];
    let mut out = Vec::with_capacity(css.len());
    let mut done = 0;
    let mut at = 0;
    'search: while at < css.len() {
        let start = at;
        at += 1;
        if start > 0 && (is_word(css[start - 1]) || css[start - 1] == u16::from(b'-')) {
            continue;
        }
        let Some(name) = NAMES.iter().find(|n| starts_with_ascii(&css[start..], n)) else {
            continue;
        };
        let mut i = start + name.len();
        while i < css.len() && is_pcre_space(css[i]) {
            i += 1;
        }
        if css.get(i) != Some(&u16::from(b':')) {
            continue;
        }
        i += 1;
        while i < css.len() && is_pcre_space(css[i]) {
            i += 1;
        }
        if css.get(i) != Some(&u16::from(b'#')) {
            continue;
        }
        let hash = i;
        i += 1;
        while i < css.len() && css[i] < 0x80 && (css[i] as u8).is_ascii_hexdigit() {
            i += 1;
        }
        let digits = i - hash - 1;
        if !(3..=8).contains(&digits) {
            continue;
        }
        if let Some(&next) = css.get(i)
            && (is_word(next) || next == u16::from(b'-'))
        {
            continue 'search;
        }
        out.extend_from_slice(&css[done..hash]);
        out.extend(dark_value(&css[hash..i]));
        done = i;
        at = i;
    }
    out.extend_from_slice(&css[done..]);
    out
}

fn is_color_attribute(name: &[u16]) -> bool {
    [
        "fill",
        "stroke",
        "stop-color",
        "flood-color",
        "lighting-color",
        "color",
    ]
    .iter()
    .any(|n| eq_ascii(name, n))
}

// ---------------------------------------------------------------------------------------------
// UTF-16 helpers.

fn eq_ascii(s: &[u16], ascii: &str) -> bool {
    s.len() == ascii.len() && s.iter().zip(ascii.bytes()).all(|(&a, b)| a == u16::from(b))
}

fn starts_with_ascii(s: &[u16], ascii: &str) -> bool {
    s.len() >= ascii.len() && eq_ascii(&s[..ascii.len()], ascii)
}

fn ends_with_ascii(s: &[u16], ascii: &str) -> bool {
    s.len() >= ascii.len() && eq_ascii(&s[s.len() - ascii.len()..], ascii)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn css(text: &str) -> String {
        String::from_utf16(&dark_css(&utf16(text))).unwrap()
    }

    #[test]
    fn dark_css_as_the_regular_expression() {
        let rows = [
            // (input, expected)
            (
                "color:#000;stop-color : #123;x-color:#fff",
                "color:#ededed;stop-color : #c5d4e3;x-color:#fff",
            ),
            ("#b{color:#abc}", "#b{color:#41505e}"),
            ("fill:\n#fff", "fill:\n#121212"),
            ("fill:\u{b}#fff", "fill:\u{b}#121212"), // (\s has \v)
            ("fill:\u{a0}#fff", "fill:\u{a0}#fff"),  // (no UCP: U+00A0 is no \s)
            ("background-color:#fff", "background-color:#fff"),
            ("_fill:#fff;żfill:#fff", "_fill:#fff;żfill:#121212"), // (ż is no \w)
            ("fill:#fff!important", "fill:#121212!important"),
            ("fill:#12345", "fill:#12345"), // matched, no colour
            ("fill:#123456789", "fill:#123456789"), // nine digits: no match
            ("fill:#abcg;stroke:#abc-", "fill:#abcg;stroke:#abc-"),
            ("fill:#FFFFFF80", "fill:#12121280"),
            ("stroke:#ffffff;fill:#000", "stroke:#121212;fill:#ededed"),
            ("colorcolor:#fff", "colorcolor:#fff"),
            ("", ""),
        ];
        for (input, expected) in rows {
            assert_eq!(css(input), expected, "{input:?}");
        }
    }
}

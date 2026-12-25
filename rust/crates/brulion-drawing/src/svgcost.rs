//! How much work an SVG picture is to draw. A few lines of nested `<use>` are millions of shapes: a
//! browser that shows such a picture stands still, and so does the window it is in.
//!
//! The count does not follow the picture as a browser would: whatever may name another element is
//! taken for a reference to it, however it is written, and what cannot be counted is refused.

use std::borrow::Cow;
use std::collections::HashMap;

use brulion_qxml::{Reader, TokenType};

/// What the references of a picture may add to the elements it has.
const MOST_REPEATED: u64 = 100_000;
/// The longest way from reference to reference.
const DEEPEST: usize = 32;
/// Steps of the count itself.
const MOST_STEPS: u64 = 2_000_000;
/// Pictures inside pictures.
const MOST_INSIDE: usize = 3;

const SVG_URL: &str = "data:image/svg+xml;base64,";

/// Whether the picture `url` (a data URL as [`crate::svgwrite::safe_image_data_url`] lets through)
/// is drawn in time: any but an SVG, and an SVG that does not repeat its own parts without measure.
pub fn is_drawn_in_time(url: &str) -> bool {
    url.strip_prefix(SVG_URL)
        .is_none_or(|data| added_by(data, 0).is_some())
}

/// The elements of the SVG in `base64` and what its references add; `None` when that is too much, or
/// cannot be told.
fn added_by(base64: &str, inside: usize) -> Option<u64> {
    let picture = read(&crate::base64::decode_lenient(base64.as_bytes()), inside)?;
    let all = picture.elements.len();
    let added = Count {
        picture: &picture,
        known: HashMap::new(),
        steps: 0,
    }
    .added(0, all, 0)?;
    Some(all as u64 + added)
}

/// How often what is named is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Times {
    /// For the element that names it: a mask, a `<use>`.
    Once,
    /// For each shape in that element, which take it over: a pattern, the head of an arrow.
    Shapes,
    /// At each point of those shapes: a marker.
    Points,
}

struct Element {
    /// The one after its last descendant.
    end: usize,
    /// The points of its own path.
    points: u64,
    /// It holds nothing that is drawn: a gradient.
    is_plain: bool,
    /// What the pictures in it come to.
    pictures: u64,
}

struct Reference {
    /// The element it is in, in the order of the document.
    at: usize,
    id: String,
    times: Times,
}

#[derive(Default)]
struct Picture {
    elements: Vec<Element>,
    /// (More than one with one id: which of them is meant is not looked at.)
    ids: HashMap<String, Vec<usize>>,
    /// Ordered by `at`.
    references: Vec<Reference>,
}

struct Count<'a> {
    picture: &'a Picture,
    /// What an element and all it leads to come to, by its place.
    known: HashMap<usize, u64>,
    steps: u64,
}

impl Count<'_> {
    fn step(&mut self) -> Option<()> {
        self.steps += 1;
        (self.steps <= MOST_STEPS).then_some(())
    }

    /// What the references and pictures in the elements `from..to` add; `None` for too much.
    fn added(&mut self, from: usize, to: usize, depth: usize) -> Option<u64> {
        if depth > DEEPEST {
            return None;
        }
        let picture = self.picture;
        let first = picture.references.partition_point(|r| r.at < from);
        let mut sum = 0u64;
        for reference in picture.references[first..].iter().take_while(|r| r.at < to) {
            self.step()?;
            for &target in picture.ids.get(&reference.id).into_iter().flatten() {
                self.step()?;
                let element = &picture.elements[target];
                if element.is_plain {
                    continue;
                }
                let cost = match self.known.get(&target) {
                    Some(&cost) => cost,
                    None => {
                        // (A circle never ends, and is too deep.)
                        let added = self.added(target, element.end, depth + 1)?;
                        let cost = (element.end - target) as u64 + added;
                        self.known.insert(target, cost);
                        cost
                    }
                };
                let named_by = reference.at..picture.elements[reference.at].end;
                let times = match reference.times {
                    Times::Once => 1,
                    Times::Shapes => named_by.len() as u64,
                    Times::Points => {
                        self.steps += named_by.len() as u64 / 8;
                        let own = |e: &Element| e.points.max(1);
                        picture.elements[named_by].iter().map(own).sum()
                    }
                };
                sum = sum.saturating_add(cost.saturating_mul(times));
            }
            if sum > MOST_REPEATED {
                return None;
            }
        }
        for element in &picture.elements[from..to] {
            sum = sum.saturating_add(element.pictures);
        }
        (sum <= MOST_REPEATED).then_some(sum)
    }
}

/// `None` for what is no well-formed XML, and for what the count cannot follow.
fn read(svg: &[u8], inside: usize) -> Option<Picture> {
    let mut xml = Reader::from_bytes(svg);
    xml.set_namespace_processing(false);
    let mut picture = Picture::default();
    let mut classes: Vec<(usize, String)> = Vec::new();
    let mut rules: HashMap<String, Vec<(String, Times)>> = HashMap::new();
    let mut for_all: Vec<String> = Vec::new();
    let mut open: Vec<(usize, String)> = Vec::new();
    let mut css = String::new();
    while !xml.at_end() {
        match xml.read_next() {
            TokenType::StartElement => {
                let at = picture.elements.len();
                let name = local(&String::from_utf16_lossy(xml.qualified_name()));
                let mut element = Element {
                    end: at + 1,
                    points: 0,
                    is_plain: matches!(
                        name.as_str(),
                        "lineargradient" | "radialgradient" | "stop" | "solidcolor"
                    ),
                    pictures: 0,
                };
                for a in xml.attributes() {
                    let whole = String::from_utf16_lossy(&a.qualified_name);
                    let value = String::from_utf16_lossy(&a.value);
                    let attribute = local(&whole);
                    match attribute.as_str() {
                        // (A browser knows no other id.)
                        "id" if whole == "id" => {
                            picture.ids.entry(value.clone()).or_default().push(at);
                        }
                        // (An animation may give an element another class.)
                        "class" | "to" | "from" | "by" | "values" => {
                            let names = value.split(|c: char| c.is_whitespace() || c == ';');
                            classes.extend(names.map(|class| (at, class.to_owned())));
                        }
                        "d" | "points" => element.points = points_in(&value),
                        _ => {}
                    }
                    element.pictures += pictures_in(&value, inside)?;
                    let found = if attribute == "style" {
                        declared(&value)
                    } else {
                        let times = times_of(&attribute);
                        named_in(&value).map(|id| (id, times)).collect()
                    };
                    let references = found.into_iter();
                    let references = references.map(|(id, times)| Reference { at, id, times });
                    picture.references.extend(references);
                }
                picture.elements.push(element);
                open.push((at, name));
            }
            TokenType::EndElement => {
                if let Some((at, name)) = open.pop() {
                    picture.elements[at].end = picture.elements.len();
                    if name == "style" {
                        picture.elements[at].pictures += pictures_in(&css, inside)?;
                        read_rules(&std::mem::take(&mut css), &mut rules, &mut for_all)?;
                    }
                }
            }
            TokenType::Characters => {
                if open.last().is_some_and(|(_, name)| name == "style") {
                    css += &String::from_utf16_lossy(xml.text());
                }
            }
            // (`<?xml-stylesheet?>`: rules from elsewhere.)
            TokenType::ProcessingInstruction => {
                let target = String::from_utf16_lossy(xml.pi_target());
                if target.eq_ignore_ascii_case("xml-stylesheet") {
                    return None;
                }
            }
            _ => {}
        }
    }
    if xml.has_error() {
        return None;
    }
    // A rule for whatever elements may be for every one, also inside what it names.
    let is_plain = |id: &String| {
        let targets = picture.ids.get(id).into_iter().flatten();
        targets.into_iter().all(|&at| picture.elements[at].is_plain)
    };
    if !for_all.iter().all(is_plain) {
        return None;
    }
    for (at, class) in classes {
        for (id, times) in rules.get(&class).into_iter().flatten() {
            picture.references.push(Reference {
                at,
                id: id.clone(),
                times: *times,
            });
            if picture.references.len() as u64 > MOST_STEPS {
                return None;
            }
        }
    }
    picture.references.sort_by_key(|r| r.at);
    Some(picture)
}

/// A name without its prefix, in small letters.
fn local(name: &str) -> String {
    let local = name.rsplit_once(':').map_or(name, |(_, local)| local);
    local.to_ascii_lowercase()
}

fn times_of(property: &str) -> Times {
    match property {
        "marker" | "marker-mid" => Times::Points,
        // (At its first point and at its last.)
        "marker-start" | "marker-end" | "fill" | "stroke" => Times::Shapes,
        _ => Times::Once,
    }
}

/// The points of a path or a polyline, or a few more.
fn points_in(path: &str) -> u64 {
    let mut points = 0u64;
    let mut was_number = false;
    for c in path.bytes() {
        let is_number = c.is_ascii_digit() || c == b'.';
        points += u64::from((is_number && !was_number) || (c.is_ascii_alphabetic() && c != b'e'));
        was_number = is_number;
    }
    points
}

/// The rules of a style sheet that name an element: by class, or `for_all` when they may be for any.
/// `None` for one that takes rules from elsewhere.
fn read_rules(
    css: &str,
    rules: &mut HashMap<String, Vec<(String, Times)>>,
    for_all: &mut Vec<String>,
) -> Option<()> {
    let css = without_comments(&unescaped(css));
    if css.to_ascii_lowercase().contains("@import") {
        return None;
    }
    for rule in css.split('}') {
        // (Of a nested one, `@media`, the inner selector.)
        let Some((before, body)) = rule.rsplit_once('{') else {
            // (Cut in the middle: a brace in quotes.)
            for_all.extend(named_in(rule));
            continue;
        };
        let found = declared(body);
        if found.is_empty() {
            // Declarations before a nested block are not looked for: they are for no one known.
            for_all.extend(named_in(before));
            continue;
        }
        let selector = before.rsplit(['{', ';']).next().unwrap_or_default().trim();
        let class_of = |part: &str| {
            let class = part.trim().strip_prefix('.')?;
            let is_simple = !class.is_empty()
                && class
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '-' || c == '_');
            is_simple.then(|| class.to_owned())
        };
        match selector
            .split(',')
            .map(class_of)
            .collect::<Option<Vec<_>>>()
        {
            Some(names) if before.trim() == selector => {
                for name in names {
                    rules.entry(name).or_default().extend(found.iter().cloned());
                }
            }
            _ => for_all.extend(found.into_iter().map(|(id, _)| id)),
        }
    }
    Some(())
}

/// The ids that the declarations of a `style` name.
fn declared(style: &str) -> Vec<(String, Times)> {
    let style = without_comments(&unescaped(style));
    let declarations = style.split(';').flat_map(|declaration| {
        let property = declaration.split(':').next().unwrap_or_default();
        let times = times_of(&property.trim().to_ascii_lowercase());
        named_in(declaration)
            .map(move |id| (id, times))
            .collect::<Vec<_>>()
    });
    declarations.collect()
}

/// What stands after each `#` of `value`, as it is and as an address has it. (A colour is the id of
/// nothing.)
fn named_in(value: &str) -> impl Iterator<Item = String> {
    let value = unescaped(value);
    let mut ids: Vec<String> = Vec::new();
    for text in [Cow::Borrowed(value.as_ref()), decoded(&value)] {
        for rest in text.split('#').skip(1) {
            // To the end of an address in quotes or in `url()`, and of a link that is one alone.
            for ends in [
                &[')', '"', '\'', ';'][..],
                &[')', '"', '\'', ';', ' ', '\t', '\n', '\r'],
            ] {
                let id = rest.split(ends).next().unwrap_or_default().trim();
                if !id.is_empty() && !ids.iter().any(|known| known == id) {
                    ids.push(id.to_owned());
                }
            }
        }
    }
    ids.into_iter()
}

/// `%61` as `a`.
fn decoded(value: &str) -> Cow<'_, str> {
    if !value.contains('%') {
        return Cow::Borrowed(value);
    }
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let code = bytes.get(at + 1..at + 3).filter(|_| bytes[at] == b'%');
        let code = code.and_then(|hex| u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok());
        out.push(code.unwrap_or(bytes[at]));
        at += if code.is_some() { 3 } else { 1 };
    }
    Cow::Owned(String::from_utf8_lossy(&out).into_owned())
}

/// The escapes of CSS taken away: `\61 ` is `a`, `\#` is `#`.
fn unescaped(css: &str) -> Cow<'_, str> {
    if !css.contains('\\') {
        return Cow::Borrowed(css);
    }
    let mut out = String::with_capacity(css.len());
    let mut rest = css.chars().peekable();
    while let Some(c) = rest.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let mut code = String::new();
        while code.len() < 6
            && let Some(hex) = rest.next_if(char::is_ascii_hexdigit)
        {
            code.push(hex);
        }
        if code.is_empty() {
            out.extend(rest.next().filter(|&c| c != '\n'));
        } else {
            rest.next_if(char::is_ascii_whitespace);
            let code = u32::from_str_radix(&code, 16).ok().and_then(char::from_u32);
            out.push(code.unwrap_or(char::REPLACEMENT_CHARACTER));
        }
    }
    Cow::Owned(out)
}

fn without_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some((before, comment)) = rest.split_once("/*") {
        out += before;
        rest = comment.split_once("*/").map_or("", |(_, after)| after);
    }
    out + rest
}

/// What the SVGs written out in `value` come to; `None` for one that cannot be counted, and for a
/// style sheet written out so.
fn pictures_in(value: &str, inside: usize) -> Option<u64> {
    // (Most of a large picture: no address at all, or that of a photo.)
    let has = |text: &str, what: &str| {
        text.as_bytes()
            .windows(what.len())
            .any(|w| w.eq_ignore_ascii_case(what.as_bytes()))
    };
    let start = |text: &str| text.chars().take(200).collect::<String>();
    if value.len() < 5 || !(has(value, "data") || value.contains(['\\', '%'])) {
        return Some(0);
    }
    let value = decoded(&unescaped(value))
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .collect::<String>();
    let mut sum = 0;
    for part in split_at(&value, "data:") {
        let head = start(part);
        let head = head
            .split(',')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let is_photo = [
            "image/png",
            "image/jpeg",
            "image/jpg",
            "image/gif",
            "image/webp",
        ]
        .iter()
        .any(|kind| head.starts_with(kind));
        if is_photo
            || head.starts_with("font/")
            || head.starts_with("application/") && head.contains("font")
        {
            continue;
        }
        let data = part.split_once(',')?.1;
        if inside >= MOST_INSIDE || !head.starts_with("image/svg+xml") || !head.ends_with(";base64")
        {
            return None;
        }
        let data = data.split([')', '"', '\'']).next().unwrap_or_default();
        sum += added_by(data, inside + 1)?;
    }
    Some(sum)
}

/// What comes after each `what` of `text`, in any letter case.
fn split_at<'a>(text: &'a str, what: &str) -> Vec<&'a str> {
    let found = text.as_bytes().windows(what.len()).enumerate();
    found
        .filter(|(_, w)| w.eq_ignore_ascii_case(what.as_bytes()))
        .map(|(at, _)| &text[at + what.len()..])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(svg: &str) -> String {
        format!("{SVG_URL}{}", crate::base64::encode(svg.as_bytes()))
    }

    fn is_shown(body: &str) -> bool {
        is_drawn_in_time(&url(&format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:x=\"http://www.w3.org/1999/xlink\">{body}</svg>"
        )))
    }

    /// `levels` groups, each of ten references to the one before.
    fn nested(levels: usize, reference: impl Fn(usize) -> String) -> String {
        let mut svg = String::from("<defs><g id=\"a0\"><path d=\"M0 0h1\"/></g>");
        for level in 1..=levels {
            let ten = reference(level - 1).repeat(10);
            svg += &format!("<g id=\"a{level}\">{ten}</g>");
        }
        svg + "</defs>" + &reference(levels)
    }

    /// Each of them stops a browser, or may.
    #[test]
    fn a_few_lines_that_are_millions_of_shapes_are_not_shown() {
        let ways: [fn(usize) -> String; 13] = [
            |to| format!("<use href=\"#a{to}\"/>"),
            |to| format!("<use xlink:href=\" #a{to} \"/>"),
            |to| format!("<use x:href=\"#a{to}\"/>"),
            |to| format!("<use href=\"#%61{to}\"/>"),
            |to| format!("<use><set attributeName=\"href\" to=\"#a{to}\"/></use>"),
            |to| format!("<b xml:id=\"a{to}\"/><use href=\"#a{to}\"/>"),
            |to| format!("<rect fill=\"url(#a{to})\"/>"),
            |to| format!("<rect mask=\"URL(#a{to})\"/>"),
            |to| format!("<rect mask=\"url(\\23 a{to})\"/>"),
            |to| format!("<rect style=\"mask : url( '#a{to}' )\"/>"),
            |to| format!("<rect style=\"m\\61sk:/*;*/u\\72l(#\\61 {to})\"/>"),
            |to| format!("<g clip-path=\"url(&quot;#a{to}&quot;)\"><b/></g>"),
            |to| format!("<filter><feImage href=\"#a{to}\"/></filter>"),
        ];
        for way in ways {
            assert!(!is_shown(&nested(6, way)), "{}", way(6));
            assert!(is_shown(&nested(2, way)), "{}", way(2));
        }
    }

    #[test]
    fn a_style_sheet_repeats_as_an_attribute_does() {
        let by_class = |levels: usize, rule: &dyn Fn(usize) -> String| {
            let css: String = (0..=levels).map(rule).collect();
            let shapes = nested(levels, |to| format!("<rect class=\"x c{to}\"/>"));
            format!("<style>{css}</style>{shapes}")
        };
        let set = nested(6, |to| {
            format!("<rect><set attributeName=\"class\" to=\"c{to}\"/></rect>")
        });
        let css: String = (0..=6)
            .map(|to| format!(".c{to}{{mask:url(#a{to})}}"))
            .collect();
        assert!(!is_shown(&format!("<style>{css}</style>{set}")));
        let plain = |to| format!(".c{to}{{mask:url(#a{to})}}\n");
        let listed = |to| format!(".none, .c{to} /* i */ {{ opacity:1; MASK : Url('#a{to}') }}\n");
        for rule in [&plain as &dyn Fn(usize) -> String, &listed] {
            assert!(!is_shown(&by_class(6, rule)), "{}", rule(6));
            assert!(is_shown(&by_class(2, rule)), "{}", rule(2));
        }
        // Whom these are for is not looked at.
        for rule in [
            "#b .c1{mask:url(#a1)}",
            "@media all{.c1{mask:url(#a1)}}",
            "rect{mask:url(#a1)}",
            "@import url(data:text/css;base64,AA);",
            ".c1{--x:\"}\";mask:url(#a1)}",
            ".c1{--x:\"{\";mask:url(#a1)}",
        ] {
            assert!(
                !is_shown(&format!("<style>{rule}</style><g id=\"a1\"/>")),
                "{rule}"
            );
        }
        assert!(!is_shown("<?xml-stylesheet href=\"data:text/css,\"?><b/>"));
    }

    #[test]
    fn a_marker_stands_at_each_point_and_an_arrow_has_two_ends() {
        let line = |marker: &str, points: usize| {
            format!(
                "<marker id=\"m\">{}</marker><g {marker}><path d=\"M0 0{}\"/></g>",
                "<b/>".repeat(100),
                "h1".repeat(points)
            )
        };
        for marker in ["marker-mid=\"url(#m)\"", "style=\"marker:url(#m)\""] {
            assert!(is_shown(&line(marker, 50)), "{marker}");
            assert!(!is_shown(&line(marker, 5000)), "{marker}");
        }
        for marker in [
            "marker-end=\"url(#m)\"",
            "style=\"marker-start:url(#m);marker-mid:none\"",
        ] {
            assert!(is_shown(&line(marker, 6000)), "{marker}");
        }
    }

    #[test]
    fn a_picture_that_refers_to_itself_is_not_shown_nor_what_is_no_picture() {
        assert!(!is_shown("<g id=\"a\"><use href=\"#a\"/></g>"));
        assert!(!is_shown(
            "<g id=\"a\"><use href=\"#b\"/></g><g id=\"b\"><use href=\"#a\"/></g>"
        ));
        assert!(!is_shown("<g>"));
        assert!(!is_drawn_in_time("data:image/svg+xml;base64,==="));
    }

    #[test]
    fn a_picture_in_a_picture_is_counted_with_it() {
        let inner = |body: &str| url(&format!("<svg>{body}</svg>"));
        let plain = inner("<path d=\"M0 0h9\"/>");
        let bomb = inner(&nested(6, |to| format!("<use href=\"#a{to}\"/>")));
        for (place, shown) in [(&plain, true), (&bomb, false)] {
            assert_eq!(is_shown(&format!("<image href=\"{place}\"/>")), shown);
            assert_eq!(
                is_shown(&format!(
                    "<foreignObject><img src=\"{place}\"/></foreignObject>"
                )),
                shown
            );
            let spaced = place.replacen("data:image", " DATA:\n image", 1);
            assert_eq!(is_shown(&format!("<image x:href=\"{spaced}\"/>")), shown);
        }
        assert!(!is_shown("<image href=\"data:image/svg+xml,%3Csvg/%3E\"/>"));
        let many = format!("<image href=\"{}\"/>", inner(&"<b/>".repeat(2000)));
        assert!(!is_shown(&nested(2, |to| format!(
            "{many}<use href=\"#a{to}\"/>"
        ))));
    }

    #[test]
    fn an_ordinary_picture_is_shown_as_large_as_it_is() {
        assert!(is_shown("<path d=\"M0 0h9\"/><use href=\"#niczyj\"/>"));
        assert!(is_shown(&"<path d=\"M0 0h9\"/>".repeat(200_000)));
        let legend = "<use href=\"#kropka\"/>".repeat(20_000);
        assert!(is_shown(&format!(
            "<circle id=\"kropka\" r=\"3\"/>{legend}"
        )));
        assert!(is_shown(
            "<image href=\"data:image/png;base64,iVBORw0KGgo=\"/>"
        ));
        assert!(is_drawn_in_time("data:image/png;base64,iVBORw0KGgo="));
        // As Inkscape writes it.
        let path = format!(
            "<path style=\"fill:url(#g);fill-opacity:1;marker:none\" d=\"M0 0{}\"/>",
            "h1".repeat(100)
        );
        let gradient = "<linearGradient id=\"g0\"><stop/><stop/></linearGradient>\
                        <linearGradient id=\"g\" xlink:href=\"#g0\"/>";
        assert!(is_shown(&format!("{gradient}{}", path.repeat(600))));
        // And Illustrator.
        assert!(is_shown(&format!(
            "<style type=\"text/css\">.st0{{fill:url(#g);}} .st1{{clip-path:url(#k);fill:#FFF;}}\
             rect{{fill:url(#g)}}</style>{gradient}<defs><path id=\"p\"/></defs>\
             <clipPath id=\"k\"><use xlink:href=\"#p\" style=\"overflow:visible;\"/></clipPath>{}",
            "<g class=\"st1\"><path class=\"st0\"/></g>".repeat(500)
        )));
    }

    /// The count is no work without end itself.
    #[test]
    fn many_references_and_attributes_are_counted_in_time() {
        let groups = 20_000;
        let mut svg: String = (0..groups).map(|i| format!("<g id=\"g{i}\">")).collect();
        svg += &"</g>".repeat(groups);
        svg += &(0..groups)
            .map(|i| format!("<use href=\"#g{i}\"/>"))
            .collect::<String>();
        let began = std::time::Instant::now();
        assert!(!is_shown(&svg));
        let attributes: String = (0..60_000).map(|i| format!(" a{i}=\"\"")).collect();
        assert!(is_shown(&format!("<g{attributes}/>")));
        assert!(began.elapsed().as_secs() < 20, "{:?}", began.elapsed());
    }
}

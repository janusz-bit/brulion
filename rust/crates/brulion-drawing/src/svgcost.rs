//! How much work an SVG picture is to draw. A few lines of nested `<use>` are millions of shapes: a
//! browser that shows such a picture stands still, and so does the window it is in.
//!
//! There are more ways to name another element than can be listed, so it goes the other way round: what
//! is written in the plain form the programs that make pictures use (`url(#id)`, `#id`, a rule for a
//! class) is counted, and a picture with anything else in a place that can name one is not shown.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use brulion_qxml::{Reader, TokenType};

/// What the references of a picture may add to the elements it has.
const MOST_REPEATED: u64 = 100_000;
/// The longest way from reference to reference.
const DEEPEST: usize = 32;
/// Steps of the count itself.
const MOST_STEPS: u64 = 2_000_000;
/// Pictures inside pictures.
const MOST_INSIDE: usize = 3;
/// How often the parts of a filter may be made: each goes into those that name it.
const MOST_FILTERED: u64 = 1_000;

/// A shape that is drawn with a filter, or in dashes, is the work of so many plain ones.
const FILTERED: u64 = 500;
const DASHED: u64 = 200;
/// The layers of the noise that a filter makes.
const MOST_OCTAVES: f64 = 16.0;

const SVG_URL: &str = "data:image/svg+xml;base64,";

/// Whether the picture `url` (a data URL as [`crate::svgwrite::safe_image_data_url`] lets through)
/// is drawn in time: any but an SVG, and an SVG that does not repeat its own parts without measure.
pub fn is_drawn_in_time(url: &str) -> bool {
    url.strip_prefix(SVG_URL)
        .is_none_or(|data| cost_of(data, 0).is_some())
}

/// The elements of the SVG in `base64` with all that its references add; `None` when that is too much,
/// or cannot be told.
fn cost_of(base64: &str, inside: usize) -> Option<u64> {
    if inside > MOST_INSIDE {
        return None;
    }
    let picture = read(&crate::base64::decode_lenient(base64.as_bytes()), inside)?;
    let all = picture.ends.len();
    let mut count = Count {
        picture: &picture,
        known: HashMap::new(),
        steps: 0,
    };
    Some(all as u64 + count.added(0, all, 0)?)
}

/// How often what is named is drawn.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Times {
    /// For the element that names it: a mask, a `<use>`.
    Once,
    /// For each shape in that element, which take it over: a pattern, the head of an arrow.
    Shapes,
    /// At each point of those shapes: a marker.
    Points,
    /// Once, as a filter, which is more work than its parts.
    Filter,
}

/// What a declaration or an attribute names, and how often it is drawn.
type Named = (String, Times);

struct Reference {
    /// The element it is in, in the order of the document.
    at: usize,
    /// Its place in `targets`.
    target: usize,
    times: Times,
    /// How often it is named in one place (`mask:url(#a),url(#a)`).
    count: u64,
}

struct Picture {
    /// For each element the one after its last descendant.
    ends: Vec<usize>,
    /// The elements of each id that is named, without those that hold nothing that is drawn. (More
    /// than one with one id: which of them is meant is not looked at.)
    targets: Vec<Vec<usize>>,
    /// Ordered by `at`.
    references: Vec<Reference>,
    /// Of the elements before each one: the points of their paths, the `<use>`s, what the pictures in
    /// them come to, and more.
    points: Vec<u64>,
    uses: Vec<u64>,
    pictures: Vec<u64>,
    /// The work of each, beyond that of a plain shape.
    work: Vec<u64>,
}

struct Count<'a> {
    picture: &'a Picture,
    /// What an element and all it leads to come to, by its place.
    known: HashMap<usize, u64>,
    steps: u64,
}

impl Count<'_> {
    /// What the references and pictures in the elements `from..to` add; `None` for too much.
    fn added(&mut self, from: usize, to: usize, depth: usize) -> Option<u64> {
        if depth > DEEPEST {
            return None;
        }
        let picture = self.picture;
        let first = picture.references.partition_point(|r| r.at < from);
        let mut sum = picture.pictures[to] - picture.pictures[from];
        for reference in picture.references[first..].iter().take_while(|r| r.at < to) {
            for &target in &picture.targets[reference.target] {
                self.steps += 1;
                if self.steps > MOST_STEPS {
                    return None;
                }
                let cost = match self.known.get(&target) {
                    Some(&cost) => cost,
                    None => {
                        let end = picture.ends[target];
                        // (A circle never ends, and is too deep.)
                        let cost = (end - target) as u64
                            + (picture.work[end] - picture.work[target])
                            + self.added(target, end, depth + 1)?;
                        self.known.insert(target, cost);
                        cost
                    }
                };
                let times = picture.times(reference)?.saturating_mul(reference.count);
                sum = sum.saturating_add(cost.saturating_mul(times));
            }
            if sum > MOST_REPEATED {
                return None;
            }
        }
        (sum <= MOST_REPEATED).then_some(sum)
    }
}

impl Picture {
    fn times(&self, reference: &Reference) -> Option<u64> {
        let (from, to) = (reference.at, self.ends[reference.at]);
        match reference.times {
            Times::Once => return Some(1),
            Times::Filter => return Some(FILTERED),
            _ => {}
        }
        // (What a `<use>` shows takes it over as well.)
        if self.uses[to] > self.uses[from] {
            return None;
        }
        let shapes = (to - from) as u64;
        Some(match reference.times {
            Times::Points => shapes + self.points[to] - self.points[from],
            _ => shapes,
        })
    }
}

/// What is read of a picture, before its ids are known.
#[derive(Default)]
struct Reading {
    ids: HashMap<String, Vec<usize>>,
    is_plain: Vec<bool>,
    ends: Vec<usize>,
    points: Vec<u64>,
    uses: Vec<u64>,
    pictures: Vec<u64>,
    work: Vec<u64>,
    named: Vec<(usize, Named)>,
    classes: Vec<(usize, String)>,
    sheet: Sheet,
}

/// The rules of the style sheets that name an element.
#[derive(Default)]
struct Sheet {
    by_class: HashMap<String, Vec<Rc<Vec<Named>>>>,
    /// One of them draws in dashes: whom it is for is not looked at.
    has_dashes: bool,
    /// Of rules for whatever elements else.
    others: HashSet<String>,
}

/// `None` for what is no well-formed XML, and for what the count cannot follow.
fn read(svg: &[u8], inside: usize) -> Option<Picture> {
    let mut xml = Reader::from_bytes(svg);
    xml.set_namespace_processing(false);
    let mut r = Reading {
        points: vec![0],
        uses: vec![0],
        pictures: vec![0],
        work: vec![0],
        ..Reading::default()
    };
    let mut open: Vec<(usize, String)> = Vec::new();
    let mut css = String::new();
    let mut filters: Vec<Filter> = Vec::new();
    while !xml.at_end() {
        match xml.read_next() {
            TokenType::StartElement => {
                let name = local(&String::from_utf16_lossy(xml.qualified_name()));
                let attributes: Vec<(String, String)> = xml
                    .attributes()
                    .iter()
                    .map(|a| {
                        (
                            String::from_utf16_lossy(&a.qualified_name),
                            String::from_utf16_lossy(&a.value),
                        )
                    })
                    .collect();
                r.element(&name, &attributes, inside)?;
                if name == "filter" {
                    filters.push(Filter::default());
                } else if let Some(filter) = filters.last_mut()
                    && name.starts_with("fe")
                {
                    filter.part(&name, &attributes)?;
                }
                open.push((r.ends.len() - 1, name));
            }
            TokenType::EndElement => {
                if let Some((at, name)) = open.pop() {
                    r.ends[at] = r.ends.len();
                    if name == "style" {
                        r.sheet.read(&std::mem::take(&mut css))?;
                    } else if name == "filter" {
                        filters.pop();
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
    r.finished()
}

impl Reading {
    fn element(
        &mut self,
        name: &str,
        attributes: &[(String, String)],
        inside: usize,
    ) -> Option<()> {
        let at = self.ends.len();
        // What brings another document, or changes this one: none of it is followed.
        let is_followed = !matches!(
            name,
            "set"
                | "animate"
                | "animatecolor"
                | "discard"
                | "script"
                | "iframe"
                | "object"
                | "embed"
                | "link"
                | "base"
                | "video"
                | "audio"
        );
        if !is_followed {
            return None;
        }
        let (mut points, mut pictures, mut work) = (0, 0, 0);
        for (whole, value) in attributes {
            let attribute = local(whole);
            match attribute.as_str() {
                "id" if whole == "id" => self.ids.entry(value.clone()).or_default().push(at),
                "class" => {
                    let names = value.split_ascii_whitespace();
                    self.classes
                        .extend(names.map(|class| (at, class.to_owned())));
                }
                "d" | "points" => points += points_in(value),
                // (A link is followed by whoever clicks.)
                "href" | "src" if name != "a" => match address(value)? {
                    Address::Here(id) => self.named.push((at, (id.to_owned(), Times::Once))),
                    Address::Svg(data) => pictures += cost_of(data, inside + 1)?,
                    Address::Elsewhere => {}
                },
                "srcset" | "background" | "poster" => return None,
                "stroke-dasharray" => work = DASHED,
                "style" => {
                    let style = tokens(value)?;
                    if style.to_ascii_lowercase().contains("dasharray") {
                        work = DASHED;
                    }
                    for declaration in style.split(';') {
                        let found = declared(declaration)?;
                        self.named
                            .extend(found.into_iter().map(|named| (at, named)));
                    }
                }
                "fill" | "stroke" | "clip-path" | "mask" | "filter" | "marker" | "marker-start"
                | "marker-mid" | "marker-end" => {
                    let value = tokens(value)?;
                    let found = named_by(&attribute, &value)?;
                    self.named
                        .extend(found.into_iter().map(|named| (at, named)));
                }
                _ => {}
            }
        }
        self.ends.push(at + 1);
        self.is_plain
            .push(matches!(name, "lineargradient" | "radialgradient" | "stop"));
        self.points.push(self.points[at] + points);
        self.uses.push(self.uses[at] + u64::from(name == "use"));
        self.pictures
            .push(self.pictures[at].saturating_add(pictures));
        self.work.push(self.work[at] + work);
        Some(())
    }

    fn finished(self) -> Option<Picture> {
        let Reading {
            ids,
            is_plain,
            ends,
            sheet,
            mut work,
            ..
        } = self;
        if sheet.has_dashes {
            let each = |(at, work): (usize, u64)| work + at as u64 * DASHED / 10;
            work = work.into_iter().enumerate().map(each).collect();
        }
        let is_drawn = |at: &usize| !is_plain[*at];
        // A rule for whatever elements may be for every one, also inside what it names.
        let is_for_all = |id: &String| ids.get(id).is_some_and(|those| those.iter().any(is_drawn));
        if sheet.others.iter().any(is_for_all) {
            return None;
        }
        // Each id that is there once, and only what is drawn of it.
        let mut targets: Vec<Vec<usize>> = Vec::new();
        let mut places: HashMap<&str, usize> = HashMap::new();
        for (id, those) in &ids {
            let drawn: Vec<usize> = those.iter().copied().filter(is_drawn).collect();
            if !drawn.is_empty() {
                places.insert(id, targets.len());
                targets.push(drawn);
            }
        }
        let place = |(id, times): &Named| Some((*places.get(id.as_str())?, *times));
        let mut references: Vec<Reference> = Vec::new();
        for (at, named) in &self.named {
            if let Some((target, times)) = place(named) {
                references.push(Reference {
                    at: *at,
                    target,
                    times,
                    count: 1,
                });
            }
        }
        // What the rules for each class name, and how often: that is looked up once, however many
        // elements the class has.
        let mut by_class: HashMap<&str, HashMap<(usize, Times), u64>> = HashMap::new();
        let mut steps = 0u64;
        for (class, rules) in &sheet.by_class {
            let mut found = HashMap::new();
            for rule in rules {
                steps += rule.len() as u64;
                if steps > MOST_STEPS {
                    return None;
                }
                for named in rule.iter().filter_map(place) {
                    *found.entry(named).or_default() += 1;
                }
            }
            by_class.insert(class, found);
        }
        for (at, class) in &self.classes {
            for (&(target, times), &count) in by_class.get(class.as_str()).into_iter().flatten() {
                references.push(Reference {
                    at: *at,
                    target,
                    times,
                    count,
                });
                steps += 1;
                if steps > MOST_STEPS {
                    return None;
                }
            }
        }
        references.sort_by_key(|r| r.at);
        Some(Picture {
            ends,
            targets,
            references,
            points: self.points,
            uses: self.uses,
            pictures: self.pictures,
            work,
        })
    }
}

/// A name without its prefix, in small letters.
fn local(name: &str) -> String {
    let local = name.rsplit_once(':').map_or(name, |(_, local)| local);
    local.to_ascii_lowercase()
}

/// The points of a path or a polyline, or more: each number, and each part of one, may be one.
fn points_in(path: &str) -> u64 {
    let mut points = 0u64;
    let mut was_digit = false;
    for c in path.bytes() {
        let is_digit = c.is_ascii_digit();
        points += u64::from((is_digit && !was_digit) || c == b'.' || c.is_ascii_alphabetic());
        was_digit = is_digit;
    }
    points
}

enum Address<'a> {
    /// `#id`.
    Here(&'a str),
    /// A photo, or something in the net, which a picture does not ask for.
    Elsewhere,
    /// The base64 of an SVG.
    Svg(&'a str),
}

/// `None` for an address in any other form.
fn address(value: &str) -> Option<Address<'_>> {
    let value = value.trim();
    if value.is_empty() || value.starts_with("https://") || value.starts_with("http://") {
        return Some(Address::Elsewhere);
    }
    if let Some(id) = value.strip_prefix('#') {
        return is_plain_name(id).then_some(Address::Here(id));
    }
    if let Some(data) = value.strip_prefix(SVG_URL) {
        return Some(Address::Svg(data));
    }
    let kinds = ["png", "jpeg", "jpg", "gif", "webp"];
    let photo = value.strip_prefix("data:image/")?;
    let (kind, _) = photo.split_once([';', ','])?;
    kinds.contains(&kind).then_some(Address::Elsewhere)
}

/// A name that means the same in an address, in a style and as an id.
fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '=' | '+' | '/'))
}

/// CSS without its comments, and with each string as an empty one, but for the address in a `url()`,
/// which stands without its quotes. `None` for one with an escape, or cut in the middle.
fn tokens(css: &str) -> Option<String> {
    if css.contains('\\') {
        return None;
    }
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(at) = rest.find(['"', '\'', '/']) {
        out += &rest[..at];
        let quote = &rest[at..=at];
        rest = &rest[at + 1..];
        if quote == "/" {
            match rest.strip_prefix('*') {
                // (It parts two words, too.)
                Some(comment) => {
                    rest = comment.split_once("*/")?.1;
                    out.push(' ');
                }
                None => out.push('/'),
            }
            continue;
        }
        let (string, after) = rest.split_once(quote)?;
        rest = after;
        let opens = out.trim_end().to_ascii_lowercase_tail(4);
        if string.contains('\n') {
            return None;
        } else if opens == "url(" {
            if string.contains([')', '(', '{', '}', ';']) && string.starts_with('#') {
                return None;
            }
            out.extend(
                string
                    .chars()
                    .filter(|c| !matches!(c, '{' | '}' | ';' | '(' | ')')),
            );
        } else {
            // (`image-set("…")`, `@import "…"`.)
            if string.to_ascii_lowercase().contains("data:") {
                return None;
            }
            out += "\"\"";
        }
    }
    Some(out + rest)
}

trait Tail {
    fn to_ascii_lowercase_tail(&self, count: usize) -> String;
}

impl Tail for str {
    /// The last `count` characters, in small letters.
    fn to_ascii_lowercase_tail(&self, count: usize) -> String {
        let from = self.char_indices().rev().nth(count.saturating_sub(1));
        self[from.map_or(0, |(at, _)| at)..].to_ascii_lowercase()
    }
}

/// What a declaration (`property: value`) names; `None` when it does so in a way that is not followed.
fn declared(declaration: &str) -> Option<Vec<Named>> {
    let Some((property, value)) = declaration.split_once(':') else {
        // (Not one: nothing to look for but an address out of its place.)
        return named_by("", declaration);
    };
    let property = property.trim().to_ascii_lowercase();
    let found = named_by(&property, value)?;
    // A path that is no attribute has points that are not counted, and a variable is used elsewhere.
    let is_followed = property != "d" && (!property.starts_with("--") || found.is_empty());
    is_followed.then_some(found)
}

/// What the `value` of `property` names, each as `url(#id)`; `None` for an address in another form.
fn named_by(property: &str, value: &str) -> Option<Vec<Named>> {
    let times = match property {
        "marker" | "marker-mid" => Times::Points,
        // (At its first point and at its last.)
        "marker-start" | "marker-end" | "fill" | "stroke" => Times::Shapes,
        "filter" => Times::Filter,
        _ => Times::Once,
    };
    let mut found = Vec::new();
    let small = value.to_ascii_lowercase();
    // What the element around it has, which is not looked up.
    let takes_over = matches!(property, "mask" | "filter" | "clip-path" | "all")
        || property.starts_with("-webkit-mask")
        || property.starts_with("mask-");
    if takes_over
        && ["inherit", "revert", "var("]
            .iter()
            .any(|word| small.contains(word))
    {
        return None;
    }
    let mut from = 0;
    while let Some(at) = small[from..].find("url(") {
        let begin = from + at + 4;
        let end = begin + value[begin..].find(')')?;
        from = end;
        let inside = value[begin..end].trim();
        let is_font = inside.starts_with("data:font/")
            || (inside.starts_with("data:application/")
                && inside.chars().take(60).collect::<String>().contains("font"));
        if is_font {
            continue;
        }
        match address(inside)? {
            Address::Here(id) => found.push((id.to_owned(), times)),
            Address::Elsewhere => {}
            Address::Svg(_) => return None,
        }
    }
    // (`image-set()`, `src()`: other ways to an address.)
    let others = ["image-set(", "src(", "element(", "paint("];
    (!others.iter().any(|other| small.contains(other))).then_some(found)
}

impl Sheet {
    fn read(&mut self, css: &str) -> Option<()> {
        let css = tokens(css)?;
        self.has_dashes |= css.to_ascii_lowercase().contains("dasharray");
        // The blocks that are open, each with its selector and what its declarations name.
        let mut open: Vec<(&str, Vec<Named>)> = Vec::new();
        let mut from = 0;
        for (at, mark) in css.match_indices(['{', '}', ';']) {
            let text = css[from..at].trim();
            from = at + 1;
            if mark == "{" {
                open.push((text, Vec::new()));
                continue;
            }
            self.declaration(open.last_mut(), text)?;
            if mark == "}" {
                let (selector, found) = open.pop()?;
                self.rule(selector, found, open.is_empty());
            }
        }
        self.declaration(None, css[from..].trim())?;
        // (The end closes what is open.)
        while let Some((selector, found)) = open.pop() {
            self.rule(selector, found, open.is_empty());
        }
        Some(())
    }

    fn declaration(&mut self, block: Option<&mut (&str, Vec<Named>)>, text: &str) -> Option<()> {
        if text.starts_with('@') {
            // (`@import` from the net is not asked for.)
            return named_by("", text)?.is_empty().then_some(());
        }
        let found = declared(text)?;
        match block {
            Some((_, all)) => all.extend(found),
            None => self.others.extend(found.into_iter().map(|(id, _)| id)),
        }
        Some(())
    }

    fn rule(&mut self, selector: &str, found: Vec<Named>, is_alone: bool) {
        if found.is_empty() {
            return;
        }
        let class_of = |part: &str| {
            let class = part.trim().strip_prefix('.')?;
            let is_simple = is_plain_name(class) && !class.contains(['.', ':', '=', '+', '/']);
            is_simple.then(|| class.to_owned())
        };
        let classes: Option<HashSet<String>> = selector.split(',').map(class_of).collect();
        match classes.filter(|_| is_alone) {
            Some(classes) => {
                let found = Rc::new(found);
                for class in classes {
                    self.by_class.entry(class).or_default().push(found.clone());
                }
            }
            None => self.others.extend(found.into_iter().map(|(id, _)| id)),
        }
    }
}

/// The parts of a `<filter>`: each is made anew for every other one that takes it in.
#[derive(Default)]
struct Filter {
    /// What the results come to, by their names.
    results: HashMap<String, u64>,
    last: u64,
    /// Of the `<feMerge>` that is open, whose parts come after it: its own name.
    merge: Option<String>,
}

impl Filter {
    fn part(&mut self, name: &str, attributes: &[(String, String)]) -> Option<()> {
        let of = |name: &str| {
            let found = attributes.iter().find(|(whole, _)| whole == name);
            found.map(|(_, value)| value.trim())
        };
        let taken = |filter: &Self, name: &str| match of(name) {
            Some(result) => filter.results.get(result).copied().unwrap_or(1),
            None => filter.last,
        };
        let octaves = of("numOctaves").map_or(Some(1.0), |n| n.parse::<f64>().ok())?;
        if octaves > MOST_OCTAVES {
            return None;
        }
        if name == "femergenode" {
            let more = taken(self, "in");
            self.last = self.last.saturating_add(more);
        } else {
            let mut cost = 1 + taken(self, "in");
            if of("in2").is_some() {
                cost += taken(self, "in2");
            }
            self.last = cost;
            self.merge = of("result").map(str::to_owned);
        }
        if let Some(result) = &self.merge {
            // (A name used again: the larger of the two.)
            let known = self.results.entry(result.clone()).or_default();
            *known = (*known).max(self.last);
        }
        (self.last <= MOST_FILTERED).then_some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(svg: &str) -> String {
        format!("{SVG_URL}{}", crate::base64::encode(svg.as_bytes()))
    }

    fn is_shown(body: &str) -> bool {
        is_drawn_in_time(&url(&format!(
            "<svg id=\"root\" xmlns=\"http://www.w3.org/2000/svg\" \
             xmlns:x=\"http://www.w3.org/1999/xlink\">{body}</svg>"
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

    #[test]
    fn a_few_lines_that_are_millions_of_shapes_are_not_shown() {
        let ways: [fn(usize) -> String; 9] = [
            |to| format!("<use href=\"#a{to}\"/>"),
            |to| format!("<use xlink:href=\" #a{to} \"/>"),
            |to| format!("<use x:href=\"#a{to}\"/>"),
            |to| format!("<rect fill=\"url(#a{to})\"/>"),
            |to| format!("<rect mask=\"URL( #a{to} )\"/>"),
            |to| format!("<rect style=\"mask : url( '#a{to}' )\"/>"),
            |to| format!("<rect style=\"--s:'/*';mask/**/:/*;*/url(#a{to})\"/>"),
            |to| format!("<g clip-path=\"url(&quot;#a{to}&quot;)\"><b/></g>"),
            |to| format!("<filter><feImage href=\"#a{to}\"/></filter>"),
        ];
        for way in ways {
            assert!(!is_shown(&nested(6, way)), "{}", way(6));
            assert!(is_shown(&nested(2, way)), "{}", way(2));
        }
    }

    #[test]
    fn what_is_much_work_is_no_plain_shape() {
        // The same mask in many layers.
        let css: String = (0..=6)
            .map(|to| {
                format!(
                    ".c{to}{{mask:{}}}",
                    vec![format!("url(#a{to})"); 10].join(",")
                )
            })
            .collect();
        let layers: String = (1..=6)
            .map(|to| format!("<mask id=\"a{to}\"><b class=\"c{}\"/></mask>", to - 1))
            .collect();
        assert!(!is_shown(&format!(
            "<style>{css}</style><b id=\"a0\"/>{layers}<b class=\"c6\"/>"
        )));
        let line = |more: &str| format!("<path id=\"p\" d=\"M0 0h9999\" {more}/>");
        let uses = "<use href=\"#p\"/>".repeat(1000);
        assert!(is_shown(&format!("{}{uses}", line(""))));
        assert!(!is_shown(&format!(
            "{}{uses}",
            line("stroke-dasharray=\".11\"")
        )));
        assert!(!is_shown(&format!(
            "{}{uses}",
            line("style=\"stroke-dasharray:.11\"")
        )));
        assert!(!is_shown(&format!(
            "<style>#p{{stroke-dasharray:.11}}</style>{}{}",
            line(""),
            uses.repeat(10)
        )));
        let blur = "<filter id=\"f\"><feGaussianBlur stdDeviation=\"2\"/></filter>";
        assert!(!is_shown(&format!(
            "{blur}{}{uses}",
            line("filter=\"url(#f)\"")
        )));
        assert!(is_shown(&format!(
            "{blur}{}",
            "<rect filter=\"url(#f)\"/>".repeat(60)
        )));
    }

    /// Whatever may name an element in a way that is not followed: a browser stands still with most of
    /// them, nested.
    #[test]
    fn what_is_not_written_plainly_is_not_shown() {
        for body in [
            "<use href=\"#%61\"/>",
            "<use href=\"#a)1\"/>",
            "<use href=\"#a#1\"/>",
            "<use href=\"#a\\1z\"/>",
            "<use href=\"#a&#10;1\"/>",
            "<use href=\"a.svg#b\"/>",
            "<use><set attributeName=\"href\" to=\"#a\"/></use>",
            "<path><animate attributeName=\"marker-mid\" values=\"url(#m)\"/></path>",
            "<rect mask=\"url(\\23 a)\"/>",
            "<rect style=\"m\\61sk:url(#a)\"/>",
            "<rect style=\"--v:url(#a);mask:var(--v)\"/>",
            "<path style=\"d:path('M0 0h1')\"/>",
            "<rect style=\"mask:image-set('a.svg' 1x)\"/>",
            "<image href=\"da&#10;ta:image/svg+xml;base64,PHN2Zy8+\"/>",
            "<image href=\"data:image/svg+xml,%3Csvg/%3E\"/>",
            "<foreignObject><img srcset=\"data:image/svg+xml;base64,PHN2Zy8+ 1x\"/></foreignObject>",
            "<style>@import url(data:text/css;base64,AA);</style>",
            "<style>@import \"data:text/css;base64,AA\";</style>",
            "<style>.a{mask:url(#a</style>",
            "<g mask=\"inherit\"/>",
            "<g style=\"filter:INHERIT\"/>",
            "<style>.a{all:inherit}</style>",
            "<rect mask=\"url(#a/*x*/b)\"/>",
            "<filter><feTurbulence numOctaves=\"200\"/></filter>",
            "<?xml-stylesheet href=\"data:text/css,\"?><b/>",
        ] {
            assert!(!is_shown(body), "{body}");
        }
    }

    #[test]
    fn a_style_sheet_repeats_as_an_attribute_does() {
        let by_class = |levels: usize, rule: &dyn Fn(usize) -> String| {
            let css: String = (0..=levels).map(rule).collect();
            let shapes = nested(levels, |to| format!("<rect class=\"x c{to}\"/>"));
            format!("<style>{css}</style>{shapes}")
        };
        let plain = |to| format!(".c{to}{{mask:url(#a{to})}}\n");
        let listed = |to| format!(".none, .c{to} /* i */ {{ x:\"}}\"; MASK : Url('#a{to}') }}\n");
        let quoted = |to| format!(".x{{x:\"/*\"}}.c{to}{{mask:url(#a{to})}}.x{{x:\"*/\"}}");
        for rule in [&plain as &dyn Fn(usize) -> String, &listed, &quoted] {
            assert!(!is_shown(&by_class(6, rule)), "{}", rule(6));
            assert!(is_shown(&by_class(2, rule)), "{}", rule(2));
        }
        // Whom these are for is not looked at.
        for rule in [
            "#b .c1{mask:url(#a1)}",
            "@media all{.c1{mask:url(#a1)}}",
            "rect{mask:url(#a1)}",
            ".c1{x:y;.z{mask:url(#a1)}}",
            ".c1{.z{x:y}mask:url(#a1)}.c2.c3{mask:url(#a1)}",
            "@keyframes k{0%{mask:url(#a1)}}",
        ] {
            let shapes = "<g id=\"a1\"/><linearGradient id=\"g\"/>";
            assert!(
                !is_shown(&format!("<style>{rule}</style>{shapes}")),
                "{rule}"
            );
            let gradient = rule.replace("#a1", "#g");
            assert!(
                is_shown(&format!("<style>{gradient}</style>{shapes}")),
                "{gradient}"
            );
        }
    }

    #[test]
    fn a_marker_stands_at_each_point_and_an_arrow_has_two_ends() {
        let marker = format!("<marker id=\"m\">{}</marker>", "<b/>".repeat(100));
        let line = |marks: &str, path: &str| format!("{marker}<g {marks}><path {path}/></g>");
        let path = |points: usize| format!("d=\"M0 0{}\"", "h1".repeat(points));
        for marks in ["marker-mid=\"url(#m)\"", "style=\"marker:url(#m)\""] {
            assert!(is_shown(&line(marks, &path(50))), "{marks}");
            assert!(!is_shown(&line(marks, &path(5000))), "{marks}");
            assert!(!is_shown(&line(
                marks,
                &format!("{} points=\"\"", path(5000))
            )));
            let compact = format!("d=\"M0 0h{}\"", ".1".repeat(5000));
            assert!(!is_shown(&line(marks, &compact)), "{marks}");
            // What a `<use>` shows has points as well.
            assert!(!is_shown(&format!(
                "{marker}<g {marks}><use href=\"#p\"/></g>"
            )));
        }
        for marks in [
            "marker-end=\"url(#m)\"",
            "style=\"marker-start:url(#m);marker-mid:none\"",
        ] {
            assert!(is_shown(&line(marks, &path(6000))), "{marks}");
        }
    }

    #[test]
    fn a_filter_is_made_of_its_parts_as_often_as_they_are_named() {
        let filter = |parts: String| format!("<filter id=\"f\">{parts}</filter>");
        let twice = |level: usize| {
            format!(
                "<feMerge result=\"r{}\"><feMergeNode in=\"r{level}\"/><feMergeNode in=\"r{level}\"/></feMerge>",
                level + 1
            )
        };
        assert!(!is_shown(&filter((0..30).map(twice).collect())));
        let blended = |level: usize| {
            format!(
                "<feBlend in=\"r{level}\" in2=\"r{level}\" result=\"r{}\"/>",
                level + 1
            )
        };
        assert!(!is_shown(&filter((0..30).map(blended).collect())));
        // A shadow.
        assert!(is_shown(&filter(
            "<feGaussianBlur in=\"SourceAlpha\" stdDeviation=\"2\" result=\"b\"/><feOffset dx=\"1\"/>\
             <feFlood/><feComposite in2=\"b\" operator=\"in\"/>\
             <feMerge><feMergeNode/><feMergeNode in=\"SourceGraphic\"/></feMerge>"
                .to_owned()
        )));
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
            for body in [
                format!("<image href=\"{place}\"/>"),
                format!("<foreignObject><img src=\"{place}\"/></foreignObject>"),
            ] {
                assert_eq!(is_shown(&body), shown);
            }
        }
        let many = format!("<image href=\"{}\"/>", inner(&"<b/>".repeat(2000)));
        assert!(!is_shown(&nested(2, |to| format!(
            "{many}<use href=\"#a{to}\"/>"
        ))));
    }

    #[test]
    fn an_ordinary_picture_is_shown_as_large_as_it_is() {
        assert!(is_shown("<path d=\"M0 0h9\"/><use href=\"#niczyj\"/>"));
        assert!(is_shown(&"<path d=\"M0 0h9\"/>".repeat(200_000)));
        let legend = "<use href=\"#kropka-ż_1.2\"/>".repeat(20_000);
        assert!(is_shown(&format!(
            "<circle id=\"kropka-ż_1.2\" r=\"3\"/>{legend}"
        )));
        assert!(is_shown(
            "<image href=\"data:image/png;base64,iVBORw0KGgo=\"/>"
        ));
        assert!(is_drawn_in_time("data:image/png;base64,iVBORw0KGgo="));
        let gradient = "<linearGradient id=\"g0\"><stop/><stop/></linearGradient>\
                        <linearGradient id=\"g\" xlink:href=\"#g0\"/>";
        // As Inkscape writes it.
        let path = format!(
            "<path style=\"fill:url(#g);fill-opacity:1;marker:none;\
             -inkscape-font-specification:'Sans Bold'\" d=\"M0 0{}\"/>",
            "h1".repeat(100)
        );
        assert!(is_shown(&format!("{gradient}{}", path.repeat(600))));
        // Illustrator.
        assert!(is_shown(&format!(
            "<style type=\"text/css\">.st0{{fill:url(#g);}} .st1{{clip-path:url(#k);fill:#FFF;}}\
             rect{{fill:url(#g)}}</style>{gradient}<defs><path id=\"p\"/></defs>\
             <clipPath id=\"k\"><use xlink:href=\"#p\" style=\"overflow:visible;\"/></clipPath>{}",
            "<g class=\"st1\"><path class=\"st0\"/></g>".repeat(500)
        )));
        // Mermaid, draw.io, Excalidraw and R.
        for body in [
            "<clipPath id='cpMC4wMHw3+/A=='><rect/></clipPath><g clip-path='url(#cpMC4wMHw3+/A==)'/>",
            "<style>#root{font-family:\"trebuchet ms\",arial;fill:#333;}#root .edge{stroke-width:1px;}\
             @keyframes dash{to{stroke-dashoffset:0;}}#root :root{--font:\"trebuchet ms\";}</style>\
             <marker id=\"root_pointEnd\"><path d=\"M 0 0 L 10 5\"/></marker>\
             <path d=\"M0,0L9,9\" class=\"edge\" marker-end=\"url(#root_pointEnd)\"/>\
             <foreignObject><div style=\"display: table-cell; max-width: 200px;\">Żółw</div></foreignObject>",
            "<defs><style type=\"text/css\">@import url(https://fonts.googleapis.com/css?family=A);\n\
             </style></defs><g content=\"image=data:image/svg+xml,PHN2\"/>",
            "<style>@font-face { font-family: \"Virgil\"; src: url(\"data:font/woff2;base64,AA==\"); }\
             </style>",
            "<g aria-label=\"Sales data: 2024 url(x\"/><g id=\"top\"><a href=\"#top\"/></g>",
        ] {
            assert!(is_shown(body), "{body}");
        }
    }

    /// The count is no work without end itself, nor does it take memory without end.
    #[test]
    fn any_picture_is_counted_in_time() {
        let began = std::time::Instant::now();
        let groups = 20_000;
        let mut svg: String = (0..groups).map(|i| format!("<g id=\"g{i}\">")).collect();
        svg += &"</g>".repeat(groups);
        svg += &(0..groups)
            .map(|i| format!("<use href=\"#g{i}\"/>"))
            .collect::<String>();
        assert!(!is_shown(&svg));
        let attributes: String = (0..60_000).map(|i| format!(" a{i}=\"\"")).collect();
        assert!(is_shown(&format!("<g{attributes}/>")));
        let names: String = (0..20_000).map(|i| format!(".a{i},")).collect();
        let many: String = (0..20_000).map(|i| format!("mask:url(#x{i});")).collect();
        is_shown(&format!("<style>{names}.b{{{many}}}</style>{svg}"));
        let id = "x".repeat(100_000);
        let shapes = "<b class=\"c\"/>".repeat(100_000);
        is_shown(&format!("<style>.c{{mask:url(#{id})}}</style>{shapes}"));
        let rules = "rect{fill:url(#g)}".repeat(50_000);
        let stops = "<stop id=\"g\"/>".repeat(50_000);
        assert!(is_shown(&format!("<style>{rules}</style>{stops}")));
        for fonts in [
            "url(data:font/".repeat(140_000),
            format!("{}font)", "url(data:application/".repeat(90_000)),
        ] {
            is_shown(&format!("<style>.a{{src:{fonts})}}</style>"));
        }
        assert!(began.elapsed().as_secs() < 40, "{:?}", began.elapsed());
    }
}

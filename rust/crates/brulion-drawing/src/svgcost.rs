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
/// A shape with a shadow, whose filter has only the parts that are little work ([`Filter::price`]).
const SHADOWED: u64 = 250;
/// How far such a filter may blur, in a picture that is at least so wide and high and scales nothing.
const MOST_BLURRED: f64 = 10.0;
const LEAST_SHEET: f64 = 100.0;
/// A blur is so many of the other parts of a shadow.
const BLUR: u64 = 20;
/// Shadows and blurs that a style may name without a `<filter>` (`drop-shadow()`), and the work of one
/// for each element it is for, or when that is not known.
const MOST_FUNCTIONS: u64 = 4;
const FUNCTION: u64 = 1_000;
const FUNCTION_FOR_ANY: u64 = 160;
/// How far one may blur, or lie aside, in pixels.
const MOST_FUNCTION_BLUR: f64 = 20.0;
/// Functions of a filter that are no shadows, which are little work.
const MOST_PLAIN_FUNCTIONS: u64 = 20;
/// Elements with filters inside each other: each draws all that is in it anew.
const MOST_NESTED: usize = 12;
/// The layers of a background or a shadow in HTML, by their commas.
const MOST_COMMAS: usize = 200;
/// What the functions of a filter may be, and those of its colours and sizes.
const IN_FILTERS: &str = " url blur drop-shadow brightness contrast grayscale hue-rotate invert opacity \
    saturate sepia ";
const IN_VALUES: &str = " var rgb rgba hsl hsla hwb lab lch oklab oklch color color-mix light-dark calc \
    min max clamp abs round mod rem sign pow sqrt hypot exp log sin cos tan translate rotate scale \
    linear-gradient radial-gradient cubic-bezier ";
const IN_SIZES: &str = " var calc min max clamp abs round mod rem sign pow sqrt hypot exp log \
    sin cos tan ";
const DASHED: u64 = 200;
/// The layers of the noise that a filter makes.
const MOST_OCTAVES: f64 = 16.0;
/// So many letters of a text, or points of a long path, are the work of one more shape.
const LETTERS: u64 = 50;
/// The points that every path may have.
const FEW_POINTS: u64 = 500;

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
    /// Once, as a filter, which is more work than its parts: each of them [`FILTERED`] times, or once
    /// what is in `Picture::shadows`.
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
    /// The work of the filters that are little, by their places.
    shadows: HashMap<usize, u64>,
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
                let each = match picture.shadows.get(&target) {
                    Some(&price) if reference.times == Times::Filter => cost.saturating_add(price),
                    _ => cost.saturating_mul(picture.times(reference)?),
                };
                sum = sum.saturating_add(each.saturating_mul(reference.count));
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
    /// A text says how long it is: each of its letters is drawn by itself.
    has_text_length: bool,
    /// The letters since the last [`LETTERS`] that were counted.
    letters: u64,
    shadows: HashMap<usize, u64>,
    named: Vec<(usize, Named)>,
    shadowed: Vec<(usize, Shadows)>,
    classes: Vec<(usize, String)>,
    sheet: Sheet,
}

/// The rules of the style sheets that name an element.
#[derive(Default)]
struct Sheet {
    by_class: HashMap<String, Vec<Rc<Vec<Named>>>>,
    /// The most shadows of a rule for each class, and of one for whatever elements else.
    shadows_by_class: HashMap<String, Shadows>,
    other_shadows: Shadows,
    /// One of them draws in dashes: whom it is for is not looked at.
    has_dashes: bool,
    /// Of rules for whatever elements else.
    others: HashSet<String>,
    variables: Variables,
    /// Something in the picture is scaled, and a blur with it.
    is_scaled: bool,
    /// The same without the heads of arrows, which are hardly larger than they are drawn.
    is_grown: bool,
}

/// The filters that a style has without a `<filter>`.
#[derive(Clone, Copy, Default)]
struct Shadows {
    functions: u64,
    variables: u64,
}

impl Shadows {
    fn most(self, other: Self) -> Self {
        Self {
            functions: self.functions.max(other.functions),
            variables: self.variables.max(other.variables),
        }
    }

    fn with(self, other: Self) -> Self {
        Self {
            functions: self.functions + other.functions,
            variables: self.variables + other.variables,
        }
    }

    fn is_any(self) -> bool {
        self.functions + self.variables > 0
    }
}

/// The variables of the picture: one that is made of two others can double with each of them, and a
/// filter draws what it comes to. So with a filter that has one, each is plain: known functions alone,
/// and one variable at the most.
#[derive(Default)]
struct Variables {
    in_filters: bool,
    are_not_plain: bool,
    /// The most shadows in one of them.
    functions: u64,
}

impl Variables {
    /// The shadows of `declaration`, if it is of a filter; `None` when they are not plain.
    fn look(&mut self, declaration: &str) -> Option<Shadows> {
        let small = declaration.to_ascii_lowercase();
        let Some((property, value)) = small.split_once(':') else {
            return Some(Shadows::default());
        };
        let property = property.trim();
        let has_layers = property.ends_with("shadow")
            || ["--", "background", "mask", "border-image", "-webkit-mask"]
                .iter()
                .any(|with| property.starts_with(with));
        if has_layers && value.matches(',').count() > MOST_COMMAS {
            return None;
        }
        let is_variable = property.starts_with("--") || property == "initial-value";
        if !is_variable && !is_filter(property) {
            return Some(Shadows::default());
        }
        // (Of an old Internet Explorer: nothing for any other browser.)
        if value.trim_start().starts_with("progid:") {
            return Some(Shadows::default());
        }
        let mut shadows = Shadows::default();
        let mut are_known = true;
        let mut others = 0;
        for name in functions_in(value) {
            match name {
                "blur" | "drop-shadow" => shadows.functions += 1,
                "var" => shadows.variables += 1,
                _ => others += u64::from(IN_FILTERS.contains(&format!(" {name} "))),
            }
            let word = format!(" {name} ");
            are_known &= name.is_empty() || IN_FILTERS.contains(&word) || IN_VALUES.contains(&word);
        }
        are_known &= others <= MOST_PLAIN_FUNCTIONS && blur_of(value) <= MOST_FUNCTION_BLUR;
        if is_variable {
            let is_joined = shadows.variables > 0 && joined(value) > 1;
            self.are_not_plain |= !are_known || is_joined || shadows.functions > MOST_FUNCTIONS;
            self.functions = self.functions.max(shadows.functions);
            return Some(Shadows::default());
        }
        self.in_filters |= shadows.variables > 0;
        let is_plain = are_known && shadows.functions + shadows.variables <= MOST_FUNCTIONS;
        is_plain.then_some(shadows)
    }
}

/// The largest number in the shadows and blurs of `value`, in pixels, without those of their colours;
/// one without end for a size in another unit, or that is reckoned.
fn blur_of(value: &str) -> f64 {
    let mut most = 0.0f64;
    let starts = value
        .match_indices("blur(")
        .chain(value.match_indices("drop-shadow("));
    for (at, name) in starts {
        let mut depth = 0;
        let mut own = String::new();
        for c in value[at + name.len()..].chars() {
            match c {
                '(' => depth += 1,
                ')' if depth == 0 => break,
                ')' => depth -= 1,
                _ if depth == 0 => own.push(c),
                _ => {}
            }
        }
        for part in own.split(|c: char| c == ',' || c.is_ascii_whitespace()) {
            let is_colour = part.starts_with('#')
                || part.chars().all(|c| c.is_ascii_alphabetic())
                    && !IN_SIZES.contains(&format!(" {part} "))
                || part.starts_with("color-mix")
                || part.starts_with("light-dark");
            if !is_colour {
                let number = part.strip_suffix("px").unwrap_or(part).parse::<f64>();
                most = most.max(number.map_or(f64::INFINITY, f64::abs));
            }
        }
    }
    most
}

/// The name before each parenthesis.
fn functions_in(value: &str) -> impl Iterator<Item = &str> {
    value.match_indices('(').map(|(at, _)| {
        let before = &value[..at];
        let is_in_name = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_');
        &before[before.trim_end_matches(is_in_name).len()..]
    })
}

/// How many variables and shadows `value`, in small letters, has beside each other. What stands in for
/// a variable that is not there (`var(--a, …)`) comes in its place.
fn joined(value: &str) -> u64 {
    // For each parenthesis that is open: whether it is a variable's, and what is in it.
    let mut open = vec![(false, 0)];
    for (at, mark) in value.match_indices(['(', ')']) {
        let before = &value[..at];
        if mark == "(" {
            let is_shadow = before.ends_with("blur") || before.ends_with("drop-shadow");
            open.push((before.ends_with("var"), u64::from(is_shadow)));
        } else if let Some((is_variable, inside)) = open.pop() {
            let all = if is_variable { inside.max(1) } else { inside };
            match open.last_mut() {
                Some((_, around)) => *around += all,
                None => open.push((false, all)),
            }
        }
    }
    // (The end closes what is open.)
    open.iter()
        .map(|(is_variable, inside)| inside + u64::from(*is_variable))
        .sum()
}

fn is_filter(property: &str) -> bool {
    property == "filter" || property.ends_with("-filter")
}

/// Whether a `<marker>` with this `view_box` is drawn at most twice as large as it is.
fn is_plain_head(attributes: &[(String, String)], view_box: &[&str]) -> bool {
    let of = |name: &str| {
        let found = attributes.iter().find(|(whole, _)| whole == name);
        found.map(|(_, value)| value.trim())
    };
    let is_small = |size: Option<&str>, view: Option<&&str>| {
        let [size, view] = [size, view.copied()].map(|by| by?.parse::<f64>().ok());
        size.zip(view)
            .is_some_and(|(size, view)| size <= 2.0 * view)
    };
    of("markerUnits") == Some("userSpaceOnUse")
        && is_small(of("markerWidth"), view_box.get(2))
        && is_small(of("markerHeight"), view_box.get(3))
}

/// Whether a style, or a `transform`, makes something larger, or may.
fn scales(style: &str) -> bool {
    let small = style.to_ascii_lowercase();
    let is_in_name = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '#');
    let words = ["scale", "matrix", "zoom", "perspective"];
    words.iter().any(|word| {
        small.match_indices(word).any(|(at, _)| {
            let after = &small[at + word.len()..];
            // (`grayscale()`, `.color-scale`.)
            if small[..at].ends_with(is_in_name) {
                return false;
            }
            let after = after.trim_start_matches(char::is_alphanumeric).trim_start();
            let Some(numbers) = after.strip_prefix('(') else {
                let Some(by) = after.strip_prefix(':') else {
                    return false;
                };
                // (`:hover{scale:1.05}`.)
                let by = by.split([';', '}']).next().unwrap_or_default().trim();
                return !by.parse::<f64>().is_ok_and(|by| by.abs() <= 1.1);
            };
            let numbers = numbers.split(')').next().unwrap_or_default();
            // (The last two of a matrix are how far it moves.)
            let count = if *word == "matrix" { 4 } else { usize::MAX };
            !numbers
                .split(|c: char| c == ',' || c.is_ascii_whitespace())
                .filter(|part| !part.is_empty())
                .take(count)
                .all(|part| part.parse::<f64>().is_ok_and(|by| by.abs() <= 1.0))
        })
    })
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
                    filters.push(Filter::new(&attributes));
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
                        let price = filters.pop().and_then(|filter| filter.price());
                        r.shadows.extend(price.map(|price| (at, price)));
                    }
                }
            }
            TokenType::Characters => {
                if open.last().is_some_and(|(_, name)| name == "style") {
                    css += &String::from_utf16_lossy(xml.text());
                } else {
                    r.text(xml.text().len() as u64);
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
    /// `letters` of text in the element that is open, which may be repeated with it.
    fn text(&mut self, letters: u64) {
        self.letters += if self.has_text_length {
            letters * 20
        } else {
            letters
        };
        if let Some(work) = self.work.last_mut() {
            *work += self.letters / LETTERS;
        }
        self.letters %= LETTERS;
    }

    fn element(
        &mut self,
        name: &str,
        attributes: &[(String, String)],
        inside: usize,
    ) -> Option<()> {
        let at = self.ends.len();
        // What brings another document, or changes this one: none of it is followed. (A script does not
        // run in a picture.)
        let is_followed = !matches!(
            name,
            "set"
                | "animate"
                | "animatecolor"
                | "discard"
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
                "textlength" => self.has_text_length = true,
                "transform" | "patterntransform" => self.sheet.is_grown |= scales(value),
                // (One inside the picture is of a size of its own.)
                "viewbox" => {
                    let is_large = |by: &str| by.parse().is_ok_and(|by: f64| by >= LEAST_SHEET);
                    let parts = value.split(|c: char| c.is_ascii_whitespace() || c == ',');
                    let parts: Vec<&str> = parts.filter(|part| !part.is_empty()).collect();
                    let is_as_large =
                        at == 0 && parts.len() == 4 && parts[2..].iter().copied().all(is_large);
                    self.sheet.is_scaled |= !is_as_large;
                    // (A small diagram: one of its sides is so long, and it is shown as it is.)
                    let is_diagram = at == 0
                        && parts.len() == 4
                        && parts[2..].iter().copied().any(is_large)
                        && attributes
                            .iter()
                            .all(|(name, _)| name != "preserveAspectRatio");
                    let is_head = name == "marker" && is_plain_head(attributes, &parts);
                    // (Mermaid gives one to a path, which has none.)
                    let is_its = matches!(name, "svg" | "symbol" | "marker" | "pattern" | "view");
                    self.sheet.is_grown |= is_its && !is_as_large && !is_diagram && !is_head;
                }
                "srcset" | "background" | "poster" => return None,
                "stroke-dasharray" => work = DASHED,
                "style" => {
                    let style = tokens(value)?;
                    if style.to_ascii_lowercase().contains("dasharray") {
                        work = DASHED;
                    }
                    self.sheet.is_grown |= scales(&style);
                    if style.contains(['{', '}']) {
                        return None;
                    }
                    for declaration in style.split(';') {
                        let shadows = self.sheet.variables.look(declaration)?;
                        self.shadowed.push((at, shadows));
                        let found = declared(declaration)?;
                        self.named
                            .extend(found.into_iter().map(|named| (at, named)));
                    }
                }
                "fill" | "stroke" | "clip-path" | "mask" | "filter" | "marker" | "marker-start"
                | "marker-mid" | "marker-end" => {
                    let value = tokens(value)?;
                    let shadows = self.sheet.variables.look(&format!("{attribute}:{value}"))?;
                    self.shadowed.push((at, shadows));
                    let found = named_by(&attribute, &value)?;
                    self.named
                        .extend(found.into_iter().map(|named| (at, named)));
                }
                _ => {}
            }
        }
        work += points.saturating_sub(FEW_POINTS) / LETTERS;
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
            mut shadows,
            ..
        } = self;
        if sheet.variables.in_filters && sheet.variables.are_not_plain {
            return None;
        }
        let (pictures, mut is_filtered) =
            sheet.with_shadows(&self.pictures, self.shadowed, &self.classes);
        if sheet.is_grown && sheet.other_shadows.is_any() {
            return None;
        }
        if sheet.is_scaled || sheet.is_grown {
            shadows.clear();
        }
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
        let filters = references.iter().filter(|r| r.times == Times::Filter);
        for reference in filters {
            is_filtered[reference.at] = true;
        }
        let mut inside: Vec<usize> = Vec::new();
        for (at, _) in is_filtered.iter().enumerate().filter(|(_, is)| **is) {
            while inside.last().is_some_and(|&end| end <= at) {
                inside.pop();
            }
            inside.push(ends[at]);
            if inside.len() > MOST_NESTED {
                return None;
            }
        }
        Some(Picture {
            ends,
            targets,
            references,
            points: self.points,
            uses: self.uses,
            pictures,
            work,
            shadows,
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
    /// A photo, or something in the net or in a file beside it, which a picture does not ask for.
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
    let file = value.strip_prefix("file:///").unwrap_or(value);
    let is_in_a_path = |c: char| c.is_alphanumeric() || " -_./()%,+".contains(c);
    if file.chars().all(is_in_a_path) {
        return Some(Address::Elsewhere);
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
    // Where the address of a `url(` that is open begins.
    let mut address = None;
    while let Some(at) = rest.find(['"', '\'', '/']) {
        let begin = out.len();
        out += &rest[..at];
        if let Some(bracket) = rest[..at].rfind(['(', ')']) {
            let bracket = begin + bracket;
            let is_url = out[..=bracket].to_ascii_lowercase_tail(4) == "url(";
            address = is_url.then_some(bracket + 1);
        }
        let quote = &rest[at..=at];
        rest = &rest[at + 1..];
        if quote == "/" {
            match rest.strip_prefix('*') {
                // (It parts two words, too.)
                Some(comment) => {
                    // (In an address it is a part of that, and what follows it is no comment.)
                    if address.is_some() {
                        return None;
                    }
                    rest = comment.split_once("*/")?.1;
                    out.push(' ');
                }
                None => out.push('/'),
            }
            continue;
        }
        // (Nor does an address without quotes have one.)
        if address.is_some_and(|from| !out[from..].trim().is_empty()) {
            return None;
        }
        let (string, after) = rest.split_once(quote)?;
        rest = after;
        let opens = out.trim_end().to_ascii_lowercase_tail(4);
        if string.contains(['\n', '\r', '\x0c']) {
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
    out += rest;
    is_parted(&out).then_some(out)
}

/// Whether each `;` and brace of `css` is one that parts it: none is inside other brackets.
fn is_parted(css: &str) -> bool {
    let mut open = Vec::new();
    for c in css.bytes() {
        match c {
            b'(' => open.push(b')'),
            b'[' => open.push(b']'),
            b')' | b']' if open.last() == Some(&c) => {
                open.pop();
            }
            b';' | b'{' | b'}' if !open.is_empty() => return false,
            _ => {}
        }
    }
    true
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
        _ if is_filter(property) => Times::Filter,
        _ => Times::Once,
    };
    let mut found = Vec::new();
    let small = value.to_ascii_lowercase();
    // What the element around it has, which is not looked up. (A variable with an address is refused
    // where it gets that.)
    let takes_over = matches!(property, "mask" | "filter" | "clip-path" | "all")
        || property.starts_with("-webkit-mask")
        || property.starts_with("mask-");
    if takes_over
        && ["inherit", "revert"]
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
        self.is_grown |= scales(&css);
        self.has_dashes |= css.to_ascii_lowercase().contains("dasharray");
        // The blocks that are open, each with its selector and what its declarations name.
        let mut open: Vec<Block> = Vec::new();
        let mut from = 0;
        for (at, mark) in css.match_indices(['{', '}', ';']) {
            let text = css[from..at].trim();
            from = at + 1;
            if mark == "{" {
                // (The value of a variable may have such marks, too.)
                if text.starts_with("--") {
                    return None;
                }
                open.push(Block {
                    selector: text,
                    ..Block::default()
                });
                continue;
            }
            self.declaration(open.last_mut(), text)?;
            if mark == "}" {
                let block = open.pop()?;
                self.rule(block, open.is_empty());
            }
        }
        self.declaration(None, css[from..].trim())?;
        // (The end closes what is open.)
        while let Some(block) = open.pop() {
            self.rule(block, open.is_empty());
        }
        Some(())
    }

    fn declaration(&mut self, block: Option<&mut Block>, text: &str) -> Option<()> {
        if text.starts_with('@') {
            // (`@import` from the net is not asked for.)
            return named_by("", text)?.is_empty().then_some(());
        }
        let shadows = self.variables.look(text)?;
        let found = declared(text)?;
        match block {
            Some(block) => {
                block.found.extend(found);
                block.shadows = block.shadows.with(shadows);
            }
            None => {
                self.others.extend(found.into_iter().map(|(id, _)| id));
                self.other_shadows = self.other_shadows.most(shadows);
            }
        }
        Some(())
    }

    /// The work of the elements before each one, `pictures`, with that of the filters which styles name
    /// by their functions; and which elements have one.
    fn with_shadows(
        &self,
        pictures: &[u64],
        mut shadowed: Vec<(usize, Shadows)>,
        classes: &[(usize, String)],
    ) -> (Vec<u64>, Vec<bool>) {
        let of_class = |(at, class): &(usize, String)| {
            Some((*at, *self.shadows_by_class.get(class.as_str())?))
        };
        shadowed.extend(classes.iter().filter_map(of_class));
        let count = |shadows: Shadows| {
            let all = shadows.functions + shadows.variables * self.variables.functions;
            // (A blur is larger where it is scaled.)
            if self.is_scaled || self.is_grown {
                all * 4
            } else {
                all
            }
        };
        // (That something is scaled is in the price: nearly every diagram has the heads of arrows.)
        let of_any = match count(self.other_shadows) {
            0 => 0,
            _ if self.other_shadows.functions + self.other_shadows.variables == 1 => {
                FUNCTION_FOR_ANY
            }
            many => many * FUNCTION,
        };
        let mut own = vec![of_any; pictures.len()];
        for (at, shadows) in shadowed {
            own[at + 1] = own[at + 1].saturating_add(count(shadows) * FUNCTION);
        }
        own[0] = 0;
        let is_filtered = own[1..].iter().map(|own| *own > 0).collect();
        let mut sum = 0u64;
        let with = |(before, own): (&u64, u64)| {
            sum = sum.saturating_add(own);
            before.saturating_add(sum)
        };
        (pictures.iter().zip(own).map(with).collect(), is_filtered)
    }

    fn rule(&mut self, block: Block, is_alone: bool) {
        let Block {
            selector,
            found,
            shadows,
        } = block;
        if found.is_empty() && !shadows.is_any() {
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
                    let known = self.shadows_by_class.entry(class.clone()).or_default();
                    *known = known.most(shadows);
                    self.by_class.entry(class).or_default().push(found.clone());
                }
            }
            None => {
                self.others.extend(found.into_iter().map(|(id, _)| id));
                self.other_shadows = self.other_shadows.most(shadows);
            }
        }
    }
}

/// A block of a style sheet that is open: what its declarations name.
#[derive(Default)]
struct Block<'a> {
    selector: &'a str,
    found: Vec<Named>,
    shadows: Shadows,
}

/// The parts of a `<filter>`: each is made anew for every other one that takes it in.
#[derive(Default)]
struct Filter {
    /// What the results come to, by their names.
    results: HashMap<String, u64>,
    last: u64,
    /// Of the `<feMerge>` that is open, whose parts come after it: its own name.
    merge: Option<String>,
    /// The most that one of its parts comes to.
    most: u64,
    /// A part, or the filter itself, may be much work.
    is_much: bool,
}

impl Filter {
    fn new(attributes: &[(String, String)]) -> Self {
        // (Parts from another one, and sizes in terms of the shape.)
        let is_much = attributes
            .iter()
            .any(|(whole, _)| matches!(local(whole).as_str(), "href" | "primitiveunits"));
        Self {
            is_much,
            ..Self::default()
        }
    }

    /// What it is for each shape, when all its parts are little work: a shadow.
    fn price(&self) -> Option<u64> {
        (!self.is_much).then_some(SHADOWED.max(self.most * 10))
    }

    fn part(&mut self, name: &str, attributes: &[(String, String)]) -> Option<()> {
        let of = |name: &str| {
            let found = attributes.iter().find(|(whole, _)| whole == name);
            found.map(|(_, value)| value.trim())
        };
        let taken = |filter: &Self, name: &str| match of(name) {
            Some("SourceGraphic" | "SourceAlpha") => 1,
            // (A name that is not known is that of the part before.)
            Some(result) => filter.results.get(result).copied().unwrap_or(filter.last),
            None => filter.last,
        };
        let octaves = of("numOctaves").map_or(Some(1.0), |n| n.parse::<f64>().ok())?;
        if octaves > MOST_OCTAVES {
            return None;
        }
        let is_little = match name {
            "feoffset" | "femerge" | "femergenode" | "feblend" | "fecolormatrix"
            | "fecomposite" | "feflood" => true,
            "fegaussianblur" => of("stdDeviation").is_none_or(|by| {
                by.split([' ', ','])
                    .filter(|part| !part.is_empty())
                    .all(|part| part.parse::<f64>().is_ok_and(|by| by <= MOST_BLURRED))
            }),
            _ => false,
        };
        self.is_much |= !is_little;
        if name == "femergenode" {
            let more = taken(self, "in");
            self.last = self.last.saturating_add(more);
        } else {
            let own = if name == "fegaussianblur" { BLUR } else { 1 };
            let mut cost = own + taken(self, "in");
            if matches!(name, "feblend" | "fecomposite" | "fedisplacementmap") {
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
        self.most = self.most.max(self.last);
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

    #[test]
    fn a_shadow_is_little_work_and_other_filters_are_much() {
        // As Figma writes one.
        let shadow = "<filter id=\"f\" x=\"1\"><feFlood result=\"B\"/>\
            <feColorMatrix in=\"SourceAlpha\" result=\"h\"/><feOffset dy=\"4\"/>\
            <feGaussianBlur stdDeviation=\"2\"/><feComposite in2=\"h\"/><feColorMatrix/>\
            <feBlend in2=\"B\" result=\"e\"/><feBlend in=\"SourceGraphic\" in2=\"e\"/></filter>";
        let shapes = "<g filter=\"url(#f)\"><rect/></g>";
        assert!(is_shown(&format!("{shadow}{}", shapes.repeat(150))));
        assert!(!is_shown(&format!("{shadow}{}", shapes.repeat(400))));
        // The same scaled, or in a picture of a few units.
        for scaled in [
            format!("<g transform=\"scale(50)\">{}</g>", shapes.repeat(150)),
            format!(
                "<g style=\"transform:matrix(9,0,0,9,0,0)\">{}</g>",
                shapes.repeat(150)
            ),
            format!("<style>g{{ZOOM:50}}</style>{}", shapes.repeat(150)),
            format!("<svg viewBox=\"0 0 16,16\">{}</svg>", shapes.repeat(150)),
        ] {
            assert!(!is_shown(&format!("{shadow}{scaled}")), "{}", &scaled[..60]);
        }
        // One blur after another.
        let blurs = |count: usize| {
            let blur = "<feGaussianBlur stdDeviation=\"9\"/>".repeat(count);
            format!("<filter id=\"f\">{blur}</filter>{}", shapes.repeat(80))
        };
        assert!(is_shown(&blurs(3)));
        assert!(!is_shown(&blurs(20)));
        for part in [
            "<feTurbulence numOctaves=\"4\"/>",
            "<feMorphology radius=\"200\"/>",
            "<feGaussianBlur stdDeviation=\"2 40\"/>",
            "<feGaussianBlur stdDeviation=\"4e1\"/>",
            "<feImage/>",
            "<feOffset/></filter><filter id=\"f\" xlink:href=\"#g\"><feOffset/>",
            "<feOffset/></filter><filter id=\"f\" primitiveUnits=\"objectBoundingBox\">\
             <feGaussianBlur stdDeviation=\"2\"/>",
        ] {
            let filter = format!("<filter id=\"f\">{part}<feOffset/></filter>");
            assert!(
                !is_shown(&format!("{filter}{}", shapes.repeat(100))),
                "{part}"
            );
        }
    }

    #[test]
    fn letters_and_long_paths_are_work_when_they_are_repeated() {
        let repeated = |body: &str, levels: usize| {
            nested(levels, |to| format!("<use href=\"#a{to}\"/>"))
                .replace("<path d=\"M0 0h1\"/>", body)
        };
        let text = |letters: usize| format!("<text>{}</text>", "abc def gh".repeat(letters / 10));
        assert!(!is_shown(&repeated(&text(6000), 3)));
        assert!(!is_shown(&repeated(&text(600), 4)));
        assert!(is_shown(&repeated(&text(60), 3)));
        assert!(is_shown(&text(600_000)));
        let long = text(300).replace("<text", "<text textLength=\"99\"");
        assert!(is_shown(&repeated(&text(300), 3)));
        assert!(!is_shown(&repeated(&long, 3)));
        // Inside an element of its own, and after it.
        for body in [
            format!("<text><tspan>{}</tspan></text>", "żółw ".repeat(1200)),
            format!("<text><tspan/>{}</text>", "żółw ".repeat(1200)),
            format!("<text><![CDATA[{}]]></text>", "żółw ".repeat(1200)),
        ] {
            assert!(!is_shown(&repeated(&body, 3)));
        }
        let path = |points: usize| format!("<path d=\"M0 0{}\"/>", "L800 600".repeat(points));
        assert!(!is_shown(&repeated(&path(2000), 3)));
        assert!(is_shown(&repeated(&path(100), 3)));
        assert!(is_shown(&path(200_000)));
    }

    #[test]
    fn what_a_picture_does_nothing_with_keeps_none_from_being_shown() {
        for body in [
            "<g style=\"--_ds:drop-shadow(4px 4px 0 red)\"><rect filter=\"var(--_ds)\"/></g>",
            "<script>init()</script><rect/>",
            "<script href=\"viewer.js\"/><rect/>",
            "<image href=\"logo.svg\"/>",
            "<image href=\"../a b.png\"/>",
            "<image xlink:href=\"file:///home/Żaneta/a.png\"/>",
        ] {
            assert!(is_shown(body), "{body}");
        }
        // A variable with an address in it is one that is not followed, wherever it is used.
        for body in [
            "<g id=\"a\"/><rect style=\"--v:url(#a)\"/><rect mask=\"var(--v)\"/>",
            "<g id=\"a\"/><style>@property --v{syntax:\"*\";initial-value:url(#a)}</style>\
             <rect mask=\"var(--v)\"/>",
            "<image href=\"file:///a.svg#b\"/>",
        ] {
            assert!(!is_shown(body), "{body}");
        }
    }

    #[test]
    fn a_filter_of_variables_does_not_double_with_each() {
        let shadow = "drop-shadow(1px 1px 9px red)";
        let doubled: String = (0..14)
            .map(|v| format!("--v{v}:var(--v{0}) var(--v{0});", v + 1))
            .collect();
        for body in [
            format!("<g style=\"{doubled}--v14:{shadow}\"><rect style=\"filter:var(--v0)\"/></g>"),
            format!("<g style=\"{doubled}\"><rect filter=\"VAR(--v0)\"/></g>"),
            format!("<style>.a{{{doubled}}}.b{{-webkit-filter:var(--v0)}}</style>"),
            format!("<g style=\"--v:{};filter:var(--v)\"/>", shadow.repeat(5)),
            format!("<style>.a{{filter:{}}}</style>", shadow.repeat(5)),
            format!("<g filter=\"{}\"/>", "var(--v) ".repeat(60)),
        ] {
            assert!(!is_shown(&body), "{}", &body[..60]);
        }
        for joined in [
            format!("--a:{shadow} var(--b)"),
            "--a:var(--b)var(--c)".to_owned(),
            "--a:var(--x,var(--b) var(--c))".to_owned(),
            "--a:x(var(--b)) VAR(--c".to_owned(),
            "--a:var(--b,(;))var(--c)".to_owned(),
            "--a:var(--b,(];))var(--c)".to_owned(),
            "--a:{;}var(--b)var(--c)".to_owned(),
            "--a:attr(data-a type(*))".to_owned(),
            "--a:--f()".to_owned(),
        ] {
            let body = format!("<g style=\"{joined}\"><b filter=\"var(--a)\"/></g>");
            assert!(!is_shown(&body), "{body}");
        }
        for css in [
            format!(
                "@property --v{{syntax:\"*\";initial-value:{}}}",
                shadow.repeat(5)
            ),
            "@property --v{syntax:\"*\";initial-value:var(--a)var(--b)}".to_owned(),
            "b{--v:{}a:var(--a)var(--b)}".to_owned(),
            "b{--v:[;]var(--a)var(--b)}".to_owned(),
            "b{filter:attr(data-f type(*))}".to_owned(),
            format!("b{{filter:{}}}", "sepia(.5)".repeat(100)),
            format!("url(/*){{}}b{{filter:{}}}url(*/){{}}", shadow.repeat(5)),
            format!("url(a'b){{}}b{{filter:{}}}url(c'd){{}}", shadow.repeat(5)),
            format!("x{{y:'&#13;;}}b{{filter:{}}}x{{y:'}}", shadow.repeat(5)),
            format!("b{{box-shadow:{}0 0}}", "0 0 9px red,".repeat(900)),
        ] {
            let body = format!("<style>{css}.a{{filter:var(--v)}}</style><b class=\"a\"/>");
            assert!(!is_shown(&body), "{body}");
        }
        // As Mermaid 13 writes them: each comes to one.
        assert!(is_shown(&format!(
            "<g style=\"--_l:var(--mermaid-lineColor,#1f2240);--_ah:var(--mermaid-ah,var(--_l));\
             --_ds:var(--mermaid-dropShadow,{shadow});--_t:var(--t,color(from color(from var(--_l) \
             srgb calc(1 + r)) srgb r g b))\">{}</g>",
            "<rect filter=\"var(--_ds)\"/>".repeat(60)
        )));
        // Variables of variables are for colours as well.
        assert!(is_shown(&format!(
            "<g style=\"{doubled}\"><rect style=\"fill:var(--v0);filter:{shadow}\"/></g>"
        )));
    }

    #[test]
    fn a_shadow_without_a_filter_costs_as_much_as_one() {
        let shadow = "drop-shadow(1px 1px 9px red)";
        let rects = |of: &str, count: usize| format!("<rect {of}/>").repeat(count);
        let variable = format!("--v:{shadow}");
        for (before, of) in [
            (String::new(), format!("style=\"filter:{shadow}\"")),
            (String::new(), format!("filter=\"{shadow}\"")),
            (
                format!("<style>.a,.b{{filter:{shadow}}}</style>"),
                "class=\"b\"".to_owned(),
            ),
            (
                format!("<style>g{{{variable}}}</style>"),
                "filter=\"var(--v)\"".to_owned(),
            ),
        ] {
            assert!(is_shown(&format!("{before}{}", rects(&of, 80))), "{of}");
            assert!(!is_shown(&format!("{before}{}", rects(&of, 120))), "{of}");
            let one = format!("<rect {of}/>");
            let uses = nested(3, |to| format!("<use href=\"#a{to}\"/>"));
            let repeated = uses.replace("<path d=\"M0 0h1\"/>", &one);
            assert!(!is_shown(&format!("{before}{repeated}")), "{of}");
        }
        // Whom it is for is not looked at.
        let of_any = format!("<style>#b rect{{filter:{shadow}}}</style>");
        assert!(is_shown(&format!("{of_any}{}", rects("", 500))));
        assert!(!is_shown(&format!("{of_any}{}", rects("", 800))));
        let heads = "<marker viewBox=\"0 0 10 10\" markerUnits=\"userSpaceOnUse\" \
                     markerWidth=\"8\" markerHeight=\"8\"/>";
        for grown in [
            heads.replace("\"8\"", "\"300\""),
            heads.replace("userSpaceOnUse", "strokeWidth"),
            "<g transform=\"scale(50)\"/>".to_owned(),
            "<g style=\"zoom:9\"/>".to_owned(),
            "<style>b{scale:9}</style>".to_owned(),
        ] {
            assert!(!is_shown(&format!("{of_any}{grown}")), "{grown}");
        }
        assert!(is_shown(&format!("{of_any}{heads}{}", rects("", 500))));
        let four = of_any.replace(shadow, &shadow.repeat(4));
        assert!(is_shown(&format!("{four}{}", rects("", 20))));
        assert!(!is_shown(&format!("{four}{}", rects("", 100))));
        let hover = "<style>b:hover{scale:1.05}</style><path viewBox=\"0 0 15 15\"/>";
        assert!(is_shown(&format!("{of_any}{hover}")));
        for (size, shown) in [
            ("0 0 404 92\"", true),
            ("0 0 16 12\"", false),
            ("0 0 404 9\" preserveAspectRatio=\"none\"", false),
        ] {
            let svg = format!("<svg viewBox=\"{size}>{of_any}</svg>");
            assert_eq!(is_drawn_in_time(&url(&svg)), shown, "{size}");
        }
        // An outline, and a glow.
        assert!(is_shown(&rects(
            &format!("style=\"filter:{}\"", shadow.repeat(4)),
            10
        )));
        // Wide ones, and those whose size cannot be told: eight of 200 px stop a browser.
        for wide in [
            "21px",
            "200px",
            "1e2",
            "2em",
            "5pt",
            "calc(9px)",
            "var(--w)",
            "calc(1px*(2))",
        ] {
            for of in [
                format!("filter=\"blur({wide})\""),
                format!("style=\"filter:drop-shadow(1px 1px {wide} red)\""),
                format!("style=\"--v:drop-shadow({wide} 0 0 #123);filter:var(--v)\""),
            ] {
                assert!(!is_shown(&rects(&of, 1)), "{of}");
            }
        }
        for near in [
            "20px",
            "0",
            "-4.5px 2px",
            "1px 1px 9px rgb(200 200 200/.5)",
            "0 0 color-mix(in srgb,red 90%,blue)",
        ] {
            let of = format!("filter=\"drop-shadow({near})\"");
            assert!(is_shown(&rects(&of, 60)), "{of}");
        }
        // Scaled, also when the size cannot be read.
        // (And one inside the picture, whatever it says.)
        for size in ["0 0 900 900", "0 0 16\n12", "0 0 16 12", "0 0 1e2 x", "0 0"] {
            let small = format!("<svg viewBox=\"{size}\">");
            let shapes = rects(&format!("filter=\"{shadow}\""), 60);
            assert!(!is_shown(&format!("{small}{shapes}</svg>")), "{size}");
        }
        let pattern = "<pattern patternTransform=\"scale(9)\"/>";
        let shapes = rects(&format!("filter=\"{shadow}\""), 60);
        assert!(!is_shown(&format!("{pattern}{shapes}")));
        assert!(!is_shown(&format!("<marker viewBox=\"0 0 1 1\"/>{shapes}")));
        for still in [
            "<g transform=\"scale(1) scale(.5,-1)\"/>",
            "<g transform=\"matrix(1 0 0 1 300 200)\"/>",
            "<style>.color-scale{--my-scale:9;filter:grayscale(90)}</style>",
        ] {
            assert!(is_shown(&format!("{still}{shapes}")), "{still}");
        }
        // Each in the one before.
        let inside =
            |count: usize| format!("<g filter=\"{shadow}\">").repeat(count) + &"</g>".repeat(count);
        assert!(is_shown(&inside(7).repeat(5)));
        assert!(!is_shown(&inside(13)));
        let filter = "<filter id=\"f\"><feOffset/></filter>";
        for name in ["filter", "-webkit-filter"] {
            let open = format!("<g style=\"{name}:url(#f)\">").repeat(30);
            assert!(!is_shown(&format!("{filter}{open}{}", "</g>".repeat(30))));
        }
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
        for doubled in [
            "<feBlend in=\"n\" in2=\"n\"/>",
            "<feBlend/>",
            "<feComposite/>",
        ] {
            assert!(!is_shown(&filter(doubled.repeat(20))), "{doubled}");
        }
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

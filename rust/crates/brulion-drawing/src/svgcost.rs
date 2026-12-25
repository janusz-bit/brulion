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
/// How many times its own size, and more, the attributes of a picture may come to: a `<!ATTLIST>`
/// gives each element those it does not have, and an entity is what it stands for.
const MOST_GIVEN: (usize, usize) = (4, 1_000_000);
/// Pictures inside pictures.
const MOST_INSIDE: usize = 3;
/// How often the parts of a filter may be made: each goes into those that name it.
const MOST_FILTERED: u64 = 1_000;

/// A shape that is drawn with a filter, or in dashes, is the work of so many plain ones.
const FILTERED: u64 = 500;
/// A shape with a shadow, whose filter has only the parts that are little work ([`Filter::price`]):
/// at least so much, and that for blurs up to so far.
const SHADOWED: u64 = 250;
const BLURRED: f64 = 10.0;
/// A blur is so many of the other parts of a shadow.
const BLUR: u64 = 20;
/// Shadows and blurs that a style may name without a `<filter>` (`drop-shadow()`).
const MOST_FUNCTIONS: u64 = 4;
/// Functions of a filter that are no shadows, which are little work.
const MOST_PLAIN_FUNCTIONS: u64 = 20;
/// What a browser draws in a millisecond: [`MOST_REPEATED`] is some three seconds.
const IN_A_MILLISECOND: f64 = 33.0;
/// How large a picture is shown, in pixels: what is less wide and high in it is enlarged.
const SHOWN: (f64, f64) = (800.0, 600.0);
/// The letters of a picture that does not say how large they are.
const LETTER: f64 = 16.0;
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
const COLOURS: &str = " rgb rgba hsl hsla hwb lab lch oklab oklch color color-mix light-dark ";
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
    /// Once, as a filter, which is more work than its parts ([`Picture::filtered`]).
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
    /// The filters that are little work, by their places.
    shadows: HashMap<usize, Filter>,
    /// How each element is drawn.
    around: Vec<Around>,
}

/// What the elements around one, and itself, do to a filter in it.
#[derive(Clone, Copy)]
struct Around {
    /// The filters: each one draws all that is in it anew, and wider.
    filters: u64,
    /// How many times larger it is shown, and a blur with it.
    scale: f64,
}

impl Around {
    const NOTHING: Self = Self {
        filters: 0,
        scale: 1.0,
    };

    fn with(self, other: Self) -> Self {
        let scale = self.scale * other.scale;
        Self {
            filters: self.filters.saturating_add(other.filters),
            // (Nothing, without end.)
            scale: if scale.is_nan() { f64::INFINITY } else { scale },
        }
    }

    fn most(self, other: Self) -> Self {
        Self {
            filters: self.filters.max(other.filters),
            scale: self.scale.max(other.scale),
        }
    }
}

/// The milliseconds a browser takes for a filter that blurs `by` so many pixels, over a whole picture,
/// as measured in Chromium.
fn alone(by: f64) -> f64 {
    2.5 + 0.1 * by
}

/// And the milliseconds more for each filter around it.
fn inside_another(by: f64) -> f64 {
    0.2 + 0.75 * by + 0.025 * by * by
}

/// So many times larger; what is nothing stays that.
fn larger(by: f64, scale: f64) -> f64 {
    if by > 0.0 { by * scale } else { 0.0 }
}

/// The work of so many milliseconds.
fn work_of(milliseconds: f64) -> u64 {
    // (Without end, and none of it: that is no number, and would be nothing.)
    if milliseconds.is_nan() {
        return u64::MAX;
    }
    (milliseconds * IN_A_MILLISECOND) as u64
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
                let each = match reference.times {
                    Times::Filter => picture.filtered(reference.at, target, cost),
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

/// The ways from reference to reference that lead to a filter.
struct Ways<'a> {
    picture: &'a Picture,
    /// How many elements before each one have a filter.
    filters: &'a [usize],
    /// What is around the filters in an element, by its place; `None` where there is none.
    known: HashMap<usize, Option<Around>>,
    steps: u64,
}

impl Ways<'_> {
    /// The most that is around a filter by the references in `from..to`, `Some(None)` when none leads
    /// to one, and `None` for too much.
    fn within(&mut self, from: usize, to: usize, depth: usize) -> Option<Option<Around>> {
        if depth > DEEPEST {
            return None;
        }
        let picture = self.picture;
        let first = picture.references.partition_point(|r| r.at < from);
        let has_own = self.filters[to] > self.filters[from];
        let mut most = has_own.then_some(Around::NOTHING);
        for reference in picture.references[first..].iter().take_while(|r| r.at < to) {
            for &target in &picture.targets[reference.target] {
                self.steps += 1;
                if self.steps > MOST_STEPS {
                    return None;
                }
                let inner = match self.known.get(&target) {
                    Some(inner) => *inner,
                    None => {
                        let inner = self.within(target, picture.ends[target], depth + 1)?;
                        self.known.insert(target, inner);
                        inner
                    }
                };
                if let Some(inner) = inner {
                    let way = picture.around[reference.at].with(inner);
                    most = Some(most.map_or(way, |most| most.most(way)));
                }
            }
        }
        Some(most)
    }
}

impl Picture {
    fn times(&self, reference: &Reference) -> Option<u64> {
        let (from, to) = (reference.at, self.ends[reference.at]);
        match reference.times {
            Times::Once | Times::Filter => return Some(1),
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

    /// Puts what is around the references to an element around that too: the most of all ways to one.
    fn look_around(&mut self, has_filter: &[bool]) -> Option<()> {
        let mut filters = vec![0usize];
        for has in has_filter {
            filters.push(filters[filters.len() - 1] + usize::from(*has));
        }
        let mut ways = Ways {
            picture: self,
            filters: &filters,
            known: HashMap::new(),
            steps: 0,
        };
        // (At least nothing: they are drawn in their own place as well.)
        let most = ways
            .within(0, has_filter.len(), 0)?
            .unwrap_or(Around::NOTHING);
        let mut is_named = vec![false; self.targets.len()];
        for reference in &self.references {
            is_named[reference.target] = true;
        }
        let named = self.targets.iter().zip(is_named).filter(|(_, is)| *is);
        let mut places: Vec<usize> = named.flat_map(|(those, _)| those.iter().copied()).collect();
        places.sort_unstable();
        let mut until = 0;
        for from in places {
            let end = self.ends[from];
            for around in self.around.iter_mut().take(end).skip(from.max(until)) {
                *around = most.with(*around);
            }
            until = until.max(end);
        }
        Some(())
    }

    /// The work of the filter `target`, whose parts come to `cost`, for the element `at`.
    fn filtered(&self, at: usize, target: usize, cost: u64) -> u64 {
        let Around { filters, scale } = self.around[at];
        match self.shadows.get(&target) {
            Some(filter) => cost.saturating_add(filter.price(filters.saturating_sub(1), scale)),
            None => cost.saturating_mul(FILTERED).saturating_mul(filters),
        }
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
    shadows: HashMap<usize, Filter>,
    named: Vec<(usize, Named)>,
    /// What the attributes of an element do.
    effects: Vec<(usize, Effect)>,
    classes: Vec<(usize, String)>,
    /// How many times larger the picture is shown than it is written.
    scale: f64,
    /// The heads of arrows whose size goes by their lines.
    heads: Vec<usize>,
    /// The elements of each name.
    names: HashMap<String, Vec<usize>>,
    sheet: Sheet,
}

/// The rules of the style sheets that name an element.
#[derive(Default)]
struct Sheet {
    by_class: HashMap<String, Vec<Rc<Vec<Named>>>>,
    /// What the rules do to the elements of a class (`.class`), of a name, with an id (`#id`), and to
    /// whatever elements else.
    effects: HashMap<String, Effect>,
    others_effect: Effect,
    /// One of them draws in dashes: whom it is for is not looked at.
    has_dashes: bool,
    /// Of rules for whatever elements else.
    others: HashSet<String>,
    variables: Variables,
}

/// The filters that a style has without a `<filter>`.
#[derive(Clone, Copy, Default)]
struct Shadows {
    functions: u64,
    variables: u64,
    blur: Blur,
}

/// How far the widest of some shadows goes: in pixels, and in letters (`em`).
#[derive(Clone, Copy, Default)]
struct Blur {
    pixels: f64,
    letters: f64,
}

impl Blur {
    fn most(self, other: Self) -> Self {
        Self {
            pixels: self.pixels.max(other.pixels),
            letters: self.letters.max(other.letters),
        }
    }
}

/// What a style does to its element.
#[derive(Clone, Copy)]
struct Effect {
    shadows: Shadows,
    /// How many times larger it is drawn.
    scale: f64,
}

impl Default for Effect {
    fn default() -> Self {
        Self {
            shadows: Shadows::default(),
            scale: 1.0,
        }
    }
}

impl Effect {
    fn is_any(self) -> bool {
        self.shadows.functions + self.shadows.variables > 0 || self.scale != 1.0
    }

    /// Both of them.
    fn with(self, other: Self) -> Self {
        Self {
            shadows: Shadows {
                functions: self.shadows.functions + other.shadows.functions,
                variables: self.shadows.variables + other.shadows.variables,
                blur: self.shadows.blur.most(other.shadows.blur),
            },
            scale: self.scale * other.scale,
        }
    }

    /// One of them, whichever it is.
    fn or(self, other: Self) -> Self {
        Self {
            shadows: Shadows {
                functions: self.shadows.functions.max(other.shadows.functions),
                variables: self.shadows.variables.max(other.shadows.variables),
                blur: self.shadows.blur.most(other.shadows.blur),
            },
            scale: self.scale.max(other.scale),
        }
    }
}

/// The variables of the picture: one that is made of two others can double with each of them, and a
/// filter draws what it comes to. So with a filter that has one, each is plain: known functions alone,
/// and one variable at the most.
#[derive(Default)]
struct Variables {
    in_filters: bool,
    are_not_plain: bool,
    /// The most shadows in one of them, and how far they go.
    functions: u64,
    blur: Blur,
    /// The largest letters that anything in the picture asks for, in pixels.
    letter: f64,
    /// The same of the widest line.
    stroke: f64,
}

impl Variables {
    /// What `declaration` does; `None` when its shadows are not plain.
    fn look(&mut self, declaration: &str) -> Option<Effect> {
        let small = declaration.to_ascii_lowercase();
        let Some((property, value)) = small.split_once(':') else {
            return Some(Effect::default());
        };
        let property = property.trim();
        match property {
            "font" | "font-size" => self.letter = self.letter.max(largest_in(value)),
            "stroke-width" => self.stroke = self.stroke.max(largest_in(value)),
            _ => {}
        }
        let has_layers = property.ends_with("shadow")
            || ["--", "background", "mask", "border-image", "-webkit-mask"]
                .iter()
                .any(|with| property.starts_with(with));
        if has_layers && value.matches(',').count() > MOST_COMMAS {
            return None;
        }
        let is_variable = property.starts_with("--") || property == "initial-value";
        if !is_variable && !is_filter(property) {
            // (Another style may take its place: what makes it smaller is not counted on.)
            let scale = scale_of(property, value).max(1.0);
            return Some(Effect {
                scale,
                ..Effect::default()
            });
        }
        // (Of an old Internet Explorer: nothing for any other browser.)
        if value.trim_start().starts_with("progid:") {
            return Some(Effect::default());
        }
        let mut shadows = Shadows {
            blur: blur_of(value),
            ..Shadows::default()
        };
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
        are_known &= others <= MOST_PLAIN_FUNCTIONS && shadows.blur.pixels.is_finite();
        if is_variable {
            let is_joined = shadows.variables > 0 && joined(value) > 1;
            self.are_not_plain |= !are_known || is_joined || shadows.functions > MOST_FUNCTIONS;
            self.functions = self.functions.max(shadows.functions);
            self.blur = self.blur.most(shadows.blur);
            return Some(Effect::default());
        }
        self.in_filters |= shadows.variables > 0;
        let is_plain = are_known && shadows.functions + shadows.variables <= MOST_FUNCTIONS;
        is_plain.then_some(Effect {
            shadows,
            ..Effect::default()
        })
    }

    /// The shadows of an element, and how far they go in pixels.
    fn drawn(&self, shadows: Shadows) -> (u64, f64) {
        let functions = shadows.functions + shadows.variables * self.functions;
        let blur = match shadows.variables {
            0 => shadows.blur,
            _ => shadows.blur.most(self.blur),
        };
        let letters = match blur.letters {
            0.0 => 0.0,
            by => by * self.letter.max(LETTER),
        };
        (functions, blur.pixels.max(letters))
    }
}

/// How many pixels one of `unit` is; `None` for one that depends on what is around it.
fn pixels_of(unit: &str) -> Option<f64> {
    Some(match unit {
        "" | "px" => 1.0,
        "pt" => 4.0 / 3.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 9.6 / 2.54,
        "q" => 2.4 / 2.54,
        _ => return None,
    })
}

/// The number `text`, in small letters, begins with, its unit, and what follows.
fn number_in(text: &str) -> Option<(f64, &str, &str)> {
    let bytes = text.as_bytes();
    let digits = |from: usize| {
        let more = bytes[from..].iter().take_while(|b| b.is_ascii_digit());
        from + more.count()
    };
    let is_at = |at: usize, of: &[u8]| bytes.get(at).is_some_and(|b| of.contains(b));
    let mut end = digits(usize::from(is_at(0, b"+-")));
    if is_at(end, b".") {
        end = digits(end + 1);
    }
    if is_at(end, b"e") {
        let from = end + 1 + usize::from(is_at(end + 1, b"+-"));
        end = if digits(from) > from {
            digits(from)
        } else {
            end
        };
    }
    let number = text[..end].parse().ok()?;
    let rest = text[end..].trim_start_matches(|c: char| c.is_ascii_lowercase() || c == '%');
    Some((number, &text[end..text.len() - rest.len()], rest))
}

/// The numbers of a list, also of one without commas (`1-.5.5`); one without end for what is none.
fn numbers_in(list: &str) -> impl Iterator<Item = f64> {
    let is_between = |c: char| c == ',' || c.is_ascii_whitespace();
    let mut rest = list.trim_start_matches(is_between);
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let Some((number, unit @ ("" | "%"), after)) = number_in(rest) else {
            rest = "";
            return Some(f64::INFINITY);
        };
        rest = after.trim_start_matches(is_between);
        Some(if unit == "%" { number / 100.0 } else { number })
    })
}

/// The largest number in the shadows and blurs of `value`, in small letters, without those of their
/// colours; one without end where it cannot be told.
fn blur_of(value: &str) -> Blur {
    let without_end = Blur {
        pixels: f64::INFINITY,
        ..Blur::default()
    };
    let mut most = Blur::default();
    let mut rest = value;
    while let Some(at) = rest.find('(') {
        let name = &rest[..at];
        rest = &rest[at + 1..];
        if !name.ends_with("blur") && !name.ends_with("drop-shadow") {
            continue;
        }
        let mut sizes = 0;
        loop {
            rest = rest.trim_start_matches(|c: char| c == ',' || c.is_ascii_whitespace());
            let is_in_name = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_');
            if rest.is_empty() {
                break;
            } else if let Some(after) = rest.strip_prefix(')') {
                rest = after;
                break;
            } else if let Some(colour) = rest.strip_prefix('#') {
                rest = colour.trim_start_matches(is_in_name);
            } else if let Some((number, unit, after)) = number_in(rest) {
                let own = match (unit, pixels_of(unit)) {
                    (_, Some(pixels)) => Blur {
                        pixels: number.abs() * pixels,
                        ..Blur::default()
                    },
                    ("em" | "rem", _) => Blur {
                        letters: number.abs(),
                        ..Blur::default()
                    },
                    _ => return without_end,
                };
                most = most.most(own);
                sizes += 1;
                rest = after;
            } else {
                let after = rest.trim_start_matches(is_in_name);
                let name = &rest[..rest.len() - after.len()];
                let Some(inside) = after.strip_prefix('(') else {
                    // (The name of a colour.)
                    if name.is_empty() || name.starts_with('-') {
                        return without_end;
                    }
                    rest = after;
                    continue;
                };
                // (With three sizes there is nothing left for a variable to be but the colour.)
                if !COLOURS.contains(&format!(" {name} ")) && !(name == "var" && sizes == 3) {
                    return without_end;
                }
                let mut depth = 1;
                let end = inside.bytes().position(|b| {
                    depth += i32::from(b == b'(') - i32::from(b == b')');
                    depth == 0
                });
                rest = end.map_or("", |end| &inside[end + 1..]);
            }
        }
    }
    most
}

/// The largest size that the `value` of `font-size`, `font` or `stroke-width` may ask for, in pixels.
fn largest_in(value: &str) -> f64 {
    let mut most = 0.0f64;
    for part in value.split(|c: char| c.is_ascii_whitespace() || matches!(c, '/' | ',')) {
        let is_known = |c: char| c.is_alphabetic() || matches!(c, '-' | '"' | '\'' | '!' | '_');
        // (As large as what is around it, and more.)
        if part == "larger" || part.contains('(') {
            return f64::INFINITY;
        }
        most = most.max(match number_in(part) {
            Some((number, unit, "")) => pixels_of(unit).map_or(f64::INFINITY, |by| number * by),
            _ if part.chars().all(is_known) => 0.0,
            _ => f64::INFINITY,
        });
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

/// How many times larger the `value` of `property`, both in small letters, makes an element; without
/// end where that cannot be told.
fn scale_of(property: &str, value: &str) -> f64 {
    let largest = |list: &str| numbers_in(list).map(f64::abs).fold(0.0, f64::max);
    let value = value.split('!').next().unwrap_or_default().trim();
    match property {
        "scale" | "zoom" => match value {
            "none" | "normal" | "auto" | "" => 1.0,
            _ => largest(value),
        },
        "transform" | "-webkit-transform" | "patterntransform" | "gradienttransform" => {
            let mut all = 1.0;
            for function in value.split(')') {
                let function = function.trim_matches(|c: char| c == ',' || c.is_ascii_whitespace());
                if matches!(function, "" | "none") {
                    continue;
                }
                let (name, sizes) = function.split_once('(').unwrap_or((function, "?"));
                all *= match name.trim_end() {
                    "scale" | "scalex" | "scaley" | "scale3d" => largest(sizes),
                    "translate" | "translatex" | "translatey" | "rotate" => 1.0,
                    "matrix" => {
                        let of: Vec<f64> = numbers_in(sizes).take(4).collect();
                        // (How long the sides of a square become.)
                        match of[..] {
                            [a, b, c, d] => f64::max(a.hypot(b), c.hypot(d)),
                            _ => f64::INFINITY,
                        }
                    }
                    _ => f64::INFINITY,
                };
            }
            all
        }
        _ => 1.0,
    }
}

/// How many times larger what is in the element `name` is drawn than it is written: the picture as a
/// whole, and one in it.
fn enlarged(name: &str, attributes: &[(String, String)], is_root: bool) -> f64 {
    let of = |name: &str| {
        let found = attributes.iter().find(|(whole, _)| whole == name);
        found.map(|(_, value)| value.trim())
    };
    // Without end for one that cannot be told.
    let size = |side: &str, whole: f64| {
        let text = of(side)?.to_ascii_lowercase();
        if matches!(text.as_str(), "" | "auto") {
            return None;
        }
        Some(match number_in(&text) {
            Some((number, "%", "")) => number / 100.0 * whole,
            Some((number, unit, "")) => pixels_of(unit).map_or(f64::INFINITY, |by| number * by),
            _ => f64::INFINITY,
        })
    };
    let own = match name {
        "marker" => [size("markerWidth", SHOWN.0), size("markerHeight", SHOWN.1)],
        _ => [size("width", SHOWN.0), size("height", SHOWN.1)],
    };
    // (A style may make it as large as the picture.)
    let as_large = |own: Option<f64>, whole: f64| own.map_or(whole, |own| own.max(whole));
    let (wide, high) = match name {
        _ if is_root => SHOWN,
        "marker" => (own[0].unwrap_or(3.0), own[1].unwrap_or(3.0)),
        _ => (as_large(own[0], SHOWN.0), as_large(own[1], SHOWN.1)),
    };
    // (A symbol, or another picture, is as large as this one says.)
    if matches!(name, "use" | "image") {
        return f64::max(wide / SHOWN.0, high / SHOWN.1);
    }
    let view = match of("viewBox") {
        // (Mermaid gives one to a path, which has none.)
        Some(view) if matches!(name, "svg" | "symbol" | "marker" | "pattern" | "view") => {
            let parts = view.split(|c: char| c.is_ascii_whitespace() || c == ',');
            let parts = parts.filter(|part| !part.is_empty()).map(str::parse::<f64>);
            match parts.collect::<Result<Vec<f64>, _>>().as_deref() {
                Ok(&[_, _, w, h]) if [w, h].iter().all(|by| by.is_finite() && *by > 0.0) => (w, h),
                _ => return f64::INFINITY,
            }
        }
        _ if is_root => match own {
            [Some(wide), Some(high)] if wide > 0.0 && high > 0.0 => (wide, high),
            _ => return 1.0,
        },
        _ => return 1.0,
    };
    let (across, down) = (wide / view.0, high / view.1);
    match of("preserveAspectRatio") {
        None => across.min(down),
        Some(_) => across.max(down),
    }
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
    let mut given = 0;
    while !xml.at_end() {
        match xml.read_next() {
            TokenType::StartElement => {
                let sizes = xml.attributes().iter();
                given += sizes
                    .map(|a| a.qualified_name.len() + a.value.len())
                    .sum::<usize>();
                if given > MOST_GIVEN.0 * svg.len() + MOST_GIVEN.1 {
                    return None;
                }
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
                let around = open.last().map(|(at, _)| *at);
                r.element(&name, &attributes, around, inside)?;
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
                        let filter = filters.pop().filter(|filter| !filter.is_much);
                        r.shadows.extend(filter.map(|filter| (at, filter)));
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
        around: Option<usize>,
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
        let mut effect = Effect::default();
        let scale = enlarged(name, attributes, at == 0);
        if at == 0 {
            self.scale = scale;
        } else {
            effect.scale = scale;
        }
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
                    Address::Svg(data) => {
                        let cost = cost_of(data, inside + 1)? as f64 * scale;
                        pictures = u64::saturating_add(pictures, cost as u64);
                    }
                    Address::Elsewhere => {}
                },
                "textlength" => self.has_text_length = true,
                // (Sizes in terms of the shape.)
                "patterncontentunits" | "maskcontentunits" | "clippathunits"
                    if value.trim() == "objectBoundingBox" =>
                {
                    effect.scale *= SHOWN.0;
                }
                "from" | "to" | "by" | "values" if name == "animatetransform" => {
                    let sizes = value.split([';', ',', ' ']);
                    let is_type = |(name, value): &(String, String)| {
                        name == "type" && matches!(value.trim(), "rotate" | "translate")
                    };
                    if !attributes.iter().any(is_type) {
                        let sizes = sizes.filter(|size| !size.is_empty());
                        let by = sizes
                            .map(|size| scale_of("scale", size))
                            .fold(1.0, f64::max);
                        let scale = Effect {
                            scale: by,
                            ..Effect::default()
                        };
                        self.effects.extend(around.map(|around| (around, scale)));
                    }
                }
                "srcset" | "background" | "poster" => return None,
                "stroke-dasharray" => work = DASHED,
                "style" => {
                    let style = tokens(value)?;
                    if style.to_ascii_lowercase().contains("dasharray") {
                        work = DASHED;
                    }
                    if style.contains(['{', '}']) {
                        return None;
                    }
                    for declaration in style.split(';') {
                        effect = effect.with(self.sheet.variables.look(declaration)?);
                        let found = declared(declaration)?;
                        self.named
                            .extend(found.into_iter().map(|named| (at, named)));
                    }
                }
                "fill" | "stroke" | "clip-path" | "mask" | "filter" | "marker" | "marker-start"
                | "marker-mid" | "marker-end" => {
                    let value = tokens(value)?;
                    let own = format!("{attribute}:{value}");
                    effect = effect.with(self.sheet.variables.look(&own)?);
                    let found = named_by(&attribute, &value)?;
                    self.named
                        .extend(found.into_iter().map(|named| (at, named)));
                }
                "transform" | "patterntransform" | "font-size" | "stroke-width" => {
                    let own = format!("{attribute}:{value}");
                    effect = effect.with(self.sheet.variables.look(&own)?);
                }
                _ => {}
            }
        }
        if effect.is_any() {
            self.effects.push((at, effect));
        }
        let is_fixed = |(name, value): &(String, String)| {
            name == "markerUnits" && value.trim() == "userSpaceOnUse"
        };
        if name == "marker" && !attributes.iter().any(is_fixed) {
            self.heads.push(at);
        }
        match self.names.get_mut(name) {
            Some(those) => those.push(at),
            None => {
                self.names.insert(name.to_owned(), vec![at]);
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
            shadows,
            pictures,
            ..
        } = self;
        if sheet.variables.in_filters && sheet.variables.are_not_plain {
            return None;
        }
        let mut own = vec![sheet.others_effect; ends.len()];
        // (As much larger as its line is wide.)
        let lines = sheet.variables.stroke.max(1.0);
        for at in self.heads {
            own[at].scale *= lines;
        }
        for (at, effect) in self.effects {
            own[at] = own[at].with(effect);
        }
        for (of, effect) in &sheet.effects {
            let those = match of.strip_prefix('#') {
                Some(id) => ids.get(id),
                None => self.names.get(of),
            };
            for &at in those.into_iter().flatten() {
                own[at] = own[at].with(*effect);
            }
        }
        for (at, class) in &self.classes {
            if let Some(effect) = sheet.effects.get(&format!(".{class}")) {
                own[*at] = own[*at].with(*effect);
            }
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
        let drawn: Vec<(u64, f64)> = (own.iter())
            .map(|effect| sheet.variables.drawn(effect.shadows))
            .collect();
        let mut around: Vec<Around> = (own.iter().zip(&drawn))
            .map(|(effect, (filters, _))| Around {
                filters: *filters,
                scale: effect.scale,
            })
            .collect();
        for reference in references.iter().filter(|r| r.times == Times::Filter) {
            around[reference.at].filters += reference.count;
        }
        let has_filter: Vec<bool> = around.iter().map(|own| own.filters > 0).collect();
        // Those that are open, with their ends, and how many of them have a filter.
        let mut open: Vec<(usize, Around, usize)> = Vec::new();
        for at in 0..around.len() {
            while open.last().is_some_and(|(end, ..)| *end <= at) {
                open.pop();
            }
            let (_, outer, count) = open.last().copied().unwrap_or((0, Around::NOTHING, 0));
            around[at] = outer.with(around[at]);
            let count = count + usize::from(has_filter[at]);
            if count > MOST_NESTED {
                return None;
            }
            open.push((ends[at], around[at], count));
        }
        let mut picture = Picture {
            ends,
            targets,
            references,
            points: self.points,
            uses: self.uses,
            pictures,
            work,
            shadows,
            around,
        };
        if has_filter.contains(&true) {
            picture.look_around(&has_filter)?;
        }
        // (Of the picture as a whole, and so not of each reference in it.)
        for around in &mut picture.around {
            around.scale *= self.scale;
        }
        // (The sums begin with nothing before the first element.)
        let mut sum = 0u64;
        for (at, (filters, blur)) in drawn.into_iter().enumerate() {
            if filters > 0 {
                let Around {
                    filters: all,
                    scale,
                } = picture.around[at];
                let by = larger(blur, scale);
                // (Those in one style are inside each other, too.)
                let others = filters * (all - filters) + filters * (filters - 1) / 2;
                let time = alone(by) * filters as f64 + inside_another(by) * others as f64;
                sum = sum.saturating_add(work_of(time));
            }
            picture.pictures[at + 1] = picture.pictures[at + 1].saturating_add(sum);
        }
        Some(picture)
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
        self.has_dashes |= css.to_ascii_lowercase().contains("dasharray");
        // The blocks that are open, each with its selector and what its declarations name.
        let mut open: Vec<Block> = Vec::new();
        let mut from = 0;
        for (at, mark) in css.match_indices(['{', '}', ';']) {
            // (Other blanks than those of ASCII are a part of a name.)
            let text = css[from..at].trim_ascii();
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
        let effect = self.variables.look(text)?;
        let found = declared(text)?;
        match block {
            Some(block) => {
                block.found.extend(found);
                block.effect = block.effect.with(effect);
            }
            None => {
                self.others.extend(found.into_iter().map(|(id, _)| id));
                self.others_effect = self.others_effect.or(effect);
            }
        }
        Some(())
    }

    fn rule(&mut self, block: Block, is_alone: bool) {
        let Block {
            selector,
            found,
            effect,
        } = block;
        if effect.is_any() {
            match ends_of(selector) {
                Some(ends) => {
                    for end in ends {
                        let known = self.effects.entry(end).or_default();
                        *known = known.or(effect);
                    }
                }
                None => self.others_effect = self.others_effect.or(effect),
            }
        }
        if found.is_empty() {
            return;
        }
        let class_of = |part: &str| {
            let class = part.trim_ascii().strip_prefix('.')?;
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

/// For each part of a `selector` one of the names its elements have: `.class`, `#id` or that of the
/// element, by the last of its steps (`#a .b > rect.c`). `None` when one of them is for whatever, or is
/// no selector (`@media`, and the steps of `@keyframes`).
fn ends_of(selector: &str) -> Option<HashSet<String>> {
    if selector.contains('@') {
        return None;
    }
    let mut ends = HashSet::new();
    let mut end = String::new();
    // The brackets that are open: what is in them only leaves elements out.
    let mut open = 0usize;
    for c in selector.chars().chain([',']) {
        match c {
            '(' | '[' => open += 1,
            ')' | ']' => open = open.checked_sub(1)?,
            _ if open > 0 => {}
            ',' => {
                let end = std::mem::take(&mut end);
                let end = end.trim_end_matches(' ');
                // (Every character that is not ASCII may be in one, and no other blank parts two.)
                let is_in_name =
                    |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_') || !c.is_ascii();
                let from = usize::from(end.starts_with(['.', '#']));
                let rest = end[from..].trim_start_matches(is_in_name);
                let name = &end[..end.len() - rest.len()];
                // (`*`, `:hover`, `svg|rect`, `&`, `50%`.)
                let is_step = matches!(name, "from" | "to") || rest.starts_with('%');
                if name.len() == from || is_step || rest.contains(['|', '&', '*']) {
                    return None;
                }
                ends.insert(match from {
                    0 => name.to_ascii_lowercase(),
                    _ => name.to_owned(),
                });
            }
            '>' | '+' | '~' => end.clear(),
            _ if c.is_ascii_whitespace() => {
                if !end.is_empty() && !end.ends_with(' ') {
                    end.push(' ');
                }
            }
            _ => {
                if end.ends_with(' ') {
                    end.clear();
                }
                end.push(c);
            }
        }
    }
    (open == 0).then_some(ends)
}

/// A block of a style sheet that is open: what its declarations name, and do.
#[derive(Default)]
struct Block<'a> {
    selector: &'a str,
    found: Vec<Named>,
    effect: Effect,
}

/// The parts of a `<filter>`: each is made anew for every other one that takes it in.
#[derive(Default)]
struct Filter {
    /// What the results come to, by their names.
    results: HashMap<String, u64>,
    last: u64,
    /// Of the `<feMerge>` that is open, whose parts come after it: its own name.
    merge: Option<String>,
    /// The most that one of its parts comes to, and the widest blur.
    most: u64,
    blur: f64,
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

    /// What it is for each shape, when all its parts are little work, inside `others` and drawn so much
    /// larger.
    fn price(&self, others: u64, scale: f64) -> u64 {
        let by = larger(self.blur, scale);
        let wider = (alone(by) / alone(BLURRED)).max(1.0);
        let own = SHADOWED.max(self.most * 10) as f64 * wider;
        let blurs = (self.most as f64 / BLUR as f64).max(1.0);
        work_of(inside_another(by) * blurs * others as f64).saturating_add(own as u64)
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
            "fegaussianblur" => {
                let sizes = of("stdDeviation").unwrap_or_default();
                let sizes = sizes.split(|c: char| c == ',' || c.is_ascii_whitespace());
                for size in sizes.filter(|size| !size.is_empty()) {
                    let by = size.parse::<f64>().map_or(f64::INFINITY, f64::abs);
                    self.blur = self.blur.max(by);
                }
                true
            }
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

    const SHADOW: &str = "drop-shadow(1px 1px 9px red)";

    fn rects(of: &str, count: usize) -> String {
        format!("<rect {of}/>").repeat(count)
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
                "<g style=\"transform:matrix(50,0,0,50,0,0)\">{}</g>",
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
            "<feGaussianBlur stdDeviation=\"2\t400\"/>",
            "<feGaussianBlur stdDeviation=\"4e2\"/>",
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
        let shadow = SHADOW;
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
            assert!(is_shown(&format!("{before}{}", rects(&of, 800))), "{of}");
            assert!(!is_shown(&format!("{before}{}", rects(&of, 1000))), "{of}");
            let one = format!("<rect {of}/>");
            let uses = nested(3, |to| format!("<use href=\"#a{to}\"/>"));
            let repeated = uses.replace("<path d=\"M0 0h1\"/>", &one);
            assert!(!is_shown(&format!("{before}{repeated}")), "{of}");
        }
        // By the name of its element: the last step says whom a rule is for.
        for selector in [
            "rect",
            "#b .c rect:not(.d, g)",
            "g>RECT",
            ".x, b rect[x='a b']",
            "*",
            "#b :hover",
            "@keyframes k{0%, 50%",
            "@keyframes k{to",
            ".x{@media all",
            "@media all{rect",
            ".x{.d",
            "#r",
            "g.c",
        ] {
            let of = |count: usize| {
                let rects = rects("id=\"r\" class=\"c d\"", count).replace("rect", "g");
                let rects = if selector == "g.c" {
                    rects
                } else {
                    rects.replace("<g", "<rect")
                };
                let rule = format!("<style>{selector}{{filter:{shadow}}}</style>");
                is_shown(&format!("{rule}{rects}"))
            };
            // (One for whatever elements is for the picture as well, and each is inside that.)
            let is_known = ends_of(selector.rsplit('{').next().unwrap_or_default()).is_some();
            assert!(of(if is_known { 500 } else { 200 }), "{selector}");
            assert!(!of(1000), "{selector}");
        }
        // Any character that is not ASCII is one of a name.
        for class in [
            "a😀",
            "a\u{301}",
            "é—a",
            "x\u{a0}path",
            "x\u{2003}path",
            "a\u{2003}",
            "Żółw",
        ] {
            let rule = format!("<style>.{class}{{filter:{shadow}}}</style>");
            let of = |count: usize| rects(&format!("class=\"{class}\""), count);
            assert!(is_shown(&format!("{rule}{}", of(800))), "{class}");
            assert!(!is_shown(&format!("{rule}{}", of(1000))), "{class}");
        }
        let of_others = format!("<style>#b path, .c, rect i{{filter:{shadow}}}</style>");
        assert!(is_shown(&format!(
            "{of_others}{}",
            rects("class=\"d\"", 1000)
        )));
    }

    #[test]
    fn how_far_a_shadow_goes_is_in_its_price() {
        let shadow = SHADOW;
        // An outline, and a glow.
        assert!(is_shown(&rects(
            &format!("style=\"filter:{}\"", shadow.repeat(4)),
            10
        )));
        // Those whose size cannot be told.
        for wide in ["calc(9px)", "var(--w)", "calc(1px*(2))", "9%", "9vw", "1ex"] {
            for of in [
                format!("filter=\"blur({wide})\""),
                format!("style=\"filter:drop-shadow(1px 1px {wide} red)\""),
                format!("style=\"--v:drop-shadow({wide} 0 0 #123);filter:var(--v)\""),
            ] {
                assert!(!is_shown(&rects(&of, 1)), "{of}");
            }
        }
        // Wide ones: four of 200 px stop a browser.
        for wide in [
            "200px", "2e2px", "200", "150pt", "12.5pc", "2.1in", "5.3cm", "53mm", "212q", "12.5em",
            "12.5REM", "-200px", "+200px",
        ] {
            for four in [
                format!("drop-shadow(1px 1px {wide} red)").repeat(4),
                format!("drop-shadow(#f00+1px+1px {wide})").repeat(4),
                format!("drop-shadow(rgb(0 0 0){wide} 0)").repeat(4),
            ] {
                assert!(
                    !is_shown(&rects(&format!("filter=\"{four}\""), 1)),
                    "{four}"
                );
                assert!(is_shown(&rects(
                    &format!("filter=\"{}\"", &four[..four.len() / 4]),
                    1
                )));
            }
        }
        // By the letters: those of the picture, as large as any of them.
        let letters = |size: &str| format!("<g {size}/>{}", rects("filter=\"blur(1em)\"", 200));
        assert!(is_shown(&letters("font-size=\"20px\"")));
        assert!(is_shown(&letters(
            "style=\"font:bold 12px/1.5 'Żółw 9000px',serif\""
        )));
        for size in [
            "font-size=\"900\"",
            "font-size=\"9em\"",
            "font-size=\"larger\"",
            "font-size=\"calc(9px*9)\"",
            "style=\"font:12px/9em serif\"",
        ] {
            assert!(!is_shown(&letters(size)), "{size}");
        }
        for near in [
            "20px",
            "0",
            "-4.5px 2px",
            "1px 1px 9px rgb(200 200 200/.5)",
            "0 0 color-mix(in srgb,red 90%,blue)",
            // As Tailwind writes them, and others by hand.
            "0 1px 2px var(--c)",
            "0 1px 2px var(--c,rgb(0 0 0/.15))",
            "0 25px 25px rgb(0 0 0/.15)",
            "0 0 30px gold",
            ".2rem .2em 1em #000",
        ] {
            let of = format!("filter=\"drop-shadow({near})\"");
            assert!(is_shown(&rects(&of, 60)), "{of}");
        }
        assert!(is_shown(&rects("filter=\"blur(40px)\"", 60)));
    }

    #[test]
    fn a_shadow_that_is_enlarged_goes_as_much_further() {
        let shadow = SHADOW;
        // Scaled, also when the size cannot be read.
        let shapes = rects(&format!("filter=\"{shadow}\""), 100);
        for size in ["0 0 16\n12", "0 0 16 12", "0 0 1e2 x", "0 0"] {
            let small = format!("<svg viewBox=\"{size}\">");
            assert!(!is_shown(&format!("{small}{shapes}</svg>")), "{size}");
        }
        assert!(is_shown(&format!(
            "<svg viewBox=\"0 0 900 900\">{shapes}</svg>"
        )));
        // (The picture as a whole.)
        for (size, shown) in [
            ("viewBox=\"0 0 404 92\"", true),
            ("viewBox=\"0 0 16 12\"", false),
            ("width=\"16\" height=\"12px\"", false),
            ("viewBox=\"0 0 404 9\"", true),
            ("viewBox=\"0 0 404 9\" preserveAspectRatio=\"none\"", false),
        ] {
            let svg = format!("<svg {size}>{shapes}</svg>");
            assert_eq!(is_drawn_in_time(&url(&svg)), shown, "{size}");
        }
        for around in [
            "<pattern patternTransform=\"scale(50)\">",
            "<pattern patternContentUnits=\"objectBoundingBox\">",
            "<marker viewBox=\"0 0 1 1\" markerWidth=\"50\" markerHeight=\"50\">",
            "<marker viewBox=\"0 0 1 1\"><path stroke-width=\"50\"/>",
            "<symbol viewBox=\"0 0 9 9\">",
            "<g transform=\"rotate(9) scale(-50, 1)\">",
            "<g transform=\"matrix(0 50 1 0 300 200)\">",
            "<g transform=\"skewX(89)\">",
            "<g style=\"zoom:50\">",
            "<g style=\"scale:5000%\">",
            "<g style=\"transform:perspective(9px)\">",
            "<g><animateTransform type=\"scale\" values=\"1;50\"/>",
            "<style>g{scale:50}</style><g>",
            "<style>*{scale:9}</style><g>",
            // (What would make it smaller may not be for it.)
            "<style>#x g{scale:.001}</style><g transform=\"scale(50)\">",
            "<g transform=\"scale(.001)\" style=\"transform:scale(50)\">",
            "<svg style=\"width:800px\" width=\"9\" height=\"9\" viewBox=\"0 0 9 9\">",
            "<svg viewBox=\"0 0 inf inf\">",
            "<svg viewBox=\"0 0 900 900\" width=\"12500%\" height=\"16700%\">",
            "<svg viewBox=\"0 0 900 900\" width=\"9999em\" height=\"9999em\">",
        ] {
            let name = around.rsplit('<').find_map(|tag| {
                let name = tag.split([' ', '>']).next()?;
                (!["path", "animateTransform"].contains(&name)).then_some(name)
            });
            let body = format!("{around}{shapes}</{}>", name.unwrap_or_default());
            assert!(!is_shown(&body), "{around}");
        }
        // Shown as large as the element says that names it.
        let symbol = |size: &str| {
            let symbol = format!("<symbol id=\"s\" viewBox=\"0 0 900 900\">{shapes}</symbol>");
            is_shown(&format!("{symbol}<use href=\"#s\" {size}/>"))
        };
        let inner = |size: &str| {
            let picture = url(&format!("<svg viewBox=\"0 0 900 900\">{shapes}</svg>"));
            is_shown(&format!("<image href=\"{picture}\" {size}/>"))
        };
        for shown in [&symbol as &dyn Fn(&str) -> bool, &inner] {
            for size in ["", "width=\"900\"", "width=\"100%\" height=\"auto\""] {
                assert!(shown(size), "{size}");
            }
            for size in ["width=\"99999\"", "height=\"9900%\"", "height=\"99em\""] {
                assert!(!shown(size), "{size}");
            }
        }
        // (Also where another place that shows it makes it smaller.)
        let twice = format!(
            "<g transform=\"scale(50)\"><g id=\"a\">{shapes}</g></g>\
             <svg viewBox=\"0 0 99999 99999\"><use href=\"#a\"/></svg>"
        );
        assert!(!is_shown(&twice));
        for still in [
            "<g transform=\"scale(1) scale(.5,-1)\">",
            "<g transform=\"matrix(1 0 0 1 300 200)\">",
            "<g transform=\"matrix(-.6-.8.8-.6-9 0)scale(1-1)\">",
            "<style>.color-scale{--my-scale:9;filter:grayscale(90)}</style><g>",
            "<style>b:hover{scale:1.05}</style><path viewBox=\"0 0 15 15\"/><g>",
        ] {
            assert!(is_shown(&format!("{still}{shapes}</g>")), "{still}");
        }
    }

    #[test]
    fn filters_inside_each_other_are_much_more_work() {
        let shadow = SHADOW;
        // Each in the one before.
        let inside =
            |count: usize| format!("<g filter=\"{shadow}\">").repeat(count) + &"</g>".repeat(count);
        assert!(is_shown(&inside(7).repeat(5)));
        assert!(!is_shown(&inside(13)));
        // A few bytes each: a browser takes more than nine seconds for the least of them.
        let nested_in = |deep: usize, shadows: usize, times: usize| {
            let shadow = "drop-shadow(1px 1px 20px red)".repeat(shadows);
            let open = format!("<g style=\"filter:{shadow}\">").repeat(deep);
            format!("{open}<rect/>{}", "</g>".repeat(deep)).repeat(times)
        };
        for bomb in [
            nested_in(12, 4, 2),
            nested_in(12, 4, 1),
            nested_in(12, 2, 1),
            nested_in(4, 4, 6),
            format!("<g transform=\"scale(20)\">{}</g>", nested_in(6, 4, 1)),
        ] {
            assert!(!is_shown(&bomb), "{}", &bomb[..60]);
        }
        assert!(is_shown(&nested_in(4, 1, 4)));
        assert!(is_shown(&nested_in(1, 4, 9)));
        // The same by references, each to the one before.
        let chain = |deep: usize| {
            let level = |to: usize| {
                format!(
                    "<g id=\"a{to}\" filter=\"{shadow}\"><use href=\"#a{}\"/></g>",
                    to + 1
                )
            };
            let all: String = (0..deep).map(level).collect();
            format!("<defs>{all}<g id=\"a{deep}\"><rect/></g></defs>")
        };
        assert!(is_shown(&chain(4)));
        assert!(!is_shown(&chain(30)));
        // (A picture that is shown larger is so once, and not with each reference.)
        let of_size = |size: usize| {
            let chain = chain(4).replace("9px", "1px");
            is_drawn_in_time(&url(&format!(
                "<svg viewBox=\"0 0 {size} {size}\">{chain}</svg>"
            )))
        };
        assert!(is_shown(&chain(4)) && of_size(60) && !of_size(2));
        let zoomed = chain(4).replace("<g id", "<g transform=\"scale(4)\" id");
        assert!(!is_shown(&zoomed));
        // And of filters that are elements.
        let part = "<filter id=\"f\"><feGaussianBlur stdDeviation=\"9\"/></filter>";
        let of = |deep: usize| {
            let open = "<g filter=\"url(#f)\">".repeat(deep);
            format!("{part}{}", (open + &"</g>".repeat(deep)).repeat(60 / deep))
        };
        assert!(is_shown(&of(1)));
        assert!(!is_shown(&of(12)));
        let part = "<filter id=\"f\"><feMorphology radius=\"9\"/></filter>";
        let inside = |deep: usize| {
            let open = "<g filter=\"url(#f)\">".repeat(deep);
            format!("{part}{}", (open + &"</g>".repeat(deep)).repeat(48 / deep))
        };
        assert!(is_shown(&inside(1)));
        assert!(!is_shown(&inside(12)));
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
        // (A name may end in a blank that is none for CSS.)
        for end in ["", ", .none"] {
            let rule = |to| format!(".c{to}\u{2003}{end}{{mask:url(#a{to})}}");
            let bomb = by_class(6, &rule).replace("\"/>", "\u{2003}\"/>");
            assert!(!is_shown(&bomb), "{}", rule(6));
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

    /// Each element has the attributes that a `<!ATTLIST>` gives to those of its name.
    #[test]
    fn attributes_that_each_element_is_given_are_not_read_without_end() {
        let given = |declared: usize, value: &str, elements: usize| {
            let lists: String = (0..declared)
                .map(|i| format!("<!ATTLIST g a{i} CDATA \"{value}\">"))
                .collect();
            let groups = "<g/>".repeat(elements);
            is_drawn_in_time(&url(&format!(
                "<!DOCTYPE svg [{lists}]><svg>{groups}</svg>"
            )))
        };
        assert!(given(3, "żółw", 9_000));
        let began = std::time::Instant::now();
        assert!(!given(9_000, "x", 9_000));
        assert!(!given(1, &"x".repeat(200_000), 9_000));
        assert!(began.elapsed().as_secs() < 5, "{:?}", began.elapsed());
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

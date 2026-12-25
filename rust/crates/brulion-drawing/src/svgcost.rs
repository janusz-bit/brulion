//! How much work an SVG picture is to draw. A few lines of nested `<use>` are millions of shapes: a
//! browser that shows such a picture stands still, and so does the window it is in.

use std::collections::HashMap;

use brulion_qxml::{Reader, TokenType};

/// What the references of a picture may add to the elements it has.
const MOST_REPEATED: u64 = 100_000;
/// The longest way from reference to reference.
const DEEPEST: usize = 32;
/// Steps of the count itself.
const MOST_STEPS: u64 = 2_000_000;

const SVG_URL: &str = "data:image/svg+xml;base64,";

/// Whether the picture `url` (a data URL as [`crate::svgwrite::safe_image_data_url`] lets through)
/// is drawn in time: any but an SVG, and an SVG that does not repeat its own parts without measure.
pub fn is_drawn_in_time(url: &str) -> bool {
    let Some(data) = url.strip_prefix(SVG_URL) else {
        return true;
    };
    repeats_little(&crate::base64::decode_lenient(data.as_bytes()))
}

struct Reference {
    /// The element it is in, in the order of the document.
    at: usize,
    id: Vec<u16>,
    /// How often the target is drawn: a marker stands at each point of a path.
    times: u64,
}

struct Picture {
    /// For each element the one after its last descendant.
    ends: Vec<usize>,
    ids: HashMap<Vec<u16>, usize>,
    /// Ordered by `at`.
    references: Vec<Reference>,
}

fn repeats_little(svg: &[u8]) -> bool {
    let Some(picture) = read(svg) else {
        return false;
    };
    let mut count = Count {
        picture: &picture,
        known: HashMap::new(),
        steps: 0,
    };
    let all = picture.ends.len();
    count
        .added(0, all, 0)
        .is_some_and(|added| added <= MOST_REPEATED)
}

struct Count<'a> {
    picture: &'a Picture,
    /// What an element and all it leads to come to, by its place.
    known: HashMap<usize, u64>,
    steps: u64,
}

impl Count<'_> {
    /// What the references in the elements `from..to` add; `None` when it is more than is counted.
    fn added(&mut self, from: usize, to: usize, depth: usize) -> Option<u64> {
        if depth > DEEPEST {
            return None;
        }
        let references = &self.picture.references;
        let first = references.partition_point(|r| r.at < from);
        let mut sum = 0u64;
        for reference in references[first..].iter().take_while(|r| r.at < to) {
            self.steps += 1;
            if self.steps > MOST_STEPS {
                return None;
            }
            let Some(&target) = self.picture.ids.get(&reference.id) else {
                continue;
            };
            let cost = match self.known.get(&target) {
                Some(&cost) => cost,
                None => {
                    let end = self.picture.ends[target];
                    // (A circle never ends, and is too deep.)
                    let cost = (end - target) as u64 + self.added(target, end, depth + 1)?;
                    self.known.insert(target, cost);
                    cost
                }
            };
            sum = sum.saturating_add(cost.saturating_mul(reference.times));
            if sum > MOST_REPEATED {
                return None;
            }
        }
        Some(sum)
    }
}

/// `None` for what is no well-formed XML, and for a picture with another SVG in it, which would have
/// to be counted as well.
fn read(svg: &[u8]) -> Option<Picture> {
    let mut xml = Reader::from_bytes(svg);
    xml.set_namespace_processing(false);
    let mut picture = Picture {
        ends: Vec::new(),
        ids: HashMap::new(),
        references: Vec::new(),
    };
    let mut open: Vec<usize> = Vec::new();
    while !xml.at_end() {
        match xml.read_next() {
            TokenType::StartElement => {
                let at = picture.ends.len();
                picture.ends.push(at + 1);
                open.push(at);
                let attributes = xml.attributes();
                let named = |name: &str| attributes.iter().find(|a| is(&a.qualified_name, name));
                let points = ["d", "points"]
                    .iter()
                    .filter_map(|name| named(name))
                    .map(|a| a.value.len() as u64)
                    .sum::<u64>();
                for a in attributes {
                    if is(&a.qualified_name, "id") || is(&a.qualified_name, "xml:id") {
                        picture.ids.entry(a.value.clone()).or_insert(at);
                    }
                    let is_link =
                        is(&a.qualified_name, "href") || is(&a.qualified_name, "xlink:href");
                    let value = String::from_utf16_lossy(&a.value);
                    let value = value.trim();
                    if is_link
                        && value
                            .get(..14)
                            .is_some_and(|v| v.eq_ignore_ascii_case("data:image/svg"))
                    {
                        return None;
                    }
                    let link = value.strip_prefix('#').filter(|_| is_link);
                    let marks = value.contains("marker") || {
                        let name = String::from_utf16_lossy(&a.qualified_name);
                        name.starts_with("marker")
                    };
                    let times = if marks { points.max(1) } else { 1 };
                    for id in link.into_iter().chain(urls(value)) {
                        picture.references.push(Reference {
                            at,
                            id: id.encode_utf16().collect(),
                            times: if link.is_some() { 1 } else { times },
                        });
                    }
                }
            }
            TokenType::EndElement => {
                if let Some(at) = open.pop() {
                    picture.ends[at] = picture.ends.len();
                }
            }
            // (Of a style sheet: whom its rules are for is not looked at.)
            TokenType::Characters => {
                let text = String::from_utf16_lossy(xml.text());
                if let Some(&at) = open.last() {
                    for id in urls(&text) {
                        picture.references.push(Reference {
                            at,
                            id: id.encode_utf16().collect(),
                            times: 1,
                        });
                    }
                }
            }
            _ => {}
        }
    }
    (!xml.has_error()).then_some(picture)
}

fn is(name: &[u16], ascii: &str) -> bool {
    name.iter().copied().eq(ascii.encode_utf16())
}

/// The ids in each `url(#…)` of `text`.
fn urls(text: &str) -> impl Iterator<Item = &str> {
    text.split("url(").skip(1).filter_map(|rest| {
        let inside = &rest[..rest.find(')')?];
        inside
            .trim()
            .trim_matches(['"', '\''])
            .trim()
            .strip_prefix('#')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_shown(body: &str) -> bool {
        let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\">{body}</svg>");
        is_drawn_in_time(&format!(
            "{SVG_URL}{}",
            crate::base64::encode(svg.as_bytes())
        ))
    }

    /// `levels` groups, each of ten references to the one before.
    fn nested(levels: usize, reference: impl Fn(usize) -> String) -> String {
        let mut svg = String::from("<defs><g id=\"ż0\"><path d=\"M0 0h1\"/></g>");
        for level in 1..=levels {
            svg += &format!("<g id=\"ż{level}\">{}</g>", reference(level - 1).repeat(10));
        }
        svg + "</defs>" + &reference(levels)
    }

    #[test]
    fn a_few_lines_that_are_millions_of_shapes_are_not_shown() {
        let ways: [fn(usize) -> String; 5] = [
            |to| format!("<use href=\"#ż{to}\"/>"),
            |to| format!("<use xlink:href=\" #ż{to} \"/>"),
            |to| format!("<rect fill=\"url(#ż{to})\"/>"),
            |to| format!("<rect style=\"mask : url( '#ż{to}' )\"/>"),
            |to| format!("<g clip-path=\"url(&quot;#ż{to}&quot;)\"><b/></g>"),
        ];
        for way in ways {
            assert!(!is_shown(&nested(6, way)), "{}", way(6));
            assert!(is_shown(&nested(3, way)), "{}", way(3));
        }
        // A marker stands at each point of a line.
        let line = |points: usize| {
            format!(
                "<marker id=\"m\">{}</marker><path marker-mid=\"url(#m)\" d=\"M0 0{}\"/>",
                "<b/>".repeat(100),
                "h1".repeat(points)
            )
        };
        assert!(is_shown(&line(50)));
        assert!(!is_shown(&line(5000)));
    }

    #[test]
    fn a_picture_that_refers_to_itself_or_holds_another_one_is_not_shown() {
        assert!(!is_shown("<g id=\"a\"><use href=\"#a\"/></g>"));
        assert!(!is_shown(
            "<g id=\"a\"><use href=\"#b\"/></g><g id=\"b\"><use href=\"#a\"/></g>"
        ));
        assert!(!is_shown(
            "<image href=\"DATA:image/svg+xml;base64,PHN2Zy8+\"/>"
        ));
        // What is no picture at all.
        assert!(!is_shown("<g>"));
        assert!(!is_drawn_in_time("data:image/svg+xml;base64,==="));
    }

    #[test]
    fn a_picture_is_shown_as_large_as_it_is() {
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
    }

    /// The count is no work without end itself.
    #[test]
    fn many_references_inside_one_another_are_counted_in_time() {
        let groups = 20_000;
        let mut svg: String = (0..groups).map(|i| format!("<g id=\"g{i}\">")).collect();
        svg += &"</g>".repeat(groups);
        svg += &(0..groups)
            .map(|i| format!("<use href=\"#g{i}\"/>"))
            .collect::<String>();
        let began = std::time::Instant::now();
        assert!(!is_shown(&svg));
        assert!(began.elapsed().as_secs() < 20);
    }
}

//! Property tests of the page properties' edits through the controller: random edits (set, add,
//! remove, rename, the type menu, tags and aliases, note options, icon and cover) with Polish and
//! emoji keys and values, on pages with YAML frontmatter, Logseq `key::` lines or none, keep the
//! page's other bytes untouched (the blocks after the properties), give the text the pure
//! `brulion-markdown` edit gives, and undo returns the exact bytes step by step.

mod common;

use brulion_app_editor::controller::properties::PropertyEditResult;
use brulion_markdown::{BlockDocument, BlockKind, PropertySource, PropertyType, Value};
use common::PageFixture as Fixture;
use proptest::prelude::*;

const KEYS: &[&str] = &[
    "status",
    "Status",
    "źródło",
    "Stan projektu",
    "ocena⭐",
    "🔥",
    "tags",
    "aliases",
    "termin",
    "icon",
    "banner",
    "lang",
    "numery-linii",
    "brulion",
    "a",
    EXISTING,
    EXISTING,
    EXISTING,
];

/// A key the page has (resolved when the op runs: [`resolve`]).
const EXISTING: &str = "<existing>";

const VALUES: &[&str] = &[
    "w toku",
    "Zażółć gęślą jaźń",
    "🦕 dinozaur",
    "👩‍👩‍👧",
    "2026-10-28",
    "12,5",
    "true",
    "nie",
    "[[Ogród]]",
    "#remont",
    "a, b",
    "ŁÓDŹ: ąę",
    "",
];

const TYPES: &[&str] = &[
    "text", "number", "checkbox", "date", "datetime", "list", "tags", "aliases", "x",
];

type S = &'static str;

#[derive(Debug, Clone)]
enum Op {
    Set(S, String, S, S),
    Add(S, String, S, S),
    Remove(S, String),
    Rename(S, String, String),
    Type(S, String, S),
    AddItem(bool, &'static str),
    RemoveItem(bool, &'static str),
    Option(&'static str, &'static str),
    Icon(&'static str, &'static str),
    Cover(&'static str),
}

fn pick(items: &'static [&'static str]) -> impl Strategy<Value = &'static str> + Clone {
    prop::sample::select(items)
}

fn op() -> impl Strategy<Value = Op> {
    let source = pick(&["", "yaml", "logseq"]);
    prop_oneof![
        (source.clone(), pick(KEYS), pick(VALUES), pick(TYPES)).prop_map(|(s, k, v, t)| Op::Set(
            s,
            k.into(),
            v,
            t
        )),
        (source.clone(), pick(KEYS), pick(VALUES), pick(TYPES)).prop_map(|(s, k, v, t)| Op::Add(
            s,
            k.into(),
            v,
            t
        )),
        (source.clone(), pick(KEYS)).prop_map(|(s, k)| Op::Remove(s, k.into())),
        (source.clone(), pick(KEYS), pick(KEYS)).prop_map(|(s, a, b)| Op::Rename(
            s,
            a.into(),
            b.into()
        )),
        (source, pick(KEYS), pick(TYPES)).prop_map(|(s, k, t)| Op::Type(s, k.into(), t)),
        (any::<bool>(), pick(VALUES)).prop_map(|(t, v)| Op::AddItem(t, v)),
        (any::<bool>(), pick(VALUES)).prop_map(|(t, v)| Op::RemoveItem(t, v)),
        (
            pick(&[
                "lineNumbers",
                "pictureFrames",
                "pictureBacking",
                "textWidth",
                "tasks"
            ]),
            pick(&["on", "off", "", "wide", "narrow", "ignore"])
        )
            .prop_map(|(n, v)| Op::Option(n, v)),
        (
            pick(&["", "emoji", "app"]),
            pick(&["🦕", "📚", "book-open", "x"])
        )
            .prop_map(|(k, n)| Op::Icon(k, n)),
        pick(&[
            "",
            "assets/okładka.jpg",
            "https://example.com/a.png",
            "Zdjęcia/góry 🏔.png"
        ])
        .prop_map(Op::Cover),
    ]
}

/// A page: properties (none, YAML, Logseq lines, or both) then Polish / emoji blocks.
fn page() -> impl Strategy<Value = String> {
    let yaml_entry = (pick(KEYS), pick(VALUES)).prop_map(|(k, v)| format!("{k}: {v}"));
    let logseq_entry = (
        pick(&["status", "tags", "alias", "typ", "lang"]),
        pick(VALUES),
    )
        .prop_map(|(k, v)| format!("{k}:: {v}"));
    let block = pick(&[
        "- Zażółć gęślą jaźń",
        "- [ ] zadanie 🦕",
        "\t- dziecko żółte",
        "# Nagłówek ąę",
        "Akapit 👩‍👩‍👧 tekst.",
        "1. pierwszy",
        "```\nkod: 1\n```",
        "> cytat ŁÓDŹ",
    ]);
    (
        0u8..4,
        prop::collection::vec(yaml_entry, 0..4),
        prop::collection::vec(logseq_entry, 1..3),
        prop::collection::vec(block, 1..5),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(shape, yaml, logseq, blocks, crlf, final_newline)| {
            let eol = if crlf { "\r\n" } else { "\n" };
            let mut out = String::new();
            if shape & 1 != 0 {
                out += &format!("---{eol}");
                for e in &yaml {
                    out += &format!("{e}{eol}");
                }
                out += &format!("---{eol}");
            }
            if shape & 2 != 0 {
                for e in &logseq {
                    out += &format!("{e}{eol}");
                }
                out += eol;
            }
            out += &blocks.join("\n").replace('\n', eol);
            if final_newline {
                out += eol;
            }
            out
        })
}

/// The page's text from its first block that is no frontmatter: what a property edit never
/// touches. "" when every block is frontmatter.
fn body(text: &str) -> String {
    let doc = BlockDocument::new(text);
    let Some(first) = (0..doc.count()).find(|&i| doc.at(i).kind != BlockKind::Frontmatter) else {
        return String::new();
    };
    let line = doc.at(first).line;
    text.split_inclusive('\n').skip(line).collect()
}

/// `op` with [`EXISTING`] keys replaced by keys of the page's properties in `text` (the n-th
/// existing key for the n-th placeholder; "brak" when the page has none).
fn resolve(op: &Op, text: &str, seed: usize) -> Op {
    let props = brulion_markdown::read_page_properties(text);
    let key = |k: &str, n: usize| {
        if k != EXISTING {
            return k.to_owned();
        }
        if props.items.is_empty() {
            return "brak".into();
        }
        props.items[(seed + n) % props.items.len()].key.clone()
    };
    match op {
        Op::Set(s, k, v, t) => Op::Set(s, key(k, 0), v, t),
        Op::Add(s, k, v, t) => Op::Add(s, key(k, 0), v, t),
        Op::Remove(s, k) => Op::Remove(s, key(k, 0)),
        Op::Rename(s, a, b) => Op::Rename(s, key(a, 0), key(b, 1)),
        Op::Type(s, k, t) => Op::Type(s, key(k, 0), t),
        other => other.clone(),
    }
}

fn value(v: &str, kind: &str) -> Value {
    if matches!(kind, "list" | "tags" | "aliases") && v.contains(',') {
        return Value::List(
            v.split(',')
                .map(|s| Value::String(s.trim().into()))
                .collect(),
        );
    }
    Value::String(v.into())
}

/// What the pure edit gives for the ops that are one `brulion-markdown` call (`None`: the op
/// goes through more than one).
fn expected(before: &str, op: &Op) -> Option<String> {
    use brulion_markdown as md;
    let props = md::read_page_properties(before);
    let source_for = |source: &str, key: &str| {
        md::parse_property_source(source).unwrap_or_else(|| {
            props
                .items
                .iter()
                .find(|p| {
                    if p.source == PropertySource::Yaml {
                        p.key == key
                    } else {
                        brulion_util::unicode::nfc(&p.key).to_lowercase()
                            == brulion_util::unicode::nfc(key).to_lowercase()
                    }
                })
                .map_or_else(|| props.add_target(), |p| p.source)
        })
    };
    let kind = |t: &str| md::parse_property_type(t).unwrap_or(PropertyType::Text);
    let r = match op {
        Op::Set(s, k, v, t) => {
            md::set_page_property(before, source_for(s, k), k, &value(v, t), kind(t))
        }
        Op::Add(s, k, v, t) => md::add_page_property(
            before,
            md::parse_property_source(s).unwrap_or_else(|| props.add_target()),
            k,
            &value(v, t),
            kind(t),
        ),
        Op::Remove(s, k) => md::remove_page_property(before, source_for(s, k), k),
        Op::Rename(s, a, b) => md::rename_page_property(before, source_for(s, a), a, b),
        &Op::AddItem(tags, v) => md::add_page_list_item(
            before,
            if tags {
                PropertyType::Tags
            } else {
                PropertyType::Aliases
            },
            v,
        ),
        &Op::RemoveItem(tags, v) => md::remove_page_list_item(
            before,
            if tags {
                PropertyType::Tags
            } else {
                PropertyType::Aliases
            },
            v,
        ),
        _ => return None,
    };
    Some(r.content)
}

fn apply(f: &mut Fixture, op: &Op) -> PropertyEditResult {
    match op {
        Op::Set(s, k, v, t) => f.page.set_page_property(s, k, &value(v, t), t),
        Op::Add(s, k, v, t) => f.page.add_page_property(s, k, &value(v, t), t),
        Op::Remove(s, k) => f.page.remove_page_property(s, k),
        Op::Rename(s, a, b) => f.page.rename_page_property(s, a, b),
        Op::Type(s, k, t) => f.page.set_page_property_type(s, k, t),
        &Op::AddItem(tags, v) => f
            .page
            .add_page_list_item(if tags { "tags" } else { "aliases" }, v),
        &Op::RemoveItem(tags, v) => f
            .page
            .remove_page_list_item(if tags { "tags" } else { "aliases" }, v),
        &Op::Option(n, v) => f.page.set_note_option(n, v),
        &Op::Icon(k, n) => f.page.set_page_icon(k, n),
        &Op::Cover(t) => f.page.set_page_cover(t),
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    #[test]
    fn edits_keep_the_other_bytes_and_undo_gives_them_back(
        content in page(),
        ops in prop::collection::vec((op(), 0usize..8), 1..6),
        source_mode in any::<bool>(),
    ) {
        let mut f = Fixture::new("Notatki/Własności 🦕.md", &content, "2026-10-28 10:00");
        prop_assume!(f.text() == content);
        if source_mode {
            f.page.set_source_mode(true);
        }
        let current = |f: &Fixture| if source_mode { f.page.source_text() } else { f.text() };
        let mut texts = vec![current(&f)];
        for (op, seed) in &ops {
            let before = current(&f);
            let op = &resolve(op, &before, *seed);
            let r = apply(&mut f, op);
            let after = current(&f);
            if r.status == "changed" {
                prop_assert!(r.ok);
                prop_assert_ne!(&after, &before, "{:?}", op);
                prop_assert_eq!(body(&after), body(&before), "{:?}: {:?} -> {:?}", op, before, after);
                if let Some(want) = expected(&before, op) {
                    prop_assert_eq!(&after, &want, "{:?}", op);
                }
                texts.push(after);
            } else {
                prop_assert_eq!(&after, &before, "{:?} {:?}", op, r);
                prop_assert_eq!(r.ok, r.status == "unchanged");
            }
        }
        if source_mode {
            // The source text's edits are one step when the source is left.
            f.page.set_source_mode(false);
            prop_assert_eq!(f.text(), texts.last().unwrap().clone());
            if texts.len() > 1 {
                f.page.undo();
            }
            prop_assert_eq!(f.text(), content);
        } else {
            // Undo gives back each text, to the original bytes; redo the edited ones.
            for want in texts.iter().rev().skip(1) {
                f.page.undo();
                prop_assert_eq!(&f.text(), want);
            }
            prop_assert!(!f.page.can_undo());
            for want in texts.iter().skip(1) {
                f.page.redo();
                prop_assert_eq!(&f.text(), want);
            }
        }
        prop_assert!(f.page.save());
        prop_assert_eq!(f.file(), f.text());
    }
}

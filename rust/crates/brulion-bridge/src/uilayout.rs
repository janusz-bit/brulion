//! The interface's layout as text (brulion-uilayout) across the bridge: `uilayout::parse`,
//! `print`, `blockOf` and `shown` in src/core/uilayout/uilayout.cpp are facades over these.
//! Lines are counted in the warnings' text only, so no position crosses (R5).

use brulion_uilayout as uilayout;

#[cxx::bridge(namespace = "brulion::rs::uilayout")]
mod ffi {
    /// One place's items as written (also a vocabulary's entry: the place and the names it may
    /// hold).
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Place {
        name: String,
        items: Vec<String>,
    }

    /// A layout read from text.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Layout {
        places: Vec<Place>,
        warnings: Vec<String>,
    }

    extern "Rust" {
        /// The default vocabulary: every place and the items it may hold.
        fn default_vocabulary() -> Vec<Place>;
        /// `text` read with `vocabulary` (a place once; the first entry of a name counts).
        fn parse(text: &str, vocabulary: Vec<Place>) -> Layout;
        /// The text of `layout`, one call a line.
        fn print(layout: &Layout) -> String;
        /// The text of the first brulion-layout block of a note ("" none).
        fn block_of(note: &str) -> String;
        /// The items of `place` shown (no groups, no hidden ones); `fallback` when not written.
        fn shown(layout: &Layout, place: &str, fallback: Vec<String>) -> Vec<String>;
    }
}

pub use ffi::{Layout, Place};

impl From<uilayout::Place> for Place {
    fn from(place: uilayout::Place) -> Self {
        Place {
            name: place.name,
            items: place.items,
        }
    }
}

impl From<Place> for uilayout::Place {
    fn from(place: Place) -> Self {
        uilayout::Place {
            name: place.name,
            items: place.items,
        }
    }
}

fn default_vocabulary() -> Vec<Place> {
    let mut places: Vec<Place> = uilayout::default_vocabulary()
        .iter()
        .map(|(name, items)| Place {
            name: name.clone(),
            items: items.clone(),
        })
        .collect();
    // (A HashMap's order is arbitrary; the facade's callers get the same one every time.)
    places.sort_by(|a, b| a.name.cmp(&b.name));
    places
}

fn parse(text: &str, vocabulary: Vec<Place>) -> Layout {
    let mut known = uilayout::Vocabulary::new();
    for place in vocabulary {
        known.entry(place.name).or_insert(place.items);
    }
    let layout = uilayout::parse_with(text, &known);
    Layout {
        places: layout.places.into_iter().map(Place::from).collect(),
        warnings: layout.warnings,
    }
}

fn layout_of(layout: &Layout) -> uilayout::Layout {
    uilayout::Layout {
        places: layout.places.iter().cloned().map(Into::into).collect(),
        warnings: layout.warnings.clone(),
    }
}

fn print(layout: &Layout) -> String {
    uilayout::print(&layout_of(layout))
}

fn block_of(note: &str) -> String {
    uilayout::block_of(note)
}

fn shown(layout: &Layout, place: &str, fallback: Vec<String>) -> Vec<String> {
    uilayout::shown(&layout_of(layout), place, &fallback)
}

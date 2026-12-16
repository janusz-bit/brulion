//! The port of `tests/core/diagram/tst_diagram.cpp` and `tst_diagram_layout.cpp` — in the crate,
//! as the C++ tests read the models and the layout directly.

// The tables are tuples of the QtTest `_data()` columns.
#![allow(clippy::type_complexity)]

mod diagram;
mod extended;
mod layout;
mod props;

use crate::flowchart::{Flowchart, parse_flowchart};
use crate::{DiagramResult, approximate_metrics};

pub(super) fn flow(source: &str) -> Flowchart {
    match parse_flowchart(source) {
        Ok(f) => f,
        Err(e) => panic!("parse error {:?} {} {}", e.code, e.line, e.detail),
    }
}

pub(super) fn node_index(f: &Flowchart, id: &str) -> i32 {
    f.nodes
        .iter()
        .position(|n| n.id == id)
        .map_or(-1, |i| i as i32)
}

pub(super) fn render(source: &str) -> DiagramResult {
    crate::render(source, &approximate_metrics(14.0))
}

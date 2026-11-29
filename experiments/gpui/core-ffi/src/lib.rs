//! Brulion's C++ core from Rust (docs/GPUI-EVALUATION.md, path b): `parse_note` is
//! `brulion::markdown::parseNote` (src/core/markdown/parse.h) with its blocks flattened into
//! plain values — UTF-8 in, UTF-8 out, the conversion to and from QString in the shim.

#[cxx::bridge(namespace = "brulion_ffi")]
mod ffi {
    /// One block of a parsed note (Block in src/core/types.h, flattened).
    #[derive(Debug, Clone)]
    struct FfiBlock {
        /// BlockKind: 0 ListItem, 1 Paragraph, 2 Heading, 3 Code, 4 Table, 5 Quote, 6 Callout, 7 Rule…
        kind: u8,
        depth: i32,
        heading_level: i32,
        parent: i32,
        /// -1: no task; else TaskStatus (0 Todo, 1 Doing, 2 Done, 3 Cancelled, 4 Deferred).
        task: i8,
        /// The content without its marker, checkbox or id (Block::text).
        text: String,
        tags: Vec<String>,
    }

    unsafe extern "C++" {
        include!("brulion-core-ffi/src/shim.h");
        fn parse_note(path: &str, content: &str) -> Vec<FfiBlock>;
    }
}

pub use ffi::{FfiBlock, parse_note};

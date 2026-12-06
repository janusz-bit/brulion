//! Search by meaning (`src/core/semantic`, docs/SEMANTIC.md): notes are cut into chunks
//! ([`chunk_note`], [`note_chunks`]), each chunk is turned into a vector by a small multilingual
//! embedding model ([`SemanticRunner`]: the host's plugin, llama.cpp + a GGUF file of
//! multilingual-e5-small — [`semantic_models`]), vectors are kept in [`VectorIndex`] (brute force
//! cosine, a note scores as its best chunk; saved on the device, updated note by note:
//! [`diff_index`]) and a query's hits are fused with the full-text hits ([`hybrid_search`]) —
//! never semantic alone. UI-free, no I/O but [`plugin_file_in`]'s look at a folder, no async
//! runtime, `#![forbid(unsafe_code)]`; texts are UTF-8 (R5).
//!
//! Calibration ([`Calibration`]) is a gradient-free edit of the model's output, measured in the
//! search experiments: subtract the mean query / passage vectors and project out the direction
//! that separates Polish from English notes (estimated on the user's own notes). It costs two
//! vectors and lifted cross-language search from 0.43 to 0.83 MRR for e5-small.
//!
//! | Module | C++ files | Holds |
//! |---|---|---|
//! | [`calibration`] | `calibration.h`, `calibration.cpp` | [`Vector`], [`normalize`], [`dot`], [`Calibration`] (apply, estimate, JSON) |
//! | [`chunker`] | `chunker.h`, `chunker.cpp` | [`Chunk`], [`chunk_note`], [`looks_english`], [`CHUNKER_VERSION`] |
//! | [`vectorindex`] | `vectorindex.h`, `vectorindex.cpp` | [`VectorIndex`] ([`Hit`]): set, remove, search, score, [`VectorIndex::save`] and [`VectorIndex::load`] |
//! | [`fusion`] | `fusion.h`, `fusion.cpp` | [`fuse_convex`], [`fuse_convex_known`], [`hybrid_search`] ([`HybridHit`]) |
//! | [`notes`] | `notes.h`, `notes.cpp` | [`note_chunks`], [`note_key`], [`passage_excerpt`], [`diff_index`] ([`IndexDiff`]) |
//! | [`models`] | `models.h`, `models.cpp` | [`semantic_models`], [`semantic_model`], [`query_mean_of`], [`index_file_name`] |
//! | [`runner`] | `semanticrunner.h`, `semanticrunner.cpp` | the [`SemanticRunner`] trait, [`SemanticRunnerPlugin`], [`has_semantic_runner`] |
//!
//! Not ported (and not in the crate): `embedder.h/.cpp` and `semanticplugin.cpp`, the llama.cpp
//! binding and the plugin's one exported function — a later step behind `cxx` (R2): the runner is
//! the [`SemanticRunner`] trait here, and loading the plugin library is the host's
//! ([`SemanticRunnerPlugin`], R11).
//!
//! # The vector index's file
//!
//! `VectorIndex::save`'s bytes are the C++'s by construction (`BRSV`, `FORMAT_VERSION` 1, the
//! `QDataStream` little-endian layout of `vectorindex.cpp`; the file is a cache and R8 would
//! allow building it again once, but there is no reason to): `tests/index_file.rs` pins the
//! layout byte by byte, built by hand from the C++'s writer — no C++ build was at hand to write a
//! file for it (the differential test belongs to the bridge, R6). Half floats round to nearest,
//! ties to even (the F16C and ARM instructions; Qt's table fallback truncates, so a file written
//! on such a machine may differ in the last bit of a half).
//!
//! # Differences from the C++
//!
//! * A [`Vector`] is `Vec<f32>`; `QRandomGenerator`'s streams are not reproduced (the tests'
//!   random vectors come from a generator of their own).
//! * The scores of equal value are ordered by id as `QString`'s `<` orders them (UTF-16 units);
//!   a NaN score (no vector of the index has one: `load` refuses them) orders as
//!   `f32::total_cmp`/`f64::total_cmp` says, where the C++'s order is undefined.
//! * [`VectorIndex::search`]'s `limit` is `usize` (0 and the C++'s negative limits give nothing).
//! * A `QString` of the saved file with a lone surrogate reads as U+FFFD; a null model name
//!   (`QString()`) is written as the empty one (the C++ writes `0xFFFFFFFF`, which `load` reads
//!   as the empty string too).
//! * The text of a note with encrypted fragments is blanked by `brulion-markdown`, which keeps the
//!   fragment's byte length (the C++: its UTF-16 length): the chunk's text has as many spaces as
//!   the fragment had bytes (`encrypted_fragments_are_blanked_by_bytes`).
//! * [`looks_english`] and the `\s` of the chunker's word split and of [`passage_excerpt`]'s
//!   markers are the C++'s: ASCII, and a letter outside the basic plane is no letter.
//! * [`SemanticRunner`] is the host's trait (`Send + Sync`, `&self` methods), its plugin a
//!   [`SemanticRunnerPlugin`].
//!
//! # Tests
//!
//! `tests/` carries every function and `_data()` row of `tst_semantic` (33 of 33), the file-format
//! rows, the half floats against every 16-bit pattern and property tests. Not ported:
//! `tst_semantic_embedder` (5) and `tst_semantic_plugin` (4) — they run llama.cpp and load the
//! plugin; the plugin's `hasSemanticRunner` rows are in `tests/runner.rs` over a fake plugin file.
#![forbid(unsafe_code)]

pub mod calibration;
pub mod chunker;
mod e5mean;
pub mod fusion;
mod half;
pub mod models;
pub mod notes;
pub mod runner;
pub mod vectorindex;

pub use calibration::{Calibration, Vector, dot, normalize};
pub use chunker::{CHUNKER_VERSION, Chunk, DEFAULT_CHUNK_WORDS, chunk_note, looks_english};
pub use fusion::{
    DEFAULT_SEMANTIC_WEIGHT, HybridHit, MEANING_ALONE_HITS, ScoredId, fuse_convex,
    fuse_convex_known, hybrid_search, hybrid_search_with,
};
pub use models::{index_file_name, query_mean_of, semantic_model, semantic_models};
pub use notes::{
    IndexDiff, MAX_CHUNKS_PER_NOTE, diff_index, note_chunks, note_key, passage_excerpt,
};
pub use runner::{
    NO_SEMANTIC_RUNNER, Options, SEMANTIC_RUNNER_OPEN, SEMANTIC_RUNNER_PLUGIN, SemanticRunner,
    SemanticRunnerPlugin, has_semantic_runner, plugin_file_in,
};
pub use vectorindex::{Hit, VectorIndex};

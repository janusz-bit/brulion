//! Code mode's logic — the Rust side of `src/app/gitpanel` and `src/app/codefiles` (docs/CODE.md,
//! docs/CODE-GIT.md, docs/CODE-FILES.md; docs/RUST.md Phase 7 "Code mode's logic"): no Qt, no
//! drawing, no I/O, processes or clock of its own. What the C++ host gives (processes, the folder
//! watcher, timers, the project's files) comes through `brulion-host`'s traits and the host
//! traits of this crate; the C++'s signals are returned events.
//!
//! Text is UTF-8 and every position is a byte offset (R5); UTF-16 positions the QML sees are
//! converted only in a facade (`brulion-text-offsets`).
//!
//! | Module (C++ file) | API |
//! |---|---|
//! | [`diff`] (`ui/diffhelper.cpp`'s `diffSequences`) | [`diff::diff_sequences`], [`diff::DiffOp`] |
//! | [`diffrows`] (`gitdiffrows.{h,cpp}`) | [`diffrows::diff_rows`], [`diffrows::find_rows`], [`diffrows::longest_line`], [`diffrows::line_html`], [`diffrows::tree_rows`], [`diffrows::review_comment`], [`diffrows::selected_ranges`], [`diffrows::language_of`] |
//!
//! # Differences
//!
//! `QVariantMap` rows are structs with the keys as fields; each module lists its own differences
//! from the C++.

#![forbid(unsafe_code)]

pub mod diff;
pub mod diffrows;

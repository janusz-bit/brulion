//! Brulion's Luau extensions (`src/core/extensions`), GUI-free: the port of the C++ module, as a
//! pure crate (docs/RUST.md "Before the bridge"). Luau runs through [`mlua`], the interface the
//! app and the tests see is the C++'s.
//!
//! | Module | C++ | What |
//! |---|---|---|
//! | [`host`] | `host.h` | [`Host`]: what an extension may ask of Brulion; [`Variant`] (the `QVariant`s) |
//! | [`engine`] | `engine.h`, `engine.cpp` | [`Engine`]: the sandboxed VM, every extension in an environment of its own, the `brulion` API, questions that suspend a call, the limits |
//! | [`selftest`] | `selftest.h` | [`hostile_self_test`]: hostile scripts that must end as the limits say |
//! | [`blockedit`] | `blockedit.h` | content edits of blocks (so far [`blockedit::plain_words`]) |
//!
//! Luau's **Analysis** (the type checker, `typecheck.cpp` against `brulion.d.luau`) has no Rust
//! binding: [`typecheck::TypeChecker`] is the seam for the C++ shim a later phase puts behind cxx
//! (R2); without one a page reports no type problems (`typesChecked` false).
//!
//! # Differences from the C++ build
//!
//! * The VM is stock Luau 0.748 under mlua, not the repository's patched 0.743: the plain
//!   `string.find` is replaced by a linear search ([`search`]) instead of an interrupted one;
//!   numbers are read in the C locale because the process never sets another (the locale patch
//!   of `strtod` has nothing to fix here).
//! * The memory limit is mlua's allocator hook. A memory error a script catches is noticed by
//!   the wrappers of `pcall`, `xpcall` and `coroutine.resume` (the C++ allocator sets its flag
//!   itself).
//! * An error raised by a function of the API is raised by a Luau wrapper (`error(msg, 2)`), so
//!   it names the script's line as `luaL_where(L, 1)` does and a script's `pcall` gets a text.
//! * `Result` is [`CallResult`]; a host's write returns `Result<_, String>` (the C++ returns the
//!   error text, "" = done, and fills an out-parameter).

#![forbid(unsafe_code)]

pub mod blockedit;
mod convert;
pub mod engine;
pub mod host;
pub mod search;
pub mod selftest;
pub mod text;
pub mod typecheck;

pub use engine::{
    CallResult, CommandInfo, DataValue, Engine, Extension, HookInfo, Limits, MacroInfo, Reads,
    Status, VariableInfo, ViewInfo, resolved_data, source_bytes, source_text,
};
pub use host::{
    BlockQuery, Host, InsertAt, ModuleSource, NotifySpec, PageQuery, TimerSpec, Variant,
    VariantExt, VariantMap, vmap, vtext,
};
pub use selftest::hostile_self_test;
pub use text::QuestionLimits;

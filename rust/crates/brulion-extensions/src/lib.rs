//! Brulion's Luau extensions (`src/core/extensions`), GUI-free: the port of the C++ module, as a
//! pure crate (docs/RUST.md "Before the bridge"). Luau runs through [`mlua`], the interface the
//! app and the tests see is the C++'s.
//!
//! | Module | C++ | What |
//! |---|---|---|
//! | [`host`] | `host.h` | [`Host`]: what an extension may ask of Brulion; [`Variant`] (the `QVariant`s) |
//! | [`engine`] | `engine.h`, `engine.cpp` | [`Engine`]: the sandboxed VM, every extension in an environment of its own, the `brulion` API, questions that suspend a call, the limits |
//! | [`selftest`] | `selftest.h` | [`hostile_self_test`]: hostile scripts that must end as the limits say |
//! | [`blockedit`] | `blockedit.h`, `blockedit.cpp` | pure edits of blocks and lines: [`blockedit::replace_block_text`] (the Obsidian Tasks fields and the block id kept), [`blockedit::insert_block_lines`], [`blockedit::remove_block_lines`], [`blockedit::set_block_property`], [`blockedit::replace_line_text`], [`blockedit::insert_lines_at`], [`blockedit::remove_line_at`], [`blockedit::plain_words`] |
//! | [`events`] | `events.h`, `events.cpp` | what the hooks hear of a burst of changes: [`events::task_states`], [`events::changed_tasks`], [`events::ChangeBatch`] |
//! | [`reactions`] | — | the hooks' calls as the app makes them: who changed which notes, merged and bounded, a failing hook taken off ([`reactions::Reactions`]) |
//! | [`viewtree`] | `viewtree.h`, `viewtree.cpp` | the typed tree of a view: [`viewtree::parse_view`] → lines and controls, [`viewtree::parse_number`], [`viewtree::step_number`] |
//! | [`pageextension`] | `pageextension.h`, `pageextension.cpp` | extension pages: fences, padded code keeping page line numbers, permissions, hashes, ids, new pages, `code_diff`, a built-in's source as a page |
//! | [`builtin`] | `builtin.h`, `builtin.cpp` | metadata, shadow-title matching, and bundled read-only data for the four built-in extensions (silownia, nawyki, fiszki, asystent); execution runs via `brulion-wasm-plugins` |
//! | [`macros`] | `macros.h`, `macros.cpp` | macro views ([`macros::macro_view_from`]), template variables, [`macros::MacroCache`] |
//! | [`share`] | `share.h`, `share.cpp` | `brulion.require` names, copying extension pages, approval records in device state |
//! | [`typecheck`] | `typecheck.h` | the [`typecheck::TypeChecker`] seam (Luau's Analysis has no Rust binding) |
//! | [`appapi`] | `appapi.h`, `appapi.cpp` | what the engine checks before the app sees it: the theme's tokens ([`appapi::theme_layer_from`]), the UI slots ([`appapi::contribution_from`]), input rules, styles of blocks by tag, replaced built-in views, the notebook's own settings; `brulion.app`'s functions are in [`engine`] |
//! | [`notebookhost`] | `notebookhost.h`, `notebookhost.cpp` | [`notebookhost::NotebookHost`]: the [`Host`] over a vault and its index (content-preserving writes, the dry run) |
//! | [`sandbox`] | `sandbox.h`, `sandbox.cpp` | [`sandbox::check_extension_page`]: a page loaded in an engine of its own over a dry-run host |
//! | [`themepage`] | `themepage.h`, `themepage.cpp` | theme pages: [`themepage::parse_theme_page`], [`themepage::theme_block_text`] |
//! | [`search`], [`text`] | `engine.cpp` | linear plain-string search for `string.find`; UTF-16-bounded question/label/tag helpers |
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
//! * [`notebookhost::NotebookHost`] holds the vault and the index as `Rc<RefCell<…>>` (shared with
//!   the app or the test, borrowed only inside a call); its callbacks (`on_log`, `on_app` …) are
//!   `Box<dyn FnMut>` fields; the local time is jiff's system zone (`Options::now` replaces it).
//! * `_G` is cleared on the VM's root global table and `safeenv` is kept off on the root globals
//!   and on every extension and module environment (`engine/env.rs`, `engine/api.rs`): in Luau
//!   0.748, `safeenv` resolves chunk imports against the loading thread's globals instead of the
//!   chunk's environment and runs `FASTPCALL` directly on the C `pcall` / `xpcall` builtins,
//!   which would bypass `_G` and `base.luau`'s out-of-memory wrappers (the patched 0.743 of the
//!   C++ resolved imports in the chunk's environment and set the OOM flag in its C allocator).
//! * `brulion.checkExtension` reports `types` through [`typecheck::TypeChecker`] (none by default:
//!   `typesChecked` false); [`Engine::app_revision`] goes on over a restart of the engine.
//! * [`appapi`]: a contribution's `id` has no trailing newline (the C++'s `$` accepted one) and a
//!   colour's digits are ASCII — pinned by `appapi`'s unit tests.

#![forbid(unsafe_code)]

pub mod appapi;
pub mod blockedit;
pub mod builtin;
mod convert;
pub mod engine;
pub mod events;
pub mod host;
pub mod macros;
pub mod notebookhost;
pub mod pageextension;
pub mod reactions;
pub mod sandbox;
pub mod search;
pub mod selftest;
pub mod share;
pub mod text;
pub mod themepage;
pub mod typecheck;
pub mod viewtree;

pub use engine::{
    CallResult, CommandInfo, DataValue, Engine, Extension, HookInfo, Limits, MacroInfo, Reads,
    Status, ThemeInfo, VariableInfo, ViewInfo, resolved_data, source_bytes, source_text,
};
pub use host::{
    BlockQuery, Host, InsertAt, ModuleSource, NoteLink, NotifySpec, PageQuery, TimerSpec, Variant,
    VariantExt, VariantMap, vmap, vtext,
};
pub use selftest::hostile_self_test;
pub use text::QuestionLimits;

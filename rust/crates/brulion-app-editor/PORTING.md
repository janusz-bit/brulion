# Porting the editor's logic (working notes for the streams of `brulion-app-editor`)

Phase 7's first area (docs/RUST.md): `src/app/editor`'s logic as a UI-free crate. The C++ is the
specification: port function by function, test by test, keep its bugs (note them), never "improve".

## Status (2026-12-05)

Every stream is merged (`t3/rust-app-editor-2`: editing, selection, Vim on the main line, with the
integration branch's `brulion-index` and `brulion-canvas`). 513 of the 519 test functions of the 20
`tst_editor_*` files of this logic are ported with every row; not ported: `linkPartMaps`,
`malformedLinkPartMaps`, `linkPartRoutes` (they test the shell's `editorhost.h`), `chartData`,
`chartView` (the model's chart role, with `brulion-chart`'s facade), `aRealTextEdit` (QtQuick's
`TextEdit`). The summary, the `EditorHost` contract and the wrapper question: docs/RUST.md,
Phase 7 "The editor's logic". Next: the facade (the C++ `PageController` over this crate).

## What exists (read these first)

* `src/host.rs` — `EditorHost` (the C++ `EditorHost` + `QueryHost`), `HostEvent` (its signals),
  typed rows for its suggestions, `ValueMap` (= `QVariantMap`, `BTreeMap<String, brulion_markdown::Value>`).
* `src/fake_host.rs` — `FakeEditorHost` (`fakeeditorhost.cpp`); its module docs list what differs
  (no index: link parts unknown, no queries). Test controls: `set_file`, `external_write`,
  `set_defer_writes` + `complete_writes`, `take_events` (pump them into the controller with
  `page.handle_host_event(&e)`), `set_now` …
* `src/model.rs` — `BlockListModel`: `row(r) -> RowData` (every QML role as a field) and a getter
  per role; `ModelEvent` (rowsInserted/Removed/Moved, dataChanged with `Roles`), `take_events`.
* `src/controller/mod.rs` — `PageController`'s core: properties, loading/saving, conflicts, the
  command machinery (`begin_command`/`end_command`, `apply_op`, `push_step`, `EditCommand` on
  `undostack.rs`), `set_focus`, `emit_edit_text_reset`, typing (`set_edit_text`), split/merge/
  leave_list/toggle_list/indent/outdent/move, tasks, undo/redo/join_undo_steps, source mode, note
  mode, tracking. `controller/blocks.rs`: delete/insert/templates/zoom/fold/reveal/insert_token/
  replace_range. `controller/selection.rs`: the selection's state (`update_selection`,
  `select_range`, `clear_selection`, ranges, last cut, `without_taken_ids`).
  `controller/properties.rs`: `update_page_properties`, `update_look`, `update_note_options`,
  `update_title_row`.
* `src/clipboard.rs` — `Clipboard` trait (`platform/clipboard.h`), `MimeData` (with lazy HTML),
  `set_clipboard`/`clipboard()` thread-local, `MemoryClipboard` for tests.
* `src/blocktext.rs`, `blockmargin.rs`, `blockmove.rs`, `inputrules.rs`, `sourceinputrules.rs`,
  `undostack.rs`, `taskhelpers.rs`, `dayclock.rs` — the pure helpers, already ported.
* `tests/smoke.rs` — how a test sets a page up (a `Fixture` like the C++ one belongs in
  `tests/common/mod.rs`; create it if it is not there, keep it small and shared).
* `tests/common/mod.rs` — the C++'s `Fixture` (`new`, `with_delay`, `at`, `without_tester`,
  `pump`, `external_write`, `row(r)` = every role, `Spy`, `merge3`) with a `ViewMirror` that
  replays the model's events as `QAbstractItemModelTester` + the C++ `ViewMirror` do:
  `f.stale()` lists what a view shows wrongly; take model events through `f.model_events()`
  (a `QSignalSpy`), not `page.take_model_events()`. `u8at` converts a C++ row's UTF-16 caret
  (`isize`, below 0 kept; `byte_at` the same for `usize`); `Fixture::from_parts` wraps a host and
  a page made elsewhere;
  `verify_reload`, `indexed_of`, `blocks_of` as in the C++ file.

## Conventions

* Names: the C++ API in snake_case; types keep their C++ names. `QVariantMap` results become typed
  structs (fields = snake_case keys; document the mapping); open-ended maps stay `ValueMap`.
* Rows and caret positions in the controller are `isize` with -1 for none (as the C++ `int`s);
  positions are **byte offsets** (R5) in the row's edit text. A C++ test row with UTF-16 positions
  converts them with `brulion-text-offsets` (dev-dependency). Never split a character: where the
  C++ would stop inside a surrogate pair, the Rust stands before the character (note it).
* The C++'s signals are `ControllerEvent`s (`take_events`); QSignalSpy checks become checks of
  those events (count them by variant). Timers: `save_timer_active()`/`fire_save_timer()`,
  `retry_timer()`/`fire_retry_timer()`, `run_queued()` — a test fires them where the C++ test
  waited (QTRY_*). `QTRY_COMPARE` on host signals: pump `host.take_events()` into the page.
* No I/O, no clock, no system time zone in the crate (R7): through the host (`EditorHost::now`),
  parameters, or `set_time_zone`. `#![forbid(unsafe_code)]`.
* Modules not in Rust (`index`, `notebook`, `dataview`, `sync`, `io`): through the host trait as
  plain data (add a method with a default to `host.rs` and implement it in the fake); never port
  those modules here. A test that needs the real index/query engine: port what does not, list
  the rest as skipped with the reason.
* Translations: the English source text of `tr()` (as `brulion-chart`'s messages), unless a
  `Translate` callback is already there.
* Shared Qt behaviours: use `brulion-qt`, `brulion-qurl`, `brulion-text`, `brulion-util`; never copy
  one into this crate. Missing one: add it to `brulion-qt` with tests.
* Tests: Polish text with diacritics as the C++ rows, every row, edge cases. Name test functions
  after the C++ ones (snake_case). Property tests where an operation takes text.
* `cargo fmt`, `cargo clippy -p brulion-app-editor --all-targets -- -D warnings` clean before each
  commit. Build/test only through Nix:
  `cd rust && nix shell nixpkgs#cargo nixpkgs#rustc nixpkgs#clippy nixpkgs#rustfmt -c cargo test -p brulion-app-editor`.
* Commit in small steps on your branch; message ends with
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Never push, never `git stash`, never
  `pkill -f`/`pgrep -f`. Do not edit docs/RUST.md (the coordinator does).

## Where your code goes (to keep merges trivial)

* Your controller functions in your own file `src/controller/<area>.rs` (`impl PageController`
  blocks; private items of `controller/mod.rs` are visible there). Register it with one line
  `pub mod <area>;` in `controller/mod.rs`.
* State of your own in a struct of your file (`pub(crate) struct <Area>State`), one field
  `pub(crate) <area>: <area>::<Area>State,` in `PageController` and one line in `new()`.
* New `ControllerEvent` variants: append at the end of the enum.
* Fixes to the core (`controller/mod.rs`, `blocks.rs`, `selection.rs`, `properties.rs`, `model.rs`,
  `host.rs`, `fake_host.rs`): allowed when a ported test shows the core differs from the C++ —
  small, each its own commit with "core fix:" in the message, listed in your report.
* Your tests in `tests/<area>.rs` (several files are fine).

## The C++ reference build

`/home/dinosaur/.t3/worktrees/brulion/t3-d0859f35-1f17feb01e9ea9de/build-clang` (the coordinator's
worktree) has every `tst_editor_*` built; run one with fresh short dirs to see what the C++ does:
`mkdir -p /tmp/claude-1000/<you>/{h,c,d,r} && cd /tmp/claude-1000/<you> && HOME=$PWD/h XDG_CONFIG_HOME=$PWD/c XDG_DATA_HOME=$PWD/d XDG_RUNTIME_DIR=$PWD/r QT_QPA_PLATFORM=offscreen <build-clang>/tests/app/editor/tst_editor_controller <testFunction>`.
To see a value, a small C++ program linked against its libraries (see
`tests/oracle/helpers.cpp`'s header for the clang++ line). Do not rebuild the C++ app.

## Report

Your last message: what is ported (functions; C++ test functions ported/total with rows), what
is skipped and why, differences from the C++ (each pinned by a test), core fixes, your branch and
head SHA.

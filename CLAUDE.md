# Brulion — notes for contributors and coding agents

Offline-first Markdown notes app (Obsidian-style files + Logseq-style block outliner and
journals, calendar, reminders/alarms, calculations, Syncthing/Nextcloud sync) written in
**C++20 + Qt 6.12 (Qt Quick/QML)** for NixOS/Linux, Android and the browser (WebAssembly).
Read before changing code:

* `docs/SYNTAX.md` — the Markdown dialect (single source of truth for parsing/rendering).
* `docs/ARCHITECTURE.md` — layers, modules, platform strategy.
* `docs/UI.md` — QML UI, block editor, navigation, components.
* `DESIGN.md` (the design system "Nocny 2": tokens, type, layout, components and their states;
  normative for every value), `PRODUCT.md` (who Brulion is for, its principles) and
  `docs/REDESIGN.md` (the redesign's screens and flows, behind Settings → Appearance → "New look"
  until every view follows it, and its rollout through the Atrament streams).
* `docs/UX-BENCHMARK.md` — the task-based UX benchmark against Obsidian and T3 Code
  (`scripts/ux-bench/run-round.sh`), its rubric, each round's scores and Brulion's ranked gaps.
* `docs/CODE.md` — Code mode (projects and AI agents' threads, as in T3 Code), with
  `docs/CODE-GIT.md` (git, checkpoints, the Changes panel), `docs/CODE-TERMINAL.md` (the terminal)
  and `docs/CODE-FILES.md` (the project's files: picker, viewer, search, @-mentions).
* `docs/ATRAMENT.md` — Atrament, the own GPU-first UI framework replacing Qt Quick view by view
  (`src/atrament/`, no Qt outside its `qt/` host): its decisions, architecture and roadmap.
* `docs/RUST.md` — the move of Brulion to Rust (incrementally, the interface on **Tauri v2** at the
  end, decided 2026-12-07): decisions R1–R13, Phase 0's (P1–P18), the phases and Progress. The Cargo workspace
  is `rust/` (Brulion's crates; the superseded `atrament-rs` crates stay in their own workspace,
  `rust/atrament`, P16); its C++ half `src/core/bridge`. Rules below ("Rust while the move runs").
* `docs/SYNC-ENCRYPTION.md` — end-to-end encrypted sync: formats, keys, decisions.
* `docs/EXTENSIONS.md` — Luau extensions (scripting): the `brulion` API, extension pages, the sandbox.
  A change to `brulion` goes into its reference there and into the documentation notebook's "Extension
  API" page in every language (en, pl, de); `tst_extensions_docs` runs every ```` ```luau ```` example of the
  documentation and fails for a function no reference names.
* `docs/NOTEBOOK-SETTINGS.md` — the notebook's settings in a note and the interface layout as text
  (design, and what is built of it).
* `src/core/types.h` — shared data model. Change only when strictly needed, keep compatible.
* `TODO.md` — ideas and known gaps in two parts, Now (the move to Rust, nothing else) and Later, by
  category with no order or "in progress" marks. Implement an item only when the user asks for it
  (fully: tests, docs, i18n); once it is done in the repository, delete its entry.
* `docs/DECISIONS.md` — directions the user has already settled (dropped, paused, chosen). Read it
  before proposing a rewrite, a framework, model training, a distribution channel or any other
  direction; reopen one only when the user does.
* Branch `archive/web-v1` holds the previous TypeScript/Tauri implementation (well-tested
  logic for dates, markdown, calc, sync, storage, platform + an Android Kotlin plugin). Use it
  as a reference and port test cases from it: `git show archive/web-v1:src/core/dates/natural.ts`,
  `git ls-tree -r --name-only archive/web-v1 src/core`.

## Working with the user

* **Talk to the user in Polish** — replies, questions, summaries, PR comments addressed to them.
  The repository itself stays English (Conventions). Answer questions directly; no tutoring.
* **Done means merged.** Finish a task on its own branch: commit, open a PR, merge it into `main`
  once the build and the tests of the touched area pass locally, delete the branch. Leave no PR
  open unless the user asked to see it first. A release only when the user asks for one; it is
  made from a locally built and fully tested `main` (docs/RELEASE.md) and does not wait for CI.
* **A choice of look is the user's.** A UI change comes with screenshots of the desktop and the
  phone width, before and after, in the PR. When there is more than one reasonable look, show 2–3
  variants as images first, labelled A/B/C, and build the one picked.
* **One thread, one worktree, one branch, one PR.** Before starting, check open PRs and branches
  for the same area (`gh pr list`) and build on them rather than beside them. Never commit in the
  shared main checkout — other sessions' changes live there — and never use `git stash`: the stash
  list is shared by every worktree.
* **Pausing and resuming.** When the user stops the work or moves it to another machine, commit
  the work in progress, push the branch and write the state into the PR description (done, next,
  open questions), so "kontynuuj" works after a compaction or from another environment.
* **Report without being asked.** In a long task, after each finished step: two lines — what is
  done, what comes next.
* **Clean up after a merge.** Delete the worktree's build directories (`build*`, `rust/target`):
  ccache keeps the compiled objects. Worktrees each keeping their own builds once filled 1.1 TB.

## Commands

* **Preferred: build and test on the x86_64 laptop** (16 cores) — `scripts/remote-build.sh -n
  <your-unique-name> -t '<ctest regex>' [targets…]` rsyncs the working tree (incl. untracked
  files) to `laptop:~/work/brulion-<name>/src`, builds incrementally in `…/build` inside the
  flake dev shell and runs ctest there; `--run '<cmd>'` runs a command in the dev shell
  (`$BRULION_BUILD_DIR` = build dir), `--pull <dir>` copies a directory (e.g.
  `tests/screenshots`) back. Use a distinct `-n` per agent/task so builds never interfere. If another agent's
  unfinished directory breaks CMake configure, leave it out with `-x <dir>` (repeatable)
  instead of copying the script.
* Fallback when the laptop is off (`ssh -o BatchMode=yes laptop true` fails), inside
  `nix develop` on this Pi:
* `scripts/dev-build.sh` — configure + build `./build` (Ninja, ccache, Debug, -Werror).
  `scripts/dev-build.sh -t tst_dates` builds and runs tests matching a regex.
  `BUILD_DIR=build-foo scripts/dev-build.sh` uses another build dir.
  The script holds a machine-wide lock while it configures and compiles (not while the tests
  run): only one compilation at a time on this machine. `JOBS` defaults to one per core but at
  most one per 1.5 GB of memory (2 on the Pi), `TEST_JOBS` (tests at once) to `JOBS`.
  ccache is shared by every checkout under the home folder (git worktrees: `cmake/BrulionCcache.cmake`),
  so keep the build directory's name (`build`, `build-clang`) the same in each.
* Run the app from the build dir: `./build/src/app/brulion` (`QT_QPA_PLATFORM=offscreen` for
  headless smoke runs; screenshots via the app's `--screenshot` option once it exists). Runs of
  your own use `--profile <name>` (or fresh XDG dirs), so their notebooks never land among the
  user's recent notebooks (`brulion-cli --profile <name> app …` reaches them; docs/CLI.md "Profiles").
* `nix build .#brulion` — the Nix package (no tests: `doCheck = false`, so installing never runs them).
* `nix flake check -L` — also runs the whole ctest suite in the Nix sandbox (`checks.<system>.tests`);
  on the laptop only, never on this Pi (`flock <lock> laptop-run …`).

## Resource limits on the dev machine (important)

The dev machine is a Raspberry Pi 4 (aarch64, 3.7 GB RAM) that crashed once from memory
exhaustion. Always build through `scripts/dev-build.sh` (`-j2` there by default, locked); never start
parallel compiles or several GUI processes. Heavy builds (Android, WebAssembly, full release
builds) run on the x86_64 laptop via `flock <lock> laptop-run …` or in GitHub Actions.

## Rust while the move runs

From docs/RUST.md ("Rules while the move runs"):

* **No further transitional C++/Qt facades** (2026-12-07 decision): with Tauri v2 as the target UI,
  existing facades in `main` remain as-is, and new migration work lands directly as pure Rust crates
  (`core`, `brulion-cli`, `brulion-app-*`) without adding more `brulion-bridge` / C++ facade glue.
* A module marked as moved (docs/RUST.md, Progress) is changed in `rust/crates/brulion-<module>` only;
  its C++ files hold the facade and nothing else (R4).
* New core code goes into Rust when everything it depends on has moved; otherwise into C++ as
  before.
* A Rust change comes with its tests, clean `cargo clippy` and `cargo fmt`, and its docs.
* The project's rules apply to Rust as they do to C++: English identifiers and comments, Polish
  test text with diacritics, reminders in local wall-clock time, content edits as pure functions
  that keep line endings and untouched bytes, no evaluation of note content by a script engine.
* Text is UTF-8 in Rust and positions are byte offsets; UTF-16 positions are converted only in
  facades (`bridge/text.h`, R5). Bridge functions return status values, never `Result` or a panic
  (R10); `#![forbid(unsafe_code)]` in every core crate, `unsafe` only in `brulion-bridge`, the
  platform crates and Atrament's GPU and platform layers, each block with `// SAFETY:` (R11).
  Interface texts in Rust go through `tr!` (crate `brulion-tr`); run `scripts/rust-tr.py` after
  adding one (R12). Shared dependency versions go into `rust/Cargo.toml`'s
  `[workspace.dependencies]` (atrament-rs's into `rust/atrament/Cargo.toml`'s); a new crate's
  license must pass `rust/deny.toml` (R13).
* Commands: CMake builds the Rust half through Cargo by itself (`cmake/BrulionRust.cmake`); ctest's
  `rust_*` entries run every crate's tests, clippy, rustfmt and cargo-deny
  (`scripts/dev-build.sh -t rust_`), or in `rust/` inside `nix develop`: `cargo test`, `cargo clippy
  --workspace --all-targets -- -D warnings`, `cargo fmt --all`, `cargo deny check licenses bans
  sources`. atrament-rs: the same commands in `rust/atrament` (ctest leaves it out; CI's
  `atrament-rs` job and its crates' `check-*.sh` scripts run it). Outside Nix,
  `scripts/rust-setup.sh [targets…]` installs the pinned Rust with rustup.
* Every pushed branch that touches `rust/` runs `.github/workflows/rust.yml` (Cargo.lock, rustfmt,
  clippy, the crates' tests, cargo-deny; no C++): the check for Rust written where nothing compiles,
  such as the Pi. There, `nix shell --inputs-from . nixpkgs#cargo nixpkgs#rustfmt -c …` gives
  `cargo fmt --all` and `cargo metadata --format-version 1 > /dev/null` (updates `rust/Cargo.lock`
  for a new crate or dependency) without compiling anything.
* Every pushed branch that changes the core's, the CLI's or ipc's C++ (or the bridge) runs
  `.github/workflows/core.yml`: configured as ci.yml's Linux job, it builds and runs only tests/core,
  tests/ipc, tests/cli and `brulion-cli`, with ci.yml's compiler cache — the C++ check for facades over Rust written on the
  Pi (`gh workflow run core.yml --ref <branch> -f tests='<regex>'` for chosen tests).
* The Rust tests replay the C++ oracles' answers (`rust/crates/*/tests/*.txt.gz`, docs/RUST.md R6); when
  the C++ changed them, record them again on GitHub: push a branch `oracle/<name>` with
  `.github/oracle-request.txt` (`<crate> <generator.py> <count> <output path> [seed]` per line;
  `.github/workflows/oracle.yml`), then `gh run download <run> -n oracle-<name> -D <dir>` and commit the
  files on the branch that needs them.

## Conventions

* C++20, Qt types (`QString`, `QList`, `QHash`, `QDate`…), `namespace brulion` (sub-namespaces
  allowed). `#pragma once`. `QT_NO_KEYWORDS` is set: use `Q_SIGNALS`, `Q_SLOTS`, `Q_EMIT`.
  `QT_NO_CAST_FROM_ASCII`: use `QStringLiteral`/`u"..."_s`/`QLatin1String`.
* `src/core` is GUI-free (QtCore + QtNetwork; QtGui only in `brulion_core_io_paper` — io's paper
  documents: PDF, printing, DOCX, through `QTextDocument` and `QPdfWriter`; `brulion_core_io`
  itself links QtCore and QtNetwork, its configure checks it — and in the model runner over
  llama.cpp — `brulion_ai_llama`, a library outside `brulion_core`, only in builds with
  `BRULION_LOCAL_AI` — for `QImage`). No platform `#ifdef`s in core — platform code lives in
  `src/platform`.
* One directory per core module (`src/core/<module>/`) with its own `CMakeLists.txt` calling
  `brulion_add_core_module(<module> SOURCES … DEPS <modules it uses> [QT Network|Gui])` →
  static library `brulion_core_<module>`; picked up automatically. Include headers relative to
  `src/core` (`#include "dates/dates.h"`). Tests: `tests/core/<module>/CMakeLists.txt` with
  `brulion_add_test(tst_<name> SOURCES … LIBS brulion_core_<module>)`. Build only what you
  test: `scripts/dev-build.sh -t tst_dates tst_dates` (target names after the options).
  Never edit another module's files or CMake.
* Tests: QtTest (`QTEST_GUILESS_MAIN` for core), data-driven (`_data()` functions) where
  sensible, Polish text with diacritics (ąćęłńóśźż), edge cases, malformed input.
* Dates: reminders are local wall-clock time (`DateSpec`); never convert through UTC.
* Content edits are pure functions (content in → content out) or `BlockDocument` operations;
  line endings and untouched text are preserved byte-for-byte.
* Security: notes come from anywhere (imports, sync). Rendered rich text is generated by our
  `InlineRenderer` with escaping — never pass raw note HTML to QML `Text`. The calculator is
  our own parser (no script engine evaluation of note content).
* UI strings: `qsTr()`/`tr()` with English source text; Polish translation in `i18n/`.
* QML is compiled to C++ in full (qmlcachegen): typed functions and properties, no closures,
  no JavaScript String/Array methods (`Js` singleton instead) — rules in `docs/UI.md` "Compiled
  QML". `-Werror` builds and ctest `tst_qml_compiled` fail on anything left to the interpreter.
* English is the project's main language: code, comments, identifiers, docs (`docs/`, `TODO.md`),
  release notes, store/F-Droid texts and the default UI. Polish is the second language where users
  see it: the UI translation (`i18n/`), README's Polish section, the Polish part of
  `.github/release-notes.md` ("Nowości w …"), `fastlane/metadata/android/pl/`, and the in-app
  notebooks (`src/app/shell/guide/pl/` next to `guide/en/`, the Polish sample in `demovault.cpp`) —
  change both languages together. German is the third UI language (`i18n/brulion_de.ts`,
  `guide/de/`, the German sample; the list of languages is `src/core/dates/languages.h`): a new UI
  text or guide change goes into it too (`i18n/README.md`). Polish stays as data: parser
  keywords, examples, test text.

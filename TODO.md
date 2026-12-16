# To do

Actionable engineering backlog for Brulion (100% pure-Rust backend + Tauri v2 + React/TypeScript +
WebAssembly). Currently running in **autonomous bug-hunt & test-expansion mode** (`maxConcurrent = 8`
on the x86_64 workstation, using `claudeAgent/claude-opus-5-5` exclusively until model quota is
exhausted): the parallel orchestrator works through `## Backlog` across mutually disjoint write
scopes, lands each fix with a failing regression test first and autonomous verification, and launches
additional deep-dive audit waves whenever the backlog drains while quota remains.

## Rules for AI agents

* **Bug-hunt & test-expansion bar:** During this active orchestrator loop, every bug fix MUST start
  with a failing regression test that reproduces the defect before applying the fix, and every test
  item MUST add substantive, behavior-verifying autonomous tests (including Polish diacritics
  `ąćęłńóśźż`, edge cases, and malformed inputs where relevant — never trivial smoke padding).
  Report any newly discovered, code-verified out-of-scope defects (`P0/P1/P2` with `**Scope:**`,
  `file:line`, acceptance criteria, and autonomous test plan) under `## Follow-up TODO Proposals`
  in the PR body. Deduplicate against existing entries before adding.
* **Parallel orchestrator ownership (`maxConcurrent > 1`):** When running as a parallel worker, do
  **not** edit `TODO.md` or `docs/MANUAL_CHECKS.md` in your PR (otherwise parallel PRs conflict on
  every merge); put `Implements TODO: <exact item title>` at the top of the PR body and list any
  verified out-of-scope defects under `## Follow-up TODO Proposals` (or `None verified.`). The
  orchestrator updates `TODO.md` centrally in batches after PRs merge.
* **Respect settled decisions:** Read `docs/DECISIONS.md` and `CLAUDE.md` first. Never propose
  dropped, paused, or rejected directions (C++/Qt/QML/CMake, `atrament-rs`, model fine-tuning, PR
  #55 Nix compiler flags) and do not touch release version-bump files while a release PR is open.
* **Keep this list 100% agent-executable and autonomously verified:** Verify all changes
  autonomously (Rust `cargo test`, Vitest, Playwright WASM E2E, desktop Xvfb E2E, JVM Kotlin unit
  tests, script tests) without human intervention. Put only true physical-device, real-account,
  code-signing, and store-submission checks in `docs/MANUAL_CHECKS.md`.

## Backlog

- **[P2-BUG] CalDAV event alarms ring an hour early inside the autumn DST repeat hour** *(verified from PR #736, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-caldav/src/eventalarms.rs` (`event_notifications`, `:177-193`), `src-tauri/src/integrations.rs` (`logic_tests::caldav_alarms_ring_at_the_right_instant_across_fall_back`, `:6243`)
  - **Problem:**
    - In `rust/crates/brulion-caldav/src/eventalarms.rs:179-193`, the exact alarm ring instant `ring` is converted to a civil `jiff::civil::DateTime` (to zero seconds) and then converted back via `local_at.to_zoned_datetime(zone.clone())`.
    - For an ambiguous wall-clock time during the autumn DST fall-back repeat hour (e.g. `2026-10-25` in `Europe/Warsaw`, an event at `03:30 CET` with `TRIGGER:-PT60M`), `to_zoned_datetime` discards `ring`'s original offset and picks the earlier offset (`02:30 CEST = 00:30Z`) instead of the second `02:30 CET = 01:30Z`, so the alarm fires two hours before the event instead of one hour before.
  - **Done when:**
    - Seconds/subseconds are truncated directly on the `ring` instant (or disambiguated keeping `ring`'s offset) so an event at `03:30 CET` on `2026-10-25` (`Europe/Warsaw`) with `TRIGGER:-PT60M` rings at `2026-10-25T01:30:00Z`.
    - Spring-forward (`2026-03-29`) and all non-DST alarm times keep exact existing behavior.
    - The pinned `KNOWN DEFECT` assertion in `src-tauri/src/integrations.rs:6243` is updated to `2026-10-25T01:30:00Z`.
  - **Tests:**
    - Failing regression test first in `rust/crates/brulion-caldav/` (an event in `Europe/Warsaw` on `2026-10-25` at `03:30` with Polish summary `ąćęłńóśźż` and `TRIGGER:-PT60M` asserting exact ring instant `2026-10-25T01:30:00Z`, plus an event at `02:30 CEST` with `TRIGGER:-PT0M` / earlier-offset case), and updated assertion in `src-tauri/src/integrations.rs`.
    - Commands: `(cd rust && cargo test -p brulion-caldav)` and `(cd src-tauri && cargo test --locked integrations)`.

- **[P2-BUG] Uppercase `MAILTO:` prefix survives CalDAV email normalization in `src-tauri/src/paths.rs`** *(verified from PR #736, 2026-12-16)*
  - **Scope:** `src-tauri/src/paths.rs` (`normalize_email_addresses`, `:450-463`)
  - **Problem:**
    - `src-tauri/src/paths.rs:453` runs `raw.trim().trim_start_matches("mailto:").trim()` **before** `trimmed.to_ascii_lowercase()` (`:457`).
    - Because `trim_start_matches("mailto:")` is case-sensitive, `" MAILTO:Zofia@Example.org "` or `"Mailto:żółć@example.pl"` is stored as `"mailto:zofia@example.org"`, which then fails to match attendee email addresses and breaks `my_status` / `is_organizer` detection.
  - **Done when:**
    - Any ASCII case combination of the `mailto:` prefix (and surrounding whitespace) is stripped before deduplication and lowercasing, preserving Polish local parts/Unicode intact.
  - **Tests:**
    - Failing unit test first in `src-tauri/src/paths.rs` covering `MAILTO:`, `Mailto:`, `mailto:`, whitespace, deduplication across mixed-case `MAILTO:`/`mailto:`, and Polish characters `ąćęłńóśźż`.
    - Command: `(cd src-tauri && cargo test --locked paths)`.

- **[TEST] Add native unit tests for `asystent` tools and excerpts** *(proposed by audit-4-rust-cli-acp-plugins, 2026-12-16)*
  - **Scope:** `plugins/asystent/` (tests only; same wasm/`SOURCE_SHA256` rule)
  - **Problem:** 4993 LOC with **zero** native unit tests. `excerpt.rs` (text cutting, where Polish diacritics and emoji are a UTF-8 slicing risk), `tools.rs` (argument clamping such as `(n as isize).clamp(1, 50)` at `tools.rs:759`, tool-call JSON parsing) and `chat.rs` (history budget) are tested only through `rust/crates/brulion-wasm-plugins/tests/asystent_wasm.rs`.
  - **Done when:** pure functions in `excerpt.rs`/`tools.rs`/`chat.rs` have tests for empty input, Polish multibyte text at every cut limit, malformed or missing tool arguments, and out-of-range numbers.
  - **Tests:** `#[cfg(test)]` modules, plus a small proptest-free loop over every char boundary of a `zażółć gęślą jaźń 🦀` string. Command: `(cd plugins && cargo test -p asystent)`.

- **[TEST] Add native unit tests for the `silownia` workout parser, weight and units** *(proposed by audit-4-rust-cli-acp-plugins, 2026-12-16)*
  - **Scope:** `plugins/silownia/` (tests only; same wasm/`SOURCE_SHA256` rule)
  - **Problem:** 6431 LOC. All 9 native tests are in `media.rs`. `parser.rs`, `workout.rs` (rest clamp `workout.rs:372`), `weight.rs`, `util.rs` (number formatting `util.rs:62`, month parse `util.rs:326` with an `unwrap_or(1)` fallback) and `commands.rs` (`clamp(1.0, 2000.0)` at line 384) have none.
  - **Done when:** the set/rep/weight line formats (including the decimal comma `72,5 kg`), malformed lines, the unit and decimal formatting edges and the month/date parsing have direct tests.
  - **Tests:** `#[cfg(test)]` modules per file. Command: `(cd plugins && cargo test -p silownia)`.

- **[TEST] Regression tests for store navigation history** *(proposed by audit-6-web-core-editor, 2026-12-16)*
  - **Scope:** `web/src/store/appStore.ts` (new `store/appStoreNavigation.test.ts`; tests only)
  - **Problem:** None of the existing tests exercises these 9k-LOC store paths:
    - `goBack`/`goForward` skipping disabled-extension targets and capping at 20 entries (`appStore.ts:3602-3652`);
    - `closeTab` landing on a disabled target (`:3674-3687`);
    - `deletePage` pruning `historyBack`/`historyForward`, `stackedPages` and `splitPage`, then navigating to the new active tab (`:4171-4198`);
    - `loadPageRichBlocks` ignoring a stale page (`:3925-3938`).
  - **Done when:** Each path has assertions on the resulting `historyBack`, `historyForward`, `tabs`, `activePageId` and `activeDestination`, using the mock transport and a disabled extension fixture.
  - **Tests:** `npm --prefix web run check`.

- **[TEST] Add a direct behaviour suite for HabitsView** *(proposed by audit-7-web-views, 2026-12-16)*
  - **Scope:** new `web/src/views/HabitsView.test.tsx` only
  - **Problem:** `HabitsView.tsx` (1.2k LOC) is only touched incidentally by `ProductivitySuite.test.tsx` and `TruncationOverlapFixes.test.tsx`. Nothing directly covers:
    - The UTC date math (`dateForDayIndex` `:12-18`, `parseIsoDate` `:20-23`, the month grid `:429-440`, the week end `:455-459`).
    - Month navigation (`:191`) and the reset when `today` changes (`:136-141`).
    - The numeric value popover (Escape and outside-click, `:109-127`; `niceNumericStep` `:35-44`).
    - The keyboard handler's guards (`:206-218`).
  - **Done when:** The suite renders 14d/month/year modes for a fixed `today` across month and year boundaries (2026-12-31 → 2027-01, 2028-02-29) and checks cell dates, including habit names with Polish diacritics. It also covers popover open/close/commit, keyboard shortcuts being ignored inside inputs and dialogs, and an empty or malformed `today` that doesn't crash.
  - **Tests:** Vitest only, store mocked, then `npm --prefix web run check`.

- **[TEST] Add a direct behaviour suite for CalendarEventDialog** *(proposed by audit-7-web-views, 2026-12-16)*
  - **Scope:** new `web/src/views/CalendarEventDialog.test.tsx` only
  - **Problem:** `CalendarEventDialog.tsx` (1.1k LOC) only appears inside `CalendarView.test.tsx`. Nothing pins down:
    - Save validation (`:407-435`: empty title, end before start, same-day end time ≤ start, invalid invitee from `parseInviteesInput` `:59-71`).
    - The `updateCaldavEvent` payload (`:448-462`: `instance` only for `editScope === 'this'`, `recurrenceRule` left out, times dropped for all-day events).
    - RSVP rollback (`:331+`), the delete confirmation's focus (`:211-214`), re-hydrating only on an event id change (`:191-203`), and `isDirty`.
  - **Done when:** Each validation branch shows its error and makes no RPC call. The payload is checked exactly for single and series edits. A failed RSVP or delete restores the state and shows the error. Polish titles and locations round-trip unchanged.
  - **Tests:** Vitest with `@/rpc` mocked, then `npm --prefix web run check`.

- **[TEST] E2E for encrypted notes and inline encryption (WASM + desktop), with Polish passwords** *(proposed by audit-8-e2e-clipper-scripts, 2026-12-16)*
  - **Scope:** `tests/web/wasm-app.e2e.mjs` (new test block), `tests/desktop/encrypted-notes.test.mjs` (new)
  - **Problem:** `encryption.encryptNote/unlockNote/lockNote/decryptNotePermanently/encryptInline/decryptInline` (`web/src/rpc/protocol.generated.ts:4688` ff.) have no E2E test anywhere. `grep -il encrypt` finds 0 matches in `tests/desktop`, `tests/web/wasm-app.e2e.mjs` and `tests/android`. Only the app lock is touched (wasm "security lock (m5)"). `docs/MANUAL_CHECKS.md:154-156` leaves the whole feature manual, though only its biometric parts need hardware.
  - **Done when:**
    - Encrypt a page whose text is `Zażółć gęślą jaźń` with password `Źdźbło trawy`.
    - Desktop: the vault file on disk has no plaintext bytes.
    - WASM: the IndexedDB snapshot has no plaintext.
    - Lock, reload or restart → the content is hidden. A wrong password shows the error and keeps the file byte-identical.
    - The right password shows the text byte for byte.
    - Inline encryption and permanent decryption round-trip.
    - Search never returns the locked text.
  - **Tests:** `scripts/web-test.sh -- --grep encrypted` (Desktop + Mobile projects); `scripts/desktop-test.sh -- --test-name-pattern encrypted`. Check that the test fails when `encryption.lockNote` is stubbed to a no-op.

- **[TEST] Run the NixOS VM test in CI and cover services.brulion-acp in a VM** *(proposed by audit-8-e2e-clipper-scripts, 2026-12-16)*
  - **Scope:** `.github/workflows/nix-rust.yml`, `nix/tests/` (new `acp-vm.nix`), `nix/modules/default.nix`
  - **Problem:**
    - `checks.x86_64-linux.web-vm` (`nix/modules/default.nix:150`, covering nginx, the hardened `brulion-mcp` and the sign-in flow) is defined but never built by CI. `nix-rust.yml:75` builds only `nixos-module`, and `nix flake check --no-build` skips it.
    - `services.brulion-acp` (`nix/modules/impl/acp.nix`: hardening, `KillMode`, `RuntimeDirectory`, `LoadCredential`, the `brulion-acp` wrapper with `runuser`/PATH, tailnet-only firewall `:243-247`) has no runtime test at all.
  - **Done when:**
    - A KVM-enabled job (ubuntu-24.04 runners expose `/dev/kvm`) builds `.#checks.x86_64-linux.web-vm` on `nix/**` changes and nightly.
    - A new `acp-vm` check starts `brulion-acp` with the scripted agent `scripts/ux-bench/fake-agent.mjs`, asserts `systemctl show` hardening, a `brulion-acp pair` and a revoke, and that the Nextcloud credential is read from `%d`.
  - **Tests:** `nix build -L .#checks.x86_64-linux.web-vm`; `nix build -L .#checks.x86_64-linux.acp-vm`. Remove `NoNewPrivileges` locally and the assertion must fail.

- **[TEST] Mobile overflow sweep for every view, the missing destinations, and no fixed sleeps before measuring layout** *(proposed by audit-8-e2e-clipper-scripts, 2026-12-16)*
  - **Scope:** `tests/web/wasm-app.e2e.mjs`
  - **Problem:**
    - `CORE_DESTINATIONS` (`wasm-app.e2e.mjs:67-80`) omits Bases, Agents, Code, Gym, Extensions and Backups.
    - The navigation test (`:396-409`) checks only `[object Object]` text, and horizontal overflow is asserted only after boot (`:373-383`) and in one other test (`:611-621`). An overflowing view at 412 px therefore passes.
    - Layout measurements follow fixed sleeps (`waitForTimeout(200/250/400)` at `:1062`, `:1107`, `:1161`), and `retries: 1` on CI (`wasm-app.config.mjs:16`) hides the resulting flakes.
  - **Done when:**
    - On the mobile project, every view (all destinations, including the missing ones) is checked after navigating with `documentElement.scrollWidth <= innerWidth + 1`, plus the same check for each `[data-testid$="-view"]` and its direct children.
    - Geometry checks use `expect.poll` or `toPass` instead of sleeps.
  - **Tests:** `scripts/web-test.sh -- --project=mobile --grep "overflow"`. Check that it fails by adding `min-width: 600px` to one view's root locally.

- **[TEST] Import/export round-trip E2E with Polish names (WASM + desktop)** *(proposed by audit-8-e2e-clipper-scripts, 2026-12-16)*
  - **Scope:** `tests/web/wasm-app.e2e.mjs`, `tests/desktop/import-export.test.mjs` (new), fixtures under `tests/data/`
  - **Problem:** `io.importFiles` and `io.exportPage` (`protocol.generated.ts:4738,4741`) are not called by any E2E (`grep importFiles tests/` gives nothing). The WASM "Import/Export clean load (B2)" test only opens the dialog. Nothing checks that an Obsidian/Logseq folder with `Notatki/Żółw — łąka.md`, `[[wiki-links]]`, embedded `![[zdjęcie ż.png]]`, CRLF files and front-matter survives import and comes back byte-identical on export.
  - **Done when:**
    - A fixture vault (Polish file and folder names, CRLF, attachments, nested folders) is imported through the UI in WASM (file chooser) and on desktop.
    - Pages, links, backlinks and attachments resolve.
    - Exporting a page as Markdown/HTML returns the source bytes or escaped HTML (no raw `<script>` from the note).
    - Malformed input (empty file, invalid UTF-8) gives an error toast, not a crash.
  - **Tests:** `scripts/web-test.sh -- --grep import`; `scripts/desktop-test.sh -- --test-name-pattern import`.

- **[TEST] Automate the manual checks that need no hardware: WebDAV publishing and encrypted-page sync conflicts** *(proposed by audit-8-e2e-clipper-scripts, 2026-12-16)*
  - **Scope:** `scripts/syncthing-conflict-test.sh`, a new `scripts/webdav-publish-test.sh`, `.github/workflows/integration-sync.yml`, `docs/MANUAL_CHECKS.md`
  - **Problem:** `docs/MANUAL_CHECKS.md:155-156` ("encrypted page edited on two devices via Syncthing") and `:161-163` ("Apache/nginx WebDAV: lock pages, sealed files, CORS") are listed as manual. Both run fine headless:
    - The Syncthing harness already starts two daemons and edits both vaults (`syncthing-conflict-test.sh:194-202`).
    - nginx with `dav_methods` (or `rclone serve webdav`) from `nix shell` can host the publish target, with `publish.e2e.mjs`-style Playwright for the lock page and CORS.
  - **Done when:**
    - The Syncthing harness edits the same encrypted page on A and B and asserts that both versions survive, still encrypted, as a conflict copy with no plaintext on disk.
    - A WebDAV script publishes a protected Polish notebook to a local nginx WebDAV server, checks the lock page, sealed files, the `OPTIONS`/CORS headers and an incremental re-publish with identical bytes.
    - Both run in `integration-sync.yml`, and those lines are moved out of `MANUAL_CHECKS.md`.
  - **Tests:** `scripts/syncthing-conflict-test.sh`; `scripts/webdav-publish-test.sh`. Make the encrypted conflict test fail by forcing plaintext conflict copies locally.

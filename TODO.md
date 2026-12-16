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

- **[P0-BUG] Stop Bases views panicking on non-ASCII location values; fix duplicate/ambiguous groupBy groups** *(proposed by audit-1-rust-core, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-views/`
  - **Problem:**
    - **Crash.** `src/map.rs:159` reads `if s.len() >= 4 && s[..4].eq_ignore_ascii_case("geo:")` and byte-slices the value. In `"Gdańsk"` the letter `ń` spans bytes 3–4, so the slice panics.
      - The path runs for every row of every Bases view with no explicit coordinates: `bases.rs:663` → `extract_default_coordinates` → `parse_coordinates_yaml_value` → `map.rs:246` `Value::String(s) => parse_coordinates_str(s)`. It is also reachable through `map.rs:294` and `defaultCenter` (`bases.rs:286`).
      - A single note with frontmatter `location: Gdańsk` (or `lokalizacja: Gdańsk`, `a😀…`) crashes the whole view.
    - **Duplicate rows.** In `src/bases.rs:723-742` every list item is keyed by `group_key_of(item)`, which ignores case and diacritics, and `groups[g].members.push(i)` runs with no de-duplication.
      - `kategoria: [Pilne, pilne]` with `groupBy: kategoria` gives `members == [i, i]`.
      - The note then shows as two cards in one group, and that group's summaries count it twice.
    - **Order-dependent group.** At `bases.rs:724-727` an empty list falls back to `vec![v]` and its key is `""`, the same key the Null "No value" group uses. If the empty-list note comes first, the group's `value` is a `List`, so it gets a different label and sort position (`:747-756`).
  - **Done when:**
    - `parse_coordinates_str` never panics on any string. `"Gdańsk"` gives `None`; `"geo:52.1,21.0"` still parses.
    - A note appears at most once per group.
    - Null and empty-list values always form one "No value" group, placed last whatever the note order.
  - **Tests:**
    - Regression tests first: a Bases table over a note with `lokalizacja: Gdańsk` returns `Ok`; `[a, a]` and `[Pilne, pilne]` give one row per group; empty-list + null in both orders give one "No value" group.
    - Proptest: `parse_coordinates_str("\\PC{0,20}")` never panics.
    - Fixed cases: `"aąą"`, `"a😀"`, `"geo:"`, `"["`, `"ń52.1, 21"`, `"52,1 N 21,0 E"`.
    - `cargo test -p brulion-views`

- **[P0-BUG] Stop a non-ASCII `Authorization` header from aborting the remote MCP server** *(proposed by audit-4-rust-cli-acp-plugins, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-cli-serve/`
  - **Problem:** `rust/crates/brulion-cli-serve/src/authserver.rs:1527-1528`:
    `let auth = request.headers.value("Authorization"); let basic = auth.len() >= 6 && auth[..6].eq_ignore_ascii_case("Basic ");`
    slices a `String` at byte 6 without checking for a char boundary. The HTTP parser lets obs-text bytes (0x80–0xFF) into header values (`http.rs:39-43` `is_field_value`). `Headers::value` (`http.rs:125-127`) decodes them with `brulion_qt::from_utf8`, which keeps valid UTF-8 and turns invalid bytes into 3-byte U+FFFD. Both make byte 6 fall inside a character. Two concrete inputs: `Authorization: Basąą…` ("Bas" + "ą" at 3..5 + "ą" at 5..7) and the raw bytes `Ba\xff\xff`, which decode to "Ba" + U+FFFD at 2..5 + U+FFFD at 5..8. Either one makes `&auth[..6]` panic. `authenticate_client` runs **before any authentication** from `POST /token` (`authserver.rs:1609`) and `POST /revoke` (`authserver.rs:1948`). The only preconditions are an `application/x-www-form-urlencoded` body such as `grant_type=x`. `rust/Cargo.toml:182,185` sets `panic = "abort"` in both release and dev, so one unauthenticated request ends the whole `brulion-cli mcp serve` process for every client: a remote DoS.
  - **Done when:** the scheme check is boundary-safe (for example `auth.as_bytes().get(..6).is_some_and(|b| b.eq_ignore_ascii_case(b"Basic "))`, then slicing `&auth[6..]` only after that ASCII match). Such a request gets an OAuth `invalid_client`/`invalid_request` JSON answer instead of a panic. No other `[..N]` slice of a header-derived `String` is left in `authserver.rs` or `mcpremote.rs`.
  - **Tests:** first, a failing regression in `rust/crates/brulion-cli-serve/tests/http_and_oauth.rs` that sends `POST /token` and `POST /revoke` with `Authorization: Basąą` (UTF-8) and with raw `Ba\xff\xff\xff` through the real `http::Server` → `AuthServer` path and asserts a 400/401 response. Then a proptest in `tests/props.rs`: an arbitrary `Vec<u8>` header value (0x20–0xFF) on `Authorization` for `/token`, `/revoke`, `/mcp` and `/authorize` never panics. Command: `(cd rust && cargo test -p brulion-cli-serve --test http_and_oauth --test props)`.

- **[P0-BUG] Keep keychain sentinels when the keychain cannot be read, so a save never deletes stored secrets** *(proposed by audit-5-tauri-android-wasm, 2026-12-16)*
  - **Scope:** `src-tauri/src/keychain.rs` (plus the `resolve_secret` call sites in `src-tauri/src/paths.rs` only if the signature changes)
  - **Problem:** `resolve_secret` (`src-tauri/src/keychain.rs:231-248`) clears the value (`value.clear()`, line 246) whenever `load_secret_raw` returns `None`. It does not tell "the entry does not exist" apart from "the backend is unavailable or failed". Examples of the second case: `linux_secret_load` (`:345-360`) returns `None` on any non-zero `secret-tool` exit (keyring locked, unlock prompt cancelled, D-Bus timeout), and `FileFallback` (`:272-273`) always returns `None`. When the app starts once without `DBUS_SESSION_BUS_ADDRESS` (from ssh, a systemd unit, `sudo -u`), `probe_os_backend` (`:123-131`) picks `FileFallback`. `load_vault_state_from` (`paths.rs:1711-1717`) then resolves `sync.password`, `sync.e2e_passphrase` and `ai.api_key` to `""`. The startup auto-open of the last vault goes through `after_rpc_success` "vault.open", then `persist_state()` (`backend.rs:1116`) and `save_vault_state` (`paths.rs:1824-1829`). There `offload_secret` with an empty value (`keychain.rs:210-216`) deletes the keychain entry (or, under `FileFallback`, writes `""` over the sentinel). The secrets are gone for good. If the E2E sync passphrase is lost, the encrypted remote data cannot be decrypted. Integration secrets (`paths.rs:1873-1883`, `:1985`) are affected the same way.
  - **Done when:** A failed or unavailable keychain read leaves `KEYCHAIN_SENTINEL` in memory (marked "unresolved") instead of `""`. `offload_secret` never deletes and never overwrites the sentinel for a value that was never resolved. Only an explicit user clear (an empty value that was resolved before) deletes the entry. The UI or log reports "keychain unavailable", not an empty password.
  - **Tests:** First a failing regression test in `keychain.rs` `mod tests`, using `test_backend_override` (`:97`): store `sync.password` and `sync.e2e_passphrase` with `Memory` through `save_vault_state`; switch the override to `FileFallback`; run `load_vault_state` then `save_vault_state` (as a vault.open does); switch back to `Memory`; check that `load_vault_state` still returns both secrets. Add a second test where a load fails with the entry missing on a working backend (the value may clear). Command: `(cd src-tauri && cargo test --locked keychain)`.

- **[P1-BUG] Bound `:normal`/`@:` recursion and fix Vim-divergent visual text objects, `:&&`, auto-indent and PUA keys** *(proposed by audit-1-rust-core, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-vim/`
  - **Problem:**
    - **Stack overflow (I confirmed the call chain; the frame-count estimate is from tracing).**
      - Typing `:normal @:<CR>` loops: `run_macro(':')` (`src/macros.rs:62-75`) → `run_ex_command(last_command)` → `normal_command` (`src/excommand.rs`) → `run_keys_now` (`src/macros.rs:~93-108`) → `run_macro(':')` again.
      - There is no nesting counter, and the key budget falls only about 2 keys per level, so the recursion runs far past Rust's stack. The guard at `excommand.rs:893` (`in_global`) covers only `:g`.
      - A register holding `:normal @a<CR>` followed by `@a` overflows the same way.
      - This aborts the Tauri process, and the WASM build has an even smaller stack. Vim stops with E192 instead.
    - **Visual text objects don't grow (`src/engine.rs:2322-2330`).** The visual branch sets `visual_anchor = r.from`, and `text_object` ignores the existing selection for `w W p`, quotes and brackets.
      - `one two three` with keys `vawawd` gives `one three`; Vim gives `three`.
      - `f((a))` with keys `va(a(d` gives `f()`; Vim gives `f`.
    - **`:&&` drops flags.** `excommand.rs:752-753` calls `self.substitute(first, last, "")` and no flags of the last `:s` are stored. `a a` with keys `:s/a/b/g<CR>u:&&<CR>` gives `b a`; Vim gives `b b`.
    - **Leftover auto-indent.** `finish_insert` (`engine.rs:~1481-1557`) never strips auto-indent. `    foo` with keys `o<Esc>` leaves `    foo\n    `, while the oracle sets `autoindent` and Vim leaves an empty line.
    - **Private-use glyphs treated as keys.** `src/keys.rs:244` `is_special` matches U+E000–U+E0FF, while the special keys use only E001–E009. Nerd Font/Powerline glyphs (U+E0B0) are dropped in `R`, `/` and `f`, and U+E004 typed in normal mode acts as `j`.
    - **Quadratic insert count.** `engine.rs:1505-1512` calls `b.replace` once per copy, so `99999ihello<Esc>` takes count² time.
  - **Done when:**
    - `:normal @:` and the register self-call stop with a recursion-limit message and no crash.
    - `vawaw`, `va(a(`, `vipip` and `vi"i"` grow the selection as Vim does.
    - `:&&` reuses the last flags.
    - `o<Esc>`, `O<Esc>` and `cc<Esc>` leave no whitespace-only line.
    - `is_special` is limited to E001–E009.
    - A counted insert is a single `replace`.
  - **Tests:**
    - Add the rows above to `tests/rows/keys.rs`, checked against `scripts/vim-oracle.py`.
    - Recursion tests that must finish: `:normal @:`, `qa:normal @a<CR>q@a`, `:g/./normal @:`.
    - Polish visual-growth row: `zażółć gęślą (jaźń (ąę))`.
    - PUA rows with U+E0B0 for `R`, `r`, `f`, `/` and `:s`.
    - Proptest: after every key over `ż😀e\u{301}👩‍💻x` the caret column is a character boundary.
    - Timing test: `99999ihello<Esc>` on `TextBuffer` finishes in under 1 s.
    - `cargo test -p brulion-vim`

- **[P1-BUG] Stop interval schedules re-firing every tick in the autumn DST hour, and catch-up runs firing twice** *(proposed by audit-1-rust-core, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-schedule/`
  - **Problem:**
    - **Re-firing in the repeated hour.** `next_run`, `src/lib.rs:446-451`, rebuilds the instant from a wall-clock `last_run` that has no offset: `Now::new(after.date.to_datetime(from_time), zone)`. That resolves to the earlier copy of a repeated time.
      - Europe/Warsaw, 2026-10-25, "co godzinę": it runs at 02:10 CEST and stores "02:10".
      - The next run is 02:10 CEST + 60 min = 02:10 CET, which also reads "02:10".
      - `is_due` compares wall-clock times, so at 02:11 the run is due again. Every later run stores the current minute, and this repeats each tick until about 03:00 CET.
      - Each extra run starts another AI conversation. The existing DST test (around line 576) only covers "co 3 godziny" from 01:00.
    - **Double run after a catch-up.** `matches`, `src/lib.rs:259-270`, ignores interval and anchor: `Freq::Week => !r.weekdays_only || workday` (no weekdays set), `Freq::Year => true`, and `Freq::Day` ignores the interval.
      - `next_run` (`:454-456`) returns today at the rule's time whenever `matches(...) && *time > from_time`.
      - "co tydzień o 9": the app catches up on Friday at 07:00, then runs again at Friday 09:00.
      - "co roku o 9": after a late catch-up the series drifts to the catch-up day for good, because only monthly rules are `anchored()` (`:251`).
      - "co 2 dni o 9" gets a second run on the catch-up day too.
  - **Done when:**
    - Across 01:00–04:00 on 2026-10-25 (Warsaw), an N-minute interval runs elapsed÷N times (±1).
    - A run after a catch-up never falls on the same day unless the series really has a run that day.
    - Yearly, weekly and n-daily series keep their anchor day.
  - **Tests:**
    - Regression test: a minute-by-minute `is_due`/`next_run` simulation for intervals {15, 30, 60} with `last_run` at 02:05, 02:50 and 02:59 on 2026-10-25.
    - Catch-up matrix: "co tydzień o 9", "co 2 dni o 9", "co roku o 9", "co 2 tygodnie w poniedziałek o 9", "w dni robocze o 8", each caught up at 07:00 on a day outside the series.
    - Proptest: successive `next_run` values strictly increase in real time.
    - `cargo test -p brulion-schedule`

- **[P1-BUG] Block-property and logbook edits must skip fenced code and comment lines (silent data loss)** *(proposed by audit-1-rust-core, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-markdown/`
  - **Problem:**
    - **Properties.** `set_block_property` (`src/blockprops.rs:177-192`) calls `match_property(l.text)` on every raw own line of the block. The parser only reads properties from `LineClass::Text` lines (`parse.rs:945`); fence and code lines are `LineClass::Code` (`parse.rs:362`).
      - Input: `"- item\n  ```\n  k:: old\n  ```\n"` with `line=0`, `own_end_line=3`, `key="k"`.
      - With `value=""` the code line is deleted. With `value="new"` it is rewritten, even though the parser reports no `k` property.
      - `block_property_text` (`:248`) returns `"old"`.
      - `%% k:: v %%` comment lines are affected the same way.
      - Callers that reach this: `brulion-views/src/edits.rs:304` and the extension host.
    - **Logbook.** `drawer_place` (`src/logbook.rs:676-690`) runs `is_logbook_start` and `is_drawer_end_line` on code lines too. For `"- [ ] t\n  ```\n  :LOGBOOK:\n  :END:\n  ```\n"`, `start_task_clock` writes `CLOCK:` inside the code block.
    - **Rename gap (lower confidence).** `rename_links` (`src/rename.rs:653-683`) does not check the new name with `is_wiki_target` the way `retarget_links` does. Renaming to `A#B` writes `[[A#B]]`, which now means a heading.
  - **Done when:**
    - Property and logbook edits treat exactly the lines the parser treats as text.
    - Fenced, code and comment lines stay byte-identical.
    - Properties get inserted after line 0 instead.
  - **Tests:**
    - Regression tests first: both inputs above, with backtick and `~~~` fences and with a CRLF variant.
    - Edge cases: removing a property on the last line or before a lone `\r`, duplicate keys, a BOM or tab indent, and Polish keys and values (`źródło:: łąka`).
    - Proptest: for random blocks, `block_property_text` agrees with what `parse_note` reads, and every byte outside the edited line survives.
    - `cargo test -p brulion-markdown`

- **[P1-BUG] Apply the scene size limit and safe ids/titles to extended Mermaid types** *(proposed by audit-1-rust-core, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-diagram/`
  - **Problem:**
    - **No size limit.** `MAX_SCENE_EXTENT` is checked only in `common.rs:1187`. `render_extended` sends gantt, timeline, gitGraph, journey, quadrantChart, xychart-beta and kanban through `ok_scene` (`src/extended.rs:205`), skipping that check.
      - `"gitGraph\n" + "commit\n"×2000` (about 14 KB) gives a width of about 152,000 px, sent to the WebView. `MAX_LABEL_LENGTH` is not applied either.
      - `ok_scene` also reports `Kind::Flowchart` for every type (`:207`).
    - **Front-matter title breaks the generated source.** The title is put in unescaped with `format!("---\ntitle: {title}\n---\n")` (`extended.rs:291`, and likewise around `398/486/566`). `clean_label` has already turned `<br>` into `\n`.
      - `title: A<br>---<br>B` closes the front matter early and gives `UnknownType`.
      - `&amp;lt;` gets decoded twice.
    - **Reserved words as ids.** `safe_id` (`extended.rs:21`) keeps ASCII words as they are, so state/ER/class names that are flowchart keywords are misread.
      - `click --> Loading` loses its edge (`flowchart.rs:534`).
      - `subgraph --> B` opens a block that is never closed and gives `UnclosedBlock`.
      - `direction ||--o{ B : x` gives a `Syntax` error.
    - **Mindmap labels mangled.** `trim_start_matches("root")` (`extended.rs:543`) turns `rooted idea` into `ed idea`, `A[Square]` shows as `A[Square`, and `::icon(...)` lines become nodes.
    - **Recognised but never drawn.** `classDiagram-v2` and `xychart` are listed in `OTHERS` (`common.rs:1073`), but the `match` at `extended.rs:1409-1422` has no arm for them, so they come out "Unsupported".
    - **NaN point.** A quadrant point `[nan, 0.5]` is drawn at (0, 0): `clamp` keeps NaN (`:1051`).
  - **Done when:**
    - Every extended type returns `TooLarge` beyond the limit and reports its real `Kind`.
    - Titles containing `<br>`, `---` or entities render exactly as written.
    - Keyword names keep their edges.
    - Mindmap labels match Mermaid.
    - `classDiagram-v2` and `xychart` render.
    - NaN points are dropped.
  - **Tests:**
    - Regression tests first, one per bug above.
    - Extend `src/tests/props.rs` to call `render_extended` for all 14 types with hostile labels and titles (`<>&"'`, `</text><script>`, `]]>`, `<br>`, `#quot;`, `&amp;lt;`, `ąćęłńóśźż`, ZWJ emoji, RTL text). Assert well-formed SVG, no `<script`, `on…=`, `href` or `foreignObject`, a size within `MAX_SCENE_EXTENT` or `TooLarge`, finite coordinates, and a time bound.
    - Keyword-id matrix over {`end`, `click`, `style`, `class`, `classDef`, `linkStyle`, `subgraph`, `direction`}.
    - `cargo test -p brulion-diagram`

- **[P1-BUG] Remove exponential backtracking in Qt-format date parsing (`M`/`d` tokens)** *(proposed by audit-1-rust-core, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-dates/`
  - **Problem:**
    - **Backtracking.** At `src/qt_format.rs:359`, `Token::Month1 | Token::Day1 => [2, 1].into_iter().find_map(...)` tries 2 digits, then 1, and recurses. With variable-width tokens next to fixed-width digit tokens and no literal between them, the search branches twice per token.
      - A format of `"Myyyy"` repeated 40 times reads a name where every month is one digit: the only correct path is tried last, after about 2^40 others.
      - Formats come from the synced notebook config, and there is no length cap.
    - **Inconsistent recurrence (high confidence on the mismatch).** `next_occurrence` (`src/recurrence.rs:968-973`, `safe_step(&r, base, context_of(base))`) takes the target day from the current date. `occurrences_between` (`:983-998`) keeps the anchor's day.
      - Monthly from Jan 31: the calendar shows Feb 28 → Mar 31, but completing the task gives Feb 28 → Mar 28.
      - Yearly from 2028-02-29: completion stays on Feb 28 for good, while the calendar shows 2032-02-29.
  - **Done when:**
    - Parsing is polynomial: memoise on (position, token index) or cap variable tokens.
    - The adversarial formats return within 100 ms.
    - Iterating `next_occurrence` matches `occurrences_between` for month-end and Feb 29 anchors, or the difference is fixed and pinned by a test.
  - **Tests:**
    - Timing tests: `"Myyyy"`×40, `"dMdM…"`, `"MMdyyyy"`×20 each under 100 ms.
    - Proptest over rules × anchors on the 29th–31st and Feb 29 × intervals 1–13, comparing `next_occurrence` iteration with `occurrences_between`.
    - Polish month names (`"31 stycznia"`, `"29 lutego 2028"`).
    - `cargo test -p brulion-dates`

- **[P1-BUG] Remove exponential backtracking in periodic weekly-name matching** *(proposed by audit-1-rust-core, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-periodic/`
  - **Problem:**
    - `match_week` (`src/lib.rs`, the `Token::Week1` arm near line 268) tries `[2, 1]` digit widths recursively, the same pattern as the `brulion-dates` item above.
    - `usable_format` and `is_usable_format` (`:462`, `:510`) run on every path in `periodic_note_from_path`, with no length cap on the user or synced format.
    - So a weekly format like `"wyyyy"` repeated 40 times hangs indexing.
  - **Done when:** Matching is memoised or capped, and adversarial formats return within 100 ms with unchanged results on valid formats.
  - **Tests:**
    - Timing tests: `"wyyyy"`×40 and `"wwyyyy"`×20 checked against the name for 2027-01-04 (week 1).
    - ISO week-edge cases: 2026-12-28 through 2027-01-03, and week 53 in 2026.
    - Polish period names.
    - Proptest: `date_from_name(name_for(d, fmt), fmt) == d` for random dates and valid formats.
    - `cargo test -p brulion-periodic`

- **[P1-BUG] Stop the app-lock PIN throttle from being bypassed by setting the clock back** *(proposed by audit-2-rust-storage-sync, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-applock/`
  - **Problem:** `rust/crates/brulion-applock/src/lib.rs:212-215`, `attempt_allowed()` returns `at == 0 || wall_now >= at || wall_now < self.attempts.last_failure`. Any wall-clock time earlier than the last failure is allowed at once, and `failed_attempt()` (`lib.rs:204`) then stores that earlier time as the new `last_failure`. Scenario: after 5 wrong PINs the app asks for a 30 s wait (`retry_delay_ms`, `lib.rs:76`). Someone holding the unlocked phone or desktop moves the system clock back 1 minute before each guess, so every guess is allowed and the 30 s → 15 min backoff never applies. A 4-digit PIN (`is_valid_pin`) can then be found in at most 10,000 guesses. The behaviour is deliberate ("no lock-out for good") and pinned by `tests/applock.rs:184-185`. But the lock-out is never "for good" anyway, because the longest wait is 15 minutes. Callers: `brulion-app-shell/src/security.rs:319,377,445,725` and `brulion-app-settings/src/applock.rs:323,446`.
  - **Done when:** When the clock is set back, the wait starts again from the new time, so the user waits at most the current step's delay. A clock set back never allows an attempt sooner than `retry_delay_ms(failures)` from when it was noticed. For example, add `LockState::observe_wall_clock(wall_now)`, which sets `last_failure = wall_now` when `wall_now < last_failure`, and call it from the app-shell before `attempt_allowed`. `Attempts` stays saved across restarts. The doc comments are updated.
  - **Tests:** First change `tests/applock.rs:185` so `again.attempt_allowed(t0 - MINUTE)` must be false after `observe_wall_clock(t0 - MINUTE)`, and see it fail. Then add: allowed again at `t0 - MINUTE + 30_000`; repeated clock-backs never give more than one attempt per delay; a proptest over any sequence of wall times (monotonic or not) checks that the number of attempts allowed in a window of length `W` is bounded by the backoff schedule. Run `cargo test -p brulion-applock` and `cargo test -p brulion-app-shell`, since security.rs is the caller.

- **[P1-BUG] Purge plaintext History snapshots when `encryption.encryptNote` encrypts a note** *(proposed by audit-3-rust-app-shell, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-app-shell/` — `shell.rs` `encryption_encrypt_note` only (no wire change).
  - **Problem:** `shell.rs:8208` `encryption_encrypt_note` writes `<stem>.mdenc` and calls `open.vault.remove_permanently(&norm, …)` (`shell.rs:8251`), but never calls `History::remove(&norm)` (`brulion-vault/src/history.rs:484`). No code outside `history.rs` ever calls `History::remove`. Every earlier `write_text` of the plaintext note took a snapshot (`brulion-vault/src/vault.rs:1490-1499` → `snapshot_cached`). `build_history_list` (`lifecycle.rs:171-201`) returns entries even when the page no longer exists (`!vault.exists && entries.is_empty()` is the only not-found case). So `page.write {pageId:"Sekret.md", content:"PIN 1234"}` → `page.write …"PIN 5678"` → `encryption.encryptNote {pageId:"Sekret.md"}` → `history.list {pageId:"Sekret.md"}` lists the snapshots, and `history.read` returns "PIN 1234" in plaintext. The note's comments (`follow_comment_rename` is not called) also stay on the old `.md` path.
  - **Done when:** after a successful encryptNote, `history.list` for the old `.md` path is `not_found`/empty and no snapshot file under the device-state `history/` dir contains the plaintext. Comments follow to the `.mdenc` path or are deleted with the plaintext note (document which). `docs/SYNC-ENCRYPTION.md` says what happens to local history on encryption.
  - **Tests:** a failing shell test on `MemFs` with a device-state dir: write the note twice, encrypt it, assert `history.list`/`history.read` expose no plaintext and grep the MemFs history files for the secret. Polish content (`zażółć`). `cargo test -p brulion-app-shell encrypt_note`.

- **[P1-BUG] Refuse or decrypt-aware-handle `page.merge` on `.mdenc` notes; clean up favourites and tabs of the merged-away source** *(proposed by audit-3-rust-app-shell, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-app-shell/` — `obsidian_features.rs` `merge_pages_in_vault` and the `"page.merge"` arm of `shell.rs` (no wire change).
  - **Problem:** `merge_pages_in_vault` (`obsidian_features.rs:1147-1281`) has no `is_encrypted_note_path` guard, unlike `pages.bulkAction` (`shell.rs:3792`) and `page.saveAttachment` (`obsidian_features.rs:1928`). It `read_text`s raw ciphertext JSON, appends `"\n## <title>\n\n<body>"` and `write_text`s the target (`:1268`). `page.merge {sourcePageId:"Inbox.md", targetPageId:"Sekret.mdenc"}` therefore turns `Sekret.mdenc` into invalid meld JSON: the note can no longer be unlocked. A `.mdenc` source pastes its ciphertext into a plain note and is trashed. The shell arm (`shell.rs:3226-3250`) also only drops `sessions` when the source is deleted. It neither removes `open.favorites`/`save_favorite` nor removes or retargets tabs, unlike `page_delete` (`shell.rs:5298-5320`) and `cleanup_trash` (`shell.rs:8966-8985`). The trashed source stays a favourite and an open tab.
  - **Done when:** merging into or from a `.mdenc` page returns `invalid_params` (or works on decrypted text with an unlocked key and re-encrypts) and never leaves the target unreadable. After a merge that deletes the source, `bookmarks`/favourites and `tabs.state` no longer reference it, and its tab moves to the target.
  - **Tests:** failing tests first: (1) merge into `.mdenc` → error, target bytes unchanged; (2) favourite plus open tab on the source → merge → `tabs.state`/favourites show the target only. Polish titles. `cargo test -p brulion-app-shell page_merge`.

- **[P1-BUG] Make `StdStateFs::write_private_atomic` safe for notebook and project files (symlinked or clobbered `.new` temp file, forced 0600 drops `+x`)** *(proposed by audit-4-rust-cli-acp-plugins, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-cli-serve/`
  - **Problem:** `rust/crates/brulion-cli-serve/src/host.rs:81-112` writes through the fixed, predictable temp path `format!("{path}.new")` (line 88). It opens that path with `OpenOptions::write(true).create(true).truncate(true)` (lines 90-97), which has no `O_EXCL` or `O_NOFOLLOW`, then renames it over the target. After that it always runs `set_permissions(target, 0o600)` (lines 107-111). The same function serves remote ACP writes to notebook notes (`acp/host.rs:1218` via `FsNotebook::write`, reached from `write_file` at `acp/host.rs:7376-7400`) and to **project files** (`acp/host.rs:7515`, `write_code_file`). Neither `notebook_path` (`acp/host.rs:7286-7336`) nor `code_file_path_with` (`acp/host.rs:845-899`) validates the `.new` sibling. Three failures follow:
    (a) **Data loss:** a project holding `config` and a user file `config.new`. An agent's `fs/write_text_file` of `config` truncates `config.new`, overwrites it and then renames it away, so the user's `config.new` is gone.
    (b) **Symlink escape:** a synced or cloned tree holding a symlink `note.md.new -> ~/.bashrc`. Writing `note.md` truncates and overwrites `~/.bashrc` through that link, outside the notebook or project root that the path checks were meant to enforce.
    (c) **Mode loss:** a remote agent editing `scripts/build.sh` (0755) leaves it at 0600: not executable and not group/world-readable.
  - **Done when:** the temp file gets a unique random name in the target's directory and is created with `create_new(true)` (`O_EXCL`), plus `O_NOFOLLOW` on unix. An existing target keeps its permission bits; 0600 applies only to private state files (the OAuth store, `acp` state, devices) through a separate method or flag. Notebook and code writes no longer touch any `<path>.new` file.
  - **Tests:** first, failing tests on a `tempfile::TempDir` in a new `rust/crates/brulion-cli-serve/tests/state_fs.rs`: (1) an existing `x.new` keeps its bytes after `write_private_atomic("x")`; (2) on unix, a symlink `x.new -> outside/secret` leaves `outside/secret` unchanged; (3) on unix, a 0755 target stays 0755 after a code-file write (the ACP `write_code_file` path, driven as in `tests/acp_host.rs`); (4) state files are still 0600. Also a Polish name `zażółć.md`. Command: `(cd rust && cargo test -p brulion-cli-serve --test state_fs --test acp_host)`.

- **[P1-BUG] Re-read the system time zone in the desktop reminder scheduler** *(proposed by audit-5-tauri-android-wasm, 2026-12-16)*
  - **Scope:** `src-tauri/src/reminders.rs`
  - **Problem:** The reminder thread reads the zone once: `let tz = TimeZone::system();` (`src-tauri/src/reminders.rs:1525`). It moves that value into the clock closure (`:1526-1528`), into `ReminderEngine::new` (scheduler and `self.tz`, `:394-423`), and into the CalDAV source (`:470-481`). Nothing rebuilds them later: `SyncNow`, `tick` and `next_wake_delay` reuse the frozen value. Example: a laptop with automatic time zone travels from Europe/Warsaw to Europe/London with the app running. `- [ ] Call @remind(09:00)` fires at 08:00 London time. The same happens across a manual zone change. This breaks the "reminders are local wall-clock time" convention. Android already handles `ACTION_TIMEZONE_CHANGED` (`AlarmScheduler.rearmFromStore`). Desktop does not.
  - **Done when:** On each tick or heartbeat, the engine compares `TimeZone::system()` with the zone it has (IANA name or offset rules). On a change it swaps the zone in the clock, the scheduler and the CalDAV source, then does a full `refresh`, so pending reminders keep their local wall-clock time. The swap is visible in `RemindersStatusDto`, or at least logged.
  - **Tests:** Make the zone injectable as `Arc<dyn Fn() -> TimeZone>`, as the clock already is. Failing test: engine set to `Europe/Warsaw` with a reminder at 09:00 local; switch the provider to `Europe/London`; tick. The next fire must be 09:00 London (assert via `status().upcoming` or `next_fire_time()`). Add a case across a DST date (2026-10-25). Command: `(cd src-tauri && cargo test --locked reminders)`.

- **[P1-BUG] Keep draining ACP agent stderr after non-UTF-8 output** *(proposed by audit-5-tauri-android-wasm, 2026-12-16)*
  - **Scope:** `src-tauri/src/acp_agents.rs` (the two stderr reader threads)
  - **Problem:** Both stderr readers do `for line in BufReader::new(stderr).lines().map_while(Result::ok)` (`src-tauri/src/acp_agents.rs:3107-3112` and `:4649-4654`). On the first line that is not valid UTF-8, `lines()` returns `Err(InvalidData)`, `map_while` ends the loop, and nobody reads the pipe again. Example: an agent CLI prints a Latin-1 or Windows-codepage message or a binary progress byte to stderr, keeps logging, the 64 KiB stderr pipe fills, and the agent blocks in `write(2)`. The session then freezes on "running" with no error. (stdout is read as raw bytes at `:3078-3101`, so only stderr is affected.)
  - **Done when:** Both readers use one helper that reads raw lines (`read_until(b'\n')` with a per-line cap, e.g. 64 KiB) and decodes with `String::from_utf8_lossy`. The helper keeps draining to EOF even after the session receiver is gone (it drops lines instead of breaking).
  - **Tests:** Unit test of the helper on a `Cursor` holding `b"ok\n\xff\xfe bad\nafter\n"`: it yields three lines, with the second lossily decoded. Integration test (Unix): spawn `sh -c 'printf "\377\n"; head -c 200000 /dev/zero | tr "\0" x >&2; echo done'` through the helper and check that the child exits within a timeout. Command: `(cd src-tauri && cargo test --locked acp_agents)`.

- **[P1-BUG] Drop stale `search.query` and `tasks.list` responses** *(proposed by audit-6-web-core-editor, 2026-12-16)*
  - **Scope:** `web/src/store/appStore.ts` (`runSearch`, `loadTasks`, `toggleTask`)
  - **Problem:**
    - **Search:** `runSearch` (`appStore.ts:4631-4652`) writes `searchQuery` at once, then awaits `search.query` and calls `set({ searchResults: res.results, … })` (`:4647-4651`). Nothing checks that this answer belongs to the latest query. `SearchView.handleQueryChange` (`views/SearchView.tsx:481-483`) calls it on every keystroke without debounce. Typing `ab`→`abc` (hybrid/semantic answers take uneven time) or clearing the field (`''` sets `[]` at `:4636-4638`) lets the older, slower answer land last. The field then shows `abc` (or nothing) with the results of `ab`.
    - **Tasks:** `loadTasks` (`:4377-4404`) bumps `tasksLoadSeq` (`:4393`) only to cancel *other* loaders and never checks its own answer. It also writes `taskFilter`/`taskListParams` only after the await (`:4395-4397`). Fast filter clicks in `TasksView.applyFilterPatch` (`views/TasksView.tsx:247-255`) can leave the "Today" filter selected while showing the "All" sections.
    - `toggleTask` (`:4406+`) re-lists with `taskListParams` captured before its await, so it can clobber a newer filter.
  - **Done when:** Only the answer to the latest `runSearch` or `loadTasks` call is applied, and a cleared query stays cleared. `taskFilter`, `taskListParams` and the task sections always describe the same request. `toggleTask` re-reads the params after its awaits.
  - **Tests:** In a new `store/appStoreStaleResponses.test.ts`, write regression tests with a deferred mock transport that resolves `search.query`/`tasks.list` out of order:
    - `runSearch('ab')`, `runSearch('abc')`, resolve `abc` then `ab` → results are `abc`'s.
    - `runSearch('a')`, `runSearch('')`, resolve `a` → results stay `[]`.
    - Same pattern for `loadTasks('today')` / `loadTasks('all')`.
    - Show they fail on the current code, then run `npm --prefix web run check`.

- **[P1-BUG] Don't let `savePageContent` or `openPage({line})` overwrite a newer navigation** *(proposed by audit-6-web-core-editor, 2026-12-16)*
  - **Scope:** `web/src/store/appStore.ts` (`savePageContent`, `openPage`)
  - **Problem:**
    - **Save:** `savePageContent` (`appStore.ts:4116-4169`) decides `isMain` right after `page.write` (`:4120`). It then awaits five RPCs (`:4122-4128`) and calls `set({ activePage: updated, activePageId: updated.id, … })` (`:4129-4131`) with no `navSeq` or `activePageId` check after that await. Callers include `PropertiesModal.tsx:140`, `TemplatePickerModal.tsx:144`, `ChatSidePane.tsx:191` and `QuickCaptureWindow.tsx:288`. Scenario: rename a property on page A, then click page B in the sidebar. `navigate` (seq-guarded) shows B, then A's late `set` puts page A back into `activePage`/`activePageId` while the active tab still says B. The next outliner edits go to A under B's tab.
    - **Jump line:** `openPage` with `options.line` (`:3717-3721`) sets `pendingJumpLine` with `get().activePage?.id || pageId` even when its `navigate` was superseded (`navigate` returns early on `navSeq !== myNavSeq`). Click a search hit at line 120, then quickly another page: the *other* page jumps to line 120.
  - **Done when:**
    - `savePageContent` only updates `activePage*` when the saved page is still the active page after every await (it compares `get().activePageId` and a captured `navSeq`). Otherwise it only patches `splitPage`/`stackedPages`.
    - `openPage` sets `pendingJumpLine` only if its own navigation won.
  - **Tests:** Regression tests with deferred `page.backlinks`/`page.outline` answers:
    - `savePageContent(A)`, then `openPage(B)`, then resolve A's follow-ups → `activePage.id === B`.
    - `openPage(A, {line: 120})`, then `openPage(B)`, resolve out of order → `pendingJumpLine` is `null` or points at A.
    - Then `npm --prefix web run check`.

- **[P1-BUG] Drawing board: theme change wipes unsaved strokes; reopened image backdrops vanish** *(proposed by audit-6-web-core-editor, 2026-12-16)*
  - **Scope:** `web/src/shell/DrawingBoardModal.tsx`
  - **Problem:**
    - **Reset on theme change:** The "on open" reset effect (`DrawingBoardModal.tsx:447-499`) depends on `[open, activeDrawingPath, insertTargetPageId, dark, readDrawing]` (`:499`). Whenever `dark` changes while the modal is open, it calls `setDirty(false)` (`:456`) and `setHistory([[]])` (`:496`), or re-reads the file from disk (`:463-486`). `dark` changes when the OS colour scheme flips under `themeMode: 'system'` (`store/appStore.ts:2775-2777`), or on a synced `theme.changed` event (`:2620+`). The unsaved drawing is wiped, and with `dirty` false there is no "unsaved" warning.
    - **Racing reads:** `readDrawing(...).then` (`:463`) has no cancellation, so a slow read of the previous path can overwrite `history` after the path changes.
    - **Image backdrop lost:** For a saved image backdrop, `url: ''` is stored (`:472-480`), and only PDFs are ever resolved (`:502-522`). The canvas renders a backdrop only if `backdrop.url` is set (`:1418`), so a reopened drawing loses its image backdrop.
  - **Done when:** The reset runs only on an open transition or a path change, keyed on a ref and not on `dark`. Async scene reads are cancelled on change or close. An image backdrop's URL is resolved on load, for example from the `attachments.list` `previewUrl` (`:439-445`) or `resolveAssetUrl`.
  - **Tests:** Component tests:
    - Draw a stroke, flip `useAppStore.setState({ dark: !dark })` → the stroke and the dirty marker remain.
    - Switch `activeDrawingPath` A→B with A's `readDrawing` resolving last → B's elements are shown.
    - Load a scene with `backdropPath: 'img.png'` → `<image href>` is rendered.
    - Then `npm --prefix web run check`.

- **[P1-BUG] QR scan cannot rebuild a multi-part note produced by Brulion itself** *(proposed by audit-6-web-core-editor, 2026-12-16)*
  - **Scope:** `web/src/shell/PageQrModal.tsx` (+ a test beside it)
  - **Problem:**
    - **No headers to parse:** Brulion's own codes carry the bare text chunk with no header. `encode_payload_to_qr` encodes the output of `split_text` directly (`rust/crates/brulion-app-shell/src/io_bridge.rs:154-165`). The scanner only recognises `BRULION:id:i/n` or `[i/n]` headers (`PageQrModal.tsx:56-80`). Any other code becomes `{batchKey:'single', index:1, total:1}` (`:80`).
    - **Each scan overwrites the last:** The mismatch guard only applies when `scanTotal > 1` (`:321`), so every new code just replaces chunk 1. Scanning a note shown as 3 codes ends "complete" (`:443`) after the first one, and saving keeps only the last scanned part.
    - **Boundary whitespace dropped:** Each chunk is `trim()`med (`:57`, `:315`), but `split_text` deliberately cuts right after `\n` or a space (`brulion-qr/src/text.rs:176-198`). Lines or words are glued together when chunks are joined with `''` (`:446`).
    - **Test hides it:** The existing test (`views/IoPublishQrClipper.test.tsx:533-541`) uses a `[1/2]` header format that the generator never emits.
  - **Done when:** Headerless codes are collected in scan order. Repeats of the same payload are ignored, because the camera loop re-detects every 350 ms (`:390-399`). The user can tell the dialog that the last part was scanned, or sees a "N parts so far" count. Chunk bodies keep their boundary whitespace (only an empty check uses `trim`). The assembled text equals the original note byte for byte, including Polish diacritics.
  - **Tests:** Feed the modal the exact `parts` text produced for a multi-line Polish note (`'Zażółć gęślą jaźń\n…'`, cut after `\n`). Scan each part twice and check that the saved `receiveQrText({ text })` equals the original. Show the test failing first, then run `npm --prefix web run check`.

- **[P1-BUG] Drop stale page renders when PdfViewer switches files** *(proposed by audit-7-web-views, 2026-12-16)*
  - **Scope:** `web/src/views/m10a/pdf/PdfViewer.tsx`, new `web/src/views/m10a/pdf/PdfViewer.test.tsx`
  - **Problem:** `PdfTabView.tsx:240` and `PdfVisualPreview.tsx:110` render `<PdfViewer filePath=…>` without a `key`, so the component stays mounted when the file changes. The effect at `PdfViewer.tsx:502-506` clears `renderedPages`. But `loadPage` (`:516-550`) has no file or generation check after `await pdfRenderPage(filePath, …)` (`:528`): it writes `setRenderedPages({[pageNum]: res})`, `setDetectedTotalPages`, `setLiveOutline` and `setLocalAnnotations` from the old file. The loader effect (`:564-571`) skips pages that already have an entry in `renderedPages`, so the new file's page is never requested. Scenario: in the PDF tab, open `a.pdf` and pick `b.pdf` while page 1 of `a.pdf` is still rendering. `b.pdf` then shows page 1 of `a.pdf`, with `a.pdf`'s page count and outline. The same gap leaves old-zoom bitmaps after a zoom change (`renderedPages` is not cleared when `numericZoom` changes). In the canvas effect, `img.onload` (`:230-235`) has no cancellation, so a late image can paint over a newer one.
  - **Done when:** Results for an old `filePath` (or old zoom) are dropped. After a file switch the new file's pages always load. The test proves no bitmap, page count, outline or annotation from file A appears under file B.
  - **Tests:** Write a failing Vitest first: mock `isTauriRuntime` and `pdfRenderPage` (A is a deferred promise, B resolves at once), rerender with `filePath` B, resolve A, then assert B's render was called and A's data isn't shown. Add a zoom-change test. Run `npm --prefix web run check`.

- **[P1-BUG] Stop the scanner camera from staying on after closing or switching cameras** *(proposed by audit-7-web-views, 2026-12-16)*
  - **Scope:** `web/src/views/m10a/scan/ScanView.tsx`, new `web/src/views/m10a/scan/ScanView.test.tsx`
  - **Problem:** `startCamera` (`:251-284`) calls `stopCamera()` first, then waits on `enumerateDevices()` and `getUserMedia()`. After that it unconditionally sets `streamRef.current = stream` (`:267`) and `setCameraState('live')`. Nothing checks whether this call is still the current one. If the scan is closed (`open=false`), the cleanup at `:288-303` runs `stopCamera()` while the request is still pending. When the request resolves, the new stream is stored and never stopped, so the camera light stays on with the view closed (a privacy problem). A double tap on "switch camera" (`:946`, `facing` is a dependency of `startCamera`) starts two requests. The second one to finish overwrites `streamRef`, and the other stream's tracks leak.
  - **Done when:** A stream that resolves after a close, mode change or newer `startCamera` call has its tracks stopped at once and is never stored or attached to the `<video>`. Every track the component opens gets stopped.
  - **Tests:** Write failing Vitest first: mock `navigator.mediaDevices` with deferred `getUserMedia` and spy on `track.stop`. Test (a) close before resolve means `stop()` is called and the state isn't `live`. Test (b) two quick facing switches mean the first stream is stopped. Run `npm --prefix web run check`.

- **[P1-BUG] Serialise GymView set writes so concurrent edits don't overwrite each other** *(proposed by audit-7-web-views, 2026-12-16)*
  - **Scope:** `web/src/views/GymView.tsx`, new `web/src/views/GymView.persist.test.tsx`
  - **Problem:** `persistExerciseSets` (`:408-438`) is read-modify-write over the whole page: `page.read` (`:421`), change one line, then `savePageContent(ex.pageId, lines.join('\n'))` (`:430`). Per-exercise debounces (`schedulePersistSets`, `:442-452`) and immediate saves (`:467`, `:489`, `:619`, `:648`) can overlap for two exercises on the same workout page. Both read the old content, and the second write overwrites the first one's line. Scenario: tick a set as done in exercise 1, then within the read/write round-trip in exercise 2. Exercise 1's change is lost from the file.
    - `split(/\r?\n/)` (`:423`) followed by `join('\n')` rewrites a CRLF note as LF. That breaks the "preserve untouched bytes" rule in CLAUDE.md.
    - The unmount cleanup (`:391-396`) clears pending 350 ms timers without flushing them, so the last weight/reps edit is lost when the user leaves within 350 ms.
  - **Done when:**
    - Writes to the same `pageId` are queued, and each one re-reads the content inside the queue.
    - Line endings are preserved.
    - Pending debounced writes are flushed on unmount, not dropped.
  - **Tests:** Write failing Vitest first:
    - Two exercises on one page, with the `page.read`/`page.write` mock delayed; assert the final content has both edits.
    - A CRLF page keeps `\r\n`.
    - Unmount within 350 ms still calls `page.write`.
    - Run `npm --prefix web run check`.

- **[P1-BUG] Keep the Backups folder field from being overwritten while typing** *(proposed by audit-7-web-views, 2026-12-16)*
  - **Scope:** `web/src/views/BackupsView.tsx`, new `web/src/views/BackupsView.schedule.test.tsx`
  - **Problem:** The folder input (`:1071-1083`) saves `applySchedulePatch({folder: val})` 400 ms after each keystroke. `saveBackupsConfig` writes `set({backupsInfo: list})` (`store/appStore.ts:6494`). The effect at `:633-637` then copies `backupsInfo.folder` back into `folderDraft` and `keepDraft` whenever `backupsInfo` changes. Scenario: type `/home/u`, pause, keep typing `ser/Kopie`. The answer to the first save lands mid-typing and resets the field to `/home/u`. The next keystroke builds on that (`/home/ue…`) and the corrupted path is saved as the backup folder. Any `loadBackups()` or `createBackup()` does the same to an unsaved `keepDraft`. The unmount cleanup (`:664-670`) also drops a pending folder save.
  - **Done when:**
    - Draft fields are only updated from `backupsInfo` when the field isn't being edited (or isn't dirty).
    - Saving the partial prefixes of the path while typing doesn't change what the user typed.
    - A pending folder save is flushed on unmount.
  - **Tests:** Write a failing Vitest first: fake timers plus a deferred `saveBackupsConfig` that updates the store. Type, advance 400 ms, type more, resolve; assert the input value and the last saved folder are the full path. Add tests for keep-draft overwrite and unmount flush. Run `npm --prefix web run check`.

- **[P1-BUG] Ignore stale long-poll snapshots when switching remote threads** *(proposed by audit-7-web-views, 2026-12-16)*
  - **Scope:** `web/src/views/RemoteThreadCanvas.tsx`, new `web/src/views/RemoteThreadCanvas.switch.test.tsx`
  - **Problem:** `AgentsView.tsx:2944` renders `<RemoteThreadCanvas path=…>` without a `key`. The polling effect (`:837-864`) uses a `cancelled` flag only between loop iterations. Inside `loadSnapshot` (`:772-834`), every setter runs after `await acpRemoteThreadRead` with no check that the path or device is still current: `setSummary`, `setDetail`, `setMessages` (`:792-798`, `:818-823`) and `lastRevisionRef.current = snap.revision` (`:790`). Scenario: open thread A, whose long poll is waiting up to 6 s, then open thread B. When A's poll returns, A's messages and title appear in B's canvas. A's revision then becomes the `since` of B's next long poll, so B can miss updates. `handleSend` (`:963-998`) calls `setDraft('')` only after `await acpRemoteThreadSend` (`:980`), and the textarea (`:1489-1504`) stays editable. Anything typed while a slow remote send is in flight is wiped.
  - **Done when:**
    - Snapshots for a path or device that is no longer current are dropped, and the revision cursor is per thread.
    - After a send only the submitted text is removed: clear it before sending, or remove just the submitted prefix.
  - **Tests:** Write failing Vitest first:
    - Deferred `acpRemoteThreadRead` for A, rerender with path B, resolve A; assert B's transcript and title.
    - Type during a deferred send; assert the new text survives.
    - Run `npm --prefix web run check`.

- **[P1-BUG] Run the WASM shell build and browser E2E when the crates it compiles change** *(proposed by audit-8-e2e-clipper-scripts, 2026-12-16)*
  - **Scope:** `.github/workflows/web-e2e.yml`, `.github/workflows/wasm-shell.yml`, `.github/workflows/wasm-pages.yml`
  - **Problem:** `src-wasm` compiles `brulion-app-shell` (44 `brulion-*` deps, e.g. `brulion-markdown`, `brulion-vault`, `brulion-crypto`: `rust/crates/brulion-app-shell/Cargo.toml:24,36,51`) plus `brulion-host/sync/vault/tr` (`src-wasm/Cargo.toml:21-24,45`).
    - Path filters only cover `rust/crates/brulion-app-shell/**`: `wasm-shell.yml:11-18,20-27`. `wasm-pages.yml:49-55` has none. `web-e2e.yml:9-15` has none, and only runs on `pull_request`.
    - No other workflow targets `wasm32-unknown-unknown`: `grep wasm32 rust.yml tauri.yml` finds nothing.
    - So a PR to e.g. `brulion-vault` that adds a non-wasm dependency, or that makes `src-wasm/Cargo.lock` stale (`--locked` at `wasm-shell.yml:90,97,101`), passes `rust.yml` and `tauri.yml` and breaks the browser build and Pages on `main`.
    - `web-e2e.yml` also misses `tests/web/lib/**`, `tests/web/package*.json` and `scripts/web-test.sh`.
  - **Done when:**
    - `wasm-shell.yml` runs on `rust/crates/**`, `rust/Cargo.toml` and `rust/Cargo.lock`.
    - `web-e2e.yml` runs on those paths plus `tests/web/lib/**`, `tests/web/package*.json`, and on `push` to `main` (or nightly).
    - A test PR touching only a core crate shows both checks.
  - **Tests:** Add a `tests/scripts/tst_workflow_paths.py` assertion (or extend `tst_pages_workflows.py`): for every crate in `cargo metadata` reachable from `src-wasm`, some workflow building `wasm32` has a matching path filter. Run `python3 tests/scripts/tst_workflow_paths.py`. It fails on today's YAML.

- **[P1-BUG] Wire the test suites CI never runs (published-page crypto, Android unit tests, two script tests)** *(proposed by audit-8-e2e-clipper-scripts, 2026-12-16)*
  - **Scope:** `.github/workflows/web-e2e.yml` (or a new `publish-e2e.yml`), `.github/workflows/android-e2e.yml` (or `web.yml`-style light job), `.github/workflows/fdroid.yml` / `tauri-release.yml`
  - **Problem:** These suites are never executed by CI:
    - `tests/web/publish.e2e.mjs` checks password-protected pages: WebCrypto, wrong password, sessionStorage key, Chromium + Firefox. Only `scripts/web-test.sh --publish` (`web-test.sh:154-158`) runs it, and no workflow calls that.
    - `tests/android/unit/{index-cache,summary}.test.mjs`: the only Android run uses the glob `'tests/android/*.test.mjs'` (`android-e2e.yml:123`), which does not descend into `unit/`. `docs/TAURI.md:1178-1179` documents them as the unit tests.
    - `tests/scripts/tst_markdown_page.sh` and `tests/scripts/tst_store_manifests.sh` appear in no workflow, even though `scripts/markdown-page.py` is used by `fdroid.yml`.
  - **Done when:** Each suite runs in a workflow with path filters covering its subject:
    - `publish.e2e` on `rust/crates/brulion-publish/**`, `brulion-cli` and `tests/web/publish*`.
    - The Android unit tests in a cheap job on every PR touching `tests/android/**`.
    - The two `tst_*` on `scripts/markdown-page.py` and `scripts/store-manifests.py`.
    - CLAUDE.md's CI list mentions them.
  - **Tests:** `scripts/web-test.sh --publish --install`; `node --test tests/android/unit/*.test.mjs`; `bash tests/scripts/tst_markdown_page.sh`; `bash tests/scripts/tst_store_manifests.sh scripts/store-manifests.py`. Add a `tests/scripts/tst_ci_coverage.py` that lists every `tests/**/*.{test,e2e}.mjs` and `tests/scripts/tst_*` and fails when no workflow references it (excluding `fdroid-fixture-apk.py`). It fails today.

- **[P1-BUG] Catch Nix package hash/lock drift before it lands on main** *(proposed by audit-8-e2e-clipper-scripts, 2026-12-16)*
  - **Scope:** `.github/workflows/nix-rust.yml` (or `web.yml`), `scripts/update-nix-npm-hash.sh`
  - **Problem:** `nix/packages/tauri-npm-deps.nix:25` pins a fixed-output hash of `web/package-lock.json`. `nix/packages/cli-rs.nix:40` and `tauri.nix:101` vendor `rust/Cargo.lock` and `src-tauri/Cargo.lock`.
    - `nix-rust.yml:12-29` (the only job building `.#brulion` and `.#brulion-cli`) triggers only on `flake.*`, `nix/**` and a few scripts. It ignores `web/package-lock.json`, `rust/**`, `src-tauri/**` and `web/**`.
    - `update-nix-npm-hash.sh --check` exists (`:11,74-79`) but no workflow runs it.
    - So a dependency bump in `web/package-lock.json` without regenerating the hash merges green, and `nix build .#brulion` (the NixOS flake default) breaks on `main`.
  - **Done when:**
    - A light job runs `scripts/update-nix-npm-hash.sh --check` whenever `web/package-lock.json` or `nix/packages/tauri-npm-deps.nix` changes.
    - `nix-rust.yml` also triggers on `rust/Cargo.lock`, `src-tauri/Cargo.lock` and `web/package-lock.json` (or runs nightly).
  - **Tests:** On a branch, bump one dependency in `web/package-lock.json` without touching the `.nix` file. The new job must fail with "is out of date". `scripts/update-nix-npm-hash.sh --check` exits 1.

- **[P2-BUG] Fix attachment `file.name` slicing after case-folding the extension, and month-name parse advance** *(proposed by audit-1-rust-core, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-dataview/`
  - **Problem:**
    - **Panic.** At `src/objects.rs:660-664`, `&base[..base.len() - ext.len()]` uses the lower-cased extension from `paths::extension`, and lower-casing can change the byte length.
      - `a.\u{212A}` (Kelvin sign, 3 bytes) lowers to `.k` (2 bytes), so the code slices `base[..3]`, which is mid-character, and panics.
      - `plik.İ` gives the name `"pli"`.
    - **Wrong advance.** `functions.rs:247-252` matches month names with case folding but advances by `name.len()`. `date("ſep 5", "MMM d")` advances 3 bytes instead of 4.
  - **Done when:**
    - The name is cut at `rfind('.')` of the original basename, and `name + "." + ext` reconstructs it (case-insensitively for the extension).
    - The month parse advances by the matched byte length.
  - **Tests:**
    - Regression: `file.name`/`file.ext` for `a.\u{212A}`, `plik.İ`, `zdjęcie.JPG`, `.hidden`, `noext`, `ąę.tar.gz`, and `date("ſep 5","MMM d")`.
    - Proptests: `substring`, `truncate`, `padleft`, `slice` stay valid on Polish text and emoji.
    - Proptest: the Bases sort comparator is a total order over mixed values.
    - Malformed input: `LIMIT 1e300`, 10,000 nested parentheses → error, not a stack overflow.
    - `cargo test -p brulion-dataview`

- **[P2-BUG] Make `min`/`max`/`median` order-independent with NaN; keep table formulas byte-identical on edits** *(proposed by audit-1-rust-core, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-calc/`
  - **Problem:**
    - **NaN order dependence.** In `src/evaluator.rs:892-902`, max and min `reduce` with `>`/`<`, so `max(0/0; 5)` gives NaN but `max(5; 0/0)` gives 5.
      - `median` (`:878-883`) sorts with `partial_cmp(...).unwrap_or(Equal)`, which is not a total order. `median(0/0;1;2)` gives 1 and `median(1;2;0/0)` gives 2.
      - Since Rust 1.81, `sort_by` may panic on such an order for long lists (lists can hold 20,000 items). Whether it actually does depends on std internals.
    - **NFC rewrite.** `src/tableedit.rs:122` (`to_nfc(expression).into_owned()`) and `:138` rebuild the whole formula from NFC text when any reference moves. A decomposed `"a\u{0328}"` literal silently becomes `ą`, against the byte-preservation rule.
    - **Roots of plain units.** `units.rs:748` `root` only expands units that are written as powers, so `sqrt(1 ha)` and `cbrt(1 l)` raise `UnitsMismatch` instead of giving 100 m and 0.1 m.
    - **Deleted-header reference (possibly intended).** A `[Header]` reference to a deleted column never becomes `REF!` (`tableedit.rs:76-80`).
  - **Done when:**
    - Any NaN input gives NaN (or an error) whatever the order, and sorting uses `total_cmp`.
    - Table edits splice references into the original text.
    - `sqrt(1 ha) = 100 m`.
  - **Tests:**
    - Permutation proptest over lists with `0/0`, including one longer than 20 items.
    - `table_edits_preserve_formulas` with a decomposed-Polish fixture.
    - `root_units` cases from the problem list.
    - `calculations_never_panic_unicode` over `\PC{0,300}` mixed with `× ÷ − √ ≤ ∞ € zł`, NBSP and CRLF.
    - `cargo test -p brulion-calc`

- **[P2-BUG] AI Summarize/Rewrite inserts LF line breaks into CRLF notes** *(proposed by audit-1-rust-core, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-writing/`
  - **Problem:**
    - **Summarize (I traced this myself).** `edit()` with `Action::Summarize` (`src/writing.rs:435-474`) always pushes `"\n\n"` and `'\n'`.
      - Text `"a\r\n\r\nb"` with `from=0`, `to=1`: `at` resolves to 1, `out = "\n\n" + summary`, and `rest = "\r\n\r\nb"` already holds 2 breaks.
      - Result: `"a\n\nSUMMARY\r\n\r\nb"`, mixed line endings.
    - **Rewrite and Continue.** `clean()` (`:264`) normalises the answer to LF, so a multi-line rewrite is inserted with LF into a CRLF note.
    - This breaks the line-ending rule in `CLAUDE.md`.
  - **Done when:** Inserted line breaks follow the note's own line ending (CRLF in, CRLF out), and an LF note stays unchanged.
  - **Tests:**
    - Regression: `apply(text, &edit(...))` for Summarize, Rewrite (multi-line answer) and Continue (block answer) on CRLF, LF and lone-`\r` notes, asserting no bare `\n` in a CRLF result.
    - Polish text (`"Zażółć\r\n\r\ngęślą"`).
    - `cargo test -p brulion-writing`

- **[P2-BUG] Page Forgejo/Gitea recursive trees instead of failing at 1000 files** *(proposed by audit-2-rust-storage-sync, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-github/`
  - **Problem:** `rust/crates/brulion-github/src/forgejo.rs:162` asks `/git/trees/{sha}?recursive=true&per_page=100000` once and never sends `page`. Forgejo/Gitea caps `per_page` at `[api] DEFAULT_GIT_TREES_PER_PAGE` (default 1000), returns `"truncated": true`, and expects the client to page with `page=N`. `tree_of` (`client.rs:564-567`) keeps that flag, and the pull then stops with `ErrorCode::TooLarge` "more files than GitHub lists at once" (`reposync.rs:1334`). Publishing does the same at `brulion-publish/src/backend_github.rs:239`. Scenario: a notebook with 1001 files linked to a Forgejo repository can never pull and can never publish a site there. GitHub's own truncation is a real limit; Forgejo's is not.
  - **Done when:** The Forgejo `tree()` loops `page=1..` while `truncated` is true, with a page cap like GitLab's `MAX_PAGES` (`gitlab.rs:29`), and joins the entries. It returns `truncated: false` once it has everything. A page that stops arriving or repeats ends with an error rather than a partial tree.
  - **Tests:** In `tests/hosts.rs`, a mock transport answers 2500 entries in pages of 1000 with `truncated: true/true/false`. Before the fix it ends in a TooLarge pull error; after it, the pull plans all 2500 files. Add a test where a server keeps returning `truncated: true`, which must hit the cap and give an error, and a Polish file name `zażółć.md` across a page boundary. Run `cargo test -p brulion-github`, then `cargo test -p brulion-publish` to check the publish path.

- **[P2-BUG] Give each Todoist listing its own page budget and warn when one is cut; cover the cloud-import guards** *(proposed by audit-2-rust-storage-sync, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-cloudimport/`
  - **Problem:** `rust/crates/brulion-cloudimport/src/todoist.rs:320-329`, `next_cursor()` increments `run.pages` (field at `todoist.rs:97`, set to 0 only at `todoist.rs:205`). That one counter is shared by the archived-projects listing, every completed-tasks window and every per-task comments listing. Once `MAX_PAGES` (`todoist.rs:55`, 10,000) is reached, every later listing gets only its first page, and nothing tells the user (no `warn`). Scenario: an account with many completed tasks that have comments silently loses comments after the first 200 per task in the later part of the import. Beyond that, the crate's host and path guards have no mock-HTTP tests (29 tests for 2.8k LOC): `is_https_host` / `is_https_domain` (`apiclient.rs:389,398`), the OneNote `@odata.nextLink` host check (`onenote.rs:210-212`), and `attachment_input_path` (`download.rs:500`), which copies brulion-io's `csv_attachment_input_path` (`brulion-io/src/csvmap.rs:700`).
  - **Done when:** Each listing has its own page budget, or the shared one is kept but a cut listing produces a `Core::warn`. A `nextLink` or redirect to another host never carries the token. The two `attachment_input_path` copies provably agree.
  - **Tests:** A regression test with a mock transport: 10,000 archived pages, then a comments listing with 2 pages. It must get both pages or a warning, and fails today. Proptests: `attachment_input_path(u, n) == brulion_io::csv_attachment_input_path(u, n)` for any URL or name (Polish, `..`, `a/../b`, backslashes, empty); `is_https_domain` refuses `eviltodoist.com`, `todoist.com.evil`, `http://`, `:444` and user info. A OneNote `nextLink` to `https://graph.microsoft.com.evil/` ends the listing and no request goes to it. Run `cargo test -p brulion-cloudimport`.

- **[P2-BUG] Make `page.write`'s title rename follow comments and the security cache like `page.rename`** *(proposed by audit-3-rust-app-shell, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-app-shell/` — `shell.rs` `page_write` only.
  - **Problem:** `page.rename`/`page.move` go through `finish_page_relocation`, which calls `follow_comment_rename(...)` and `self.security.renamed(...)` (`shell.rs:5223-5232`). The rename built into `page.write` (title param) does neither: the plain branch (`shell.rs:4836-4868`) skips both calls, and the encrypted branch (`shell.rs:4747-4780`) calls `security.renamed` but not `follow_comment_rename`. `comments.add {pageId:"Notatka.md"}` → `page.write {pageId:"Notatka.md", title:"Żółw", content:…}` → `comments.list {pageId:"Żółw.md"}` is empty, because the comments keep `note: Notatka.md`. Inline encrypted fragments that were decrypted under the old plain path go locked again.
  - **Done when:** both rename paths share one helper that moves favourites, sessions, comments, security state and tabs. Comments and decrypted inline fragments survive a rename through `page.write`.
  - **Tests:** failing test: add a comment, rename via `page.write` with a `title`, then `comments.list` on the new path returns it. Same for a `.mdenc` page. `cargo test -p brulion-app-shell page_write_rename`.

- **[P2-BUG] Stop `page.saveAttachment` overwriting existing files, swallowing the page-append failure and emitting broken embeds** *(proposed by audit-3-rust-app-shell, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-app-shell/` — `obsidian_features.rs` `save_base64_attachment` (`PageSaveAttachmentResult` may gain an optional `linked: bool`; if so, regenerate `web/src/rpc/protocol.generated.ts`).
  - **Problem:** (1) The loop at `obsidian_features.rs:1910-1918` checks `exists` before each rename, but after `i = 999` it leaves with `rel_path = stem-999.ext` unchecked. `write_fs_bytes` (`create_truncate`, `:100`) then silently overwrites an existing `assets/foto-999.png` when `foto.png` and `foto-1…999` exist. (2) `let _ = vault.write_text(page_id, …)` (`:1955`) and a missing `pageId` (`read_text` → `None`) both return success with `embedMarkdown`. The client thinks the link was added. (3) `raw_name` is only checked for `/ \ ..`, so a name with `#`, `|`, `]]` or a newline (callers other than the sanitising Android bridge, `web/src/shell/AndroidPlatformBridge.tsx:83`) produces `![[assets/Raport #3.pdf]]`, which docs/SYNTAX.md §links reads as a heading link. (4) `contains("..")` rejects legitimate names such as `Raport..final.pdf`.
  - **Done when:** the file never overwrites an existing one (error, or unique name from `paths::unique_path`). A failed or missing page append is reported. Names are sanitised or the embed is escaped/encoded so that it resolves. `..` is rejected only as a whole path segment.
  - **Tests:** failing tests: pre-create `foto.png` plus `foto-1..=999.png` on MemFs, save, then the original `foto-999.png` bytes are unchanged; `pageId` of a missing page → error or `linked:false`; filename `Raport #3 — zażółć.pdf` → the embed resolves through the index. `cargo test -p brulion-app-shell save_attachment`.

- **[P2-BUG] Count `io.importFiles` results only after the write succeeds** *(proposed by audit-3-rust-app-shell, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-app-shell/` — `io_bridge.rs` `import_memory_files` (and the `VaultChanged` condition at `shell.rs:3595`).
  - **Problem:** `imported_pages += 1` / `imported_assets += 1` (`io_bridge.rs:511,513`) run before the write. On a failed write the code also does `skipped += 1` (`:527,535,541`), so each failure is counted as both imported and skipped. If every write fails, the result is still `importedPages:N, skipped:N`, and `shell.rs:3595` emits `VaultChanged` for a vault that did not change.
  - **Done when:** imported = written, skipped = failed or empty paths, and `importedPages + importedAssets + skipped == files.len()`. Dry runs still report the planned counts.
  - **Tests:** failing test on MemFs: create a regular file `Imported` so `Imported/x.md` cannot be written, run the markdown importer → `imported_pages == 0, skipped == 1`, no event. `cargo test -p brulion-app-shell import_memory_files`.

- **[P2-BUG] Verify the range in `encryption.encryptInline` before replacing it** *(proposed by audit-3-rust-app-shell, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-app-shell/` — `shell.rs` `encryption_encrypt_inline` (no wire change).
  - **Problem:** with `start`/`end` (`shell.rs:8439-8443`), the UTF-16 range of the on-disk content is replaced by the fragment of `params.text` without checking that `content[start..end] == params.text`. If the client's text is stale or the offsets are wrong (MCP/CLI callers; the web modal does not send a range today), unrelated text is destroyed while the plaintext the user meant to protect stays in the note. `start` without `end` (or `start > end`) falls back to appending at the end without a word.
  - **Done when:** a mismatched range returns `page_conflict`/`invalid_params` and writes nothing. A half-given range is `invalid_params`.
  - **Tests:** failing tests: content `"Łódź tajne hasło"`, range pointing at `"Łódź"` with text `"hasło"` → error, file unchanged; correct UTF-16 range over Polish text → only that span is replaced. `cargo test -p brulion-app-shell encrypt_inline`.

- **[P2-BUG] Make device allow-lists fail closed on unknown scope names** *(proposed by audit-3-rust-app-shell, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-app-ai-devices/` (not linked into the shipped app today; fix before any reuse).
  - **Problem:** `allow_from_json` (`deviceaccess.rs:153-172`) drops a whole entry when `scopes_from` hits any unknown name (`brulion-acp/src/devices.rs:202`). `allowed_access`/`with_scope` (`deviceaccess.rs:94,114`) then fall back to `"*"` or `Scopes::ALL`. A device saved as `{"https://h#phone":["see","future"]}` (newer app, downgrade) reloads with **all** scopes (see + steer + start). The existing test (`tests/deviceaccess.rs:128-134`) asserts the entry is dropped and so locks this behaviour in.
  - **Done when:** unknown names are ignored per name (known ones kept), or the entry becomes `Scopes::NONE`. It never widens to the fallback.
  - **Tests:** failing test for the example above → `allowed_access` gives `See` only. Update the existing test. `cargo test -p brulion-app-ai-devices --test deviceaccess`.

- **[P2-BUG] Bound per-connection buffers on the loopback control transports** *(proposed by audit-5-tauri-android-wasm, 2026-12-16)*
  - **Scope:** `src-tauri/src/ipc_server.rs` (`LoopbackShareControl`), `src-tauri/src/e2e_control.rs` (`TcpControl`)
  - **Problem:** Any local user can connect to the 127.0.0.1 share port (`ipc_server.rs:972-991`) before showing a token. Every malformed or unauthorized line gets an error reply (`brulion-ipc` `handle_line`/`unauthorized`), and `carry_out` appends it with `c.out.extend_from_slice(&bytes)` (`ipc_server.rs:855-860`). `flush_tcp` (`:780`) keeps the bytes on `WouldBlock`. A client that sends `x\n` in a loop and never reads makes `out` grow until the app runs out of memory. The read loop (`:1003-1012`) also collects all available data into an unbounded `data` Vec before `receive`, and there is no limit on connection count. `e2e_control.rs:139-148` and `:241-258` copy the same pattern.
  - **Done when:** Each connection has a cap on unsent output (e.g. 1 MiB) and a per-poll read cap. A connection over the cap, or one that has not authenticated after N errors or T seconds, is closed. The number of connections is capped.
  - **Tests:** In the existing `#[cfg(test)]` path: start `LoopbackShareControl::listen()`, connect a raw `TcpStream` that writes 50 MB of `x\n` without reading, call `poll()` repeatedly, and check that the connection is dropped and the size of `connections[*].out` stays under the cap. Same test for `TcpControl`. Command: `(cd src-tauri && cargo test --locked ipc_server e2e_control)` (the second also needs `--features e2e`).

- **[P2-BUG] Give the webhook listener a total request deadline so one slow client cannot block it** *(proposed by audit-5-tauri-android-wasm, 2026-12-16)*
  - **Scope:** `src-tauri/src/automation.rs` (`read_http_request`, `spawn_loopback_webhook_listener`)
  - **Problem:** The listener handles connections one at a time on one thread (`src-tauri/src/automation.rs:1781-1793`). The only limit is a per-`read` timeout (`HTTP_IO_TIMEOUT` = 5 s, `:80`, `:1785`). The token is checked only after the whole request is read (`process_webhook_http_request`, `:1503`). Example: any local process sends headers with `Content-Length: 1048576` and then one byte every 4.9 s (`:1700-1716`). No single read times out, the thread stays busy for weeks, and every real webhook (Tasker, scripts) times out.
  - **Done when:** `read_http_request` enforces an overall deadline (e.g. 10 s for headers plus body), and the token is checked from the request line before the body is read.
  - **Tests:** Test with a `TcpStream` pair: write the headers, then 1 byte every 100 ms, with the deadline lowered for the test. Expect a 408/400 within the deadline. A second client sent at the same time must get a response after the first is dropped. Another test: a wrong token is refused before the body arrives. Command: `(cd src-tauri && cargo test --locked automation)`.

- **[P2-BUG] Read at most `MAX_HIGHLIGHT_BYTES` in Code mode's file viewer** *(proposed by audit-5-tauri-android-wasm, 2026-12-16)*
  - **Scope:** `src-tauri/src/code_tools.rs` (`file_highlight_blocking`)
  - **Problem:** `file_highlight_blocking` reads the whole file with `fs::read(&canonical)` (`src-tauri/src/code_tools.rs:1659`) and truncates to 512 KiB afterwards (`:1660-1664`). Opening a multi-GB log, dataset or `.iso` in a project allocates the entire file in the Tauri process. That can take gigabytes of memory, or hang on a FIFO. `code_mode.rs` already has `read_bounded_file` (`code_mode.rs:1021`) for this.
  - **Done when:** The file is read through `File::open(..).take(MAX_HIGHLIGHT_BYTES + 1)` (or a shared bounded reader). Anything that is not a regular file is refused. `truncated` is set from the bytes actually read.
  - **Tests:** Create a sparse 2 GiB file with `set_len` and check that highlighting returns `truncated: true` with ≤ 512 KiB of text. On Unix, a FIFO under the root must return an error and not block. Command: `(cd src-tauri && cargo test --locked code_tools)`.

- **[P2-BUG] Report real exit status from Code-mode terminals; never invent `0`** *(proposed by audit-5-tauri-android-wasm, 2026-12-16)*
  - **Scope:** `src-tauri/src/code_pty.rs`
  - **Problem:** After stdout EOF, the reader thread polls `try_wait` at most 200×10 ms (`src-tauri/src/code_pty.rs:1089-1115`), then sets `*ec = code.or(Some(0))` and `running = false` (`:1116-1119`). Three failures follow. (1) In pipe-fallback mode (Windows, or Unix without python3: `:942-961`), a shell killed by a signal has `status.code() == None` and shows "exit code 0". (2) A child that closes stdout but keeps running beyond 2 s (e.g. `exec >&-; sleep 60`) shows as exited with 0 while it is alive, and it is reaped only when the session closes. (3) The Python bridge ends with `sys.exit(rc or 0)` (`:245`), so SIGKILL shows as 247, not 137, the usual 128+9 shell code.
  - **Done when:** The exit code stays `None` (unknown) until the child is really reaped. A later status poll, or `info()`, collects it, and a signal death shows as 128+signal. The bridge exits with `128 - rc` for negative `rc`.
  - **Tests:** Unix tests through `spawn_session`: `kill -9 $$` (with and without python3, forcing the fallback via `launch`) gives exit code 137 and `running == false`. `exec >&-; sleep 3` reports `running == true` and no exit code after 2.5 s. Command: `(cd src-tauri && cargo test --locked code_pty)`.

- **[P2-BUG] Use the browser's real time-zone rules in the WASM shell, not a fixed startup offset** *(proposed by audit-5-tauri-android-wasm, 2026-12-16)*
  - **Scope:** `src-wasm/src/clock.rs`, `src-wasm/src/bridge.rs` (`from_parts`)
  - **Problem:** On wasm32, `live_time_zone()` (`src-wasm/src/clock.rs:155-168`) turns `Date.getTimezoneOffset()` into `TimeZone::fixed(offset)`. `from_parts` copies it into `ShellConfig.time_zone` once (`bridge.rs:142`). The index uses that zone for LOGBOOK durations (`brulion-index/src/tasktime.rs:63-65`, `:133-134`) and to build `Now`. Example: a clock entry 2026-10-25 01:30–03:30 in Europe/Warsaw counts 2 h in the browser and 3 h on desktop (`TimeZone::system()`). A tab left open across the DST switch also keeps the old offset.
  - **Done when:** The browser clock gives a zone with real transitions: an IANA name from `Intl.DateTimeFormat().resolvedOptions().timeZone`, resolved by jiff (choose bundled tzdb vs a JS-offset-per-instant shim and record the bundle-size cost in `docs/WASM.md`). The shell's zone refreshes when the offset changes during a session.
  - **Tests:** Native test using `BrowserClock::fixed(.., TimeZone::get("Europe/Warsaw"))` and a vault with a LOGBOOK spanning 2026-10-25 01:30–03:30: the task's spent time is 3 h. Add a wasm-bindgen test in `src-wasm/tests/browser_shell.rs` checking that `time_zone()` is not a fixed offset when `Intl` gives a name. Command: `(cd src-wasm && cargo test --locked)`.

- **[P2-BUG] Stop SAF folder sync from bringing deleted notes back** *(proposed by audit-5-tauri-android-wasm, 2026-12-16)*
  - **Scope:** `src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/TreeFolder.kt` (`syncFolder`, `TreeFolderPaths`)
  - **Problem:** `syncFolder` (`TreeFolder.kt:188-252`) only copies newer files in either direction. It keeps no record of earlier runs, and `SyncOutcome.deleted` is always `0` (`:247`, `:250`). Example with `direction = "both"`: delete `Notatki/stara.md` in Brulion, sync, and the file is pulled back from the picked folder (`:211-226`). Deleting it on the Syncthing side also has it pushed back (`:228-242`). A deletion can never stick, and `docs/ANDROID.md` (lines 114-117) does not mention it.
  - **Done when:** The last synced set of files with their mtimes is saved per tree URI (app-private JSON). A file missing on one side that was synced last time and has not changed on the other side since is deleted on the other side and counted in `deleted`. Changed-on-the-other-side files win (they are restored). Large deletions are guarded, as `brulion-sync`'s mass-deletion guard does. `docs/ANDROID.md` describes the behaviour.
  - **Tests:** Move the decision into a pure `TreeFolderPaths.plan(previous, local, remote)` and add JVM tests in `android/src/test/.../AndroidHelpersUnitTest.kt` or a new `TreeFolderPlanTest.kt`: deleted locally gives a remote delete; deleted locally but changed remotely gives a pull; first run (no previous) gives no deletes; a mass deletion is guarded; Polish names (`żółć.md`) work. Command: `(cd src-tauri/gen/android && ./gradlew :tauri-plugin-brulion-android:testDebugUnitTest)` (CI: `tauri-android.yml:435`).

- **[P2-BUG] Surface failures of fire-and-forget outliner commands** *(proposed by audit-6-web-core-editor, 2026-12-16)*
  - **Scope:** `web/src/shell/BlockOutliner.tsx`
  - **Problem:** `useAppStore.runEditorCommand` throws when `editor.command` fails (`store/appStore.ts:4220-4228`). Several outliner calls are `void`ed with no `.catch`, and no global `unhandledrejection` handler exists in `web/src`. Affected calls:
    - drag-drop `moveBlockTo`/`moveRange` (`BlockOutliner.tsx:2100`);
    - delete of an empty block on blur (`:1451`);
    - AI-writing "Replace" and "Insert below" (`:2245`, `:2248-2254`);
    - unfold of a find match (`:606`).

    A failed drop just snaps back. A failed AI "Replace" throws away the generated text without a toast.
  - **Done when:** Each of these calls catches the error and shows the same danger toast that `CommandPalette.safeRun` uses (`shell/CommandPalette.tsx:916-925`). After a failed AI apply, the generated text is still available (for example, it stays in the dialog or goes to the clipboard).
  - **Tests:** Mock `editor.command` to reject for `moveBlockTo` and `updateBlock`, then drive a pointer drag and the writing dialog's apply. Assert that a toast appears and no unhandled rejection happens (`vi.fn` on `process`/`window` `unhandledrejection`). Then `npm --prefix web run check`.

- **[P2-BUG] An IME-confirming Enter triggers send, commit or execute** *(proposed by audit-6-web-core-editor, 2026-12-16)*
  - **Scope:** `web/src/shell/ChatSidePane.tsx`, `web/src/shell/InteractiveTableBlock.tsx`, `web/src/shell/CommandPalette.tsx`, `web/src/shell/QuickSwitcher.tsx` (one-line guard each)
  - **Problem:** Unlike `BlockItem.tsx:1475` and `BlockOutliner.tsx:2799`, these Enter handlers never check `event.nativeEvent.isComposing`:
    - `ChatSidePane.tsx:484` sends the message;
    - `InteractiveTableBlock.tsx:343` and `:617` commit the cell and move on;
    - `CommandPalette.tsx:1176-1178` runs the selected option;
    - `QuickSwitcher.tsx:200` opens or creates a page.

    On Chromium (WebView2, Android WebView with Gboard, CJK IMEs), the Enter that confirms a composition sends a half-written chat message or commits a half-typed cell.
  - **Done when:** All four handlers return early while `isComposing` is true (or `keyCode === 229` together with `isComposing`, matching BlockItem's rule). Enter outside a composition behaves as before.
  - **Tests:** For each component, `fireEvent.keyDown(input, { key: 'Enter', isComposing: true })` sends, commits or executes nothing, and a plain Enter still does. Then `npm --prefix web run check`.

- **[P2-BUG] Footnote extraction misreads nested fences and inline footnotes that contain wikilinks** *(proposed by audit-6-web-core-editor, 2026-12-16)*
  - **Scope:** `web/src/shell/OfmBlocks.tsx` (`extractNoteFootnotes`, `extractReferenceLinks`)
  - **Problem:**
    - **Fences:** Fence state is a plain toggle on any line starting with ```` ``` ```` or `~~~` (`OfmBlocks.tsx:1047-1050`, `:1085-1088`, `:1151-1154`). It ignores the opening fence's character and length. Inside a ```` ```` ```` block that contains a ```` ``` ```` example, or a `~~~` block containing ```` ``` ````, the state flips. `[^1]: …` and `[x]: url` lines in the example are then taken as real footnote and reference definitions and hidden from the note body (`defLineIndices`).
    - **Inline footnotes:** The pattern `\^\[([^\]]+)\]` (`:1093`) stops at the first `]`, so `^[see [[Strona główna]]]` yields the text `see [[Strona główna` (`:1110`).
  - **Done when:** A fence closes only on the same character with at least the opening length (CommonMark rule). Inline footnotes balance brackets, so `[[wikilinks]]` inside them are kept whole.
  - **Tests:** Unit tests for:
    - a 4-backtick fence containing ```` ``` ```` and `[^1]: x`;
    - a `~~~` fence containing ```` ``` ````;
    - `^[see [[Strona główna]]]`;
    - a CRLF input.

    Then `npm --prefix web run check`.

- **[P2-BUG] Count strings ignore plurals ("5 konflikt", "1 results")** *(proposed by audit-6-web-core-editor, 2026-12-16)*
  - **Scope:** `web/src/i18n/{en,pl,de}.ts` (+ the 4 `syncConflict` call sites: `shell/StatusBar.tsx:342,467`, `shell/MobileChrome.tsx:336`, `shell/Rail.tsx:385`)
  - **Problem:**
    - `syncConflict` is `'{count} conflict'` / `'{count} konflikt'` / `'{count} Konflikt'` (`en.ts:63`, `pl.ts:65`, `de.ts:63`). The status bar, rail and mobile chrome show "3 konflikt" and "3 conflict".
    - The reverse happens for `searchResultsCount` `'{count} results'` / `'{count} wyników'` ("1 wyników"), and for `graphConnections`, `projectsOpenThreads` and `settingsSyncConflicts` (`pl.ts:349,365,413,444`).
    - `i18n/index.ts:130` already has `pluralizePolish`, and `canvasStatsCards{One,Few,Many}` (`pl.ts:600-602`) shows the One/Few/Many key pattern.
  - **Done when:** These five strings use One/Few/Many keys (en/de One/Other) through a shared helper. The parity test still passes in all three languages.
  - **Tests:** Vitest table for counts 1, 2, 5, 12, 22 and 25 in pl, en and de (for example pl: `1 konflikt`, `2 konflikty`, `5 konfliktów`, `22 konflikty`). Then `npm --prefix web run check`.

- **[P2-BUG] In the browser, the automation test-fire reports success for actions it never runs** *(proposed by audit-6-web-core-editor, 2026-12-16)*
  - **Scope:** `web/src/rpc/browserParity.ts` (`executeBrowserRule`, `browserFireVaultEvent`)
  - **Problem:** `executeBrowserRule` (`browserParity.ts:1195-1234`) performs only `notify`. For `append_daily`, `append_to_page`, `add_tag`, `create_task`, `run_ai_prompt` and `run_extension_command` (`nativeBridge.ts:9223-9230`), it still bumps `runCount` and returns `ok: true`, `lastStatus: 'ok'`, `"Rule … ran in browser"`. `browserFireVaultEvent` (`:1257-1268`) also ignores the stored `cooldownSeconds`.
  - **Done when:** Actions that are not supported return `ok: false` with a clear summary and `lastStatus: 'error'`, and `runCount` is not bumped. `browserFireVaultEvent` respects the cooldown via `lastTriggeredAt`.
  - **Tests:** Vitest on `browserSaveVaultRule`, `browserTestFireVaultRule` and `browserFireVaultEvent` with a stubbed `localStorage`, covering each action kind, the cooldown window (fake timers), and folder, tag and contains filters with Polish text. Then `npm --prefix web run check`.

- **[P2-BUG] Agents composers: don't send mid-IME, keep drafts typed during a send, and catch the ACP status calls** *(proposed by audit-7-web-views, 2026-12-16)*
  - **Scope:** `web/src/views/AgentsView.tsx`, plus the composer `onKeyDown` in `web/src/views/RemoteThreadCanvas.tsx`, new `web/src/views/AgentsView.composer.test.tsx`
  - **Problem:**
    - The Enter-to-send handlers at `AgentsView.tsx:3334`, `AgentsView.tsx:3796` and `RemoteThreadCanvas.tsx:1498` don't check `e.nativeEvent.isComposing`. The shell composers do (`shell/BlockItem.tsx:1475`, `shell/QuickCaptureWindow.tsx:470`). Pressing Enter to confirm an IME candidate (CJK, or Gboard composition on Android) sends half-composed text.
    - `handleSendAcpPrompt` calls `setAcpPromptDraft('')` after `await acpSessionSend` (`:1447`). The textarea isn't disabled, so text typed meanwhile is lost.
    - `void acpDevicePublishStatus().then(setPublishStatus)` (`:767`) runs every 5 s with no `.catch`, and `void acpThreadSession({...}).then(...)` (`:1114-1135`) has no `.catch`. Backend errors become unhandled rejections; there is no global `unhandledrejection` handler in `web/src`.
  - **Done when:**
    - Enter while composing doesn't send.
    - Text typed during a send survives.
    - Both promises handle rejection (keeping the last good state).
  - **Tests:** Write failing Vitest first:
    - `fireEvent.keyDown(input, {key:'Enter', isComposing:true})` doesn't call send, for all three composers.
    - A deferred `acpSessionSend` plus typing keeps the new text.
    - A rejected `acpThreadSession` causes no unhandled error.
    - Run `npm --prefix web run check`.

- **[P2-BUG] Guard the CodeView project-scripts load against project switches** *(proposed by audit-7-web-views, 2026-12-16)*
  - **Scope:** `web/src/views/CodeView.tsx`, new `web/src/views/CodeView.scripts.test.tsx`
  - **Problem:** Git status and file loads in this file use sequence checks (`gitStatusSeqRef` at `:508/526`, `fileSearchSeqRef` at `:580-598`). `loadProjectScripts` (`:607-618`) has none: `setProjectScripts(res.scripts)` lands for whichever project answered last. Scenario: switch from project A to B; if A's `codeScriptsLoad` resolves after B's, B's Scripts and preview lists show A's scripts. Picking one sets `pendingScript`, and `CodeTerminalPanel.tsx:292-296` spawns A's `command` in B's terminal.
  - **Done when:** Scripts are only applied when `projectId === activeProjectIdRef.current` (or the latest sequence number). The test proves A's scripts never show under B.
  - **Tests:** Write a failing Vitest first: deferred `codeScriptsLoad` for A, switch to B, resolve B then A; assert the list. Run `npm --prefix web run check`.

- **[P2-BUG] Fix stale closures in the cloud import wizard (Microsoft sign-in poll, Airtable base picker)** *(proposed by audit-7-web-views, 2026-12-16)*
  - **Scope:** `web/src/views/ImportWizardPanels.tsx` (`CloudImportPanel`), new `web/src/views/ImportWizardPanels.test.tsx` (the file has no tests today)
  - **Problem:**
    - The Microsoft device-code poll interval (`:191-226`) captures `value` from when `handleStartMsAuth` ran. On `signed_in` it calls `onChange({ ...value, msSessionId, msSignedIn: true })` (`:204`). Anything changed in the selection meanwhile is reverted: switching the service to Todoist and typing a token puts the service back to `mstodo` and wipes the token. The poll also keeps running after the service changes away from Microsoft; nothing clears the timers.
    - `handleSelectBase` (`:320-345`) has no request guard. Pick base A, then B: if A's `cloudAirtableListTables` answers last, `onChange` puts `airtableBaseId` back to A and shows A's tables.
  - **Done when:**
    - Poll results merge into the latest `value` (through a ref), and the poll stops when the service is no longer Microsoft.
    - Only the latest base selection applies its tables.
  - **Tests:** Write failing Vitest first:
    - Fake timers plus a mocked `cloudMsTodoPollAuth`; change the service mid-poll; assert the last `onChange` keeps the new service.
    - Deferred table lists for A and B in reverse order.
    - Run `npm --prefix web run check`.

- **[P2-BUG] SearchView: keep late reindex results and "+K more" expansions from overwriting a newer query** *(proposed by audit-7-web-views, 2026-12-16)*
  - **Scope:** `web/src/views/SearchView.tsx`, `web/src/views/SearchView.races.test.tsx`
  - **Problem:**
    - `handleReindex` (`:552-590`) captures `query` and `mode`. After the long `semanticReindex()` it runs `semanticSearch(query.trim())` and `setHybridHits(refreshed.hits)` (`:567-571`) with no check that the query hasn't changed. If the user types a new query during the reindex, the effect at `:406-450` shows its hits, and the late reindex callback then replaces them with hits for the old query.
    - `handleToggleExtraMatches` (`:592-641`) works the same way. The effect at `:353-357` resets on a query change, but the in-flight `page.read` still writes `extraLinesByPage` computed from the old query's terms. It also ignores `caseSensitive` and `regexMode`.
  - **Done when:** Late results are dropped unless the query is unchanged (and, for the extra lines, the options too).
  - **Tests:** Write failing Vitest first: deferred `semanticReindex`, change the query, resolve; assert the hits belong to the new query. Do the same for the extra lines. Run `npm --prefix web run check`.

- **[P2-BUG] GraphView: track a single pointer, make wheel zoom actually prevent scrolling, and expose the nodes to screen readers** *(proposed by audit-7-web-views, 2026-12-16)*
  - **Scope:** `web/src/views/GraphView.tsx` (plus `web/src/styles/views/GraphView.css` if needed), `web/src/views/GraphView.pointer.test.tsx`
  - **Problem:**
    - `dragRef` stores `pointerId` (`:699`, `:724`), but `handleCanvasPointerMove` and `handleCanvasPointerUp` (`:737-780`) never compare it. On a phone (`.graph-canvas--cockpit` has `touch-action: none`), a second finger's moves pan relative to the first finger's start, so the view jumps. Lifting the second finger clears the drag while the first is still down.
    - `handleWheel` (`:782-786`) calls `event.preventDefault()` in React's `onWheel` (`:1131`). React registers wheel listeners as passive, so zooming also scrolls the surrounding panel.
    - The `<svg role="img">` (`:1118-1131`) contains `role="button" tabIndex={0}` nodes (`:1212-1220`). Children of `img` are presentational to assistive tech, so keyboard-focusable nodes have no accessible role or name.
  - **Done when:**
    - Moves and pointer-ups from other `pointerId`s are ignored.
    - Wheel zoom goes through a native `{ passive: false }` listener.
    - The SVG uses `role="group"` (or similar) with an `aria-label`.
  - **Tests:** Write failing Vitest first:
    - Two pointer IDs; assert the pan only follows the first.
    - The node buttons are reachable with `getAllByRole('button', {name})`.
    - Run `npm --prefix web run check`.

- **[P2-BUG] Settings: handle failures of the sync, GitHub and Syncthing config loads** *(proposed by audit-7-web-views, 2026-12-16)*
  - **Scope:** `web/src/views/SettingsView.tsx` (the effect at `:637-702` only), `web/src/views/SettingsView.configLoad.test.tsx`
  - **Problem:** `void getSyncConfig().then(…)` (`:641`), `void githubGetConfig().then(…)` (`:664`), `void githubLocalChanges().then(…)` (`:680`) and `void syncthingGetConfig().then(…)` (`:689`) have no `.catch`. There is no global `unhandledrejection` handler. When the native call fails (keychain locked, corrupted config), the Sync and Integrations sections quietly show defaults (`main`, `http://127.0.0.1:8384`, empty fields) with no error. The user can then save over the real config with those defaults.
  - **Done when:** Each load catches its error and shows an inline error state. Saving is blocked, or clearly warns, while the config failed to load.
  - **Tests:** Write a failing Vitest first: mock `getSyncConfig` to reject, open the Sync section, and assert the error is shown, no unhandled rejection escapes, and save is disabled or warns. Do the same for GitHub and Syncthing. Run `npm --prefix web run check`.

- **[P2-BUG] Widen clipper.yml and integration-sync.yml path filters to what their tests actually exercise** *(proposed by audit-8-e2e-clipper-scripts, 2026-12-16)*
  - **Scope:** `.github/workflows/clipper.yml`, `.github/workflows/integration-sync.yml`
  - **Problem:**
    - The clipper E2E drives `brulion-cli` as the native host. The browser's launch is routed by `rust/crates/brulion-cli/src/run.rs:133-136` (`is_native_messaging_launch` → `serve_clip_host`), and `brulion-clipper` depends on `brulion-markdown`, `brulion-qtjson` (frame JSON parser), `brulion-webpicture`, `brulion-qurl`, `brulion-io` and `brulion-util` (`rust/crates/brulion-clipper/Cargo.toml` `[dependencies]`). `clipper.yml:26-27,40-41` filters only `brulion-clipper/**` and `commands/clip.rs`, so a change to `run.rs` or the JSON parser can break every clip without running the E2E.
    - `syncthing-conflict-test.sh:8,18` exercises `brulion-drawing`, `brulion-canvas`, `brulion-cli-rs` and `brulion-vault`, but `integration-sync.yml:12-27` watches only `brulion-app-io`, `brulion-caldav` and `brulion-sync`.
  - **Done when:** Both filters list the crates their scripts and tests build: for clipper, `brulion-cli/src/run.rs`, the `brulion-clipper` deps, `rust/Cargo.lock`; for sync, `brulion-cli/**`, `brulion-drawing/**`, `brulion-canvas/**`, `brulion-vault/**`. Alternatively, derive them from `cargo metadata`.
  - **Tests:** The `tst_workflow_paths.py` check from the WASM entry, extended to `clipper.yml` (closure of `brulion-clipper` + `brulion-cli` native-messaging entry) and `integration-sync.yml`. It fails before the change.

- **[P2-BUG] Clipper: "Open in Brulion" on a notification does nothing after the service worker restarts** *(proposed by audit-8-e2e-clipper-scripts, 2026-12-16)*
  - **Scope:** `clipper/background.js`
  - **Problem:**
    - Clip targets are kept only in memory: `const notified = new Map()` (`background.js:30`, filled at `:62`).
    - MV3 Chromium ends an idle service worker after about 30 s, while OS notifications stay for minutes or hours.
    - A click or button press on an older notification restarts the worker with an empty map. `openFromNotification` then hits `if (!target) return;` (`:133`): nothing opens, no error is shown, and the notification is not even cleared (`:139` is skipped).
    - Concrete case: a context-menu clip, wait 1 min, click "Open in Brulion" → nothing happens.
  - **Done when:** The target `{vault, path, line}` survives a worker restart, either in `chrome.storage.session` keyed by notification id with a cleanup on `notifications.onClosed`, or encoded in the id. An unknown id clears the notification.
  - **Tests:** In `tests/web/clipper.e2e.mjs`, after `quickClip`, stop the worker through CDP (`ServiceWorker.stopAllWorkers`), wait for the new worker, call the `notifications.onClicked` handler (expose `openFromNotification` on `globalThis.brulionClipper`), and assert the host got `open` (e.g. a fake `open` via `BRULION_APP` absent → error notification, not silence). Run `scripts/web-test.sh --clipper`.

- **[P2-BUG] Clipper: host errors without an id are dropped and every port failure is reported as "not connected"** *(proposed by audit-8-e2e-clipper-scripts, 2026-12-16)*
  - **Scope:** `clipper/lib/host.js`, `clipper/lib/request.js`, `clipper/test/`
  - **Problem:**
    - The host answers frame-level errors with `id: null`: `too_large` and then exit (`rust/crates/brulion-cli/src/commands/clip.rs:1960-1971`), and `invalid_json`/`not_object` and then keep running (`:1972-1980`).
    - `host.clip()` ignores every answer whose id differs (`host.js:63`).
    - For `too_large`, the port closes and `onDisconnect` (`:73-77`) builds `connectionError()`, which always says `not_connected` (`:28-31`). The popup then shows "Brulion is not connected" for a clip that was merely too big, and `hostError_too_large` in `_locales` is never shown.
    - For `invalid_json` the port stays open, so `clip()` never settles and the popup stays at "Saving…" forever (`popup.js:207`).
    - Chrome's own refusal of a message over 64 MiB (`postMessage` disconnect) is also mapped to `not_connected`. A 16 Mi-char CJK article plus a select-all selection (`request.js:100-104`) exceeds that.
    - `request.js:7` says "the host takes 24 MiB", but `MAX_INCOMING_BYTES` is 64 MiB.
  - **Done when:**
    - An id-less `type:"error"` on the port rejects the pending clip with its code.
    - A disconnect after a successful `connectNative` is reported as `disconnected` (with the browser's text), not `not_connected`.
    - The serialized clip is size-checked (UTF-8 bytes) before `postMessage`, with `hostError_too_large`.
    - The comment matches the real limit.
  - **Tests:** New `clipper/test/host.test.mjs` with a fake `api.runtime.connectNative` port: (a) it emits `{type:'error', id:null, code:'too_large'}` and then disconnects → rejects with code `too_large`; (b) it emits id-less `invalid_json` → rejects instead of hanging (`node --test` timeout); (c) a disconnect with `lastError` → code `disconnected`. Run `node --test clipper/test/*.test.mjs`. (a) and (b) fail today.

- **[P2-BUG] Clipper: "Clip selection" inside an iframe clips the top page instead** *(proposed by audit-8-e2e-clipper-scripts, 2026-12-16)*
  - **Scope:** `clipper/background.js`, `clipper/lib/clip.js`
  - **Problem:**
    - The selection menu fires in any frame (`background.js:14`), but `quickClip` calls `extractFromTab(tab.id, …)` (`:80`), which injects with `target: { tabId }` only (`clip.js:146-150`), that is, the main frame.
    - `info.frameId` is ignored, and `info.selectionText` is used only for links (`:92`).
    - Selecting text in an embedded frame (an embedded Gist, a docs iframe, a comment widget) gives the main frame `selectionHtml === ''`. Then `chooseKind(extraction, 'selection')` silently falls back to the main page's article (`request.js:23-26`), and the user gets a different clip than the one asked for.
  - **Done when:**
    - `extractFromTab` takes an optional `frameId` (`target: {tabId, frameIds:[frameId]}`), and the context-menu path passes `info.frameId`.
    - If extraction still has no selection, `info.selectionText` becomes `selectionText`.
    - Same-origin and cross-origin frames both work.
  - **Tests:** In `tests/web/clipper.e2e.mjs`, serve a page with an `<iframe src="/ramka.html">` containing "Zażółć gęślą jaźń". Select inside the frame and call `quickClip(tabId,'selection',{frameId, selectionText})`. The journal must contain the frame's text, not the article. Run `scripts/web-test.sh --clipper`.

- **[P2-BUG] Scripts: guard fdroid-repo's `rm -rf` of its output, clear clipper-pack's stale staging, drop `| grep -q` under pipefail in app-control** *(proposed by audit-8-e2e-clipper-scripts, 2026-12-16)*
  - **Scope:** `scripts/fdroid-repo.sh`, `scripts/clipper-pack.sh`, `scripts/app-control.sh`, `tests/scripts/`
  - **Problem:**
    - `fdroid-repo.sh:66-67` takes `-o` as given, and `:319` runs `rm -rf -- "$out"` with no check. A mistyped `-o "$HOME"`, `-o /srv` or `-o ~/Notatki` deletes it. `wasm-web-pack.sh:159` has the guard this script lacks.
    - `clipper-pack.sh:103-115` writes the staged folders `dist-clipper/{chrome,firefox}` with `os.makedirs` and never empties them, so a file removed from `clipper/` stays in the staging that `--lint` checks (`:131,133`). Lint can then pass or fail on files the zip no longer has.
    - `app-control.sh:211` runs `run_cli app state … | grep -q '"window"'` under `set -euo pipefail` (`:35`). When `app state` output exceeds the pipe buffer, `grep -q` exits on the first match, and `brulion-cli` gets EPIPE and exits non-zero. The pipeline is then false, so `up` reports "did not come up" and tears down a healthy instance.
  - **Done when:**
    - `fdroid-repo.sh` refuses `/`, `$HOME`, `.`, the repo root and any existing directory that lacks its own marker (e.g. `repo/index-v2.json` or `.nojekyll`).
    - `clipper-pack.sh` removes `$out/<folder>` before staging.
    - `app-control.sh` captures the output (`state=$(run_cli app state 2>/dev/null) && [[ $state == *'"window"'* ]]`).
  - **Tests:**
    - `tests/scripts/tst_fdroid_repo.sh`: `-o "$tmp/notes"` with an unrelated file must exit non-zero and keep the file.
    - `tests/scripts/tst_clipper_pack.sh`: touch `clipper/extra.js`, pack, delete it, pack again → `dist/chrome/extra.js` must not exist.
    - `tests/desktop/app-control.test.mjs` with a stub `--cli` that prints 200 KiB of JSON containing `"window"` first → `up` succeeds.

- **[TEST] Luau lexer: span invariants, multi-line state, CRLF/CR, long-bracket and escape edges** *(proposed by audit-1-rust-core, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-syntax/`
  - **Problem:**
    - `src/luau.rs` has 601 lines of byte-level lexing and only 10 tests (`tests/luau.rs`).
    - `quoted` (`:308-323`) and `backtick` skip escapes with `i += 2`, which can land inside a multi-byte character after `\`.
    - The long-bracket level is capped at 255 by the packed state (`:198`), so `[` + 300 `=` + `[` never closes and colours the rest of the file as a string.
    - A `"…\` line continuation does not carry state to the next line.
    - None of this is tested.
  - **Done when:** These tests exist and pass, and the 255 cap and the `\`-continuation behaviour are either fixed or pinned as documented behaviour.
  - **Tests:**
    - Proptest over Luau-ish text mixed with `ąćęłńóśźż`, emoji, `\`, quotes, backticks, `[==[` and `--[[`: spans are sorted, non-overlapping, inside the line and on character boundaries.
    - Proptest: `lex_luau(text)` equals per-line `lex_luau_line` with the state carried over.
    - `pack`/`unpack` round-trip for levels 0, 1, 255 and 300.
    - `\n`, `\r\n` and `\r` line breaks.
    - Interpolation nested 31, 32 and 33 deep; `}` inside a string inside `{…}`.
    - Numbers: `0x1F_FF`, `.5`, `1..2`, `1e+5`, `1e`.
    - The `brulion.ui.text` field chain and `function M:go`.
    - `cargo test -p brulion-syntax`

- **[TEST] Chart numeric robustness and hostile-label escaping** *(proposed by audit-1-rust-core, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-chart/`
  - **Problem:**
    - No confirmed bug.
    - Only 20 tests cover 1.7k lines.
    - Possible edge case (unconfirmed): near ±1e15, `hi = lo + step` (`src/layout.rs:228`) may leave `lo == hi`, so `y_of` divides by zero and the plot is distorted silently.
    - Escaping of titles and table cells is not tested.
  - **Done when:** A property suite pins finite geometry and escaping for every chart kind.
  - **Tests:**
    - Data cases: all-NaN, a single value, all-equal values, ±1e15 and 1e15−0.125, subnormals, a single-slice pie, 64 or more slices. Assert every coordinate is finite and inside the scene.
    - Hostile titles and headers (`<>&"'`, `</text><script>`, `ąćęłńóśźż`, emoji): assert well-formed SVG with no `<script`, `on…=` or `href`.
    - `cargo test -p brulion-chart`

- **[TEST] Cover brulion-qxml's writer escaping and the reader's hostile-input limits** *(proposed by audit-2-rust-storage-sync, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-qxml/`
  - **Problem:** 4.7k LOC have 17 unit tests and no `tests/` folder. The untested paths are the ones `brulion-drawing::dark_svg` uses to rewrite untrusted SVG:
    - `Writer::write_escaped` (`src/lib.rs`, the `&lt; &gt; &amp; &quot;` / `&#9;` table, controls and U+FFFE/U+FFFF dropped);
    - `write_cdata`, which splits on `]]>` (`lib.rs:3204`);
    - `write_comment` (`lib.rs:3221`), which writes the text raw, so a `-->` in it would end the comment;
    - lone-surrogate handling in `write` (`lib.rs:~3060`);
    - the reader's `entity_expansion_limit` (`lib.rs:858,2017`).
  - **Done when:** Reader+writer round trips are pinned by tests. The writer's behaviour for comment text containing `--`/`-->` is either sanitized or documented and asserted.
  - **Tests:** Proptests: for any UTF-16 text (Polish, emoji, lone surrogates, C0 controls), `write_characters` / `write_attribute` / `write_cdata`, read back, return the same text minus the characters XML forbids; the output is always well-formed. Fixed cases: a billion-laughs DTD fails within the limit with no large memory use; deep nesting (100k elements) does not overflow the stack; `<![CDATA[a]]]]><![CDATA[>b]]>` reads back as `a]]>b`; a `-->` passed to `write_comment` does not create a new element. Run `cargo test -p brulion-qxml`.

- **[TEST] Add property tests for brulion-qurl's encoding, path normalisation and IDNA** *(proposed by audit-2-rust-storage-sync, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-qurl/`
  - **Problem:** 1.8k LOC have 12 tests and no `tests/` folder. Sync, CalDAV and publishing build every address with it. The untested parts are `normalize_path_segments` (`src/url.rs:1051`, hand-written index arithmetic over `out_buf`), the `%`-recoding loop (`url.rs:185-258`, which reads `input[i + 1]`/`input[i + 2]`), `encode_query_value` (`src/query.rs:13`), inet_aton forms in `parse_ip4` (`url.rs:957`) and punycode/IDNA (`src/idna.rs`).
  - **Done when:** These paths have property tests and fixed tests that pin the current Qt-compatible behaviour. Any mismatch the tests find is fixed or written down as a known difference.
  - **Tests:** Proptests:
    - remote-path normalisation matches the RFC 3986 §5.2.4 `remove_dot_segments` reference and is idempotent;
    - `from_percent_encoding(to_percent_encoding(s)) == s` for any UTF-8, including `ąćęłńóśźż`;
    - `encode_query_value` is idempotent, and no input (`%`, `%4`, `%zz`, `%e2%82`) panics;
    - `punycode_decode(punycode_encode(x)) == x`.

    Fixed cases: `127.1`, `0x7f.1`, `2130706433` and `0177.0.0.1` all give `127.0.0.1`; `..` above the root; `//a//../b`. Run `cargo test -p brulion-qurl`.

- **[TEST] Harden brulion-qtjson with parse fuzzing, nesting limits and number round trips** *(proposed by audit-2-rust-storage-sync, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-qtjson/`
  - **Problem:** 1.2k LOC, 14 tests plus an oracle file. Untested: the recursive descent up to `NESTING_LIMIT` 1024 (`src/parse.rs:6,157-223`) on small thread stacks (Android worker threads), `\u` escapes with lone or reversed surrogates (`parse.rs:380-425`), BOM edge cases (`parse.rs:109`), and the hand-written shortest-number formatter (`src/write.rs:139-195`, `decpt` branches).
  - **Done when:** Parsing arbitrary bytes never panics. Nesting depths 1024 and 1025 parse and fail as documented on a 256 KiB thread. Writing every finite `f64` and parsing it back gives the same value.
  - **Tests:** Proptests: `parse(arbitrary bytes)` never panics; `parse(write(v)) == v` for generated values (Polish keys, `\ud83d\ude00`, lone `\ud800`); `write(Double(d))` parses back to `d` exactly (including subnormals, 1e21, 1e-7, −0.0). A `std::thread::Builder::stack_size(256 * 1024)` test at depth 1024. Run `cargo test -p brulion-qtjson`.

- **[TEST] Test the publish folder backend's path safety and symlinked target folders** *(proposed by audit-2-rust-storage-sync, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-publish/`
  - **Problem:** `src/backend_folder.rs:28` (`is_safe_relative`) is the only guard on writes (`backend_folder.rs:184`) and deletes (`:196`), and it has no table test. `walk()` (`:39-58`) does not follow symlinked folders when listing, but writes go through them: `{root}/assets/x.html` follows an `assets → /elsewhere` link. The target folder may be a Syncthing folder, and Syncthing syncs symlinks as symlinks on Unix. The WebDAV and OCS backends (`backend_webdav.rs`, `ocs.rs`, 1.2k LOC) also lack conflict and partial-failure tests.
  - **Done when:** `is_safe_relative` has a full case table. Publishing to a folder never writes or deletes through a symlinked folder below the root; such entries are skipped and reported. WebDAV partial failures leave a manifest that matches what was really written.
  - **Tests:** A table for `..`, `a/../b`, `/x`, `C:x`, `a\\b`, `.git/x`, `.nojekyll`, `ż/ółw.html`. A tempdir test where `assets` is a symlink to an outside dir: before the fix the file lands outside; after, nothing does (Unix only, `#[cfg(unix)]`). A mock WebDAV test where the 3rd PUT gets 507: the report lists the failure and the manifest omits that file. Run `cargo test -p brulion-publish`.

- **[TEST] Cover brulion-caldav incremental sync edge cases against a mock server** *(proposed by audit-2-rust-storage-sync, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-caldav/`
  - **Problem:** 13.7k LOC and 134 tests. Untested:
    - events: in `calendarsync.rs:1508-1600` (changes → multiget → token), `fetch` leaves out members the server no longer has (`client.rs:914-916`), and the token still advances;
    - safety guard: `empty_guard` only fires when the listing is completely empty and more than 5 resources are known (`calendarsync.rs:1544`), whereas tasks use `> 5.max(tracked / 2)` (`tasksync.rs:689`);
    - refused token: 403/409 `valid-sync-token` falls back to a full listing (`client.rs:1111`);
    - escaping: `sync_collection` escapes the token (`davxml.rs:291`).
  - **Done when:** Each of these has a test that pins its behaviour. The difference between the event and task deletion guards is either intended and documented, or made consistent.
  - **Tests:** Using the crate's mock transport:
    - a href changed in sync-collection but answered 404 in multiget: no panic, the old copy goes at the next sync;
    - 409 `valid-sync-token`: a full re-list, and no local deletions until listed;
    - a token containing `<&]]>` is escaped in the REPORT body;
    - a listing of 1 out of 500 known events: the asserted result (deleted or guarded) is documented;
    - a multiget batch failing halfway keeps the old token.

    Run `cargo test -p brulion-caldav`.

- **[TEST] Extend brulion-pdfoutline's hostile corpus to xref streams and predictors** *(proposed by audit-2-rust-storage-sync, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-pdfoutline/`
  - **Problem:** `tests/hostile.rs` runs 64 proptest cases over whole files. These branches have no targeted cases:
    - xref-stream decoding: `/W` widths clamped 0–8 and `xref_field` slicing in `src/document.rs:450-480`; `/Index` pairs with negative or huge counts (`document.rs:375-385`);
    - the PNG predictor `unpredicted` (`document.rs:486-505`), with `/Columns` up to 65536 and data shorter than a row;
    - object streams: `object_from_stream` (`document.rs:270-283`, `/First` + offset saturating) and self-referencing object streams;
    - backward scanning: `object_header_before` (`document.rs:195-210`) at offset 0.
  - **Done when:** Each branch has a crafted PDF that it handles without a panic, without unbounded allocation and in bounded time, and the proptest corpus mutates xref streams specifically.
  - **Tests:** Hand-built PDFs: `/W [8 8 8]` with a 1-byte stream; `/Index [0 2147483647]`; `/Predictor 12 /Columns 65536` on 3 bytes; an object stream whose `/First` is `-5` or `1e30`; `obj` at byte 0; an object stream that contains itself. Plus a proptest that flips bytes only inside the xref stream of a valid file (≥256 cases). Run `cargo test -p brulion-pdfoutline`.

- **[TEST] Enforce the TS-generator invariants that `brulion-rpc-tsgen` only documents** *(proposed by audit-3-rust-app-shell, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-rpc-tsgen/`.
  - **Problem:** `src/lib.rs:17-19` says "every `skip_serializing_if` on an `Option` is `Option::is_none`" and the output optionality depends on that, but nothing checks it. Today `protocol.rs` uses only `Option::is_none`, `Vec::is_empty`, `String::is_empty` and `BTreeMap::is_empty`. `members()` panics on unknown schema types (`:376`), and integers are emitted as `number` with no guard against `u64` ids above 2^53. Only 5 tests exist.
  - **Done when:** tests walk both schema contracts and fail on (a) an optional output property whose schema allows `null`, (b) any `u64`/`i64` property not on a reviewed allow-list (`*_ms`, sizes, `revision`, `serial`), (c) a `ShellEvent` or method missing from the output. Each check is shown to fail once against a deliberately broken fixture type.
  - **Tests:** `cargo test -p brulion-rpc-tsgen`.

- **[TEST] Cover `ChatSecrets`, `ChatSchedules` and `ChatControl` error paths in `brulion-app-chats`** *(proposed by audit-3-rust-app-shell, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-app-chats/` (12k LOC, 34 tests; `secrets.rs`, `schedules.rs`, `control.rs`, `lineage.rs` have no unit tests of their own).
  - **Problem:** untested transitions: `ChatSecrets::send` when `drop.write` fails (`secrets.rs:378-405`), `on_renamed` followed by `turn_ended` on the new path (whether the handed file under the old owner is discarded, `:489-501`, `:469-471`), `tick` expiry clearing `handed` (`:519-524`), `drop_client` for an unknown id, `reset` with pending requests. `ChatSchedules::load` of malformed or empty JSON and the `load→serialize` round trip (`schedules.rs:182-201`).
  - **Done when:** each listed transition has a test with a fake `SecretFs` (including a failing one) and Polish conversation names. The secret file is gone after `turn_ended`/expiry/`reset`.
  - **Tests:** `cargo test -p brulion-app-chats`.

- **[TEST] Test `brulion-app-sync` first-sync and run bookkeeping** *(proposed by audit-3-rust-app-shell, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-app-sync/`.
  - **Problem:** no test mentions `first_sync.rs` (262 LOC: `DeviceFolderFirstSync::new/start/take_events/set_store_locker`) or `types.rs`. `runs.rs` (1207 LOC) is reached by only one test file.
  - **Done when:** tests drive `DeviceFolderFirstSync` through start → events → locker present/absent on a tempdir/MemFs host, plus a `runs.rs` cancel/retry/concurrent-run case, with Polish folder names.
  - **Tests:** `cargo test -p brulion-app-sync`.

- **[TEST] Test `brulion-app-workspace-ops` replace sessions and workspace encryption end to end** *(proposed by audit-3-rust-app-shell, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-app-workspace-ops/`.
  - **Problem:** `replacesession.rs` (902 LOC) and `workspaceencryption.rs` (1909 LOC) are each covered by a single test file. Missing: replace with undo after an external edit, regex special characters with Polish diacritics, encrypt → rename → decrypt with a wrong and then the right password.
  - **Done when:** those flows have tests on the crate's fake host and check that untouched bytes and CRLF line endings are preserved.
  - **Tests:** `cargo test -p brulion-app-workspace-ops`.

- **[TEST] Cover `brulion-cli-serve` server modules that have no unit tests (hooks, terminals, hostsync, trust, usage)** *(proposed by audit-4-rust-cli-acp-plugins, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-cli-serve/`
  - **Problem:** 18.8k LOC with 76 tests. `src/hooks.rs` (427 LOC), `src/acp/terminals.rs` (459), `src/hostsync.rs` (384), `src/acp/devices.rs` (682) and `src/http.rs` (1532) have no in-file tests. `tests/hooks_and_sync.rs` has only 3 tests and `tests/acp_devices.rs` only 2. `HookServer::check_headers`/`handle_request` (`hooks.rs:270-346`) and `retry_later` rate limiting (`hooks.rs:206`) have no direct coverage for: a malformed token, a `/hooks/<token>/` trailing slash, an over-limit body (413 before the body is read), `Retry-After` values, and masking in log lines.
  - **Done when:** every listed module has deterministic tests through its R7 seams (`MemStateFs`, fake `HookAppClient`, fake clock, fake PTY spawner). This includes webhook token masking in every emitted log line, coalescing of hostsync change bursts, terminal resize/close/output-limit behaviour, and device long-poll timeouts.
  - **Tests:** extend `tests/hooks_and_sync.rs` and `tests/acp_devices.rs`, and add `tests/acp_terminals.rs`, all driven by the pure state-machine `http::Server` with a fake clock and no sockets. Command: `(cd rust && cargo test -p brulion-cli-serve)`.

- **[TEST] Test `brulion-secretdrop` lifecycle, locking and sweep edge cases** *(proposed by audit-4-rust-cli-acp-plugins, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-secretdrop/`
  - **Problem:** 345 LOC of secret-handling code with 8 tests (`tests/secretdrop.rs`). Untested paths:
    - `prepare()` re-creating the run folder after it vanished, and unlocking the old `.lock` (`src/lib.rs`, `fn prepare`);
    - `write` when `write_new_private_file` returns `Ok(false)` or `Err`, and the removal that follows;
    - `lifetime_ms` clamping (negative, above `MAX_LIFETIME_MS`, `now` near `i64::MAX`, which `saturating_add` should cover);
    - `tick` ordering of `take_expired` across several owners;
    - `discard` versus `hold` (an entry with no path);
    - `Drop` removing the folder and the lock;
    - `sweep` skipping a symlinked base or run folder, a folder whose lock is held, and an orphan `.lock` whose folder is gone.
  - **Done when:** each branch above has a test against an in-memory `SecretFs` fake that records calls, plus one `TempDir` test of the real filesystem behaviour. Every test also asserts that the secret values are registered and unregistered in the `SecretRegistry` (masking).
  - **Tests:** `rust/crates/brulion-secretdrop/tests/secretdrop.rs`. Command: `(cd rust && cargo test -p brulion-secretdrop)`.

- **[TEST] Pin `brulion-webhook` body decoding and token parsing (charset, BOM+JSON, forms, Polish cut points)** *(proposed by audit-4-rust-cli-acp-plugins, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-webhook/`
  - **Problem:** 531 LOC and 15 tests. `read_body` (`src/lib.rs:330-403`) strips the BOM for `text` (line 360-363) but passes the **raw** body, BOM included, to `brulion_qtjson::parse(body)` (line 369). Whether a BOM-prefixed JSON payload comes out as `Json` or falls back to `Text` is therefore untested and unspecified. Also untested:
    - `decode_form_part` with `%+1` (`from_str_radix` accepts a sign, which the later hex check has to reject; lines ~245-262);
    - `token_of_path` with several trailing slashes, `/xhooks/<token>`, and non-UTF-8 bytes;
    - `cut_utf8` at a `ą`/`ż` boundary at exactly `MAX_TEXT_BYTES`;
    - a quoted `charset="UTF-8"` and an unsupported `charset=latin1`;
    - `same_token` with unequal lengths.
  - **Done when:** each case has a test asserting the kind and text, and the BOM+JSON behaviour is decided and pinned (preferably parsed as JSON).
  - **Tests:** extend the crate's tests, plus a proptest that `read_body` never panics on arbitrary bytes and content types. Command: `(cd rust && cargo test -p brulion-webhook)`.

- **[TEST] Give `brulion-host` real coverage of its R7 seams** *(proposed by audit-4-rust-cli-acp-plugins, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-host/`
  - **Problem:** 469 LOC that every networked crate depends on, with only 3 tests (`src/testing.rs`). Untested: `HttpRequest::header` case-insensitivity and the first-value rule (`src/lib.rs:85`), the `Command` builder's argument order and empty args (`src/lib.rs:128-170`), and the behaviour of the scripted fakes in `testing.rs` (ordering, what happens when replies run out, recorded requests).
  - **Done when:** each public type and fake has tests of its documented contract, so downstream crate tests can rely on the fakes.
  - **Tests:** `rust/crates/brulion-host/src/testing.rs` and a new `tests/host.rs`. Command: `(cd rust && cargo test -p brulion-host)`.

- **[TEST] Unit-test the FSRS-6 / SM-2 scheduler in `fiszki` against reference vectors** *(proposed by audit-4-rust-cli-acp-plugins, 2026-12-16)*
  - **Scope:** `plugins/fiszki/` (tests only; no `.rs` change under `src/` except `#[cfg(test)] mod tests`, so `builtin/*.wasm` and `SOURCE_SHA256` stay valid. If any non-test code changes, run `scripts/build-wasm-plugins.sh` and commit `rust/crates/brulion-wasm-plugins/builtin/`.)
  - **Problem:** `plugins/fiszki/src/fsrs.rs` (443 LOC) has **zero** unit tests. It claims to be a port of py-fsrs 6.3.3 plus ts-fsrs FNV-1a/Mulberry32 fuzz (line 1). Only end-to-end `rust/crates/brulion-wasm-plugins/tests/fiszki_wasm.rs` touches it. Untested: `round_even` ties (`fsrs.rs:191-202`), `fuzz_range`/`fuzzed` when `max_interval` is 1 or 2 (`fsrs.rs:252-270`), the `review` learning-step transitions when steps shrink below `m.step` (`fsrs.rs:298-330`), an empty `relearning` (`fsrs.rs:337-343`), a negative elapsed time (clock moved back), the `osr_schedule` load-balancing search (`fsrs.rs:370-425`), and `FsrsWeights::parse` rejecting `w[20]` outside (0,1] or a non-positive initial stability.
  - **Done when:** reference vectors generated once from py-fsrs 6.3.3 and ts-fsrs `fnv1a32`/`mulberry32`, hard-coded as constants, match to 1e-9 for the four grades across new/learning/review/relearning. The edge cases above are covered.
  - **Tests:** `#[cfg(test)] mod tests` in `plugins/fiszki/src/fsrs.rs`. Command: `(cd plugins && cargo test -p fiszki)`.

- **[TEST] Unit-test `nawyki` streaks and period evaluation** *(proposed by audit-4-rust-cli-acp-plugins, 2026-12-16)*
  - **Scope:** `plugins/nawyki/` (tests only; same wasm/`SOURCE_SHA256` rule as above)
  - **Problem:** 2988 LOC with 2 native tests. `stats_of` (`plugins/nawyki/src/model.rs:261-361`), `evaluate` (`model.rs:246-259`), `effective_start` (`model.rs:216-227`) and `schedule.rs` are covered only end to end by `rust/crates/brulion-wasm-plugins/tests/nawyki_wasm.rs`. Missing cases:
    - skipped days in day schedules (they must neither break nor extend a run);
    - a `Times` week/month block that is partial because of the `MAX_COUNTED_DAYS` window (`first < from`);
    - a target lowered to 0 by skips (`excused`);
    - a habit whose `start::` lies in the future;
    - month blocks across a leap February;
    - `week_start` set to Monday versus Sunday.
  - **Done when:** each case has a test with explicit day numbers and the expected `current`/`longest`/`met`/`expected`/`due_today`.
  - **Tests:** `#[cfg(test)]` modules in `model.rs` and `schedule.rs`. Command: `(cd plugins && cargo test -p nawyki)`.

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

- **[TEST] Unit-test the WASM clock and demo seeding** *(proposed by audit-5-tauri-android-wasm, 2026-12-16)*
  - **Scope:** `src-wasm/src/clock.rs`, `src-wasm/src/demo.rs`
  - **Problem:** `clock.rs` (173 lines) and `demo.rs` (230 lines) have no unit tests. Untested: `monotonic_ms` never goes backwards when the wall clock steps back (`clock.rs:96-104`, `fetch_max`); `advance_monotonic_ms` on a fixed clock; `utc_ms_to_datetime`'s fallback for out-of-range ms (`:107-112`); `fixed_utc_ms` mapping to a UTC civil time; `seed_demo_vault` for `pl`/`en`/`de` and unknown languages (`parse_language`), with today's date used for the journal note.
  - **Done when:** Native `#[cfg(test)]` tests cover each item above, including `i64::MIN`/`i64::MAX` ms, Polish journal names with diacritics, and seeding the same vault twice being idempotent or clearly defined.
  - **Tests:** `(cd src-wasm && cargo test --locked)` plus `cargo clippy --locked --all-targets -- -D warnings`.

- **[TEST] JVM unit tests for pure Kotlin helpers that have none: WidgetDates, Automation URI building, AlarmScheduler's set merge** *(proposed by audit-5-tauri-android-wasm, 2026-12-16)*
  - **Scope:** `src-tauri/plugins/brulion-android/android/src/test/java/io/github/januszbit/brulion/android/` (new test files); a minimal pure extraction from `AlarmScheduler.kt` if needed
  - **Problem:** Nothing under `android/src/test` uses `WidgetDates`, `YmdDate`, `YmMonth` or `HmTime` (`WidgetDates.kt`, 271 lines), `Automation.requestUri` or `Automation.withParams` (`Automation.kt:69-111`), or `AlarmScheduler`. `AlarmScheduler.replaceAll`'s merge rule (`AlarmScheduler.kt:56-64`: the last duplicate wins, past entries are dropped, pending snoozes are kept unless re-sent, sorted and limited to `MAX_ALARMS`) is untested because it is inline with `Context`.
  - **Done when:** Tests cover: `YmdDate.parse` (refuses 2026-02-30, accepts 2028-02-29), `plusDays` across year and DST boundaries, `YmMonth.plusMonths(-13)`, `HmTime.parse` limits, `WidgetDates.short/long/relative` in pl/de/en with Polish genitive months (`16 grudnia`), `withParams` replacing and dropping the `vault`/`notebook` aliases, and `requestUri` length limits. `AlarmScheduler`'s merge is moved into a pure `AlarmSetPlan.merge(previous, incoming, now)` and tested (duplicates, kept snoozes, the 400 cap, `at == now` dropped).
  - **Tests:** `(cd src-tauri/gen/android && ./gradlew :tauri-plugin-brulion-android:testDebugUnitTest)`.

- **[TEST] Cover the CalDAV, GitHub and Syncthing integration logic in `integrations.rs`** *(proposed by audit-5-tauri-android-wasm, 2026-12-16)*
  - **Scope:** `src-tauri/src/integrations.rs`
  - **Problem:** The module has 5181 lines and only 5 `#[test]` functions. Pure and store-backed paths that `cargo test` can check without a device or network have no tests: `resolve_target_calendar` (`:3173-3188`: an empty id falls back to the first writable event calendar, an unknown id is an error), `apply_caldav_event_intent_in_store` (`:3192-3218`: UID generation, default addresses, outbox entry), `build_create_intent` (`:3220+`: the 09:00 default, all-day events, bad dates and times), and `collect_caldav_event_alarms` (`:3149-3169`) for a temp store across a DST change.
  - **Done when:** Tests on a `tempfile` `CalendarStore` cover each function above, with Polish event titles, malformed `date`/`start_time`, a read-only calendar refused, and alarms collected for `Europe/Warsaw` on 2026-03-29 and 2026-10-25 at the correct wall-clock times.
  - **Tests:** `(cd src-tauri && cargo test --locked integrations)`.

- **[TEST] Behavioural tests for the command palette** *(proposed by audit-6-web-core-editor, 2026-12-16)*
  - **Scope:** `web/src/shell/CommandPalette.tsx` (new `shell/CommandPalette.behaviour.test.tsx`)
  - **Problem:** The 1.3k-LOC palette is only touched by `ResponsiveAndA11y` and `designRules` render tests. Nothing tests:
    - the typed-create prefixes (`CREATE_PREFIXES`, `:148`, `:238-245`: `nowa strona Ideas` / `neue Seite …`, folded diacritics);
    - wrap-around ArrowUp/ArrowDown with an empty list (`:1168-1175`);
    - the selection reset on query change (`:904-906`);
    - `executeOption` routing (`:927+`) and its error toast (`safeRun`, `:916-925`).
  - **Done when:** These tests cover create-from-prefix in pl, en and de, keyboard wrap, Enter on an empty list doing nothing, a rejected action producing a danger toast, and the palette closing before lifecycle actions run.
  - **Tests:** `npm --prefix web run check`.

- **[TEST] Behavioural tests for the remote-control text-field helpers** *(proposed by audit-6-web-core-editor, 2026-12-16)*
  - **Scope:** `web/src/shell/ipcDomInput.ts` (new `shell/ipcDomInput.test.ts`)
  - **Problem:** `ipcDomBridge.test.tsx` has 41 cases, but none covers:
    - `deleteInField` with Ctrl+Backspace/Delete word deletion (`:426-470`);
    - surrogate-pair stepping (`:402-420`);
    - `moveCaret` with Shift selection (`:473+`);
    - `strokesForText` capitals with Shift (`:227-244`, `isUpperCaseLetter` on `Ą`/`Ż`).

    `isWordChar` (`:422-424`) treats a decomposed combining ogonek (U+0328) as a non-word character, so Ctrl+Backspace on NFD `zażółć` stops in the middle of the word. A test should pin down the intended behaviour.
  - **Done when:** These tests cover NFC and NFD Polish words, emoji ZWJ sequences, CRLF in `strokesForText`, `"Ctrl+,"`/`"Ctrl++"`/`"BackTab"` parsing, and the errors for unknown modifiers.
  - **Tests:** `npm --prefix web run check`.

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

- **[TEST] Clipper: hostile-page E2E and E2E of the packages actually shipped** *(proposed by audit-8-e2e-clipper-scripts, 2026-12-16)*
  - **Scope:** `tests/web/clipper.e2e.mjs`, `tests/scripts/tst_clipper_pack.sh`, `.github/workflows/clipper.yml`
  - **Problem:**
    - The E2E loads raw `clipper/` (`clipper.e2e.mjs:247-250`), not the Chromium manifest `clipper-pack.sh` emits (`:88-94`, with `scripts` stripped and the version rewritten).
    - The Firefox package (`:96-101`) is never loaded or linted in CI: `--lint` exists (`:128-135`), but `clipper.yml:72-74` does not pass it.
    - `tst_clipper_pack.sh` checks only versions and reproducibility, not manifest shape.
    - No test clips a hostile page. `extract.js:68-71` keeps `data:`/`vbscript:` hrefs, and only the host sanitizes `onerror`, `<iframe>`, `<svg onload>` and `<a href="javascript:">`.
    - The `heading` place, the whole-`page` kind, the `picture` menu and custom templates (`options.js:128-145`) have no E2E.
  - **Done when:**
    - The E2E unzips `dist-clipper/brulion-clipper-*-chrome.zip` and runs against it.
    - CI runs `scripts/clipper-pack.sh --lint`.
    - Manifest asserts: no `browser_specific_settings` in Chrome; no `key` or `service_worker` in Firefox.
    - A hostile Polish page clipped as article, page and selection gives notes with no raw `<script>`, `on*=`, `javascript:`, `data:text/html` or `<iframe`.
    - Clips to the heading and page targets and with a custom template are asserted byte for byte.
  - **Tests:** `bash tests/scripts/tst_clipper_pack.sh`; `scripts/clipper-pack.sh --lint`; `scripts/web-test.sh --clipper`.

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

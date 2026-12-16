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

- **[P1-BUG] `brulion-cli acp serve --nextcloud` never syncs (`NoopSyncRunner`)** *(verified from PR #755, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-cli/src/commands/serve.rs` (`NoopSyncRunner` `:964-970`, `:1322`), `rust/crates/brulion-cli-serve/src/hostsync.rs`, `nix/tests/acp-vm.nix`
  - **Problem:**
    - `serve.rs:1322` starts `HostSync` with `NoopSyncRunner` (`serve.rs:964-970`, where `start_sync` and `cancel` do nothing), so no WebDAV request ever reaches Nextcloud, the first run stays `running` forever, yet the server logs `"synced with Nextcloud"` and `services.brulion-acp.nextcloud` is documented as keeping the notebook in sync.
    - Verified in `acp-vm`: with a fake Nextcloud (nginx logging `$http_authorization`) on `127.0.0.1:8081`, zero requests arrived in 60 s.
  - **Done when:**
    - `brulion-cli acp serve --nextcloud …` runs `brulion-sync`'s real WebDAV sync engine against the configured Nextcloud folder on startup, every `--sync-interval`, and around turns.
    - `info.sync` reports real `last`/`ok`/`error` status, and sync failures are logged with their error code.
  - **Tests:**
    - Failing integration test first in `brulion-cli` / `brulion-cli-serve` against an in-process HTTP/WebDAV fake verifying upload of a new Polish note (`Zażółć gęślą jaźń.md`) and download of a remote note, plus error reporting on HTTP failure.
    - Extend `nix/tests/acp-vm.nix` with the fake Nextcloud server asserting `Basic base64(jan:<password>)` on `/remote.php/dav/files/jan/<folder>` and actual upload of the note.
    - Commands: `(cd rust && cargo test -p brulion-cli -p brulion-cli-serve)` and `nix build -L .#checks.x86_64-linux.acp-vm`.

- **[P1-BUG] Quick "publish to folder" never removes files from the previous publish, so plaintext stays beside a password-protected site** *(audit W3-CRYPTO-SYNC-PUBLISH, 2026-12-16)*
  - **Scope:** `src-tauri/src/io_publish.rs` (`publish_to_folder_blocking`, `:1573-1716`)
  - **Problem:**
    - The function builds a fresh `PublishManifest` (`:1666`) and only ever writes (`write_bytes_atomic`, `:1681-1699`). It then overwrites `.brulion-publish-manifest.json` (`:1707`).
    - It never reads the previous manifest and never deletes anything. This is the default `local` path from `SettingsView.tsx:2375`.
    - Trigger:
      1. Publish the whole notebook publicly to `~/strona`. This writes `Prywatne.html`, `Projekty/Plan.html` and a full-text `search-index.js`.
      2. Mark `Prywatne.md` `publish: false`, enable the password and publish again to `~/strona`.
      3. The sealed `index.html`, `p/*` and `f/*` are added, but all the old plaintext pages and `search-index.js` stay readable.
    - The only test (`:3426`) uses two separate folders.
  - **Done when:**
    - A republish into the same folder deletes every file listed in the previous manifest that the new build lacks, and prunes folders left empty.
    - Files the manifest does not list survive.
    - Deletion follows the `is_safe_relative` and `refuse_links` rules of `backend_folder.rs`.
  - **Tests:**
    - First a failing Tauri test next to `:3426`: publish publicly with `Prywatne ąćęłńóśźż.md`, then mark it private and republish with a password into the same directory.
    - Assert that `Prywatne ąćęłńóśźż.html` and `search-index.js` are gone and that no file contains `Zażółć`.
    - Assert that `notatka-ręczna.txt`, which is not in the manifest, survives.
    - Command: `(cd src-tauri && cargo test --locked io_publish)`.

- **[P1-BUG] "Allow" in the desktop deletion guard disables every guard for a brand-new, unverified sync run** *(audit W3-CRYPTO-SYNC-PUBLISH, 2026-12-16)*
  - **Scope:** `src-tauri/src/sync.rs` (`sync_resolve_deletion_guard`, `:2045-2061`), `web/src/rpc/browserWebdavSync.ts` (`:1692`, the guard skip at `:2136`)
  - **Problem:**
    - `"allow"` calls `execute_sync_pass(app, Manual, true, true, false)` (`sync.rs:2052`). This sets both `confirm_deletions` and `allow_empty_side`.
    - `allow_empty_side` skips `guard_empty_sides` (`brulion-sync/src/syncrun.rs:723`). Either flag skips `guard_mass_deletion` (`syncrun.rs:962`).
    - The new pass plans from a fresh listing and never compares it with the list the user approved. The shared engine does compare: `brulion-app-sync/src/workspace_sync.rs:1344-1379` checks `expected_paths` and never sets `allow_empty_side`.
    - Trigger:
      1. Brulion holds 12 deletions from `Archiwum/` in the modal.
      2. Before the user clicks Allow, the remote base folder is renamed in Nextcloud.
      3. Allow: PROPFIND returns 404, `ensure_base` creates an empty folder (`syncrun.rs:665-675`), and both guards are off. All 40 local notes go to the trash, not the 12 approved ones.
      4. The reverse case also happens: an emptied local vault wipes the server.
  - **Done when:**
    - "Allow" passes only `confirm_deletions`.
    - The command receives the approved path list and refuses with "list changed" when the fresh plan differs.
    - The browser path gets the same check.
  - **Tests:**
    - First a failing test in the `src-tauri` folder-sync tests (`folder_sync_end_to_end_*`, `:2437`): 12 notes `Archiwum/Zażółć-ąćęłńóśźż-{n}.md`, trip the guard, empty the remote, then "allow" with the old list. Assert that 0 files are deleted and an error is returned.
    - The same scenario in `browserWebdavSync.test.ts`.
    - Commands: `(cd src-tauri && cargo test --locked sync)`, `npm --prefix web run check`.

- **[P2-BUG] Browser WebDAV sync overwrites or hard-deletes notes edited while the sync runs (no local recheck)** *(audit W3-CRYPTO-SYNC-PUBLISH, 2026-12-16)*
  - **Scope:** `web/src/rpc/browserWebdavSync.ts` (download `:2108`, merge `~:1927`, delete-local `:2189`, delete-remote 412 fallback `:2217`)
  - **Problem:**
    - Local files are read once (`vault.listFiles()`, `:1848`). After many network awaits, the code calls `vault.writeFile` or deletes with no re-check.
    - The bridge writes and deletes directly on `MemFs` (`src-wasm/src/bridge.rs:343-385`), with no trash and no history.
    - The Rust engine calls `check_local_unchanged` before each of these steps (`syncrun.rs:1537`).
    - Trigger: `Projekty/Spotkanie ąćęłńóśźż.md` is planned for download, and the user keeps typing during the GET. The autosave is overwritten by the server version. For delete-local, the fresh edit is hard-deleted.
  - **Done when:** before each write or delete, the file is re-read with `bridge.readVaultFile` and compared with the listed hash. If it differs, the path is skipped without updating its state, so the next run uploads or merges it.
  - **Tests:**
    - First a failing Vitest case in `browserWebdavSync.test.ts`: the fake `fetch` for the GET writes new bytes into the mock vault before answering.
    - Assert that the edit survives and the next run uploads it. Repeat for merge and delete-local.
    - Command: `npm --prefix web run check`.

- **[P2-BUG] "Cancel" in the deletion-guard modal fails on desktop and leaves the modal open** *(audit W3-CRYPTO-SYNC-PUBLISH, 2026-12-16)*
  - **Scope:** `src-tauri/src/sync.rs` (`sync_resolve_deletion_guard`, `:2050-2060`), `web/src/store/appStore.ts` (`resolveSyncDeletionGuard`, `:5067-5072`)
  - **Problem:**
    - The frontend sends `'cancel'` (`appStore.ts:5070`, documented in `nativeBridge.ts:2087`). The Rust side accepts only `allow` and `keep`, so `other =>` returns `Err("Invalid deletion guard decision 'cancel'…")`.
    - The `await` rejects, so `set({syncDeletionGuardOpen:false})` never runs. `void handleAction('cancel')` leaves an unhandled rejection.
    - The browser path handles cancel (`browserWebdavSync.ts:1663`).
  - **Done when:**
    - Desktop `cancel` clears the vault's pending deletions and returns a not-run result.
    - The modal closes, and it also closes when the call fails.
  - **Tests:**
    - A Rust test that `"cancel"` is accepted and clears the pending deletions.
    - A Vitest test where `syncResolveDeletionGuard` rejects: the modal closes and no unhandled rejection is left.
    - Commands: `(cd src-tauri && cargo test --locked sync)`, `npm --prefix web run check`.

- **[P2-BUG] Protected publish draws a new random salt every run, so incremental publish re-uploads and re-deletes the whole site** *(audit W3-CRYPTO-SYNC-PUBLISH, 2026-12-16)*
  - **Scope:** `src-tauri/src/io_publish.rs` (`salt: Vec::new()` at `:1557`, `:1629`, `:2300`), `rust/crates/brulion-publish/src/target.rs` (`ensure_protect_salt`, `:420`), `site.rs:233-239`
  - **Problem:**
    - With an empty salt, `protect_site` draws a random one (`protect.rs:418-429`).
    - The crate already has a persistent `PublishTarget::protect_salt` and `ensure_protect_salt`, but `src-tauri` never calls them.
    - File names are `HMAC(K(password, salt), path)`, so every `p/*.html` and `f/*` changes on every publish. WebDAV, GitHub and folder targets upload and delete everything; on GitHub that is a full-site commit each time.
    - The reader's remembered key (`brulion-key:<salt>`) stops matching, so readers must type the password again.
  - **Done when:**
    - A protected saved target gets its salt once through `ensure_protect_salt` and persists it in its settings.
    - A second publish with no changes reports 0 uploaded and 0 deleted.
    - A password change gives new names.
  - **Tests:**
    - First a failing test: build a protected site twice with the same target and password `zażółć`. Assert identical paths and sha256.
    - Assert that a different password gives different paths.
    - Command: `(cd src-tauri && cargo test --locked io_publish)`.

- **[P2-BUG] After a partly failed publish or unpublish, Tauri discards the updated manifest, so already-uploaded files stay online for good** *(audit W3-CRYPTO-SYNC-PUBLISH, 2026-12-16)*
  - **Scope:** `src-tauri/src/io_publish.rs` (`if res.ok { save_target_manifest(...) }` at `:2959` for publish and `:3057` for unpublish)
  - **Problem:**
    - Backends fill `report.manifest` with what was really written, even on failure, and set `manifest_changed` (`backend_folder.rs:276-283`, `backend_webdav.rs:144,753`).
    - The CLI (`brulion-cli/src/commands/publish.rs:949`) and `brulion-app-io/src/publishcontroller.rs:1750` save whenever `manifest_changed` is set. Tauri saves only when `ok`.
    - Trigger:
      1. WebDAV returns 507 partway through, after `Szkic ąę.html` was uploaded.
      2. Mark that page private and publish again, or use Unpublish.
      3. The file is in neither the manifest nor the new build, so `plan_publish` never deletes it. A private page stays published.
  - **Done when:**
    - The manifest is saved whenever `manifest_changed` is set, regardless of `ok`. This applies to publish, unpublish and the git paths.
    - After the trigger, the next publish deletes `Szkic ąę.html`.
  - **Tests:**
    - First a failing test with a folder target where one path is blocked by a symlink, so the report has `ok=false`.
    - Assert that the saved manifest lists the files that were written, then that a republish after marking the page private deletes it.
    - Command: `(cd src-tauri && cargo test --locked io_publish)`.

- **[P2-BUG] Encrypting a page whose bytes are not valid UTF-8 destroys the original bytes irrecoverably** *(audit W3-CRYPTO-SYNC-PUBLISH, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-app-shell/src/shell.rs` (`encryption_encrypt_note`, `:8326-8357`)
  - **Problem:**
    - `vault.read_text` (`:8330`) decodes lossily, turning invalid sequences into `U+FFFD` (`brulion-vault/src/util.rs:207`). The page is then encrypted (`:8340`).
    - The original is removed with `remove_permanently` (`:8353`), so it never reaches `.trash`.
    - `purge_plaintext_traces` (`:8357`) also deletes the history snapshot of the original bytes.
    - The project already protects against this for ordinary rewrites (`brulion-notebook/src/pages.rs:98` `holds_utf8`).
    - Trigger: `Hasło.md` in CP1250, `Za\xbf\xf3\xb3\xe6 g\xea\x9cl\xb9 ja\x9f\xf1\n`, encrypted with "Encrypt page…". Only the `U+FFFD` text survives, and there is no copy anywhere.
  - **Done when:**
    - Non-UTF-8 bytes (checked with `read_binary` + `from_utf8`) make `encryption.encryptNote` refuse.
    - On refusal it writes no `.mdenc`, leaves the `.md` byte-identical and keeps its history.
    - UTF-8 pages, with or without a BOM and with LF or CRLF, behave as they do now.
  - **Tests:**
    - First a failing test in `brulion-app-shell/tests/encrypt_note_history_purge.rs` (`MemFs`): seed the CP1250 bytes above and encrypt with password `hasło-żółć-123`.
    - Assert an error, no `.mdenc`, unchanged bytes and unchanged `history.list`.
    - Control case: `Zażółć gęślą jaźń\r\n` encrypts and decrypts back byte-for-byte.
    - Command: `(cd rust && cargo test -p brulion-app-shell --test encrypt_note_history_purge)`.

- **[P2-BUG] "Encrypt selection" leaves the selected plaintext in the page's local version history** *(audit W3-CRYPTO-SYNC-PUBLISH, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-app-shell/src/shell.rs` (`encryption_encrypt_inline`, `:8500-8557`; the write at `:8789-8790`), `brulion-vault/src/vault.rs:1490-1499`
  - **Problem:**
    - The inline write goes through `set_history_reason("edit")` + `write_text`. `write_text` calls `snapshot_cached` with the old content first (`vault.rs:1499`), and nothing purges it.
    - Whole-page encryption does purge the history (`shell.rs:8357`, `docs/SYNC-ENCRYPTION.md`). The guide (`docs/guide/en/Privacy and encryption.md:39`) names only backups, other devices and the server as keeping old text, not this device's history.
    - Trigger:
      1. `Finanse.md` holds `Hasło do banku: Zażółć-1234`, and the last snapshot is more than 300 s old (`history.rs:768-775`).
      2. Encrypt that selection.
      3. `history.read` of the new snapshot returns the password in plain text.
  - **Done when:**
    - After `encryptInline` over a range, no snapshot of that page contains the encrypted fragment: the snapshots are purged or rewritten.
    - Other pages' histories are untouched.
    - Encrypting without a range (the text is appended from the dialog) is unaffected.
  - **Tests:**
    - First a failing test next to `tests/encrypt_inline.rs`, with the `DeviceStateConfig` harness and `FixedClock` moved forward more than 5 minutes.
    - Assert that neither `history.read` nor any file under `history/` contains `Zażółć-1234`.
    - Assert that `ąćęłńóśźż` is still in the page.
    - Command: `(cd rust && cargo test -p brulion-app-shell --test encrypt_inline)`.

- **[P2-BUG] Logging a gym set and checking tasks off in the Android widget rewrite a CRLF note as LF** *(audit W3-SHELL-EDITOR-ACP-TAURI, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-app-shell/src/gym.rs` (`log_gym_set`, `:174-220`), `rust/crates/brulion-app-shell/src/widgets_bridge.rs` (`apply_widget_inbox`, `:322-335`)
  - **Problem:**
    - `gym.rs:175` splits the whole daily note with `existing.lines()`, which strips `\r\n`. When the day already has a `#trening`/`#workout` block, `gym.rs:216` joins it back with `lines.join("\n")`, converting the whole CRLF journal (from Windows, Obsidian, or Syncthing) to LF.
    - `widgets_bridge.rs:322-335` does the same for every `done_keys` entry from the Android widget (`text.lines()` then `lines.join("\n")`).
    - This violates the `CLAUDE.md` invariant ("Content edits… preserving line endings and untouched bytes byte-for-byte") and causes full-file sync churn across devices.
  - **Done when:** Both paths modify only the affected line or insert the new line using the note's own line ending (`detect_eol`, `split_lines` from `brulion-notebook`, as `append_block` does). Every untouched byte, including `\r\n` endings and trailing-newline presence, stays byte-identical.
  - **Tests:**
    - Failing regression tests first:
      - In `gym.rs`: a journal `"- Trening #trening\r\n  - [ ] [[Przysiad]] 60 kg 5×5\r\n- Zażółć gęślą jaźń\r\n"`, then two `log_gym_set` calls for `Przysiad`. Assert every line ends in `\r\n` and `Zażółć gęślą jaźń` is byte-identical.
      - In `widgets_bridge.rs`: a CRLF note with `- [ ] Kupić żółty ser` plus a done key `path:1`. Assert only that line changed and all line endings remain `\r\n`.
    - Command: `(cd rust && cargo test -p brulion-app-shell gym widgets)`.

- **[P2-BUG] Automation and Chat Hook output into the journal: a failed read wipes the note, the write is blind and mixes in LF** *(audit W3-SHELL-EDITOR-ACP-TAURI, 2026-12-16)*
  - **Scope:** `src-tauri/src/automation.rs` (`write_automation_output_to_vault`, `:1343-1413`), callers in `automation.rs` and `src-tauri/src/services.rs:1501`
  - **Problem:**
    - `automation.rs:1394` uses `vault.read_text(&target_path).unwrap_or_default()`. If reading an existing note fails (I/O error, Windows lock, >1 GiB `MAX_READ_BYTES`), `existing` silently becomes `""` and `:1405` overwrites today's whole journal with only the new section (unlike `add_tag_to_note` at `:2821`).
    - `:1405` is a blind `write_text` from a separate `Vault` instance with no compare-and-swap, losing concurrent user edits (`write_text_if_unchanged` is already used at `:2867`).
    - `:1402` uses `format!("{}\n\n{section}\n", existing.trim_end())`, mixing LF into CRLF journals and stripping trailing whitespace.
  - **Done when:** A failed read of an existing file returns `Err` and writes nothing; appending uses `brulion_notebook::append_block` (preserving EOL and BOM); writing uses `write_text_if_unchanged` and retries or returns `Err` on `Changed`; creating a new note works as before.
  - **Tests:**
    - Failing Rust tests first in `src-tauri/src/automation.rs`:
      - CRLF journal `"- Zażółć gęślą jaźń\r\n"` + output produces only `\r\n` endings.
      - Existing unreadable journal (Unix `chmod 000`) returns `Err` and leaves file bytes unchanged.
      - Concurrent modification between read and write is not blindly overwritten.
    - Command: `(cd src-tauri && cargo test --locked automation)`.

- **[P2-BUG] Source mode autosave silently overwrites outside edits (sync, agent, hook) that arrive while typing** *(audit W3-SHELL-EDITOR-ACP-TAURI, 2026-12-16)*
  - **Scope:** `web/src/views/PageView.tsx` (source-session effect `:876-910`, debounce `:912-933`, `persistSourceContent` `:620-664`), `web/src/store/appStore.ts` (`savePageContent`, `:4279-4292`)
  - **Problem:**
    - An outside change (Syncthing, AI agent, `page.append`, Chat Hook) causes `refreshCoreData` to replace `activePage`.
    - While the Source draft is `dirty`, `PageView.tsx:893-899` sets `session.savedContent = nextContent` (forgetting the draft's base) and keeps the draft.
    - After 450 ms, debounce calls `savePageContent(pageId, draft)`, which calls `page.write` without `baseContent` (`appStore.ts:4292`), bypassing the conflict check in `shell.rs:4831-4840`.
    - Result: outside text disappears from disk with no conflict or toast.
  - **Done when:** Source-mode saves pass `baseContent` (the content the draft is based on, prior to the outside change). On `page_conflict`, the outside edit is preserved via 3-way merge or a conflict notice/dialog showing both versions. Normal saves without outside edits work as before.
  - **Tests:**
    - Failing Vitest test first in `web/src/views/PageView.test.tsx`: type into Source draft (`Zażółć gęślą jaźń`), before debounce fires swap `activePage.content` to a version with `- Notatka z telefonu: żółw`, advance timers, assert `page.write` sends `baseContent` and the outside line is preserved (merged or surfaced as conflict).
    - Command: `npm --prefix web run check`.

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

- **[TEST] Add native unit tests for the `silownia` workout parser, weight and units** *(proposed by audit-4-rust-cli-acp-plugins, 2026-12-16)*
  - **Scope:** `plugins/silownia/` (tests only; same wasm/`SOURCE_SHA256` rule)
  - **Problem:** 6431 LOC. All 9 native tests are in `media.rs`. `parser.rs`, `workout.rs` (rest clamp `workout.rs:372`), `weight.rs`, `util.rs` (number formatting `util.rs:62`, month parse `util.rs:326` with an `unwrap_or(1)` fallback) and `commands.rs` (`clamp(1.0, 2000.0)` at line 384) have none.
  - **Done when:** the set/rep/weight line formats (including the decimal comma `72,5 kg`), malformed lines, the unit and decimal formatting edges and the month/date parsing have direct tests.
  - **Tests:** `#[cfg(test)]` modules per file. Command: `(cd plugins && cargo test -p silownia)`.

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

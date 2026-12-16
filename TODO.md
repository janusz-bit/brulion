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

- **[P1-BUG] Enforce ACP device scopes on agent streams, session turns and project git/worktree endpoints** *(verified by AUDIT W2-SEC, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-cli-serve/src/acp/host.rs`, `rust/crates/brulion-cli-serve/tests/acp_host.rs`, `docs/CLI.md`, `docs/CODE.md`
  - **Problem:** `acp grant <device> see` / `acp revoke <device> --scope start` are documented (`docs/CLI.md` "Scopes", `docs/CODE.md` §5) as limiting what a paired device may do, with "a request beyond its scopes: 403 `scope`". Only `chats/*` (`scope_for`) and terminals (`open_terminal` needs `start`, `host.rs:6591`; `terminals/<t>/*` at `host.rs:3425`) check them. The following are dispatched with no scope check:
    - `POST streams` (`host.rs:3405` → `open_stream`, `host.rs:3747`) starts an agent process that runs commands as the server's user.
    - `POST streams/<s>/send` forwards any JSON-RPC to the agent, including `session/prompt` and permission answers.
    - `DELETE sessions/<s>/turn` (`host.rs:3411`) cancels a turn.
    - `POST projects/<id>/commit|push|pr|revert` and `POST projects/<id>/worktrees` (`host.rs:3419` → `projects_request`, `host.rs:6637`; this function does not even receive `who`).
    - `GET projects`, `projects/<id>/changes|diff|branches`.

    PoC: pair device A, run `acp grant <A> ""` (no scopes). Its token still gets `201`/`200` from `POST /acp/v1/streams {"agent":"…"}`, then `streams/<s>/send` with `session/new` + `session/prompt`. It also gets `200` from `POST /acp/v1/projects/<id>/revert`. `on_headers` only authenticates and checks the method, never the scope.
  - **Done when:**
    - `POST streams` and `POST projects/<id>/worktrees` need `start`.
    - `streams/<s>/send`, `DELETE sessions/<s>/turn` and `projects/<id>/commit|push|pr|revert` need `steer`.
    - `streams/<s>/receive`, `GET sessions/<s>/turn` and `GET projects…` need `see`.
    - A missing scope answers 403 `{"error":"scope", …}` naming it, consistent with `scope_for`.
    - The `host` own-app identity stays limited as today.
    - Docs (`docs/CLI.md`, `docs/CODE.md`) list which scope each endpoint needs.
  - **Tests:** in `tests/acp_host.rs`:
    - Pair a device named `Telefon Zażółć`, then `acp_grant(.., "")`.
    - Assert 403 `scope` for `POST streams`, `streams/<s>/send`, `DELETE sessions/<s>/turn`, `POST projects/<id>/commit` (message `poprawka ąćęłńóśźż`), `/push`, `/pr`, `/revert`, `/worktrees`.
    - Grant `see` only: GET endpoints answer 200 and mutating ones 403.
    - Grant `see,steer`: send/commit are allowed and `POST streams`/`worktrees` are 403.
    - Grant all three: everything succeeds.
    - Verify the tests fail on current `main` (they return 200/201).

- **[P1-BUG] Desktop MCP HTTP server accepts cross-site (CSRF) JSON-RPC writes and bypasses the app lock** *(verified by AUDIT W2-SEC, 2026-12-16)*
  - **Scope:** `src-tauri/src/services.rs` (`handle_mcp_http_stream`, MCP tool dispatch), `src-tauri/src/paths.rs` (MCP config defaults)
  - **Problem:**
    - `handle_mcp_http_stream` (`services.rs:1167`) checks only the Host allow-list and, if set, a bearer password. Defaults are `password: ""`, `read_only: false` (`paths.rs:1119-1128`).
    - It never checks `Origin` or `Content-Type`, and it parses any body as JSON on any path and method.
    - A web page can therefore send a "simple" CORS request with no preflight: `fetch("http://127.0.0.1:<port>/mcp",{method:"POST",mode:"no-cors",body:'{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"append_daily","arguments":{"text":"…"}}}'})`. The browser sends `Host: 127.0.0.1:<port>`, which passes `is_allowed_http_host`, and `append_daily` (`services.rs:1024`) writes attacker Markdown into today's journal.
    - `append_daily` writes via `write_automation_output_to_vault` (its own `Vault`, not `backend.dispatch`), so the app-shell lock is not applied.
  - **Done when:**
    - Requests carrying an `Origin` header that isn't explicitly allowed are refused with 403.
    - A POST must be `Content-Type: application/json` (otherwise 415), and only `POST /mcp` is dispatched.
    - Writes are refused while the app is locked.
    - Preferably a password is generated on first enable, as the hook server does.
  - **Tests:** a unit test over `handle_mcp_http_stream` with an in-memory/loopback `TcpStream` pair:
    - `Origin: https://evil.example` + `text/plain` body calling `append_daily` with `"Zażółć gęślą jaźń <img src=x onerror=alert(1)>"` → 403, and the journal file is unchanged.
    - The same request without `Origin` but with `text/plain` → 415.
    - `application/json` without `Origin` → 200 and the text appended.
    - The locked state → error and the file is unchanged.
    - Confirm the first case writes the journal on current `main`.

- **[P1-BUG] "Add tag" automation rule appends raw text to encrypted `.mdenc` notes (corrupts them) and races autosave; text templates leak decrypted plaintext** *(verified by AUDIT W2-SEC, 2026-12-16)*
  - **Scope:** `src-tauri/src/automation.rs` (vault rule actions), `src-tauri/src/commands.rs` (`extract_vault_automation_events`)
  - **Problem:**
    - `commands.rs:239-283` emits NoteEdited/TagAdded events for every `page.write`/`editor.command`, with `page_path` and `text` taken from the result/params `content`.
    - For an encrypted note, `page.write` takes plaintext and encrypts it itself (`brulion-app-shell/src/shell.rs:4842-4852` `encrypt_and_write_unlocked_note`), so the event text is decrypted plaintext.
    - `VaultRuleActionKind::AddTag` (`automation.rs:2752-2784`) then does `std::fs::read_to_string(abs).unwrap_or_default()` + `std::fs::write(abs, current + "\n#tag\n")` straight on disk. The `.mdenc` JSON becomes `{"version":…}\n#tag\n`, which `brulion_qtjson::parse` rejects (`GarbageAtEnd`), so the note no longer opens. The tag also sits in cleartext.
    - The write is non-atomic and outside the backend lock, so an autosave between the read and the write is lost.
    - A failed read (`unwrap_or_default`) truncates the note to `#tag\n`.
    - "Append to page", "Create task" and "Run AI prompt" substitute `{{text}}` (`automation.rs:~2703`), copying an encrypted note's plaintext into plain notes or to the AI provider.
    - No guard checks `is_encrypted_note_path`: `resolve_entry` is lexical only, and `vault_rule_matches_event` filters on folder, tag and text.
  - **Done when:**
    - Events for encrypted paths are not emitted, or carry no `text` and are skipped by every rule.
    - AddTag goes through the backend (`page.append` or a compare-and-swap write) with an atomic write.
    - A failed read is an error, never an empty default.
  - **Tests:**
    - Rule "Add tag `#ważne`" on Note edited, no folder.
    - Run the action for `Sejf/Hasła ąćęłńóśźż.mdenc` with valid encrypted JSON: the file bytes are unchanged and the action is refused or skipped.
    - Plain note `Notatka żółw.md`: the tag is appended once, the CRLF line endings are kept, and the write is atomic.
    - Read failure (missing file) → Err, no file created.
    - "Append to page" with `{{text}}` from an encrypted event → the target is not written.
    - The `.mdenc` test must corrupt the file on current `main`.

- **[P1-BUG] Windows "Open with system default" runs `cmd /C start "" <path>`, so `&`/`|`/`%VAR%` in a project file name execute commands** *(verified by AUDIT W2-SEC, 2026-12-16)*
  - **Scope:** `src-tauri/src/code_tools.rs` (IDE/open launcher, `resolve_ide_target_path`)
  - **Problem:**
    - `code_tools.rs:2389-2392` builds `Command::new("cmd").args(["/C","start",""]).arg(target)`.
    - Rust quotes an argument only if it contains a space or tab (MSVCRT rules). Its cmd-metacharacter escaping (CVE-2024-24576) applies only to `.bat`/`.cmd` programs, not to `cmd` itself.
    - `cmd.exe` re-parses the line, so a repo file `src\x&calc` (no spaces in the full path) runs `calc`; `%USERPROFILE%`-style names expand.
    - `resolve_ide_target_path` (`:2278-2303`) rejects `\`, NUL and `..`, but not `& | ^ % < >`.
    - This is also the fallback when no IDE is detected.
  - **Done when:**
    - Opening a path on Windows never goes through `cmd`: use `ShellExecuteW` via `tauri-plugin-opener`'s `open_path` or the `opener` crate (or `explorer.exe <path>`).
    - Alternatively, if `cmd` must stay, quote with `raw_arg` and caret-escape every cmd metacharacter.
  - **Tests:**
    - A pure function that builds the launcher (program + args) is unit-tested for the targets `x&calc`, `a|b`, `%PATH%`, `zażółć&echo` and `dir^x`: on Windows it never yields program `cmd`, or the yielded command line is fully escaped.
    - The existing launcher test is extended with these names.
    - On current `main` the Windows builder yields `cmd /C start "" …x&calc` unquoted.

- **[P1-BUG] Chat drawing SVG sanitizer lets HTML through via an XML processing instruction (XSS)** *(verified by AUDIT W2-UI-DATA, 2026-12-16)*
  - **Scope:** `web/src/views/ChatRichCards.tsx` (also consumed by `web/src/views/AcpSharePanel.tsx` and `web/src/shell/ChatSidePane.tsx`), plus Vitest tests
  - **Problem:** `sanitizeSvgMarkup` (`web/src/views/ChatRichCards.tsx:137-174`) parses the SVG as XML, cleans only element nodes (`sanitizeSvgNode` walks `node.children`, `:105`), and serializes back with `XMLSerializer`. That string is then injected via `dangerouslySetInnerHTML` (`:729`, `:792`), which parses it as **HTML**. XML processing instructions (and comments/CDATA) are not element nodes, so they survive unchanged: `<svg xmlns="http://www.w3.org/2000/svg"><?x > <img src=x onerror=alert(document.domain)>?></svg>` is well-formed XML, but the HTML parser ends the bogus comment at the first `>` and emits a live HTML `<img onerror=...>` (or `<iframe>`) breaking out of SVG. Prompt injection hidden in a note read by an AI agent can trigger XSS in the browser WASM build (`web/index.html`, no CSP) or beacon/phishing `<iframe>` in Tauri.
  - **Done when:** `sanitizeSvgMarkup` strips every non-element node except text (removing processing instructions, comments, and CDATA sections) — or better, renders sanitized SVG via React elements (like `SafeSvg` in `web/src/shell/RichPageBlocks.tsx`) instead of re-parsing serialized XML as HTML.
  - **Tests:** Failing Vitest tests FIRST for `sanitizeSvgMarkup` and `ChatDrawingPreview` covering the PI payload (`<?x > <img src=x onerror=alert(1)>?>`), `<?x > <iframe src=https://e.x>?>`, comment and CDATA variants, plus a valid Polish drawing `<text>Zażółć gęślą jaźń ąćęłńóśźż</text>`; assert `container.querySelector('img,iframe,[onerror]')` is `null` and valid Polish text renders intact.

- **[P1-BUG] Locking encrypted notes leaves plaintext in split pane, sidebar stack, and derived page state** *(verified by AUDIT W2-UI-DATA, 2026-12-16)*
  - **Scope:** `web/src/store/appStore.ts` (`lockEncryptedNote`, `lockVault`), plus Vitest store tests
  - **Problem:**
    - `lockEncryptedNote` (`web/src/store/appStore.ts:7543-7566`) only re-reads `activePageId`. With `pageId` undefined ("Lock all notes": `CommandPalette.tsx:957`, `AppLockModal.tsx:140`), or when the locked page is open in `splitPage` / `stackedPages` while another page is active, `splitPage` and `stackedPages[*].content` retain the decrypted plaintext on screen.
    - At `:7557`, `activePage: page ?? state.activePage` keeps the old plaintext if `page.read` fails (error converted to `null`).
    - `lockVault` (`:7384-7425`) blanks `activePage` but leaves `activePageOutline`, `activePageRichBlocks`, `activePageBacklinks`, `splitPage`, and `stackedPages` intact.
  - **Done when:** Both `lockEncryptedNote` and `lockVault` clear or re-read every store slot that can hold decrypted note content (`activePage`, `splitPage`, `stackedPages`, `activePageOutline`, `activePageRichBlocks`, `activePageBacklinks`), and a failed re-read blanks the page rather than retaining plaintext.
  - **Tests:** Failing Vitest store tests FIRST with mock transport and two encrypted pages containing `Tajne: zażółć gęślą jaźń ąćęłńóśźż` (one active, one in split pane and stack); verify `lockEncryptedNote()`, `lockEncryptedNote()` when `page.read` rejects, and `lockVault()` leave zero store fields containing the plaintext.

- **[P1-BUG] `fiszki` plugin panics on a review-log line with Polish letters near the start, trapping every flashcard view** *(verified by AUDIT W2-UI-DATA, 2026-12-16)*
  - **Scope:** `plugins/fiszki/src/storage.rs` + rebuilt built-in WASM blobs in `rust/crates/brulion-wasm-plugins/builtin/` (`scripts/build-wasm-plugins.sh`)
  - **Problem:** `parse_log_line` (`plugins/fiszki/src/storage.rs:971`) executes `let date = &line[i..i + 10];` **before** checking `b[i+4] == b'-'`, `b[i+7] == b'-'`, and `b[i+10] == b' '` (`:972`). The only prior guard (`i + 11 > b.len()`) checks byte length, not UTF-8 char boundaries. Any line like `- 2026-12-1ą powtórka` or `- aąąąąąą` in `Fiszki/Powtórki YYYY-MM` slices inside a 2-byte UTF-8 character and panics. Because `plugins/Cargo.toml:27` sets `panic = "abort"`, the WASM guest traps and breaks every flashcard view (`new_today`, stats, main view).
  - **Done when:** Separator byte checks run before slicing (or `line.get(i..i + 10)?` is used), malformed lines are cleanly skipped, and `scripts/build-wasm-plugins.sh` refreshes `builtin/fiszki.wasm` and `builtin/SOURCE_SHA256` (passing `builtin_freshness`).
  - **Tests:** Failing native unit tests FIRST in `plugins/fiszki/src/storage.rs`: `parse_log_line("- 2026-12-1ą 18:30 dobrze · nowa · x")`, `- aąąąąąą`, `- żżżżżżżżżżżż`, `-\tąćęłńóśźż ąćę`, CRLF lines return `None` without panicking, valid lines still parse, and a `LogStore` test with a mixed page succeeds.

- **[P2-BUG] `asystent` `append_to_page` writes LF line endings into CRLF notes** *(verified by AUDIT W2-UI-DATA, 2026-12-16)*
  - **Scope:** `plugins/asystent/src/tools.rs` + rebuilt built-in WASM blobs in `rust/crates/brulion-wasm-plugins/builtin/` (`scripts/build-wasm-plugins.sh`)
  - **Problem:** At `plugins/asystent/src/tools.rs:1033-1039`, `append_to_page` hardcodes `"\n"` for the separator and trailing newline and inserts AI Markdown `\n` lines raw into CRLF notes (`"a\r\nb\r\n"` → `"a\r\nb\r\nZażółć\ngęślą\n"`), violating the line-ending preservation rule in `CLAUDE.md`.
  - **Done when:** Appended text, separator, and trailing newline match the dominant/existing line ending of `before` (CRLF for CRLF notes), existing bytes remain unchanged, and `scripts/build-wasm-plugins.sh` updates `builtin/asystent.wasm` and `builtin/SOURCE_SHA256`.
  - **Tests:** Failing native unit tests FIRST for a pure helper covering LF, CRLF, CR-only, empty, and no-trailing-newline notes with Polish text `ąćęłńóśźż`, asserting exact bytes and zero lone `\n` in CRLF notes.

- **[P2-BUG] CalDAV full listing ignores a 507-truncated PROPFIND and the 50-round sync-collection cap, so items are wrongly treated as deleted or never fetched** *(verified by AUDIT W2-SEC, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-caldav/src/client.rs` (`list_all`, `ask_changes`), `rust/crates/brulion-caldav/src/calendarsync.rs` (`fetch_changes`)
  - **Problem:**
    - `list_all` (`client.rs:1028-1084`) always returns `complete: true` (`:1038`) and skips the calendar's own href without looking at its status. `ask_changes` does honour `507` on the own href (`:1139`).
    - With `complete`, `fetch_changes` (`calendarsync.rs:1533-1545`) marks every known resource missing from the listing as removed.
    - The empty-calendar guard fires only for a completely empty listing.
    - The task deletion hold (`tasksync.rs:~689`) fires only above `max(5, tracked/2)`, so a truncated listing (`<response><href>/cal/</href><status>HTTP/1.1 507 Insufficient Storage</status></response>` plus the first N members) silently drops cached events and up to half of the synced task lines.
    - Separately, when `ask_changes` stops at `s.rounds < 50` (`:1159`) while the server still reports more, the last token is saved and the rest of the changes are never fetched.
  - **Done when:**
    - `list_all` sets `complete = false` (or returns an error) when the own href's status is 507.
    - Hitting the 50-round cap returns an error and does not store the token.
    - Nothing is removed locally from an incomplete listing.
  - **Tests:** mock-transport tests in `brulion-caldav`:
    - Seed state with 8 resources, including `Spotkanie z Łucją ąćęłńóśźż.ics`.
    - A Depth:1 PROPFIND answer with 3 members + own href 507 → no resource removed and no tasks deleted. This removes 5 on current `main`.
    - A sync-collection that answers 507 more than 50 times → error, and the token is unchanged.

- **[P2-BUG] CalDAV `calendar-multiget` silently drops requested resources the server omits or returns without `calendar-data`, and the sync token still advances** *(verified by AUDIT W2-SEC, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-caldav/src/client.rs` (`fetch_next`), `rust/crates/brulion-caldav/src/calendarsync.rs` (`fetch_changes`)
  - **Problem:**
    - In the multiget branch of `fetch_next` (`client.rs:1266-1283`), a response without `calendar-data` (e.g. a 403/500 propstat) is skipped with `continue` (`:1269`). Requested hrefs absent from the 207 are never noticed.
    - The whole batch is drained and no error is returned. By contrast, the GET branch errors on any status other than 200/404/410.
    - `fetch_changes` (`calendarsync.rs:1559-1592`) therefore stores `next_token`. The changed resource keeps its stale data and ETag, and a new one is never added. The next `sync-collection` from the new token won't report it again.
  - **Done when:** after each batch, every requested path that is neither returned with data nor 404/410 yields an error, so the token is not stored, or is retried with a GET.
  - **Tests:**
    - A mock sync-collection lists `/cal/zadanie-źdźbło.ics` with a new ETag.
    - Case 1: the multiget 207 omits it → the run reports an error and `state.sync_token` is unchanged.
    - Case 2: the multiget returns it with `<status>HTTP/1.1 500</status>` and no data → same outcome.
    - Case 3: a 404 → treated as gone, and the token advances.
    - On current `main` cases 1 and 2 advance the token.

- **[P2-BUG] HTTP server buffers unbounded client bytes while a request is in flight (memory DoS through long-polls)** *(verified by AUDIT W2-SEC, 2026-12-16)*
  - **Scope:** `rust/crates/brulion-cli-serve/src/http.rs` (`Server::receive`), used by `acp serve`, `mcp serve` and `app hooks serve`
  - **Problem:**
    - `Server::receive` (`http.rs:1134-1137`) appends every byte to `c.parser.buffer` with no limit while `c.in_flight || c.awaiting_header_decision`.
    - Request timers are disarmed while a request is in flight (`arm_timer`).
    - ACP long-polls hold a request in flight for up to `max_wait_seconds` (25 s): `terminals/<t>/output?wait=25`, `streams/<s>/receive`, `devices/inbox`, `chats?wait=`.
    - Transports read sockets unconditionally (`brulion-cli/src/commands/serve.rs:885`).
    - So a paired device (or a slow pre-auth pairing-trust check) can stream gigabytes into one connection per poll, times 32 connections per peer and 128 in total, until the host (e.g. a Raspberry Pi) runs out of memory. The parser limits (`max_header_bytes`, body limit) only apply once parsing resumes.
  - **Done when:**
    - While a request is in flight, the bytes buffered beyond the current request are capped, e.g. `max_request_line + max_header_bytes + DRAIN_LIMIT`.
    - Exceeding the cap stops reading or closes the connection (`close_soon`, or 431/413 after the reply).
  - **Tests:** a unit test on `Server`:
    - Accept, feed a complete GET, take the `Request` action, and do not respond.
    - Feed 8 MiB of `ąćęłńóśźż` bytes in 16 KiB chunks.
    - Assert the parser buffer stays ≤ the cap and that the connection is closing after the cap.
    - On current `main` the buffer reaches 8 MiB.

- **[P2-BUG] Deep-link logging writes the notebook's automation `key` (and captured text) to `brulion.log` and diagnostic exports** *(verified by AUDIT W2-SEC, 2026-12-16)*
  - **Scope:** `src-tauri/src/platform_desktop.rs` (`handle_incoming_urls`), `rust/crates/brulion-log/src/redact.rs`
  - **Problem:**
    - `platform_desktop.rs:486` logs `log::info!("handling deep link: {} ({})", action.kind, action.raw_url)` for every `brulion://` URL.
    - Automation URIs carry `&key=<32 chars [a-z2-7]>` (`brulion-automation/src/uri.rs:420/481`). A valid key lets x-callback automation run without the "ask" prompt (`policy.rs:177`, `may_call_back`).
    - The redaction rules (`redact.rs:42-46`, 86) cover password/secret/token/apikey/…/`code` but not a bare `key`, and the stored key is never registered as a secret. `brulion://task?text=x&key=abcdefghijklmnopqrstuvwxyz234567` therefore lands verbatim in `brulion.log`, `diag_get_logs` and `diag_export_logs` (which users attach to bug reports), along with the captured note text.
  - **Done when:**
    - Deep links are logged without query values (kind + host/path only).
    - The `[?&;]key=` query parameter is redacted.
    - The configured automation key is registered with the log's secret list.
  - **Tests:**
    - `brulion-log` redact test: `brulion://task?text=Zażółć&key=abcdefghijklmnopqrstuvwxyz234567` → `key=***`. Check that `keyboard=pl` and `monkey=1` stay unredacted.
    - A Tauri unit test of the deep-link log-line formatter shows no key or text.
    - On current `main` the key appears in the line.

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

# To do

Actionable engineering backlog for Brulion (100% pure-Rust backend + Tauri v2 + React/TypeScript +
WebAssembly). Currently running in **full backlog mode** (bugs, features, performance, tests, and
docs; `maxConcurrent = 8` on the x86_64 workstation): the parallel hourly orchestrator works through
`## Backlog` across mutually disjoint core write scopes and stops automatically once `## Backlog` is
empty and all open PRs merge.

## Rules for AI agents

* **Follow-up bar (keep the backlog converging / anti-Hydra):** During an active orchestrator loop,
  only propose code-verified out-of-scope **P0/P1 defects** (crash, data loss/corruption,
  sync/concurrency race, security/privacy flaw, or broken build/CI/packaging) for `## Backlog` —
  always with `**Scope:**`, `file:line`, acceptance criteria, automated tests, and source
  attribution. Do not pad `## Backlog` with cosmetic polish, refactors, or speculative enhancements
  (park genuine future ideas in a paused `## Deferred Features` section when applicable). Deduplicate
  against existing entries before adding.
* **Parallel orchestrator ownership (`maxConcurrent > 1`):** When running as a parallel worker, do
  **not** edit `TODO.md` or `docs/MANUAL_CHECKS.md` in your PR (otherwise parallel PRs conflict on
  every merge); put `Implements TODO: <exact item title>` at the top of the PR body and list only
  verified out-of-scope **P0/P1 defects** under `## Follow-up TODO Proposals` (or `None verified.`).
  The orchestrator updates `TODO.md` centrally in batches after PRs merge.
* **Respect settled decisions:** Read `docs/DECISIONS.md` and `CLAUDE.md` first. Never propose
  dropped, paused, or rejected directions (C++/Qt/QML/CMake, `atrament-rs`, model fine-tuning, PR
  #55 Nix compiler flags).
* **Keep this list 100% agent-executable:** Put physical-device checks, store submissions,
  code-signing, and real third-party account checks in `docs/MANUAL_CHECKS.md` instead.

## Backlog

* **Add live remote PTY terminal support in `RemoteThreadCanvas`** *(proposed by Gemini 4 Neon in
  PR #277, 2026-12-14)*
  * **Scope:** `rust/crates/brulion-cli-serve/src/acp/host.rs`, `src-tauri/src/remote_threads.rs`,
    `web/src/views/RemoteThreadCanvas.tsx`, `web/src/i18n/{en,pl,de}.ts`, `docs/CODE-TERMINAL.md`,
    `tests/desktop/`
  * **Problem:** `web/src/views/RemoteThreadCanvas.tsx` shows a remote project's branches and
    changed files but cannot open or stream a remote PTY terminal session over
    `src-tauri/src/remote_threads.rs` and `rust/crates/brulion-cli-serve/src/acp/host.rs`.
  * **Done when:** A remote Code project opens an interactive terminal stream from mobile and
    desktop (input, output, resize, stop and reconnect handled cleanly; the host's terminal closed
    when the viewer leaves), with en/pl/de i18n and docs/CODE-TERMINAL.md updated.
  * **Tests:** Rust host tests in `brulion-cli-serve` (open, write, resize, stop, scope checks),
    Vitest for the canvas terminal, and desktop E2E.

* **Support image attachments in remote `POST /acp/v1/chats/send`** *(proposed by Gemini 4 Neon in
  PR #277, 2026-12-14)*
  * **Scope:** `rust/crates/brulion-cli-serve/src/acp/host.rs`, `src-tauri/src/remote_threads.rs`,
    `web/src/views/RemoteThreadCanvas.tsx`, `web/src/i18n/{en,pl,de}.ts`
  * **Problem:** `web/src/views/RemoteThreadCanvas.tsx` and `src-tauri/src/remote_threads.rs`
    (`chats/send`) send plain text prompts only, without forwarding attached images or screenshots
    to `rust/crates/brulion-cli-serve/src/acp/host.rs`.
  * **Done when:** A remote thread's composer attaches images, uploads them size- and
    type-validated (PNG/JPEG/WebP/GIF, a byte cap, refused otherwise with a localized message)
    through `chats/send`, and the remote transcript shows them.
  * **Tests:** `brulion-cli-serve` tests (accepted and refused uploads), `src-tauri` request-shape
    tests, and Vitest for the composer and the transcript.

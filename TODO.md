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

_No open items._

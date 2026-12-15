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

* **Split frontend bootstrap into critical first-paint RPCs and deferred hydration, and lazy-load non-initial views** *(proposed by user, 2026-12-15)*
  * **Scope:** `web/src/store/appStore.ts`, `web/src/shell/AppShell.tsx`, `web/src/shell/lazyShell.ts`, `web/src/shell/AndroidPlatformBridge.tsx`, `web/src/store/bootstrapStartup.test.ts` (do not edit `web/src/views/JournalView.tsx`, `web/src/shell/OfmBlocks.tsx`, `web/src/shell/MediaEmbedTiles.tsx`, or CSS files)
  * **Problem:** On Android WebView cold start, two frontend bottlenecks delay time-to-interactive by seconds: (1) `useAppStore.bootstrap()` (`web/src/store/appStore.ts:2689-2765`) blocks `set({ ready: true })` (leaving `<BootFrame />` on screen) behind a monolithic `Promise.all` of 24 RPC calls — including heavy non-initial-view work (`graph.data`, `calendar.range` x1–2, `tasks.list`, `tags.list`, `flashcards.due`, `habits.summary`, `canvas.read`, `attachments.list`, `backups.list`, `conflicts.list`, `agents.list`, `projects.list`, `io.formats`, `notifications.list`, `commands.list`, `extensions.list`, `spell.getConfig`, `sync.status`) all serialized through Tauri's single `Mutex<AppBackend>`; (2) `web/src/shell/AppShell.tsx:24-62` eagerly imports large non-initial views (`PageView`, `TasksView`, `SearchView`, `BasesView`, `AllPagesView`, `TagsView`, `Inspector`, `CommandPalette`, `ChatSidePane`) into the main entry JS bundle parsed before first paint, and `scheduleIdlePreload` (`web/src/shell/lazyShell.ts:87`) launches every lazy chunk simultaneously at 1200 ms.
  * **Done when:** `bootstrap()` completes Phase 1 (`ready: true`) with only the critical first-paint RPCs needed for the initial Journal/active tab and chrome (`app.bootstrap`, `tabs.state`, `settings.get`, `lock.status`, `layout.get`, `journal.list`, and `tree.list`), immediately painting the app while hydrating remaining views/metadata in Phase 2 asynchronously (with on-demand hydration when navigating to a view whose data is not yet hydrated, preserving tab restoration and all existing store contracts); heavy non-initial views (`TasksView`, `SearchView`, `BasesView`, `AllPagesView`, `TagsView`) are code-split via `lazyWithPreload`; `scheduleIdlePreload` staggers chunk preloads instead of bursting all chunks at once (and avoids eager bulk preload on Android/mobile); and startup timing marks record Phase 1 interactive time cleanly.
  * **Tests:** Add failing-first tests in `web/src/store/bootstrapStartup.test.ts` proving `ready` becomes `true` before slow/pending Phase 2 RPCs (`graph.data`, `calendar.range`, `backups.list`, `flashcards.due`, `attachments.list`) resolve, and that Phase 2 hydration populates store state afterward without races on vault switch; run `npm --prefix web run check` and `npm --prefix web run build` (verifying reduced main entry chunk size).

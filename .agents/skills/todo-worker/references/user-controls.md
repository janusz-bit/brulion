# todo-worker Phase 3: Mid-Run User Controls

- **Add urgent item:** Place the item (with `**Scope:**`) at the top of
  `## Backlog` on `<default-branch>` (direct push or PR) so the next idle
  worker claims it first.
- **Change policies (`mergePolicy`, `reviewPolicy`, `maxOwnOpenPrs`,
  `maxRepoOpenPrs`):** Update the worker prompt/config (or state it in
  `TODO.md` under `## Rules for AI agents` so every independent peer picks up
  the shared repo-wide rule automatically on its next `git fetch`!).
- **Switch to bug-fix-only / drain mode:**
  1. Move non-bug feature, enhancement, optimization, and polish items verbatim
     under `## Deferred Features (paused — bug-fix-only mode)` on
     `<default-branch>` (splitting out any real bug bundled inside a feature so
     it stays in `## Backlog`).
  2. Update `TODO.md` rules so peers only pull from `## Backlog` and admit only
     P0/P1 defects; already-open feature PRs finish naturally unless the user
     explicitly asks to close them.
- **Unblock a `tw:blocked` PR:** Only after explicit human decision, post a
  human override comment:
  ```markdown
  <!-- tw:v1 from=human family=human kind=HUMAN head=<live_sha> round=<N> max_rounds=5 -->
  Decision: <guidance for author/reviewer>
  ```
  and remove `tw:blocked`, adding `tw:changes-requested` (if author should fix)
  or `tw:needs-review` (if ready for fresh peer review).
- **Pause or stop a worker:** Cancel/disable that worker's recurring schedule
  or cloud routine/automation; close any empty `tw:in-progress` Draft PR it
  owns if you want its item released immediately.

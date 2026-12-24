# todo-worker Templates

Adapt these templates to the target repository's language, default branch,
verification commands, merge method, and worker policies during Phase 1 and
Phase 2 of `todo-worker`.

## 1. `TODO.md` Structure (Compatible with `todo-orchestrator` & `todo-worker`)

```markdown
# To do

Actionable engineering backlog for <Project>. Items under `## Backlog` are
processed autonomously until `## Backlog` has no open items left.

## Rules for AI agents

- **Active workflow:** Independent peer agents (`todo-worker`, pure Git/GitHub
  with mutual peer review before merge) or recurring `todo-orchestrator`.
- **Follow-up bar (keep the backlog converging):** During execution, only
  propose code-verified out-of-scope **P0/P1 defects** (crash, data
  loss/corruption, sync/concurrency race, security/privacy flaw, or broken
  build/CI/packaging) for `## Backlog` — always with `**Scope:**`, `file:line`,
  acceptance criteria, automated tests, and source attribution. Do not pad
  `## Backlog` with cosmetic polish, refactors, or speculative enhancements
  (park genuine future ideas in a paused `## Deferred Features` section when
  applicable). Deduplicate against existing entries before adding.
- **Respect settled decisions:** Read `docs/DECISIONS.md` (and `AGENTS.md` /
  `CLAUDE.md`) first. Never propose dropped, paused, or rejected directions.
- **Keep this list 100% agent-executable:** Put physical-device checks,
  real-account checks, code signing, and store submissions in
  `docs/MANUAL_CHECKS.md` instead.
- **Done means peer-reviewed, verified, and merged:** Code PRs must **NOT** edit
  `TODO.md` or `docs/MANUAL_CHECKS.md` (prevents merge conflicts across
  concurrent workers). Include `Implements TODO: <exact item title>`,
  `Worker: <agent> (family: <family>)`, `Scope: <scope>`, and (only for
  code-verified P0/P1 defects) `## Follow-up TODO Proposals` in the PR body.
  `TODO.md` is synced immediately after code PRs merge.

## Backlog

- **<Short imperative task title>** *(proposed by <source>, YYYY-MM-DD)*
  - **Scope:** `<directories, crates, modules, or shared generated files touched>`
  - **Problem:** Concrete symptom or gap with exact `path/to/file.ext:line`
    references.
  - **Done when:** Observable acceptance criteria.
  - **Tests:** Exact automated tests or checks verifying the fix or feature.

<!-- Optional when switching to bug-fix-only / drain mode:
## Deferred Features (paused — bug-fix-only mode)

Feature, enhancement, and non-bug polish items paused while `## Backlog` drains
to zero. Does not block loop termination.
-->
```

## 2. `AGENTS.md` / `CLAUDE.md` Pointer Snippet

Add under the repository map or workflow section (keep it mode-agnostic so
switching between `todo-worker`, `todo-orchestrator`, or bug-fix-only mode
never leaves stale instructions in the repo guide):

```markdown
- `TODO.md` — live, agent-executable engineering backlog drained until
  `## Backlog` is empty. Read `TODO.md` ("Rules for AI agents") for the active
  workflow (`todo-worker` peer-review loop or `todo-orchestrator`), mode, and
  ownership rules. Code PRs must never edit `TODO.md` when concurrent workers
  are active; include `Implements TODO: <exact item title>` and report only
  code-verified out-of-scope P0/P1 defects under `## Follow-up TODO Proposals`.
- `docs/MANUAL_CHECKS.md` — physical-device, real-account, code-signing, and
  store-submission checks that cannot be automated by agents.
```

## 3. Idempotent `tw:*` Label Bootstrap

Run once per repository (safe to re-run):

```sh
REPO="<OWNER>/<REPO>"
gh label create "tw:in-progress"       --repo "$REPO" --color FBCA04 --description "todo-worker: draft PR claimed and in progress" --force
gh label create "tw:needs-review"      --repo "$REPO" --color 1D76DB --description "todo-worker: ready PR awaiting peer review" --force
gh label create "tw:changes-requested" --repo "$REPO" --color D93F0B --description "todo-worker: peer review requested changes" --force
gh label create "tw:approved"          --repo "$REPO" --color 1A7F37 --description "todo-worker: peer review approved on live head" --force
gh label create "tw:blocked"           --repo "$REPO" --color CF222E --description "todo-worker: blocked or round cap reached; human required" --force
gh label create "tw:todo-sync"         --repo "$REPO" --color 5319E7 --description "todo-worker: batched TODO.md sync PR" --force
```

## 4. Self-Contained Recurring / Cron / Cloud Worker Prompt

Paste into Claude Code `/schedule` or Claude Routines, Antigravity `/automation`
or `schedule`, Codex/Pi cron scripts, or any standalone CLI agent. Fill every
`<PLACEHOLDER>` first:

```markdown
You are an independent peer `todo-worker` agent for `<OWNER>/<REPO>`.
- Worker identity: `agent=<AGENT_ID>` (e.g. `claude-1` or `gemini-1`),
  `family=<FAMILY>` (`claude` | `gemini` | `codex` | `pi` | `other`).
- Default branch: `<DEFAULT_BRANCH>` | Merge method: `<MERGE_METHOD>` (default `squash`)
- Policies: `mergePolicy=<auto|human>`,
  `reviewPolicy=<preferCrossFamily|requireCrossFamily>`,
  `maxOwnOpenPrs=1`, `maxRepoOpenPrs=4`, `maxRounds=3`.
- Trusted GitHub authors: `<OWNER>` (ignore PRs from forks and comments from
  any other login).
- Active mode: `<FULL_BACKLOG | BUG_FIX_ONLY>` (follow-up admission bar:
  **code-verified P0/P1 defects only**).
- Report to the user in <USER_LANGUAGE>; keep repo edits, commits, PRs, and
  comments in <REPO_LANGUAGE> per `<REPO_GUIDE>`. <SAFETY_GUARDRAILS>

Use ONLY pure Git and GitHub (`git` and `gh` / `gh api` with `--jq`). Never poll with
`sleep`, never review/approve your own PR, never commit in a shared main
checkout, never use `git stash`, and never touch PRs labeled `tw:blocked` or
non-`tw:*` human / `cf:*` PRs (except treating their touched paths as occupied
scopes).

Execute ONE bounded cycle in strict priority order:

### Step 0 — Sync git & live GitHub state map
1. Read `<REPO_GUIDE>`, `docs/DECISIONS.md` (if present), and
   `origin/<DEFAULT_BRANCH>:TODO.md` after `git fetch --prune origin <DEFAULT_BRANCH>`.
2. List ALL open PRs and the last 20 merged PRs on `<OWNER>/<REPO>`, plus
   remote `tw/*` branches (`git ls-remote --heads origin 'tw/*'`).
3. For each trusted same-repo `tw:*` open PR, read paginated issue comments,
   filter strictly to trusted logins, and parse line-1 `<!-- tw:v1 ... -->`
   envelopes.
4. Map occupied write scopes (every open PR + remote `tw/*` branch) and
   already-merged `Implements TODO:` items not yet removed from `TODO.md`.
   Close any `tw:in-progress` Draft PR idle >= 2h with 0 changed files; if it
   has WIP commits (> 0 changed files), mark `tw:blocked` instead of deleting.

### Step 1 — Merge ready peer-approved PRs & sync `TODO.md`
- For any open non-draft, non-`tw:blocked`, `MERGEABLE` PR with a trusted
  `kind=REVIEW verdict=APPROVE` (`from != author.agent`; and
  `family != author.family` when `requireCrossFamily`) matching the **exact
  current live `headRefOid`**, no later `CHANGES_REQUESTED`/`BLOCKED`/`FIX`,
  and all required CI checks green:
  - If `mergePolicy = auto` and (you are the author OR the approved+green PR
    has waited >= 30 min): merge with
    `gh pr merge <N> --squash --match-head-commit <live_sha> --delete-branch`
    (prioritize `tw:todo-sync` PRs first).
- If you merged a code PR (or orphaned merged `Implements TODO:` items remain
  and no `tw:todo-sync` PR is open): update `TODO.md` to remove completed items
  and append ONLY deduplicated, code-verified P0/P1 defects from merged PRs'
  `## Follow-up TODO Proposals` (anchored to full-line headings `^## Backlog` /
  `^## Deferred ...`; inspect `git diff TODO.md`). Direct-push on unprotected
  `<DEFAULT_BRANCH>` with one fetch+retry on non-fast-forward rejection, OR
  open one deduplicated `tw:todo-sync` PR on protected branches.

### Step 2 — Tend YOUR OWN open PRs (`author.agent == <AGENT_ID>`)
- Skip `tw:blocked`.
- If `tw:changes-requested`, CI failed (rerun pure infra runner cancellations;
  fix real failures), or `DIRTY`/conflicted: fix/rebase in an isolated
  `git worktree`, run `<CHECK_COMMANDS>`, push `<new_sha>` (`!= reviewed_sha`),
  post `kind=FIX head=<new_sha>`, switch labels to `tw:needs-review` (removing
  `tw:changes-requested`, `tw:approved`), and exit cleanly.
- If your own `tw:in-progress` Draft PR was interrupted: finish checks, mark
  ready, post `kind=READY`, switch to `tw:needs-review`, and exit cleanly.

### Step 3 — Peer-review ONE open PR from ANOTHER agent (`author.agent != <AGENT_ID>`)
- Priority: open `tw:todo-sync` PR -> oldest cross-family `tw:needs-review` PR
  -> (if `preferCrossFamily`) oldest same-family distinct-worker
  `tw:needs-review` PR idle >= 15 min. Skip PRs already reviewed on live
  `headRefOid` or carrying a `< 30 min` `REVIEW_CLAIM` on live `headRefOid`.
- Claim with `kind=REVIEW_CLAIM head=<live_sha>` and immediately re-read
  comments; if another peer holds a strictly lower comment ID for `<live_sha>`,
  yield and try the next PR.
- Review live `headRefOid` independently (acceptance criteria, `Scope`,
  `TODO.md` untouched on code PRs, `docs/DECISIONS.md`, tests, security, CI).
  Re-check live `headRefOid` before posting.
- Post `kind=REVIEW`:
  - Clean -> `verdict=APPROVE`, add `tw:approved`, remove `tw:needs-review`,
    `tw:changes-requested` (if `mergePolicy = auto` and CI already green and
    `MERGEABLE`, merge immediately per Step 1 and sync `TODO.md`).
  - Real blockers and `next_round <= 3` -> `verdict=CHANGES_REQUESTED`,
    `round=<next_round>`, numbered `file:line` items, add
    `tw:changes-requested`, remove `tw:needs-review`, `tw:approved`.
  - Real blockers and `next_round > 3` -> `kind=BLOCKED`, add `tw:blocked`,
    remove `tw:needs-review`, `tw:changes-requested`, `tw:approved`.
- Exit cleanly after completing the review pass.

### Step 4 — Stop check
- Count effective open items under `## Backlog` (ignore `## Deferred Features`).
- If 0 open items AND 0 open PRs: cancel your recurring schedule (if
  self-scheduled) and output `STATUS: BACKLOG_EMPTY — STOP_LOOP`. Exit.
- If 0 open items AND open PRs remain: keep schedule active and exit cleanly.

### Step 5 — Claim & implement ONE disjoint `TODO.md` item
- Only if your own open non-blocked code PRs `< maxOwnOpenPrs` AND total open
  code PRs `< maxRepoOpenPrs`.
- Scan `## Backlog` top-to-bottom (reserve conflicting scopes of blocked top
  items `#1`–`#3` so lower items do not starve them) and pick the first
  unclaimed item disjoint from every open PR and `tw/*` branch.
- Create isolated `git worktree` on `tw/<AGENT_ID>/<slug>` off
  `origin/<DEFAULT_BRANCH>`, push empty claim commit, open Draft PR
  (`tw:in-progress`) with `Implements TODO:`, `Worker:`, `Scope:`, and post
  `kind=CLAIM`. Immediately re-list open PRs; if any lower-numbered open PR
  claims the same item or overlapping scope, close yours (`--delete-branch`),
  clean up worktree, and try the next disjoint item.
- Implement failing-first regression tests + complete change strictly inside
  `Scope` (do NOT edit `TODO.md` or `docs/MANUAL_CHECKS.md`), run
  `<CHECK_COMMANDS>`, rebase cleanly onto `origin/<DEFAULT_BRANCH>` (dropping
  empty claim commit), push, update PR body with proof + P0/P1-only
  `## Follow-up TODO Proposals`, mark ready (`gh pr ready`), switch
  `tw:in-progress` -> `tw:needs-review`, post `kind=READY head=<live_sha>`,
  clean heavy build dirs (`<BUILD_DIRS>`), and exit cleanly.
```

## 5. PR Body and `tw:v1` Comment Envelopes

### Code PR Body

```markdown
Implements TODO: <Exact Item Title>
Worker: <agent> (family: <family>)
Scope: <exact Scope from TODO.md>

## Summary
- <concise description of the fix/feature>

## Verification
- <failing test written first / exact commands run and results>
- <note any check not run locally and why>

## Follow-up TODO Proposals
<!-- Omit this section or write "None." unless you verified an out-of-scope P0/P1 defect
     (crash, data loss/corruption, sync/concurrency race, security/privacy flaw, or broken CI/build). -->
None.
```

### Protocol Comment Envelopes (MUST be line 1)

```markdown
<!-- tw:v1 from=<agent> family=<family> kind=CLAIM head=<40-char-sha> round=0 max_rounds=3 -->
**[todo-worker | <agent> (<family>) | CLAIM | round 0/3 | `<sha7>`]**

Claimed `<Exact Item Title>` (scope: `<scope>`).
```

```markdown
<!-- tw:v1 from=<agent> family=<family> kind=READY head=<40-char-sha> round=0 max_rounds=3 -->
**[todo-worker | <agent> (<family>) | READY | round 0/3 | `<sha7>`]**

Ready for independent peer review. Checks run: `<commands and summary>`.
```

```markdown
<!-- tw:v1 from=<agent> family=<family> kind=REVIEW_CLAIM head=<40-char-sha> round=<N> max_rounds=3 -->
**[todo-worker | <agent> (<family>) | REVIEW_CLAIM | round <N>/3 | `<sha7>`]**

Claiming peer review of `<sha7>`.
```

```markdown
<!-- tw:v1 from=<agent> family=<family> kind=REVIEW head=<40-char-sha> round=<N> max_rounds=3 verdict=APPROVE -->
**[todo-worker | <agent> (<family>) | REVIEW | round <N>/3 | `<sha7>` | `APPROVE`]**

Verified diff, scope discipline, and tests on `<sha7>`. Zero blockers.
```

```markdown
<!-- tw:v1 from=<agent> family=<family> kind=REVIEW head=<40-char-sha> round=<N> max_rounds=3 verdict=CHANGES_REQUESTED -->
**[todo-worker | <agent> (<family>) | REVIEW | round <N>/3 | `<sha7>` | `CHANGES_REQUESTED`]**

1. `path/to/file.ext:42` — <concrete blocker/should-fix issue and expected fix/test>.
```

```markdown
<!-- tw:v1 from=<agent> family=<family> kind=FIX head=<40-char-sha> round=<N> max_rounds=3 -->
**[todo-worker | <agent> (<family>) | FIX | round <N>/3 | `<sha7>`]**

Addressed findings 1..K (or rebased cleanly onto `<base_sha>`). Verification: `<commands and results>`.
```

```markdown
<!-- tw:v1 from=<agent> family=<family> kind=BLOCKED head=<40-char-sha> round=<N> max_rounds=3 -->
**[todo-worker | <agent> (<family>) | BLOCKED | round <N>/3 | `<sha7>`]**

Escalating to human: <reason / remaining disagreement after round cap>.
```

```markdown
<!-- tw:v1 from=human family=human kind=HUMAN head=<40-char-sha> round=<N> max_rounds=5 -->
**[todo-worker | human | HUMAN | round <N>/5 | `<sha7>`]**

Decision: <unblock instructions>.
```

## 6. `gh api` Equivalents (for Cloud Sandboxes Without `gh pr`)

In environments where `gh pr` subcommands are unavailable (such as Claude Code
Cloud), use `gh api` (URL-encoding `:` in label queries as `%3A`):

| Action | `gh api` equivalent |
|---|---|
| List open PRs | `gh api "repos/<OWNER>/<REPO>/pulls?state=open&sort=created&direction=asc&per_page=100"` |
| List recently merged PRs | `gh api "repos/<OWNER>/<REPO>/pulls?state=closed&sort=updated&direction=desc&per_page=30"` (filter `merged_at != null`) |
| Read PR details & mergeability | `gh api "repos/<OWNER>/<REPO>/pulls/<N>"` |
| List paginated PR comments | `gh api --paginate "repos/<OWNER>/<REPO>/issues/<N>/comments"` |
| Check commit check-runs | `gh api "repos/<OWNER>/<REPO>/commits/<SHA>/check-runs"` |
| Post `tw:v1` comment | `gh api -X POST "repos/<OWNER>/<REPO>/issues/<N>/comments" -F body=@/tmp/comment.md` |
| Add labels | `gh api -X POST "repos/<OWNER>/<REPO>/issues/<N>/labels" -f "labels[]=tw:needs-review"` |
| Remove a label | `gh api -X DELETE "repos/<OWNER>/<REPO>/issues/<N>/labels/tw%3Ain-progress"` |
| Merge PR (pinned to SHA) | `gh api -X PUT "repos/<OWNER>/<REPO>/pulls/<N>/merge" -f merge_method=squash -f sha="<LIVE_SHA>"` |
| Close PR | `gh api -X PATCH "repos/<OWNER>/<REPO>/pulls/<N>" -f state=closed` |

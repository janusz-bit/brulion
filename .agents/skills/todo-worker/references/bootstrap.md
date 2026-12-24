# todo-worker Phase 1: Bootstrap (First Turn)

1. **Inspect repository, GitHub auth, and active PRs:**
   - Read `AGENTS.md` / `CLAUDE.md`, `docs/DECISIONS.md` (if present), and
     `TODO.md` (create it if absent). Identify the default branch (`main` /
     `master`), merge method (squash by default unless repo rules specify
     otherwise), whether `<default-branch>` allows direct pushes for `TODO.md`
     syncs or requires PRs, required CI/local test & lint gates, heavy build
     directories to clean, and forbidden release/deploy commands.
   - Verify GitHub access (`gh auth status` and `gh repo view --json
     nameWithOwner,defaultBranchRef`). Identify the trusted author allowlist
     (default: repository owner).
   - Ensure all 6 `tw:*` labels exist idempotently (command in
     [templates.md](./templates.md)).
   - Check `gh pr list --state open` and `git ls-remote --heads origin 'tw/*'`
     to map all active work before taking any action.
2. **Audit or verify `TODO.md` (skip if already initialized):**
   - If the repository was already initialized with `todo-orchestrator-init`
     (or already has a live-verified, `**Scope:**`-tagged `TODO.md`,
     `docs/MANUAL_CHECKS.md`, `docs/DECISIONS.md`, and mode-agnostic guide
     pointers on `<default-branch>`), skip directly to Step 3.
   - Otherwise, perform a live read-only audit of `TODO.md` against the
     codebase: drop completed/obsolete items, move non-automatable checks
     verbatim into `docs/MANUAL_CHECKS.md`, tag every remaining/new item with
     exact `**Scope:**`, `file:line`, acceptance criteria, and automated tests
     (respecting `docs/DECISIONS.md` and excluding open PRs), and add a
     mode-agnostic pointer to `AGENTS.md` / `CLAUDE.md`.
   - Land the clean bootstrap commit/PR onto `<default-branch>` (wait for CI if
     the repo has CI) before starting peer execution.
3. **Establish worker identity and loop configuration:**
   - Choose (or adopt from the user's prompt) this worker's:
     - `agent`: unique ID (`<family>-<instance>`, e.g., `claude-1`, `gemini-1`,
       `codex-1`).
     - `family`: model family (`claude`, `gemini`, `codex`, `pi`, `other`).
     - `mergePolicy`: `auto` (default — merge once peer-approved on live
       `headRefOid` + CI green) or `human` (stop at `tw:approved` and wait for
       human merge).
     - `reviewPolicy`: `preferCrossFamily` (default — cross-family first,
       same-family distinct worker after 15 min grace window) or
       `requireCrossFamily` (strictly `reviewer.family != author.family`).
     - `maxOwnOpenPrs`: default `1` (keep WIP tight so peers review and land
       fast).
     - `maxRepoOpenPrs`: optional repo-wide cap (default `4` when unspecified).
   - Configure the recurring schedule if requested (using the agent's native
     non-T3 scheduler such as Claude `/schedule` / Routines, Antigravity
     `/automation` / `schedule`, or an external cron/systemd timer with the
     self-contained prompt from
     [templates.md](./templates.md)), then execute one
     immediate Phase 2 cycle right away instead of waiting for the first tick.

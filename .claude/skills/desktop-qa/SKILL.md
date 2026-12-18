---
name: desktop-qa
description: Partially-automated, full-coverage desktop QA for Brulion (Linux, macOS, Windows via remote control). Use whenever asked to test the desktop Brulion app thoroughly, visit every window/view/Settings section/modal/option combination, check for desktop UI regressions, or audit desktop coverage without skipping screens.
---

# Brulion Desktop QA (Partially Automated, Zero-Skip Coverage)

Brulion desktop has **21 destinations**, **19 desktop Settings sections**, **28 shell overlays**,
desktop chrome surfaces (`desktop-rail`, `page-tree`, `tab-strip`, `status-bar`,
`desktop-inspector`), Focus Mode (`F8`), split panes, and multi-language / Vim / theme / density
combinations. Always run the two-stage workflow below so **no surface is silently skipped**.

Single source of truth: `tests/android/mobile-surface-manifest.json` (kept in 1:1 sync with
`DestinationKind`, `SettingsSectionId`, and `AppShell.tsx` overlays by
`tests/scripts/tst_mobile_qa_manifest.py`).

## Stage 1: Plan & Automated Desktop Sweep

1. **Inspect the desktop surface plan and pairwise matrix** (full app or one domain at a time —
   valid domains: `editor`, `planning`, `knowledge`, `settings`, `ai-extensions`, `desktop-native`):

   ```bash
   node scripts/desktop-qa-sweep.mjs --plan
   node scripts/desktop-qa-sweep.mjs --plan --domain settings
   ```

   For large audits, split work by domain instead of cramming all domains into one pass.

2. **Start an isolated desktop instance and run the automated sweep** (seeds the kitchen-sink
   Polish/EN/DE QA vault, walks all 20 automated desktop destinations, all 19 desktop Settings
   sections, desktop chrome surfaces, automated shell overlays, Focus Mode `F8`, keyboard shortcuts,
   and the 8-profile 2-way pairwise matrix across
   `theme × language × density × borderlessSheet × editorMode × vimMode`, checking `layoutHealth`
   for `render-error` and horizontal overflow, capturing PNG screenshots on Linux, and querying
   `state.qaCoverage`):

   ```bash
   scripts/app-control.sh up --name qa --size 1200x800
   node scripts/desktop-qa-sweep.mjs --run --name qa --out /tmp/brulion-desktop-qa
   node scripts/desktop-qa-sweep.mjs --check-coverage /tmp/brulion-desktop-qa/qa-report.json --strict-auto --require-pairwise
   ```

   To also test narrow/tablet/phone desktop breakpoints, start additional isolated instances with
   `--size 820x1024` or `--size 412x915` (and see `.claude/skills/mobile-qa/SKILL.md`).

   For CI / headless verification of the desktop suite itself:

   ```bash
   scripts/desktop-test.sh desktop-qa-sweep.test.mjs
   ```

3. **Read `/tmp/brulion-desktop-qa/qa-report.md`** — it summarizes automated `PASS`/`BUG`/`BLOCKED`
   results, any `layoutHealth` overflow/render-error anomalies, screenshot filenames, and the exact
   **Remaining checklist for AI agent**.

## Stage 2: Visual Review & Interactive Agent QA

1. **Inspect captured screenshots** from `/tmp/brulion-desktop-qa/*.png` (Read them directly) to
   catch visual defects automated checks miss: clipped labels, colliding toolbar controls, broken
   icons/images, poor contrast in light vs dark mode, or cramped compact density layouts.

2. **Work through the remaining `agent`-tagged items** listed under `## Remaining checklist for AI agent`
   in `qa-report.md` using `scripts/app-control.sh cli --name qa app …`:
   - Split pane (vertical/horizontal, promote, close) and multi-tab switching/stacking.
   - Deep editor interactions with Polish diacritics (`ąćęłńóśźż`), slash menu, block menu,
     tables, spellcheck suggestions, Vim motions, undo/redo, and persistence across restart.
   - Dialogs requiring interactive setup (`drawing-board`, `writing-dialog`, `chat-pane`,
     `media-fullscreen`, `logs`, `quick-capture`, `extension-settings`, `start`, `intro` via
     `scripts/app-control.sh up --no-setup`).
   - Window resize breakpoints (`1200x800`, `820x1024`, `412x915`).

3. **Verify live coverage before stopping:**

   ```bash
   scripts/app-control.sh cli --name qa app state   # inspect `qaCoverage` and `layoutHealth`
   scripts/app-control.sh down --name qa
   ```

## Reporting Rules

- Never silently omit a view, Settings section, overlay, or pairwise combination.
- Present a complete **Coverage Matrix** covering every manifest entry in scope with one of:
  - `PASS` — verified live (with screenshot or `state.qaCoverage` proof),
  - `BUG` — reproduced live with exact repro steps, screenshot/log evidence, and `file:line` root cause,
  - `BLOCKED` — cannot be tested headlessly (e.g. `device-only` OS system tray or native file dialogs), with the exact blocker reason.
- Keep temporary reports and screenshots outside the git worktree (e.g. `/tmp/brulion-desktop-qa/`).

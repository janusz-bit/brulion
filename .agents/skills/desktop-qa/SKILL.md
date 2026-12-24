---
name: desktop-qa
description: Partially-automated, full-coverage desktop QA for Brulion (Linux, macOS, Windows via remote control). Use whenever asked to test the desktop Brulion app thoroughly, visit every window/view/Settings section/modal/option combination, check for desktop UI regressions, or audit desktop coverage without skipping screens.
---

# Brulion Desktop QA (Partially Automated, Zero-Skip Coverage)

Brulion desktop has **21 destinations**, **19 desktop Settings sections**, **28 shell overlays**,
**20 desktop hover toolbars / dropdowns / popovers / context menus** (`domain: menus`), desktop
chrome surfaces (`desktop-rail`, `page-tree`, `tab-strip`, `status-bar`, `desktop-inspector`),
Focus Mode (`F8`), split panes, and multi-language / Vim / theme / density combinations. Always run
the two-stage workflow below so **no surface, hover toolbar, dropdown, popover, or context menu is
silently skipped**.

Single source of truth: `tests/android/mobile-surface-manifest.json` (kept in 1:1 sync with
`DestinationKind`, `SettingsSectionId`, `AppShell.tsx` overlays, and frontend menu `data-testid`s
by `tests/scripts/tst_mobile_qa_manifest.py`).

## Stage 1: Plan & Automated Desktop Sweep

1. **Inspect the desktop surface plan and pairwise matrix** (full app or one domain at a time —
   valid domains: `editor`, `planning`, `knowledge`, `settings`, `ai-extensions`, `menus`,
   `desktop-native`):

   ```bash
   node scripts/desktop-qa-sweep.mjs --plan
   node scripts/desktop-qa-sweep.mjs --plan --domain menus
   node scripts/desktop-qa-sweep.mjs --plan --domain settings
   ```

   For large audits, split work by domain instead of cramming all domains into one pass.

2. **Start an isolated desktop instance and run the automated sweep** (seeds the kitchen-sink
   Polish/EN/DE QA vault, walks all 20 automated desktop destinations, all 19 desktop Settings
   sections, desktop chrome surfaces, automated shell overlays, **14 automated hover toolbars,
   dropdowns, popovers, and context menus** — including `.met-img__bar` via `image-toolbar-toggle-0`,
   `Rail` hover expansion & Tab-focus tooltip `shell-rail-focus-tip`, `BlockMenu`, `SlashMenu`,
   `PageView` `...` More & Icon/Cover menus, `JournalView` date-jump popover, `TasksView`
   filter/sort panel & `TaskStatusMenu`, `CalendarView` add-event popover, `BasesView` columns
   popover, `AllPagesView` sort/filter & bulk-tag popover, `PageTree` right-click context menu, and
   `InteractiveTableBlock` column sort/filter popover — Focus Mode `F8`, keyboard shortcuts, and the
   8-profile 2-way pairwise matrix across
   `theme × language × density × borderlessSheet × editorMode × vimMode`, checking `layoutHealth`
   for `render-error`, horizontal overflow, `clippedPopups`, obscured options (`obscured: true`),
   and clean `Escape` / outside-click dismissal, capturing PNG screenshots on Linux, and querying
   `state.qaCoverage.menus`):

   ```bash
   scripts/app-control.sh up --name qa --size 1200x800
   node scripts/desktop-qa-sweep.mjs --run --name qa --out /tmp/brulion-desktop-qa
   # Targeted hover/dropdown/context-menu pass only:
   node scripts/desktop-qa-sweep.mjs --run --name qa --domain menus --no-matrix --out /tmp/brulion-desktop-qa-menus
   node scripts/desktop-qa-sweep.mjs --check-coverage /tmp/brulion-desktop-qa/qa-report.json --strict-auto --require-pairwise
   ```

   To also test narrow/tablet/phone desktop breakpoints, start additional isolated instances with
   `--size 820x1024` or `--size 412x915` (and see `.agents/skills/mobile-qa/SKILL.md`).

   For CI / headless verification of the desktop suite itself:

   ```bash
   scripts/desktop-test.sh desktop-qa-sweep.test.mjs
   ```

3. **Read `/tmp/brulion-desktop-qa/qa-report.md`** — it summarizes automated `PASS`/`BUG`/`BLOCKED`
   results (including the `Hover controls, dropdowns, popovers & context menus` table), any
   `layoutHealth` overflow/render-error/clipped-popup anomalies, the `Layout findings (DESIGN.md)`
   table (new, allowed and stale), screenshot filenames, and the exact
   **Remaining checklist for AI agent**.

## What the layout probe judges, by DESIGN.md's rule

Both sweeps read the screen through one probe, `web/src/shell/layoutProbe.ts` (desktop: `app state` →
`layoutHealth`; Android: `window.__BRULION_QA_COVERAGE__.layoutProbe()` over CDP). Each finding names
the rule it breaks; a surface with a finding that no allow-list entry excuses is a **BUG**. Judge by
these rules, named — never by "looks fine":

| Rule (DESIGN.md "Do's and Don'ts" unless noted) | Finding kind | Where it runs |
|---|---|---|
| text ≥ 4.5:1 | `contrast` | both |
| large text (24 px, or 18.66 px bold) ≥ 3:1 | `contrast` | both |
| touch targets ≥ 44 px (rows 48 on phones) | `target-size` | phone shell (`data-mobile-shell="true"`) |
| the focus ring visible on every control: the focus comes back when an overlay closes | `focus-lost` | both |
| "Folds": a control shown on hover alone is undiscoverable by sight; touch has no hover | `hover-only` | phone shell or a screen without hover |
| `docs/UI-COPY.md`: every `{placeholder}` is filled before the text is shown | `placeholder` | both |

Background it cannot resolve (a gradient, an image, a filter) is counted in
`layoutHealth.checks.contrast.unmeasured` and never passed: look at those frames yourself. A small
control read partly out of view (past the edge of a scrolling area, under a sticky bar) is no finding
but not judged either: scroll those the report lists ("Touch targets not judged",
`checks.targets.cut`) into view and read again. Popups are also judged against the fixed chrome
(status bar, the phone's pill) drawn over them and against the scrolling or clipping ancestors that
cut them off.

**Excuse a finding only in `tests/android/layout-health-allow.json`**, with the rule it breaks and a
reason that says why it is accepted (the file's loader refuses a short or repeated reason); never by
changing the probe, its thresholds or the sweep. The list only shrinks: an entry that nothing matched
fails a full run (`--check-coverage`), so delete it when the finding is fixed.

## Stage 2: Visual Review & Interactive Agent QA

1. **Inspect captured screenshots** from `/tmp/brulion-desktop-qa/*.png` (Read them directly) —
   including open-menu frames (`qa-desktop-menu-*.png`) — to catch visual defects automated checks
   miss: clipped labels, colliding toolbar controls, broken icons/images, cramped compact density
   layouts, or menus overlapping their own anchor. Contrast is measured by the probe
   (`contrast` findings, both themes): look at the frames it counted as `unmeasured`.

2. **Mandatory hover-toolbar, dropdown, popover, and context-menu review:**
   Work through the remaining `agent`-tagged `menus/*` items in `qa-report.md` (using
   `scripts/app-control.sh cli --name qa app …`):
   - Hover-revealed controls: `.met-img__bar` (verify hover, keyboard focus on `<figure>`,
     `image-toolbar-toggle-0`, and Escape/outside-click close), `Rail` hover expansion and Tab-focus
     tooltip, `LinkHoverPreview` tooltip on `[[wiki-link]]`.
   - Edge-flip & dismissal checks near bottom/right edges: `BlockMenu`, `SlashMenu`,
     `DateChipMenu`, `SpellPopover` (with Hunspell active), `TypedPropertyRow` type menu,
     `AgentsView` destination switcher (`agents-destination-menu`), and `PdfViewer` zoom menu
     (`pdf-zoom-menu`).
   - Verify zero viewport clipping (`layoutHealth.clippedPopups === []`), zero `obscured: true`
     action items, and clean `Escape` + outside-click dismissal on every popup.

3. **Work through the remaining `agent`-tagged items** listed under `## Remaining checklist for AI agent`
   in `qa-report.md` using `scripts/app-control.sh cli --name qa app …`:
   - Split pane (vertical/horizontal, promote, close) and multi-tab switching/stacking.
   - Deep editor interactions with Polish diacritics (`ąćęłńóśźż`), slash menu, block menu,
     tables, spellcheck suggestions, Vim motions, undo/redo, and persistence across restart.
   - Dialogs requiring interactive setup (`drawing-board`, `writing-dialog`, `chat-pane`,
     `media-fullscreen`, `logs`, `quick-capture`, `extension-settings`, `start`, `intro` via
     `scripts/app-control.sh up --no-setup`).
   - Window resize breakpoints (`1200x800`, `820x1024`, `412x915`).

4. **Verify live coverage before stopping:**

   ```bash
   scripts/app-control.sh cli --name qa app state   # inspect `qaCoverage` (incl. `menus`) and `layoutHealth`
   scripts/app-control.sh down --name qa
   ```

## Reporting Rules

- Never silently omit a view, Settings section, overlay, hover toolbar, dropdown, popover, context
  menu, or pairwise combination.
- Present a complete **Coverage Matrix** covering every manifest entry in scope with one of:
  - `PASS` — verified live (with screenshot or `state.qaCoverage` proof),
  - `BUG` — reproduced live with exact repro steps, screenshot/log evidence, and `file:line` root cause,
  - `BLOCKED` — cannot be tested headlessly (e.g. `device-only` OS system tray or native file dialogs), with the exact blocker reason.
- Keep temporary reports and screenshots outside the git worktree (e.g. `/tmp/brulion-desktop-qa/`).

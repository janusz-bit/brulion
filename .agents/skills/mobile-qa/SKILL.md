---
name: mobile-qa
description: Partially-automated, full-coverage mobile QA for Brulion (Android emulator/phone or phone-width desktop). Use whenever asked to test Brulion on mobile, verify every window/screen/setting/option combination, check for mobile UI regressions, or audit Android coverage without skipping views.
---

# Brulion Mobile QA (Partially Automated, Zero-Skip Coverage)

Brulion has **21 destinations**, **20 Android Settings sections**, **28 shell overlays**, **14
mobile tap/long-press/sheet menus & popovers** (`domain: menus`), mobile chrome drawers/sheets, and
native Android surfaces. Free-form clicking misses data-dependent views, contextual sheets,
popovers, and option combinations. Always run the two-stage workflow below so **no surface, menu,
sheet, or popover is silently skipped**.

Single source of truth: `tests/android/mobile-surface-manifest.json` (kept in 1:1 sync with
`DestinationKind`, `SettingsSectionId`, `AppShell.tsx` overlays, and frontend menu `data-testid`s
by `tests/scripts/tst_mobile_qa_manifest.py`).

## Stage 1: Plan & Automated Sweep

1. **Inspect the surface plan and pairwise matrix** (full app or one domain at a time — valid
   domains: `editor`, `planning`, `knowledge`, `settings`, `ai-extensions`, `menus`,
   `android-native`):

   ```bash
   node scripts/mobile-qa-sweep.mjs --plan
   node scripts/mobile-qa-sweep.mjs --plan --domain menus
   node scripts/mobile-qa-sweep.mjs --plan --domain settings
   ```

   For large audits, split work by domain (one domain per pass or parallel subagents) instead of
   cramming all 7 domains into one context window.

2. **Run the automated sweep** (seeds the kitchen-sink Polish/EN/DE QA vault, walks every reachable
   view and all 20 Android Settings sections, exercises mobile chrome/overlays, **8 automated
   mobile sheets, menus, and popovers** — `page-mobile-actions-sheet`, `block-context-menu`,
   `slash-command-menu`, `journal-jump-popover`, `tasks-filter-sort-panel`,
   `calendar-add-event-popover`, `bases-columns-popover`, and `allpages-sort-filter-controls` —
   verifying viewport bounds, zero obscured options via `elementFromPoint`, and clean dismissal,
   plus the 9-profile 2-way pairwise matrix across
   `theme × language × density × borderlessSheet × editorMode × viewport`, records uncaught JS
   errors, `render-error` fallbacks, horizontal overflow `scrollWidth > clientWidth`, screenshots,
   and `window.__BRULION_QA_COVERAGE__` including `menus`):

   - **With an Android emulator or USB phone running the E2E APK (`BRULION_ANDROID_E2E=1`):**

     ```bash
     BRULION_E2E_SERIAL=<serial> \
       node scripts/mobile-qa-sweep.mjs --android --out /tmp/brulion-mobile-qa
     # Targeted menus/sheets/popovers pass only:
     BRULION_E2E_SERIAL=<serial> \
       node scripts/mobile-qa-sweep.mjs --android --domain menus --no-matrix --out /tmp/brulion-mobile-qa-menus
     # Single domain:
     BRULION_E2E_SERIAL=<serial> \
       node scripts/mobile-qa-sweep.mjs --android --domain settings --out /tmp/brulion-mobile-qa
     ```

   - **Without an Android device (phone-width desktop via `app-control`):**

     ```bash
     scripts/app-control.sh up --name phone --size 412x915
     node scripts/mobile-qa-sweep.mjs --seed-dir <vault-folder-printed-by-up>
     ```

     Then drive the phone-width instance with `scripts/app-control.sh cli app …` and check
     `window.__BRULION_QA_COVERAGE__.snapshot()` / `--plan --platform desktop`.

3. **Check the automated coverage gate and read the generated report:**

   ```bash
   node scripts/mobile-qa-sweep.mjs --check-coverage /tmp/brulion-mobile-qa/qa-report.json --strict-auto --require-pairwise
   ```

   Read `/tmp/brulion-mobile-qa/qa-report.md` first — it lists every automated `PASS`/`BUG`/`BLOCKED`
   (including the `Hover controls, dropdowns, popovers & context menus` table), all runtime/overflow
   anomalies, the `Layout findings (DESIGN.md)` table (new, allowed and stale), every screenshot
   filename, and the exact **Remaining checklist for AI agent**.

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

1. **Inspect captured screenshots** from `/tmp/brulion-mobile-qa/*.png` (especially any `*-ERR.png`,
   open sheet/popover frames `qa-menu-*.png`, narrow `360px` / `landscape` matrix frames, light vs
   dark mode, and dense Settings/Bases/Calendar views) to catch visual defects automated assertions
   miss: clipped labels, colliding buttons, broken icons, or unreachable controls behind the soft
   keyboard. Contrast, target size, hover-only controls and controls under the bottom pill are
   measured by the probe (see the table above): read its findings before judging a frame by eye.

2. **Mandatory mobile menus, sheets, and popovers review:**
   Work through the remaining `agent`-tagged `menus/*` items in `qa-report.md`:
   - Long-press & contextual sheets: `block-context-menu` via long-press (in addition to
     `block-actions-*`), `task-status-menu` bottom sheet via long-press on task checkbox,
     `date-chip-menu` bottom sheet on due/reminder chips.
   - Popovers & dropdowns on phone width: `image-embed-toolbar` (focus / `data-bar-open="true"`
     renders statically below image without covering image content), `table-column-popover`,
     `typed-property-type-menu`, and `pdf-zoom-menu`.
   - Verify zero clipping at `360px` / `412px` / landscape, zero controls trapped behind the bottom
     pill or IME, and clean `KEYCODE_BACK` / tap-outside dismissal.

3. **Work through the remaining `agent`-tagged items** listed under `## Remaining checklist for AI agent`
   in `qa-report.md`:
   - In T3 Code with an emulator/device panel: follow active device tool rules (`device_list` →
     `device_open` → `agent-device` + `device_screenshot`).
   - Outside T3 Code / over CDP: use `tests/android/lib/app.mjs` (`BrulionApp`).
   - Test stateful interactions: editing with Polish diacritics (`ąćęłńóśźż`), persistence across
     `am force-stop`, `ShareActivity`, `brulion://` deep links, `ConflictResolverModal` (unlocked by
     the seeded `*.sync-conflict-*.md`), `DrawingBoardModal`, `PageHistoryModal`, `AppLockModal`,
     and system `KEYCODE_BACK` unwinding.

4. **Query live coverage before finishing:** read `window.__BRULION_QA_COVERAGE__.snapshot()` (including
   `menus`) and verify every surface in the chosen scope is accounted for.

## Native Mobile GUI QA (Kotlin / Jetpack Compose — paused cutover, kept green in CI)

Tauri v2 Android (`src-tauri/` + `web/`) is the active shipped mobile shell (`docs/DECISIONS.md`,
2026-12-31). Native Compose (`mobile/`, Kotlin / Jetpack Compose Multiplatform over hybrid C11 JNI:
`libbrulion_blood` + audited Rust `libbrulion_platform_ffi` via `mobile/jni/brulion_mobile_jni.c`)
is **paused for cutover** (`docs/DECISIONS.md`, 2026-12-31) while continuing to verify in CI
alongside the shipped Tauri v2 Android app. When auditing or maintaining `mobile/` (no WebView or
CDP), run:

```bash
./mobile/scripts/verify-mobile-compose.sh
(cd mobile && ANDROID_HOME="${ANDROID_HOME:-/opt/android-sdk}" gradle --no-daemon :androidApp:assembleDebug)
```

Checklist across the phone and tablet surfaces:

1. **Automated JNI, E2EE, controller & headless render suite
   (`mobile/shared/src/desktopTest/kotlin/io/github/januszbit/brulion/mobile/BrulionMobileIntegrationAndScreenshotTest.kt`):**
   - Verifies Blood fail-closed delegation (`delegate_rust_ffi`) and live audited Rust
     ChaCha20-Poly1305 + Argon2id `.mdenc` encrypt/lock/unlock roundtrip over C11 JNI.
   - Verifies `BrulionMobileController` dirty-draft protection on navigation, hardware Back
     (`navigateBack()` / `PendingMobileLeave.Back`), `+ New` (`PendingMobileLeave.CreateNewPage`),
     dirty-page resume without clobbering, modal dismissal on Back, and non-hijacking task toggles.
   - Verifies cleaned task & search text (no raw metadata emoji leakage) and pixel telemetry
     (ground/coral/ink) on every rendered PNG.
2. **Visual inspection of all 18 headless Skiko PNGs** (`mobile/build/screenshots/*.png` — Read
   every frame directly; label as `native mobile (Compose Skiko headless)` alongside commit SHA):
   - Phone Nocny 2 (`412x915 dp` @ 2x): `journal`, `editor`, `drawer`, `inspector_links`,
     `inspector_day`, `unsaved_modal`, `tasks`, `search`, `all_pages`, `agents`, `tags`,
     `calendar`, `graph`, `settings`.
   - Phone Papier 2 (`412x915 dp` @ 2x): `journal`, `editor`.
   - Tablet Nocny 2 (`820x1024 dp` @ 2x): `journal`, `editor` (top bar, dirty tree dot, Inspector
     toggle, and bottom Save/Discard toolbar).
   - Check for: touch targets `>= 44 dp` (`BrulionMobileMetrics.MinTouchTarget`), in-tree Layer 3
     modals over `scrimModal`, no duplicate journal dates in `Tasks`/`Calendar`, clean singular/plural
     copy, no unescaped hex colors parsed as `#tags`, and Nocny 2 / Papier 2 contrast (`DESIGN.md`).
3. **Android emulator/device verification:** WebView CDP (`scripts/mobile-qa-sweep.mjs`) applies to
   the shipped Tauri v2 APK; native Compose emulator tests use Android Compose Semantics / UI
   Automator when run (`native-android-e2e.yml`).

## Reporting Rules

- Never silently omit a view, Settings section, overlay, menu/sheet/popover, or pairwise combination.
- Present a complete **Coverage Matrix** covering every manifest entry in scope with one of:
  - `PASS` — verified live (with screenshot or runtime coverage proof),
  - `BUG` — reproduced live with exact repro steps, screenshot/log evidence, and `file:line` root cause,
  - `BLOCKED` — cannot be tested in this environment (e.g. `device-only` hardware/biometrics/launcher widgets), with the exact blocker reason.
- Keep temporary reports and screenshots outside the git worktree (e.g. `/tmp/brulion-mobile-qa/`).

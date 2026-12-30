---
name: Brulion — Nocny 2
description: A night notebook whose margin knows what needs you.
colors:
  ground: "#000000"
  layer-0: "#08080a"
  layer-1: "#0e0e11"
  layer-2: "#141417"
  layer-3: "#1c1c20"
  layer-4: "#26262b"
  ink: "#ededf0"
  ink-muted: "#a9a9b1"
  ink-faint: "#94949c"
  coral: "#ff7a66"
  coral-text: "#ff8a78"
  on-coral: "#1a0703"
  coral-tint: "#ff7a6624"
  margin-rule: "#ff7a666b"
  amber: "#f2b33d"
  amber-tint: "#f2b33d21"
  crimson: "#ff5d7a"
  crimson-text: "#ff6e88"
  crimson-tint: "#ff5d7a29"
  violet: "#b9a2ff"
  violet-tint: "#b9a2ff21"
  link-blue: "#86b7ff"
  green: "#7fd1a8"
  focus-blue: "#9fc3e6"
  selection: "#ff7a664d"
  paper: "#fbfcfd"
  paper-layer-0: "#e9ecf0"
  paper-layer-1: "#f0f2f5"
  paper-layer-2: "#f0f2f5"
  paper-layer-3: "#e3e7ec"
  paper-layer-4: "#d8dde4"
  paper-ink: "#1f2430"
  paper-ink-muted: "#4c5361"
  paper-ink-faint: "#5b616e"
  paper-coral: "#b8461c"
  paper-coral-text: "#a63f19"
  paper-amber: "#7d5000"
  paper-crimson: "#c01f43"
  paper-violet: "#5f3fc9"
  paper-link-blue: "#2a5fc0"
  paper-green: "#1b7046"
  paper-focus-blue: "#2f6fd0"
  syntax-keyword: "#c3a6ff"
  syntax-type: "#6fd0dc"
  syntax-function: "#86b7ff"
  syntax-string: "#9bd8a9"
  syntax-number: "#f2b33d"
  syntax-meta: "#ff8ea1"
  paper-syntax-keyword: "#6a3fd0"
  paper-syntax-type: "#09626e"
  paper-syntax-function: "#2556b0"
  paper-syntax-string: "#17653f"
  paper-syntax-number: "#7a4f00"
  paper-syntax-meta: "#ad2340"
typography:
  reading:
    fontFamily: "Brulion Literata, Literata, Georgia, serif"
    fontSize: "16px"
    fontWeight: 400
    lineHeight: 1.65
  day-heading:
    fontFamily: "Brulion Inter, Inter, system-ui, -apple-system, sans-serif"
    fontSize: "25px"
    fontWeight: 600
    lineHeight: 1.25
    letterSpacing: "-0.01em"
  page-title:
    fontFamily: "Brulion Literata, Literata, Georgia, serif"
    fontSize: "30px"
    fontWeight: 700
    lineHeight: 1.25
    letterSpacing: "-0.01em"
  title:
    fontFamily: "Brulion Inter, Inter, system-ui, -apple-system, sans-serif"
    fontSize: "17px"
    fontWeight: 600
    lineHeight: 1.25
  body:
    fontFamily: "Brulion Inter, Inter, system-ui, -apple-system, sans-serif"
    fontSize: "14px"
    fontWeight: 400
    lineHeight: 1.5
  label:
    fontFamily: "Brulion Inter, Inter, system-ui, -apple-system, sans-serif"
    fontSize: "12px"
    fontWeight: 500
    lineHeight: 1.4
  meta:
    fontFamily: "Brulion JetBrains Mono, JetBrains Mono, ui-monospace, monospace"
    fontSize: "11px"
    fontWeight: 400
    lineHeight: 1.4
    fontFeature: "tnum"
rounded:
  xs: "4px"
  sm: "7px"
  md: "10px"
  lg: "14px"
  xl: "22px"
  sheet: "28px"
  full: "999px"
spacing:
  "1": "4px"
  "2": "8px"
  "3": "12px"
  "4": "16px"
  "5": "20px"
  "6": "24px"
  "8": "32px"
  "10": "40px"
  "12": "48px"
components:
  button-primary:
    backgroundColor: "{colors.coral}"
    textColor: "{colors.on-coral}"
    rounded: "{rounded.md}"
    height: "34px"
    padding: "0 14px"
  button-primary-hover:
    backgroundColor: "{colors.coral-text}"
  button-secondary:
    backgroundColor: "{colors.layer-3}"
    textColor: "{colors.ink}"
    rounded: "{rounded.md}"
    height: "34px"
    padding: "0 12px"
  button-secondary-hover:
    backgroundColor: "{colors.layer-4}"
  button-danger:
    backgroundColor: "{colors.crimson-tint}"
    textColor: "{colors.crimson-text}"
    rounded: "{rounded.md}"
    height: "34px"
    padding: "0 12px"
  field:
    backgroundColor: "{colors.layer-2}"
    textColor: "{colors.ink}"
    rounded: "{rounded.md}"
    height: "34px"
    padding: "0 12px"
  field-page:
    backgroundColor: "{colors.layer-3}"
    textColor: "{colors.ink}"
    rounded: "{rounded.md}"
    height: "34px"
    padding: "0 12px"
  chip-due:
    backgroundColor: "{colors.layer-3}"
    textColor: "{colors.ink-muted}"
    rounded: "{rounded.full}"
    padding: "2px 9px"
  chip-reminder:
    backgroundColor: "{colors.amber-tint}"
    textColor: "{colors.amber}"
    rounded: "{rounded.full}"
    padding: "2px 9px"
  chip-overdue:
    backgroundColor: "{colors.crimson-tint}"
    textColor: "{colors.crimson-text}"
    rounded: "{rounded.full}"
    padding: "2px 9px"
  tag:
    backgroundColor: "{colors.violet-tint}"
    textColor: "{colors.violet}"
    rounded: "{rounded.full}"
    padding: "1px 7px"
  segmented:
    backgroundColor: "{colors.layer-2}"
    textColor: "{colors.ink-muted}"
    rounded: "{rounded.md}"
    height: "32px"
  segmented-selected:
    backgroundColor: "{colors.layer-4}"
    textColor: "{colors.ink}"
  tree-row:
    textColor: "{colors.ink-muted}"
    rounded: "{rounded.sm}"
    height: "32px"
    padding: "0 8px"
  tree-row-selected:
    backgroundColor: "{colors.layer-3}"
    textColor: "{colors.ink}"
  nav-pill:
    backgroundColor: "{colors.layer-2}"
    textColor: "{colors.ink-muted}"
    rounded: "{rounded.full}"
    height: "60px"
  status-bar:
    backgroundColor: "{colors.layer-0}"
    textColor: "{colors.ink-muted}"
    height: "26px"
    typography: "{typography.label}"
---

# Design System: Brulion — Nocny 2

The visual system of the remake chosen on 2026-11-30 (direction A of three; screen and flow
specification: `docs/REDESIGN.md`). It replaces Graphite and its siblings behind the setting
**"Nowy wygląd" / "New look"** until every view follows it. Tokens are normative:
`web/src/styles/tokens.css` carries them as CSS custom properties (`--brulion-*`) under the names
given in "Colors" → "In code", `rust/crates/brulion-app-ui/src/palette.rs` computes the colours,
and the React views read them with `var(--brulion-…)`.

## Overview

**Creative North Star: "The night notebook whose margin knows"**

A notebook used at night as much as by day: a true-black page where the text is the only bright
thing, and one warm light — coral — marking where you are. The copybook's red margin line is the
system's one signature: a live rule beside the text whose ticks say which blocks need you (a
reminder, an overdue task, an agent's edit, a conflict). Everything else is quiet, dense where it
helps (the desktop's tree, tabs, inspector and status bar, like an editor for code), roomy where a
thumb works (the phone's pill and sheets).

Surfaces part by shade, never by hairlines: the rail and status bar darkest, the page tree a step
up, the inspector and blocks another, menus and dialogs the lightest, each lifted further by a soft
shadow only when it floats. Reading is set in Literata — the note is a page of a book, not a form
— the interface in Inter, numbers, times and code in JetBrains Mono with tabular figures. The
light twin is cool paper (never cream) with the same roles.

What it refuses: the grey-sidebar-white-page notes app; cards with coloured icon tiles; a
dashboard of same-size cards; coral meaning "danger"; chrome stacked on chrome on the phone.

**Key Characteristics:**
- True black ground (`#000`) for the note; five near-black layers above it, separated by shade.
- One warm light: coral marks today, the current place, the primary action and the margin.
- Colour has jobs, one each: amber rings (reminders, alarms), crimson is overdue and
  destructive, violet is agents and tags, blue is links, green is synced and done.
- The live margin left of the text; on the phone the same margin, thinner.
- Literata for reading, Inter for operating, JetBrains Mono for measuring.
- Desktop: rail, tree, tabs, the note, the inspector, the status bar. Phone: the note full-bleed,
  a floating pill, the inspector as a drawer from the right edge.
- An optional outline style **Linie** (from direction B): bullets as stations, indent guides as
  lines, the day plan as one line at true scale.

## Colors

A night palette: black and five neutral steps, one coral, four job colours. The light twin keeps
every role on cool paper.

### Primary
- **Night Coral** (`#ff7a66`; text on dark `#ff8a78`; on paper `#b8461c`, text `#a63f19`): today,
  the current view's rail item and tab, the margin rule (`#ff7a66` at 42 %), the edited block's dot
  and the caret (on touch UIs a 2-px bar that breathes between full and a third, never gone: a
  caret that blinks off left a phone's edited block with "no visible caret" in round 6 of the UX benchmark), the one
  primary button of a view (dark ink `#1a0703` on it, 7.6:1; white on paper's
  `#b8461c`, 5.3:1), drop targets. Never a warning, never destructive.

### Secondary
- **Alarm Amber** (`#f2b33d`; on paper `#7d5000`): reminders and alarms only — their chips (amber
  at 13 %, paper 14 %), the margin's amber tick, the status bar's next alarm.
- **Overdue Crimson** (`#ff5d7a`, as text `#ff6e88` — 4.5:1 on a hovered row of Layer 4, a menu's
  "Delete" —; on paper `#c01f43`): overdue tasks, errors, destructive actions —
  a hue (≈ 348°) far from coral (≈ 8–16°), so "today" and "danger" never look alike. Destructive
  buttons also carry their word and a trash/x icon: colour is never the only cue.

### Tertiary
- **Agent Violet** (`#b9a2ff`; on paper `#5f3fc9`): AI agents (running, changed this, waiting for
  you), tags (as pills at 13 %), the margin's agent tick.
- **Link Blue** (`#86b7ff`; on paper `#2a5fc0`): links, underlined at 35 % with a 3-px offset; a
  missing page's link dashed.
- **Synced Green** (`#7fd1a8`; on paper `#1b7046`): synced, done chips' check, the diff's added
  lines.
- **Focus Blue** (`#9fc3e6`; on paper `#2f6fd0`): the keyboard focus ring (2 px, outside, ≥ 3:1) —
  the brand's grid blue, never coral, so a focused field never looks like an error.

### Neutral
- **Ground** (`#000000`; paper `#fbfcfd`): the note, the journal, the chat's transcript.
- **Layer 0** (`#08080a`; `#e9ecf0`): rail, status bar.
- **Layer 1** (`#0e0e11`; `#f0f2f5`): page tree, tab strip, the phone's app bar.
- **Layer 2** (`#141417`; `#f0f2f5`): inspector, calculation and code blocks, fields, the edited
  block's wash, the nav pill, the composer.
- **Layer 3** (`#1c1c20`; `#e3e7ec`): selected rows, the active tab, chips, menus (on
  paper, menus, cards and dialogs are white over the page with the Float shadow instead).
- **Layer 4** (`#26262b`; `#d8dde4`): hover and pressed, the selected segment, dialogs over menus.
- **Ink** (`#ededf0`; `#1f2430`) 18:1 / 15:1, **Ink muted** (`#a9a9b1`; `#4c5361`) ≥ 6.5:1,
  **Ink faint** (`#94949c`; `#5b616e`) ≥ 4.5:1 on every layer and on a hovered row over it — faint
  is for meta, and a hovered row of Layer 4 uses ink muted. Every text colour — muted, faint, the
  states', the chips', links, the margin's labels — reaches 4.5:1 on Layers 0–4 and their hover
  shade, in both modes and in the old look too (`secondary_text_on_every_layer` in
  `rust/crates/brulion-app-ui/tests/palette.rs`;
  the judges of round 2 of the UX benchmark named the palette's key hints, the status bar, the
  linked references' context and the paper margin's amber label: faint went from `#85858e` /
  `#5f6673` at ≥ 4.1:1 to these, amber on paper from `#8f5c00`).
- **Selection** (coral at 30 %, paper 20 %), the scrims (`--brulion-scrim-modal` under dialogs and
  sheets; the phone's drawer its deeper `--brulion-scrim-drawer`, "Drawer" below;
  `--brulion-scrim-strong` under the image lightbox).
- **Found words** (the find bar, the search results): amber `--brulion-mark` (30 %, paper 38 %) under ink; the
  find bar's **current match** stronger — `--brulion-mark-strong` (44 %, paper 90 %, ink on it ≥ 4.5:1), a
  table cell holding it framed 2 px in amber (`--brulion-warning-text`; paper `#7d5000`). Not the selection's
  blue: round 7 of the UX benchmark read the current hit in a table cell as "a thin outline plus a
  low-contrast blue tint, easy to miss" (`search`).

### Syntax
Code is the one place where a colour names a kind of word, not a state: inside a code well (a
chat answer's code block, the file viewer, a note's ```` ```luau ```` block) the palette's hues come back at
code-reading lightness, and only there. Added after UX round 1: the agents' answers showed code
in one colour where T3 Code colours it, and the file viewer's borrowed chip colours turned grey in
the new look (its due, scheduled and recurring chips are neutral).

| Kind (core `code_token_name()`, `rust/crates/brulion-codefiles/src/highlight.rs`) | Token | Night | Paper |
|---|---|---|---|
| keywords | `--brulion-syntax-keyword` (violet) | `#c3a6ff` | `#6a3fd0` |
| types, shell variables | `--brulion-syntax-type` (cyan) | `#6fd0dc` | `#09626e` |
| functions, builtins, keys and properties | `--brulion-syntax-function` (blue) | `#86b7ff` | `#2556b0` |
| strings | `--brulion-syntax-string` (green) | `#9bd8a9` | `#17653f` |
| numbers, constants, attributes | `--brulion-syntax-number` (amber) | `#f2b33d` | `#7a4f00` |
| preprocessor, decorators, markup tags | `--brulion-syntax-meta` (rose) | `#ff8ea1` | `#ad2340` |
| comments (italic), a shell session's prompt | `--brulion-fg-faint` | | |
| a diff's added / removed lines | the sign in `--brulion-success-text` / `--brulion-danger-text` on a full-width `--brulion-diff-add-bg` / `--brulion-diff-del-bg` tint (changed words `--brulion-diff-add-strong` / `--brulion-diff-del-strong`); in the Changes panel's diff a 3-px bar in `--brulion-success` / `--brulion-danger` at the line's edge and the line itself in its file's syntax colours | | |

The terminal's 16 ANSI colours follow the same rule on its background (the hues ≥ 4.5:1 on both
palettes, and any colour a program draws text in lifted to 4.5:1 on its cell: `ansi_colors_readable`
in `rust/crates/brulion-app-terminal/tests/view.rs`; UX benchmark round 2: git's red read dim on black).

Each is ≥ 4.5:1 on every surface text sits on in every look of its mode (`rust/crates/brulion-app-ui/tests/palette.rs`), the
same in every look (code reads the same on graphite as on Nocny 2); none is coral (the One Warm Light
Rule holds inside code too). The classes `.code-tok--<kind>` (a note's code blocks,
`web/src/styles/views-polish.css`) and `.cide-tok--<kind>` (the file viewer and the diff,
`web/src/styles/views/AgentsView.css`) map the token kinds to them.

### In code
The tokens are CSS custom properties, `--brulion-*`, declared in `web/src/styles/tokens.css`:
Nocny 2 in the block `:root, :root[data-theme='dark']`, Papier 2's colours in
`:root[data-theme='light']` (type, radii, spacing, layout metrics and motion are the same in
both). Every stylesheet and component reads `var(--brulion-…)` and holds no colour of its own
(`web/src/styles/tokenHygiene.test.ts`).

The colours are computed in Rust. `rust/crates/brulion-app-ui/src/palette.rs` gives the looks
`nocny2` (dark) and `papier2` (light) when "Nowy wygląd" is on (the setting `newLook`),
whatever backgrounds are chosen. `ThemeColors::css_variables()` exports every key of the palette
as `--brulion-<kebab-case>` (`bgSunken` is `--brulion-bg-sunken`); the app sends the map with
`app.bootstrap`, `theme.getCssVariables` and the event `theme.changed`, and `applyThemeCssVars`
(`web/src/styles/theme.ts`) writes it on `:root` over the stylesheet's values, so a user's accent
and a theme page's overrides reach every view. `tests/scripts/tst_design_tokens.py` fails when
this document, `tokens.css` and `palette.rs` disagree.

| Role | Token | Night | Paper |
|---|---|---|---|
| Ground (the note, the journal, the transcript) | `--brulion-bg` | `#000000` | `#fbfcfd` |
| Layer 0 (rail, status bar) | `--brulion-bg-rail` | `#08080a` | `#e9ecf0` |
| Layer 1 (page tree, tab strip, the phone's drawer) | `--brulion-bg-pane` | `#0e0e11` | `#f0f2f5` |
| Layer 2 (wells: code, calculations, fields' tracks) | `--brulion-bg-sunken` | `#141417` | `#f0f2f5` |
| Layer 3 (cards, menus, dialogs) | `--brulion-bg-elevated` | `#1c1c20` | `#ffffff` |
| Layer 4 (popups over them) | `--brulion-bg-elevated2` | `#26262b` | `#ffffff` |
| Hover, pressed, a selected row | `--brulion-bg-hover` / `--brulion-bg-pressed` / `--brulion-bg-selected` | ink at 7 / 12 / 10 % | ink at 5 / 9 / 7 % |
| Ink, muted, faint | `--brulion-fg` / `--brulion-fg-muted` / `--brulion-fg-faint` | | |
| Night Coral | `--brulion-accent` / `--brulion-accent-text` / `--brulion-accent-solid` / `--brulion-accent-on` | | |
| Alarm Amber | `--brulion-warning-*`, `--brulion-chip-reminder-*` | | |
| Overdue Crimson | `--brulion-danger*` (a fill under dark ink at night, white on paper), `--brulion-chip-overdue-bg` | | |
| Agent Violet | `--brulion-tag-bg` / `--brulion-tag-fg`, `--brulion-agent` / `--brulion-agent-bg` | | |
| Link Blue, Synced Green, Focus Blue | `--brulion-link`, `--brulion-success*`, `--brulion-focus-ring` | | |
| The margin | `--brulion-margin-rule`, `--brulion-margin-tick-*` (reminder, overdue, agent, conflict, edit) | | |

The palette's own keys come from the look (`palette_map()`); the tokens beside them (danger, focus,
selection, hover, the chips' and states' tints, the diff) come as the look's built-in overrides
(`new_look_tokens()`), under a theme page's or an extension's own. The Layer 0 and Layer 1 roles
exist in every look (in the old ones `--brulion-bg-rail` = `--brulion-bg-pane` =
`--brulion-bg-sunken`, the ticks the state colours), so a view never asks which look is on. The
outline style "Linie" is the setting `outlineStyle`, in CSS `:root[data-outline-style='lines']`.
The accent presets stay (a user's accent replaces coral in every coral role, `palette.rs` derives
its readable shades on the look's surfaces); the job colours do not follow the accent.
`rust/crates/brulion-app-ui/tests/palette.rs` checks every text colour here on every layer.

#### Token families

| Family | Tokens | Value from | Notes |
|---|---|---|---|
| Surfaces | `--brulion-bg`, `--brulion-bg-rail`, `--brulion-bg-pane`, `--brulion-bg-sunken`, `--brulion-bg-elevated`, `--brulion-bg-elevated2`, `--brulion-bg-inverse`; aliases `--brulion-bg-canvas`, `--brulion-bg-well` | `palette.rs` + `tokens.css` | Ground and Layers 0–4; aliases follow Rust overrides |
| Fills | `--brulion-bg-hover`, `--brulion-bg-pressed`, `--brulion-bg-selected` | `palette.rs` + `tokens.css` | Ink tints on every layer |
| Borders | `--brulion-border`, `--brulion-border-subtle`, `--brulion-border-strong`, `--brulion-border-control`, `--brulion-tree-guide` | `palette.rs` + `tokens.css` | Inside components only on dark; `--brulion-tree-guide` in `tokens.css` only |
| Ink | `--brulion-fg`, `--brulion-fg-muted`, `--brulion-fg-faint`, `--brulion-fg-inverse` | `palette.rs` + `tokens.css` | Primary, muted, faint and inverse text |
| Night Coral | `--brulion-accent`, `--brulion-accent-hover`, `--brulion-accent-text`, `--brulion-accent-solid`, `--brulion-accent-on`, `--brulion-accent-bg`, `--brulion-margin-rule`, `--brulion-swatch-coral` | `palette.rs` + `tokens.css` | `--brulion-accent-bg` and `--brulion-margin-rule` are derived from the accent by `applyThemeCssVars` |
| Alarm Amber | `--brulion-warning-text`, `--brulion-warning-bg`, alias `--brulion-reminder` | `palette.rs` + `tokens.css` | Reminders and alarms |
| Overdue Crimson | `--brulion-danger`, `--brulion-danger-text`, `--brulion-danger-bg`, `--brulion-danger-fg`, `--brulion-danger-hover` | `palette.rs` + `tokens.css` | Overdue tasks, errors, destructive actions |
| Agent Violet | `--brulion-agent`, `--brulion-agent-bg`, `--brulion-tag-fg`, `--brulion-tag-bg` | `palette.rs` + `tokens.css` | Agents and tags |
| Link Blue, Synced Green, Focus Blue | `--brulion-link`, `--brulion-link-hover`, `--brulion-link-missing`, `--brulion-info*`, `--brulion-success*`, alias `--brulion-done`, `--brulion-focus-ring`, alias `--brulion-focus` | `palette.rs` + `tokens.css` | Links, synced/done states, keyboard focus ring |
| Selection, marks and scrims | `--brulion-selection`, `--brulion-title-selection`, `--brulion-mark`, `--brulion-mark-strong`, `--brulion-scrim-modal`, `--brulion-scrim-drawer`, `--brulion-scrim-strong` | `palette.rs` + `tokens.css` | Selection, search hits, dialog/drawer/lightbox scrims |
| Chips | `--brulion-chip-*` | `palette.rs` + `tokens.css` | Chip foregrounds and backgrounds |
| Margin ticks | `--brulion-margin-tick-*` | `palette.rs` + `tokens.css` | Reminder, overdue, agent, conflict, edit ticks |
| Syntax and diff | `--brulion-syntax-*`, `--brulion-diff-*` | `palette.rs` + `tokens.css` | Code wells and diff tinting |
| Shadows | `--brulion-shadow`, `--brulion-shadow-float`, `--brulion-shadow-sheet` | `tokens.css` | Flat-Until-Floating shadows (`--brulion-shadow` also from `palette.rs`) |
| Controls' parts | `--brulion-scrollbar`, `--brulion-switch-thumb`, `--brulion-segmented-active-bg`, `--brulion-segmented-active-shadow` | `tokens.css` | Scrollbar thumb, switch thumb, active segment |
| Theme previews | `--brulion-preview-*` | `tokens.css` | Theme miniature palette; the same in both blocks |
| Type | `--brulion-font-reading`, `--brulion-font-ui`, `--brulion-font-mono`, `--brulion-text-*`, `--brulion-font-scale`, `--brulion-ui-zoom` | `tokens.css` | Three voices and rem scale; at run time the Android shell sets `--brulion-font-scale` and the app `--brulion-ui-zoom` |
| Radii | `--brulion-radius-*` | `tokens.css` | Shapes (`xs` through `full`) |
| Spacing | `--brulion-space-*` | `tokens.css` | 4-px spacing grid (`1` through `12`) |
| Insets | `--brulion-safe-top`, `--brulion-safe-right`, `--brulion-safe-bottom`, `--brulion-safe-left`, `--brulion-ime-bottom` | `tokens.css` | Set at run time by the Android shell and the keyboard bar |
| Stacking | `--brulion-z-*` | `tokens.css` | Nine stacking levels ("Layout" → "Stacking") |
| Touch targets | `--brulion-touch-target`, `--brulion-touch-target-comfortable` | `tokens.css` | Minimum and comfortable touch sizes ("Layout" → "Touch targets") |

#### Layout metrics and motion

| Token | Value | What |
|---|---|---|
| `--brulion-rail-width` | `56px` | collapsed desktop rail |
| `--brulion-rail-expanded-width` | `212px` | rail widened on hover over the tree |
| `--brulion-tree-width` | `248px` | desktop page tree |
| `--brulion-inspector-width` | `300px` | desktop inspector |
| `--brulion-tabs-height` | `36px` | desktop tab strip |
| `--brulion-statusbar-height` | `26px` | desktop status bar |
| `--brulion-measure` | `680px` | default reading measure (the editor's width setting writes 560 px, 680 px, 860 px or 100 %, `applyEditorSettingsToDom`) |
| `--brulion-duration-instant` | `70ms` | micro feedback |
| `--brulion-duration-fast` | `120ms` | segment cross-fade, hover |
| `--brulion-duration` | `200ms` | default transition, margin tick |
| `--brulion-duration-slow` | `320ms` | theme veil, drawers and sheets |
| `--brulion-ease-enter` | `cubic-bezier(0.16, 1, 0.3, 1)` | exponential ease-out for what arrives |
| `--brulion-ease-exit` | `cubic-bezier(0.4, 0, 1, 1)` | ease-in for what leaves |
| `--brulion-press-scale` | `0.96` | active button press scale (1 when motion is reduced) |

#### Shared components

| Component | File | Classes | Variants and states |
|---|---|---|---|
| `Button` | `web/src/components/Button.tsx` | `.b-btn` | variants `primary`, `secondary`, `ghost`, `danger`, `icon`; sizes `sm`, `md`; `loading` shows a `Spinner` and disables; disabled; `aria-pressed` on an icon button |
| `Chip` | `web/src/components/Chip.tsx` | `.b-chip` | kinds `neutral`, `due`, `reminder`, `overdue`, `scheduled`, `recurrence`, `done`, `tag`, `agent`, `accent`; a `<button aria-pressed>` when it has `onClick`, else a `<span>` |
| `Badge` | `web/src/components/Badge.tsx` | `.b-badge` | kinds `neutral`, `danger`, `agent`, `accent`, `success`, `warning`, `info` |
| `SegmentedControl` | `web/src/components/SegmentedControl.tsx` | `.b-segmented` | `role` `tablist` or `radiogroup`; selected, a disabled option, block |
| `Modal` | `web/src/components/Modal.tsx` | `.b-modal-backdrop`, `.b-modal` | `role` `dialog` or `alertdialog`; the focus trap, Esc, Android's Back, the focus's return |
| `ToastStack` | `web/src/components/ToastStack.tsx` | `.b-toast-stack`, `.b-toast` | tones neutral, success, warning, danger, each with its icon; one action; dismiss; on the work surface of a dialog that has a `ToastSlot` (`web/src/shell/toastSlot.tsx`) |
| `EmptyState` | `web/src/components/EmptyState.tsx` | `.b-empty` | a message, one action |
| `Kbd` | `web/src/components/Kbd.tsx` | `.b-kbd` | keyboard shortcut cap |
| `Spinner` | `web/src/components/Spinner.tsx` | `.b-spinner` | 14 px by default; with a label it is a `status` |
| `BrulionIcon` | `web/src/components/BrulionIcon.tsx` | | the app's own icons from `assets/icons`, `currentColor` |
| `Popover` | `web/src/components/Popover.tsx` | `.eo-popover` or `.m10a-popover` with `.b-popover`; `.eo-sheet.b-popover-sheet` over `.eo-sheet-backdrop.b-popover-backdrop` | anchored to a control, a rectangle or a point; kept in the window and off the status bar and the pill; a bottom sheet in the phone's shell; Esc, Android's Back, a press or the focus outside close it; the focus's return; `role` `dialog` (non-modal), `menu` or `listbox`; `strategy="inline"` in the gallery |
| `Menu` | `web/src/components/Menu.tsx` | `.b-menu` with `.eo-menu__*` (editor look) or `.m10a-menu__*` | items with an icon, a shortcut, danger, disabled; checkbox and radio items; separators; labelled groups; a roving focus (arrows, Home, End, a letter); `useContextMenu` opens it on a right-click and a 500 ms long press |
| `Tooltip` | `web/src/components/Tooltip.tsx` | `.b-tooltip` | on hover after 500 ms and at once on keyboard focus, never on touch; `aria-describedby` while shown; Esc hides it; sides top, bottom, right; `TooltipBubble` draws one for a control that coordinates several (the rail's, under its icon) |
| `Switch` | `web/src/components/Switch.tsx` | `.b-switch`, `.b-switch--on` | on, off, disabled, busy (`aria-busy`); named by a label, `aria-label` or `aria-labelledby` |
| `Field` | `web/src/components/Field.tsx` | `.b-field-group`, the control's `.b-field` | a label, a hint, an error (Crimson text and an icon, `aria-invalid`), required, a hidden label |
| `EmbedFrame` | `web/src/components/EmbedFrame.tsx` | | sandboxed `<iframe>` wrapper for third-party embeds; requires an accessible frame title and explicit sandbox, defaults to lazy loading and a no-referrer policy |

Every shared component in each of its states, in the current theme: palette → Component gallery
(`brulion-cli app command component-gallery-open`).

#### Root attributes

- `data-theme`, `data-surface`, `data-density`, `data-interface-scale`, `data-outline-style`, `data-reduce-motion`, `data-borderless-sheet`: set on `:root` by `web/src/styles/theme.ts` from the active theme and appearance settings.
- `data-input-modality`: set by `web/src/shell/nativeFeel.ts`; the focus ring is drawn for the keyboard only.
- `data-mobile-shell`, `data-landscape-phone`: set by `web/src/shell/useViewport.ts` for the phone shell and landscape phone layout.
- `data-android-native`: set by the Android shell.

### Named Rules
**The One Warm Light Rule.** Coral is on at most a tenth of a screen: the current place, today,
the margin and one primary action. Two coral buttons on one view is a bug.

**The One Job Rule.** Every colour but the neutrals has exactly one job. A new meaning gets a
label or an icon, not a new colour. (Inside a code well the syntax colours above name kinds of
words instead; they never leave it. Server-supplied CalDAV/ICS calendar colours — validated in Rust
to `#rrggbb` — appear only inside the 8 px `.calendar-caldot` dot; calendar timeline event blocks
stay neutral without coloured side stripes.)

**The No Hairline Rule.** Panes part by shade. A 1-px line appears only inside a component (a
divider in a menu, the calculation's sum line), and never between panes on the dark look.

## Typography

**Reading Font:** Literata (bundled "Brulion Literata", Georgia fallback)
**Interface Font:** Inter (bundled "Brulion Inter", the system's sans fallback)
**Measure Font:** JetBrains Mono (bundled "Brulion JetBrains Mono"), tabular figures

**Character:** a bookish serif for what you wrote, a precise grotesk for what you operate, a mono
for what you measure — three voices with three jobs, never mixed inside one role.

### Hierarchy
- **Page title** (Literata 700, 30 px desktop / 26 px phone, 1.25, −0.01 em): a page's title.
- **Day heading** (Inter 600, 1.25, −0.01 em; desktop: today 22–25 px, other days 20–24 px,
  growing with the window (25 px from a width of about 1,040 px, 24 px from about 1,090 px); phone:
  21 px under the "Dziś · piątek" eyebrow): "środa, 14 października 2026" — the journal stream's
  dates as in v0.38, in `ink` on every day, lined up with the blocks' text.
- **Reading** (Literata 400, the editor size: 16 px desktop, 17 px touch; line spacing Normal
  1.65; measure 680 px ≈ 70–85 characters): the note, the chat's messages, quoted blocks.
- **Transcript** (Inter 400, 15 px / 16 px, 1.5): an agent's messages in a thread of Agenci and the
  answer being written — work the agent reports, not what the user wrote (UX round 1: the judges
  read a serif answer beside the sans interface as a mix of voices); its `#`/`##` headings a step
  larger (Inter 600), code in mono.
- **Thread start** (Inter 600, 24 px / 25 px, −0.2 px): a new thread's question in Agenci ("What
  should the agent do?"), its explanation under it at Transcript size in ink muted, at most 600 px
  wide (UX benchmark round 7, `agent-start`: "the heading and its explanation are small next to the
  large empty canvas"; T3 Code's question is as large).
- **Title** (Inter 600, 17 px / 18 px, 1.25): view titles in the app bar, dialog titles.
- **Body** (Inter 400, 14 px / 15 px, 1.5): rows, menus, settings, fields, buttons (500).
- **Label** (Inter 500, 12 px / 13 px): section labels in sentence case ("Strony", "Agenci"), chips,
  segmented controls, the pill's names.
- **Meta** (JetBrains Mono 400, 11 px / 12 px, tnum): times, counts, word counts, the inspector's
  timeline. The numbers of the margin's labels ("17:30", "−1 d") are mono, their words —
  "tomorrow", "agent", "editing" — Inter 500 beside them (a mono "tomorrow 17:30" read as code, UX
  benchmark round 1; 11 px read as "tiny and dim", round 3), both at **Body size**, 14 px / 15 px
  (`--brulion-text-body`: beside 16-px reading text 12 px still read as "small", round 4, and the margin
  size's 13 px as "tiny" at 8.9:1, round 6 — a size problem, not a colour one).
- The sizes are `--brulion-text-*`, in rem. The root font size is a product: the user's interface
  scale × Android's font size (`--brulion-font-scale`) × the user's "UI & editor zoom"
  (`--brulion-ui-zoom`). Reading follows the editor's own size and font settings ("Serif" becomes
  the default editor font in the new look).

### Named Rules
**The Three Voices Rule.** Literata never labels a control, Inter never sets a note's paragraph
(an agent's transcript in Agenci is no note: Inter), mono never decorates: only numbers, times, code
and paths.

**The State Label Rule.** A label that carries state — the margin's "editing" and a tick's time,
a toggle's name, a chip, a key hint, a count the user acts on; in Agenci where a branch stands ("no
remote", "not pushed"), a turn's date, what the model thinks, where a thread works (Local, main), its
approvals (Ask first) — is at least Label size (`--brulion-text-label`: 12 px desktop / 13 px touch) in `--brulion-fg-muted`
or stronger, upright: never `--brulion-text-meta`, never `--brulion-fg-faint`, never italic. Faint ink and the 11-px size
are left for what only decorates or can be skipped (a separator, a key cap's letter, a footnote's
date, a placeholder). (UX benchmark round 3: accessibility was Brulion's lowest category, the judges
naming "tiny and dim" labels that carried state — the margin's "editing", the agents' "small italic
grey" thoughts and "no remote" in faint 12 px.)

**The Sentence Case Rule.** No uppercase tracked labels and no eyebrows above headings; a section
is named in sentence case at Label size.

## Layout

A 4-px grid (`--brulion-space-*`); groups tight (4–8), separations generous (16–24), more room above
a heading than below it.

- **Desktop (≥ 900 px, pointer):** rail 56 px (Layer 0; view icons in groups, names on hover: the
  rail widens to 212 px over the tree (`--brulion-rail-expanded-width`); the keyboard's focus leaves it narrow with the focused view's name in a
  tooltip under its icon, inside the rail's column — widening over the tree on Tab and narrowing on
  the next screen read as "a jarring layout change", UX benchmark round 5, and the tooltip beside the
  icon "covers the sidebar's 'Learning' row", round 6) · page tree 248 px (Layer 1: the notebook switcher, the page search
  field, views' counts, the tree with counters, the **Agenci** section at its foot) — not in Settings, whose own column of sections takes its place (round 5: "two side columns") · the work area
  (tab strip 36 px on Layer 1, the note on Ground in a rounded sheet inset 6 px from the panes, its
  text at the 680-px measure with the 108-px margin column on its left) · the inspector 300 px (Layer
  2, a segmented control Konspekt · Linki · Dzień · Graf, its content, and the day's two actions at
  its foot) · the status bar 26 px (Layer 0). Inspector and tree fold away; focus mode (F8) leaves
  only the sheet.
- **Tablet (600–899 px, touch):** the rail with names (90 px), the note, the
  inspector as a sheet from the right edge over the note; no status bar; the pill as on the phone
  when the window is narrower than 720 px.
- **Phone (< 600 px, touch):** the Android status bar and gesture insets always respected
  (`--brulion-safe-top`, `--brulion-safe-right`, `--brulion-safe-bottom`, `--brulion-safe-left`;
  the keyboard's `--brulion-ime-bottom`); an app bar 56 px (title, the day picker, ⋮); the note
  full-bleed with a 20-px side margin and the margin rule 10 px from the edge; the **pill** floating
  12 px above the gesture inset and 12 px from the sides (60 px tall, four destinations, icons with
  short names; no capture button — the author dropped it on 2026-12-04, quick capture is in the
  palette, the launcher's shortcuts and tiles); content scrolls under the pill
  with 88 px of room at its end. The inspector is a drawer from the right edge with a visible handle
  (8 × 40 px at mid-height); the views' list is the drawer from the left, one column (Components →
  "Drawer (phone)").
- **Keyboard up (phone):** the pill hides, the editing toolbar docks on the keyboard, the composer
  or capture field sits on the toolbar — one bar between text and keyboard, never two.
- **Agents:** the chat and Code mode share one thread layout: the transcript at the reading
  measure on Ground, the composer at its foot on Layer 2, the changes panel (desktop) on the right
  as the inspector's place, widened to 392 px for a Code thread so a diff's line fits. The thread and
  the panel sit **side by side, never over each other** (a split the user resizes, the panel folding
  away with Ctrl+D): the transcript, the composer card and the strip under it are
  `min(measure, the room left of the panel)` wide, centred in that room, and the panel's actions wrap
  inside the panel (the UX benchmark's round 1: the panel lay over the send button and the branch).
  **Desktop navigation rail stays visible** (2026-12-29 decision in `docs/DECISIONS.md`, overriding
  UX benchmark round 3's "one navigation column" rule): on desktop (`≥ 900 px`, outside Focus mode
  `F8`), the left navigation rail (`Journal`, `Calendar`, `Tasks`, `Pages`, `Agents`, `Settings`,
  etc.) remains permanently visible, unfolded, and interactive alongside the Agents thread list in
  both `agents` and `projects` modes. Folding the Agents thread list (`Ctrl+B` or the panel fold
  button) collapses only the thread list without hiding or shifting the rail. The thread list
  header keeps its `Agents ▾` switcher menu as an optional secondary menu of views. Only explicit
  Focus mode (`F8`) hides the rail on desktop; phone chrome (`< 600 px`, pill + drawer) is
  unchanged.
  The **terminal** spans the whole width under the thread and the Changes panel (a terminal under
  the thread alone squeezed the chat column to a strip, round 3); its height is the one the user
  dragged (kept), and its bar's maximize toggle gives it the thread's and the panel's room. A
  **diff** the user opens in the panel widens it (45 % of the room, at least 560 px, the thread
  keeping 480) and sets its code at 13 px. A turn that changed one file opens that file's diff at
  once (the list is one click away, "‹") — but at the panel's own width: a diff the turn opened
  widens only once the user touches it, so an answer streaming beside it keeps ≥ 55 % (round 4:
  "the chat column is narrow between the sidebar and the diff"); and a change made while the turn
  runs opens the panel only when the turn ends (round 5: "three columns of small text while
  streaming"), a panel already shown staying. Its meta — the branch line's "no remote", the turn's
  date, the diff's "N unchanged lines" — in ink muted a step over Label size (`--brulion-text-margin`). The Changes panel's actions
  follow a short list or diff — the room left goes under them, not above (round 4, with the
  terminal open "the Commit/Revert row sits in the middle of the screen"). The new-thread draft is
  a selected row "New thread" under its project (its own dashed-square mark) while it is on screen,
  and the main action "New thread in <project>" steps aside meanwhile (round 4: "an action and the
  draft sit next to each other with the same pencil icon").

### Breakpoints
The three bands are the only breakpoints. They are constants, not tokens: a media query cannot
read a custom property.

| Band | Width | CSS | TypeScript |
|---|---|---|---|
| Phone | below 600 px | `@media (max-width: 599px)` | `useViewport().mode` is `phone` |
| Tablet | 600–899 px | `@media (min-width: 600px) and (max-width: 899px)` | `tablet` |
| Desktop | 900 px and wider | `@media (min-width: 900px)` | `desktop` |

The phone's shell (the pill, the drawers, sheets in place of popovers) is not a band: it is
`:root[data-mobile-shell='true']`, set for a window narrower than 720 px and for a phone in
landscape. Other widths in today's media queries are recorded in
`web/src/styles/scaleRatchet.baseline.json`; the list only gets shorter.

### Stacking
| Level | Token | Value | What stands there |
|---|---|---|---|
| Raised | `--brulion-z-raised` | `1` | a part lifted over its siblings inside one component |
| Sticky | `--brulion-z-sticky` | `20` | bars that stay while their content scrolls |
| Floating | `--brulion-z-floating` | `40` | controls fixed over a view |
| Popover | `--brulion-z-popover` | `60` | menus and popovers |
| Overlay | `--brulion-z-overlay` | `85` | sheets, drawers and their scrims |
| Modal | `--brulion-z-modal` | `90` | dialogs and their scrim, everything that fills the window (the drawing board, the scanner, a presentation, the image viewer, the media player), the share sheet, the drag ghost |
| Toast | `--brulion-z-toast` | `95` | toasts |
| Lock | `--brulion-z-lock` | `120` | the lock screen, and nothing else |
| System | `--brulion-z-system` | `2000` | the recovery screen |

A new `z-index` takes a level. The numbers still in the stylesheets are counted per file and only
go down.

Only the toasts, the lock screen and the recovery screen stand above the Modal level: a question is
over whatever the window shows, and the lock hides all of it. Within the Modal level the later
element in the document is on top, so what can open while a dialog is open is put at the end of the
body, as the dialog is. The browser's own full screen lies over every level, and nothing outside it
can have the keyboard: the lock and a question leave it, and take the keyboard then.

### Touch targets
| Token | Value | For |
|---|---|---|
| `--brulion-touch-target` | `44px` | the least width and height of a control a finger uses |
| `--brulion-touch-target-comfortable` | `48px` | the rows of a phone's lists and sheets |

## Elevation & Depth

Tonal layering first: depth is the step from Ground to Layer 4. Shadows appear only on what floats
above the content — menus, popups, the pill, sheets, dialogs, toasts, the drag ghost — and always
with an offset and a soft blur.

### Shadow Vocabulary
- **Float** (`0 8px 24px rgba(0,0,0,.60), 0 2px 6px rgba(0,0,0,.50)`; paper `0 10px 28px
  rgba(31,36,48,.16), 0 2px 6px rgba(31,36,48,.10)`): menus, popups, the pill, toasts.
- **Sheet** (`0 16px 48px rgba(0,0,0,.72), 0 4px 12px rgba(0,0,0,.55)`; paper `0 20px 52px
  rgba(31,36,48,.24), 0 4px 12px rgba(31,36,48,.14)`): sheets and dialogs, over the
  scrim.

### Named Rules
**The Flat-Until-Floating Rule.** A pane, a row or a block never casts a shadow; only a surface
that moves over the content does.

## Shapes

Soft but not toy-like: `--brulion-radius-*` keep their values — 4 inline boxes (code, highlights), 7
rows and small controls, 10 buttons, fields and segmented controls, 14 the note's sheet, the
inspector's cards and menus, 22 dialogs, 28 bottom sheets, capsules for chips, tags, the pill and
search fields. Icons: Lucide (`assets/icons`), one stroke (1.75 px at 18–20 px,
2 px at 16 px), `currentColor`, never emoji as icons (a note's own ⏰ 📅 ✅ are drawn as the
chip's icon). Bullets 5-px dots; task boxes 17 px with a 5-px radius.

## Components

Every interactive component has these states: rest, hover (Layer +1 or the colour's hover), pressed
(Layer 4, `--brulion-press-scale` 0.96 on buttons), focus (2-px Focus Blue ring outside), disabled
(dimmed, no hover), loading (a 14-px ring spinner in the component's colour), and
where it applies selected, error (Crimson text + icon under the field), empty.

- **The margin** (signature): no line of its own — ticks 11 × 3 px with 2-px rounding on an axis
  22 px left of the text column, level with their block's first line: amber (reminder or alarm),
  crimson (overdue), violet (an agent changed it since you last saw it, until
  opened), blue (a sync conflict in it); the edited block a 9-px coral dot ringed in Ground. Desktop
  shows a meta label beside a tick ("17:30", "−1 d", "agent"); the phone shows ticks only, a long
  press names them. Nothing in the margin is unexplained: the pointer resting on a tick names its
  states, on the dot "Editing this block" (the judges of round 1 read the bare dot as noise), and on
  the desktop the dot carries a quiet "editing" label in ink muted at Label size where a tick's label
  would stand (round 2: still unexplained in screenshots, read as an alarm; round 3: in ink faint at
  11 px "tiny and dim" — the State Label Rule). A click on a tick opens its subject (the reminder's dialog, the task's date
  menu, the agent's change, the conflict). Each tick is in the accessibility tree as the block's
  state. Reading mode keeps the margin (it is how a read note shows what needs you); focus mode
  hides it.
- **Folds:** a collapsed block keeps its chevron and follows its text with a pill of what it hides
  ("2 hidden": a Layer 3 capsule with a hairline, Label size, ink muted, tabular figures; a click
  unfolds, "2 hidden blocks" as its tooltip and accessible name) — a ring on the bullet alone did not
  say that anything was hidden (UX benchmark round 3, `outline`), a bare "· 2" read as small (round 4).
  Every block with children shows its chevron left of the bullet at all times, 16 px with a 2-px
  stroke (`chevron-right-bold`; round 7: the 14-px Lucide chevron's 1.2-px line was read as
  "only on hover" by three judges), in ink muted at rest
  (≥ 4.5:1; round 6 of the UX benchmark measured ink faint's 3.6:1 and the judge read the arrow as
  missing), ink while folded or under the pointer, its own hover adding "Collapse"/"Expand" and
  Ctrl+. as its tooltip — on hover alone it was "undiscoverable by
  sight" (round 5).
- **Outline style "Linie"** (option, Settings → Wygląd → Styl konspektu: Kropki | Linie): bullets
  become 9-px rings (2 px stroke), the indent guides 3-px lines in the page's line colour (coral in
  the journal's today, `ink-faint` elsewhere, a page's colour property when it has one), a block with
  children a capsule station (9 × 16 px); the inspector's **Dzień** draws the day as one vertical
  line at true scale with a "teraz" dot, overdue stops crimson, alarms amber.
- **Buttons:** primary (coral fill, one per view), secondary (Layer 3), ghost (text, hover Layer 3),
  danger (crimson tint, word + icon), icon buttons 32 px (44 px touch) with a tooltip. Coral is for
  **work waiting** (commit the changes, push, pull, a pull request), never for an offer to set
  something up (Publish…, Initialize git: secondary) — UX benchmark round 2, a new thread's orange
  "Publish…" competed with its composer. Beside a keeping action (Stage) a throwing-away one
  (Revert…, Discard…) is crimson words with their icon, never the same look.
- **Inline title:** a page's title is renamed where it stands, in its own type — no boxed field: a
  1-px rule under it, 2-px Focus Blue while it has the caret, crimson with an error; a text selected
  to type over (the "Untitled" of a page just made) is on Focus Blue's tint (36 % at night, 30 % on
  paper: `--brulion-title-selection`) under ink, ≥ 4.5:1 — round 2's translucent coral read as
  "dark red on black, poor contrast", round 4's solid coral "looks like an error state".
- **Calendar pills:** 12-px text (Label size), cut with the same ellipsis; a long title wraps onto a
  second line (a short one stays one line high) whenever the cell holds the day's pills so — all of
  them, or two two-line pills and "+N more" under them (round 5: a day of three or four on one line
  each was still "truncated to a few characters": fewer pills that read beat more that do not; the
  rest are counted, and listed in the day panel); only a cell too low for two such pills keeps one
  line each and ends with "+N more"; in cells under 150 px the title alone
  (its time in the tooltip, the accessible name and the day panel); on hover the whole title, and
  the selected day's panel lists every title in full (UX benchmark round 3: round 2's times on
  second lines beside one-line pills read as inconsistent; round 4: one-line titles "cut after 8 to
  12 characters"). The header's **Today** stays at full contrast; while today is shown it is the
  selected one (the hover fill, coral ink) — disabled, it "looks disabled".
- **Fields** (`.b-field`): in a popover, a card and a dialog a Layer 2 track (`--brulion-bg-sunken`)
  with a 1-px `--brulion-border-control` edge, which alone marks an empty field there and is ≥ 3:1
  on every layer in both themes (a field in the colour of the menu it stood in could not be seen). A
  field that lies on the page itself — a view's search or filter, the quick add of Tasks, a settings
  block outside a card — carries `.b-field--page`: Layer 3, no edge at rest (the search of Settings
  keeps its hairline). A field without the modifier has the edge, so one that was forgotten is seen.
  Both: the edge is Focus Blue on focus and crimson with an error, whose line stands below; search
  fields as capsules with the key cap at their end on desktop.
- **Bases table (a keyboard grid):** an Obsidian base's table is one grid (`role="grid"`, one Tab
  stop: the cursor's cell, the first cell before there is one) of the rows as drawn by the shown
  columns; group headings and the summary row are not cells of it, and a collapsed group's rows
  are left out. Its marks have one job each:
  - the **cell cursor** is the focus ring — 2 px Focus Blue, drawn *inside* the cell
    (`outline-offset: -2px`), the one place the ring is not outside, because the table's scroll
    container would clip it. It shows while the cell has the focus (`:focus`, after a click as
    after a key): a grid's cursor says where the next key lands;
  - a **range** — the rectangle between the selection's anchor and the cursor, more than one cell
    — is filled with Selection, each cell `aria-selected`; one cell alone gets no fill, the cursor
    says it;
  - a cell **being edited** is a field in place (`--brulion-bg-sunken`, a 1-px coral border, radius xs, the
    cell's own type), a date column's a date field;
  - while a write is on its way the cell's text is ink muted (no spinner in a cell); a cell whose
    write was refused is framed 1 px inside in Crimson, and a danger toast says how many cells
    were not changed;
  - at rest 8 × 12 px of padding and a hairline (`--brulion-border-subtle`) under each row; an editable
    cell's text is a button with the hover fill, a read-only cell (a formula, a file's field, the
    first column's link) has none and is `aria-readonly`;
  - **by pointer:** a finger held still on a cell (the long press) selects it and, dragged on,
    the rectangle (a finger that moves first scrolls; a quick tap still edits); a mouse or pen
    drags a range straight away. A touch selection is filled with Selection even as one cell and
    has a **handle** inside its top-left and bottom-right corners — a 14 px Focus Blue dot ringed in
    the page's ground, a 44 px target — that drags its corner. A range drawn by a pointer brings
    the **action bar**: a floating Layer 3 pill (Float shadow, radius full) of ghost buttons — the
    count in ink muted, Copy, Paste, Clear (faint and disabled with nothing editable), and × to
    end the selection —, at the top of the phone's screen (its bottom keeps the one pill), across
    its width with each button an icon over its label, and at the bottom of the window on desktop. Its actions are the keys' own steps (one undo each);
    Paste falls back to the table's last copy where the clipboard cannot be read.

  It is driven as a spreadsheet is. Arrows move the cursor and stop at the edges; Home / End go to
  the row's ends, Ctrl+Home / End to the grid's; Tab / Shift+Tab go to the next / previous cell
  across rows and, past the grid's last / first cell, out of the table (never a keyboard trap).
  Shift with a movement key, or Shift+click, stretches the range from its anchor; Ctrl+A takes
  every cell; Esc goes back to the cursor's one cell. Enter or F2 edits, and so does typing a
  character, which replaces the value (a date field opens on its date); Enter or Space ticks a
  checkbox, Enter on the first column's link opens the row's note. In the field Enter saves in
  place, Tab / Shift+Tab save and move on, Esc drops the draft, a blur saves. Delete / Backspace
  empties the range's editable cells. Copy and cut put the range on the clipboard as tab-separated
  text; a paste starts at the range's top-left cell, fills the range with a single value, repeats
  a block over a range that is a whole multiple of it, stops at the grid's edge, skips read-only
  cells and leaves the pasted rectangle selected. Every write — one cell or a pasted block — is
  **one step** of Ctrl+Z (Ctrl+Y or Ctrl+Shift+Z redoes; 100 steps while the base is shown), and a
  step of more than one cell raises a toast ("Pasted cells: 12") with **Undo**. Cmd stands for
  Ctrl on macOS. What happened (copied, pasted, cleared, undone, redone, with the count) goes to a
  polite live region, and the grid's description names the keys for a screen reader.
- **Chips and tags:** capsules; due (Layer 3, ink muted, calendar icon), reminder / alarm (amber,
  alarm-clock / bell icon), overdue (crimson), scheduled, recurrence (repeat icon), done (Layer 3,
  faint, check), tag (violet pill, Inter 500 at 0.82 em inside Literata).
- **Rows (menu-sheet style):** a 18-px line icon in ink faint, the title, a trailing count or
  chevron; thin dividers only between groups; no cards and no coloured icon tiles. Tree rows 32 px
  (44 px touch) with counters in meta; the selected row Layer 3 with ink text. **The current thread**
  of a list of threads (Agenci's) adds a 3-px coral bar, inset and rounded, at its left edge, on a
  coral-tinted fill (`--brulion-accent-bg`) in place of Layer 3: there the selection is where you are, and the
  fill alone, then the bar on a faint fill, were too faint to find it (UX benchmark rounds 2 and 3,
  `agent-switch`) — the one row with a side mark, and it marks place, not state. A group with nothing
  in it that the user did not make (Notes, "No project") is left out of the list, not shown with "…
  yet".
- **Theme cards** (Settings → Appearance → Theme): three cards — System, Light, Dark — under the
  setting's title, each a miniature of the page in that theme drawn from the real palette with the
  user's accent (the rail with its lit place, a title, rows, the margin's coral tick, an amber
  chip; System split light | dark), its icon and name under it, "System" adding what it gives now
  ("Dark now"). The chosen card has a 2-px accent outline and a check on its corner, the others a
  hairline (Border Strong on hover); a radio group (one Tab stop, arrows move the choice, the focus
  ring on the card); at most 200 px wide each, sharing the row (three fit a 412-px phone). The
  palette's theme commands carry the theme's line icon (sun, moon, monitor) in the icon column like
  every row, and the floating palette previews the pages under its list (round 7, `palette`: a
  miniature as the row's icon read as "a plain white rectangle, off the icon column"). (UX benchmark
  round 4: T3 Code's preview cards won `theme` on looks over a segmented control.)
- **Segmented control:** Layer 2 track, Label text; the selected segment Layer 4 on the night look,
  Ground with the Float shadow at a third of its strength on paper (Layer 4 on paper's track is
  only ~1.1:1).
- **Rail item:** 40-px square, icon ink muted (ink under the pointer); selected coral-tinted square
  with a coral icon;
  badges as crimson (overdue, review) or violet (agent waiting) dots/counts.
- **Drawer (phone, from the left):** Layer 1 (`--brulion-bg-pane`), at most 340 px (88 % of the screen),
  **one column and one scroll** — no rail beside it (UX benchmark rounds 4 and 5, j03/j07: "the
  drawer puts a dense icon rail beside the page list", "dense, with small labels"). From the top:
  the **notebook's row** (56 px): the notebook's mark (a 28-px avatar), its name at Body 600 in ink
  and the switcher's chevron (`chevrons-up-down`, 16 px, ink faint) — together one button that opens
  the notebook switcher —, New page (a 44-px icon button) at its end. Then, scrolling with the tree,
  the **places the pill does not hold** (the views in the rail's order and groups, without the ones
  hidden in Settings → Layout; Agenci unless the pill holds it — the old look: Code mode —; Import
  notes; the extensions' entries): rows of **52 px** on touch (`--brulion-touch-target` and 8 px of air — at 44
  px round 7 of the UX benchmark still read the drawer as "dense"; a control's 34 with a mouse),
  a **22-px line icon in ink muted** 16 px from the row's edge (round 6 of the UX benchmark: at
  18 px in ink faint "a long dense list with small row icons"), the name 16 px after it at **Body**
  in ink, the flashcards to study as a **trailing crimson count** (mono, Label size, Medium,
  `--brulion-danger-text`; "N to study now" in its accessible description). The current place is a selected row
  (`--brulion-bg-selected`, the name 600, the icon in ink); hover `--brulion-bg-hover`, pressed `--brulion-bg-pressed`, the keyboard's
  focus the inset ring (Tab only, as the rail's). The groups part by a **thin inset divider** (1 px
  `--brulion-border-subtle`, 16 px in from both sides, 12 px of room above and below on touch, 8 with a mouse);
  one more parts the places
  from **"Strony"** (the section header) and the tree as on the desktop (44-px rows on touch). **The
  foot**, outside the scroll, under the same inset divider: one row of three equal buttons, 56 px
  tall, each a 20-px line icon over its name at Label size (Medium) in ink muted — **the sync state**
  (its icon and a word or two: "Synced", "Syncing…" with the spinner in the icon's place, "Sync
  failed" in crimson with `cloud-off`, "Offline", "This device"; a tap syncs now with a sync engine,
  otherwise — or held — opens the sync center), **Theme** (sun / moon, named by what it gives in its
  accessible name), **Settings** (selected while Settings shows: `--brulion-bg-selected`, ink, 600). A place, a
  notebook, a page or Settings closes the drawer; Theme and a sync leave it open. Agenci's drawer
  (Code mode) keeps the rail beside its threads for now: the threads' list has no
  places of its own yet. Behind it the **drawer scrim** (`--brulion-scrim-drawer`: the night's scrim ink at 90 %,
  paper's ink at 62 % — the page's text under about 1.5:1), deeper than the dialogs' and the palette's (`--brulion-scrim-modal`, 60 % / 54 %): the page
  beside the drawer is not context to read (round 7, `phone`: "the drawer opens over content that
  still peeks through").
- **Tabs:** 36 px, the active tab Ground-coloured joined to the sheet, the others Layer 1 with ink
  muted; a coral dot for unsaved never — saving is automatic.
- **Nav pill (phone):** Layer 2 capsule with Float shadow; items 48 px wide, icon + name at Label size in ink muted (11 px in ink faint read as "10–11 px,
  low contrast", UX benchmark round 4), the
  current one a Layer 4 capsule with ink; an agent badge (violet dot). **While editing** the
  on-screen keyboard takes its place (it hides while the keyboard is up, the editing toolbar docks on
  the keyboard); without one — a hardware keyboard, a menu that took the keys — the pill stays and
  the toolbar docks right on it, so one tap still leaves for another view. Decided in round 7 of the
  UX benchmark, whose phone runs have no on-screen keyboard ("the bottom bar stays while editing",
  j04): hiding the pill for every edit would leave a hardware keyboard's user without the bar until
  Back.
- **Inspector:** the segmented control, then sections headed by their names in sentence case
  (Inter 600 at body size, ink), a count right after the name in a neutral capsule and the fold's
  chevron at the row's end — not small grey labels with counts far right (UX benchmark round 3);
  a page's panel puts what links to it first; **Dzień**: the week
  strip (numerals in meta, today coral), Zaległe (crimson), Dziś, Jutro, later days, then the next
  alarm card (amber icon, mono time and countdown) and the actions "Przypomnienie" (secondary) and
  "Zadanie" (primary).
- **Status bar:** words in Inter at Label size, numbers and times in JetBrains Mono (the Three
  Voices rule); left the sync dot and words, then the next alarm (amber icon), the
  running agent (violet spinner); right the counts and the palette's key caps.
- **Composer:** Layer 2 capsule field (multi-line up to 6 lines), attach and mic as icon buttons,
  send as the coral round button; above it **one** row of chips that scrolls sideways and fades at
  its edge (model with its full name and a chevron, the page it is about, the agent mode) — never
  wrapping, never cutting a name (a long name scrolls). **In a Code thread of Agenci** it is T3
  Code's card instead: Layer 2, radius 14 (`--brulion-radius-lg`), a 1-px `--brulion-border` (`--brulion-border-strong` while
  writing), as wide as the transcript's column (centred); the field on top, the card's
  foot one row that scrolls sideways — who answers and its model ("OpenCode · Kimi K3", label size,
  ink muted, the agent's violet sparkle, a chevron; it opens the **model chooser**), the approvals and
  the agent's options as filled chips, usage in ink faint — then attach and mic as small icon buttons
  and the coral round send (Stop: Layer 3); under the card, in ink muted a step over Label size
  (`--brulion-text-margin`, 13 px, as the turn's meta; round 6: "'Local', 'main' small and dim"), where the
  thread works (Local / New worktree, a chevron where it opens a menu) and on the right the branch.
  A **new thread** on a wide window has its question, its suggestions and the card as one group in
  the middle of the pane, and nothing beside it (the Changes panel comes with the first change — a
  change made while a turn runs when the turn ends, the toggle counting the files meanwhile: UX
  benchmark round 5, "three columns of small text" while the answer streamed beside a diff) —
  the way a new conversation invites typing (UX benchmark round 2, `agent-start`: T3 Code's calm
  centred start beat a composer low under an empty area beside an empty panel). The thread's
  breadcrumb "project / thread" and its tools are the top bar's title row — one row, the title once.
  The foot's model button and approvals chip are in ink (`--brulion-fg`) at the controls' size (`--brulion-text-body`,
  14 px: they are buttons; round 4: "small, low-contrast", round 5 at Label size still "small and
  grey") with the focus ring; Send is the coral circle only with something to send (empty, an
  outlined Layer 2 circle — its faded coral read as the selected thread's row), Stop the coral
  circle with a square, a tooltip naming its key (Esc). While a turn runs the field says only "Your
  next message…", the key that sends it now as a key cap with "sends it now" at the line's end
  (round 5: the sentence placeholder read "long and low-contrast"). A pending **approval card** follows the
  thread's last message — right under the plan's waiting step — and never sits lower than just above
  the composer (a long thread: on it, the list's end above it; round 6: a short thread anchored at
  the foot to keep the card near the plan left the top third empty; round 4: mid-column far from the
  keys that answer it).
- **Thread bar** (Agenci, the top bar's title row on a wide window): the breadcrumb, then **two
  labelled toggles** — "Changes" with the count of uncommitted files as a neutral pill, "Terminal"
  — (an icon in ink muted and the word at Label size, Medium; on: the accent's tint (`--brulion-accent-bg`)
  and the icon in coral (`--brulion-accent`, the ≥ 3:1 mark against the bar; round 5: a `--brulion-bg-selected` pill
  measured 1.18:1), the word in ink, 600 — no coral edge: round 7 read the outlined pill "like an
  error state"; the tooltip with its key), the project's scripts
  when it has some, and the thread's menu — a speech bubble with dots (`message-square-more`), not a second "⋯"
  beside the top bar's More (round 6: "two identical '…' overflow buttons") —: Open in <editor>
  (Ctrl+O), Open in…, then the thread's own actions. The Changes toggle's tooltip and accessible name
  say what its count counts, "1 uncommitted file" (round 6: "'Changes 1' next to 'No changes in this
  turn' is contradictory"). No other icon there (UX benchmark round 4: "about eight small icon-only controls … compete with the
  breadcrumb"). The thread's name takes the room left (no cap; cut at its end, the whole name in its
  tooltip), and beside this bar the top bar's search field is an icon with the same key (round 5:
  "the thread title is cut" while the field took 340 px). Phones keep icon toggles.
- **Changes panel, a turn that changed nothing:** a thread whose latest turn changed no file (a
  question) **folds the panel to its toggle** — the thread takes the room, the toggle's count still
  names the uncommitted files from before (round 7, `agent-switch`: "a third of the width just to
  say 'No changes in this turn' on a question-only thread"); the toggle (Ctrl+D) shows it on that
  thread anyway, and a panel on its Files or Search tab, or showing another source than the turn,
  stays. Shown, it says "No changes in this turn", and under it the working tree's files from
  before named too — "The files are as they were before the turn · 1 uncommitted file from before
  it." — with a ghost "Show uncommitted" (the panel's source switched) (round 6: the bar's
  "Changes 1" read as contradicting the panel).
- **Terminal strip** (the terminal panel's tabs and tools): on a panel 720 px wide or more (not on
  touch) each tool is its 16-px icon **and its name** at Label size, Medium, ink muted — "New",
  "Split right", "Split down", "Maximize", "Find" — 28 px high, its tooltip the full name with its
  key, the name its accessible name; narrower, the icons alone (round 7, `agent-terminal`: "the tab
  strip's split/layout icons small and unlabelled"). On (the find bar open, maximized): the
  accent's tint and the icon in coral, as the thread bar's toggles.
- **Diff gutter:** the line numbers at the code's size (13 px desktop) in ink muted, not faint 12 px
  (round 7: "the diff's line numbers small and dim next to the chat text").
- **The terminal on a short window** (less than 640 px over it for the thread): the Changes panel
  folds to its toggle, the thread keeps the room; the toggle shows the panel beside the terminal
  anyway, until the terminal closes (round 6, `agent-terminal`: "three panes plus the terminal").
- **Changes panel footer:** the quick action coral only for work waiting on this view — Commit…
  is secondary while the turn shown changed nothing, with "1 uncommitted file" beside it in ink
  muted (round 4: "a primary orange Commit… under 'No changes in this turn' sends mixed signals");
  "Revert this turn…" only when the turn changed something; "Restore before Turn 1…" (ghost, its
  whole meaning in the tooltip).
- **Model chooser** (desktop menu, the phone's sheet later): Layer 3 (Layer 4 at night) with Float,
  radius 14; the agents on the left as rows (the browsed one `--brulion-bg-selected`, a coral dot on the one
  answering), the search field at the top of the models, models by provider under folding headings
  (Label, ink muted, a count in meta), each model by its own name with one line of what it is for in
  ink faint, the current one checked in coral text.
- **Messages:** the user's in a Layer 3 bubble (paper: coral at 10 %), the AI's as plain reading
  text with a small header (icon, "Asystent", time in meta); every message selectable (selection
  handles and the system's copy bar on touch); **change cards** on Layer 2: what changed (old line
  struck through, the new one with its chips) with "Pokaż zmiany" and "Cofnij". **In a thread of
  Agenci** the agent's messages are Transcript text with no header, the turns 20 px apart, a
  message's time in meta shown on hover; a block of code is a **code block** (Layer 2, radius 10,
  its language in meta at the top left, a ghost "Copy" at the top right, the text in mono at Label
  size in the syntax colours of its language — coloured line by line while it is written —, a
  diff's lines tinted across the block, never wrapping: it scrolls sideways, a fade at the edge
  where a line goes on); a table has no box and no tint, a quiet rule (ink muted at 28 %) under its header and between its rows, as T3 Code's, and spans the column with 44-px rows (round 5: "the answer's table is cramped" at its cells' width; the user's design-taste mock's tall rows — its header band not taken); a code span naming a file of the thread is a link. A **short thread starts at the top** of its list, as T3 Code's, the approval card right under its last message (round 6: anchored at the foot — round 5's choice, to keep the card near the plan — the judges read "a large empty area above it", and a streaming answer ran under the composer while the foot moved); the list keeps to its end while it follows it — the answer being written, the terminal opening under it — and its top edge **fades** (32 px, the page's ground to clear) while rows go on above it, so a message cut there reads as going on (round 6: "the answer's heading clipped under the top bar").
- **Progress block** (a running agent turn, above the answer being written): Layer 2, radius 14;
  "Working for 12 s" (Inter 600 a step over Label size — `--brulion-text-margin`, 13 px, as the turn's other
  meta: the plan's count, the work-log line; round 5: "small grey metadata" at
  12 px —, a calm spinner — a still coral dot while words stream) and what it does in ink muted;
  the plan's count ("Plan: 1 of 3 done") and its steps as a
  checklist at Body size in ink (round 4: "plan rows small grey text") — a 16-px mark: a faint ring
  not begun; in progress: coral ring, 600; done: green tick; failed: red; **waiting** behind an
  approval: an hourglass in ink muted and a "Waiting for you" status chip at the step's end (`--brulion-agent-bg`, ink at Label size — the thread row's "Needs approval" kind; round 5) (round 4: the coral ring
  "looks failed rather than pending"); the thought line under it cut at its end, never its start;
  the finished calls as the work-log line, the running call open (mono title, its files as links,
  the last six lines of its output). Once answered it becomes the **work-log line** in the same
  place: no surface, a chevron and "Worked for 17 s · Read 1 file · edited 1 file" in ink muted,
  opening onto the block.
- **Approval card:** Layer 2, radius 14, a 1-px coral border (the focus ring, 2 px, while it has
  the keyboard); a line icon of the action and the request as a sentence (Inter 600: "Agent wants
  to run a command"), its reason in ink muted, the command on one Layer 1 line in mono after "$ ",
  other values as name (ink muted) – value (mono) rows, "Details" (a chevron) over the raw input;
  the options as buttons — the first filled coral, the others outlined (secondary), a refusal
  ("Reject", "Deny") outlined too and tinted crimson on hover and focus (`--brulion-danger-bg`, crimson text and
  border) — each with its **key cap inside the button**, after its name (1…; Alt+1… from the field),
  drawn in the button's own ink: three equal buttons, the destructive one found by its tint, no
  badge beside a button that reads as a counter (UX benchmark round 3).
- **Agent row** (tree's Agenci, Code mode's threads): spinner or state icon in violet, title, project
  · state · files changed; waiting for you shows a violet "Czeka na Ciebie" chip. **A project's
  thread row** (32 px; two lines for a long title): its state mark in a 16-px slot before the title (spinner working,
  `circle-help` asking, `list-checks` a plan, `circle-alert` failed, a coral dot unread; nothing when
  done and read), the title taking every pixel it can — a second line when one would cut it (the row
  grows to 48 px; round 3: "Add tablespoons to th…" though the panel had room) —, and at the end of
  its first line how long ago in label size, ink faint — "teraz", "5 min", "3 godz.", "2 dni",
  "27 lis" — or "Błąd" in crimson after a failure; a question waiting is a **status chip** under the
  title ("Needs approval" / "Plan ready": `--brulion-agent-bg` pill, ink at Label size, Medium; the title then
  one line, the row 48 px) — not a coral word at the row's end that read as a button beside the
  card's own "Allow once" (round 4); an unread answer is marked (the coral dot, the title 600), not
  moved, and a thread whose turn runs stays first — the list holds still while a turn runs; the
  whole title in a tooltip when two lines still cut it. A thread is listed
  once: this device's threads never repeat under "Pracują". (2026-12-04, the UX benchmark's round 1:
  "today 11:28" and a dated duplicate cut the titles to "Explain the con…".)
- **Menus and sheets:** Layer 3 (menus) / Layer 2 (sheets) with Float, rows as above; bottom sheets
  with a 28-px top radius and a grabber.
- **Palette and switcher** (Ctrl K / Ctrl O, floating): a raised panel (`--brulion-bg-elevated`) over the modal scrim
  (`--brulion-scrim-modal`: the page recedes to about 3–3.5:1 and stays readable as context — round 6 of the UX
  benchmark read the deeper 2:1 of rounds 4–5 as "the dimmed page behind very dark, almost black",
  j03/j05, the one thing named against Brulion's palette); rows one line high, the title at Body, its description after it at 13 px
  (`--brulion-text-margin`, ink muted), the shortcut as key caps of the Body line's height (20 px, the letter at Label
  size); the footer 40 px under a hairline, its words ("navigate", "open", "close", "Type to search
  every command") at Body size in ink muted beside the same caps. Round 5 of the UX benchmark measured
  the old 12-px words and 16-px caps at 7.3:1 and the judges still read them as "tiny and faint":
  secondary text in the palette is a size problem, not a colour one. On a phone full screen, two-line
  rows, no footer.
- **Find bar:** the field across the editor, the count and ↑ ↓ ×; under it the options as labelled
  filter chips (icon and name at Label size, outlined, filled in ink while on, a tooltip saying what
  each does) — round 5 of the UX benchmark read the 14-px icon toggles as "tiny unlabelled glyphs"
  with no visible on state.
- **Toasts:** Layer 4 capsule with Float above the pill / status bar, one action at most. In the
  right corner; in the left one while "Replace in the whole notebook" is open (desktop and tablet),
  whose toasts stay for half a minute and whose buttons are on the right. The drawing board and the
  scanner fill the window and have their buttons in that corner: there the toasts stand in the lower
  right corner of the canvas (`ToastSlot`), what is drawn goes on under them, and the keyboard, which
  stays inside the dialog, reaches them. On a phone the drawing board scrolls, and "Close" and "Save"
  (or the question before a drawing is thrown away) stay at the dialog's lower edge over it.
- **Empty states:** one line of what is missing, one action; no paragraphs, no illustration tiles.

### Motion
Durations stay `--brulion-duration-instant` 70, `--brulion-duration-fast` 120, `--brulion-duration` 200, `--brulion-duration-slow` 320
ms; easing exponential ease-out (`--brulion-ease-enter`) for what arrives, ease-in (`--brulion-ease-exit`) for what leaves;
"Reduce motion" (or the system's) sets every duration to 0 and `--brulion-press-scale` to 1. One authored
moment: **a tick lands** — when a block gains state its tick slides 4 px in from the left and fades
in over 200 ms, and the status bar's matching item pulses once; nothing else in the margin moves.
Elsewhere motion explains place only: sheets and drawers slide from their edge, the inspector's
segments cross-fade (120 ms), the pill never hides while scrolling, a pressed button shrinks to 0.96.
**Light ⇄ dark** switches every colour at once under a veil of the old Ground that fades out over
`--brulion-duration-slow` (320 ms): a switch, not a jump cut (UX benchmark round 1: the theme scenario). The
switch is one step from anywhere — the rail's sun / moon, the palette ("theme", "dark", "light"),
Settings → Appearance — and the theme follows the system's by default (dark where the system says
nothing).

## Do's and Don'ts

- **Do** keep the note the brightest thing on screen; **don't** put a coloured surface behind it.
- **Do** mark state in the margin and in chips; **don't** add a coloured side stripe to a row,
  a card or a block (two marks of place, not state, are the exceptions: the current thread's coral
  bar in a list of threads, and a diff's added / removed line's bar in its sign's colour).
- **Do** give every colour one job; **don't** use coral for a warning or a delete.
- **Do** keep the phone's bottom to one bar (the pill — on Agents too, the composer standing above
  it —, or, with the keyboard up, the keyboard's toolbar or the composer in its place); **don't**
  stack bars.
- **Do** let chip rows scroll sideways; **don't** let them wrap or cut a name with "…".
- **Do** use Literata for what the user wrote; **don't** use it for buttons or labels.
- **Do** keep text ≥ 4.5:1, large text and marks ≥ 3:1, touch targets ≥ 44 px (`--brulion-touch-target`; rows 48 on phones, `--brulion-touch-target-comfortable`),
  the focus ring visible on every control, motion off with "Reduce motion".
- **Don't** use uppercase tracked labels, eyebrows, gradient text, glass, emoji icons or
  same-size card grids.

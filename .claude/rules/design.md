---
paths:
  - "web/src/components/**"
  - "web/src/shell/**"
  - "web/src/views/**"
  - "web/src/styles/**"
---

# Frontend rules: components, tokens, layout, overlays, text

`DESIGN.md` is normative for every value and every state of a component, `PRODUCT.md` for who the
app is for, `docs/REDESIGN.md` for screens and flows. This file says which carrier to reach for. A
rule ends with the test that enforces it (`path :: test title`) or says that nothing does yet.

## Where values live
- A design value (colour, type size, radius, spacing step, layout metric, duration, stacking level,
  touch target) is stated in `DESIGN.md` and declared once in `web/src/styles/tokens.css`. Change
  both in one commit, and a colour also in `rust/crates/brulion-app-ui/src/palette.rs`, whose
  values the running app writes over the stylesheet's.
  Enforced by: `tests/scripts/tst_design_tokens.py :: DESIGN.md, tokens.css and palette.rs agree`
- A stylesheet or a component never holds a colour literal (hex, `rgb()`, `hsl()`): it reads
  `var(--brulion-…)`.
  Enforced by: `web/src/styles/tokenHygiene.test.ts :: forbids raw hex color literals in component TSX/TS/CSS files outside theme.ts, tokens.css, and mock.ts fixtures`;
  `web/src/styles/tokenHygiene.test.ts :: forbids raw rgb()/rgba()/hsl() color literals in app.css and component TSX files`
- A token that is read is declared in `tokens.css`, and a new colour token has its Papier 2 value in
  `:root[data-theme='light']`.
  Enforced by: `web/src/styles/tokenHygiene.test.ts :: resolves every var(--brulion-*) reference in app.css and components to a token defined in tokens.css`;
  `web/src/styles/tokenHygiene.test.ts :: keeps dark (Nocny 2) and light (Papier 2) color token coverage 100% symmetric across tokens.css and mock CSS vars`

## Tokens: which family for what
- Surfaces part by shade, not by lines: `--brulion-bg` (the note), `--brulion-bg-rail`,
  `--brulion-bg-pane`, `--brulion-bg-sunken` (wells, fields' tracks), `--brulion-bg-elevated`
  (cards, menus, dialogs), `--brulion-bg-elevated2`; fills `--brulion-bg-hover`,
  `--brulion-bg-pressed`, `--brulion-bg-selected`; `--brulion-border*` only inside a component.
  Not enforced yet.
- A colour has one job: `--brulion-accent*` today, the current place, the one primary action and
  the margin; `--brulion-warning-*` reminders and alarms; `--brulion-danger*` overdue, errors and
  destructive actions; `--brulion-agent*` and `--brulion-tag-*` agents and tags; `--brulion-link`
  links; `--brulion-success*` synced and done; `--brulion-focus-ring` the focus ring only.
  Not enforced yet.
- Text sizes are `--brulion-text-*` (rem, so the system's and the user's text size apply), families
  `--brulion-font-reading` (what the user wrote), `--brulion-font-ui` (controls),
  `--brulion-font-mono` (numbers, times, code). No new `font-size` in px.
  Enforced by: `web/src/styles/scaleRatchet.test.ts :: holds every stylesheet at its baseline of raw px font sizes`
- Radii are `--brulion-radius-*`, gaps and paddings `--brulion-space-*`, transitions
  `--brulion-duration*` with `--brulion-ease-enter` or `--brulion-ease-exit`, so that "Reduce
  motion" switches them off in one place.
  Not enforced yet.
- `z-index` takes a level of the stacking scale: `--brulion-z-raised`, `--brulion-z-sticky`,
  `--brulion-z-floating`, `--brulion-z-popover`, `--brulion-z-overlay`, `--brulion-z-modal`,
  `--brulion-z-toast`, `--brulion-z-lock`, `--brulion-z-system`. No new number. What fills the
  window takes `--brulion-z-modal`; only the toasts, the lock and the recovery screen are above it.
  Enforced by: `web/src/styles/scaleRatchet.test.ts :: holds every stylesheet at its baseline of raw z-index values`;
  `web/src/styles/scaleRatchet.test.ts :: lets nothing stand above the dialogs but the toasts, the lock screen and the recovery screen`
- A control a finger uses is at least `var(--brulion-touch-target)` (44 px) in both directions, a
  row of a phone's list `var(--brulion-touch-target-comfortable)` (48 px). No new `44px` or `48px`
  as a width or a height.
  Enforced by: `web/src/styles/scaleRatchet.test.ts :: holds every stylesheet at its baseline of hard-coded 44 px and 48 px sizes`

## Components: which one for what
- A button is `Button` (`web/src/components/Button.tsx`): `primary` once per view, `secondary`,
  `ghost`, `danger` (with its word and an icon), `icon` (with `aria-label` and `title`), `loading`
  while it works. A raw `<button>` is for what `Button` does not draw (a row, a tab, a cell), and
  a file's count of them only goes down.
  Enforced by: `web/src/components/usageRatchet.test.ts :: holds every file outside components at its baseline of raw <button> elements`
- A dialog is `Modal` (`web/src/components/Modal.tsx`, `role` `dialog` or `alertdialog`, an
  `ariaLabel`): it brings the scrim, the focus trap, Esc, Android's Back and the focus's return. Do
  not put `role="dialog"` on an element of your own.
  Enforced by: `web/src/components/usageRatchet.test.ts :: holds every file outside components at its baseline of dialog roles outside Modal`;
  `web/src/shell/ResponsiveAndA11y.test.tsx :: manages dialog role, initial focus, Escape closing, and focus restoration across all 5 shell modals`
- A choice among a few views or modes is `SegmentedControl`: `role="tablist"` (the default) for the
  views of one panel, `role="radiogroup"` for a setting. It is one Tab stop; the arrows, Home and End
  move the choice and the focus together.
  Enforced by: `web/src/components/SegmentedControl.test.tsx :: moves the choice and the focus two options on two consecutive arrow presses`
- State beside text is a `Chip` (`due`, `reminder`, `overdue`, `scheduled`, `recurrence`, `done`,
  `tag`, `agent`; a button when it has `onClick`) or a `Badge` (a count or a status word:
  `neutral`, `danger`, `agent`, `accent`, `success`, `warning`, `info`), never a coloured side
  stripe on a row, a card or a block.
  Not enforced yet.
- A message that needs no answer is a toast: the store's `pushToast`, drawn by `ToastStack` with a
  tone's icon and at most one action; a dialog that fills the window takes it in by a `ToastSlot`.
  Enforced by: `web/src/styles/designRules.test.tsx :: marks a toast's tone with an icon, never with a coloured edge`;
  `web/src/shell/toastSlot.test.tsx :: stands on the surface of the dialog opened last, and in the corner of the window without one`
- Nothing to show is `EmptyState` (one line, one action), a key hint is `Kbd`, waiting is `Spinner`
  or a `Button` with `loading`. Icons are `lucide-react` or, for the app's own set, `BrulionIcon`,
  in `currentColor`; never an emoji.
  Not enforced yet.
- A menu is `Menu` (`useContextMenu`: right-click, long press), a popover `Popover`, a switch
  `Switch`, a field `Field` (`b-field--page` where the page is under it), a name `Tooltip` (palette →
  Component gallery); hand-written `role` menu, listbox, switch, tooltip, `title=`, `b-field` only go down.
  Enforced by: `web/src/components/usageRatchet.test.ts :: holds every file outside components at its baseline of hand-written menus`;
  `web/src/components/gallery/ComponentGallery.test.tsx :: has a section for every component web/src/components exports`
- A class a TSX file writes must have a rule: for `m10a-banner--<modifier>` a test checks it.
  Enforced by: `web/src/styles/m10aBanner.test.ts :: gives every m10a-banner modifier used in TSX a CSS rule`

## Layout: three bands
- The only breakpoints are the bands of `DESIGN.md`: phone `@media (max-width: 599px)`, tablet
  `@media (min-width: 600px) and (max-width: 899px)`, desktop `@media (min-width: 900px)`; in
  TypeScript `useViewport().mode` (`web/src/shell/useViewport.ts`). No other width in a media
  query.
  Enforced by: `web/src/styles/scaleRatchet.test.ts :: allows only the three layout bands and the recorded widths in @media queries`;
  `web/src/shell/ResponsiveAndA11y.test.tsx :: renders Tablet breakpoint (820×1180) with fixed narrow rail and unobstructed reading sheet`
- The phone's shell (the pill, the drawers, sheets in place of popovers) is not a band: it is
  `:root[data-mobile-shell='true']`, set for a window narrower than 720 px and for a phone in
  landscape. Style it by that attribute, not by a media query.
  Enforced by: `web/src/shell/AndroidMobileUi.test.tsx :: keeps phone rotated to landscape (e.g. Pixel 914×411) in mobile shell instead of 3-pane desktop`
- What is fixed to an edge of the phone's screen keeps clear of the system's bars and the keyboard:
  `--brulion-safe-top`, `--brulion-safe-right`, `--brulion-safe-bottom`, `--brulion-safe-left`,
  `--brulion-ime-bottom`.
  Enforced by: `web/src/shell/AndroidMobileUi.test.tsx :: defines rem-based typography scale and --brulion-font-scale / horizontal safe-area tokens`

## Hover and focus
- What a pointer reveals, the keyboard reveals too: the `:focus-within` (or `:focus-visible`) twin
  stands in the same selector list as `:hover`, as in `.block-row:hover .block-actions-btn,
  .block-row:focus-within .block-actions-btn`.
  Not enforced yet.
- A phone has no hover. Under `:root[data-mobile-shell='true']` a control that hover reveals is
  shown always, or for the focused or expanded row (`.block-row[data-focused='true']
  .block-actions-btn`); it is never left unreachable. A control grows to its touch target there and
  under `@media (pointer: coarse)`.
  Not enforced yet.
- Do not draw a focus ring of your own and do not remove one: the app draws `outline: 2px solid
  var(--brulion-focus)` for keyboard use only (`:root[data-input-modality='keyboard']
  :focus-visible`). Inside a container that clips, set `outline-offset: -2px`.
  Enforced by: `web/src/shell/nativeFeel.test.ts :: defaults to pointer modality, switches to keyboard on Tab/Arrows, and returns to pointer on pointerdown`

## Overlays
- A popover or a menu is `Popover` or `Menu`: Esc closes the top one only, Android's Back closes it
  before a dialog; portalled out of clipping parents, off the status bar and the pill, a bottom sheet
  in the phone's shell. A drawer of your own registers with `useOverlay` and `useAndroidBackHandler`.
  Enforced by: `web/src/components/Popover.test.tsx :: closes on Android's Back before a Modal under it, and Escape closes it alone`
- Closing an overlay returns the focus to the control that opened it (`useFocusReturn`).
  Enforced by: `web/src/shell/deepAuditShellRegression.test.tsx :: Modal moves focus inside on open and preserves focus restoration across inline onClose re-renders`;
  `web/src/components/Popover.test.tsx :: portals out of its parent, moves the focus to its first control and gives it back to the trigger on Escape`
- A popover stacks at `--brulion-z-popover`; a sheet, a drawer and their scrim at `--brulion-z-overlay`;
  a dialog at `--brulion-z-modal` over `--brulion-scrim-modal`; the phone's drawers over `--brulion-scrim-drawer`.
  Not enforced yet.
- A dialog with typed or drawn work asks before it throws the work away, whichever way it is closed
  (`useDiscardConfirm`, `InlineConfirm`), the safe answer focused; a clean one or a one-line name
  closes at once. A field that is part of a view keeps its draft per note or PDF while the app runs.
  Enforced by: `web/src/shell/UnsavedWorkProtection.test.tsx :: Unsaved work protection — dialogs and view drafts`

## Text
- Every string a user reads or hears (text, `aria-label`, `title`, a placeholder) comes from
  `const { t } = useI18n()` with its key in `web/src/i18n/en.ts`, `pl.ts` and `de.ts`; counts use
  `tp` and the plural forms of each language. Polish keeps its diacritics.
  Enforced by: `web/src/i18n/i18n.test.ts :: keeps 100% identical recursive key trees across pl, en, and de with zero missing or extra keys`;
  `web/src/i18n/i18n.test.ts :: maintains identical interpolation placeholders and balanced braces across pl, en, and de`
- Leave room for the longest of the three languages: no width cut to the English word.
  Enforced by: `web/src/styles/QaUiUxCssFixes.test.ts :: P1-6: widens desktop framed margin gutter to fit PL/EN/DE labels without left-edge clipping`

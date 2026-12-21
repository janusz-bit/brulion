# UI copy bound by checks

Four checks keep the words of the web UI right in Polish, English and German. They run in
`npm --prefix web run check` (Vitest and oxlint) and in `web.yml`; none needs a build.

## Counts and plurals

A string whose noun depends on a number is a **triple**: `<base>One`, `<base>Few`, `<base>Many`
in all of `web/src/i18n/{pl,en,de}.ts`, rendered with `tp('<base>', n, params)` (from
`useI18n()`) or `translatePlural(language, '<base>', n, params)` outside React.

* Polish uses all three forms (1 / 2–4 and 22–24 / 0, 5–21, 25–31…), English and German use `One`
  and `Many`; their `Few` is the same text as `Many` (a different `Few` would be dead copy).
* `{count}` is the number the form was chosen by. A caller that shows it formatted ("12.4k") passes
  it as `params.count`; the form still follows `n`.
* A noun after `z`/`do`/`von` agrees with the number after it, so such a triple is keyed by that
  number: `settingsSyncProgressAria` is `{done} z {count} pliku|plików` and is called with the
  total as `n`.
* **Several counts in one sentence** are built from fragments: the sentence has plain
  placeholders (`replaceAppliedToast`: `Zamieniono {occurrences} na {pages}`) and each fragment is
  a triple (`replaceOccurrencesCount`, `replacePagesCount`). The generic nouns `countPages`,
  `countNotes`, `countWords`… serve the label-style sentences ("Zaimportowano: 1 strona i 22
  załączniki": the nominative after a colon).
* Polish keeps a label or an abbreviation where the number follows the noun (`Pliki: {count}`,
  `{count} str.`); English and German still need their triple.
* `translate()` has no copy of its own: it fills placeholders and nothing else.

`web/src/i18n/pluralCoverage.test.ts` finds what is left: a noun after a number outside a triple
(Polish: any word that is not a unit, a preposition or an abbreviation; English: a plural noun in
`-s`; German: a capitalised word), the `(s)` / `(en)` hacks, a partial triple, an English or German
`Few` that differs from `Many`, three equal Polish forms with a noun after the number. Its reviewed
exceptions live in `web/src/i18n/pluralAllowList.ts` (typed by key, each with a reason; an entry the
detector no longer needs fails the test). `plurals.test.ts` renders every triple at sixteen counts
and the sentences at 1, 2, 5 and 22.

## No literals in components

Text the user reads comes from the dictionaries: JSX text, `aria-label`, `placeholder`, `title`,
`alt`, `label`, `aria-description` and friends, and the strings a JSX expression puts on the screen
(`{on ? 'ON' : 'OFF'}`). `web/src/i18n/hardcodedLiterals.test.ts` parses every non-test `.tsx` file
and fails on one that is not exempt.

* Exempt by pattern: keyboard shortcuts (`Esc`, `Ctrl+Shift+H`, ` (Alt+←)`), URLs and e-mail
  addresses.
* Everything else that is not language (brands, units, code, file names, example values) is listed
  in `web/src/i18n/literalAllowList.ts` by **file and exact text** (never by line) with the reason.
  A stale entry fails the test.
* Out of scope: user-visible strings in `.ts` files (store toasts, thrown errors shown in the UI)
  and text that comes from Rust.

## Sentence case

Every English label, title, button, menu item, tab and section name is in sentence case
(`docs/UI-COPY.md` §3). `web/src/i18n/sentenceCase.test.ts` scans every value of `en.ts` with the
detector in `web/src/i18n/sentenceCase.ts` and fails on a capitalised word that is not the first
word of a sentence or of a clause that stands alone (after `. ` `? ` `! ` `: `, ` · `, `→`, a new
line or an opening quote) and is not exempt.

* Exempt by shape, with no entry: single letters, acronyms and codes of capitals and digits (`PDF`,
  `A4`, `BRL1`), names with a capital inside (`CalDAV`, `KiB`, `PDFs`), paths, URLs, `key:value`
  queries, `#tags`, `[[wikilinks]]`, `` `code` `` and `{placeholders}`.
* Everything else that is capitalised on purpose is in `sentenceCase.ts` with its reason:
  `ALLOWED_WORDS` for a proper noun, a key or a day/month name (allowed wherever it stands) and
  `ALLOWED_PHRASES` for a fixed phrase (`Claude Code`, `Microsoft To Do`, `Back to Journal`) that
  allows its common words only inside it. An entry nothing in the dictionary needs any more fails
  the test.
* The test also runs the detector on its own examples ("Keep Local", "Run Import", "Version
  History" caught; sentence case, prose, proper nouns and acronyms passed).

## Accessibility lint

`web/.oxlintrc.json` turns the `jsx-a11y` plugin on for `npm run lint`. Two traps:

* `plugins` **replaces** oxlint's default list, so the config names `typescript`, `unicorn` and
  `oxc` again; dropping them silently turns 39 rules off.
* `anchor-ambiguous-text` is a restriction rule and is on only because the config says so.

One rule is off by decision: `jsx-a11y/prefer-tag-over-role` (367 hits). It is not in
eslint-plugin-jsx-a11y's recommended set, and obeying it would replace live regions with
`<output>`, custom dialogs with the native `<dialog>` (which clashes with `useOverlay` and
stacking) and ARIA listboxes with `<select>`.

A line may switch a rule off only as `// oxlint-disable-next-line jsx-a11y/<rule> -- <reason>`
(in JSX children `{/* … */}`), for the next line, naming the rules, with a reason of at least 15
characters. `web/src/test/oxlintConfig.test.ts` checks that, that the plugin list keeps the
defaults, that every rule of the installed oxlint is known (an upgrade that adds one fails), that
only the decided rule is off, and that the number of such comments stays at or under
`A11Y_DISABLE_CEILING` (lower it when one goes; never raise it). The reasons in use:

| Rule | Why a line disables it |
|---|---|
| `no-autofocus` | The first field of an editor or dialog the user has just opened takes focus (WAI-ARIA APG). Moving the call into an effect would be the same behaviour with a weaker lint, which is not allowed. |
| `no-noninteractive-tabindex` | A scrollable region must be reachable by keyboard (WCAG 2.1.1; WebKit does not focus scrollers), or a composite widget has one tab stop with its own keys. |
| `no-noninteractive-element-interactions`, `click-events-have-key-events` | A dialog or alert handles its own keys (eslint-plugin-jsx-a11y allows that by default, oxlint does not); a click handler only stops the click reaching the editor line under a card; a pointer gesture (drag, double-click, drop) whose keyboard path is named in the reason. |
| `no-static-element-interactions` | A container receives the keys of the controls inside it, or a row is the click area of a treeitem. |
| `no-redundant-roles` | The explicit role is a contract: `role="list"` on a `ul` without markers keeps the list in WebKit and VoiceOver, and the grid's `row`/`columnheader`/`gridcell` are what tests (jsdom, Playwright) and assistive technology select by. |
| `role-supports-aria-props`, `no-interactive-element-to-noninteractive-role`, `no-noninteractive-element-to-interactive-role` | Combinations that ARIA 1.2 and ARIA in HTML allow (`aria-readonly` on `gridcell`, `role=row` on `tr`, `role=grid` on `table`) and oxlint's role data does not know. |
| `media-has-caption` | The notebook has no caption track for the user's own recordings; an empty `<track>` would only silence the rule. |

Fixed, not disabled: backdrops, propagation guards and key-delegation wrappers without semantics of
their own are `role="presentation"`; menus and toolbars are focusable containers (`tabIndex={-1}`);
decorative separators are `aria-hidden`; empty table headers have a label; switches carry
`aria-checked`; a checkbox no longer claims `aria-haspopup`; a click-only terminal link and tab can
be used from the keyboard; an image that opened its viewer only on click has an Open button in its
toolbar; a role the element already had (`role="region"` on a labelled `section`) was removed.

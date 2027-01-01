# Brulion — UI copy standard

This document is the standard for every user-visible string in Brulion across English (`en`),
Polish (`pl`), and German (`de`). Apply it whenever adding or editing interface text (see the
`ui-copy` skill in `.agents/skills/ui-copy/SKILL.md`).

## 1. Where the text lives

- **Web / Tauri / WASM UI:** `web/src/i18n/en.ts`, `web/src/i18n/pl.ts`, `web/src/i18n/de.ts`
  (flat `key: 'text'` dictionaries, 5,704 keys each at commit `590711d04`, identical key sets;
  `TranslationDict` is typed from `pl.ts`, mirrored into `contracts/i18n/{en,pl,de}.json` via
  `node scripts/export-i18n-contracts.mjs`). Components read strings through `useI18n()`
  (`web/src/i18n/useI18n.ts`), which returns `{ language, t, tp }`: `t(key, params?)` and
  `tp(pluralKey, count, params?)`.
- **Rust crates & CLI:** `tr!("brulion::<module>", "English text", args…)` with `%1`…`%99` and
  `%n` placeholders. Polish and German translations live in
  `rust/crates/brulion-tr/src/catalog.rs`, checked by `rust/crates/brulion-tr/tests/catalog.rs`.
  Polish plural selection in Rust uses `brulion_dates::polish_plural`
  (`rust/crates/brulion-dates/src/names.rs`).
- **Android native strings:** `src-tauri/plugins/brulion-android/android/src/main/res/values*/strings.xml`,
  checked by `tests/scripts/tst_android_resources.py`.

## 2. Voice and tone

`PRODUCT.md` ("Brand Commitments"):

> Voice: plain, short, friendly, never marketing; the same tone in English, Polish and German.
> No user research, analytics, testimonials or usage numbers exist: never invent them.

In practice (verified against all three dictionaries):

- **No exclamation marks** outside Markdown/code syntax samples (`[!NOTE]`, `![[…]]`, `!alarm`,
  `!=`): 0 exclamation marks in user prose across all 5,704 keys in `en`, `pl`, and `de`.
- **No apologies or filler:** no *Sorry* / *Oops* / *successfully* (`en`: 0 / 0 / 0), no
  *Niestety* / *Przepraszamy* / *pomyślnie* (`pl`: 0 / 0 / 0), no *Leider* / *erfolgreich*
  (`de`: 0 / 0). Avoid *Please* / *Bitte* (`en`: 1, `de`: 4).
- **Address the user directly** ("you"), state what happened and what the user can do next.
- **No emoji as UI icons** (`DESIGN.md` forbids emoji in icon slots; use Lucide line icons).

## 3. Letter case

Use **sentence case** for every label, title, button, menu item, tab, and section name.

- `DESIGN.md` ("The Sentence Case Rule"): *"No uppercase tracked labels and no eyebrows above
  headings; a section is named in sentence case at Label size."*
- Every English string of `web/src/i18n/en.ts` follows it, and `web/src/i18n/sentenceCase.test.ts`
  keeps it so: the first word of a sentence (or of a clause that stands alone: after `. ` `? `
  `! ` `: `, ` · `, `→` or an opening quote) is capitalised, every other word is lower case
  unless it is on the reviewed allow-list. "Keep local", "Run import", "Version history" — never
  "Keep Local", "Run Import", "Version History".
- Proper nouns, product names, acronyms and key names keep their normal capitalisation
  (`Nextcloud`, `CalDAV`, `Syncthing`, `GitHub`, `PDF`, `AI`, `Ctrl`, `Enter`, `JSON Canvas`, days
  and months). Acronyms, codes of capitals and digits (`A4`, `BRL1`), names with a capital inside
  (`CalDAV`, `KiB`, `PDFs`), single letters and anything that is not a word of the sentence (paths,
  URLs, `key:value` queries, `#tags`, `[[wikilinks]]`, `` `code` ``, `{placeholders}`) need no entry.
- Any other capitalised word is added to `ALLOWED_WORDS` (one proper noun, used anywhere) or
  `ALLOWED_PHRASES` (a fixed phrase, such as `Claude Code` or `Microsoft To Do`, allowing its common
  words only there) in `web/src/i18n/sentenceCase.ts`, each with a reason. An entry nothing in the
  dictionary needs any more fails the test, so the lists stay tight. Prefer rewording to a new entry.
- A reference to a screen is written as the screen's own name ("Settings → Sync", "Back to
  Journal"); a button or tab in a message is quoted as it is labelled ("click “Start session”").
- German capitalises nouns as usual; Polish and German are not checked by this rule.

## 4. Terms

Use the established term consistently across all three languages:

| English | Polish | German |
|---|---|---|
| Calendar | Kalendarz | Kalender |
| Task, Tasks | Zadanie, Zadania | Aufgabe, Aufgaben |
| Page, Pages, All pages | Strona, Strony, Wszystkie strony | Seite, Seiten, Alle Seiten |
| Note | Notatka | Notiz |
| Block | Blok | Block |
| Flashcards | Fiszki | Lernkarten (never *Karteikarten*) |
| Habit, Habits | Nawyk, Nawyki | Gewohnheit, Gewohnheiten |
| Canvas | Tablica | Canvas |
| Graph | Graf | Graph |
| Attachment, Attachments | Załącznik, Załączniki | Anhang, Anhänge |
| Agent, Agents | Agent, Agenci | Agent, Agenten |
| Projects | Projekty | Projekte |
| Threads | Wątki | Threads |
| Extension, Extensions | Rozszerzenie, Rozszerzenia | Erweiterung, Erweiterungen |
| Settings | Ustawienia | Einstellungen |
| Reminder, Reminders | Przypomnienie, Przypomnienia | Erinnerung, Erinnerungen |
| Template, Templates | Szablon, Szablony | Vorlage, Vorlagen |
| Trash | Kosz | Papierkorb |
| Conflict, Conflicts | Konflikt, Konflikty | Konflikt, Konflikte |
| Backups | Kopie zapasowe | Sicherungen |
| Favorites / Recent | Ulubione / Ostatnie | Favoriten / Zuletzt |
| Properties | Właściwości | Eigenschaften |
| Command palette | Paleta poleceń | Befehlspalette |
| Keyboard shortcuts | Skróty klawiszowe | Tastenkürzel |
| Version history | Historia wersji | Versionsverlauf |
| Appearance / Theme / Language | Wygląd / Motyw / Język | Aussehen / Design / Sprache |
| Today / Tomorrow / Yesterday | Dziś / Jutro / Wczoraj | Heute / Morgen / Gestern |
| Save / Cancel | Zapisz / Anuluj | Speichern / Abbrechen |
| Delete / Remove | Usuń / Usuń | Löschen / Entfernen |
| Rename / Duplicate / Move | Zmień nazwę / Duplikuj / Przenieś | Umbenennen / Duplizieren / Verschieben |
| Add / Create / Edit | Dodaj / Utwórz / Edytuj | Hinzufügen / Erstellen / Bearbeiten |
| Copy / Paste | Kopiuj / Wklej | Kopieren / Einfügen |
| Undo / Redo / Retry | Cofnij / Ponów / Spróbuj ponownie | Rückgängig / Wiederholen / Erneut versuchen |
| Open / Close | Otwórz / Zamknij | Öffnen / Schließen |
| Restore / Refresh | Przywróć / Odśwież | Wiederherstellen / Aktualisieren |
| Share / Export / Download | Udostępnij / Eksportuj / Pobierz | Teilen / Exportieren / Herunterladen |
| Connect / Disconnect / Send | Połącz / Rozłącz / Wyślij | Verbinden / Trennen / Senden |
| Loading… / Saving… / Saved | Ładowanie… / Zapisywanie… / Zapisano | Wird geladen… / Wird gespeichert… / Gespeichert |
| Error | Błąd | Fehler |

## 5. Plural forms

Whenever a noun's form depends on `{count}`, define a **triple** of keys — `<key>One`, `<key>Few`,
`<key>Many` — in all three dictionaries, call `tp('<key>', count, params?)` (backed by
`translatePlural` in `web/src/i18n/index.ts`), and add the corresponding row to `EXPECTED` in
`web/src/i18n/plurals.test.ts` (TypeScript enforces that every `PluralKey` has a test row).

- **Polish (`pluralizePolish`):**
  - `One`: `1` — `1 strona`
  - `Few`: last digit `2–4` and last two digits not `12–14` — `2 strony`, `22 strony`
  - `Many`: all other counts (`0`, `5–21`, `25–31`, `112`, …) — `0 stron`, `5 stron`, `12 stron`, `112 stron`
- **English and German:** `One` for `1`, `Many` otherwise (`<key>Few` still exists in `en.ts` and
  `de.ts` and repeats `<key>Many`).
- Sign is ignored and fractional counts are truncated.
- A string that only labels a number without inflecting a noun (e.g. `Attendees · {count}`) does
  not need a triple.

## 6. Placeholders

- Web strings use `{name}` placeholders replaced via `replaceAll` (`web/src/i18n/index.ts`); any
  missing parameter stays literally visible as `{name}`.
- Rust `tr!` strings use `%1`, `%2`, … and `%n`.
- Every key must declare the **exact same placeholder set** in `en`, `pl`, and `de`.
- Write **whole sentences with placeholders**, never concatenated fragments — English, Polish, and
  German have different word order and case inflection.

## 7. Punctuation

- **Ellipsis:** always the single character `…` (U+2026), never three dots `...` outside a syntax
  sample (`en`: 235 vs. 2 syntax samples; `pl`: 238 vs. 2; `de`: 235 vs. 2).
- **Quotation marks:**
  - English: “ ” (`en`: 55 typographic)
  - Polish: „ ” (`pl`: 68 typographic; only 2 straight quotes in HTML attribute samples)
  - German: „ “ (`de`: 69 typographic; only 2 straight quotes in HTML attribute samples)
- **Em dash:** always spaced (` — `): `en` 65 / 0 unspaced, `pl` 69 / 0, `de` 59 / 0; never a
  spaced hyphen (` - `: 0 in all three).
- **Middle dot (`·`):** separates facts on a single meta line (`Dziś · piątek`, `3 zadania · 1 zaległe`).
- **Arrow (`→`):** denotes a navigation path through menus (`Settings → Appearance → Theme`).
- **Full stops:** no full stop at the end of a label, heading, button, or menu item; a full
  sentence (description, hint, confirmation) ends with one. Abbreviations keep their dots.

## 8. Errors and empty states

- **Action errors:**
  - English: `Could not <verb> <object>` (39 exact-case / 63 total; prefer over `Couldn't`, never `Failed to`)
  - Polish: `Nie udało się <bezokolicznik>` (72)
  - German: `<Objekt> konnte nicht <Partizip> werden` (56 exact-case / 60 total)
- **Short status badges:** `<Thing> failed` / `Błąd <czego>` (26) / `<Vorgang> fehlgeschlagen` (31).
- Place the specific cause from a placeholder after a colon or in parentheses, and name what the
  user can do when an action is available.
- **Empty states** (`DESIGN.md`): one line stating what is missing and one action; no paragraphs,
  no illustration tiles. Pattern: `No <things> …` / `Brak <czego>` / `Keine …` (or `Noch keine …`).

## 9. Truth in copy

- Every string must claim **only what the code actually does**. Verify every state word (`saved`,
  `synced`, `encrypted`, `deleted`), every number, and every privacy/security promise (such as
  "never leaves this device") against the implementation (`file:line`).
- Never invent user numbers or claims (`PRODUCT.md`) and never ship silent fallback lies
  (`CLAUDE.md` "No green stubs, fake handlers, or weakened contracts").

## 10. No hard-coded strings

- Never place user-visible literal text directly in `.tsx` files: text nodes, `placeholder`,
  `title`, `aria-label`, or `alt` must come from `t(…)` / `tp(…)`.
- Never place user-visible literal text in Rust crates outside `tr!(…)`.

## 11. What is checked today and what is not

- **Checked automatically today** (see also `docs/UI-COPY-CHECKS.md` for rule details and allow-lists):
  - `web/src/i18n/i18n.test.ts`: identical key sets across `en`/`pl`/`de`, no empty string,
    identical `{placeholder}` sets, every parameter filled, German uses *Lernkarten* (never
    *Karteikarten*).
  - `web/src/i18n/plurals.test.ts`: every `PluralKey` triple has expected outputs for Polish,
    English, and German counts (1, 2, 5, 22, …).
  - `web/src/i18n/pluralCoverage.test.ts` (+ `web/src/i18n/pluralAllowList.ts`): flags count
    strings with a noun outside a `One`/`Few`/`Many` triple, `(s)`/`(en)` hacks, partial triples,
    and dead `en`/`de` `Few` divergences.
  - `web/src/i18n/hardcodedLiterals.test.ts` (+ `web/src/i18n/literalAllowList.ts`): flags
    user-visible literal strings in non-test `.tsx` files (`placeholder`, `title`, `aria-label`,
    `alt`, text nodes, expression children).
  - `web/src/i18n/sentenceCase.test.ts` (+ the detector and allow-list in
    `web/src/i18n/sentenceCase.ts`): fails on a Title-Case English label, on an allow-list entry
    nothing needs, and checks the detector itself (`Keep Local`, `Run Import`, `Version History`
    caught; sentence case, prose, proper nouns, acronyms passed).
  - `web/.oxlintrc.json` + `web/src/test/oxlintConfig.test.ts`: runs oxlint's `jsx-a11y` plugin
    alongside default plugins with zero blanket disables and a ratcheted next-line disable ceiling.
  - `rust/crates/brulion-tr/tests/catalog.rs`: every Rust `tr!` row translated with matching `%`
    markers.
  - `tests/scripts/tst_android_resources.py`: Android `strings.xml` parity across `en`/`pl`/`de`.
- **Not checked automatically yet** (tracked in `TODO.md`):
  - User-visible literals inside non-TSX `.ts` files (store toasts, thrown errors).

## Appendix A — Not consistent yet (historical snapshot at `590711d04`, 2026-12-20)

Existing debts captured before the plural/literal check pass (do not copy these inconsistencies into new text; count strings and known TSX literals listed below are now enforced by Section 11's checks):

- **Count strings:** 214 keys contain `{count}`; 21 belong to the 7 plural triples
  (`canvasStatsCards`, `canvasStatsLinks`, `graphConnections`, `projectsOpenThreads`,
  `searchResultsCount`, `settingsSyncConflicts`, `syncConflict`), and 193 sit outside a triple
  (including uninflected forms such as `projectsCountSummary` `{count} projektów` and
  `syncToastConflict` `{count} conflict(s)`). Five keys still compute plural words in code
  (`web/src/i18n/index.ts`), and `i18n.test.ts` currently pins `"Zamieniono 4 wystąpień na 2 stronach"`.
- **Empty-state full stops:** 118 `*Empty*` keys; 69 end with a full stop, 49 do not.
- **Known hard-coded TSX literals:** `web/src/shell/ObsidianSettingsPanels.tsx`,
  `web/src/shell/SelectionToolbar.tsx`, `web/src/views/BasesView.tsx`,
  `web/src/views/CalendarAddDialog.tsx`, `web/src/views/CalendarEventDialog.tsx`.
- **Split terms across dictionaries:**
  - *notebook*: `en` notebook (134) / vault (38); `pl` brulion (105 + 61 inflected) / notatnik (90) / sejf (3); `de` Notizbuch (143) / Vault (11) / Tresor (7)
  - *journal* (`de`): Tagebuch (15; used in the rail and pinned for one key in `i18n.test.ts`) / Journal (24)
  - *tags* (`de`): Tags (65) / Schlagwort/-wörter (4)
  - *alarm* (`de`): Alarm (18) / Wecker (14)
  - German address: *du*/*dein* (~74) vs. *Sie*/*Ihre* (~25)
  - Button/panel splits: Inspector (`pl` Inspektor / Panel boczny; `de` Inspektor / Seitenleiste),
    Outline (`pl` Konspekt / Spis treści), Done (`pl` Gotowe / Zrobione / Ukończone; `de` Erledigt / Fertig),
    Reset (`pl` Przywróć / Reset), Reload (`pl` Odśwież / Wczytaj ponownie), Apply (`de` Anwenden / Übernehmen),
    Stop (`de` Stopp / Stoppen / Anhalten), Show (`de` Anzeigen / Zeigen), Expand/Collapse (`de` Aufklappen/Ausklappen, Einklappen/Zuklappen),
    Snooze (`pl` Drzemka / Odłóż; `de` Schlummern / Zurückstellen), Dismiss (`pl` Zamknij / Odrzuć)
  - English apostrophes: straight (60) vs. typographic (23); possessive "my" (8 buttons) vs. "your" (151)

## Appendix B — How the numbers were counted

All counts above were measured directly from `web/src/i18n/{en,pl,de}.ts` at commit `590711d04`
using a Python parser extracting every `key: 'value'` entry (5,704 entries per language), checking
substring and regex matches for `…` vs. `...`, quotation marks, spaced/unspaced `—` and ` - `,
`!` outside `[!` / `![[` / syntax-sample keys (`slashAlarmTitle`, `fontPickerPangramMono`), error
phrases, filler words, `{count}`, `*Empty*` keys, and exact-label term matches across all three
dictionaries.

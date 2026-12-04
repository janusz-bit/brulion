# Brulion translations

Interface texts are in English in the code (`qsTr()` in QML, `tr()` / `QCoreApplication::translate()`
in C++). English is the app's default language (also in the browser and on a Polish system);
`brulion_pl.ts` is the Polish translation and `brulion_de.ts` the German one, chosen in the first
step of the introduction or in the settings (the languages: `src/core/dates/languages.h`).
`brulion_en.ts` holds only the English plural forms of texts with `%n`. The same files also translate
the `brulion-cli` command line (context `brulion::cli`, see [docs/CLI.md](../docs/CLI.md#language)):
the names of commands, options and values (`task add`, `--due`, `todo`, `today`) stay unchanged in
the translation.

A new language: its entry in `languages.h` (code, own name, Qt locale, decimal comma),
`I18N_TRANSLATED_LANGUAGES` in the top-level `CMakeLists.txt`, `TS_FILES` of `src/cli/CMakeLists.txt`,
Qt's own catalogues in `src/app/ui/CMakeLists.txt`, its words where notes are read (`dates`: names,
formats, the natural-language and recurrence parsers; `calc`), the documentation notebook
(`src/app/shell/guide/<code>/`, its folder name in `notebook::docsNotebookFolder()`, its
changelog page in `scripts/release.sh`, its language in `tst_extensions_docs`' `kGuideLanguages`),
the sample notebook and the new extension page (`demovault.cpp`, `newExtensionPage()`), the
interface words of the built-in extensions (`src/core/extensions/builtin/*.luau`, their
`INTERFACE` tables) — docs/ARCHITECTURE.md "English first, other languages too".

## Refreshing

```sh
scripts/remote-build.sh -n i18n update_translations   # lupdate: new texts go into every .ts file
rsync -a laptop:work/brulion-i18n/src/i18n/ i18n/      # the .ts files come back from the laptop
```

New entries have `type="unfinished"` — translate them (Qt Linguist or a text editor). The `.qm`
files are compiled by the normal build (`lrelease` in the `brulion` target, a second time for
`brulion-cli`); its output shows the number of untranslated texts.

## Texts in Rust

The Rust half of the core (docs/RUST.md R12) marks its interface texts with `tr!("context", "text")`
(crate `brulion-tr`) and asks Qt for their translations at run time — the same catalogs. After adding
or changing one, run `scripts/rust-tr.py`: it writes `src/core/bridge/trtexts.cpp`, where lupdate
finds the texts beside the C++ and QML ones (`update_translations` would otherwise drop them:
`-no-obsolete`), and adds the new ones to `brulion_pl.ts` and `brulion_de.ts` at once (unfinished,
with the Rust file and line for translators). ctest `rust_tr` fails while either is out of date.

## Rules

* Plurals always through `%n`: `qsTr("%n note(s)", "", n)`. Polish has three forms:
  1 (`notatka`), 2–4, 22–24 … (`notatki`), 0, 5–21, 25–31 … (`notatek`); English has two.
* Whole sentences in one text — do not glue sentences together from pieces (word order and
  inflection in Polish depend on the whole). A text passed as `%1` should not need inflecting;
  when it does, use separate texts for the variants or a colon („Wersja: %1”).
* The same English text with two meanings in one context gets a disambiguating comment:
  `qsTr("Normal", "text width")` (normal width ≠ normal size).
* Buttons: a verb in the imperative mood („Zapisz”, „Anuluj”, „Usuń”, „Przywróć”).
  Questions in confirmation dialogs: the infinitive („Usunąć na zawsze?”).
* Typography: quotation marks „…”, ellipsis …, en dash – or em dash — as in the source,
  non-breaking spaces (`&#xa0;`) kept.
* No grammatical gender where the subject is unknown (a page title, a folder):
  „Element „%1” trafi do kosza”, „Przywrócono „%1””.

## Glossary

| English | Polish |
|---|---|
| notebook, vault (ours) | notatnik |
| vault (Obsidian) | skarbiec |
| note / page | notatka / strona |
| journal, daily note | dziennik, notatka dzienna |
| block, outline, outliner | blok, konspekt |
| backlinks, linked references | odnośniki |
| unlinked mentions | wzmianki bez linku |
| link | link |
| block reference, embed | odwołanie do bloku, osadzenie |
| tag, property | tag, właściwość |
| task: to do / in progress / waiting / done / cancelled | zadanie: do zrobienia / w toku / oczekujące / zrobione / anulowane |
| due / scheduled / start | termin / zaplanowane / początek |
| overdue | zaległe |
| priority highest … lowest | priorytet najwyższy, wysoki, średni, niski, najniższy |
| reminder, alarm, snooze | przypomnienie, alarm, drzemka (button „Drzemka 10 min”) |
| query | zapytanie |
| sync, sync center | synchronizacja, centrum synchronizacji |
| event log, log, detailed log | rejestr zdarzeń (not „dziennik” — that is the notes' journal), logi, szczegółowy rejestr |
| sync run, history of runs | synchronizacja (#42), historia synchronizacji |
| conflict, conflict copy, merge | konflikt, kopia konfliktu, scal |
| keep mine / the other version | zachowaj moją / druga wersja |
| app password | hasło aplikacji |
| trash, delete for good | kosz, usuń na zawsze |
| version history | historia wersji |
| side panel, sidebar | panel boczny, pasek boczny |
| quick capture | szybka notatka |
| command palette | paleta poleceń |
| graph, node | graf, węzeł |
| attachment, template | załącznik, szablon |
| system tray | zasobnik systemowy |
| offline | offline |

## German

Informal **du** (lower case), as the Polish translation's „ty”; buttons and menu items in the
infinitive („Speichern“, „Abbrechen“, „Neue Seite“); confirmation questions „Endgültig löschen?“;
German quotation marks „…“; two plural forms. Keyboard shortcuts stay as written (`Ctrl+E`). Tags and
keywords the app recognises in notes (`#flashcards`, property keys) stay as written.

| English | German |
|---|---|
| notebook | Notizbuch |
| note / page | Notiz / Seite |
| journal, daily note | Journal, Tagesnotiz |
| block, outline | Block, Gliederung |
| backlinks, unlinked mentions | Rückverweise, unverlinkte Erwähnungen |
| block reference, embed | Blockverweis, Einbettung |
| tag, property | Tag, Eigenschaft |
| task: to do / in progress / waiting / done / cancelled | Aufgabe: offen / in Arbeit / wartend / erledigt / abgebrochen |
| due / scheduled / start, overdue | fällig / geplant / Beginn, überfällig |
| reminder, alarm, snooze | Erinnerung, Alarm, Schlummern |
| recurrence, when done | Wiederholung, nach Erledigung |
| query | Abfrage |
| sync, conflict, conflict copy | Synchronisierung, Konflikt, Konfliktkopie |
| trash, delete for good, version history | Papierkorb, endgültig löschen, Versionsverlauf |
| side panel, sidebar, command palette, quick capture | Seitenbereich, Seitenleiste, Befehlspalette, Schnellnotiz |
| attachment, template, extension, theme | Anhang, Vorlage, Erweiterung, Design |
| flashcards, habits, gym | Karteikarten, Gewohnheiten, Training |
| AI chat, conversation, thread, agent | KI-Chat, Unterhaltung, Thread, KI-Agent |
| source mode, focus mode | Quelltextmodus, Fokusmodus |
| backup, app lock, recovery key | Sicherung, App-Sperre, Wiederherstellungsschlüssel |


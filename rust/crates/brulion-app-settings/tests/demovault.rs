//! Port of `tests/app/shell/tst_demovault.cpp`: sample notebook generation across Polish, English,
//! and German, JSON Canvas parsing & link resolution, natural date examples, guide note structure,
//! journals & projects, documentation references, both note modes, date-relative computation,
//! seeding without overwrite, live examples (calc, tables, inline expressions, queries,
//! recurrences, mermaid diagrams, charts), documentation notebook link integrity, changelog
//! syntax hygiene, incremental documentation updates, 0.3.0–0.3.5 legacy hash migration, and
//! journal/meeting templates.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use brulion_app_settings::{
    DOCS_RECORD_KEY, DemoFile, demo_vault_config, demo_vault_files, demo_welcome_page,
    docs_vault_files_from_dir, docs_welcome_page, sample_notebook_folder, seed_demo_vault,
    update_docs_vault_from_dir, update_docs_vault_with_pages,
};
use brulion_calc::{
    CYCLE_MARKER, ERROR_MARKER, Scope, evaluate_calc, evaluate_inline, evaluate_table,
    find_calc_blocks, find_tables, parse_table,
};
use brulion_canvas::read_canvas;
use brulion_chart::{LayoutOptions, page_sources, render as render_chart};
use brulion_dataview::expression::{Syntax, parse_expression};
use brulion_dates::{
    Now, UiLocale, parse_natural_date, parse_recurrence, ui_locale_or, weekday_of,
};
use brulion_diagram::{Kind as DiagramKind, approximate_metrics, render as render_diagram};
use brulion_index::query::{QueryOptions, parse_query};
use brulion_index::{VaultIndex, reads_text, run_query};
use brulion_markdown::{
    BlockKind, Heading, LinkKind, NoteMode, ParsedNote, Priority, TaskStatus, TemplateVars,
    VaultConfig as MdVaultConfig, apply_template, find_heading, find_math_spans,
    journal_date_from_path, mask_inline_code, parse_note, resolve_note_mode,
};
use brulion_util::paths;
use brulion_vault::config::{VAULT_CONFIG_PATH, VaultConfig};
use brulion_vault::{ChangeSource, LocalStore, StdFs, SystemClock, Vault, VaultPath};
use jiff::civil::{Date, DateTime, Time, Weekday};
use jiff::tz::TimeZone;
use regex::Regex;

const NOW: DateTime = DateTime::constant(2026, 10, 14, 10, 0, 0, 0); // a Wednesday
const LANGUAGES: [&str; 3] = ["en", "pl", "de"];

/// Exact "Spis treści.md" as 0.3.0–0.3.2 wrote it (`tests/app/shell/olddocs.h`).
const TABLE_OF_CONTENTS_030: &str = r#"---
tags: [dokumentacja]
aliases: [Dokumentacja, Pomoc]
brulion: document
---
# Dokumentacja Brulionu

Ta dokumentacja jest zwykłymi notatkami Brulionu — osobnym brulionem „Dokumentacja Brulionu”. Możesz ją czytać, klikać linki, a nawet edytować: to Twoja kopia. Przykłady w niej są żywe, więc najlepiej uczyć się, zmieniając je na próbę. Do własnych notatek wrócisz przyciskiem przełączania brulionów obok nazwy brulionu w pasku bocznym.

## Od czego zacząć
- [[Pierwsze kroki|Pierwsze kroki]] — pierwszy wpis, nowa strona, wyszukiwanie.
- [[Dokument i konspekt|Dokument i konspekt]] — dwa tryby pisania i praca na blokach.

## Pisanie i porządkowanie
- [[Linki i odnośniki zwrotne|Linki i odnośniki zwrotne]] — `[[strony]]`, odwołania do bloków, osadzenia.
- [[Tagi i właściwości|Tagi i właściwości]] — `#tagi`, nagłówek YAML, `klucz:: wartość`.
- [[Dziennik, kalendarz i szablony|Dziennik, kalendarz i szablony]] — codzienne strony i szablony.

## Planowanie
- [[Zadania|Zadania]] — terminy, priorytety, powtarzanie.
- [[Przypomnienia i alarmy|Przypomnienia i alarmy]] — powiadomienia i budziki.
- [[Zapytania|Zapytania]] — listy zadań i bloków zbierane z całego brulionu.

## Liczenie
- [[Obliczenia|Obliczenia]] — bloki `calc`, tabele z formułami, rachunki w tekście.

## Pliki i urządzenia
- [[Synchronizacja|Synchronizacja]] — Syncthing, Nextcloud, konflikty, historia wersji.
- [[Import i eksport|Import i eksport]] — przenoszenie notatek z i do innych programów.
- [[Format plików|Format plików]] — jak notatki wyglądają na dysku.

## Pod ręką
- [[Skróty klawiszowe|Skróty klawiszowe]]

> [!tip] Paleta poleceń
> Nie pamiętasz, gdzie coś jest? Naciśnij Ctrl+K i wpisz kilka liter — paleta znajdzie polecenie, widok albo ustawienie.
"#;

const FORMULAS_LINE_033: &str = "- [[Wzory matematyczne|Wzory matematyczne]] — LaTeX w tekście i blokach: ułamki, pierwiastki, macierze.\n";

fn table_of_contents_033() -> String {
    let mut text = TABLE_OF_CONTENTS_030.to_owned();
    let pos = text.find("- [[Dziennik").expect("marker exists");
    text.insert_str(pos, FORMULAS_LINE_033);
    text
}

fn guide_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/guide")
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "brulion-demovault-{label}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn file_path(&self, rel: &str) -> String {
        self.path.join(rel).to_string_lossy().replace('\\', "/")
    }

    fn path_str(&self) -> String {
        self.path.to_string_lossy().replace('\\', "/")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn open_vault(root: &str, state: &str) -> Vault {
    let fs = Arc::new(StdFs::new());
    let clock = Arc::new(SystemClock);
    let mut vault = Vault::new(root, state, fs, clock);
    vault.open().expect("open vault");
    vault
}

fn to_md_config(c: &VaultConfig) -> MdVaultConfig {
    MdVaultConfig {
        journals_folder: c.journals_folder.clone(),
        journal_file_format: c.journal_file_format.clone(),
        default_reminder_time: c.default_reminder_time,
        week_starts_on: weekday_of(i32::from(c.week_starts_on)).unwrap_or(Weekday::Monday),
        journal_mode: c.journal_mode,
        page_mode: c.page_mode,
    }
}

fn parse_default(path: &str, content: &str) -> ParsedNote {
    parse_note(path, content, &MdVaultConfig::default(), &TimeZone::UTC)
}

fn write_raw(path: &str, bytes: &[u8]) {
    let p = Path::new(path);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).expect("mkdir parent");
    }
    fs::write(p, bytes).expect("write raw");
}

fn files_by_path(now: DateTime, language: &str) -> BTreeMap<String, String> {
    demo_vault_files(now, language)
        .into_iter()
        .map(|f| (f.path, f.content))
        .collect()
}

fn is_dataview_expression(expr: &str) -> bool {
    parse_expression(expr.trim(), Syntax::Dataview).is_ok()
}

fn count_blocks(note: &ParsedNote, kind: BlockKind, lang: &str) -> usize {
    note.blocks
        .iter()
        .filter(|b| b.kind == kind && (lang.is_empty() || b.lang == lang))
        .count()
}

struct Sample {
    folder: &'static str,
    project: &'static str,
    books: &'static str,
    recipes: &'static str,
    picture: &'static str,
    meeting_template: &'static str,
    deck: &'static str,
    canvas: &'static str,
    project_tag: &'static str,
    title: &'static str,
    alias: &'static str,
    guide_tag: &'static str,
    to_read_tag: &'static str,
    block_id: &'static str,
    formula: &'static str,
    pie: &'static str,
    to_create: &'static str,
    toggle_command: &'static str,
    docs_notebook: &'static str,
    switch_button: &'static str,
    switch_place: &'static str,
    meeting_date: &'static str,
    headings: &'static [&'static str],
}

fn sample(language: &str) -> Sample {
    match language {
        "de" => Sample {
            folder: "Beispiel-Notizbuch",
            project: "Projekte/Wohnungsrenovierung.md",
            books: "Bücher 2026.md",
            recipes: "Rezepte.md",
            picture: "assets/grundriss.svg",
            meeting_template: "templates/Besprechung.md",
            deck: "Lernen/Spanisch.md",
            canvas: "Projekte/Renovierungsplan.canvas",
            project_tag: "projekt/wohnung",
            title: "Willkommen bei Brulion",
            alias: "Einführung",
            guide_tag: "einführung",
            to_read_tag: "zu lesen",
            block_id: "budget1",
            formula: "=[Preis]*[Menge]",
            pie: "Omas Apfelkuchen",
            to_create: "Geschenkideen",
            toggle_command: "Notizmodus umschalten",
            docs_notebook: "„Brulion-Dokumentation“",
            switch_button: "„Notizbuch wechseln“",
            switch_place: "der erste Buchstabe des Notizbuchnamens oben in der Symbolleiste links",
            meeting_date: "Datum: 2026-10-14 10:00",
            headings: &[
                "Dokumente und Gliederungen",
                "Outliner",
                "Links und Verweise",
                "Tags",
                "Aufgaben",
                "Erinnerungen und Alarme",
                "Lernkarten",
                "Rechnungen",
                "Tabellen mit Formeln",
                "Abfragen",
                "Einbettungen",
                "Callouts",
                "Vorlagen",
                "Kalender und Journal",
                "Synchronisierung",
                "Import und Export",
                "Dokumentation",
                "Tastenkürzel",
            ],
        },
        "pl" => Sample {
            folder: "Przykładowy brulion",
            project: "Projekty/Remont mieszkania.md",
            books: "Książki 2026.md",
            recipes: "Przepisy.md",
            picture: "assets/plan-mieszkania.svg",
            meeting_template: "templates/Spotkanie.md",
            deck: "Nauka/Hiszpański.md",
            canvas: "Projekty/Plan remontu.canvas",
            project_tag: "projekt/dom",
            title: "Witaj w Brulionie",
            alias: "Przewodnik",
            guide_tag: "przewodnik",
            to_read_tag: "do przeczytania",
            block_id: "budzet1",
            formula: "=[Cena]*[Ilość]",
            pie: "Szarlotka babci",
            to_create: "Pomysły na prezenty",
            toggle_command: "Przełącz tryb notatki",
            docs_notebook: "„Dokumentacja Brulionu”",
            switch_button: "„Przełącz notatnik”",
            switch_place: "pierwsza litera nazwy notatnika na górze paska ikon po lewej",
            meeting_date: "Data: 2026-10-14 10:00",
            headings: &[
                "Dokument i konspekt",
                "Konspekt",
                "Linki i odwołania",
                "Tagi",
                "Zadania",
                "Przypomnienia i alarmy",
                "Fiszki",
                "Obliczenia",
                "Tabele z formułami",
                "Zapytania",
                "Osadzenia",
                "Ramki (callouty)",
                "Szablony",
                "Kalendarz i dziennik",
                "Synchronizacja",
                "Import i eksport",
                "Dokumentacja",
                "Skróty klawiszowe",
            ],
        },
        _ => Sample {
            folder: "Sample notebook",
            project: "Projects/Home renovation.md",
            books: "Books 2026.md",
            recipes: "Recipes.md",
            picture: "assets/floor-plan.svg",
            meeting_template: "templates/Meeting.md",
            deck: "Learning/Spanish.md",
            canvas: "Projects/Home renovation plan.canvas",
            project_tag: "project/home",
            title: "Welcome to Brulion",
            alias: "Guide",
            guide_tag: "guide",
            to_read_tag: "to read",
            block_id: "budget1",
            formula: "=[Price]*[Qty]",
            pie: "Grandma's apple pie",
            to_create: "Gift ideas",
            toggle_command: "Toggle note mode",
            docs_notebook: "“Brulion Documentation”",
            switch_button: "“Switch notebook”",
            switch_place: "the first letter of the notebook's name at the top of the icon bar on the left",
            meeting_date: "Date: 2026-10-14 10:00",
            headings: &[
                "Documents and outlines",
                "Outliner",
                "Links and references",
                "Tags",
                "Tasks",
                "Reminders and alarms",
                "Flashcards",
                "Calculations",
                "Tables with formulas",
                "Queries",
                "Embeds",
                "Callouts",
                "Templates",
                "Calendar and journal",
                "Sync",
                "Import and export",
                "Documentation",
                "Keyboard shortcuts",
            ],
        },
    }
}

#[test]
fn files_across_languages() {
    for language in LANGUAGES {
        let names = sample(language);
        let files = files_by_path(NOW, language);
        assert_eq!(demo_welcome_page(language), format!("{}.md", names.title));
        assert_eq!(sample_notebook_folder(language), names.folder);
        assert!(files.contains_key(demo_welcome_page(language)));
        assert!(files.contains_key("journals/2026-10-14.md"));
        assert!(files.contains_key("journals/2026-10-13.md"));
        assert!(files.contains_key("journals/2026-10-07.md"));
        assert!(files.contains_key(names.project));
        assert!(files.contains_key(names.books));
        assert!(files.contains_key(names.recipes));
        assert!(files.contains_key("templates/journal.md"));
        assert!(files.contains_key(names.meeting_template));
        assert!(files.contains_key(names.picture));
        assert!(files.contains_key(names.deck));
        assert!(files[names.deck].contains("el perro::"));
        assert!(files[names.deck].contains("<!--SR:!2026-10-14,4,250-->"));
        assert_eq!(files.len(), 15);
        for (path, content) in &files {
            assert!(
                !content.contains("{today}") && !content.contains("{in2}"),
                "{language}/{path}"
            );
            assert!(content.ends_with('\n'), "{language}/{path}");
        }
    }
}

/// The German sample notebook names the flashcards as the interface does: its pages send the
/// reader to "Lernkarten" in the sidebar, so no page says "Karteikarten".
#[test]
fn german_sample_says_lernkarten() {
    let names = sample("de");
    let files = files_by_path(NOW, "de");
    for (path, content) in &files {
        assert!(!content.contains("Karteikarte"), "de/{path}");
    }
    let welcome = &files[demo_welcome_page("de")];
    assert!(welcome.contains("\n## Lernkarten\n"), "{welcome}");
    assert!(welcome.contains("Öffne **Lernkarten** in der Seitenleiste"));
    let deck = &files[names.deck];
    assert!(deck.contains("ist eine Lernkarte — öffne **Lernkarten** in der Seitenleiste"));
}

#[test]
fn sample_canvas() {
    for language in LANGUAGES {
        let names = sample(language);
        let files = files_by_path(NOW, language);
        assert!(files.contains_key(names.canvas));
        let canvas = read_canvas(&files[names.canvas]).expect("valid canvas");
        assert_eq!(canvas.nodes.len(), 7);
        assert_eq!(canvas.edges.len(), 3);

        let mut index = VaultIndex::new(MdVaultConfig::default());
        for (path, content) in &files {
            let text = if reads_text(path) || paths::is_markdown(path) {
                content.as_str()
            } else {
                ""
            };
            index.update(path, text);
        }
        let targets: Vec<String> = index
            .outgoing_links(names.canvas)
            .into_iter()
            .filter_map(|l| l.target.map(|t| t.to_string()))
            .collect();
        assert!(targets.contains(&names.project.to_owned()), "{targets:?}");
        assert!(targets.contains(&names.picture.to_owned()), "{targets:?}");

        let subpath = &canvas.nodes[2].subpath;
        let heading = format!("## {}\n", subpath.strip_prefix('#').unwrap_or(subpath));
        assert!(files[names.project].contains(&heading));
        assert!(
            index
                .links_to(names.canvas)
                .iter()
                .any(|p| &**p == demo_welcome_page(language))
        );
    }
}

#[test]
fn languages() {
    let guide = guide_root();
    assert_eq!(sample_notebook_folder("fr"), "Sample notebook");
    assert_eq!(sample_notebook_folder("de-AT"), "Beispiel-Notizbuch");
    assert_eq!(demo_welcome_page(""), "Welcome to Brulion.md");
    assert_eq!(docs_welcome_page("en"), "Contents.md");
    assert_eq!(docs_welcome_page("pl"), "Spis treści.md");
    assert_eq!(docs_welcome_page("de"), "Inhalt.md");

    let english = files_by_path(NOW, "en");
    let polish = files_by_path(NOW, "pl");
    let german = files_by_path(NOW, "de");
    assert_eq!(files_by_path(NOW, "fr"), english);
    assert_eq!(
        docs_vault_files_from_dir(&guide, "fr").len(),
        docs_vault_files_from_dir(&guide, "en").len()
    );
    assert!(!german["journals/2026-10-14.md"].contains("renovation"));
    assert!(german["journals/2026-10-14.md"].contains("Wohnungsrenovierung"));
    assert!(!english["journals/2026-10-14.md"].contains("Remont"));
    assert!(!polish["journals/2026-10-14.md"].contains("renovation"));

    let welcome = &english["Welcome to Brulion.md"];
    assert!(welcome.contains("price = 12.50") && welcome.contains("20% of 150"));
    assert!(!welcome.contains("zł"));
}

#[test]
fn date_examples() {
    let cases = [
        ("en", "tomorrow at 9", "2026-10-15 09:00"),
        ("en", "friday at 6pm", "2026-10-16 18:00"),
        ("en", "in 2 hours", "2026-10-14 12:00"),
        ("pl", "jutro o 9", "2026-10-15 09:00"),
        ("pl", "w piątek 18:00", "2026-10-16 18:00"),
        ("pl", "za 2 godziny", "2026-10-14 12:00"),
        ("de", "morgen um 9", "2026-10-15 09:00"),
        ("de", "Freitag um 18 Uhr", "2026-10-16 18:00"),
        ("de", "in 2 Stunden", "2026-10-14 12:00"),
    ];
    let now = Now::floating(NOW);
    for (language, phrase, expected) in cases {
        let welcome = &files_by_path(NOW, language)[demo_welcome_page(language)];
        assert!(welcome.contains(phrase), "{language}: {phrase}");
        let locale = ui_locale_or(language);
        let parsed = parse_natural_date(phrase, &now, Weekday::Monday, locale)
            .unwrap_or_else(|| panic!("failed to parse {phrase}"));
        assert_eq!(parsed.spec.to_string(), expected);
        assert_eq!(parsed.start, 0);
        assert_eq!(parsed.length, phrase.len());
    }
}

#[test]
fn guide_page() {
    for language in LANGUAGES {
        let names = sample(language);
        let files = files_by_path(NOW, language);
        let welcome = demo_welcome_page(language);
        let note = parse_default(welcome, &files[welcome]);
        assert_eq!(note.title, names.title);
        assert!(note.aliases.contains(&names.alias.to_owned()));
        assert!(note.tags.contains(&names.guide_tag.to_owned()));
        assert!(note.tags.contains(&names.project_tag.to_owned()));
        assert!(note.tags.contains(&names.to_read_tag.to_owned()));

        let mut statuses = Vec::new();
        let (mut due, mut scheduled, mut recurring, mut priority) = (false, false, false, false);
        for t in &note.tasks {
            statuses.push(t.status);
            due |= t.due.is_some();
            scheduled |= t.scheduled.is_some();
            recurring |= !t.recurrence.is_empty();
            priority |= t.priority != Priority::None;
        }
        assert!(note.tasks.len() >= 7);
        assert!(
            statuses.contains(&TaskStatus::Todo)
                && statuses.contains(&TaskStatus::Doing)
                && statuses.contains(&TaskStatus::Done)
        );
        assert!(due && scheduled && recurring && priority);

        assert!(note.reminders.len() >= 4);
        let mut alarm = false;
        for r in &note.reminders {
            alarm |= r.alarm;
            let time = r.at.time.expect("reminder has time");
            let dt = DateTime::from_parts(r.at.date, time);
            assert!(dt > NOW);
        }
        assert!(alarm);

        let kinds: Vec<LinkKind> = note.links.iter().map(|l| l.kind).collect();
        assert!(kinds.contains(&LinkKind::Wiki));
        assert!(kinds.contains(&LinkKind::Embed));
        assert!(kinds.contains(&LinkKind::BlockRef));
        assert!(kinds.contains(&LinkKind::BlockEmbed));

        assert_eq!(count_blocks(&note, BlockKind::Code, "calc"), 2);
        assert_eq!(count_blocks(&note, BlockKind::Code, "query"), 1);
        assert!(count_blocks(&note, BlockKind::Table, "") >= 2);
        assert!(count_blocks(&note, BlockKind::Callout, "") >= 3);
        assert!(files[welcome].contains("=sum(above)"));

        let headings: Vec<&str> = note
            .headings
            .iter()
            .filter(|h| h.level == 2)
            .map(|h| h.text.as_str())
            .collect();
        assert_eq!(headings, names.headings);
    }
}

#[test]
fn journals_and_projects() {
    for language in LANGUAGES {
        let names = sample(language);
        let files = files_by_path(NOW, language);
        let today = parse_default("journals/2026-10-14.md", &files["journals/2026-10-14.md"]);
        assert_eq!(today.journal_date, Some(Date::constant(2026, 10, 14)));
        assert!(!today.links.is_empty());
        let week_ago = parse_default("journals/2026-10-07.md", &files["journals/2026-10-07.md"]);
        assert_eq!(week_ago.journal_date, Some(Date::constant(2026, 10, 7)));

        let remont = parse_default(names.project, &files[names.project]);
        assert!(remont.block_ids.contains_key(names.block_id));
        assert!(remont.tags.contains(&names.project_tag.to_owned()));
        assert_eq!(count_blocks(&remont, BlockKind::Table, ""), 1);
        assert_eq!(count_blocks(&remont, BlockKind::Code, "calc"), 1);
        assert_eq!(count_blocks(&remont, BlockKind::Code, "query"), 1);
        let mut monthly = false;
        for t in &remont.tasks {
            if t.recurrence == "every month on the 10th" {
                monthly = true;
                assert_eq!(t.due.unwrap().date, Date::constant(2026, 11, 10));
            }
        }
        assert!(monthly);
        assert!(files[names.project].contains(names.formula));

        let books = parse_default(names.books, &files[names.books]);
        assert!(files[names.books].contains("=avg(above)"));
        assert_eq!(books.tasks.len(), 3);

        let recipes = parse_default(names.recipes, &files[names.recipes]);
        assert_eq!(recipes.reminders.len(), 1);
        assert_eq!(recipes.reminders[0].at.date, Date::constant(2026, 10, 17));
        assert!(recipes.headings.iter().any(|h| h.text == names.pie));
    }
}

#[test]
fn welcome_page_finds_the_documentation() {
    for language in LANGUAGES {
        let names = sample(language);
        let welcome = demo_welcome_page(language);
        let text = &files_by_path(NOW, language)[welcome];
        assert!(text.contains(names.docs_notebook));
        assert!(text.contains(names.switch_button) && text.contains("Ctrl+Shift+B"));
        assert!(text.contains(names.switch_place));
        assert!(!text.contains("{docs}"));
        let note = parse_default(welcome, text);
        for l in &note.links {
            assert!(!l.target.contains("/docs/guide"), "{}", l.target);
        }
    }
}

#[test]
fn shows_both_note_modes() {
    for language in LANGUAGES {
        let names = sample(language);
        let welcome = demo_welcome_page(language);
        let files = files_by_path(NOW, language);
        let swapped = MdVaultConfig {
            page_mode: NoteMode::Outline,
            journal_mode: NoteMode::Document,
            ..MdVaultConfig::default()
        };
        for config in [MdVaultConfig::default(), swapped] {
            let mode = |path: &str| {
                let is_j = journal_date_from_path(path, &config).is_some();
                resolve_note_mode(&files[path], is_j, &config)
            };
            assert_eq!(mode(welcome).mode, NoteMode::Document);
            assert!(mode(welcome).is_explicit());
            assert_eq!(mode(names.project).mode, NoteMode::Outline);
            assert!(mode(names.project).is_explicit());
        }
        assert_eq!(
            resolve_note_mode(
                &files["journals/2026-10-14.md"],
                true,
                &MdVaultConfig::default()
            )
            .mode,
            NoteMode::Outline
        );
        let guide = &files[welcome];
        assert!(guide.contains("brulion: document") && guide.contains("`brulion: outline`"));
        assert!(guide.contains(names.toggle_command));
    }
}

#[test]
fn new_pages_follow_the_journal() {
    for language in LANGUAGES {
        let config = demo_vault_config();
        assert_eq!(config.journal_mode, NoteMode::Outline);
        assert_eq!(config.page_mode, NoteMode::Outline);
        let md_config = to_md_config(&config);
        let md_before = MdVaultConfig::default();
        let files = files_by_path(NOW, language);
        let tpl_prefix = format!("{}/", config.templates_folder);
        for (path, content) in &files {
            if !path.ends_with(".md") || path.starts_with(&tpl_prefix) {
                continue;
            }
            let is_j = journal_date_from_path(path, &md_config).is_some();
            assert_eq!(
                resolve_note_mode(content, is_j, &md_config).mode,
                resolve_note_mode(content, is_j, &md_before).mode,
                "{language}/{path}"
            );
        }

        let dir = TempDir::new(language);
        let mut vault = open_vault(&dir.path_str(), "");
        assert!(seed_demo_vault(&mut vault, NOW, language) > 0);
        assert!(vault.exists(VAULT_CONFIG_PATH));
        assert_eq!(vault.config().page_mode, NoteMode::Outline);
        let mut mine = vault.config().clone();
        mine.page_mode = NoteMode::Document;
        assert!(vault.save_config(&mine));
        assert!(vault.remove(demo_welcome_page(language), ChangeSource::User));
        assert_eq!(seed_demo_vault(&mut vault, NOW, language), 1);
        assert_eq!(vault.config().page_mode, NoteMode::Document);
    }
}

#[test]
fn dates_follow_now() {
    for language in LANGUAGES {
        let names = sample(language);
        let saturday =
            DateTime::from_parts(Date::constant(2027, 2, 13), Time::constant(8, 0, 0, 0));
        let files = files_by_path(saturday, language);
        assert!(files.contains_key("journals/2027-02-13.md"));
        assert!(files.contains_key("journals/2027-02-06.md"));
        assert!(files[names.recipes].contains("⏰ 2027-02-20 10:00"));
        assert!(files[names.project].contains("📅 2027-03-10"));

        let early = files_by_path(
            DateTime::from_parts(Date::constant(2026, 12, 3), Time::constant(8, 0, 0, 0)),
            language,
        );
        assert!(early[names.project].contains("📅 2026-12-10"));
        assert!(early[demo_welcome_page(language)].contains("⏰! 2026-12-07 05:45"));
    }
}

#[test]
fn seed_and_resolve() {
    for language in LANGUAGES {
        let names = sample(language);
        let dir = TempDir::new(&format!("seed-{language}"));
        let mut vault = open_vault(&dir.file_path(names.folder), "");
        let written = seed_demo_vault(&mut vault, NOW, language);
        assert_eq!(written, demo_vault_files(NOW, language).len() as i32);
        assert_eq!(seed_demo_vault(&mut vault, NOW, language), 0);

        // Changed files are kept.
        assert!(vault.write_text(names.recipes, "- moje\n", ChangeSource::User));
        assert_eq!(seed_demo_vault(&mut vault, NOW, language), 0);
        assert_eq!(vault.read_text(names.recipes).as_deref(), Some("- moje\n"));
        assert!(vault.remove(names.recipes, ChangeSource::User));

        let mut index = VaultIndex::new(to_md_config(vault.config()));
        for f in vault.files() {
            let text = if paths::is_markdown(f.path.as_str()) {
                vault.read_text(f.path.as_str()).unwrap_or_default()
            } else {
                String::new()
            };
            index.update(f.path.as_str(), &text);
        }
        let orig_recipes = &files_by_path(NOW, language)[names.recipes];
        assert!(vault.write_text(names.recipes, orig_recipes, ChangeSource::User));
        index.update(names.recipes, orig_recipes);

        let missing: Vec<String> = index
            .missing_pages()
            .iter()
            .map(|m| m.name.clone())
            .collect();
        assert_eq!(missing, vec![names.to_create.to_owned()]);
        assert!(index.block_by_id(names.block_id).is_some());
        let picture = names.picture.split('/').nth(1).unwrap();
        assert_eq!(
            index.resolve_link(picture, "").map(|p| p.to_string()),
            Some(names.picture.to_owned())
        );
        assert_eq!(index.journals().len(), 5);
        assert!(index.backlinks(names.project).len() >= 3);

        let mut heading_links = 0;
        for f in vault.markdown_files() {
            let note = index.note(f.path.as_str()).unwrap();
            for link in &note.links {
                if (link.kind != LinkKind::Wiki && link.kind != LinkKind::Embed)
                    || link.heading.is_empty()
                {
                    continue;
                }
                let resolved = index
                    .resolve_link(&link.target, f.path.as_str())
                    .map(|p| p.to_string())
                    .unwrap_or_default();
                let target = index
                    .note(&resolved)
                    .unwrap_or_else(|| panic!("{}: {}", f.path, link.target));
                assert!(
                    find_heading(&target.headings, &link.heading).is_some(),
                    "{}: {}#{}",
                    f.path,
                    link.target,
                    link.heading
                );
                heading_links += 1;
            }
        }
        assert!(heading_links >= 3);
    }
}

#[test]
fn every_example_works() {
    let inline_calc = Regex::new(r"`=([^`]+)`").unwrap();
    let query_block = Regex::new(r"(?s)```query\n(.*?)```").unwrap();

    for language in LANGUAGES {
        let files = files_by_path(NOW, language);
        let (mut calc_lines, mut formulas, mut queries, mut rules) = (0, 0, 0, 0);
        let dir = TempDir::new(&format!("examples-{language}"));
        let mut vault = open_vault(&dir.file_path(sample(language).folder), "");
        assert!(seed_demo_vault(&mut vault, NOW, language) > 0);
        let mut index = VaultIndex::new(to_md_config(vault.config()));
        for f in vault.files() {
            let text = if paths::is_markdown(f.path.as_str()) {
                vault.read_text(f.path.as_str()).unwrap_or_default()
            } else {
                String::new()
            };
            index.update(f.path.as_str(), &text);
        }

        for (path, content) in &files {
            if !paths::is_markdown(path) || path.starts_with("templates/") {
                continue;
            }
            for block in find_calc_blocks(content) {
                let mut scope = Scope::default();
                for r in evaluate_calc(&block.source, &mut scope, UiLocale::Polish) {
                    if r.input.trim().is_empty() {
                        continue;
                    }
                    assert!(!r.has_error(), "{path}: {} -> {}", r.input, r.error);
                    assert!(r.has_value(), "{path}: {}", r.input);
                    calc_lines += 1;
                }
            }
            for span in find_tables(content) {
                let model = parse_table(&content[span.from..span.to]).expect("parse table");
                let eval = evaluate_table(&model, UiLocale::Polish, &Scope::default());
                for (row_idx, row) in eval.values.iter().enumerate() {
                    for (col_idx, cell) in row.iter().enumerate() {
                        let Some(v) = cell else { continue };
                        assert!(
                            v != ERROR_MARKER && v != CYCLE_MARKER && !v.is_empty(),
                            "{path}: {} -> {v}",
                            model.rows[row_idx][col_idx]
                        );
                        formulas += 1;
                    }
                }
            }
            for cap in inline_calc.captures_iter(content) {
                let expr = &cap[1];
                let r = evaluate_inline(expr, &Scope::default(), UiLocale::Polish);
                assert!(
                    (r.has_value() && !r.has_error()) || is_dataview_expression(expr),
                    "{}: {}",
                    &cap[0],
                    r.error
                );
            }
            for cap in query_block.captures_iter(content) {
                let q = parse_query(&cap[1]).unwrap_or_else(|e| panic!("{}: {e:?}", &cap[1]));
                let options = QueryOptions {
                    current_path: VaultPath::from(path.as_str()),
                    ..QueryOptions::default()
                };
                let res = run_query(&q, &index, NOW.date(), Weekday::Monday, &options);
                assert!(res.total > 0, "{path}: {}", &cap[1]);
                queries += 1;
            }
            let note = parse_default(path, content);
            for t in &note.tasks {
                if t.recurrence.is_empty() {
                    continue;
                }
                assert!(
                    parse_recurrence(&t.recurrence).is_some(),
                    "{}",
                    t.recurrence
                );
                rules += 1;
            }
        }
        assert!(calc_lines >= 20);
        assert!(formulas >= 10);
        assert_eq!(queries, 3);
        assert!(rules >= 2);
    }
}

#[test]
fn documentation_notebook() {
    let guide = guide_root();
    let inline_calc = Regex::new(r"`=([^`]+)`").unwrap();
    let mermaid_block = Regex::new(r"(?s)```mermaid\n(.*?)```").unwrap();
    let chart_block = Regex::new(r"(?s)```chart\n(.*?)```").unwrap();
    let query_block = Regex::new(r"(?s)```query\n(.*?)```").unwrap();

    let cases = [
        ("en", "Brulion Documentation", "Note to create"),
        ("pl", "Dokumentacja Brulionu", "Notatka do utworzenia"),
        ("de", "Brulion-Dokumentation", "Noch zu erstellende Notiz"),
    ];

    for (language, folder, to_create) in cases {
        let sample_keys = files_by_path(NOW, language)
            .keys()
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!sample_keys.contains("Dokumentacja"));
        assert!(!sample_keys.contains("Documentation"));

        let dir = TempDir::new(&format!("docs-{language}"));
        let mut vault = open_vault(&dir.file_path(folder), "");
        let docs = docs_vault_files_from_dir(&guide, language);
        assert!(docs.len() >= 14);
        let first = update_docs_vault_from_dir(&mut vault, &guide, language);
        assert!(first.ok);
        assert_eq!(first.added, docs.len() as i32);
        let second = update_docs_vault_from_dir(&mut vault, &guide, language);
        assert!(second.ok);
        assert_eq!(
            second.added + second.updated + second.removed + second.kept,
            0
        );
        assert!(vault.exists(docs_welcome_page(language)));

        let doc_paths: Vec<&str> = docs.iter().map(|f| f.path.as_str()).collect();
        for other in LANGUAGES {
            if other == language {
                continue;
            }
            for f in docs_vault_files_from_dir(&guide, other) {
                assert!(
                    doc_paths.contains(&f.path.as_str()) || !vault.exists(&f.path),
                    "{}",
                    f.path
                );
            }
        }

        let mut index = VaultIndex::new(to_md_config(vault.config()));
        for f in vault.files() {
            let text = if paths::is_markdown(f.path.as_str()) {
                vault.read_text(f.path.as_str()).unwrap_or_default()
            } else {
                String::new()
            };
            index.update(f.path.as_str(), &text);
        }
        let missing: Vec<String> = index
            .missing_pages()
            .iter()
            .map(|m| m.name.clone())
            .collect();
        assert_eq!(
            missing,
            vec![to_create.to_owned()],
            "{language}: {missing:?}"
        );

        let mut heading_links = 0;
        for f in &docs {
            for link in &parse_default(&f.path, &f.content).links {
                if link.kind != LinkKind::Wiki && link.kind != LinkKind::Embed {
                    continue;
                }
                if link.heading.is_empty() && link.block_id.is_empty() {
                    continue;
                }
                let target_path = if link.target.is_empty() {
                    f.path.clone()
                } else {
                    index
                        .resolve_link(&link.target, &f.path)
                        .map(|p| p.to_string())
                        .unwrap_or_default()
                };
                let target = index
                    .note(&target_path)
                    .unwrap_or_else(|| panic!("{}: {}", f.path, link.target));
                if !link.block_id.is_empty() {
                    assert!(
                        target.block_ids.contains_key(&link.block_id),
                        "{}: ^{}",
                        f.path,
                        link.block_id
                    );
                    continue;
                }
                let headings: Vec<Heading> = target
                    .blocks
                    .iter()
                    .filter(|b| b.kind == BlockKind::Heading)
                    .map(|b| Heading {
                        level: b.heading_level,
                        text: b.raw.as_str().lines().next().unwrap_or("").to_owned(),
                        line: b.line,
                    })
                    .collect();
                assert!(
                    find_heading(&headings, &link.heading).is_some(),
                    "{}: {}#{}",
                    f.path,
                    link.target,
                    link.heading
                );
                heading_links += 1;
            }
        }
        assert!(heading_links >= 3);

        let (mut queries, mut diagrams, mut charts) = (0, 0, 0);
        for f in &docs {
            let content = &f.content;
            for block in find_calc_blocks(content) {
                let mut scope = Scope::default();
                for r in evaluate_calc(&block.source, &mut scope, UiLocale::Polish) {
                    if !r.input.trim().is_empty() {
                        assert!(r.has_value() && !r.has_error(), "{}: {}", f.path, r.input);
                    }
                }
            }
            for span in find_tables(content) {
                let model = parse_table(&content[span.from..span.to]).expect("parse table");
                let eval = evaluate_table(&model, UiLocale::Polish, &Scope::default());
                for row in &eval.values {
                    for v in row.iter().flatten() {
                        assert!(
                            v != ERROR_MARKER && v != CYCLE_MARKER && !v.is_empty(),
                            "{}",
                            f.path
                        );
                    }
                }
            }
            for cap in inline_calc.captures_iter(content) {
                let r = evaluate_inline(&cap[1], &Scope::default(), UiLocale::Polish);
                assert!(
                    (r.has_value() && !r.has_error()) || is_dataview_expression(&cap[1]),
                    "{}: {}",
                    f.path,
                    &cap[0]
                );
            }
            for cap in mermaid_block.captures_iter(content) {
                let r = render_diagram(&cap[1], &approximate_metrics(14.0));
                assert!(
                    r.ok() || r.kind == DiagramKind::Unsupported,
                    "{}: {}",
                    f.path,
                    cap[1].lines().next().unwrap_or("")
                );
                diagrams += 1;
            }
            for cap in chart_block.captures_iter(content) {
                let start = cap.get(0).unwrap().start();
                let line = content[..start].bytes().filter(|&b| b == b'\n').count();
                let sources = page_sources(content, line, UiLocale::Polish);
                let r = render_chart(&cap[1], &sources, &LayoutOptions::default());
                assert!(r.ok(), "{}: {:?}", f.path, r.error);
                charts += 1;
            }
            for cap in query_block.captures_iter(content) {
                let q = parse_query(&cap[1]).unwrap_or_else(|e| panic!("{}: {e:?}", f.path));
                let options = QueryOptions {
                    current_path: VaultPath::from(f.path.as_str()),
                    ..QueryOptions::default()
                };
                let res = run_query(&q, &index, NOW.date(), Weekday::Monday, &options);
                assert!(res.total > 0, "{}: {}", f.path, &cap[1]);
                queries += 1;
            }
        }
        assert!(queries >= 1);
        assert!(diagrams >= 5);
        assert!(charts >= 2);
    }
}

#[test]
fn list_of_changes_has_no_live_syntax() {
    let guide = guide_root();
    let split_list = Regex::new(r"(?m)^- [^\n]*\n\n- [^\n]*").unwrap();
    let cases = [
        ("en", "Changelog.md", "documentation"),
        ("pl", "Lista zmian.md", "dokumentacja"),
        ("de", "Änderungsprotokoll.md", "dokumentation"),
    ];
    for (language, page, tag) in cases {
        let content = docs_vault_files_from_dir(&guide, language)
            .into_iter()
            .find(|f| f.path == page)
            .map(|f| f.content)
            .unwrap_or_default();
        assert!(!content.is_empty(), "{language}/{page}");
        assert!(
            !split_list.is_match(&content),
            "split list in {language}/{page}"
        );
        let note = parse_default(page, &content);
        assert!(note.tasks.is_empty());
        assert!(note.reminders.is_empty());
        assert_eq!(note.tags, vec![tag.to_owned()]);
        assert!(note.block_ids.is_empty());
        for b in &note.blocks {
            if b.kind == BlockKind::Frontmatter {
                continue;
            }
            assert!(b.properties.is_empty(), "{}", b.raw);
            let masked = mask_inline_code(b.raw.as_str());
            assert!(find_math_spans(&masked).is_empty(), "{}", b.raw);
        }
    }
}

#[test]
fn documentation_updates() {
    let dir = TempDir::new("doc-updates");
    let root = dir.file_path("Dokumentacja Brulionu");
    let state = dir.file_path("stan");
    let v1 = vec![
        DemoFile {
            path: "Spis treści.md".to_owned(),
            content: "# Spis treści\n- [[Zadania]]\n".to_owned(),
        },
        DemoFile {
            path: "Zadania.md".to_owned(),
            content: "- [ ] zadanie\n".to_owned(),
        },
        DemoFile {
            path: "Obliczenia.md".to_owned(),
            content: "```calc\n2 + 2\n```\n".to_owned(),
        },
        DemoFile {
            path: "Stara strona.md".to_owned(),
            content: "stara\n".to_owned(),
        },
        DemoFile {
            path: "Żółw.md".to_owned(),
            content: "żółw\n".to_owned(),
        },
    ];
    let v2 = vec![
        DemoFile {
            path: "Spis treści.md".to_owned(),
            content: "# Spis treści\n- [[Zadania]]\n- [[Wzory]]\n".to_owned(),
        },
        DemoFile {
            path: "Zadania.md".to_owned(),
            content: "- [ ] zadanie ⏫\n".to_owned(),
        },
        DemoFile {
            path: "Obliczenia.md".to_owned(),
            content: "```calc\n2 + 3\n```\n".to_owned(),
        },
        DemoFile {
            path: "Wzory.md".to_owned(),
            content: "$x^2$\n".to_owned(),
        },
    ];

    {
        let mut vault = open_vault(&root, &state);
        assert_eq!(update_docs_vault_with_pages(&mut vault, &v1).added, 5);
        let store_path = vault.store_ref().file_path().to_owned();
        let reloaded = LocalStore::new(Arc::new(StdFs::new()), &store_path);
        assert!(reloaded.contains(DOCS_RECORD_KEY));
        assert!(vault.write_text("Zadania.md", "- [ ] moje zadanie\n", ChangeSource::User));
        assert!(vault.write_text("Żółw.md", "mój żółw\n", ChangeSource::User));
        assert!(vault.remove_permanently("Obliczenia.md", ChangeSource::User));
    }
    {
        let mut vault = open_vault(&root, &state);
        let update = update_docs_vault_with_pages(&mut vault, &v2);
        assert!(update.ok);
        assert_eq!(update.updated, 1);
        assert_eq!(update.added, 1);
        assert_eq!(update.removed, 1);
        assert_eq!(update.kept, 1);
        assert_eq!(
            vault.read_text("Spis treści.md").as_deref(),
            Some(v2[0].content.as_str())
        );
        assert_eq!(
            vault.read_text("Zadania.md").as_deref(),
            Some("- [ ] moje zadanie\n")
        );
        assert!(!vault.exists("Obliczenia.md"));
        assert_eq!(
            vault.read_text("Wzory.md").as_deref(),
            Some(v2[3].content.as_str())
        );
        assert!(!vault.exists("Stara strona.md"));
        assert_eq!(vault.trash().len(), 1);
        assert_eq!(vault.read_text("Żółw.md").as_deref(), Some("mój żółw\n"));
        assert!(
            !vault
                .history()
                .expect("history")
                .list("Spis treści.md")
                .is_empty()
        );
    }
    {
        let mut vault = open_vault(&root, &state);
        assert!(vault.remove_permanently("Wzory.md", ChangeSource::User));
        let again = update_docs_vault_with_pages(&mut vault, &v2);
        assert_eq!(again.added + again.updated + again.removed, 0);
        assert!(!vault.exists("Wzory.md"));
        assert!(vault.exists("Żółw.md"));
    }
    {
        let mut vault = open_vault(&root, &state);
        for f in vault.markdown_files() {
            assert!(vault.remove_permanently(f.path.as_str(), ChangeSource::User));
        }
        assert_eq!(
            update_docs_vault_with_pages(&mut vault, &v2).added,
            v2.len() as i32
        );
    }
}

#[test]
fn documentation_from_older_versions() {
    let guide = guide_root();
    let cases = [
        (TABLE_OF_CONTENTS_030.to_owned(), true),
        (table_of_contents_033(), false),
    ];
    for (idx, (toc, formulas_added)) in cases.into_iter().enumerate() {
        let dir = TempDir::new(&format!("legacy-{idx}"));
        let mut vault = open_vault(
            &dir.file_path("Dokumentacja Brulionu"),
            &dir.file_path("stan"),
        );
        let docs = docs_vault_files_from_dir(&guide, "pl");
        for f in &docs {
            if f.path == "Wzory matematyczne.md" || f.path == "Obliczenia.md" {
                continue;
            }
            let content = if f.path == "Spis treści.md" {
                toc.as_str()
            } else if f.path == "Zadania.md" {
                "- [ ] moje notatki o zadaniach\n"
            } else {
                f.content.as_str()
            };
            write_raw(&vault.absolute_path(&f.path), content.as_bytes());
        }
        vault.open().expect("rescan");

        let update = update_docs_vault_from_dir(&mut vault, &guide, "pl");
        assert!(update.ok);
        let current_toc = docs
            .iter()
            .find(|f| f.path == "Spis treści.md")
            .unwrap()
            .content
            .as_str();
        assert_eq!(
            vault.read_text("Spis treści.md").as_deref(),
            Some(current_toc)
        );
        assert_eq!(vault.exists("Wzory matematyczne.md"), formulas_added);
        assert!(!vault.exists("Obliczenia.md"));
        assert_eq!(
            vault.read_text("Zadania.md").as_deref(),
            Some("- [ ] moje notatki o zadaniach\n")
        );
        assert_eq!(update.updated, i32::from(toc != current_toc));
        assert_eq!(update.added, i32::from(formulas_added));
        assert_eq!(update.kept, 1);
    }
}

#[test]
fn english_documentation_ignores_old_polish_pages() {
    let guide = guide_root();
    let dir = TempDir::new("en-ignores-pl");
    let mut vault = open_vault(
        &dir.file_path("Brulion Documentation"),
        &dir.file_path("state"),
    );
    write_raw(
        &vault.absolute_path("Spis treści.md"),
        TABLE_OF_CONTENTS_030.as_bytes(),
    );
    vault.open().expect("rescan");

    let update = update_docs_vault_from_dir(&mut vault, &guide, "en");
    assert!(update.ok);
    assert_eq!(update.removed, 0);
    assert_eq!(update.updated, 0);
    assert_eq!(
        vault.read_text("Spis treści.md").as_deref(),
        Some(TABLE_OF_CONTENTS_030)
    );
    assert_eq!(
        update.added,
        docs_vault_files_from_dir(&guide, "en").len() as i32
    );

    let mut polish = open_vault(
        &dir.file_path("Dokumentacja Brulionu"),
        &dir.file_path("stan"),
    );
    assert_eq!(
        update_docs_vault_from_dir(&mut polish, &guide, "pl").added,
        docs_vault_files_from_dir(&guide, "pl").len() as i32
    );
    assert_eq!(
        update_docs_vault_from_dir(&mut polish, &guide, "pl").added,
        0
    );
    assert!(polish.exists("Spis treści.md"));
}

#[test]
fn journal_template() {
    for language in LANGUAGES {
        let names = sample(language);
        let files = files_by_path(NOW, language);
        let vars = TemplateVars {
            now: NOW,
            title: "2026-10-15",
            locale: ui_locale_or(language),
            end: None,
            variable: None,
        };
        let text = apply_template(&files["templates/journal.md"], &vars).text;
        let note = parse_default("journals/2026-10-15.md", &text);
        assert_eq!(note.headings.len(), 2);
        assert_eq!(note.tasks.len(), 1);
        let meeting = apply_template(&files[names.meeting_template], &vars).text;
        assert!(meeting.contains(&format!("# 2026-10-15\n{}", names.meeting_date)));
    }
}

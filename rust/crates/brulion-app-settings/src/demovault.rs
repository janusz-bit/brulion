//! Sample notebook ("Brulion Demo") and documentation notebook ("Brulion Documentation") seeding
//! and non-destructive updates (`src/app/shell/demovault.{h,cpp}`).
//!
//! Preserves all Polish, English, and German sample notebook content and 0.3.0–0.3.5 legacy
//! documentation hashes byte-for-byte.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;

use brulion_dates::{
    QtLocale, UiLocale, add_days, add_months, day_of_week, iso_date, ui_language, ui_locale_or,
};
use brulion_markdown::journal_path_for_date;
use brulion_qtjson::{Object, Value};
use brulion_text::content_hash;
use brulion_vault::config::{VAULT_CONFIG_PATH, VaultConfig};
use brulion_vault::{ChangeSource, Vault};
use jiff::civil::{Date, DateTime};

use crate::demovault_content::{de, en, pl};

/// One file in a sample or documentation notebook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DemoFile {
    /// Vault-relative path using forward slashes.
    pub path: String,
    /// Full UTF-8 content.
    pub content: String,
}

/// Outcome of [`update_docs_vault`] / [`update_docs_vault_with_pages`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocsUpdate {
    /// Pages written for the first time.
    pub added: i32,
    /// Unmodified pages updated to the new version.
    pub updated: i32,
    /// Unmodified pages dropped because they are no longer part of the documentation.
    pub removed: i32,
    /// Pages left alone because the user edited them.
    pub kept: i32,
    /// `false` if any file write or removal failed.
    pub ok: bool,
}

impl Default for DocsUpdate {
    fn default() -> Self {
        Self {
            added: 0,
            updated: 0,
            removed: 0,
            kept: 0,
            ok: true,
        }
    }
}

/// `LocalStore` key recording hashes of documentation pages written by Brulion.
pub const DOCS_RECORD_KEY: &str = "docs/written";

/// Localized default folder name for the sample notebook.
pub fn sample_notebook_folder(language: &str) -> &'static str {
    match ui_locale_or(language) {
        UiLocale::Polish => "Przykładowy brulion",
        UiLocale::German => "Beispiel-Notizbuch",
        UiLocale::English => "Sample notebook",
    }
}

/// Localized welcome page filename for the sample notebook.
pub fn demo_welcome_page(language: &str) -> &'static str {
    match ui_locale_or(language) {
        UiLocale::Polish => "Witaj w Brulionie.md",
        UiLocale::German => "Willkommen bei Brulion.md",
        UiLocale::English => "Welcome to Brulion.md",
    }
}

/// Localized contents/welcome page filename for the documentation notebook.
pub fn docs_welcome_page(language: &str) -> &'static str {
    match ui_locale_or(language) {
        UiLocale::Polish => "Spis treści.md",
        UiLocale::German => "Inhalt.md",
        UiLocale::English => "Contents.md",
    }
}

struct SampleTexts {
    welcome: &'static str,
    docs_notebook: &'static str,
    today: &'static str,
    yesterday: &'static str,
    week_ago: &'static str,
    project_path: &'static str,
    project: &'static str,
    books_path: &'static str,
    books: &'static str,
    recipes_path: &'static str,
    recipes: &'static str,
    journal_template: &'static str,
    meeting_template_path: &'static str,
    meeting_template: &'static str,
    picture_path: &'static str,
    picture: &'static str,
    deck_path: &'static str,
    deck: &'static str,
    canvas_path: &'static str,
    canvas: &'static str,
    three_days_ago: &'static str,
    two_weeks_ago: &'static str,
    gym_plan_path: &'static str,
    gym_plan: &'static str,
}

fn sample_texts(language: &str) -> SampleTexts {
    match ui_locale_or(language) {
        UiLocale::Polish => SampleTexts {
            welcome: pl::WELCOME,
            docs_notebook: pl::DOCS_NOTEBOOK,
            today: pl::TODAY,
            yesterday: pl::YESTERDAY,
            week_ago: pl::WEEK_AGO,
            project_path: "Projekty/Remont mieszkania.md",
            project: pl::REMONT,
            books_path: "Książki 2026.md",
            books: pl::BOOKS,
            recipes_path: "Przepisy.md",
            recipes: pl::RECIPES,
            journal_template: pl::JOURNAL_TEMPLATE,
            meeting_template_path: "templates/Spotkanie.md",
            meeting_template: pl::MEETING_TEMPLATE,
            picture_path: "assets/plan-mieszkania.svg",
            picture: pl::PLAN_SVG,
            deck_path: "Nauka/Hiszpański.md",
            deck: pl::DECK,
            canvas_path: "Projekty/Plan remontu.canvas",
            canvas: pl::CANVAS,
            three_days_ago: pl::THREE_DAYS_AGO,
            two_weeks_ago: pl::TWO_WEEKS_AGO,
            gym_plan_path: "Plan treningowy A.md",
            gym_plan: pl::GYM_PLAN,
        },
        UiLocale::German => SampleTexts {
            welcome: de::WELCOME,
            docs_notebook: de::DOCS_NOTEBOOK,
            today: de::TODAY,
            yesterday: de::YESTERDAY,
            week_ago: de::WEEK_AGO,
            project_path: "Projekte/Wohnungsrenovierung.md",
            project: de::RENOVATION,
            books_path: "Bücher 2026.md",
            books: de::BOOKS,
            recipes_path: "Rezepte.md",
            recipes: de::RECIPES,
            journal_template: de::JOURNAL_TEMPLATE,
            meeting_template_path: "templates/Besprechung.md",
            meeting_template: de::MEETING_TEMPLATE,
            picture_path: "assets/grundriss.svg",
            picture: de::PLAN_SVG,
            deck_path: "Lernen/Spanisch.md",
            deck: de::DECK,
            canvas_path: "Projekte/Renovierungsplan.canvas",
            canvas: de::CANVAS,
            three_days_ago: de::THREE_DAYS_AGO,
            two_weeks_ago: de::TWO_WEEKS_AGO,
            gym_plan_path: "Trainingsplan A.md",
            gym_plan: de::GYM_PLAN,
        },
        UiLocale::English => SampleTexts {
            welcome: en::WELCOME,
            docs_notebook: en::DOCS_NOTEBOOK,
            today: en::TODAY,
            yesterday: en::YESTERDAY,
            week_ago: en::WEEK_AGO,
            project_path: "Projects/Home renovation.md",
            project: en::RENOVATION,
            books_path: "Books 2026.md",
            books: en::BOOKS,
            recipes_path: "Recipes.md",
            recipes: en::RECIPES,
            journal_template: en::JOURNAL_TEMPLATE,
            meeting_template_path: "templates/Meeting.md",
            meeting_template: en::MEETING_TEMPLATE,
            picture_path: "assets/floor-plan.svg",
            picture: en::PLAN_SVG,
            deck_path: "Learning/Spanish.md",
            deck: en::DECK,
            canvas_path: "Projects/Home renovation plan.canvas",
            canvas: en::CANVAS,
            three_days_ago: en::THREE_DAYS_AGO,
            two_weeks_ago: en::TWO_WEEKS_AGO,
            gym_plan_path: "Workout plan A.md",
            gym_plan: en::GYM_PLAN,
        },
    }
}

/// The next `target_dow` (1 = Monday .. 7 = Sunday) strictly after `from`.
fn next_weekday(from: Date, target_dow: i32) -> Date {
    let delta = (target_dow - day_of_week(from) + 7) % 7;
    let step = if delta == 0 { 7 } else { delta };
    add_days(from, i64::from(step)).unwrap_or(from)
}

/// The next 10th of a month (today when today is the 10th).
fn next_tenth(from: Date) -> Date {
    if from.day() <= 10 {
        Date::new(from.year(), from.month(), 10).unwrap_or(from)
    } else {
        let next = add_months(from, 1).unwrap_or(from);
        Date::new(next.year(), next.month(), 10).unwrap_or(next)
    }
}

fn fill(text: &str, vars: &[(&str, String)]) -> String {
    let mut out = text.to_owned();
    for (name, value) in vars {
        let placeholder = format!("{{{name}}}");
        out = out.replace(&placeholder, value);
    }
    out
}

/// Generates all 15 sample notebook files for `now` and `language` (`"pl"`, `"en"`, `"de"`).
pub fn demo_vault_files(now: DateTime, language: &str) -> Vec<DemoFile> {
    let texts = sample_texts(language);
    let today = now.date();
    let shift = |days: i64| add_days(today, days).unwrap_or(today);
    let vars = [
        ("today", iso_date(today)),
        ("yesterday", iso_date(shift(-1))),
        ("weekAgo", iso_date(shift(-7))),
        ("tomorrow", iso_date(shift(1))),
        ("in2", iso_date(shift(2))),
        ("in3", iso_date(shift(3))),
        ("in5", iso_date(shift(5))),
        ("nextMonday", iso_date(next_weekday(today, 1))),
        ("nextSaturday", iso_date(next_weekday(today, 6))),
        ("next10th", iso_date(next_tenth(today))),
        ("docs", texts.docs_notebook.to_owned()),
    ];
    let vault_config = VaultConfig::default();
    let md_config = brulion_markdown::VaultConfig::default();
    let journal = |d: Date| journal_path_for_date(d, &md_config, QtLocale::C).to_string();

    vec![
        DemoFile {
            path: demo_welcome_page(language).to_owned(),
            content: fill(texts.welcome, &vars),
        },
        DemoFile {
            path: journal(today),
            content: fill(texts.today, &vars),
        },
        DemoFile {
            path: journal(shift(-1)),
            content: fill(texts.yesterday, &vars),
        },
        DemoFile {
            path: journal(shift(-7)),
            content: fill(texts.week_ago, &vars),
        },
        DemoFile {
            path: texts.project_path.to_owned(),
            content: fill(texts.project, &vars),
        },
        DemoFile {
            path: texts.books_path.to_owned(),
            content: fill(texts.books, &vars),
        },
        DemoFile {
            path: texts.recipes_path.to_owned(),
            content: fill(texts.recipes, &vars),
        },
        DemoFile {
            path: vault_config.journal_template,
            content: texts.journal_template.to_owned(),
        },
        DemoFile {
            path: texts.meeting_template_path.to_owned(),
            content: texts.meeting_template.to_owned(),
        },
        DemoFile {
            path: texts.picture_path.to_owned(),
            content: texts.picture.to_owned(),
        },
        DemoFile {
            path: texts.deck_path.to_owned(),
            content: fill(texts.deck, &vars),
        },
        DemoFile {
            path: texts.canvas_path.to_owned(),
            content: texts.canvas.to_owned(),
        },
        DemoFile {
            path: journal(shift(-3)),
            content: texts.three_days_ago.to_owned(),
        },
        DemoFile {
            path: journal(shift(-14)),
            content: texts.two_weeks_ago.to_owned(),
        },
        DemoFile {
            path: texts.gym_plan_path.to_owned(),
            content: texts.gym_plan.to_owned(),
        },
    ]
}

/// Loads documentation pages for `language` from `<guide_root>/<lang>/**/*.md`, sorted by relative
/// path (forward slashes).
pub fn docs_vault_files_from_dir(guide_root: &Path, language: &str) -> Vec<DemoFile> {
    let lang = ui_language(language);
    let root = guide_root.join(lang);
    let mut out = Vec::new();
    collect_markdown_files(&root, &root, &mut out);
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

fn collect_markdown_files(root: &Path, dir: &Path, out: &mut Vec<DemoFile>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            collect_markdown_files(root, &path, out);
        } else if file_type.is_file()
            && path.extension().and_then(|e| e.to_str()) == Some("md")
            && let Ok(rel) = path.strip_prefix(root)
            && let Ok(bytes) = fs::read(&path)
        {
            let rel_str = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            out.push(DemoFile {
                path: rel_str,
                content: brulion_qt::from_utf8(&bytes),
            });
        }
    }
}

/// Legacy Polish documentation pages shipped by 0.3.0–0.3.5 (before `docs/written` existed):
/// `(path, content_hash, release_bitmask)` where bit 0 = 0.3.0 .. bit 5 = 0.3.5.
const ALL_LEGACY_RELEASES: u8 = 0x3f;
const LEGACY_PAGES: &[(&str, &str, u8)] = &[
    ("Dokument i konspekt.md", "1a3847db096a68cc", 0x0f),
    ("Dokument i konspekt.md", "07a2aa74245cccc9", 0x30),
    (
        "Dziennik, kalendarz i szablony.md",
        "25c46ab029055233",
        0x3f,
    ),
    ("Format plików.md", "19e3690de1791371", 0x3f),
    ("Import i eksport.md", "c778d68e43a33134", 0x3f),
    ("Linki i odnośniki zwrotne.md", "85f966d27af2b5da", 0x3f),
    ("Obliczenia.md", "157be2d7a7f72eb8", 0x07),
    ("Obliczenia.md", "a2a05af0f93b43ca", 0x38),
    ("Pierwsze kroki.md", "c95401dd7e00e3f6", 0x3f),
    ("Przypomnienia i alarmy.md", "070fac78559b6e07", 0x3f),
    ("Skróty klawiszowe.md", "4bc3730c7547924a", 0x3f),
    ("Spis treści.md", "47118489593860e9", 0x07),
    ("Spis treści.md", "02940f35c901e2a7", 0x38),
    ("Synchronizacja.md", "eb52f80bdfbc9f04", 0x01),
    ("Synchronizacja.md", "beeea9683e9bd3ba", 0x3e),
    ("Tagi i właściwości.md", "eda9f43c799b509f", 0x3f),
    ("Wzory matematyczne.md", "e2b44d31e1d076f9", 0x38),
    ("Zadania.md", "5a963851985af0cf", 0x3f),
    ("Zapytania.md", "8aaa9a048057db33", 0x3f),
];

fn legacy_releases(path: &str, hash: &str) -> u8 {
    let mut releases = 0;
    for &(p, h, mask) in LEGACY_PAGES {
        if p == path && h == hash {
            releases |= mask;
        }
    }
    releases
}

/// Reconstructs the `docs/written` record for a Polish documentation vault seeded by 0.3.0–0.3.5.
fn legacy_record(vault: &mut Vault) -> Object {
    let mut shipped: BTreeMap<&str, u8> = BTreeMap::new();
    for &(path, _, mask) in LEGACY_PAGES {
        *shipped.entry(path).or_insert(0) |= mask;
    }

    let mut on_disk: BTreeMap<&str, String> = BTreeMap::new();
    let mut possible = ALL_LEGACY_RELEASES;
    for &path in shipped.keys() {
        if !vault.exists(path) {
            continue;
        }
        let hash = content_hash(&vault.read_text(path).unwrap_or_default());
        let releases = legacy_releases(path, &hash);
        if releases != 0 {
            possible &= releases;
        }
        on_disk.insert(path, hash);
    }
    if possible == 0 {
        possible = ALL_LEGACY_RELEASES;
    }

    let mut record = Object::new();
    for (&path, &shipped_mask) in &shipped {
        if let Some(disk_hash) = on_disk.get(path) {
            let val = if legacy_releases(path, disk_hash) != 0 {
                disk_hash.as_str()
            } else {
                ""
            };
            record.insert(path, val);
        } else if (shipped_mask & possible) == possible {
            record.insert(path, "");
        }
    }
    record
}

/// Updates a documentation vault with `pages`. When `legacy` is `true`, an existing vault without
/// a `docs/written` record is matched against 0.3.0–0.3.5 Polish documentation hashes.
pub fn update_docs_vault(vault: &mut Vault, pages: &[DemoFile], legacy: bool) -> DocsUpdate {
    let mut result = DocsUpdate::default();
    if pages.is_empty() {
        return result;
    }

    let has_notes = !vault.markdown_files().is_empty();
    let mut record = if has_notes && vault.store_ref().contains(DOCS_RECORD_KEY) {
        vault
            .store_ref()
            .get(DOCS_RECORD_KEY)
            .as_object()
            .cloned()
            .unwrap_or_default()
    } else if has_notes && legacy {
        legacy_record(vault)
    } else {
        Object::new()
    };

    let mut current = HashSet::with_capacity(pages.len());
    for page in pages {
        current.insert(page.path.clone());
        let hash = content_hash(&page.content);
        if !vault.exists(&page.path) {
            if record.contains_key(&page.path) {
                continue; // written before and deleted by the user: stays deleted
            }
            if !vault.write_text(&page.path, &page.content, ChangeSource::Import) {
                result.ok = false;
                break;
            }
            record.insert(page.path.as_str(), hash);
            result.added += 1;
            continue;
        }
        let on_disk = content_hash(&vault.read_text(&page.path).unwrap_or_default());
        if on_disk == hash {
            record.insert(page.path.as_str(), hash);
        } else if record.value(&page.path).to_qstring() == on_disk {
            if !vault.write_text(&page.path, &page.content, ChangeSource::Import) {
                result.ok = false;
                break;
            }
            record.insert(page.path.as_str(), hash);
            result.updated += 1;
        } else {
            result.kept += 1; // user's edits are never overwritten
        }
    }

    if result.ok {
        let recorded_paths: Vec<String> = record.keys().map(str::to_owned).collect();
        for path in recorded_paths {
            if current.contains(&path) {
                continue;
            }
            if vault.exists(&path)
                && content_hash(&vault.read_text(&path).unwrap_or_default())
                    == record.value(&path).to_qstring()
            {
                if !vault.remove(&path, ChangeSource::Import) {
                    result.ok = false;
                    break;
                }
                result.removed += 1;
            }
            record.remove(&path);
        }
    }

    vault.store().set(DOCS_RECORD_KEY, Value::Object(record));
    vault.store().flush();
    result
}

/// Updates a documentation vault from `<guide_root>/<language>/*.md`. Legacy 0.3.0–0.3.5 hash
/// matching is enabled only for Polish (those releases shipped Polish documentation only).
pub fn update_docs_vault_from_dir(
    vault: &mut Vault,
    guide_root: &Path,
    language: &str,
) -> DocsUpdate {
    let pages = docs_vault_files_from_dir(guide_root, language);
    let legacy = ui_locale_or(language) == UiLocale::Polish;
    update_docs_vault(vault, &pages, legacy)
}

/// Updates a documentation vault with explicit `pages` (matching the 2-argument C++ overload used
/// by tests, with legacy 0.3.0–0.3.5 detection enabled).
pub fn update_docs_vault_with_pages(vault: &mut Vault, pages: &[DemoFile]) -> DocsUpdate {
    update_docs_vault(vault, pages, true)
}

/// Default configuration written into the sample notebook: new pages inherit the journal's mode.
pub fn demo_vault_config() -> VaultConfig {
    let mut config = VaultConfig::default();
    config.page_mode = config.journal_mode;
    config
}

/// Seeds missing sample notebook files and `.brulion/config.json` into `vault`. Never overwrites
/// existing files. Returns the number of files written, or `-1` on write failure.
pub fn seed_demo_vault(vault: &mut Vault, now: DateTime, language: &str) -> i32 {
    let mut written = 0;
    if !vault.exists(VAULT_CONFIG_PATH) && !vault.save_config(&demo_vault_config()) {
        return -1;
    }
    for file in demo_vault_files(now, language) {
        if vault.exists(&file.path) {
            continue;
        }
        if !vault.write_text(&file.path, &file.content, ChangeSource::Import) {
            return -1;
        }
        written += 1;
    }
    written
}

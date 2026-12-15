//! Secondary domain views and integrations: full-text search, tags, graph layout, command palette,
//! extensions catalog, VaultFs-backed ZIP backups, and IO importer/exporter formats & plans.

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Write};

use brulion_backup::backup::{
    Decision, Interval, ScheduleState, Settings as BackupScheduleSettings, Sources,
    decide as decide_backup, fingerprint as backup_fingerprint, manifest_of_tail,
};
use brulion_backup::{
    DEFAULT_KEEP, ZipOptions, ZipWriter, backup_file_name, backup_file_time, backup_manifest,
    collect_sources,
};
use brulion_dates::{Date, clock_time, iso_date};
use brulion_extensions::builtin::builtin_extensions;
use brulion_index::VaultIndex;
use brulion_io::exporters::builtin_exporters;
use brulion_io::importers::builtin_registry;
use brulion_markdown::BlockKind;
use brulion_qtjson::{JsonString, Value as QtJsonValue};
use brulion_text::fold_key;
use brulion_util::paths;
use brulion_vault::{Vault, VaultFs};
use brulion_wasm_plugins::{
    WasmPayloadSource, is_wasm_plugin_folder, is_wasm_plugin_page, read_wasm_plugin_page,
    wasm_plugin_hash,
};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::ext_overlay::{ExtensionRuntimeState, summary_commands_to_refs, summary_views_to_refs};
use crate::ext_registry::{
    builtin_extension_title, builtin_extension_views, is_extension_enabled_for_vault,
    required_extension_for_command,
};
use crate::extensions_m9b::is_extension_approved;
use crate::protocol::{
    AppSettingsSnapshot, BackupEntry, BackupIntervalKind, BackupsCreateResult, BackupsDeleteResult,
    BackupsListResult, BackupsRunScheduledResult, BackupsSaveConfigParams, CommandEntry,
    CommandGroup, CommandsListResult, ExtensionCommandRef, ExtensionSummary, ExtensionsListResult,
    IoExportPlanParams, IoExportPlanResult, IoFormatEntry, IoFormatsResult, OutlineStyle,
    PlatformKind, RpcError, TagEntry, TagsListResult, UiLanguage,
};

/// Max single file read when archiving a backup through [`VaultFs`] (64 MiB).
const MAX_BACKUP_FILE_READ: u64 = 64 * 1024 * 1024;
/// Max bytes read when scanning an existing backup archive's ZIP manifest comment (16 MiB).
const MAX_MANIFEST_READ: u64 = 16 * 1024 * 1024;

// ---- Tags ---------------------------------------------------------------------------------------

/// Build the hierarchical tag inventory (`tags.list`) from `VaultIndex::tags`.
pub fn build_tags_list(index: &VaultIndex) -> TagsListResult {
    let mut tags: Vec<TagEntry> = index
        .tags()
        .iter()
        .map(|tc| {
            let parent = tc
                .tag
                .rfind('/')
                .filter(|&slash| slash > 0)
                .map(|slash| tc.tag[..slash].to_string());
            TagEntry {
                name: tc.tag.clone(),
                count: tc.count,
                parent,
                page_ids: tc.paths.iter().map(|p| p.to_string()).collect(),
            }
        })
        .collect();
    tags.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    TagsListResult { tags }
}

// ---- Command Palette ----------------------------------------------------------------------------

/// Build the localized command palette registry filtered by enabled extensions and optional `query`.
#[allow(clippy::too_many_arguments)]
pub fn build_commands_list(
    settings: &AppSettingsSnapshot,
    query: Option<&str>,
    recent_ids: &[String],
    in_docs: bool,
    enabled_map: &HashMap<String, bool>,
    vault_root: Option<&str>,
    platform: PlatformKind,
) -> CommandsListResult {
    let lang = settings.language;
    let all = vec![
        CommandEntry {
            id: "go-journal".to_string(),
            title: tr_lang(
                lang,
                "Przejdź do Dziennika",
                "Go to Journal",
                "Zum Tagebuch wechseln",
            ),
            description: Some(tr_lang(
                lang,
                "Dzisiejszy wpis i margines",
                "Today and live margin",
                "Heutiger Eintrag und Rand",
            )),
            group: CommandGroup::GoTo,
            shortcut: Some("Ctrl+J".to_string()),
            keywords: Some(vec_str(&[
                "dziennik", "journal", "today", "dzis", "tagebuch",
            ])),
            accepts_argument: None,
            icon: Some("book-open".to_string()),
        },
        CommandEntry {
            id: "go-tasks".to_string(),
            title: tr_lang(
                lang,
                "Przejdź do Zadań",
                "Go to Tasks",
                "Zu Aufgaben wechseln",
            ),
            description: Some(tr_lang(
                lang,
                "Zaległe, dziś i przypomnienia",
                "Overdue, today and reminders",
                "Überfällig, heute und Erinnerungen",
            )),
            group: CommandGroup::GoTo,
            shortcut: None,
            keywords: Some(vec_str(&["zadania", "tasks", "todo", "aufgaben"])),
            accepts_argument: None,
            icon: Some("check-square".to_string()),
        },
        CommandEntry {
            id: "go-calendar".to_string(),
            title: tr_lang(
                lang,
                "Przejdź do Kalendarza",
                "Go to Calendar",
                "Zum Kalender wechseln",
            ),
            description: None,
            group: CommandGroup::GoTo,
            shortcut: None,
            keywords: Some(vec_str(&["kalendarz", "calendar", "agenda", "kalender"])),
            accepts_argument: None,
            icon: Some("calendar".to_string()),
        },
        CommandEntry {
            id: "go-flashcards".to_string(),
            title: tr_lang(
                lang,
                "Otwórz Fiszki",
                "Open Flashcards",
                "Lernkarten öffnen",
            ),
            description: None,
            group: CommandGroup::GoTo,
            shortcut: None,
            keywords: Some(vec_str(&["fiszki", "flashcards", "fsrs", "lernkarten"])),
            accepts_argument: None,
            icon: Some("layers".to_string()),
        },
        CommandEntry {
            id: "go-habits".to_string(),
            title: tr_lang(lang, "Otwórz Nawyki", "Open Habits", "Gewohnheiten öffnen"),
            description: None,
            group: CommandGroup::GoTo,
            shortcut: None,
            keywords: Some(vec_str(&["nawyki", "habits", "streak", "gewohnheiten"])),
            accepts_argument: None,
            icon: Some("flame".to_string()),
        },
        CommandEntry {
            id: "go-gym".to_string(),
            title: tr_lang(lang, "Otwórz Siłownię", "Open Gym", "Training öffnen"),
            description: None,
            group: CommandGroup::GoTo,
            shortcut: None,
            keywords: Some(vec_str(&[
                "siłownia",
                "silownia",
                "gym",
                "trening",
                "workout",
            ])),
            accepts_argument: None,
            icon: Some("dumbbell".to_string()),
        },
        CommandEntry {
            id: "go-canvas".to_string(),
            title: tr_lang(lang, "Otwórz Tablicę", "Open Canvas", "Canvas öffnen"),
            description: None,
            group: CommandGroup::GoTo,
            shortcut: None,
            keywords: Some(vec_str(&["tablica", "canvas", "board", "diagram"])),
            accepts_argument: None,
            icon: Some("layout-grid".to_string()),
        },
        CommandEntry {
            id: "go-bases".to_string(),
            title: tr_lang(lang, "Otwórz Bazy (Bases)", "Open Bases", "Bases öffnen"),
            description: Some(tr_lang(
                lang,
                "Widoki tabel, kart, Kanban i kalendarza (.base)",
                "Table, Cards, Kanban and Calendar database views (.base)",
                "Tabellen-, Karten-, Kanban- und Kalenderansichten (.base)",
            )),
            group: CommandGroup::GoTo,
            shortcut: None,
            keywords: Some(vec_str(&[
                "bazy", "bases", "database", "kanban", "table", "cards",
            ])),
            accepts_argument: None,
            icon: Some("table".to_string()),
        },
        CommandEntry {
            id: "go-web-viewer".to_string(),
            title: tr_lang(
                lang,
                "Otwórz Przeglądarkę WWW",
                "Open Web Viewer",
                "Web-Viewer öffnen",
            ),
            description: None,
            group: CommandGroup::GoTo,
            shortcut: None,
            keywords: Some(vec_str(&["web", "browser", "www", "viewer", "strona"])),
            accepts_argument: None,
            icon: Some("globe".to_string()),
        },
        CommandEntry {
            id: "unique-note".to_string(),
            title: tr_lang(
                lang,
                "Nowa unikalna notatka (Zettelkasten)",
                "New unique note (Zettelkasten)",
                "Neue eindeutige Notiz (Zettelkasten)",
            ),
            description: None,
            group: CommandGroup::Create,
            shortcut: None,
            keywords: Some(vec_str(&["unique", "zettelkasten", "zk", "unikalna"])),
            accepts_argument: Some(true),
            icon: Some("file-plus".to_string()),
        },
        CommandEntry {
            id: "random-note".to_string(),
            title: tr_lang(
                lang,
                "Otwórz losową notatkę",
                "Open random note",
                "Zufällige Notiz öffnen",
            ),
            description: None,
            group: CommandGroup::GoTo,
            shortcut: None,
            keywords: Some(vec_str(&["random", "losowa", "zufall"])),
            accepts_argument: None,
            icon: Some("shuffle".to_string()),
        },
        CommandEntry {
            id: "go-attachments".to_string(),
            title: tr_lang(
                lang,
                "Otwórz Załączniki",
                "Open Attachments",
                "Anhänge öffnen",
            ),
            description: None,
            group: CommandGroup::GoTo,
            shortcut: None,
            keywords: Some(vec_str(&[
                "zalaczniki",
                "attachments",
                "pdf",
                "media",
                "anhange",
            ])),
            accepts_argument: None,
            icon: Some("paperclip".to_string()),
        },
        CommandEntry {
            id: "go-all-pages".to_string(),
            title: tr_lang(lang, "Wszystkie strony", "All Pages", "Alle Seiten"),
            description: None,
            group: CommandGroup::GoTo,
            shortcut: None,
            keywords: Some(vec_str(&["strony", "pages", "seiten", "all"])),
            accepts_argument: None,
            icon: Some("files".to_string()),
        },
        CommandEntry {
            id: "go-tags".to_string(),
            title: tr_lang(lang, "Otwórz Tagi", "Open Tags", "Tags öffnen"),
            description: None,
            group: CommandGroup::GoTo,
            shortcut: None,
            keywords: Some(vec_str(&["tagi", "tags", "etykiety"])),
            accepts_argument: None,
            icon: Some("hash".to_string()),
        },
        CommandEntry {
            id: "go-graph".to_string(),
            title: tr_lang(lang, "Otwórz Graf", "Open Graph", "Graph öffnen"),
            description: None,
            group: CommandGroup::GoTo,
            shortcut: None,
            keywords: Some(vec_str(&["graf", "graph", "powiazania", "links"])),
            accepts_argument: None,
            icon: Some("git-fork".to_string()),
        },
        CommandEntry {
            id: "go-search".to_string(),
            title: tr_lang(
                lang,
                "Szukaj w notesie",
                "Search Notebook",
                "Notizbuch durchsuchen",
            ),
            description: None,
            group: CommandGroup::GoTo,
            shortcut: Some("Ctrl+Shift+F".to_string()),
            keywords: Some(vec_str(&["szukaj", "search", "suche", "find"])),
            accepts_argument: None,
            icon: Some("search".to_string()),
        },
        CommandEntry {
            id: "go-agents".to_string(),
            title: tr_lang(lang, "Otwórz Agenci", "Open Agents", "Agenten öffnen"),
            description: Some(tr_lang(
                lang,
                "Czat AI i wątki kodu",
                "AI chat and code threads",
                "KI-Chat und Code-Threads",
            )),
            group: CommandGroup::GoTo,
            shortcut: Some("Ctrl+Shift+L".to_string()),
            keywords: Some(vec_str(&["agenci", "agents", "ai", "chat", "code"])),
            accepts_argument: None,
            icon: Some("sparkles".to_string()),
        },
        CommandEntry {
            id: "go-settings".to_string(),
            title: tr_lang(
                lang,
                "Otwórz Ustawienia",
                "Open Settings",
                "Einstellungen öffnen",
            ),
            description: None,
            group: CommandGroup::GoTo,
            shortcut: Some("Ctrl+,".to_string()),
            keywords: Some(vec_str(&[
                "ustawienia",
                "settings",
                "einstellungen",
                "wyglad",
            ])),
            accepts_argument: None,
            icon: Some("settings".to_string()),
        },
        CommandEntry {
            id: "new-page".to_string(),
            title: tr_lang(lang, "Nowa strona", "New page", "Neue Seite"),
            description: Some(tr_lang(
                lang,
                "Wpisz tytuł po nazwie polecenia",
                "Type a title after the command",
                "Titel nach dem Befehl eingeben",
            )),
            group: CommandGroup::Create,
            shortcut: Some("Ctrl+N".to_string()),
            keywords: Some(vec_str(&[
                "nowa strona",
                "new page",
                "neue seite",
                "create",
                "utworz",
            ])),
            accepts_argument: Some(true),
            icon: Some("file-plus".to_string()),
        },
        CommandEntry {
            id: "new-folder".to_string(),
            title: tr_lang(lang, "Nowy folder", "New folder", "Neuer Ordner"),
            description: Some(tr_lang(
                lang,
                "Utwórz folder na strony w notesie",
                "Create a folder for pages in the notebook",
                "Einen Ordner für Seiten im Notizbuch erstellen",
            )),
            group: CommandGroup::Create,
            shortcut: None,
            keywords: Some(vec_str(&[
                "nowy folder",
                "folder",
                "katalog",
                "new folder",
                "create folder",
                "directory",
                "neuer ordner",
                "ordner",
            ])),
            accepts_argument: Some(true),
            icon: Some("folder-plus".to_string()),
        },
        CommandEntry {
            id: "new-tab".to_string(),
            title: tr_lang(lang, "Nowa karta", "New tab", "Neuer Tab"),
            description: Some(tr_lang(
                lang,
                "Otwórz nową kartę w pasku kart",
                "Open a new tab in the tab bar",
                "Einen neuen Tab in der Tableiste öffnen",
            )),
            group: CommandGroup::Actions,
            shortcut: Some("Ctrl+T".to_string()),
            keywords: Some(vec_str(&[
                "nowa karta",
                "karta",
                "new tab",
                "tab",
                "neuer tab",
            ])),
            accepts_argument: None,
            icon: Some("plus".to_string()),
        },
        CommandEntry {
            id: "move-page".to_string(),
            title: tr_lang(
                lang,
                "Przenieś stronę…",
                "Move page to folder…",
                "Seite verschieben…",
            ),
            description: Some(tr_lang(
                lang,
                "Przenieś bieżącą stronę do innego folderu",
                "Move the current page into another folder",
                "Aktuelle Seite in einen anderen Ordner verschieben",
            )),
            group: CommandGroup::Actions,
            shortcut: None,
            keywords: Some(vec_str(&[
                "przenies",
                "przenieś",
                "folder",
                "move",
                "move page",
                "relocate",
                "verschieben",
                "seite verschieben",
            ])),
            accepts_argument: None,
            icon: Some("folder-input".to_string()),
        },
        CommandEntry {
            id: "toggle-theme".to_string(),
            title: if settings.dark {
                tr_lang(
                    lang,
                    "Przełącz na jasny motyw (Papier 2)",
                    "Switch to light theme (Papier 2)",
                    "Zu hellem Design wechseln (Papier 2)",
                )
            } else {
                tr_lang(
                    lang,
                    "Przełącz na ciemny motyw (Nocny 2)",
                    "Switch to dark theme (Nocny 2)",
                    "Zu dunklem Design wechseln (Nocny 2)",
                )
            },
            description: None,
            group: CommandGroup::Appearance,
            shortcut: None,
            keywords: Some(vec_str(&[
                "theme", "motyw", "dark", "light", "ciemny", "jasny", "nocny", "papier", "design",
            ])),
            accepts_argument: None,
            icon: Some("palette".to_string()),
        },
        CommandEntry {
            id: "toggle-outline-style".to_string(),
            title: if settings.outline_style == OutlineStyle::Dots {
                tr_lang(
                    lang,
                    "Styl konspektu: Linie",
                    "Outline style: Lines",
                    "Gliederungsstil: Linien",
                )
            } else {
                tr_lang(
                    lang,
                    "Styl konspektu: Kropki",
                    "Outline style: Dots",
                    "Gliederungsstil: Punkte",
                )
            },
            description: None,
            group: CommandGroup::Appearance,
            shortcut: None,
            keywords: Some(vec_str(&[
                "linie", "lines", "kropki", "dots", "outline", "konspekt",
            ])),
            accepts_argument: None,
            icon: Some("list-tree".to_string()),
        },
        CommandEntry {
            id: "toggle-focus".to_string(),
            title: tr_lang(lang, "Tryb skupienia", "Focus mode", "Fokusmodus"),
            description: None,
            group: CommandGroup::Appearance,
            shortcut: Some("F8".to_string()),
            keywords: Some(vec_str(&["focus", "skupienie", "zen", "f8"])),
            accepts_argument: None,
            icon: Some("maximize".to_string()),
        },
        CommandEntry {
            id: "sync-now".to_string(),
            title: tr_lang(
                lang,
                "Synchronizuj teraz",
                "Sync now",
                "Jetzt synchronisieren",
            ),
            description: None,
            group: CommandGroup::Actions,
            shortcut: None,
            keywords: Some(vec_str(&["sync", "synchronizuj", "syncthing", "webdav"])),
            accepts_argument: None,
            icon: Some("refresh-cw".to_string()),
        },
        CommandEntry {
            id: "backup-now".to_string(),
            title: tr_lang(
                lang,
                "Utwórz kopię zapasową",
                "Create backup now",
                "Backup jetzt erstellen",
            ),
            description: None,
            group: CommandGroup::Actions,
            shortcut: None,
            keywords: Some(vec_str(&[
                "backup",
                "kopia",
                "zip",
                "archiwum",
                "sicherung",
            ])),
            accepts_argument: None,
            icon: Some("archive".to_string()),
        },
        CommandEntry {
            id: "switch-vault".to_string(),
            title: tr_lang(
                lang,
                "Notatniki: przełącz, dodaj lub usuń",
                "Notebooks: switch, add, or delete",
                "Notizbücher: wechseln, hinzufügen oder löschen",
            ),
            description: Some(tr_lang(
                lang,
                "Otwórz listę notatników, utwórz nowy albo usuń istniejący",
                "Switch notebooks, create a new one, or remove an existing one",
                "Notizbuch wechseln, neues erstellen oder bestehendes entfernen",
            )),
            group: CommandGroup::Actions,
            shortcut: None,
            keywords: Some(vec_str(&[
                "notatnik",
                "notatniki",
                "brulion",
                "vault",
                "notebook",
                "notebooks",
                "notizbuch",
                "notizbucher",
                "przelacz",
                "switch",
                "dodaj",
                "nowy",
                "add",
                "create",
                "usun",
                "delete",
                "remove",
                "loschen",
            ])),
            accepts_argument: None,
            icon: Some("folder-open".to_string()),
        },
        CommandEntry {
            id: "open-docs".to_string(),
            title: if in_docs {
                tr_lang(
                    lang,
                    "Wróć do mojego notatnika",
                    "Back to my notebook",
                    "Zurück zu meinem Notizbuch",
                )
            } else {
                tr_lang(
                    lang,
                    "Dokumentacja Brulionu",
                    "Brulion Documentation",
                    "Brulion-Dokumentation",
                )
            },
            description: Some(if in_docs {
                tr_lang(
                    lang,
                    "Zamknij dokumentację i wróć do własnych notatek",
                    "Leave documentation and return to your own notes",
                    "Dokumentation schließen und zu eigenen Notizen zurückkehren",
                )
            } else {
                tr_lang(
                    lang,
                    "Wbudowany poradnik offline z żywymi przykładami",
                    "Built-in offline guide with live examples",
                    "Eingebaute Offline-Anleitung mit lebenden Beispielen",
                )
            }),
            group: CommandGroup::GoTo,
            shortcut: Some("Ctrl+Shift+B".to_string()),
            keywords: Some(vec_str(&[
                "dokumentacja",
                "pomoc",
                "poradnik",
                "instrukcja",
                "documentation",
                "docs",
                "guide",
                "help",
                "manual",
                "dokumentation",
                "hilfe",
                "anleitung",
            ])),
            accepts_argument: None,
            icon: Some("book-open".to_string()),
        },
    ];

    let all: Vec<CommandEntry> = all
        .into_iter()
        .filter(|cmd| {
            required_extension_for_command(&cmd.id, platform).is_none_or(|ext_id| {
                is_extension_enabled_for_vault(enabled_map, vault_root, ext_id, None)
            })
        })
        .collect();

    let folded_query = query.map(str::trim).filter(|q| !q.is_empty()).map(fold_key);

    let commands = match folded_query {
        None => all,
        Some(q) => all
            .into_iter()
            .filter(|cmd| {
                let hay = fold_key(&format!(
                    "{} {} {}",
                    cmd.title,
                    cmd.description.as_deref().unwrap_or(""),
                    cmd.keywords
                        .as_deref()
                        .map(|kw| kw.join(" "))
                        .unwrap_or_default()
                ));
                hay.contains(q.as_str())
            })
            .collect(),
    };

    CommandsListResult {
        commands,
        recent_ids: recent_ids.to_vec(),
    }
}

// ---- Extensions ---------------------------------------------------------------------------------

/// Build the list of built-in extensions plus any user extension pages / WASM plugin notes
/// discovered in the currently open `VaultIndex`, along with the aggregated declarative
/// `brulion.app.*` overlay from enabled and approved plugins.
#[allow(clippy::too_many_arguments)]
pub fn build_extensions_list(
    fs: &dyn VaultFs,
    vault_root: Option<&str>,
    mut vault: Option<&mut Vault>,
    index: Option<&VaultIndex>,
    enabled_map: &HashMap<String, bool>,
    customized_builtins: &HashSet<String>,
    ext_runtime: &mut ExtensionRuntimeState,
    language: UiLanguage,
    dark: bool,
) -> ExtensionsListResult {
    let mut extensions = Vec::new();
    let mut seen = HashSet::new();

    for builtin in builtin_extensions() {
        let id = builtin.extension.id;
        seen.insert(id.clone());
        let name = builtin_extension_title(&id, language);
        let description = builtin_description(&id, language);
        let commands = builtin_commands(&id, language);
        let views = builtin_extension_views(&id, language);
        let enabled = is_extension_enabled_for_vault(enabled_map, vault_root, &id, index);
        let customized = customized_builtins.contains(&id);
        extensions.push(ExtensionSummary {
            id,
            name,
            description,
            enabled,
            built_in: true,
            trusted: true,
            customized: customized.then_some(true),
            commands,
            views,
        });
    }

    // Surface notebook-defined extension pages and special-folder WASM plugin notes
    // (`Plugins/` / `Wtyczki/` / `Erweiterungen/`).
    if let Some(idx) = index {
        for path in idx.paths().iter() {
            let rel = path.as_ref();
            let Some(note) = idx.note(rel) else {
                continue;
            };
            if is_wasm_plugin_folder(rel) {
                let content_arc = idx.content(rel);
                let content = content_arc.as_deref().unwrap_or("");
                if is_wasm_plugin_page(rel, note, content) {
                    let wp = read_wasm_plugin_page(rel, note, content);
                    let id = format!("wasm:{rel}");
                    if !seen.insert(id.clone()) {
                        continue;
                    }
                    let enabled =
                        is_extension_enabled_for_vault(enabled_map, vault_root, &id, Some(idx));
                    let trusted = vault_root
                        .is_some_and(|root| is_extension_approved(fs, root, rel, Some(idx)));
                    let description = if wp.description.is_empty() {
                        tr_lang(
                            language,
                            "Wtyczka WebAssembly z folderu Wtyczki/ (WASM)",
                            "WebAssembly plugin note from Plugins/ (WASM)",
                            "WebAssembly-Plugin-Notiz aus Erweiterungen/ (WASM)",
                        )
                    } else {
                        wp.description
                    };
                    // Never instantiate unapproved or disabled user WASM bytecode during listing.
                    let summary = if enabled && trusted {
                        let (bytes_opt, hash) = match &wp.payload {
                            WasmPayloadSource::Embedded { bytes, .. } => {
                                (Some(bytes.clone()), wp.hash.clone())
                            }
                            WasmPayloadSource::CompanionFile(companion) => {
                                let maybe = vault
                                    .as_mut()
                                    .and_then(|v| v.read_binary(companion))
                                    .or_else(|| {
                                        let root = vault_root?;
                                        let full =
                                            format!("{}/{}", root.trim_end_matches('/'), companion);
                                        fs.read(&full, 16 * 1024 * 1024).ok().flatten()
                                    });
                                match maybe {
                                    Some(b) => {
                                        let h = wasm_plugin_hash(&b, &wp.permissions);
                                        (Some(b), h)
                                    }
                                    None => (None, String::new()),
                                }
                            }
                            WasmPayloadSource::Missing => (None, String::new()),
                        };
                        bytes_opt.and_then(|bytes| {
                            ext_runtime
                                .inspect_wasm_cached(
                                    &id,
                                    &wp.title,
                                    &hash,
                                    &wp.permissions,
                                    &bytes,
                                    language,
                                )
                                .ok()
                        })
                    } else {
                        None
                    };
                    let commands = summary
                        .as_ref()
                        .map(summary_commands_to_refs)
                        .unwrap_or_default();
                    let views = summary
                        .as_ref()
                        .map(summary_views_to_refs)
                        .filter(|v| !v.is_empty());
                    extensions.push(ExtensionSummary {
                        id,
                        name: wp.title,
                        description,
                        enabled,
                        built_in: false,
                        trusted,
                        customized: None,
                        commands,
                        views,
                    });
                    continue;
                }
            }
            let is_ext_tag = note
                .tags
                .iter()
                .any(|t| t == "extension" || t == "rozszerzenie")
                || [&note.properties, &note.frontmatter].iter().any(|map| {
                    map.iter().any(|(k, v)| {
                        (k.eq_ignore_ascii_case("extension")
                            || k.eq_ignore_ascii_case("rozszerzenie"))
                            && {
                                let raw = v.to_qstring();
                                let trimmed = raw.trim();
                                !trimmed.is_empty()
                                    && !trimmed.eq_ignore_ascii_case("false")
                                    && trimmed != "0"
                            }
                    })
                });
            let has_luau = note
                .blocks
                .iter()
                .any(|b| b.kind == BlockKind::Code && b.lang.eq_ignore_ascii_case("luau"));
            if !is_ext_tag || !has_luau {
                continue;
            }
            let id = format!("page:{rel}");
            if !seen.insert(id.clone()) {
                continue;
            }
            let enabled = is_extension_enabled_for_vault(enabled_map, vault_root, &id, Some(idx));
            let trusted =
                vault_root.is_some_and(|root| is_extension_approved(fs, root, rel, Some(idx)));
            extensions.push(ExtensionSummary {
                id,
                name: note.title.clone(),
                description: tr_lang(
                    language,
                    "Rozszerzenie ze strony notesu (Luau)",
                    "Notebook page extension (Luau)",
                    "Notizbuch-Erweiterung (Luau)",
                ),
                enabled,
                built_in: false,
                trusted,
                customized: None,
                commands: Vec::new(),
                views: None,
            });
        }
    }

    // Surface standalone `.luau` files inside the notebook (skipping hidden folders like `.brulion/`).
    if let Some(root) = vault_root {
        let mut luau_files: Vec<String> = Vec::new();
        collect_standalone_luau_files(fs, root, "", 0, &mut luau_files);
        luau_files.sort();
        for rel in luau_files {
            let id = format!("file:{rel}");
            if !seen.insert(id.clone()) {
                continue;
            }
            let enabled = is_extension_enabled_for_vault(enabled_map, Some(root), &id, index);
            let trusted = is_extension_approved(fs, root, &rel, index);
            let file_name = rel.rsplit('/').next().unwrap_or(&rel);
            let stem = file_name
                .get(..file_name.len().saturating_sub(".luau".len()))
                .unwrap_or(file_name);
            extensions.push(ExtensionSummary {
                id,
                name: stem.to_owned(),
                description: format!("Luau ({rel})"),
                enabled,
                built_in: false,
                trusted,
                customized: None,
                commands: Vec::new(),
                views: None,
            });
        }
    }

    let overlay =
        ext_runtime.collect_overlay(fs, vault_root, vault, index, enabled_map, language, dark);

    ExtensionsListResult {
        extensions,
        overlay: Some(overlay),
    }
}

fn collect_standalone_luau_files(
    fs: &dyn VaultFs,
    vault_root: &str,
    rel_dir: &str,
    depth: usize,
    out: &mut Vec<String>,
) {
    if depth > 6 || out.len() >= 128 {
        return;
    }
    let dir_path = if rel_dir.is_empty() {
        vault_root.trim_end_matches('/').to_owned()
    } else {
        format!("{}/{}", vault_root.trim_end_matches('/'), rel_dir)
    };
    let Ok(mut entries) = fs.read_dir(&dir_path) else {
        return;
    };
    entries.sort();
    for name in entries {
        if name.starts_with('.') || name == "node_modules" {
            continue;
        }
        let child_rel = if rel_dir.is_empty() {
            name.clone()
        } else {
            format!("{rel_dir}/{name}")
        };
        let child_full = format!("{dir_path}/{name}");
        let Some(meta) = fs.metadata(&child_full) else {
            continue;
        };
        if meta.is_dir() {
            collect_standalone_luau_files(fs, vault_root, &child_rel, depth + 1, out);
        } else if meta.is_file() && name.to_ascii_lowercase().ends_with(".luau") {
            out.push(child_rel);
            if out.len() >= 128 {
                return;
            }
        }
    }
}

// ---- Backups (pure VaultFs, zero std::fs) -------------------------------------------------------

/// Resolve the backup folder path for an open vault.
pub fn resolve_backups_folder(vault_root: &str, custom_folder: Option<&str>) -> String {
    if let Some(folder) = custom_folder.map(str::trim).filter(|f| !f.is_empty()) {
        return folder.trim_end_matches('/').to_string();
    }
    let root = vault_root.trim_end_matches('/');
    if root.is_empty() {
        "/.brulion-backups".to_string()
    } else {
        format!("{root}/.brulion-backups")
    }
}

const BACKUP_CONFIG_STORE_KEY: &str = "shell/backups/config";

/// Device-local backup schedule and retention settings persisted in `vault.store()`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedBackupConfig {
    #[serde(default = "default_backup_enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub interval: BackupIntervalKind,
    #[serde(default = "default_backup_keep")]
    pub keep: i32,
    #[serde(default)]
    pub folder: String,
    #[serde(default = "default_backup_enabled")]
    pub skip_if_unchanged: bool,
    #[serde(default)]
    pub last_backup_at: Option<String>,
    #[serde(default)]
    pub last_fingerprint: String,
    #[serde(default)]
    pub last_file_name: String,
}

fn default_backup_enabled() -> bool {
    true
}

fn default_backup_keep() -> i32 {
    DEFAULT_KEEP
}

impl Default for PersistedBackupConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            interval: BackupIntervalKind::Daily,
            keep: DEFAULT_KEEP,
            folder: String::new(),
            skip_if_unchanged: true,
            last_backup_at: None,
            last_fingerprint: String::new(),
            last_file_name: String::new(),
        }
    }
}

pub fn load_backup_config(vault: &Vault) -> PersistedBackupConfig {
    let raw = vault.store_ref().get(BACKUP_CONFIG_STORE_KEY);
    raw.as_str()
        .and_then(|json| serde_json::from_str::<PersistedBackupConfig>(json).ok())
        .map(|mut cfg| {
            cfg.keep = cfg.keep.clamp(1, 200);
            cfg.folder = cfg.folder.trim().to_string();
            cfg
        })
        .unwrap_or_default()
}

pub fn save_backup_config(vault: &mut Vault, cfg: &PersistedBackupConfig) -> Result<(), RpcError> {
    let json = serde_json::to_string(cfg)
        .map_err(|e| RpcError::internal(format!("Failed to serialize backup config: {e}")))?;
    vault.store().set(
        BACKUP_CONFIG_STORE_KEY,
        QtJsonValue::String(JsonString::new(json)),
    );
    Ok(())
}

pub fn update_backup_config(
    vault: &mut Vault,
    params: &BackupsSaveConfigParams,
) -> Result<PersistedBackupConfig, RpcError> {
    let mut cfg = load_backup_config(vault);
    if let Some(enabled) = params.enabled {
        cfg.enabled = enabled;
    }
    if let Some(interval) = params.interval {
        cfg.interval = interval;
        if interval == BackupIntervalKind::Off {
            cfg.enabled = false;
        }
    }
    if let Some(keep) = params.keep {
        cfg.keep = keep.clamp(1, 200);
    }
    if let Some(ref folder) = params.folder {
        let trimmed = folder.trim();
        if trimmed.contains("..") {
            return Err(RpcError::invalid_params(
                "Backup folder cannot contain '..'",
            ));
        }
        cfg.folder = trimmed.to_string();
    }
    if let Some(skip) = params.skip_if_unchanged {
        cfg.skip_if_unchanged = skip;
    }
    save_backup_config(vault, &cfg)?;
    Ok(cfg)
}

pub fn effective_backups_folder(vault: &Vault, override_folder: Option<&str>) -> String {
    let cfg = load_backup_config(vault);
    if !cfg.folder.trim().is_empty() {
        return cfg.folder.trim().trim_end_matches('/').to_string();
    }
    resolve_backups_folder(vault.root_path(), override_folder)
}

fn scan_backup_files(
    fs: &dyn VaultFs,
    folder: &str,
    vault_name: &str,
) -> Vec<(DateTime, BackupEntry, String)> {
    let mut entries: Vec<(DateTime, BackupEntry, String)> = Vec::new();
    if let Ok(names) = fs.read_dir(folder) {
        for name in names {
            let Some(time) = backup_file_time(&name, vault_name) else {
                continue;
            };
            let full_path = join_abs(folder, &name);
            let Some(meta) = fs.metadata(&full_path) else {
                continue;
            };
            if meta.is_symlink || !meta.is_file() {
                continue;
            }
            let size_bytes = meta
                .target
                .as_ref()
                .map_or(0, |t| u64::try_from(t.size).unwrap_or(0));
            let complete = fs
                .read(&full_path, MAX_MANIFEST_READ)
                .ok()
                .flatten()
                .map(|bytes| {
                    let tail_start = bytes.len().saturating_sub(70 * 1024);
                    manifest_of_tail(&bytes[tail_start..])
                })
                .is_some_and(|m| m.valid && m.complete);
            entries.push((
                time,
                BackupEntry {
                    name,
                    created_at: format_civil_timestamp(time),
                    size_bytes,
                    complete,
                },
                full_path,
            ));
        }
    }
    // Newest first, breaking ties by filename.
    entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    entries
}

/// List Brulion ZIP backups in `folder` through `VaultFs` (compatible with `MemFs`, `StdFs`, and
/// WASM), reading real ZIP manifests via `brulion_backup::backup::manifest_of_tail`.
pub fn list_vault_backups(
    fs: &dyn VaultFs,
    vault: &Vault,
    folder: &str,
    vault_name: &str,
) -> BackupsListResult {
    let cfg = load_backup_config(vault);
    let entries = scan_backup_files(fs, folder, vault_name);

    BackupsListResult {
        enabled: cfg.enabled && cfg.interval != BackupIntervalKind::Off,
        folder: folder.to_string(),
        keep: cfg.keep,
        interval: cfg.interval,
        skip_if_unchanged: cfg.skip_if_unchanged,
        last_backup_at: cfg
            .last_backup_at
            .or_else(|| entries.first().map(|e| e.1.created_at.clone())),
        backups: entries.into_iter().map(|(_, entry, _)| entry).collect(),
    }
}

/// Delete a named backup ZIP archive inside `folder` through `VaultFs`.
pub fn delete_vault_backup(
    fs: &dyn VaultFs,
    vault: &Vault,
    folder: &str,
    vault_name: &str,
    backup_name: &str,
) -> Result<BackupsDeleteResult, RpcError> {
    let trimmed = backup_name.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
    {
        return Err(RpcError::invalid_params("Invalid backup archive name"));
    }
    let full_path = join_abs(folder, trimmed);
    let deleted = if fs.metadata(&full_path).is_some_and(|m| m.is_file()) {
        if !fs.remove_file(&full_path) {
            return Err(RpcError::io(format!(
                "Failed to delete backup archive: {trimmed}"
            )));
        }
        true
    } else {
        false
    };
    let list = list_vault_backups(fs, vault, folder, vault_name);
    Ok(BackupsDeleteResult { deleted, list })
}

fn prune_excess_backups(fs: &dyn VaultFs, folder: &str, vault_name: &str, keep: i32) {
    let keep_count = usize::try_from(keep.max(1)).unwrap_or(1);
    let scanned = scan_backup_files(fs, folder, vault_name);
    for (_, _, path) in scanned.into_iter().skip(keep_count) {
        let _ = fs.remove_file(&path);
    }
}

fn parse_civil_timestamp(raw: &str) -> Option<DateTime> {
    let trimmed = raw.trim();
    let (date_part, time_part) = trimmed
        .split_once(' ')
        .or_else(|| trimmed.split_once('T'))?;
    let d: Vec<i32> = date_part
        .split('-')
        .filter_map(|p| p.parse().ok())
        .collect();
    let t: Vec<i8> = time_part
        .split(':')
        .filter_map(|p| p.parse().ok())
        .collect();
    if d.len() < 3 || t.len() < 2 {
        return None;
    }
    let year = i16::try_from(d[0]).ok()?;
    let month = i8::try_from(d[1]).ok()?;
    let day = i8::try_from(d[2]).ok()?;
    DateTime::new(
        year,
        month,
        day,
        t[0],
        t[1],
        t.get(2).copied().unwrap_or(0),
        0,
    )
    .ok()
}

/// Evaluate the backup schedule via `brulion_backup::backup::decide` and create a backup if due.
pub fn run_scheduled_vault_backup(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    ctx: BackupCreateContext<'_>,
) -> Result<BackupsRunScheduledResult, RpcError> {
    let cfg = load_backup_config(vault);
    let Some(interval) = (match cfg.interval {
        BackupIntervalKind::Off => None,
        BackupIntervalKind::Daily => Some(Interval::Daily),
        BackupIntervalKind::Weekly => Some(Interval::Weekly),
    }) else {
        return Ok(BackupsRunScheduledResult {
            decision: "disabled".to_string(),
            created: false,
            backup: None,
            message: "Scheduled backups are disabled".to_string(),
        });
    };

    let sources = sources_without_backups(collect_sources(vault), ctx.folder, ctx.vault_name);
    let fp = backup_fingerprint(&sources);
    let last_backup = cfg
        .last_backup_at
        .as_deref()
        .and_then(parse_civil_timestamp);
    let last_file_exists = !cfg.last_file_name.is_empty()
        && fs
            .metadata(&join_abs(ctx.folder, &cfg.last_file_name))
            .is_some_and(|m| m.is_file());

    let schedule_settings = BackupScheduleSettings {
        enabled: cfg.enabled,
        interval,
        keep: cfg.keep,
    };
    let schedule_state = ScheduleState {
        last_backup,
        last_fingerprint: if cfg.skip_if_unchanged {
            cfg.last_fingerprint.clone()
        } else {
            String::new()
        },
        last_file_exists: cfg.skip_if_unchanged && last_file_exists,
    };

    let decision = decide_backup(
        &schedule_settings,
        &schedule_state,
        &fp,
        sources.notebook_file_count(),
        ctx.now_local,
    );

    match decision {
        Decision::Run => {
            let res = create_vault_backup(fs, vault, ctx)?;
            Ok(BackupsRunScheduledResult {
                decision: "run".to_string(),
                created: res.created,
                backup: res.backup,
                message: res.message,
            })
        }
        other => {
            let decision_str = match other {
                Decision::Disabled => "disabled",
                Decision::NotDue => "not-due",
                Decision::Unchanged => "unchanged",
                Decision::Empty => "empty",
                Decision::Run => "run",
            };
            Ok(BackupsRunScheduledResult {
                decision: decision_str.to_string(),
                created: false,
                backup: None,
                message: format!("Scheduled backup skipped ({decision_str})"),
            })
        }
    }
}

/// What a backup holds, without the notebook's own backup archives in the backups' folder. The
/// default folder (`.brulion-backups`) is one the vault does not track; a folder the user chose
/// inside the notebook is tracked like any other, and without this every backup would hold the
/// backups before it — and no scheduled run would find the notebook unchanged, each one having
/// added a file. Whatever else lies in that folder (the user's notes) is backed up as before.
fn sources_without_backups(mut sources: Sources, folder: &str, vault_name: &str) -> Sources {
    let inside = format!("{}/", folder.trim_end_matches('/'));
    let before = sources.files.len();
    sources.files.retain(|file| {
        file.absolute_path
            .strip_prefix(&inside)
            .is_none_or(|name| backup_file_time(name, vault_name).is_none())
    });
    if sources.files.len() != before {
        sources.total_bytes = sources.files.iter().map(|file| file.size).sum();
    }
    sources
}

/// Parameters for creating one vault ZIP backup through `VaultFs`.
#[derive(Debug, Clone, Copy)]
pub struct BackupCreateContext<'a> {
    pub folder: &'a str,
    pub vault_name: &'a str,
    pub now_local: DateTime,
    pub now_utc_ms: i64,
    pub tz: &'a TimeZone,
    pub language: UiLanguage,
}

/// Create a real Brulion ZIP backup archive (with manifest comment) through `VaultFs` without
/// touching `std::fs`.
pub fn create_vault_backup(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    ctx: BackupCreateContext<'_>,
) -> Result<BackupsCreateResult, RpcError> {
    let sources = sources_without_backups(collect_sources(vault), ctx.folder, ctx.vault_name);
    if !fs.create_dir_all(ctx.folder) {
        return Err(RpcError::io(format!(
            "Could not create backups folder: {}",
            ctx.folder
        )));
    }

    let (name, stamp) = unique_backup_name(fs, ctx.folder, ctx.vault_name, ctx.now_local);
    let full_path = join_abs(ctx.folder, &name);

    let mut zip = ZipWriter::new(
        Cursor::new(Vec::<u8>::new()),
        ZipOptions {
            max_bytes: 0,
            force_zip64: false,
            time_zone: ctx.tz.clone(),
        },
    );

    for src in &sources.files {
        let Some(bytes) = fs
            .read(&src.absolute_path, MAX_BACKUP_FILE_READ)
            .map_err(RpcError::io)?
        else {
            return Err(RpcError::io(format!(
                "File exceeds backup read limit: {}",
                src.path
            )));
        };
        let len = i64::try_from(bytes.len()).unwrap_or(i64::MAX);
        if !zip.begin_file(src.path.as_bytes(), src.mtime, len, 6) {
            return Err(RpcError::io(format!(
                "Failed to begin ZIP entry: {}",
                src.path
            )));
        }
        if !bytes.is_empty() && !zip.write(&bytes) {
            return Err(RpcError::io(format!(
                "Failed to write ZIP entry: {}",
                src.path
            )));
        }
        if !zip.end_file() {
            return Err(RpcError::io(format!(
                "Failed to finalize ZIP entry: {}",
                src.path
            )));
        }
    }

    for folder in &sources.empty_folders {
        if !zip.add_folder(folder.as_bytes(), ctx.now_utc_ms) {
            return Err(RpcError::io(format!(
                "Failed to add folder entry: {folder}"
            )));
        }
    }

    let files_written = i32::try_from(sources.files.len()).unwrap_or(i32::MAX);
    let manifest = backup_manifest(vault.id(), true, files_written);
    if !zip.finish(&manifest) {
        return Err(RpcError::io("Failed to finalize backup ZIP archive"));
    }

    let archive_len = usize::try_from(zip.offset()).unwrap_or(0);
    let mut archive_bytes = zip.into_inner().into_inner();
    archive_bytes.truncate(archive_len);

    let mut writer = fs.create_truncate(&full_path).map_err(RpcError::io)?;
    writer
        .write_all(&archive_bytes)
        .map_err(|e| RpcError::io(format!("Failed writing backup: {e}")))?;
    writer.sync().map_err(RpcError::io)?;

    let entry = BackupEntry {
        name: name.clone(),
        created_at: format_civil_timestamp(stamp),
        size_bytes: u64::try_from(archive_bytes.len()).unwrap_or(0),
        complete: true,
    };

    let mut cfg = load_backup_config(vault);
    cfg.last_backup_at = Some(entry.created_at.clone());
    cfg.last_fingerprint = backup_fingerprint(&sources);
    cfg.last_file_name = name.clone();
    let _ = save_backup_config(vault, &cfg);
    prune_excess_backups(fs, ctx.folder, ctx.vault_name, cfg.keep);

    let message = match ctx.language {
        UiLanguage::Pl => format!("Utworzono kopię zapasową {name} ({files_written} plików)"),
        UiLanguage::En => format!("Created backup {name} ({files_written} files)"),
        UiLanguage::De => format!("Backup {name} erstellt ({files_written} Dateien)"),
    };

    Ok(BackupsCreateResult {
        created: true,
        backup: Some(entry),
        message,
    })
}

// ---- IO Formats & Export Plan -------------------------------------------------------------------

/// Return all built-in import and export formats straight from `brulion-io`.
pub fn build_io_formats(language: UiLanguage) -> IoFormatsResult {
    let import_formats: Vec<IoFormatEntry> = builtin_registry()
        .importers()
        .iter()
        .map(|imp| {
            let id = imp.id().to_string();
            let name = imp.name();
            let extensions = imp.file_types();
            let description = match language {
                UiLanguage::Pl => format!("Importuj notatki w formacie {name}"),
                UiLanguage::En => format!("Import notes from {name}"),
                UiLanguage::De => format!("Notizen aus {name} importieren"),
            };
            IoFormatEntry {
                id,
                name,
                extensions,
                description,
            }
        })
        .collect();

    let export_formats: Vec<IoFormatEntry> = builtin_exporters()
        .exporters()
        .iter()
        .map(|exp| {
            let id = exp.id().to_string();
            let name = exp.name();
            let ext = exp.file_extension();
            let extensions = if ext.is_empty() {
                Vec::new()
            } else {
                vec![format!("*{ext}")]
            };
            let description = match language {
                UiLanguage::Pl => format!("Eksportuj do formatu {name}"),
                UiLanguage::En => format!("Export notebook to {name}"),
                UiLanguage::De => format!("Notizbuch nach {name} exportieren"),
            };
            IoFormatEntry {
                id,
                name,
                extensions,
                description,
            }
        })
        .collect();

    IoFormatsResult {
        import_formats,
        export_formats,
    }
}

/// Compute a non-destructive export plan (`io.exportPlan`) using `brulion-io`'s exporter registry
/// and the open vault's real files.
pub fn build_io_export_plan(
    vault: &Vault,
    index: &VaultIndex,
    vault_name: &str,
    params: &IoExportPlanParams,
    today: Date,
    language: UiLanguage,
) -> Result<IoExportPlanResult, RpcError> {
    let exporters = builtin_exporters();
    let exporter = exporters.by_id(params.format.trim()).ok_or_else(|| {
        RpcError::invalid_params(format!("Unknown export format: {}", params.format))
    })?;

    let scope = params
        .scope
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("vault");
    let ext = exporter.file_extension();
    let date_part = iso_date(today);

    let (file_count, preview_path, scope_label) = if scope.eq_ignore_ascii_case("page")
        || params
            .page_id
            .as_deref()
            .is_some_and(|p| !p.trim().is_empty())
    {
        let raw_page = params
            .page_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| RpcError::invalid_params("pageId is required when scope is 'page'"))?;
        let norm_page = paths::normalize(raw_page);
        if !index.contains(&norm_page) {
            return Err(RpcError::not_found(format!("Page not found: {norm_page}")));
        }
        let title = index
            .note(&norm_page)
            .map(|n| n.title.clone())
            .unwrap_or_else(|| paths::page_title(&norm_page).to_string());
        let safe = paths::sanitize_file_name(&title);
        (1usize, format!("{safe}{ext}"), title)
    } else {
        let count = vault.files().len();
        let safe_vault = paths::sanitize_file_name(vault_name);
        (
            count,
            format!("{safe_vault}-{date_part}{ext}"),
            vault_name.to_string(),
        )
    };

    let format_name = exporter.name();
    let summary = match language {
        UiLanguage::Pl => {
            format!("Plan eksportu „{scope_label}” ({file_count} plików) do {format_name}")
        }
        UiLanguage::En => {
            format!("Export plan for \"{scope_label}\" ({file_count} files) to {format_name}")
        }
        UiLanguage::De => {
            format!("Exportplan für „{scope_label}“ ({file_count} Dateien) nach {format_name}")
        }
    };

    Ok(IoExportPlanResult {
        file_count,
        preview_path,
        summary,
    })
}

// ---- Private helpers ----------------------------------------------------------------------------

fn builtin_description(id: &str, language: UiLanguage) -> String {
    match id {
        "silownia" => tr_lang(
            language,
            "Dziennik treningów, katalog ćwiczeń i rekordy",
            "Workout log, exercise catalog, and personal records",
            "Trainingslogbuch, Übungskatalog und Bestleistungen",
        ),
        "asystent" => tr_lang(
            language,
            "Asystent AI pracujący w kontekście bieżącej strony",
            "Context-aware AI assistant for the active page",
            "Kontextbezogener KI-Assistent für die aktive Seite",
        ),
        "nawyki" => tr_lang(
            language,
            "Śledzenie nawyków w widoku miesięcznym i wpisach dziennych",
            "Monthly habit tracker synced with daily notes",
            "Monatlicher Gewohnheitstracker mit Tagebucheinträgen",
        ),
        "fiszki" => tr_lang(
            language,
            "Powtórki rozłożone w czasie (FSRS-6) dla kart z notatek",
            "Spaced repetition flashcards (FSRS-6) from notes",
            "Spaced-Repetition-Lernkarten (FSRS-6) aus Notizen",
        ),
        _ => tr_lang(
            language,
            "Wbudowane rozszerzenie Brulionu",
            "Built-in Brulion extension",
            "Eingebaute Brulion-Erweiterung",
        ),
    }
}

fn builtin_commands(id: &str, language: UiLanguage) -> Vec<ExtensionCommandRef> {
    match id {
        "silownia" => vec![
            ExtensionCommandRef {
                id: "log-workout".to_string(),
                title: tr_lang(
                    language,
                    "Zapisz trening",
                    "Log workout",
                    "Training erfassen",
                ),
                description: Some(tr_lang(
                    language,
                    "Dodaj wpis treningowy do dzisiejszego dziennika",
                    "Append a workout entry to today's journal",
                    "Trainingseintrag im heutigen Tagebuch hinzufügen",
                )),
            },
            ExtensionCommandRef {
                id: "records".to_string(),
                title: tr_lang(
                    language,
                    "Pokaż rekordy",
                    "Show personal records",
                    "Bestleistungen anzeigen",
                ),
                description: None,
            },
        ],
        "asystent" => vec![
            ExtensionCommandRef {
                id: "summarize-page".to_string(),
                title: tr_lang(
                    language,
                    "Podsumuj stronę",
                    "Summarize page",
                    "Seite zusammenfassen",
                ),
                description: Some(tr_lang(
                    language,
                    "Utwórz zwięzłe podsumowanie bieżącej notatki",
                    "Generate a concise summary of the current note",
                    "Kurze Zusammenfassung der aktuellen Notiz erstellen",
                )),
            },
            ExtensionCommandRef {
                id: "extract-tasks".to_string(),
                title: tr_lang(
                    language,
                    "Wyodrębnij zadania",
                    "Extract tasks",
                    "Aufgaben extrahieren",
                ),
                description: None,
            },
        ],
        "nawyki" => vec![
            ExtensionCommandRef {
                id: "check-today".to_string(),
                title: tr_lang(
                    language,
                    "Odhacz nawyki na dziś",
                    "Check today's habits",
                    "Heutige Gewohnheiten abhaken",
                ),
                description: None,
            },
            ExtensionCommandRef {
                id: "month-overview".to_string(),
                title: tr_lang(
                    language,
                    "Widok miesiąca",
                    "Monthly overview",
                    "Monatsübersicht",
                ),
                description: None,
            },
        ],
        "fiszki" => vec![
            ExtensionCommandRef {
                id: "review-due".to_string(),
                title: tr_lang(
                    language,
                    "Powtórz zaległe fiszki",
                    "Review due cards",
                    "Fällige Karten wiederholen",
                ),
                description: None,
            },
            ExtensionCommandRef {
                id: "deck-stats".to_string(),
                title: tr_lang(
                    language,
                    "Statystyki talii",
                    "Deck statistics",
                    "Stapelstatistiken",
                ),
                description: None,
            },
        ],
        _ => Vec::new(),
    }
}

fn unique_backup_name(
    fs: &dyn VaultFs,
    folder: &str,
    vault_name: &str,
    now_local: DateTime,
) -> (String, DateTime) {
    let mut time = now_local;
    for _ in 0..3600 {
        let candidate = backup_file_name(vault_name, time);
        if fs.metadata(&join_abs(folder, &candidate)).is_none() {
            return (candidate, time);
        }
        match time.checked_add(jiff::SignedDuration::from_secs(1)) {
            Ok(next) => time = next,
            Err(_) => break,
        }
    }
    (backup_file_name(vault_name, time), time)
}

fn join_abs(folder: &str, name: &str) -> String {
    let clean = folder.trim_end_matches('/');
    if clean.is_empty() {
        format!("/{name}")
    } else {
        format!("{clean}/{name}")
    }
}

fn format_civil_timestamp(dt: DateTime) -> String {
    format!(
        "{} {}:{:02}",
        iso_date(dt.date()),
        clock_time(dt.time()),
        dt.second()
    )
}

fn vec_str(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

fn tr_lang(language: UiLanguage, pl: &str, en: &str, de: &str) -> String {
    match language {
        UiLanguage::Pl => pl,
        UiLanguage::En => en,
        UiLanguage::De => de,
    }
    .to_string()
}

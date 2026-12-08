//! Secondary domain views and integrations: full-text search, tags, graph layout, command palette,
//! extensions catalog, VaultFs-backed ZIP backups, and IO importer/exporter formats & plans.

use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::io::{Cursor, Write};

use brulion_backup::backup::manifest_of_tail;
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
use brulion_text::fold_key;
use brulion_util::paths;
use brulion_vault::{Vault, VaultFs};
use brulion_wasm_plugins::{
    WasmPayloadSource, inspect_wasm_manifest, is_wasm_plugin_page, read_wasm_plugin_page,
};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::protocol::{
    AppSettingsSnapshot, BackupEntry, BackupsCreateResult, BackupsListResult, CommandEntry,
    CommandGroup, CommandsListResult, ExtensionCommandRef, ExtensionSummary, ExtensionsListResult,
    GraphDataResult, GraphEdge, GraphNode, IoExportPlanParams, IoExportPlanResult, IoFormatEntry,
    IoFormatsResult, OutlineStyle, RpcError, SearchQueryParams, SearchQueryResult, SearchResult,
    SearchResultKind, TagEntry, TagsListResult, UiLanguage,
};
use crate::vault_ops::folder_meta_for_path;

/// Max single file read when archiving a backup through [`VaultFs`] (64 MiB).
const MAX_BACKUP_FILE_READ: u64 = 64 * 1024 * 1024;
/// Max bytes read when scanning an existing backup archive's ZIP manifest comment (16 MiB).
const MAX_MANIFEST_READ: u64 = 16 * 1024 * 1024;

// ---- Search -------------------------------------------------------------------------------------

/// Execute real BM25+ / prefix / fuzzy full-text search via `VaultIndex::search`.
pub fn build_search_query(
    vault: &Vault,
    index: &VaultIndex,
    params: &SearchQueryParams,
    language: UiLanguage,
) -> SearchQueryResult {
    let trimmed = params.query.trim();
    if trimmed.is_empty() {
        return SearchQueryResult {
            query: params.query.clone(),
            total: 0,
            results: Vec::new(),
        };
    }

    let limit = params.limit.unwrap_or(25).max(1);
    let hits = index.search(trimmed, limit);
    let query_terms: Vec<String> = trimmed.split_whitespace().map(str::to_owned).collect();
    let folded_terms: Vec<String> = query_terms
        .iter()
        .map(String::as_str)
        .map(fold_key)
        .collect();
    let config = vault.config();

    let mut results = Vec::with_capacity(hits.len());
    for hit in hits {
        let path = hit.path.as_ref();
        let note = index.note(path);
        let (_, folder_name, _) = folder_meta_for_path(path, config, language);
        let is_journal = note.is_some_and(|n| n.journal_date.is_some());

        let matched_block_is_task = hit.line.is_some_and(|line| {
            note.is_some_and(|n| {
                n.blocks
                    .iter()
                    .any(|b| b.line <= line && line <= b.own_end_line && b.task.is_some())
            })
        });

        let kind = if is_journal {
            SearchResultKind::Journal
        } else if matched_block_is_task {
            SearchResultKind::Task
        } else if hit.line.is_some() {
            SearchResultKind::Block
        } else {
            SearchResultKind::Page
        };

        let matching_blocks = note.map_or(0, |n| {
            n.blocks
                .iter()
                .filter(|b| {
                    let folded = fold_key(b.text.as_str());
                    folded_terms
                        .iter()
                        .any(|t| !t.is_empty() && folded.contains(t.as_str()))
                })
                .count()
        });

        let snippet = if hit.excerpt.trim().is_empty() {
            hit.title.clone()
        } else {
            hit.excerpt
        };

        results.push(SearchResult {
            id: format!("sr-{path}"),
            page_id: path.to_string(),
            page_title: hit.title,
            folder_name,
            kind,
            snippet,
            matched_terms: query_terms.clone(),
            tags: note.map(|n| n.tags.clone()).unwrap_or_default(),
            extra_matches: matching_blocks.saturating_sub(1),
        });
    }

    let total = results.len();
    SearchQueryResult {
        query: params.query.clone(),
        total,
        results,
    }
}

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

// ---- Graph --------------------------------------------------------------------------------------

/// Build the note link graph (`graph.data`) from `VaultIndex::graph(false, false)` with
/// deterministic radial layout coordinates centered on `center_page_id` (or today's journal).
pub fn build_graph_data(
    index: &VaultIndex,
    center_page_id: Option<&str>,
    today: Date,
) -> GraphDataResult {
    let raw = index.graph(false, false);
    let edges: Vec<GraphEdge> = raw
        .edges
        .into_iter()
        .map(|e| GraphEdge {
            source: e.source,
            target: e.target,
        })
        .collect();

    let center_id: Option<String> = center_page_id
        .map(paths::normalize)
        .filter(|id| !id.is_empty() && raw.nodes.iter().any(|n| n.id == *id))
        .or_else(|| {
            raw.nodes
                .iter()
                .find(|n| {
                    index
                        .note(&n.id)
                        .is_some_and(|note| note.journal_date == Some(today))
                })
                .map(|n| n.id.clone())
        })
        .or_else(|| {
            raw.nodes
                .iter()
                .max_by_key(|n| n.degree)
                .map(|n| n.id.clone())
        });

    let outer_count = raw
        .nodes
        .iter()
        .filter(|n| center_id.as_deref() != Some(n.id.as_str()))
        .count()
        .max(1);

    let mut outer_idx = 0usize;
    let mut nodes = Vec::with_capacity(raw.nodes.len());
    for node in raw.nodes {
        let note = index.note(&node.id);
        let is_journal = note.is_some_and(|n| n.journal_date.is_some());
        let is_today = note.is_some_and(|n| n.journal_date == Some(today));
        let (x, y) = if center_id.as_deref() == Some(node.id.as_str()) {
            (220.0, 160.0)
        } else {
            let ring = outer_idx / 12;
            let radius = 120.0 + (ring as f64) * 72.0;
            let angle = (outer_idx as f64 / outer_count as f64) * PI * 2.0 - PI / 2.0;
            outer_idx += 1;
            (
                (220.0 + angle.cos() * radius).round(),
                (160.0 + angle.sin() * radius).round(),
            )
        };
        nodes.push(GraphNode {
            id: node.id,
            title: node.title,
            is_today: is_today.then_some(true),
            is_journal: is_journal.then_some(true),
            connections: node.degree,
            x,
            y,
        });
    }

    GraphDataResult { nodes, edges }
}

// ---- Command Palette ----------------------------------------------------------------------------

/// Build the localized command palette registry filtered by optional `query`.
pub fn build_commands_list(
    settings: &AppSettingsSnapshot,
    query: Option<&str>,
    recent_ids: &[String],
    in_docs: bool,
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
            shortcut: Some("Ctrl+T".to_string()),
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

/// Build the list of built-in Luau extensions (from `brulion-extensions::builtin`) plus any
/// user extension pages discovered in the currently open `VaultIndex`.
pub fn build_extensions_list(
    index: Option<&VaultIndex>,
    enabled_map: &HashMap<String, bool>,
    language: UiLanguage,
) -> ExtensionsListResult {
    let mut extensions = Vec::new();
    let mut seen = HashSet::new();

    for builtin in builtin_extensions() {
        let id = builtin.extension.id;
        seen.insert(id.clone());
        let name = match language {
            UiLanguage::Pl => builtin.title_pl.to_string(),
            UiLanguage::En => builtin.title_en.to_string(),
            UiLanguage::De => match id.as_str() {
                "silownia" => "Training".to_string(),
                "asystent" => "KI-Assistent".to_string(),
                "nawyki" => "Gewohnheiten".to_string(),
                "fiszki" => "Lernkarten".to_string(),
                _ => builtin.title_en.to_string(),
            },
        };
        let description = builtin_description(&id, language);
        let commands = builtin_commands(&id, language);
        let enabled = enabled_map.get(&id).copied().unwrap_or(true);
        extensions.push(ExtensionSummary {
            id,
            name,
            description,
            enabled,
            built_in: true,
            trusted: true,
            commands,
        });
    }

    // Surface notebook-defined extension pages and special-folder WASM plugin notes
    // (`Plugins/` / `Wtyczki/` / `Erweiterungen/`).
    if let Some(idx) = index {
        for path in idx.paths().iter() {
            let Some(note) = idx.note(path) else {
                continue;
            };
            let content_arc = idx.content(path);
            let content = content_arc.as_deref().unwrap_or("");
            if is_wasm_plugin_page(path, note, content) {
                let wp = read_wasm_plugin_page(path, note, content);
                let id = format!("wasm:{}", path.as_ref());
                if !seen.insert(id.clone()) {
                    continue;
                }
                let enabled = enabled_map.get(&id).copied().unwrap_or(false);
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
                let lang_code = match language {
                    UiLanguage::Pl => "pl",
                    UiLanguage::En => "en",
                    UiLanguage::De => "de",
                };
                let commands = match &wp.payload {
                    WasmPayloadSource::Embedded { bytes, .. } => {
                        inspect_wasm_manifest(&wp.id, bytes, lang_code)
                            .map(|summary| {
                                summary
                                    .commands
                                    .into_iter()
                                    .map(|c| ExtensionCommandRef {
                                        id: c.name.clone(),
                                        title: if c.label.is_empty() { c.name } else { c.label },
                                        description: None,
                                    })
                                    .collect()
                            })
                            .unwrap_or_default()
                    }
                    WasmPayloadSource::CompanionFile(_) | WasmPayloadSource::Missing => Vec::new(),
                };
                extensions.push(ExtensionSummary {
                    id,
                    name: wp.title,
                    description,
                    enabled,
                    built_in: false,
                    trusted: false,
                    commands,
                });
                continue;
            }
            let is_ext_tag = note
                .tags
                .iter()
                .any(|t| t == "extension" || t == "rozszerzenie");
            let has_luau = note
                .blocks
                .iter()
                .any(|b| b.kind == BlockKind::Code && b.lang.eq_ignore_ascii_case("luau"));
            if !is_ext_tag || !has_luau {
                continue;
            }
            let id = format!("page:{}", path.as_ref());
            if !seen.insert(id.clone()) {
                continue;
            }
            let enabled = enabled_map.get(&id).copied().unwrap_or(false);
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
                trusted: false,
                commands: Vec::new(),
            });
        }
    }

    ExtensionsListResult { extensions }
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

/// List Brulion ZIP backups in `folder` through `VaultFs` (compatible with `MemFs`, `StdFs`, and
/// WASM), reading real ZIP manifests via `brulion_backup::backup::manifest_of_tail`.
pub fn list_vault_backups(fs: &dyn VaultFs, folder: &str, vault_name: &str) -> BackupsListResult {
    let mut entries: Vec<(DateTime, BackupEntry)> = Vec::new();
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
            ));
        }
    }

    // Newest first, breaking ties by filename.
    entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));

    BackupsListResult {
        enabled: true,
        folder: folder.to_string(),
        keep: DEFAULT_KEEP,
        backups: entries.into_iter().map(|(_, entry)| entry).collect(),
    }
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
    let sources = collect_sources(vault);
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

/*
 * Brulion Linux GTK4 / Libadwaita Native Shell — C11 Controller Implementation
 */

#if !defined(_POSIX_C_SOURCE) && !defined(_WIN32)
#define _POSIX_C_SOURCE 200809L
#endif

#include "brulion_gtk_controller.h"

#include <dlfcn.h>
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

/* Initial RPC output capacity (64 KiB) avoids double-invoking mutating RPCs on typical replies,
 * while still supporting exact two-phase reallocation on BRULION_BLOOD_STATUS_BUFFER_TOO_SMALL. */
#define BRULION_RPC_INITIAL_CAP ((size_t)65536u)
#define BRULION_RPC_MAX_CAP ((size_t)(32u * 1024u * 1024u))
#define BRULION_TWO_PHASE_MAX_ATTEMPTS 4u
#define BRULION_RUST_FFI_EXPECTED_ABI_VERSION 1u

/* Exact C11 mirror of `contracts/brulion_ffi.h` types for dynamic `dlopen`/`dlsym` loading. */
typedef struct BrulionRustBytes {
    uint8_t *ptr;
    size_t len;
    size_t cap;
} BrulionRustBytes;

typedef struct BrulionRustSession BrulionRustSession;

typedef uint32_t (*BrulionRustAbiVersionFn)(void);
typedef void (*BrulionRustBytesFreeFn)(BrulionRustBytes bytes);
typedef uint32_t (*BrulionRustSessionNewFn)(
    const uint8_t *config_dir_ptr,
    size_t config_dir_len,
    const uint8_t *data_dir_ptr,
    size_t data_dir_len,
    uint32_t platform,
    BrulionRustSession **out_session
);
typedef uint32_t (*BrulionRustSessionNewMemoryFn)(
    uint32_t platform,
    BrulionRustSession **out_session
);
typedef void (*BrulionRustSessionFreeFn)(BrulionRustSession *session);
typedef uint32_t (*BrulionRustSessionRpcCallFn)(
    BrulionRustSession *session,
    const uint8_t *method_ptr,
    size_t method_len,
    const uint8_t *params_json_ptr,
    size_t params_json_len,
    BrulionRustBytes *out_response_json
);
typedef uint32_t (*BrulionRustSessionHostEffectFn)(
    BrulionRustSession *session,
    const uint8_t *effect_kind_ptr,
    size_t effect_kind_len,
    const uint8_t *payload_json_ptr,
    size_t payload_json_len,
    BrulionRustBytes *out_response_json
);

typedef struct BrulionRustFfiState {
    void *dl_handle;
    BrulionRustSession *session;
    BrulionRustAbiVersionFn abi_version;
    BrulionRustBytesFreeFn bytes_free;
    BrulionRustSessionNewFn session_new;
    BrulionRustSessionNewMemoryFn session_new_memory;
    BrulionRustSessionFreeFn session_free;
    BrulionRustSessionRpcCallFn session_rpc_call;
    BrulionRustSessionHostEffectFn session_host_effect;
} BrulionRustFfiState;

/* Canonical 21 `DestinationKind` descriptors matching `web/src/rpc/protocol.generated.ts`. */
static const BrulionDestinationSpec kDestinations[BRULION_DESTINATION_COUNT] = {
    {
        "journal", "x-office-calendar-symbolic", "nav.journal", "journal.dayPage",
        "Journal", "Dziennik", "Tagebuch",
        "Open Journal view", "Otwórz widok Dziennik", "Tagebuch öffnen"
    },
    {
        "calendar", "office-calendar-symbolic", "nav.calendar", "calendar.range",
        "Calendar", "Kalendarz", "Kalender",
        "Open Calendar view", "Otwórz widok Kalendarz", "Kalender öffnen"
    },
    {
        "tasks", "checkbox-checked-symbolic", "nav.tasks", "tasks.list",
        "Tasks", "Zadania", "Aufgaben",
        "Open Tasks view", "Otwórz widok Zadania", "Aufgaben öffnen"
    },
    {
        "flashcards", "view-paged-symbolic", "nav.flashcards", "flashcards.due",
        "Flashcards", "Fiszki", "Lernkarten",
        "Open Flashcards view", "Otwórz widok Fiszki", "Lernkarten öffnen"
    },
    {
        "habits", "starred-symbolic", "nav.habits", "habits.summary",
        "Habits", "Nawyki", "Gewohnheiten",
        "Open Habits view", "Otwórz widok Nawyki", "Gewohnheiten öffnen"
    },
    {
        "gym", "media-playback-start-symbolic", "nav.gym", "gym.summary",
        "Gym", "Siłownia", "Training",
        "Open Gym workout view", "Otwórz widok Siłownia", "Training öffnen"
    },
    {
        "canvas", "applications-graphics-symbolic", "nav.canvas", "canvas.list",
        "Canvas", "Tablica", "Leinwand",
        "Open Canvas board view", "Otwórz widok Tablica", "Leinwand öffnen"
    },
    {
        "bases", "view-grid-symbolic", "nav.bases", "bases.list",
        "Bases", "Bazy", "Datenbanken",
        "Open Bases table view", "Otwórz widok Bazy", "Datenbanken öffnen"
    },
    {
        "allPages", "view-list-symbolic", "nav.all_pages", "pages.listMeta",
        "All pages", "Wszystkie strony", "Alle Seiten",
        "Open All pages directory", "Otwórz listę wszystkich stron", "Alle Seiten öffnen"
    },
    {
        "tags", "tag-symbolic", "nav.tags", "tags.list",
        "Tags", "Tagi", "Schlagwörter",
        "Open Tags index view", "Otwórz indeks tagów", "Schlagwörter öffnen"
    },
    {
        "graph", "network-workgroup-symbolic", "nav.graph", "graph.data",
        "Graph", "Graf", "Graph",
        "Open link Graph view", "Otwórz widok grafu powiązań", "Graph öffnen"
    },
    {
        "search", "system-search-symbolic", "nav.search", "search.query",
        "Search", "Szukaj", "Suche",
        "Open Search view", "Otwórz wyszukiwanie", "Suche öffnen"
    },
    {
        "attachments", "mail-attachment-symbolic", "nav.attachments", "attachments.list",
        "Attachments", "Załączniki", "Anhänge",
        "Open Attachments view", "Otwórz widok załączników", "Anhänge öffnen"
    },
    {
        "agents", "avatar-default-symbolic", "nav.agents", "agents.list",
        "Agents", "Agenci", "Agenten",
        "Open AI Agents view", "Otwórz widok agentów AI", "Agenten öffnen"
    },
    {
        "projects", "utilities-terminal-symbolic", "nav.projects", "projects.list",
        "Projects", "Projekty", "Projekte",
        "Open Code Projects view", "Otwórz widok projektów", "Projekte öffnen"
    },
    {
        "extensions", "application-x-addon-symbolic", "nav.extensions", "extensions.list",
        "Extensions", "Rozszerzenia", "Erweiterungen",
        "Open Extensions manager", "Otwórz menedżer rozszerzeń", "Erweiterungen öffnen"
    },
    {
        "extension", "applications-engineering-symbolic", "nav.extension", "extensions.contributions",
        "Extension view", "Widok rozszerzenia", "Erweiterungsansicht",
        "Open active Extension sandbox view", "Otwórz aktywny widok rozszerzenia", "Erweiterungsansicht öffnen"
    },
    {
        "settings", "emblem-system-symbolic", "nav.settings", "settings.get",
        "Settings", "Ustawienia", "Einstellungen",
        "Open Settings view", "Otwórz ustawienia", "Einstellungen öffnen"
    },
    {
        "page", "document-edit-symbolic", "nav.page", "tree.list",
        "Page editor", "Edytor strony", "Seiteneditor",
        "Open Markdown Page editor", "Otwórz edytor strony Markdown", "Seiteneditor öffnen"
    },
    {
        "pdf", "application-pdf-symbolic", "nav.pdf", "attachments.list",
        "PDF viewer", "Przeglądarka PDF", "PDF-Ansicht",
        "Open PDF viewer", "Otwórz przeglądarkę PDF", "PDF-Ansicht öffnen"
    },
    {
        "webViewer", "web-browser-symbolic", "nav.web_viewer", "bookmarks.list",
        "Web viewer", "Przeglądarka WWW", "Webansicht",
        "Open Web viewer", "Otwórz przeglądarkę WWW", "Webansicht öffnen"
    },
};

/* Canonical 6 auxiliary views / dialogs. */
static const BrulionAuxViewSpec kAuxViews[BRULION_AUX_VIEW_COUNT] = {
    {
        "StartView", "folder-open-symbolic",
        "Start", "Start", "Start",
        "Open Start vault picker dialog", "Otwórz okno wyboru skarbca", "Startdialog öffnen"
    },
    {
        "IntroView", "dialog-information-symbolic",
        "Intro", "Wprowadzenie", "Einführung",
        "Open Intro onboarding guide", "Otwórz przewodnik wprowadzający", "Einführung öffnen"
    },
    {
        "DrawingBoard", "input-tablet-symbolic",
        "Drawing board", "Tablica rysunkowa", "Zeichenfläche",
        "Open Cairo Drawing board", "Otwórz tablicę rysunkową Cairo", "Zeichenfläche öffnen"
    },
    {
        "ScanView", "camera-photo-symbolic",
        "Scan & QR", "Skan i QR", "Scan & QR",
        "Open QR and Scan dialog", "Otwórz okno skanowania i kodów QR", "Scan- und QR-Dialog öffnen"
    },
    {
        "BackupsView", "drive-harddisk-symbolic",
        "Backups", "Kopie zapasowe", "Sicherungen",
        "Open Backups manager dialog", "Otwórz menedżer kopii zapasowych", "Sicherungen öffnen"
    },
    {
        "LogsView", "utilities-system-monitor-symbolic",
        "Logs", "Dziennik zdarzeń", "Protokolle",
        "Open diagnostic Logs dialog", "Otwórz okno logów diagnostycznych", "Protokolle öffnen"
    },
};

/* Canonical 20 `SettingsSectionId` sections matching `web/src/store/appStore.ts`. */
static const BrulionSettingsSectionSpec kSettingsSections[BRULION_SETTINGS_SECTION_COUNT] = {
    {
        "appearance", "preferences-desktop-appearance-symbolic",
        "Appearance", "Wygląd", "Erscheinungsbild",
        "Nocny 2 / Papier 2 surface tokens and theme polarity.",
        "Motywy Nocny 2 / Papier 2 oraz kontrast interfejsu.",
        "Nocny 2 / Papier 2 Oberflächenfarben und Theme-Umschaltung.",
        NULL, false
    },
    {
        "editor", "document-edit-symbolic",
        "Editor", "Edytor", "Editor",
        "Outliner, source editing, Vim mode and Markdown rules.",
        "Tryb konspektu, źródła, Vim i reguły Markdown.",
        "Gliederungsmodus, Quelltext, Vim-Modus und Markdown-Regeln.",
        NULL, false
    },
    {
        "layout", "view-app-grid-symbolic",
        "Layout", "Układ", "Layout",
        "Navigation rail, sidebar, inspector pane and Focus Mode.",
        "Pasek boczny, drzewo stron, inspektor i tryb skupienia.",
        "Navigationsleiste, Seitenbaum, Inspektor und Fokusmodus.",
        NULL, false
    },
    {
        "shortcuts", "preferences-desktop-keyboard-shortcuts-symbolic",
        "Shortcuts", "Skróty", "Tastenkürzel",
        "Ctrl+K palette, Ctrl+N note, Ctrl+S save, Ctrl+Shift+F search, F11 Focus Mode.",
        "Paleta Ctrl+K, Ctrl+N nowa notatka, Ctrl+S zapis, Ctrl+Shift+F szukaj, F11 skupienie.",
        "Ctrl+K Palette, Ctrl+N neu, Ctrl+S speichern, Ctrl+Shift+F Suche, F11 Fokus.",
        NULL, false
    },
    {
        "language", "preferences-desktop-locale-symbolic",
        "Language", "Język", "Sprache",
        "UI language (EN / PL / DE) powered by Blood CLDR pluralization.",
        "Język interfejsu (EN / PL / DE) z polskimi formami mnogimi CLDR.",
        "Sprache der Oberfläche (EN / PL / DE) mit CLDR-Pluralformen.",
        NULL, false
    },
    {
        "vault", "folder-documents-symbolic",
        "Vault", "Skarbiec", "Tresor",
        "Active notebook directory, tree index and persistence revision.",
        "Aktywny katalog notatnika, indeks drzewa i rewizja zapisu.",
        "Aktives Notizbuchverzeichnis, Index und Speicherrevision.",
        "default_vault_dir", false
    },
    {
        "sync", "emblem-synchronizing-symbolic",
        "Sync", "Synchronizacja", "Synchronisation",
        "Syncthing / Nextcloud / WebDAV configuration; TLS transport fails closed without host adapter.",
        "Konfiguracja Syncthing / Nextcloud / WebDAV; transport TLS wymaga adaptera hosta.",
        "Syncthing / Nextcloud / WebDAV; TLS erfordert einen Host-Adapter.",
        "sync_test_connection", false
    },
    {
        "ai", "starred-symbolic",
        "AI", "AI", "KI",
        "Local/remote model config; inference runtime fails closed until attached.",
        "Konfiguracja modeli lokalnych/zdalnych; środowisko uruchomieniowe wymaga hosta.",
        "Lokale/entfernte Modelle; Laufzeit erfordert einen Host-Adapter.",
        "ai_test_connection", false
    },
    {
        "media", "audio-x-generic-symbolic",
        "Media", "Media", "Medien",
        "Audio transcription and image codecs delegate to host runtimes.",
        "Transkrypcja audio i kodeki obrazów wymagają runtime hosta.",
        "Audiotranskription und Bildcodecs erfordern Host-Laufzeiten.",
        "ai_local_stop_server", false
    },
    {
        "security", "channel-secure-symbolic",
        "Security", "Bezpieczeństwo", "Sicherheit",
        "E2EE and App Lock RPCs fail closed with delegate_rust_ffi until linked to audited Rust FFI.",
        "RPC szyfrowania E2EE i blokady fail-closed delegują do audytowanego Rust FFI (delegate_rust_ffi).",
        "E2EE- und Sperr-RPCs delegieren fail-closed an geprüftes Rust FFI (delegate_rust_ffi).",
        NULL, false
    },
    {
        "reminders", "alarm-symbolic",
        "Reminders", "Przypomnienia", "Erinnerungen",
        "Alarm reconciliation and locked-app notification redaction via Blood ui_action.",
        "Synchronizacja alarmów i ukrywanie treści przy blokadzie aplikacji.",
        "Erinnerungsabgleich und Redaktion bei gesperrter App.",
        NULL, false
    },
    {
        "backups", "drive-harddisk-symbolic",
        "Backups", "Kopie zapasowe", "Sicherungen",
        "Scheduled snapshots, manual backup creation and restore management.",
        "Harmonogram kopii, ręczne migawki i przywracanie skarbca.",
        "Geplante Sicherungen, manuelle Snapshots und Wiederherstellung.",
        NULL, false
    },
    {
        "system", "preferences-system-symbolic",
        "System", "System", "System",
        "Linux desktop tray, file watcher and close-to-tray behavior.",
        "Zasobnik systemowy Linux, obserwator plików i zamykanie do zasobnika.",
        "Linux-Systemtray, Dateiüberwachung und Minimieren in den Tray.",
        "watch_start", false
    },
    {
        "about", "help-about-symbolic",
        "About", "O programie", "Über Brulion",
        "Brulion native GTK4 + Libadwaita shell over pure Blood C11 ABI.",
        "Natywna powłoka Brulion GTK4 + Libadwaita na czystym Blood C11 ABI.",
        "Native Brulion GTK4 + Libadwaita Shell über Blood C11 ABI.",
        NULL, false
    },
    {
        "integrations", "network-server-symbolic",
        "Integrations", "Integracje", "Integrationen",
        "GitHub, CalDAV and Web Clipper bridges; remote TLS calls fail closed honestly.",
        "Integracje GitHub, CalDAV i Web Clipper; zdalne wywołania TLS fail-closed.",
        "GitHub, CalDAV und Web Clipper; entfernte TLS-Aufrufe fail-closed.",
        "github_sync_now", false
    },
    {
        "automation", "system-run-symbolic",
        "Automation", "Automatyzacja", "Automatisierung",
        "Schedules, webhooks and automation rules; outbound webhooks require host TLS.",
        "Harmonogramy, webhooki i reguły; wysyłka webhooków wymaga hosta TLS.",
        "Zeitpläne, Webhooks und Regeln; ausgehende Webhooks erfordern Host-TLS.",
        "webhook_test_trigger", false
    },
    {
        "io", "document-save-as-symbolic",
        "Import / Export", "Import / Eksport", "Import / Export",
        "CSV analysis, Markdown/HTML export plans and local imports.",
        "Analiza CSV, plany eksportu Markdown/HTML i import lokalny.",
        "CSV-Analyse, Markdown/HTML-Exporte und lokale Importe.",
        NULL, false
    },
    {
        "publish", "globe-symbolic",
        "Publish", "Publikowanie", "Veröffentlichen",
        "Static folder publish works locally; remote publish targets require host TLS.",
        "Publikacja do katalogu działa lokalnie; zdalne cele wymagają hosta TLS.",
        "Lokale Ordnerveröffentlichung funktioniert; Remote-Ziele erfordern Host-TLS.",
        "publish_run_target", false
    },
    {
        "extensions", "application-x-addon-symbolic",
        "Extensions", "Rozszerzenia", "Erweiterungen",
        "Built-in extension metadata, approvals and sandboxed script runtime status.",
        "Metadane rozszerzeń, zatwierdzenia wersji i status piaskownicy.",
        "Erweiterungs-Metadaten, Freigaben und Sandbox-Laufzeitstatus.",
        NULL, false
    },
    {
        "android", "phone-symbolic",
        "Android", "Android", "Android",
        "Android-only controls (exact alarms, SAF, ShareActivity, widgets) are unavailable on Linux GTK4.",
        "Opcje wyłącznie dla Androida (alarmy dokładne, SAF, ShareActivity, widżety) są niedostępne na Linux GTK4.",
        "Android-spezifische Optionen (exakte Wecker, SAF, ShareActivity, Widgets) sind unter Linux GTK4 nicht verfügbar.",
        NULL, true
    },
};

static const char *const kFailClosedCodes[] = {
    "delegate_rust_ffi",
    "host_tls_required",
    "host_runtime_required",
    "host_sandbox_vm_required",
    "host_pty_required",
    "host_stt_runtime_required",
    "host_process_runtime_required",
    "host_pdf_codec_required",
    "host_image_codec_required",
    "host_os_adapter_required",
    "host_llm_provider_required",
    "host_crypto_required",
};

void brulion_rpc_result_init(BrulionRpcResult *res) {
    if (res == NULL) {
        return;
    }
    res->status = BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    res->json = NULL;
    res->len = 0u;
    res->is_rpc_error = false;
}

void brulion_rpc_result_free(BrulionRpcResult *res) {
    if (res == NULL) {
        return;
    }
    free(res->json);
    res->json = NULL;
    res->len = 0u;
    res->status = BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    res->is_rpc_error = false;
}

static void copy_cstr_bounded(char *dst, size_t dst_cap, const char *src) {
    if (dst == NULL || dst_cap == 0u) {
        return;
    }
    if (src == NULL) {
        dst[0] = '\0';
        return;
    }
    size_t n = strlen(src);
    if (n >= dst_cap) {
        n = dst_cap - 1u;
    }
    memcpy(dst, src, n);
    dst[n] = '\0';
}

const BrulionDestinationSpec *brulion_gtk_destinations(size_t *out_count) {
    if (out_count != NULL) {
        *out_count = BRULION_DESTINATION_COUNT;
    }
    return kDestinations;
}

const BrulionDestinationSpec *brulion_gtk_find_destination(const char *id) {
    if (id == NULL) {
        return NULL;
    }
    for (size_t i = 0u; i < BRULION_DESTINATION_COUNT; ++i) {
        if (strcmp(kDestinations[i].id, id) == 0) {
            return &kDestinations[i];
        }
    }
    return NULL;
}

const BrulionAuxViewSpec *brulion_gtk_aux_views(size_t *out_count) {
    if (out_count != NULL) {
        *out_count = BRULION_AUX_VIEW_COUNT;
    }
    return kAuxViews;
}

const BrulionAuxViewSpec *brulion_gtk_find_aux_view(const char *id) {
    if (id == NULL) {
        return NULL;
    }
    for (size_t i = 0u; i < BRULION_AUX_VIEW_COUNT; ++i) {
        if (strcmp(kAuxViews[i].id, id) == 0) {
            return &kAuxViews[i];
        }
    }
    return NULL;
}

const BrulionSettingsSectionSpec *brulion_gtk_settings_sections(size_t *out_count) {
    if (out_count != NULL) {
        *out_count = BRULION_SETTINGS_SECTION_COUNT;
    }
    return kSettingsSections;
}

const BrulionSettingsSectionSpec *brulion_gtk_find_settings_section(const char *id) {
    if (id == NULL) {
        return NULL;
    }
    for (size_t i = 0u; i < BRULION_SETTINGS_SECTION_COUNT; ++i) {
        if (strcmp(kSettingsSections[i].id, id) == 0) {
            return &kSettingsSections[i];
        }
    }
    return NULL;
}

const char *brulion_gtk_ui_text(
    const char *locale,
    const char *en,
    const char *pl,
    const char *de
) {
    if (locale != NULL) {
        if (strncmp(locale, "pl", 2u) == 0 && pl != NULL) {
            return pl;
        }
        if (strncmp(locale, "de", 2u) == 0 && de != NULL) {
            return de;
        }
    }
    return en != NULL ? en : "";
}

const char *brulion_gtk_destination_label(const BrulionDestinationSpec *spec, const char *locale) {
    if (spec == NULL) {
        return "";
    }
    return brulion_gtk_ui_text(locale, spec->label_en, spec->label_pl, spec->label_de);
}

const char *brulion_gtk_destination_a11y(const BrulionDestinationSpec *spec, const char *locale) {
    if (spec == NULL) {
        return "";
    }
    return brulion_gtk_ui_text(locale, spec->a11y_en, spec->a11y_pl, spec->a11y_de);
}

const char *brulion_gtk_aux_view_label(const BrulionAuxViewSpec *spec, const char *locale) {
    if (spec == NULL) {
        return "";
    }
    return brulion_gtk_ui_text(locale, spec->label_en, spec->label_pl, spec->label_de);
}

const char *brulion_gtk_aux_view_a11y(const BrulionAuxViewSpec *spec, const char *locale) {
    if (spec == NULL) {
        return "";
    }
    return brulion_gtk_ui_text(locale, spec->a11y_en, spec->a11y_pl, spec->a11y_de);
}

const char *brulion_gtk_settings_label(const BrulionSettingsSectionSpec *spec, const char *locale) {
    if (spec == NULL) {
        return "";
    }
    return brulion_gtk_ui_text(locale, spec->label_en, spec->label_pl, spec->label_de);
}

const char *brulion_gtk_settings_desc(const BrulionSettingsSectionSpec *spec, const char *locale) {
    if (spec == NULL) {
        return "";
    }
    return brulion_gtk_ui_text(locale, spec->desc_en, spec->desc_pl, spec->desc_de);
}

char *brulion_gtk_json_escape(const char *src) {
    if (src == NULL) {
        char *empty = (char *)malloc(1u);
        if (empty != NULL) {
            empty[0] = '\0';
        }
        return empty;
    }

    size_t in_len = strlen(src);
    size_t out_cap = in_len + 16u;
    if (out_cap < in_len) {
        return NULL;
    }
    char *out = (char *)malloc(out_cap);
    if (out == NULL) {
        return NULL;
    }

    size_t pos = 0u;
    for (size_t i = 0u; i < in_len; ++i) {
        unsigned char c = (unsigned char)src[i];
        /* Worst-case expansion is 6 bytes ("\u00XX") plus NUL terminator. */
        if (pos + 8u >= out_cap) {
            size_t next_cap = out_cap * 2u;
            if (next_cap <= out_cap) {
                free(out);
                return NULL;
            }
            char *grown = (char *)realloc(out, next_cap);
            if (grown == NULL) {
                free(out);
                return NULL;
            }
            out = grown;
            out_cap = next_cap;
        }

        switch (c) {
            case '"':
                out[pos++] = '\\';
                out[pos++] = '"';
                break;
            case '\\':
                out[pos++] = '\\';
                out[pos++] = '\\';
                break;
            case '\b':
                out[pos++] = '\\';
                out[pos++] = 'b';
                break;
            case '\f':
                out[pos++] = '\\';
                out[pos++] = 'f';
                break;
            case '\n':
                out[pos++] = '\\';
                out[pos++] = 'n';
                break;
            case '\r':
                out[pos++] = '\\';
                out[pos++] = 'r';
                break;
            case '\t':
                out[pos++] = '\\';
                out[pos++] = 't';
                break;
            default:
                if (c < 0x20u) {
                    int written = snprintf(out + pos, out_cap - pos, "\\u%04x", (unsigned int)c);
                    if (written < 0) {
                        free(out);
                        return NULL;
                    }
                    pos += (size_t)written;
                } else {
                    out[pos++] = (char)c;
                }
                break;
        }
    }

    out[pos] = '\0';
    return out;
}

static int hex_digit(char c) {
    if (c >= '0' && c <= '9') {
        return c - '0';
    }
    if (c >= 'a' && c <= 'f') {
        return 10 + (c - 'a');
    }
    if (c >= 'A' && c <= 'F') {
        return 10 + (c - 'A');
    }
    return -1;
}

static size_t encode_utf8(uint32_t cp, char *dst, size_t avail) {
    if (cp <= 0x7fu && avail >= 1u) {
        dst[0] = (char)cp;
        return 1u;
    }
    if (cp <= 0x7ffu && avail >= 2u) {
        dst[0] = (char)(0xc0u | (cp >> 6u));
        dst[1] = (char)(0x80u | (cp & 0x3fu));
        return 2u;
    }
    if (cp <= 0xffffu && avail >= 3u) {
        dst[0] = (char)(0xe0u | (cp >> 12u));
        dst[1] = (char)(0x80u | ((cp >> 6u) & 0x3fu));
        dst[2] = (char)(0x80u | (cp & 0x3fu));
        return 3u;
    }
    if (cp <= 0x10ffffu && avail >= 4u) {
        dst[0] = (char)(0xf0u | (cp >> 18u));
        dst[1] = (char)(0x80u | ((cp >> 12u) & 0x3fu));
        dst[2] = (char)(0x80u | ((cp >> 6u) & 0x3fu));
        dst[3] = (char)(0x80u | (cp & 0x3fu));
        return 4u;
    }
    return 0u;
}

static const char *find_top_level_json_value(const char *json, const char *key, char expected_lead) {
    if (json == NULL || key == NULL || key[0] == '\0') {
        return NULL;
    }
    size_t key_len = strlen(key);
    int depth = 0;
    const char *p = json;
    while (*p != '\0') {
        char c = *p;
        if (c == '{' || c == '[') {
            depth++;
            p++;
            continue;
        }
        if (c == '}' || c == ']') {
            if (depth > 0) {
                depth--;
                if (depth == 0) {
                    return NULL;
                }
            }
            p++;
            continue;
        }
        if (c == '"') {
            const char *start = p + 1;
            p = start;
            while (*p != '\0' && *p != '"') {
                if (*p == '\\' && p[1] != '\0') {
                    p += 2;
                } else {
                    p++;
                }
            }
            if (*p != '"') {
                return NULL;
            }
            size_t tok_len = (size_t)(p - start);
            p++;
            if (depth == 1 && tok_len == key_len && strncmp(start, key, key_len) == 0) {
                const char *colon = p;
                while (*colon == ' ' || *colon == '\t' || *colon == '\n' || *colon == '\r') {
                    colon++;
                }
                if (*colon == ':') {
                    const char *val = colon + 1;
                    while (*val == ' ' || *val == '\t' || *val == '\n' || *val == '\r') {
                        val++;
                    }
                    if (*val == expected_lead) {
                        return val;
                    }
                    return NULL;
                }
            }
            continue;
        }
        p++;
    }
    return NULL;
}

static const char *find_top_level_json_string_value(const char *json, const char *key) {
    return find_top_level_json_value(json, key, '"');
}

static size_t utf8_char_width(unsigned char lead) {
    if (lead < 0x80u) {
        return 1u;
    }
    if ((lead & 0xe0u) == 0xc0u) {
        return 2u;
    }
    if ((lead & 0xf0u) == 0xe0u) {
        return 3u;
    }
    if ((lead & 0xf8u) == 0xf0u) {
        return 4u;
    }
    return 1u;
}

static bool decode_json_string_into(
    const char *quote_start,
    char *out_buf,
    size_t out_cap,
    size_t *out_written
) {
    if (quote_start == NULL || *quote_start != '"' || out_buf == NULL || out_cap == 0u) {
        return false;
    }
    const char *val = quote_start + 1;
    size_t pos = 0u;
    while (*val != '\0' && *val != '"') {
        if (*val == '\\') {
            val++;
            if (*val == '\0') {
                return false;
            }
            if (*val == 'u') {
                if (val[1] && val[2] && val[3] && val[4]) {
                    int d0 = hex_digit(val[1]);
                    int d1 = hex_digit(val[2]);
                    int d2 = hex_digit(val[3]);
                    int d3 = hex_digit(val[4]);
                    if (d0 >= 0 && d1 >= 0 && d2 >= 0 && d3 >= 0) {
                        uint32_t cp = (uint32_t)((d0 << 12) | (d1 << 8) | (d2 << 4) | d3);
                        val += 5u;
                        if (cp >= 0xd800u && cp <= 0xdbffu) {
                            if (val[0] == '\\' && val[1] == 'u'
                                && val[2] && val[3] && val[4] && val[5]) {
                                int l0 = hex_digit(val[2]);
                                int l1 = hex_digit(val[3]);
                                int l2 = hex_digit(val[4]);
                                int l3 = hex_digit(val[5]);
                                if (l0 >= 0 && l1 >= 0 && l2 >= 0 && l3 >= 0) {
                                    uint32_t low = (uint32_t)((l0 << 12) | (l1 << 8) | (l2 << 4) | l3);
                                    if (low >= 0xdc00u && low <= 0xdfffu) {
                                        cp = 0x10000u + (((cp - 0xd800u) << 10u) | (low - 0xdc00u));
                                        val += 6u;
                                    } else {
                                        cp = 0xfffdu;
                                    }
                                } else {
                                    cp = 0xfffdu;
                                }
                            } else {
                                cp = 0xfffdu;
                            }
                        } else if (cp >= 0xdc00u && cp <= 0xdfffu) {
                            cp = 0xfffdu;
                        }
                        char tmp[4];
                        size_t n = encode_utf8(cp, tmp, sizeof(tmp));
                        if (pos + n >= out_cap) {
                            break;
                        }
                        memcpy(out_buf + pos, tmp, n);
                        pos += n;
                        continue;
                    }
                }
                if (pos + 1u >= out_cap) {
                    break;
                }
                out_buf[pos++] = *val++;
                continue;
            }
            if (pos + 1u >= out_cap) {
                break;
            }
            switch (*val) {
                case '"': out_buf[pos++] = '"'; val++; break;
                case '\\': out_buf[pos++] = '\\'; val++; break;
                case '/': out_buf[pos++] = '/'; val++; break;
                case 'b': out_buf[pos++] = '\b'; val++; break;
                case 'f': out_buf[pos++] = '\f'; val++; break;
                case 'n': out_buf[pos++] = '\n'; val++; break;
                case 'r': out_buf[pos++] = '\r'; val++; break;
                case 't': out_buf[pos++] = '\t'; val++; break;
                default: out_buf[pos++] = *val++; break;
            }
        } else {
            size_t seq_len = utf8_char_width((unsigned char)*val);
            size_t avail = 0u;
            while (avail < seq_len && val[avail] != '\0' && val[avail] != '"' && val[avail] != '\\') {
                avail++;
            }
            if (avail == 0u) {
                avail = 1u;
            }
            if (pos + avail >= out_cap) {
                break;
            }
            memcpy(out_buf + pos, val, avail);
            pos += avail;
            val += avail;
        }
    }
    out_buf[pos] = '\0';
    if (out_written != NULL) {
        *out_written = pos;
    }
    return true;
}

bool brulion_gtk_json_extract_string(
    const char *json,
    const char *key,
    char *out_buf,
    size_t out_cap
) {
    if (out_buf != NULL && out_cap > 0u) {
        out_buf[0] = '\0';
    }
    if (json == NULL || key == NULL || out_buf == NULL || out_cap < 2u) {
        return false;
    }
    const char *val = find_top_level_json_string_value(json, key);
    if (val == NULL) {
        return false;
    }
    return decode_json_string_into(val, out_buf, out_cap, NULL);
}

bool brulion_gtk_json_extract_string_alloc(
    const char *json,
    const char *key,
    char **out_str,
    size_t *out_len
) {
    if (out_str != NULL) {
        *out_str = NULL;
    }
    if (out_len != NULL) {
        *out_len = 0u;
    }
    if (json == NULL || key == NULL || out_str == NULL) {
        return false;
    }
    const char *val = find_top_level_json_string_value(json, key);
    if (val == NULL || *val != '"') {
        return false;
    }
    const char *scan = val + 1;
    while (*scan != '\0' && *scan != '"') {
        if (*scan == '\\') {
            if (scan[1] == '\0') {
                return false;
            }
            scan += 2;
        } else {
            scan++;
        }
    }
    if (*scan != '"') {
        return false;
    }
    size_t raw_len = (size_t)(scan - (val + 1));
    char *buf = (char *)malloc(raw_len + 1u);
    if (buf == NULL) {
        return false;
    }
    size_t written = 0u;
    if (!decode_json_string_into(val, buf, raw_len + 1u, &written)) {
        brulion_gtk_secure_zero(buf, raw_len + 1u);
        free(buf);
        return false;
    }
    *out_str = buf;
    if (out_len != NULL) {
        *out_len = written;
    }
    return true;
}

bool brulion_gtk_json_extract_nested_string_alloc(
    const char *json,
    const char *parent_key,
    const char *key,
    char **out_str,
    size_t *out_len
) {
    if (out_str != NULL) {
        *out_str = NULL;
    }
    if (out_len != NULL) {
        *out_len = 0u;
    }
    if (json == NULL || parent_key == NULL || key == NULL || out_str == NULL) {
        return false;
    }
    const char *obj = find_top_level_json_value(json, parent_key, '{');
    if (obj == NULL) {
        return false;
    }
    return brulion_gtk_json_extract_string_alloc(obj, key, out_str, out_len);
}

void brulion_gtk_secure_zero(void *ptr, size_t len) {
    if (ptr == NULL || len == 0u) {
        return;
    }
    volatile unsigned char *vp = (volatile unsigned char *)ptr;
    for (size_t i = 0u; i < len; ++i) {
        vp[i] = 0u;
    }
}

bool brulion_gtk_json_extract_bool(const char *json, const char *key, bool *out_val) {
    if (out_val != NULL) {
        *out_val = false;
    }
    if (json == NULL || key == NULL || out_val == NULL) {
        return false;
    }
    size_t key_len = strlen(key);
    int depth = 0;
    const char *p = json;
    while (*p != '\0') {
        char c = *p;
        if (c == '{' || c == '[') {
            depth++;
            p++;
            continue;
        }
        if (c == '}' || c == ']') {
            if (depth > 0) {
                depth--;
            }
            p++;
            continue;
        }
        if (c == '"') {
            const char *start = p + 1;
            p = start;
            while (*p != '\0' && *p != '"') {
                if (*p == '\\' && p[1] != '\0') {
                    p += 2;
                } else {
                    p++;
                }
            }
            if (*p != '"') {
                return false;
            }
            size_t tok_len = (size_t)(p - start);
            p++;
            if (depth == 1 && tok_len == key_len && strncmp(start, key, key_len) == 0) {
                const char *colon = p;
                while (*colon == ' ' || *colon == '\t' || *colon == '\n' || *colon == '\r') {
                    colon++;
                }
                if (*colon == ':') {
                    const char *val = colon + 1;
                    while (*val == ' ' || *val == '\t' || *val == '\n' || *val == '\r') {
                        val++;
                    }
                    if (strncmp(val, "true", 4u) == 0) {
                        char after = val[4];
                        if (after == '\0' || after == ',' || after == '}' || after == ' '
                            || after == '\t' || after == '\n' || after == '\r') {
                            *out_val = true;
                            return true;
                        }
                    } else if (strncmp(val, "false", 5u) == 0) {
                        char after = val[5];
                        if (after == '\0' || after == ',' || after == '}' || after == ' '
                            || after == '\t' || after == '\n' || after == '\r') {
                            *out_val = false;
                            return true;
                        }
                    }
                    return false;
                }
            }
            continue;
        }
        p++;
    }
    return false;
}

const char *brulion_gtk_classify_fail_closed(const BrulionRpcResult *res) {
    if (res == NULL || res->json == NULL) {
        return NULL;
    }
    if (res->status != BRULION_BLOOD_STATUS_RPC_ERROR && !res->is_rpc_error) {
        return NULL;
    }
    size_t n = sizeof(kFailClosedCodes) / sizeof(kFailClosedCodes[0]);
    for (size_t i = 0u; i < n; ++i) {
        if (strstr(res->json, kFailClosedCodes[i]) != NULL) {
            return kFailClosedCodes[i];
        }
    }
    return NULL;
}

typedef uint32_t (*BrulionQueryBytesFn)(uint8_t *out_ptr, size_t out_len, uint64_t *needed);

static uint32_t query_two_phase_string(BrulionQueryBytesFn fn, char **out_str) {
    if (fn == NULL || out_str == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    *out_str = NULL;

    uint8_t dummy = 0u;
    uint64_t needed = 0u;
    uint32_t st = fn(&dummy, 0u, &needed);
    if (st != BRULION_BLOOD_STATUS_OK && st != BRULION_BLOOD_STATUS_BUFFER_TOO_SMALL) {
        return st;
    }
    if (needed > (uint64_t)BRULION_RPC_MAX_CAP) {
        return BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    }

    size_t cap = (size_t)needed;
    char *buf = (char *)malloc(cap + 1u);
    if (buf == NULL) {
        return BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    }

    uint64_t needed2 = 0u;
    st = fn((uint8_t *)buf, cap, &needed2);
    if (st != BRULION_BLOOD_STATUS_OK) {
        free(buf);
        return st;
    }
    if (needed2 > (uint64_t)cap) {
        free(buf);
        return BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    }
    buf[(size_t)needed2] = '\0';
    *out_str = buf;
    return BRULION_BLOOD_STATUS_OK;
}

uint32_t brulion_gtk_abi_version(void) {
    return brulion_blood_abi_version();
}

uint32_t brulion_gtk_get_version(char **out_version) {
    return query_two_phase_string(brulion_blood_version, out_version);
}

uint32_t brulion_gtk_get_design_tokens(char **out_json) {
    return query_two_phase_string(brulion_blood_design_tokens_json, out_json);
}

void brulion_gtk_controller_init(BrulionGtkController *ctrl) {
    if (ctrl == NULL) {
        return;
    }
    memset(ctrl, 0, sizeof(*ctrl));
    ctrl->platform = BRULION_BLOOD_PLATFORM_LINUX;
    ctrl->dark_theme = true;
    ctrl->focus_mode = false;
    ctrl->vim_mode = false;
    copy_cstr_bounded(ctrl->locale, sizeof(ctrl->locale), "en");
    copy_cstr_bounded(ctrl->active_destination, sizeof(ctrl->active_destination), "page");
    copy_cstr_bounded(ctrl->active_settings_section, sizeof(ctrl->active_settings_section), "appearance");
    copy_cstr_bounded(ctrl->vim_mode_label, sizeof(ctrl->vim_mode_label), "NORMAL");
}

bool brulion_gtk_controller_set_destination(BrulionGtkController *ctrl, const char *id) {
    if (ctrl == NULL || brulion_gtk_find_destination(id) == NULL) {
        return false;
    }
    copy_cstr_bounded(ctrl->active_destination, sizeof(ctrl->active_destination), id);
    return true;
}

bool brulion_gtk_controller_set_settings_section(BrulionGtkController *ctrl, const char *id) {
    if (ctrl == NULL || brulion_gtk_find_settings_section(id) == NULL) {
        return false;
    }
    copy_cstr_bounded(ctrl->active_settings_section, sizeof(ctrl->active_settings_section), id);
    return true;
}

bool brulion_gtk_controller_set_aux_view(BrulionGtkController *ctrl, const char *id) {
    if (ctrl == NULL) {
        return false;
    }
    if (id == NULL || id[0] == '\0') {
        ctrl->active_aux_view[0] = '\0';
        return true;
    }
    if (brulion_gtk_find_aux_view(id) == NULL) {
        return false;
    }
    copy_cstr_bounded(ctrl->active_aux_view, sizeof(ctrl->active_aux_view), id);
    return true;
}

bool brulion_gtk_controller_set_locale(BrulionGtkController *ctrl, const char *locale) {
    if (ctrl == NULL || locale == NULL) {
        return false;
    }
    if (strcmp(locale, "en") != 0 && strcmp(locale, "pl") != 0 && strcmp(locale, "de") != 0) {
        return false;
    }
    copy_cstr_bounded(ctrl->locale, sizeof(ctrl->locale), locale);
    return true;
}

void brulion_gtk_controller_clear_host_error(BrulionGtkController *ctrl) {
    if (ctrl == NULL) {
        return;
    }
    ctrl->last_host_error_code[0] = '\0';
    ctrl->last_host_error_detail[0] = '\0';
}

int brulion_gtk_days_in_month(int year, int month) {
    static const int kDays[12] = {31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31};
    if (month < 1 || month > 12) {
        return 0;
    }
    if (month == 2) {
        bool leap = ((year % 4 == 0) && (year % 100 != 0)) || (year % 400 == 0);
        return leap ? 29 : 28;
    }
    return kDays[month - 1];
}

bool brulion_gtk_parse_iso_date(const char *iso, int *out_year, int *out_month, int *out_day) {
    if (iso == NULL || strlen(iso) != 10u) {
        return false;
    }
    if (iso[4] != '-' || iso[7] != '-') {
        return false;
    }
    for (size_t i = 0u; i < 10u; ++i) {
        if (i == 4u || i == 7u) {
            continue;
        }
        if (iso[i] < '0' || iso[i] > '9') {
            return false;
        }
    }
    int year = (iso[0] - '0') * 1000
        + (iso[1] - '0') * 100
        + (iso[2] - '0') * 10
        + (iso[3] - '0');
    int month = (iso[5] - '0') * 10 + (iso[6] - '0');
    int day = (iso[8] - '0') * 10 + (iso[9] - '0');
    int max_day = brulion_gtk_days_in_month(year, month);
    if (year < 1 || year > 9999 || max_day <= 0 || day < 1 || day > max_day) {
        return false;
    }
    if (out_year != NULL) {
        *out_year = year;
    }
    if (out_month != NULL) {
        *out_month = month;
    }
    if (out_day != NULL) {
        *out_day = day;
    }
    return true;
}

bool brulion_gtk_is_valid_iso_date(const char *iso) {
    return brulion_gtk_parse_iso_date(iso, NULL, NULL, NULL);
}

bool brulion_gtk_format_month_range(
    int year,
    int month,
    char *out_start,
    size_t start_cap,
    char *out_end,
    size_t end_cap
) {
    if (out_start == NULL || out_end == NULL || start_cap < 11u || end_cap < 11u) {
        return false;
    }
    int last_day = brulion_gtk_days_in_month(year, month);
    if (year < 1 || year > 9999 || last_day <= 0) {
        return false;
    }
    int n1 = snprintf(out_start, start_cap, "%04d-%02d-01", year, month);
    int n2 = snprintf(out_end, end_cap, "%04d-%02d-%02d", year, month, last_day);
    return n1 == 10 && n2 == 10;
}

int64_t brulion_gtk_controller_now_epoch_sec(const BrulionGtkController *ctrl) {
    if (ctrl != NULL && ctrl->has_now_epoch_sec_override) {
        return ctrl->now_epoch_sec_override;
    }
    return (int64_t)time(NULL);
}

bool brulion_gtk_controller_today_iso(
    const BrulionGtkController *ctrl,
    char *out_buf,
    size_t out_cap
) {
    if (out_buf == NULL || out_cap < 11u) {
        return false;
    }
    if (ctrl != NULL && ctrl->today_iso_override[0] != '\0'
        && brulion_gtk_is_valid_iso_date(ctrl->today_iso_override)) {
        (void)snprintf(out_buf, out_cap, "%s", ctrl->today_iso_override);
        return true;
    }
    time_t now = (time_t)brulion_gtk_controller_now_epoch_sec(ctrl);
    struct tm tm_buf;
    if (localtime_r(&now, &tm_buf) == NULL && gmtime_r(&now, &tm_buf) == NULL) {
        return false;
    }
    int year = tm_buf.tm_year + 1900;
    int month = tm_buf.tm_mon + 1;
    int day = tm_buf.tm_mday;
    int n = snprintf(out_buf, out_cap, "%04d-%02d-%02d", year, month, day);
    return n == 10;
}

bool brulion_gtk_controller_today_journal_path(
    const BrulionGtkController *ctrl,
    char *out_buf,
    size_t out_cap
) {
    if (out_buf != NULL && out_cap > 0u) {
        out_buf[0] = '\0';
    }
    if (out_buf == NULL || out_cap < 23u) {
        return false;
    }
    char today_iso[16];
    if (!brulion_gtk_controller_today_iso(ctrl, today_iso, sizeof(today_iso))) {
        return false;
    }
    int n = snprintf(out_buf, out_cap, "journals/%s.md", today_iso);
    return n == 22;
}

bool brulion_gtk_controller_resolve_task_target_page(
    const BrulionGtkController *ctrl,
    char *out_buf,
    size_t out_cap
) {
    if (out_buf != NULL && out_cap > 0u) {
        out_buf[0] = '\0';
    }
    if (out_buf == NULL || out_cap == 0u) {
        return false;
    }
    if (ctrl != NULL && ctrl->active_page_id[0] != '\0') {
        size_t len = strlen(ctrl->active_page_id);
        if (len + 1u > out_cap) {
            return false;
        }
        memcpy(out_buf, ctrl->active_page_id, len + 1u);
        return true;
    }
    return brulion_gtk_controller_today_journal_path(ctrl, out_buf, out_cap);
}

bool brulion_gtk_controller_set_today_iso_override(
    BrulionGtkController *ctrl,
    const char *iso_or_null
) {
    if (ctrl == NULL) {
        return false;
    }
    if (iso_or_null == NULL || iso_or_null[0] == '\0') {
        ctrl->today_iso_override[0] = '\0';
        return true;
    }
    if (!brulion_gtk_is_valid_iso_date(iso_or_null)) {
        return false;
    }
    (void)snprintf(ctrl->today_iso_override, sizeof(ctrl->today_iso_override), "%s", iso_or_null);
    return true;
}

void brulion_gtk_controller_set_now_epoch_override(
    BrulionGtkController *ctrl,
    bool enabled,
    int64_t epoch_sec
) {
    if (ctrl == NULL) {
        return;
    }
    ctrl->has_now_epoch_sec_override = enabled;
    ctrl->now_epoch_sec_override = enabled ? epoch_sec : 0;
}

static void record_if_fail_closed(
    BrulionGtkController *ctrl,
    const char *source,
    const BrulionRpcResult *res
) {
    if (ctrl == NULL || res == NULL) {
        return;
    }
    const char *code = brulion_gtk_classify_fail_closed(res);
    if (code != NULL) {
        copy_cstr_bounded(ctrl->last_host_error_code, sizeof(ctrl->last_host_error_code), code);
        char detail[256];
        (void)snprintf(
            detail,
            sizeof(detail),
            "%s -> %s (fail-closed, never faked)",
            source != NULL ? source : "call",
            code
        );
        copy_cstr_bounded(ctrl->last_host_error_detail, sizeof(ctrl->last_host_error_detail), detail);
    }
}

bool brulion_gtk_is_crypto_or_lock_rpc(const char *method) {
    if (method == NULL) {
        return false;
    }
    return strncmp(method, "encryption.", 11u) == 0 || strncmp(method, "lock.", 5u) == 0;
}

static bool ascii_ends_with_ci(const char *s, const char *suffix) {
    size_t slen = strlen(s);
    size_t xlen = strlen(suffix);
    if (slen < xlen) {
        return false;
    }
    const char *tail = s + (slen - xlen);
    for (size_t i = 0u; i < xlen; ++i) {
        unsigned char a = (unsigned char)tail[i];
        unsigned char b = (unsigned char)suffix[i];
        if (a >= 'A' && a <= 'Z') {
            a = (unsigned char)(a - 'A' + 'a');
        }
        if (b >= 'A' && b <= 'Z') {
            b = (unsigned char)(b - 'A' + 'a');
        }
        if (a != b) {
            return false;
        }
    }
    return true;
}

bool brulion_gtk_is_encrypted_note_path(const char *path) {
    if (path == NULL || path[0] == '\0') {
        return false;
    }
    return ascii_ends_with_ci(path, ".mdenc") || ascii_ends_with_ci(path, ".encrypted");
}

bool brulion_gtk_controller_rust_ffi_attached(const BrulionGtkController *ctrl) {
    if (ctrl == NULL || !ctrl->rust_ffi_attached || ctrl->rust_ffi == NULL) {
        return false;
    }
    const BrulionRustFfiState *st = (const BrulionRustFfiState *)ctrl->rust_ffi;
    return st->dl_handle != NULL && st->session != NULL && st->session_rpc_call != NULL;
}

bool brulion_gtk_controller_rust_host_effect_available(const BrulionGtkController *ctrl) {
    if (!brulion_gtk_controller_rust_ffi_attached(ctrl)) {
        return false;
    }
    const BrulionRustFfiState *st = (const BrulionRustFfiState *)ctrl->rust_ffi;
    return st->session_host_effect != NULL && st->bytes_free != NULL;
}

static uint32_t fail_closed_rpc_result(
    BrulionGtkController *ctrl,
    const char *source,
    const char *error_json,
    BrulionRpcResult *out
) {
    size_t n = strlen(error_json);
    char *copy = (char *)malloc(n + 1u);
    if (copy == NULL) {
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }
    memcpy(copy, error_json, n + 1u);
    out->status = BRULION_BLOOD_STATUS_RPC_ERROR;
    out->json = copy;
    out->len = n;
    out->is_rpc_error = true;
    record_if_fail_closed(ctrl, source, out);
    return out->status;
}

uint32_t brulion_gtk_controller_host_effect(
    BrulionGtkController *ctrl,
    const char *effect_kind,
    const char *payload_json,
    BrulionRpcResult *out
) {
    if (out != NULL) {
        brulion_rpc_result_init(out);
    }
    if (ctrl == NULL || !ctrl->session_open || effect_kind == NULL || effect_kind[0] == '\0'
        || out == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }

    if (!brulion_gtk_controller_rust_ffi_attached(ctrl)) {
        return fail_closed_rpc_result(
            ctrl,
            effect_kind,
            "{\"code\":\"delegate_rust_ffi\",\"message\":\"Audited Rust FFI runtime is not attached for host effects\"}",
            out
        );
    }

    BrulionRustFfiState *rust = (BrulionRustFfiState *)ctrl->rust_ffi;
    if (rust->session_host_effect == NULL || rust->bytes_free == NULL) {
        return fail_closed_rpc_result(
            ctrl,
            effect_kind,
            "{\"code\":\"host_effect_unavailable\",\"message\":\"Attached libbrulion_platform_ffi does not export brulion_session_host_effect\"}",
            out
        );
    }

    const char *effective_payload = payload_json != NULL ? payload_json : "{}";
    BrulionRustBytes resp;
    resp.ptr = NULL;
    resp.len = 0u;
    resp.cap = 0u;

    uint32_t st = rust->session_host_effect(
        rust->session,
        (const uint8_t *)effect_kind,
        strlen(effect_kind),
        (const uint8_t *)effective_payload,
        strlen(effective_payload),
        &resp
    );

    if (resp.len > (size_t)BRULION_RPC_MAX_CAP || (resp.len > 0u && resp.ptr == NULL)) {
        rust->bytes_free(resp);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    if (st == BRULION_BLOOD_STATUS_OK || st == BRULION_BLOOD_STATUS_RPC_ERROR) {
        char *copy = (char *)malloc(resp.len + 1u);
        if (copy == NULL) {
            rust->bytes_free(resp);
            out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
            return out->status;
        }
        if (resp.len > 0u) {
            memcpy(copy, resp.ptr, resp.len);
        }
        copy[resp.len] = '\0';
        out->json = copy;
        out->len = resp.len;
        out->is_rpc_error = (st == BRULION_BLOOD_STATUS_RPC_ERROR);
        if (out->is_rpc_error) {
            record_if_fail_closed(ctrl, effect_kind, out);
        }
    }
    out->status = st;
    rust->bytes_free(resp);
    return st;
}

/* Strict ISO C11 / -Wpedantic-safe symbol extraction from POSIX `dlsym` via `memcpy`. */
static bool load_rust_sym(void *dl_handle, const char *name, void *out_fn_ptr, size_t fn_size) {
    if (dl_handle == NULL || name == NULL || out_fn_ptr == NULL || fn_size != sizeof(void *)) {
        return false;
    }
    void *sym = dlsym(dl_handle, name);
    if (sym == NULL) {
        return false;
    }
    memcpy(out_fn_ptr, &sym, sizeof(void *));
    return true;
}

static uint32_t rust_ffi_raw_call(
    BrulionRustFfiState *rust,
    const char *method,
    const char *params_json,
    BrulionRpcResult *out
) {
    if (out != NULL) {
        brulion_rpc_result_init(out);
    }
    if (rust == NULL || rust->session == NULL || rust->session_rpc_call == NULL
        || rust->bytes_free == NULL || method == NULL || out == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }

    const char *effective_params = params_json != NULL ? params_json : "{}";
    BrulionRustBytes resp;
    resp.ptr = NULL;
    resp.len = 0u;
    resp.cap = 0u;

    uint32_t st = rust->session_rpc_call(
        rust->session,
        (const uint8_t *)method,
        strlen(method),
        (const uint8_t *)effective_params,
        strlen(effective_params),
        &resp
    );

    if (resp.len > (size_t)BRULION_RPC_MAX_CAP || (resp.len > 0u && resp.ptr == NULL)) {
        rust->bytes_free(resp);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    char *copy = NULL;
    if (st == BRULION_BLOOD_STATUS_OK || st == BRULION_BLOOD_STATUS_RPC_ERROR) {
        copy = (char *)malloc(resp.len + 1u);
        if (copy == NULL) {
            rust->bytes_free(resp);
            out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
            return out->status;
        }
        if (resp.len > 0u) {
            memcpy(copy, resp.ptr, resp.len);
        }
        copy[resp.len] = '\0';
        out->json = copy;
        out->len = resp.len;
        out->is_rpc_error = (st == BRULION_BLOOD_STATUS_RPC_ERROR);
    }
    out->status = st;
    rust->bytes_free(resp);
    return st;
}

static uint32_t rust_ffi_mirror_vault_res(
    BrulionGtkController *ctrl,
    const char *vault_path,
    bool allow_create_memory,
    BrulionRpcResult *out_res
) {
    if (out_res != NULL) {
        brulion_rpc_result_init(out_res);
    }
    if (!brulion_gtk_controller_rust_ffi_attached(ctrl) || vault_path == NULL || vault_path[0] == '\0') {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    char *esc = brulion_gtk_json_escape(vault_path);
    if (esc == NULL) {
        return BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    }

    char *payload = NULL;
    if (allow_create_memory) {
        const char *slash = strrchr(vault_path, '/');
        const char *base = (slash != NULL && slash[1] != '\0') ? (slash + 1) : vault_path;
        if (base[0] == '\0' || strcmp(base, "/") == 0) {
            base = "notebook";
        }
        char *esc_name = brulion_gtk_json_escape(base);
        if (esc_name == NULL) {
            free(esc);
            return BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        }
        size_t cap = strlen(esc) + strlen(esc_name) + 48u;
        payload = (char *)malloc(cap);
        if (payload == NULL) {
            free(esc_name);
            free(esc);
            return BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        }
        (void)snprintf(payload, cap, "{\"name\":\"%s\",\"path\":\"%s\"}", esc_name, esc);
        free(esc_name);
    } else {
        size_t cap = strlen(esc) + 32u;
        payload = (char *)malloc(cap);
        if (payload == NULL) {
            free(esc);
            return BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        }
        (void)snprintf(payload, cap, "{\"path\":\"%s\"}", esc);
    }
    free(esc);

    BrulionRustFfiState *rust = (BrulionRustFfiState *)ctrl->rust_ffi;
    BrulionRpcResult res;
    brulion_rpc_result_init(&res);
    uint32_t st = rust_ffi_raw_call(rust, allow_create_memory ? "vault.create" : "vault.open", payload, &res);
    free(payload);
    if (out_res != NULL) {
        *out_res = res;
    } else {
        brulion_rpc_result_free(&res);
    }
    return st;
}

static uint32_t rust_ffi_mirror_vault(
    BrulionGtkController *ctrl,
    const char *vault_path,
    bool allow_create_memory
) {
    return rust_ffi_mirror_vault_res(ctrl, vault_path, allow_create_memory, NULL);
}

static uint32_t blood_refresh_vault_from_disk(
    BrulionGtkController *ctrl,
    BrulionRpcResult *out_err
) {
    if (out_err != NULL) {
        brulion_rpc_result_init(out_err);
    }
    if (ctrl == NULL || !ctrl->session_open || !ctrl->is_disk_session
        || ctrl->active_vault_path[0] == '\0') {
        return BRULION_BLOOD_STATUS_OK;
    }
    char *esc = brulion_gtk_json_escape(ctrl->active_vault_path);
    if (esc == NULL) {
        return BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    }
    size_t cap = strlen(esc) + 32u;
    char *payload = (char *)malloc(cap);
    if (payload == NULL) {
        free(esc);
        return BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    }
    (void)snprintf(payload, cap, "{\"path\":\"%s\"}", esc);
    free(esc);

    BrulionRpcResult res;
    brulion_rpc_result_init(&res);
    uint32_t st = brulion_gtk_controller_raw_blood_rpc(ctrl, "vault.open", payload, &res);
    free(payload);
    if (st != BRULION_BLOOD_STATUS_OK && out_err != NULL) {
        *out_err = res;
    } else {
        brulion_rpc_result_free(&res);
    }
    return st;
}

static bool needs_rust_disk_refresh(const char *method) {
    if (method == NULL) {
        return false;
    }
    return strcmp(method, "encryption.status") == 0
        || strcmp(method, "encryption.unlockNote") == 0
        || strcmp(method, "encryption.encryptNote") == 0
        || strcmp(method, "encryption.decryptNotePermanently") == 0
        || strcmp(method, "encryption.encryptInline") == 0
        || strcmp(method, "encryption.decryptInline") == 0;
}

static bool mutates_disk_for_encryption(const char *method, const char *params_json) {
    if (method == NULL) {
        return false;
    }
    if (strcmp(method, "encryption.encryptNote") == 0
        || strcmp(method, "encryption.decryptNotePermanently") == 0
        || strcmp(method, "encryption.encryptInline") == 0) {
        return true;
    }
    if (strcmp(method, "encryption.decryptInline") == 0 && params_json != NULL) {
        bool perm = false;
        return brulion_gtk_json_extract_bool(params_json, "permanent", &perm) && perm;
    }
    return false;
}

static bool is_logical_encryption_ok(const BrulionRpcResult *res) {
    if (res == NULL || res->status != BRULION_BLOOD_STATUS_OK || res->json == NULL) {
        return false;
    }
    bool ok_val = true;
    if (brulion_gtk_json_extract_bool(res->json, "ok", &ok_val)) {
        return ok_val;
    }
    return true;
}

static void rust_ffi_sync_lock_ui_state(BrulionGtkController *ctrl, const char *method, const BrulionRpcResult *res) {
    if (ctrl == NULL || !ctrl->session_open || method == NULL || res == NULL) {
        return;
    }
    if (res->status != BRULION_BLOOD_STATUS_OK || res->json == NULL) {
        return;
    }
    const char *sync_action = NULL;
    bool flag = false;
    if (strcmp(method, "lock.lock") == 0) {
        if (brulion_gtk_json_extract_bool(res->json, "locked", &flag) && flag) {
            ctrl->app_locked = true;
            sync_action = "{\"action\":\"lock_app\"}";
        }
    } else if (strcmp(method, "lock.unlock") == 0) {
        if (brulion_gtk_json_extract_bool(res->json, "unlocked", &flag) && flag) {
            ctrl->app_locked = false;
            sync_action = "{\"action\":\"unlock_app\"}";
        }
    } else if (strcmp(method, "lock.status") == 0 || strcmp(method, "lock.configure") == 0) {
        if (brulion_gtk_json_extract_bool(res->json, "locked", &flag)) {
            ctrl->app_locked = flag;
            sync_action = flag ? "{\"action\":\"lock_app\"}" : "{\"action\":\"unlock_app\"}";
        }
    }
    if (sync_action != NULL) {
        BrulionRpcResult sync_res;
        brulion_rpc_result_init(&sync_res);
        (void)brulion_gtk_controller_ui_action(ctrl, sync_action, &sync_res);
        brulion_rpc_result_free(&sync_res);
    }
}

void brulion_gtk_controller_detach_rust_ffi(BrulionGtkController *ctrl) {
    if (ctrl == NULL) {
        return;
    }
    BrulionRustFfiState *rust = (BrulionRustFfiState *)ctrl->rust_ffi;
    ctrl->rust_ffi = NULL;
    ctrl->rust_ffi_attached = false;
    ctrl->rust_ffi_path[0] = '\0';
    if (rust == NULL) {
        return;
    }
    if (rust->session != NULL && rust->session_free != NULL) {
        rust->session_free(rust->session);
        rust->session = NULL;
    }
    if (rust->dl_handle != NULL) {
        (void)dlclose(rust->dl_handle);
        rust->dl_handle = NULL;
    }
    free(rust);
}

uint32_t brulion_gtk_controller_attach_rust_ffi(
    BrulionGtkController *ctrl,
    const char *lib_path
) {
    if (ctrl == NULL || !ctrl->session_open || lib_path == NULL || lib_path[0] == '\0') {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }

    BrulionRustFfiState *rust = (BrulionRustFfiState *)calloc(1u, sizeof(*rust));
    if (rust == NULL) {
        return BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    }

    (void)dlerror();
    rust->dl_handle = dlopen(lib_path, RTLD_NOW | RTLD_LOCAL);
    if (rust->dl_handle == NULL) {
        const char *err = dlerror();
        copy_cstr_bounded(ctrl->last_host_error_code, sizeof(ctrl->last_host_error_code), "rust_ffi_load_failed");
        copy_cstr_bounded(
            ctrl->last_host_error_detail,
            sizeof(ctrl->last_host_error_detail),
            err != NULL ? err : "dlopen failed for libbrulion_platform_ffi"
        );
        free(rust);
        return BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    }

    bool syms_ok =
        load_rust_sym(rust->dl_handle, "brulion_ffi_abi_version", &rust->abi_version, sizeof(rust->abi_version))
        && load_rust_sym(rust->dl_handle, "brulion_bytes_free", &rust->bytes_free, sizeof(rust->bytes_free))
        && load_rust_sym(rust->dl_handle, "brulion_session_new", &rust->session_new, sizeof(rust->session_new))
        && load_rust_sym(rust->dl_handle, "brulion_session_new_memory", &rust->session_new_memory, sizeof(rust->session_new_memory))
        && load_rust_sym(rust->dl_handle, "brulion_session_free", &rust->session_free, sizeof(rust->session_free))
        && load_rust_sym(rust->dl_handle, "brulion_session_rpc_call", &rust->session_rpc_call, sizeof(rust->session_rpc_call));

    if (!syms_ok || rust->abi_version() != BRULION_RUST_FFI_EXPECTED_ABI_VERSION) {
        copy_cstr_bounded(ctrl->last_host_error_code, sizeof(ctrl->last_host_error_code), "rust_ffi_abi_mismatch");
        copy_cstr_bounded(
            ctrl->last_host_error_detail,
            sizeof(ctrl->last_host_error_detail),
            "Missing required brulion_* symbol or ABI version mismatch"
        );
        (void)dlclose(rust->dl_handle);
        free(rust);
        return BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    }

    /* Optional Phase N3b/N3c native HostEffect entrypoint (absent on older ABI v1 libs). */
    (void)load_rust_sym(
        rust->dl_handle,
        "brulion_session_host_effect",
        &rust->session_host_effect,
        sizeof(rust->session_host_effect)
    );

    BrulionRustSession *session = NULL;
    uint32_t st;
    if (ctrl->is_disk_session) {
        const uint8_t *cfg_ptr = ctrl->disk_config_dir[0] != '\0' ? (const uint8_t *)ctrl->disk_config_dir : NULL;
        size_t cfg_len = ctrl->disk_config_dir[0] != '\0' ? strlen(ctrl->disk_config_dir) : 0u;
        const uint8_t *data_ptr = ctrl->disk_data_dir[0] != '\0' ? (const uint8_t *)ctrl->disk_data_dir : NULL;
        size_t data_len = ctrl->disk_data_dir[0] != '\0' ? strlen(ctrl->disk_data_dir) : 0u;
        st = rust->session_new(cfg_ptr, cfg_len, data_ptr, data_len, ctrl->platform, &session);
    } else {
        st = rust->session_new_memory(ctrl->platform, &session);
    }

    if (st != BRULION_BLOOD_STATUS_OK || session == NULL) {
        copy_cstr_bounded(ctrl->last_host_error_code, sizeof(ctrl->last_host_error_code), "rust_ffi_session_failed");
        copy_cstr_bounded(
            ctrl->last_host_error_detail,
            sizeof(ctrl->last_host_error_detail),
            "Failed to open audited Rust FFI session"
        );
        (void)dlclose(rust->dl_handle);
        free(rust);
        return st != BRULION_BLOOD_STATUS_OK ? st : BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    }

    /* Replace any previously attached Rust FFI session cleanly only after the new one succeeded. */
    brulion_gtk_controller_detach_rust_ffi(ctrl);
    rust->session = session;
    ctrl->rust_ffi = rust;
    ctrl->rust_ffi_attached = true;
    copy_cstr_bounded(ctrl->rust_ffi_path, sizeof(ctrl->rust_ffi_path), lib_path);

    if (ctrl->active_vault_path[0] != '\0') {
        uint32_t vst = rust_ffi_mirror_vault(ctrl, ctrl->active_vault_path, !ctrl->is_disk_session);
        if (vst != BRULION_BLOOD_STATUS_OK) {
            brulion_gtk_controller_detach_rust_ffi(ctrl);
            return vst;
        }
    }
    return BRULION_BLOOD_STATUS_OK;
}

static uint32_t maybe_auto_attach_rust_ffi(BrulionGtkController *ctrl) {
    const char *env_lib = getenv("BRULION_RUST_FFI_LIB");
    if (env_lib == NULL || env_lib[0] == '\0') {
        return BRULION_BLOOD_STATUS_OK;
    }
    return brulion_gtk_controller_attach_rust_ffi(ctrl, env_lib);
}

uint32_t brulion_gtk_controller_open_memory(BrulionGtkController *ctrl) {
    if (ctrl == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    if (ctrl->session_open) {
        (void)brulion_gtk_controller_close(ctrl);
    }

    uint64_t handle = 0u;
    uint32_t st = brulion_blood_session_new_memory(BRULION_BLOOD_PLATFORM_LINUX, &handle);
    if (st != BRULION_BLOOD_STATUS_OK) {
        return st;
    }
    ctrl->handle = handle;
    ctrl->platform = BRULION_BLOOD_PLATFORM_LINUX;
    ctrl->session_open = true;
    ctrl->is_disk_session = false;
    ctrl->disk_config_dir[0] = '\0';
    ctrl->disk_data_dir[0] = '\0';
    ctrl->active_vault_path[0] = '\0';
    ctrl->active_page_id[0] = '\0';
    ctrl->persistence_rev = 0u;
    ctrl->crypto_tcb_verified = false;
    ctrl->app_locked = false;
    brulion_gtk_controller_clear_host_error(ctrl);

    uint32_t rust_st = maybe_auto_attach_rust_ffi(ctrl);
    if (rust_st != BRULION_BLOOD_STATUS_OK) {
        (void)brulion_gtk_controller_close(ctrl);
        return rust_st;
    }

    (void)brulion_gtk_controller_refresh_persistence_rev(ctrl, NULL);
    return BRULION_BLOOD_STATUS_OK;
}

uint32_t brulion_gtk_controller_open_disk(
    BrulionGtkController *ctrl,
    const char *config_dir,
    const char *data_dir
) {
    if (ctrl == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    if (ctrl->session_open) {
        (void)brulion_gtk_controller_close(ctrl);
    }

    static const uint8_t empty_byte = 0u;
    const uint8_t *cfg_ptr = config_dir != NULL ? (const uint8_t *)config_dir : &empty_byte;
    size_t cfg_len = config_dir != NULL ? strlen(config_dir) : 0u;
    const uint8_t *data_ptr = data_dir != NULL ? (const uint8_t *)data_dir : &empty_byte;
    size_t data_len = data_dir != NULL ? strlen(data_dir) : 0u;

    uint64_t handle = 0u;
    uint32_t st = brulion_blood_session_new_disk(
        cfg_ptr,
        cfg_len,
        data_ptr,
        data_len,
        BRULION_BLOOD_PLATFORM_LINUX,
        &handle
    );
    if (st != BRULION_BLOOD_STATUS_OK) {
        return st;
    }
    ctrl->handle = handle;
    ctrl->platform = BRULION_BLOOD_PLATFORM_LINUX;
    ctrl->session_open = true;
    ctrl->is_disk_session = true;
    copy_cstr_bounded(ctrl->disk_config_dir, sizeof(ctrl->disk_config_dir), config_dir);
    copy_cstr_bounded(ctrl->disk_data_dir, sizeof(ctrl->disk_data_dir), data_dir);
    ctrl->active_vault_path[0] = '\0';
    ctrl->active_page_id[0] = '\0';
    ctrl->persistence_rev = 0u;
    ctrl->crypto_tcb_verified = false;
    ctrl->app_locked = false;
    brulion_gtk_controller_clear_host_error(ctrl);

    uint32_t rust_st = maybe_auto_attach_rust_ffi(ctrl);
    if (rust_st != BRULION_BLOOD_STATUS_OK) {
        (void)brulion_gtk_controller_close(ctrl);
        return rust_st;
    }

    (void)brulion_gtk_controller_refresh_persistence_rev(ctrl, NULL);
    return BRULION_BLOOD_STATUS_OK;
}

uint32_t brulion_gtk_controller_close(BrulionGtkController *ctrl) {
    if (ctrl == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    brulion_gtk_controller_detach_rust_ffi(ctrl);
    ctrl->is_disk_session = false;
    ctrl->disk_config_dir[0] = '\0';
    ctrl->disk_data_dir[0] = '\0';
    ctrl->active_vault_path[0] = '\0';
    ctrl->active_page_id[0] = '\0';
    if (!ctrl->session_open || ctrl->handle == 0u) {
        return BRULION_BLOOD_STATUS_OK;
    }
    uint64_t handle = ctrl->handle;
    ctrl->handle = 0u;
    ctrl->session_open = false;
    ctrl->crypto_tcb_verified = false;
    ctrl->app_locked = false;
    return brulion_blood_session_free(handle);
}

uint32_t brulion_gtk_controller_refresh_persistence_rev(
    BrulionGtkController *ctrl,
    uint64_t *out_rev
) {
    if (ctrl == NULL || !ctrl->session_open) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    uint64_t rev = 0u;
    uint32_t st = brulion_blood_session_persistence_rev(ctrl->handle, &rev);
    if (st == BRULION_BLOOD_STATUS_OK) {
        ctrl->persistence_rev = rev;
        if (out_rev != NULL) {
            *out_rev = rev;
        }
    }
    return st;
}

uint32_t brulion_gtk_controller_rpc(
    BrulionGtkController *ctrl,
    const char *method,
    const char *params_json,
    BrulionRpcResult *out
) {
    if (out != NULL) {
        brulion_rpc_result_init(out);
    }
    if (ctrl == NULL || !ctrl->session_open || method == NULL || out == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }

    if (brulion_gtk_is_crypto_or_lock_rpc(method) && brulion_gtk_controller_rust_ffi_attached(ctrl)) {
        BrulionRustFfiState *rust = (BrulionRustFfiState *)ctrl->rust_ffi;
        if (ctrl->is_disk_session && ctrl->active_vault_path[0] != '\0'
            && needs_rust_disk_refresh(method)) {
            BrulionRpcResult ref_err;
            uint32_t ref_st = rust_ffi_mirror_vault_res(ctrl, ctrl->active_vault_path, false, &ref_err);
            if (ref_st != BRULION_BLOOD_STATUS_OK) {
                *out = ref_err;
                return ref_st;
            }
            brulion_rpc_result_free(&ref_err);
        }
        uint32_t st = rust_ffi_raw_call(rust, method, params_json, out);
        rust_ffi_sync_lock_ui_state(ctrl, method, out);
        if (ctrl->is_disk_session && ctrl->active_vault_path[0] != '\0'
            && mutates_disk_for_encryption(method, params_json)
            && is_logical_encryption_ok(out)) {
            BrulionRpcResult blood_err;
            uint32_t bst = blood_refresh_vault_from_disk(ctrl, &blood_err);
            if (bst != BRULION_BLOOD_STATUS_OK) {
                brulion_rpc_result_free(&blood_err);
                brulion_rpc_result_free(out);
                return fail_closed_rpc_result(
                    ctrl,
                    method,
                    "{\"code\":\"blood_refresh_failed\",\"message\":\"Encryption succeeded on disk, but refreshing Blood vault index failed\"}",
                    out
                );
            }
            brulion_rpc_result_free(&blood_err);
        }
        return st;
    }

    return brulion_gtk_controller_raw_blood_rpc(ctrl, method, params_json, out);
}

uint32_t brulion_gtk_controller_raw_blood_rpc(
    BrulionGtkController *ctrl,
    const char *method,
    const char *params_json,
    BrulionRpcResult *out
) {
    if (out != NULL) {
        brulion_rpc_result_init(out);
    }
    if (ctrl == NULL || !ctrl->session_open || method == NULL || out == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }

    const char *effective_params = params_json != NULL ? params_json : "{}";
    size_t method_len = strlen(method);
    size_t params_len = strlen(effective_params);

    size_t cap = BRULION_RPC_INITIAL_CAP;
    char *buf = (char *)malloc(cap + 1u);
    if (buf == NULL) {
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    uint64_t needed = 0u;
    uint32_t st = BRULION_BLOOD_STATUS_INTERNAL_ERROR;

    for (unsigned int attempt = 0u; attempt < BRULION_TWO_PHASE_MAX_ATTEMPTS; ++attempt) {
        needed = 0u;
        st = brulion_blood_session_rpc_call(
            ctrl->handle,
            (const uint8_t *)method,
            method_len,
            (const uint8_t *)effective_params,
            params_len,
            (uint8_t *)buf,
            cap,
            &needed
        );
        if (st != BRULION_BLOOD_STATUS_BUFFER_TOO_SMALL) {
            break;
        }
        if (needed == 0u || needed > (uint64_t)BRULION_RPC_MAX_CAP) {
            free(buf);
            out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
            return out->status;
        }
        size_t next_cap = (size_t)needed;
        char *grown = (char *)realloc(buf, next_cap + 1u);
        if (grown == NULL) {
            free(buf);
            out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
            return out->status;
        }
        buf = grown;
        cap = next_cap;
    }

    out->status = st;
    if (st == BRULION_BLOOD_STATUS_OK || st == BRULION_BLOOD_STATUS_RPC_ERROR) {
        size_t actual_len = needed <= (uint64_t)cap ? (size_t)needed : cap;
        buf[actual_len] = '\0';
        out->json = buf;
        out->len = actual_len;
        out->is_rpc_error = (st == BRULION_BLOOD_STATUS_RPC_ERROR);
        record_if_fail_closed(ctrl, method, out);
        (void)brulion_gtk_controller_refresh_persistence_rev(ctrl, NULL);
    } else {
        free(buf);
        out->json = NULL;
        out->len = 0u;
        out->is_rpc_error = false;
    }

    return st;
}

uint32_t brulion_gtk_controller_host_call(
    BrulionGtkController *ctrl,
    const char *command,
    const char *params_json,
    BrulionRpcResult *out
) {
    if (out != NULL) {
        brulion_rpc_result_init(out);
    }
    if (ctrl == NULL || !ctrl->session_open || command == NULL || out == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }

    const char *effective_params = params_json != NULL ? params_json : "{}";
    size_t cmd_len = strlen(command);
    size_t params_len = strlen(effective_params);

    size_t cap = BRULION_RPC_INITIAL_CAP;
    char *buf = (char *)malloc(cap + 1u);
    if (buf == NULL) {
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    uint64_t needed = 0u;
    uint32_t st = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    for (unsigned int attempt = 0u; attempt < BRULION_TWO_PHASE_MAX_ATTEMPTS; ++attempt) {
        needed = 0u;
        st = brulion_blood_session_host_call(
            ctrl->handle,
            (const uint8_t *)command,
            cmd_len,
            (const uint8_t *)effective_params,
            params_len,
            (uint8_t *)buf,
            cap,
            &needed
        );
        if (st != BRULION_BLOOD_STATUS_BUFFER_TOO_SMALL) {
            break;
        }
        if (needed == 0u || needed > (uint64_t)BRULION_RPC_MAX_CAP) {
            free(buf);
            out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
            return out->status;
        }
        size_t next_cap = (size_t)needed;
        char *grown = (char *)realloc(buf, next_cap + 1u);
        if (grown == NULL) {
            free(buf);
            out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
            return out->status;
        }
        buf = grown;
        cap = next_cap;
    }

    out->status = st;
    if (st == BRULION_BLOOD_STATUS_OK || st == BRULION_BLOOD_STATUS_RPC_ERROR) {
        size_t actual_len = needed <= (uint64_t)cap ? (size_t)needed : cap;
        buf[actual_len] = '\0';
        out->json = buf;
        out->len = actual_len;
        out->is_rpc_error = (st == BRULION_BLOOD_STATUS_RPC_ERROR);
        record_if_fail_closed(ctrl, command, out);
    } else {
        free(buf);
        out->json = NULL;
        out->len = 0u;
        out->is_rpc_error = false;
    }
    return st;
}

uint32_t brulion_gtk_controller_ui_action(
    BrulionGtkController *ctrl,
    const char *action_json,
    BrulionRpcResult *out
) {
    if (out != NULL) {
        brulion_rpc_result_init(out);
    }
    if (ctrl == NULL || !ctrl->session_open || action_json == NULL || out == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }

    size_t act_len = strlen(action_json);
    size_t cap = BRULION_RPC_INITIAL_CAP;
    char *buf = (char *)malloc(cap + 1u);
    if (buf == NULL) {
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    uint64_t needed = 0u;
    uint32_t st = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    for (unsigned int attempt = 0u; attempt < BRULION_TWO_PHASE_MAX_ATTEMPTS; ++attempt) {
        needed = 0u;
        st = brulion_blood_session_ui_action(
            ctrl->handle,
            (const uint8_t *)action_json,
            act_len,
            (uint8_t *)buf,
            cap,
            &needed
        );
        if (st != BRULION_BLOOD_STATUS_BUFFER_TOO_SMALL) {
            break;
        }
        if (needed == 0u || needed > (uint64_t)BRULION_RPC_MAX_CAP) {
            free(buf);
            out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
            return out->status;
        }
        size_t next_cap = (size_t)needed;
        char *grown = (char *)realloc(buf, next_cap + 1u);
        if (grown == NULL) {
            free(buf);
            out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
            return out->status;
        }
        buf = grown;
        cap = next_cap;
    }

    out->status = st;
    if (st == BRULION_BLOOD_STATUS_OK || st == BRULION_BLOOD_STATUS_RPC_ERROR) {
        size_t actual_len = needed <= (uint64_t)cap ? (size_t)needed : cap;
        buf[actual_len] = '\0';
        out->json = buf;
        out->len = actual_len;
        out->is_rpc_error = (st == BRULION_BLOOD_STATUS_RPC_ERROR);
    } else {
        free(buf);
        out->json = NULL;
        out->len = 0u;
        out->is_rpc_error = false;
    }
    return st;
}

uint32_t brulion_gtk_controller_ui_state(
    BrulionGtkController *ctrl,
    BrulionRpcResult *out
) {
    if (out != NULL) {
        brulion_rpc_result_init(out);
    }
    if (ctrl == NULL || !ctrl->session_open || out == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }

    uint8_t dummy = 0u;
    uint64_t needed = 0u;
    uint32_t st = brulion_blood_session_ui_state(ctrl->handle, &dummy, 0u, &needed);
    if (st != BRULION_BLOOD_STATUS_OK && st != BRULION_BLOOD_STATUS_BUFFER_TOO_SMALL) {
        out->status = st;
        return st;
    }
    if (needed > (uint64_t)BRULION_RPC_MAX_CAP) {
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    size_t cap = (size_t)needed;
    char *buf = (char *)malloc(cap + 1u);
    if (buf == NULL) {
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    uint64_t needed2 = 0u;
    st = brulion_blood_session_ui_state(ctrl->handle, (uint8_t *)buf, cap, &needed2);
    if (st != BRULION_BLOOD_STATUS_OK) {
        free(buf);
        out->status = st;
        return st;
    }
    size_t actual_len = needed2 <= (uint64_t)cap ? (size_t)needed2 : cap;
    buf[actual_len] = '\0';
    out->status = BRULION_BLOOD_STATUS_OK;
    out->json = buf;
    out->len = actual_len;
    out->is_rpc_error = false;
    return BRULION_BLOOD_STATUS_OK;
}

uint32_t brulion_gtk_i18n_translate(
    const char *locale,
    const char *key,
    uint64_t count,
    bool has_count,
    char **out_text
) {
    if (out_text != NULL) {
        *out_text = NULL;
    }
    if (locale == NULL || key == NULL || out_text == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }

    const uint8_t *loc_ptr = (const uint8_t *)locale;
    size_t loc_len = strlen(locale);
    const uint8_t *key_ptr = (const uint8_t *)key;
    size_t key_len = strlen(key);
    uint32_t flag = has_count ? 1u : 0u;

    uint8_t dummy = 0u;
    uint64_t needed = 0u;
    uint32_t st = brulion_blood_i18n_translate(
        loc_ptr, loc_len, key_ptr, key_len, count, flag, &dummy, 0u, &needed
    );
    if (st != BRULION_BLOOD_STATUS_OK && st != BRULION_BLOOD_STATUS_BUFFER_TOO_SMALL) {
        return st;
    }
    if (needed > (uint64_t)BRULION_RPC_MAX_CAP) {
        return BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    }

    size_t cap = (size_t)needed;
    char *buf = (char *)malloc(cap + 1u);
    if (buf == NULL) {
        return BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    }

    if (st == BRULION_BLOOD_STATUS_BUFFER_TOO_SMALL) {
        uint64_t needed2 = 0u;
        st = brulion_blood_i18n_translate(
            loc_ptr, loc_len, key_ptr, key_len, count, flag, (uint8_t *)buf, cap, &needed2
        );
        if (st != BRULION_BLOOD_STATUS_OK) {
            free(buf);
            return st;
        }
        size_t actual_len = needed2 <= (uint64_t)cap ? (size_t)needed2 : cap;
        buf[actual_len] = '\0';
        *out_text = buf;
        return BRULION_BLOOD_STATUS_OK;
    }
    buf[0] = '\0';
    *out_text = buf;
    return BRULION_BLOOD_STATUS_OK;
}

uint32_t brulion_gtk_controller_poll_events(
    BrulionGtkController *ctrl,
    BrulionRpcResult *out
) {
    if (out != NULL) {
        brulion_rpc_result_init(out);
    }
    if (ctrl == NULL || !ctrl->session_open || out == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }

    /* Two-phase sizing: probe exact size first (0-byte non-NULL buffer), then allocate & read. */
    uint8_t dummy = 0u;
    uint64_t needed = 0u;
    uint32_t st = brulion_blood_session_poll_events(ctrl->handle, &dummy, 0u, &needed);
    if (st != BRULION_BLOOD_STATUS_OK && st != BRULION_BLOOD_STATUS_BUFFER_TOO_SMALL) {
        out->status = st;
        return st;
    }
    if (needed > (uint64_t)BRULION_RPC_MAX_CAP) {
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    size_t cap = (size_t)needed;
    char *buf = (char *)malloc(cap + 1u);
    if (buf == NULL) {
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    if (st == BRULION_BLOOD_STATUS_BUFFER_TOO_SMALL) {
        uint64_t needed2 = 0u;
        st = brulion_blood_session_poll_events(ctrl->handle, (uint8_t *)buf, cap, &needed2);
        if (st != BRULION_BLOOD_STATUS_OK) {
            free(buf);
            out->status = st;
            return st;
        }
        size_t actual_len = needed2 <= (uint64_t)cap ? (size_t)needed2 : cap;
        buf[actual_len] = '\0';
        out->status = BRULION_BLOOD_STATUS_OK;
        out->json = buf;
        out->len = actual_len;
        out->is_rpc_error = false;
        return BRULION_BLOOD_STATUS_OK;
    }

    /* Empty / zero-length payload case (still return valid NUL-terminated buffer). */
    buf[0] = '\0';
    out->status = BRULION_BLOOD_STATUS_OK;
    out->json = buf;
    out->len = 0u;
    out->is_rpc_error = false;
    return BRULION_BLOOD_STATUS_OK;
}

static uint32_t rpc_with_single_string_field(
    BrulionGtkController *ctrl,
    const char *method,
    const char *field_name,
    const char *value,
    BrulionRpcResult *out
) {
    if (ctrl == NULL || method == NULL || field_name == NULL || value == NULL || out == NULL) {
        if (out != NULL) {
            brulion_rpc_result_init(out);
        }
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    char *esc = brulion_gtk_json_escape(value);
    if (esc == NULL) {
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    size_t payload_cap = strlen(field_name) + strlen(esc) + 16u;
    char *payload = (char *)malloc(payload_cap);
    if (payload == NULL) {
        free(esc);
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    (void)snprintf(payload, payload_cap, "{\"%s\":\"%s\"}", field_name, esc);
    uint32_t st = brulion_gtk_controller_rpc(ctrl, method, payload, out);
    free(payload);
    free(esc);
    return st;
}

static uint32_t rust_ffi_mirror_vault(
    BrulionGtkController *ctrl,
    const char *vault_path,
    bool allow_create_memory
);

uint32_t brulion_gtk_controller_vault_create(
    BrulionGtkController *ctrl,
    const char *vault_path,
    BrulionRpcResult *out
) {
    uint32_t st = rpc_with_single_string_field(ctrl, "vault.create", "path", vault_path, out);
    if (st == BRULION_BLOOD_STATUS_OK && ctrl != NULL) {
        if (vault_path == NULL || strcmp(ctrl->active_vault_path, vault_path) != 0) {
            ctrl->active_page_id[0] = '\0';
        }
        copy_cstr_bounded(ctrl->active_vault_path, sizeof(ctrl->active_vault_path), vault_path);
        if (brulion_gtk_controller_rust_ffi_attached(ctrl)) {
            uint32_t rst = rust_ffi_mirror_vault(ctrl, vault_path, !ctrl->is_disk_session);
            if (rst != BRULION_BLOOD_STATUS_OK) {
                return rst;
            }
        }
    }
    return st;
}

uint32_t brulion_gtk_controller_vault_open(
    BrulionGtkController *ctrl,
    const char *vault_path,
    BrulionRpcResult *out
) {
    uint32_t st = rpc_with_single_string_field(ctrl, "vault.open", "path", vault_path, out);
    if (st == BRULION_BLOOD_STATUS_OK && ctrl != NULL) {
        if (vault_path == NULL || strcmp(ctrl->active_vault_path, vault_path) != 0) {
            ctrl->active_page_id[0] = '\0';
        }
        copy_cstr_bounded(ctrl->active_vault_path, sizeof(ctrl->active_vault_path), vault_path);
        if (brulion_gtk_controller_rust_ffi_attached(ctrl)) {
            uint32_t rst = rust_ffi_mirror_vault(ctrl, vault_path, false);
            if (rst != BRULION_BLOOD_STATUS_OK) {
                return rst;
            }
        }
    }
    return st;
}

uint32_t brulion_gtk_controller_tree_list(
    BrulionGtkController *ctrl,
    BrulionRpcResult *out
) {
    return brulion_gtk_controller_rpc(ctrl, "tree.list", "{}", out);
}

uint32_t brulion_gtk_controller_page_create(
    BrulionGtkController *ctrl,
    const char *page_path,
    const char *content,
    BrulionRpcResult *out
) {
    if (ctrl == NULL || page_path == NULL || out == NULL) {
        if (out != NULL) {
            brulion_rpc_result_init(out);
        }
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    char *esc_path = brulion_gtk_json_escape(page_path);
    char *esc_content = brulion_gtk_json_escape(content != NULL ? content : "");
    if (esc_path == NULL || esc_content == NULL) {
        free(esc_path);
        free(esc_content);
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    size_t payload_cap = strlen(esc_path) + strlen(esc_content) + 48u;
    char *payload = (char *)malloc(payload_cap);
    if (payload == NULL) {
        free(esc_path);
        free(esc_content);
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    (void)snprintf(
        payload,
        payload_cap,
        "{\"path\":\"%s\",\"content\":\"%s\"}",
        esc_path,
        esc_content
    );
    uint32_t st = brulion_gtk_controller_rpc(ctrl, "page.create", payload, out);
    if (st == BRULION_BLOOD_STATUS_OK) {
        copy_cstr_bounded(ctrl->active_page_id, sizeof(ctrl->active_page_id), page_path);
    }
    free(payload);
    free(esc_path);
    free(esc_content);
    return st;
}

uint32_t brulion_gtk_controller_page_read(
    BrulionGtkController *ctrl,
    const char *page_id,
    BrulionRpcResult *out
) {
    if (ctrl == NULL || page_id == NULL || out == NULL) {
        if (out != NULL) {
            brulion_rpc_result_init(out);
        }
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }

    uint32_t st;
    if (brulion_gtk_is_encrypted_note_path(page_id)) {
        brulion_rpc_result_init(out);
        if (!ctrl->session_open) {
            return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
        }
        if (!brulion_gtk_controller_rust_ffi_attached(ctrl)) {
            return fail_closed_rpc_result(
                ctrl,
                "page.read",
                "{\"code\":\"delegate_rust_ffi\",\"message\":\"Encrypted .mdenc notes require audited Rust FFI\"}",
                out
            );
        }
        if (ctrl->is_disk_session && ctrl->active_vault_path[0] != '\0') {
            BrulionRpcResult ref_err;
            uint32_t ref_st = rust_ffi_mirror_vault_res(ctrl, ctrl->active_vault_path, false, &ref_err);
            if (ref_st != BRULION_BLOOD_STATUS_OK) {
                *out = ref_err;
                return ref_st;
            }
            brulion_rpc_result_free(&ref_err);
        }
        char *esc = brulion_gtk_json_escape(page_id);
        if (esc == NULL) {
            out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
            return out->status;
        }
        size_t payload_cap = strlen(esc) + 32u;
        char *payload = (char *)malloc(payload_cap);
        if (payload == NULL) {
            free(esc);
            out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
            return out->status;
        }
        (void)snprintf(payload, payload_cap, "{\"pageId\":\"%s\"}", esc);
        BrulionRustFfiState *rust = (BrulionRustFfiState *)ctrl->rust_ffi;
        st = rust_ffi_raw_call(rust, "page.read", payload, out);
        free(payload);
        free(esc);
    } else {
        st = rpc_with_single_string_field(ctrl, "page.read", "pageId", page_id, out);
    }

    if (st == BRULION_BLOOD_STATUS_OK) {
        copy_cstr_bounded(ctrl->active_page_id, sizeof(ctrl->active_page_id), page_id);
    }
    return st;
}

uint32_t brulion_gtk_controller_page_write(
    BrulionGtkController *ctrl,
    const char *page_id,
    const char *content,
    BrulionRpcResult *out
) {
    if (ctrl == NULL || page_id == NULL || content == NULL || out == NULL) {
        if (out != NULL) {
            brulion_rpc_result_init(out);
        }
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }

    if (brulion_gtk_is_encrypted_note_path(page_id)) {
        brulion_rpc_result_init(out);
        if (!ctrl->session_open) {
            return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
        }
        if (!brulion_gtk_controller_rust_ffi_attached(ctrl)) {
            return fail_closed_rpc_result(
                ctrl,
                "page.write",
                "{\"code\":\"delegate_rust_ffi\",\"message\":\"Encrypted .mdenc notes require audited Rust FFI\"}",
                out
            );
        }
    }

    char *esc_id = brulion_gtk_json_escape(page_id);
    char *esc_content = brulion_gtk_json_escape(content);
    if (esc_id == NULL || esc_content == NULL) {
        free(esc_id);
        free(esc_content);
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    size_t payload_cap = strlen(esc_id) + strlen(esc_content) + 48u;
    char *payload = (char *)malloc(payload_cap);
    if (payload == NULL) {
        brulion_gtk_secure_zero(esc_content, strlen(esc_content));
        free(esc_id);
        free(esc_content);
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    (void)snprintf(
        payload,
        payload_cap,
        "{\"pageId\":\"%s\",\"content\":\"%s\"}",
        esc_id,
        esc_content
    );
    uint32_t st;
    if (brulion_gtk_is_encrypted_note_path(page_id)) {
        BrulionRustFfiState *rust = (BrulionRustFfiState *)ctrl->rust_ffi;
        st = rust_ffi_raw_call(rust, "page.write", payload, out);
        brulion_gtk_secure_zero(payload, strlen(payload));
        brulion_gtk_secure_zero(esc_content, strlen(esc_content));
    } else {
        st = brulion_gtk_controller_rpc(ctrl, "page.write", payload, out);
    }
    free(payload);
    free(esc_id);
    free(esc_content);
    return st;
}

uint32_t brulion_gtk_controller_search(
    BrulionGtkController *ctrl,
    const char *query,
    BrulionRpcResult *out
) {
    return rpc_with_single_string_field(ctrl, "search.query", "query", query, out);
}

uint32_t brulion_gtk_controller_task_toggle(
    BrulionGtkController *ctrl,
    const char *page_id,
    uint64_t line_idx,
    BrulionRpcResult *out
) {
    if (ctrl == NULL || page_id == NULL || out == NULL) {
        if (out != NULL) {
            brulion_rpc_result_init(out);
        }
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    char *esc_id = brulion_gtk_json_escape(page_id);
    if (esc_id == NULL) {
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    size_t payload_cap = strlen(esc_id) + 64u;
    char *payload = (char *)malloc(payload_cap);
    if (payload == NULL) {
        free(esc_id);
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    (void)snprintf(
        payload,
        payload_cap,
        "{\"pageId\":\"%s\",\"lineIdx\":%" PRIu64 "}",
        esc_id,
        line_idx
    );
    uint32_t st = brulion_gtk_controller_rpc(ctrl, "tasks.toggle", payload, out);
    free(payload);
    free(esc_id);
    return st;
}

uint32_t brulion_gtk_controller_vim_feed(
    BrulionGtkController *ctrl,
    const char *initial_text_or_null,
    const char *keys,
    BrulionRpcResult *out
) {
    if (ctrl == NULL || keys == NULL || out == NULL) {
        if (out != NULL) {
            brulion_rpc_result_init(out);
        }
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    char *esc_keys = brulion_gtk_json_escape(keys);
    char *esc_text = initial_text_or_null != NULL ? brulion_gtk_json_escape(initial_text_or_null) : NULL;
    if (esc_keys == NULL || (initial_text_or_null != NULL && esc_text == NULL)) {
        free(esc_keys);
        free(esc_text);
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    size_t cap = strlen(esc_keys) + (esc_text != NULL ? strlen(esc_text) : 0u) + 64u;
    char *payload = (char *)malloc(cap);
    if (payload == NULL) {
        free(esc_keys);
        free(esc_text);
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    if (esc_text != NULL) {
        (void)snprintf(payload, cap, "{\"text\":\"%s\",\"keys\":\"%s\"}", esc_text, esc_keys);
    } else {
        (void)snprintf(payload, cap, "{\"keys\":\"%s\"}", esc_keys);
    }

    uint32_t st = brulion_gtk_controller_rpc(ctrl, "vim.feed", payload, out);
    if (st == BRULION_BLOOD_STATUS_OK && out->json != NULL) {
        char mode_buf[32];
        if (brulion_gtk_json_extract_string(out->json, "mode", mode_buf, sizeof(mode_buf))) {
            copy_cstr_bounded(ctrl->vim_mode_label, sizeof(ctrl->vim_mode_label), mode_buf);
        }
    }
    free(payload);
    free(esc_keys);
    free(esc_text);
    return st;
}

uint32_t brulion_gtk_controller_vim_reset(
    BrulionGtkController *ctrl,
    const char *initial_text_or_null,
    BrulionRpcResult *out
) {
    if (ctrl == NULL || out == NULL) {
        if (out != NULL) {
            brulion_rpc_result_init(out);
        }
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    uint32_t st;
    if (initial_text_or_null != NULL) {
        st = rpc_with_single_string_field(ctrl, "vim.reset", "text", initial_text_or_null, out);
    } else {
        st = brulion_gtk_controller_rpc(ctrl, "vim.reset", "{}", out);
    }
    if (st == BRULION_BLOOD_STATUS_OK) {
        copy_cstr_bounded(ctrl->vim_mode_label, sizeof(ctrl->vim_mode_label), "NORMAL");
    }
    return st;
}

uint32_t brulion_gtk_controller_window_hold(
    BrulionGtkController *ctrl,
    const char *window_id,
    const char *reason,
    const char *dirty_path,
    BrulionRpcResult *out
) {
    if (ctrl == NULL || window_id == NULL || out == NULL) {
        if (out != NULL) {
            brulion_rpc_result_init(out);
        }
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    char *ew = brulion_gtk_json_escape(window_id);
    char *er = brulion_gtk_json_escape(reason != NULL ? reason : "unsaved");
    char *ep = brulion_gtk_json_escape(dirty_path != NULL ? dirty_path : "");
    if (ew == NULL || er == NULL || ep == NULL) {
        free(ew);
        free(er);
        free(ep);
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }
    size_t cap = strlen(ew) + strlen(er) + strlen(ep) + 96u;
    char *payload = (char *)malloc(cap);
    if (payload == NULL) {
        free(ew);
        free(er);
        free(ep);
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }
    (void)snprintf(
        payload,
        cap,
        "{\"action\":\"window_hold\",\"window_id\":\"%s\",\"reason\":\"%s\",\"dirty_path\":\"%s\"}",
        ew,
        er,
        ep
    );
    uint32_t st = brulion_gtk_controller_ui_action(ctrl, payload, out);
    free(payload);
    free(ew);
    free(er);
    free(ep);
    return st;
}

uint32_t brulion_gtk_controller_window_release(
    BrulionGtkController *ctrl,
    const char *window_id,
    BrulionRpcResult *out
) {
    if (ctrl == NULL || window_id == NULL || out == NULL) {
        if (out != NULL) {
            brulion_rpc_result_init(out);
        }
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    char *ew = brulion_gtk_json_escape(window_id);
    if (ew == NULL) {
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }
    size_t cap = strlen(ew) + 64u;
    char *payload = (char *)malloc(cap);
    if (payload == NULL) {
        free(ew);
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }
    (void)snprintf(payload, cap, "{\"action\":\"window_release\",\"window_id\":\"%s\"}", ew);
    uint32_t st = brulion_gtk_controller_ui_action(ctrl, payload, out);
    free(payload);
    free(ew);
    return st;
}

uint32_t brulion_gtk_controller_window_request_close(
    BrulionGtkController *ctrl,
    const char *window_id,
    bool force_discard,
    BrulionRpcResult *out
) {
    if (ctrl == NULL || window_id == NULL || out == NULL) {
        if (out != NULL) {
            brulion_rpc_result_init(out);
        }
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    char *ew = brulion_gtk_json_escape(window_id);
    if (ew == NULL) {
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }
    size_t cap = strlen(ew) + 96u;
    char *payload = (char *)malloc(cap);
    if (payload == NULL) {
        free(ew);
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }
    (void)snprintf(
        payload,
        cap,
        "{\"action\":\"window_request_close\",\"window_id\":\"%s\",\"force_discard\":%s}",
        ew,
        force_discard ? "true" : "false"
    );
    uint32_t st = brulion_gtk_controller_ui_action(ctrl, payload, out);
    free(payload);
    free(ew);
    return st;
}

static uint32_t agent_stream_two_str_action(
    BrulionGtkController *ctrl,
    const char *action,
    const char *thread_id,
    const char *field,
    const char *val,
    BrulionRpcResult *out
) {
    if (ctrl == NULL || action == NULL || thread_id == NULL || field == NULL || out == NULL) {
        if (out != NULL) {
            brulion_rpc_result_init(out);
        }
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    char *et = brulion_gtk_json_escape(thread_id);
    char *ev = brulion_gtk_json_escape(val != NULL ? val : "");
    if (et == NULL || ev == NULL) {
        free(et);
        free(ev);
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }
    size_t cap = strlen(action) + strlen(et) + strlen(field) + strlen(ev) + 96u;
    char *payload = (char *)malloc(cap);
    if (payload == NULL) {
        free(et);
        free(ev);
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }
    (void)snprintf(
        payload,
        cap,
        "{\"action\":\"%s\",\"thread_id\":\"%s\",\"%s\":\"%s\"}",
        action,
        et,
        field,
        ev
    );
    uint32_t st = brulion_gtk_controller_ui_action(ctrl, payload, out);
    free(payload);
    free(et);
    free(ev);
    return st;
}

uint32_t brulion_gtk_controller_agent_stream_start(
    BrulionGtkController *ctrl,
    const char *thread_id,
    const char *prompt,
    BrulionRpcResult *out
) {
    return agent_stream_two_str_action(ctrl, "agent_stream_start", thread_id, "prompt", prompt, out);
}

uint32_t brulion_gtk_controller_agent_stream_delta(
    BrulionGtkController *ctrl,
    const char *thread_id,
    const char *delta,
    BrulionRpcResult *out
) {
    return agent_stream_two_str_action(ctrl, "agent_stream_delta", thread_id, "delta", delta, out);
}

uint32_t brulion_gtk_controller_agent_stream_finish(
    BrulionGtkController *ctrl,
    const char *thread_id,
    const char *error_msg,
    BrulionRpcResult *out
) {
    return agent_stream_two_str_action(ctrl, "agent_stream_finish", thread_id, "error", error_msg, out);
}

uint32_t brulion_gtk_controller_agent_stream_state(
    BrulionGtkController *ctrl,
    const char *thread_id,
    BrulionRpcResult *out
) {
    if (ctrl == NULL || thread_id == NULL || out == NULL) {
        if (out != NULL) {
            brulion_rpc_result_init(out);
        }
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    char *et = brulion_gtk_json_escape(thread_id);
    if (et == NULL) {
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }
    size_t cap = strlen(et) + 64u;
    char *payload = (char *)malloc(cap);
    if (payload == NULL) {
        free(et);
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }
    (void)snprintf(payload, cap, "{\"action\":\"agent_stream_state\",\"thread_id\":\"%s\"}", et);
    uint32_t st = brulion_gtk_controller_ui_action(ctrl, payload, out);
    free(payload);
    free(et);
    return st;
}

bool brulion_gtk_controller_verify_crypto_tcb(
    BrulionGtkController *ctrl,
    BrulionRpcResult *out_detail
) {
    if (out_detail != NULL) {
        brulion_rpc_result_init(out_detail);
    }
    if (ctrl == NULL || !ctrl->session_open) {
        return false;
    }

    /* Preserve any prior runtime host error so the expected raw-Blood fail-closed probe
     * neither leaves a stale `lock.status -> delegate_rust_ffi` error nor hides a real error. */
    char prev_code[sizeof(ctrl->last_host_error_code)];
    char prev_detail[sizeof(ctrl->last_host_error_detail)];
    copy_cstr_bounded(prev_code, sizeof(prev_code), ctrl->last_host_error_code);
    copy_cstr_bounded(prev_detail, sizeof(prev_detail), ctrl->last_host_error_detail);

    /* Always verify raw Blood itself refuses crypto & lock RPCs (fail-closed TCB boundary). */
    BrulionRpcResult enc_res;
    brulion_rpc_result_init(&enc_res);
    uint32_t st_enc = brulion_gtk_controller_raw_blood_rpc(ctrl, "encryption.status", "{}", &enc_res);

    BrulionRpcResult lock_res;
    brulion_rpc_result_init(&lock_res);
    uint32_t st_lock = brulion_gtk_controller_raw_blood_rpc(ctrl, "lock.status", "{}", &lock_res);

    bool enc_delegated = (st_enc == BRULION_BLOOD_STATUS_RPC_ERROR)
        && enc_res.is_rpc_error
        && enc_res.json != NULL
        && strstr(enc_res.json, "delegate_rust_ffi") != NULL;

    bool lock_delegated = (st_lock == BRULION_BLOOD_STATUS_RPC_ERROR)
        && lock_res.is_rpc_error
        && lock_res.json != NULL
        && strstr(lock_res.json, "delegate_rust_ffi") != NULL;

    bool ok = enc_delegated && lock_delegated;

    /* When audited Rust FFI is attached, verify routed lock.status succeeds live on Rust. */
    if (ok && brulion_gtk_controller_rust_ffi_attached(ctrl)) {
        BrulionRpcResult rust_lock;
        brulion_rpc_result_init(&rust_lock);
        uint32_t st_rust = brulion_gtk_controller_rpc(ctrl, "lock.status", "{}", &rust_lock);
        ok = (st_rust == BRULION_BLOOD_STATUS_OK) && rust_lock.json != NULL;
        brulion_rpc_result_free(&rust_lock);
    }

    ctrl->crypto_tcb_verified = ok;
    if (ok) {
        copy_cstr_bounded(ctrl->last_host_error_code, sizeof(ctrl->last_host_error_code), prev_code);
        copy_cstr_bounded(ctrl->last_host_error_detail, sizeof(ctrl->last_host_error_detail), prev_detail);
    }

    if (out_detail != NULL) {
        /* Transfer ownership of raw Blood enc_res to caller for banner / diagnostics. */
        *out_detail = enc_res;
        brulion_rpc_result_init(&enc_res);
    }

    brulion_rpc_result_free(&enc_res);
    brulion_rpc_result_free(&lock_res);
    return ok;
}

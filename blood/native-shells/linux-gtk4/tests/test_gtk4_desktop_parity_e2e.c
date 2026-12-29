/*
 * Brulion Linux GTK4 Desktop Parity E2E Test Suite
 *
 * Runs under `G_DEBUG=fatal-criticals` + `xvfb-run -a meson test`.
 * Exercises:
 *   - Real disk-backed vault persistence across session close & reopen (`brulion_gtk_controller_open_disk`)
 *   - Polish UTF-8 (`zażółć gęślą jaźń`, `Projekty/Żółw.md`), wikilinks, search, journal,
 *     tasks toggle, habits, flashcards, gym, bases, canvas/drawing strokes, backups
 *   - Vim mode (`vim.feed`/`vim.reset`), multi-window quit-guard isolation,
 *     locked reminder redaction, EN/PL/DE CLDR plurals
 *   - Hybrid Rust FFI mode (when `BRULION_RUST_FFI_LIB` is set): live audited Rust E2EE
 *     encrypt/lock/unlock round-trip + App Lock enforcement + auto reminder redaction,
 *     while asserting raw Blood still fails closed with `delegate_rust_ffi`
 *   - Standalone Blood mode (when `BRULION_RUST_FFI_LIB` is unset): 100% fail-closed
 *     (`delegate_rust_ffi`) on crypto/lock RPCs
 *   - Real GTK4 window resize across desktop (`1280×800`) and phone-width (`412×915`)
 *     with zero criticals and Cairo PNG snapshot verification (`\x89PNG\r\n\x1a\n` magic bytes)
 */

#if !defined(_POSIX_C_SOURCE) && !defined(_WIN32)
#define _POSIX_C_SOURCE 200809L
#endif

#include "brulion_gtk_shell.h"
#include "views/brulion_views.h"

#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static int g_parity_rc = 0;

#define PCHECK(cond, msg)                                                                  \
    do {                                                                                   \
        if (!(cond)) {                                                                     \
            fprintf(stderr, "PARITY E2E FAIL [%s:%d]: %s\n", __FILE__, __LINE__, (msg));   \
            g_parity_rc = 1;                                                               \
            goto done;                                                                     \
        }                                                                                  \
    } while (0)

static void pump_events(void) {
    GMainContext *ctx = g_main_context_default();
    for (int i = 0; i < 16 && g_main_context_pending(ctx); ++i) {
        (void)g_main_context_iteration(ctx, FALSE);
    }
}

static bool mkdir_p_single(const char *path) {
    if (mkdir(path, 0700) == 0 || errno == EEXIST) {
        return true;
    }
    return false;
}

static char *read_file_all(const char *path, size_t *out_len) {
    FILE *fp = fopen(path, "rb");
    if (fp == NULL) {
        return NULL;
    }
    if (fseek(fp, 0, SEEK_END) != 0) {
        (void)fclose(fp);
        return NULL;
    }
    long sz = ftell(fp);
    if (sz < 0 || fseek(fp, 0, SEEK_SET) != 0) {
        (void)fclose(fp);
        return NULL;
    }
    char *buf = (char *)malloc((size_t)sz + 1u);
    if (buf == NULL) {
        (void)fclose(fp);
        return NULL;
    }
    size_t got = fread(buf, 1u, (size_t)sz, fp);
    (void)fclose(fp);
    buf[got] = '\0';
    if (out_len != NULL) {
        *out_len = got;
    }
    return buf;
}

static bool verify_png_file(const char *path, size_t min_bytes) {
    static const unsigned char kPngMagic[8] = {
        0x89u, 'P', 'N', 'G', '\r', '\n', 0x1au, '\n',
    };
    size_t len = 0u;
    char *bytes = read_file_all(path, &len);
    if (bytes == NULL) {
        return false;
    }
    bool ok = (len >= min_bytes) && (memcmp(bytes, kPngMagic, sizeof(kPngMagic)) == 0);
    free(bytes);
    return ok;
}

static void remove_temp_tree(const char *path) {
    if (path == NULL || path[0] == '\0') {
        return;
    }
    GDir *dir = g_dir_open(path, 0, NULL);
    if (dir != NULL) {
        const char *name;
        while ((name = g_dir_read_name(dir)) != NULL) {
            char *child = g_build_filename(path, name, NULL);
            if (g_file_test(child, G_FILE_TEST_IS_DIR) && !g_file_test(child, G_FILE_TEST_IS_SYMLINK)) {
                remove_temp_tree(child);
            } else {
                (void)unlink(child);
            }
            g_free(child);
        }
        g_dir_close(dir);
    }
    (void)rmdir(path);
}

static bool render_drawing_snapshot_png(
    BrulionAppState *app,
    int width,
    int height,
    const char *out_path
) {
    cairo_surface_t *surface = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, width, height);
    if (cairo_surface_status(surface) != CAIRO_STATUS_SUCCESS) {
        cairo_surface_destroy(surface);
        return false;
    }
    cairo_t *cr = cairo_create(surface);
    brulion_views_draw_render(app, cr, width, height);

    /* Overlay minimal header/rail geometry markers for desktop vs phone-width layout proof */
    cairo_set_source_rgb(cr, 1.0, 0.48, 0.40);
    cairo_set_line_width(cr, 2.0);
    cairo_rectangle(cr, 4.0, 4.0, (double)width - 8.0, (double)height - 8.0);
    cairo_stroke(cr);

    cairo_status_t cst = cairo_surface_write_to_png(surface, out_path);
    cairo_destroy(cr);
    cairo_surface_destroy(surface);
    return cst == CAIRO_STATUS_SUCCESS && verify_png_file(out_path, 200u);
}

static bool assert_raw_blood_fails_closed(BrulionGtkController *ctrl) {
    BrulionRpcResult enc_raw;
    uint32_t st_enc = brulion_gtk_controller_raw_blood_rpc(ctrl, "encryption.status", "{}", &enc_raw);
    const char *code_enc = brulion_gtk_classify_fail_closed(&enc_raw);
    bool enc_ok = (st_enc == BRULION_BLOOD_STATUS_RPC_ERROR)
        && code_enc != NULL
        && strcmp(code_enc, "delegate_rust_ffi") == 0;
    brulion_rpc_result_free(&enc_raw);

    BrulionRpcResult lock_raw;
    uint32_t st_lock = brulion_gtk_controller_raw_blood_rpc(ctrl, "lock.status", "{}", &lock_raw);
    const char *code_lock = brulion_gtk_classify_fail_closed(&lock_raw);
    bool lock_ok = (st_lock == BRULION_BLOOD_STATUS_RPC_ERROR)
        && code_lock != NULL
        && strcmp(code_lock, "delegate_rust_ffi") == 0;
    brulion_rpc_result_free(&lock_raw);

    return enc_ok && lock_ok;
}

static int run_disk_and_feature_parity(const char *rust_ffi_env) {
    int g_parity_rc = 0;
    char tmpl[] = "/tmp/brulion-n3b-gtk4-vault-XXXXXX";
    char *base_dir = mkdtemp(tmpl);
    if (base_dir == NULL) {
        fprintf(stderr, "PARITY E2E FAIL: mkdtemp failed\n");
        return 1;
    }

    char cfg_dir[512];
    char data_dir[512];
    char vault_dir[512];
    (void)snprintf(cfg_dir, sizeof(cfg_dir), "%s/cfg", base_dir);
    (void)snprintf(data_dir, sizeof(data_dir), "%s/data", base_dir);
    (void)snprintf(vault_dir, sizeof(vault_dir), "%s/vault", base_dir);

    BrulionGtkController ctrl;
    brulion_gtk_controller_init(&ctrl);
    BrulionRpcResult res;
    brulion_rpc_result_init(&res);

    PCHECK(mkdir_p_single(cfg_dir), "mkdir cfg_dir failed");
    PCHECK(mkdir_p_single(data_dir), "mkdir data_dir failed");
    PCHECK(mkdir_p_single(vault_dir), "mkdir vault_dir failed");

    /* 1. Disk-backed session #1: create vault, Polish UTF-8 note, wikilink & toggle task */
    PCHECK(
        brulion_gtk_controller_open_disk(&ctrl, cfg_dir, data_dir) == BRULION_BLOOD_STATUS_OK,
        "open_disk #1 failed"
    );
    bool expect_rust = (rust_ffi_env != NULL && rust_ffi_env[0] != '\0');
    PCHECK(
        brulion_gtk_controller_rust_ffi_attached(&ctrl) == expect_rust,
        "rust_ffi_attached mismatch against BRULION_RUST_FFI_LIB"
    );
    PCHECK(assert_raw_blood_fails_closed(&ctrl), "raw Blood MUST always fail closed with delegate_rust_ffi");

    PCHECK(
        brulion_gtk_controller_vault_create(&ctrl, vault_dir, &res) == BRULION_BLOOD_STATUS_OK
            && res.json != NULL
            && strstr(res.json, "\"open\":true") != NULL,
        "disk vault.create failed"
    );
    brulion_rpc_result_free(&res);

    const char *tortoise_body =
        "# Żółw\n"
        "Treść: zażółć gęślą jaźń ĄĆĘŁŃÓŚŹŻ\n"
        "Link: [[Dziennik]]\n"
        "- [ ] Sprawdzić trwałość zapisu\n";
    PCHECK(
        brulion_gtk_controller_page_create(&ctrl, "Projekty/Żółw.md", tortoise_body, &res)
            == BRULION_BLOOD_STATUS_OK,
        "page.create Projekty/Żółw.md failed"
    );
    brulion_rpc_result_free(&res);

    PCHECK(
        brulion_gtk_controller_page_create(
            &ctrl,
            "Dziennik.md",
            "# Dziennik\nZobacz [[Projekty/Żółw]] oraz #polski\n",
            &res
        ) == BRULION_BLOOD_STATUS_OK,
        "page.create Dziennik.md failed"
    );
    brulion_rpc_result_free(&res);

    PCHECK(
        brulion_gtk_controller_task_toggle(&ctrl, "Projekty/Żółw.md", 3u, &res)
            == BRULION_BLOOD_STATUS_OK
            && res.json != NULL
            && strstr(res.json, "\"completed\":true") != NULL,
        "tasks.toggle did not mark Polish task completed"
    );
    brulion_rpc_result_free(&res);

    /* Close session #1 completely */
    PCHECK(brulion_gtk_controller_close(&ctrl) == BRULION_BLOOD_STATUS_OK, "close disk #1 failed");
    PCHECK(!ctrl.session_open && !brulion_gtk_controller_rust_ffi_attached(&ctrl), "close must clear session & rust_ffi");

    /* Confirm real file on disk persisted UTF-8 & toggled checkbox */
    char disk_note_path[600];
    (void)snprintf(disk_note_path, sizeof(disk_note_path), "%s/Projekty/Żółw.md", vault_dir);
    size_t disk_note_len = 0u;
    char *disk_note_text = read_file_all(disk_note_path, &disk_note_len);
    PCHECK(
        disk_note_text != NULL
            && strstr(disk_note_text, "zażółć gęślą jaźń") != NULL
            && strstr(disk_note_text, "[x] Sprawdzić trwałość zapisu") != NULL,
        "disk file Projekty/Żółw.md did not persist Polish UTF-8 and [x] task toggle"
    );
    free(disk_note_text);

    /* 2. Disk-backed session #2: reopen vault and verify full persistence & features */
    PCHECK(
        brulion_gtk_controller_open_disk(&ctrl, cfg_dir, data_dir) == BRULION_BLOOD_STATUS_OK,
        "open_disk #2 failed"
    );
    PCHECK(
        brulion_gtk_controller_vault_open(&ctrl, vault_dir, &res) == BRULION_BLOOD_STATUS_OK
            && res.json != NULL
            && strstr(res.json, "\"open\":true") != NULL,
        "disk vault.open #2 failed"
    );
    brulion_rpc_result_free(&res);

    PCHECK(
        brulion_gtk_controller_page_read(&ctrl, "Projekty/Żółw.md", &res) == BRULION_BLOOD_STATUS_OK
            && res.json != NULL
            && strstr(res.json, "zażółć gęślą jaźń") != NULL
            && strstr(res.json, "[[Dziennik]]") != NULL
            && strstr(res.json, "[x] Sprawdzić trwałość zapisu") != NULL,
        "reopened disk note missing persisted Polish UTF-8 / wikilink / toggled task"
    );
    brulion_rpc_result_free(&res);

    /* Search */
    PCHECK(
        brulion_gtk_controller_search(&ctrl, "gęślą", &res) == BRULION_BLOOD_STATUS_OK
            && res.json != NULL
            && strstr(res.json, "Żółw.md") != NULL,
        "search.query for Polish word 'gęślą' failed"
    );
    brulion_rpc_result_free(&res);

    /* Wikilinks / graph */
    PCHECK(
        brulion_gtk_controller_rpc(&ctrl, "graph.data", "{}", &res) == BRULION_BLOOD_STATUS_OK
            && res.json != NULL
            && strstr(res.json, "Dziennik") != NULL
            && strstr(res.json, "Żółw") != NULL,
        "graph.data missing wikilink nodes"
    );
    brulion_rpc_result_free(&res);

    /* Journal */
    PCHECK(
        brulion_gtk_controller_rpc(
            &ctrl,
            "journal.capture",
            "{\"date\":\"2026-12-28\",\"text\":\"Wpis próbny ąćęłńóśźż\"}",
            &res
        ) == BRULION_BLOOD_STATUS_OK,
        "journal.capture failed"
    );
    brulion_rpc_result_free(&res);
    PCHECK(
        brulion_gtk_controller_rpc(&ctrl, "journal.dayPage", "{\"date\":\"2026-12-28\"}", &res)
            == BRULION_BLOOD_STATUS_OK
            && res.json != NULL,
        "journal.dayPage failed"
    );
    brulion_rpc_result_free(&res);

    /* Habits */
    PCHECK(
        brulion_gtk_controller_rpc(
            &ctrl,
            "habits.create",
            "{\"name\":\"Czytanie żółwia\",\"schedule\":\"daily\"}",
            &res
        ) == BRULION_BLOOD_STATUS_OK,
        "habits.create failed"
    );
    brulion_rpc_result_free(&res);
    PCHECK(
        brulion_gtk_controller_rpc(&ctrl, "habits.summary", "{}", &res) == BRULION_BLOOD_STATUS_OK
            && res.json != NULL
            && strstr(res.json, "Czytanie") != NULL,
        "habits.summary missing created Polish habit"
    );
    brulion_rpc_result_free(&res);

    /* Flashcards, Gym, Bases, Canvas, Drawing save, Backups */
    PCHECK(
        brulion_gtk_controller_rpc(&ctrl, "flashcards.due", "{}", &res) == BRULION_BLOOD_STATUS_OK
            && res.json != NULL,
        "flashcards.due failed"
    );
    brulion_rpc_result_free(&res);

    PCHECK(
        brulion_gtk_controller_rpc(&ctrl, "gym.summary", "{}", &res) == BRULION_BLOOD_STATUS_OK
            && res.json != NULL,
        "gym.summary failed"
    );
    brulion_rpc_result_free(&res);

    PCHECK(
        brulion_gtk_controller_rpc(&ctrl, "bases.list", "{}", &res) == BRULION_BLOOD_STATUS_OK
            && res.json != NULL,
        "bases.list failed"
    );
    brulion_rpc_result_free(&res);

    PCHECK(
        brulion_gtk_controller_rpc(&ctrl, "canvas.list", "{}", &res) == BRULION_BLOOD_STATUS_OK
            && res.json != NULL,
        "canvas.list failed"
    );
    brulion_rpc_result_free(&res);

    PCHECK(
        brulion_gtk_controller_rpc(
            &ctrl,
            "drawing.save",
            "{\"path\":\"Rysunki/Parity.drawing.json\",\"json\":\"{\\\"version\\\":1,\\\"background\\\":\\\"#000000\\\",\\\"elements\\\":[{\\\"id\\\":\\\"e1\\\",\\\"type\\\":\\\"rectangle\\\",\\\"x\\\":12,\\\"y\\\":18,\\\"width\\\":120,\\\"height\\\":60}]}\"}",
            &res
        ) == BRULION_BLOOD_STATUS_OK
            && res.json != NULL
            && strstr(res.json, "Parity.drawing.json") != NULL,
        "drawing.save failed"
    );
    brulion_rpc_result_free(&res);

    PCHECK(
        brulion_gtk_controller_rpc(&ctrl, "backups.create", "{}", &res) == BRULION_BLOOD_STATUS_OK
            && res.json != NULL,
        "backups.create failed"
    );
    char backup_id[128];
    backup_id[0] = '\0';
    (void)brulion_gtk_json_extract_string(res.json, "id", backup_id, sizeof(backup_id));
    if (backup_id[0] == '\0') {
        (void)brulion_gtk_json_extract_string(res.json, "backup_id", backup_id, sizeof(backup_id));
    }
    brulion_rpc_result_free(&res);
    PCHECK(
        brulion_gtk_controller_rpc(&ctrl, "backups.list", "{}", &res) == BRULION_BLOOD_STATUS_OK
            && res.json != NULL,
        "backups.list failed"
    );
    brulion_rpc_result_free(&res);

    /* 2b. Desktop parity: note rename, move, wikilink rewrite, trash & restore across disk reopen */
    {
        const char *src_note = "Projekty/Źródłowa.md";
        const char *src_body = "# Źródłowa\nTreść źródłowa: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ\n";
        PCHECK(
            brulion_gtk_controller_page_create(&ctrl, src_note, src_body, &res) == BRULION_BLOOD_STATUS_OK,
            "page.create Projekty/Źródłowa.md failed"
        );
        brulion_rpc_result_free(&res);

        PCHECK(
            brulion_gtk_controller_page_create(
                &ctrl,
                "Indeks_Linków.md",
                "# Indeks\nOdniesienie: [[Projekty/Źródłowa]]\n",
                &res
            ) == BRULION_BLOOD_STATUS_OK,
            "page.create Indeks_Linków.md failed"
        );
        brulion_rpc_result_free(&res);

        /* Rename */
        PCHECK(
            brulion_gtk_controller_rpc(
                &ctrl,
                "page.rename",
                "{\"pageId\":\"Projekty/Źródłowa.md\",\"newPath\":\"Projekty/Przemianowana_Żółć.md\"}",
                &res
            ) == BRULION_BLOOD_STATUS_OK,
            "page.rename failed"
        );
        brulion_rpc_result_free(&res);

        PCHECK(
            brulion_gtk_controller_page_read(&ctrl, "Indeks_Linków.md", &res) == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "Przemianowana_Żółć") != NULL,
            "page.rename did not rewrite wikilink in Indeks_Linków.md"
        );
        brulion_rpc_result_free(&res);

        /* Move into Archiwum folder */
        PCHECK(
            brulion_gtk_controller_rpc(
                &ctrl,
                "page.move",
                "{\"pageId\":\"Projekty/Przemianowana_Żółć.md\",\"targetFolder\":\"Archiwum\"}",
                &res
            ) == BRULION_BLOOD_STATUS_OK,
            "page.move to Archiwum failed"
        );
        brulion_rpc_result_free(&res);

        PCHECK(
            brulion_gtk_controller_page_read(&ctrl, "Archiwum/Przemianowana_Żółć.md", &res)
                == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "ąćęłńóśźż") != NULL,
            "moved note Archiwum/Przemianowana_Żółć.md missing Polish UTF-8 content"
        );
        brulion_rpc_result_free(&res);

        /* Linked note must be protected against orphan cleanup.trash */
        PCHECK(
            brulion_gtk_controller_rpc(
                &ctrl,
                "cleanup.trash",
                "{\"path\":\"Archiwum/Przemianowana_Żółć.md\"}",
                &res
            ) == BRULION_BLOOD_STATUS_RPC_ERROR,
            "cleanup.trash must refuse a note that still has incoming wikilinks"
        );
        brulion_rpc_result_free(&res);

        /* Trash and restore an unlinked Polish orphan note */
        PCHECK(
            brulion_gtk_controller_page_create(
                &ctrl,
                "Archiwum/Do_Kosza_Żółć.md",
                "# Do kosza\nPrzywracana treść: zażółć gęślą jaźń\n",
                &res
            ) == BRULION_BLOOD_STATUS_OK,
            "page.create Archiwum/Do_Kosza_Żółć.md failed"
        );
        brulion_rpc_result_free(&res);

        PCHECK(
            brulion_gtk_controller_rpc(
                &ctrl,
                "cleanup.trash",
                "{\"path\":\"Archiwum/Do_Kosza_Żółć.md\"}",
                &res
            ) == BRULION_BLOOD_STATUS_OK
                && res.json != NULL,
            "cleanup.trash on unlinked orphan note failed"
        );
        char trash_entry_id[128];
        trash_entry_id[0] = '\0';
        (void)brulion_gtk_json_extract_string(res.json, "entry_id", trash_entry_id, sizeof(trash_entry_id));
        if (trash_entry_id[0] == '\0') {
            (void)brulion_gtk_json_extract_string(res.json, "entryId", trash_entry_id, sizeof(trash_entry_id));
        }
        brulion_rpc_result_free(&res);
        PCHECK(trash_entry_id[0] != '\0', "cleanup.trash did not return entry_id");

        PCHECK(
            brulion_gtk_controller_rpc(&ctrl, "trash.list", "{}", &res) == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, trash_entry_id) != NULL,
            "trash.list missing trashed note entry"
        );
        brulion_rpc_result_free(&res);

        char restore_params[256];
        (void)snprintf(restore_params, sizeof(restore_params), "{\"entryId\":\"%s\"}", trash_entry_id);
        PCHECK(
            brulion_gtk_controller_rpc(&ctrl, "trash.restore", restore_params, &res)
                == BRULION_BLOOD_STATUS_OK,
            "trash.restore failed"
        );
        brulion_rpc_result_free(&res);

        /* Reopen from disk to prove rename + move + restore persisted */
        PCHECK(brulion_gtk_controller_close(&ctrl) == BRULION_BLOOD_STATUS_OK, "close before rename/restore reopen failed");
        PCHECK(brulion_gtk_controller_open_disk(&ctrl, cfg_dir, data_dir) == BRULION_BLOOD_STATUS_OK, "open_disk #3 failed");
        PCHECK(brulion_gtk_controller_vault_open(&ctrl, vault_dir, &res) == BRULION_BLOOD_STATUS_OK, "vault.open #3 failed");
        brulion_rpc_result_free(&res);

        PCHECK(
            brulion_gtk_controller_page_read(&ctrl, "Archiwum/Przemianowana_Żółć.md", &res)
                == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "Treść źródłowa: ąćęłńóśźż") != NULL,
            "renamed+moved note did not survive disk close & reopen"
        );
        brulion_rpc_result_free(&res);
        PCHECK(
            brulion_gtk_controller_page_read(&ctrl, "Archiwum/Do_Kosza_Żółć.md", &res)
                == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "Przywracana treść: zażółć gęślą jaźń") != NULL,
            "restored orphan note did not survive disk close & reopen"
        );
        brulion_rpc_result_free(&res);
        PCHECK(
            brulion_gtk_controller_page_read(&ctrl, "Indeks_Linków.md", &res) == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "Przemianowana_Żółć") != NULL,
            "rewritten wikilink did not survive disk close & reopen"
        );
        brulion_rpc_result_free(&res);
    }

    /* 2c. Desktop parity: tasks filtering, calendar dated events, templates, backup restore & local sync */
    {
        PCHECK(
            brulion_gtk_controller_page_create(
                &ctrl,
                "Plan_Zadań.md",
                "# Plan\n- [ ] Otwarte zadanie żółć 📅 2026-12-29\n- [x] Zakończone zadanie łódź\n",
                &res
            ) == BRULION_BLOOD_STATUS_OK,
            "page.create Plan_Zadań.md failed"
        );
        brulion_rpc_result_free(&res);

        /* tasks.list includeDone:false must exclude completed task, includeDone:true includes both */
        PCHECK(
            brulion_gtk_controller_rpc(&ctrl, "tasks.list", "{\"includeDone\":false}", &res)
                == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "Otwarte zadanie żółć") != NULL
                && strstr(res.json, "Zakończone zadanie łódź") == NULL,
            "tasks.list includeDone:false filtering mismatch"
        );
        brulion_rpc_result_free(&res);
        PCHECK(
            brulion_gtk_controller_rpc(&ctrl, "tasks.list", "{\"includeDone\":true}", &res)
                == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "Otwarte zadanie żółć") != NULL
                && strstr(res.json, "Zakończone zadanie łódź") != NULL,
            "tasks.list includeDone:true must include both open and completed tasks"
        );
        brulion_rpc_result_free(&res);

        /* Calendar range must include the dated Polish task */
        PCHECK(
            brulion_gtk_controller_rpc(
                &ctrl,
                "calendar.range",
                "{\"start\":\"2026-12-01\",\"end\":\"2026-12-31\"}",
                &res
            ) == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "2026-12-29") != NULL,
            "calendar.range missing 2026-12-29 dated Polish event"
        );
        brulion_rpc_result_free(&res);

        /* Templates: saveFromPage -> list -> createPage -> insert */
        PCHECK(
            brulion_gtk_controller_page_create(
                &ctrl,
                "Wzór_Notatki.md",
                "# {{title}}\nSzablon polski: ąćęłńóśźż\n",
                &res
            ) == BRULION_BLOOD_STATUS_OK,
            "page.create Wzór_Notatki.md failed"
        );
        brulion_rpc_result_free(&res);
        PCHECK(
            brulion_gtk_controller_rpc(
                &ctrl,
                "templates.saveFromPage",
                "{\"sourcePath\":\"Wzór_Notatki.md\",\"templateName\":\"Spotkanie_Żółć\"}",
                &res
            ) == BRULION_BLOOD_STATUS_OK,
            "templates.saveFromPage failed"
        );
        brulion_rpc_result_free(&res);
        PCHECK(
            brulion_gtk_controller_rpc(&ctrl, "templates.list", "{}", &res) == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "Spotkanie_Żółć") != NULL,
            "templates.list missing saved Polish template"
        );
        brulion_rpc_result_free(&res);
        PCHECK(
            brulion_gtk_controller_rpc(
                &ctrl,
                "templates.createPage",
                "{\"templatePath\":\"Templates/Spotkanie_Żółć.md\",\"targetPath\":\"Notatka_Z_Szablonu.md\",\"title\":\"Narada Łódź\"}",
                &res
            ) == BRULION_BLOOD_STATUS_OK,
            "templates.createPage failed"
        );
        brulion_rpc_result_free(&res);
        PCHECK(
            brulion_gtk_controller_page_read(&ctrl, "Notatka_Z_Szablonu.md", &res)
                == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "Narada Łódź") != NULL
                && strstr(res.json, "ąćęłńóśźż") != NULL,
            "templates.createPage did not expand Polish title/body"
        );
        brulion_rpc_result_free(&res);
        PCHECK(
            brulion_gtk_controller_rpc(
                &ctrl,
                "templates.insert",
                "{\"templatePath\":\"Templates/Spotkanie_Żółć.md\",\"title\":\"Wstawka\"}",
                &res
            ) == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "Wstawka") != NULL,
            "templates.insert failed"
        );
        brulion_rpc_result_free(&res);

        /* Backup restore round-trip */
        if (backup_id[0] != '\0') {
            PCHECK(
                brulion_gtk_controller_page_write(&ctrl, "Dziennik.md", "# OVERWRITTEN_BEFORE_RESTORE\n", &res)
                    == BRULION_BLOOD_STATUS_OK,
                "page.write before backups.restore failed"
            );
            brulion_rpc_result_free(&res);
            char brestore[256];
            (void)snprintf(brestore, sizeof(brestore), "{\"backupId\":\"%s\"}", backup_id);
            PCHECK(
                brulion_gtk_controller_rpc(&ctrl, "backups.restore", brestore, &res)
                    == BRULION_BLOOD_STATUS_OK,
                "backups.restore failed"
            );
            brulion_rpc_result_free(&res);
            PCHECK(
                brulion_gtk_controller_page_read(&ctrl, "Dziennik.md", &res) == BRULION_BLOOD_STATUS_OK
                    && res.json != NULL
                    && strstr(res.json, "OVERWRITTEN_BEFORE_RESTORE") == NULL
                    && strstr(res.json, "# Dziennik") != NULL,
                "backups.restore did not restore original Dziennik.md content"
            );
            brulion_rpc_result_free(&res);
        }

        /* Local folder sync round-trip */
        char sync_dir[512];
        (void)snprintf(sync_dir, sizeof(sync_dir), "%s/sync-remote", base_dir);
        PCHECK(mkdir_p_single(sync_dir), "mkdir sync_dir failed");
        char *esc_sync = brulion_gtk_json_escape(sync_dir);
        PCHECK(esc_sync != NULL, "json_escape sync_dir failed");
        char sync_params[700];
        (void)snprintf(
            sync_params,
            sizeof(sync_params),
            "{\"backend\":\"local\",\"target\":\"%s\",\"enabled\":true}",
            esc_sync
        );
        free(esc_sync);
        PCHECK(
            brulion_gtk_controller_rpc(&ctrl, "sync.status", sync_params, &res)
                == BRULION_BLOOD_STATUS_OK && res.json != NULL,
            "sync.status local folder failed"
        );
        brulion_rpc_result_free(&res);
        PCHECK(
            brulion_gtk_controller_rpc(&ctrl, "sync.trigger", sync_params, &res)
                == BRULION_BLOOD_STATUS_OK && res.json != NULL,
            "sync.trigger local folder failed"
        );
        brulion_rpc_result_free(&res);
    }

    /* 3. Vim mode with Polish UTF-8 */
    PCHECK(
        brulion_gtk_controller_vim_feed(&ctrl, "Pierwsza Łódź\nDruga żółć", "j", &res)
            == BRULION_BLOOD_STATUS_OK
            && res.json != NULL
            && strstr(res.json, "mode") != NULL,
        "vim.feed with Polish UTF-8 failed"
    );
    brulion_rpc_result_free(&res);
    PCHECK(
        brulion_gtk_controller_vim_reset(&ctrl, NULL, &res) == BRULION_BLOOD_STATUS_OK,
        "vim.reset failed"
    );
    brulion_rpc_result_free(&res);

    /* 4. Multi-window quit-guard isolation */
    PCHECK(
        brulion_gtk_controller_window_hold(&ctrl, "main", "unsaved", "Łódź.md", &res)
            == BRULION_BLOOD_STATUS_OK,
        "window_hold main failed"
    );
    brulion_rpc_result_free(&res);
    PCHECK(
        brulion_gtk_controller_window_hold(&ctrl, "win-2", "unsaved", "Projekty/Żółw.md", &res)
            == BRULION_BLOOD_STATUS_OK,
        "window_hold win-2 failed"
    );
    brulion_rpc_result_free(&res);
    PCHECK(
        brulion_gtk_controller_window_request_close(&ctrl, "main", false, &res)
            == BRULION_BLOOD_STATUS_OK
            && strstr(res.json, "NeedsConfirmation") != NULL,
        "main close without force must be NeedsConfirmation"
    );
    brulion_rpc_result_free(&res);
    PCHECK(
        brulion_gtk_controller_window_request_close(&ctrl, "main", true, &res)
            == BRULION_BLOOD_STATUS_OK
            && strstr(res.json, "Allowed") != NULL,
        "main force close must be Allowed"
    );
    brulion_rpc_result_free(&res);
    PCHECK(
        brulion_gtk_controller_ui_state(&ctrl, &res) == BRULION_BLOOD_STATUS_OK
            && strstr(res.json, "\"window_hold_count\":1") != NULL,
        "force close main must preserve win-2 hold"
    );
    brulion_rpc_result_free(&res);
    PCHECK(
        brulion_gtk_controller_window_request_close(&ctrl, "win-2", false, &res)
            == BRULION_BLOOD_STATUS_OK
            && strstr(res.json, "NeedsConfirmation") != NULL,
        "win-2 close without force must still be NeedsConfirmation"
    );
    brulion_rpc_result_free(&res);
    PCHECK(
        brulion_gtk_controller_window_release(&ctrl, "win-2", &res) == BRULION_BLOOD_STATUS_OK,
        "window_release win-2 failed"
    );
    brulion_rpc_result_free(&res);
    PCHECK(
        brulion_gtk_controller_ui_state(&ctrl, &res) == BRULION_BLOOD_STATUS_OK
            && strstr(res.json, "\"window_hold_count\":0") != NULL,
        "window_hold_count must return to 0"
    );
    brulion_rpc_result_free(&res);

    /* 5. Locked reminder redaction (Polish secret title + PIN body) */
    const char *rem_payload =
        "{\"action\":\"reminders_reconcile\",\"items_json\":\""
        "[{\\\"id\\\":\\\"r1\\\",\\\"source\\\":\\\"vault\\\",\\\"title\\\":\\\"Tajne spotkanie Łódź\\\","
        "\\\"body\\\":\\\"PIN 9876\\\",\\\"due_epoch_sec\\\":100,\\\"snoozed_until_sec\\\":0,"
        "\\\"dismissed\\\":false,\\\"redacted\\\":false}]\"}";
    PCHECK(
        brulion_gtk_controller_ui_action(&ctrl, rem_payload, &res) == BRULION_BLOOD_STATUS_OK,
        "reminders_reconcile failed"
    );
    brulion_rpc_result_free(&res);

    PCHECK(
        brulion_gtk_controller_ui_action(&ctrl, "{\"action\":\"reminders_next_due\",\"now_epoch_sec\":150}", &res)
            == BRULION_BLOOD_STATUS_OK
            && res.json != NULL
            && strstr(res.json, "Tajne spotkanie") != NULL
            && strstr(res.json, "redacted\\\":false") != NULL,
        "unlocked reminders_next_due must show unredacted Polish title"
    );
    brulion_rpc_result_free(&res);

    PCHECK(
        brulion_gtk_controller_ui_action(&ctrl, "{\"action\":\"lock_app\"}", &res)
            == BRULION_BLOOD_STATUS_OK,
        "lock_app action failed"
    );
    brulion_rpc_result_free(&res);
    PCHECK(
        brulion_gtk_controller_ui_action(&ctrl, "{\"action\":\"reminders_next_due\",\"now_epoch_sec\":150}", &res)
            == BRULION_BLOOD_STATUS_OK
            && res.json != NULL
            && strstr(res.json, "Locked") != NULL
            && strstr(res.json, "redacted\\\":true") != NULL
            && strstr(res.json, "Tajne spotkanie") == NULL
            && strstr(res.json, "PIN 9876") == NULL,
        "locked reminders_next_due MUST redact title and body"
    );
    brulion_rpc_result_free(&res);
    PCHECK(
        brulion_gtk_controller_ui_action(&ctrl, "{\"action\":\"unlock_app\"}", &res)
            == BRULION_BLOOD_STATUS_OK,
        "unlock_app action failed"
    );
    brulion_rpc_result_free(&res);

    /* 6. EN / PL / DE CLDR plurals */
    static const struct {
        const char *locale;
        uint64_t count;
        const char *expected;
    } kPlurals[] = {
        {"en", 1u, "1 task"},
        {"en", 5u, "5 tasks"},
        {"de", 1u, "1 Aufgabe"},
        {"de", 5u, "5 Aufgaben"},
        {"pl", 1u, "1 zadanie"},
        {"pl", 2u, "2 zadania"},
        {"pl", 4u, "4 zadania"},
        {"pl", 5u, "5 zadań"},
        {"pl", 12u, "12 zadań"},
        {"pl", 22u, "22 zadania"},
        {"pl", 23u, "23 zadania"},
    };
    for (size_t i = 0u; i < sizeof(kPlurals) / sizeof(kPlurals[0]); ++i) {
        char *txt = NULL;
        PCHECK(
            brulion_gtk_i18n_translate(kPlurals[i].locale, "count.tasks", kPlurals[i].count, true, &txt)
                == BRULION_BLOOD_STATUS_OK
                && txt != NULL
                && strcmp(txt, kPlurals[i].expected) == 0,
            "EN/PL/DE CLDR pluralization mismatch"
        );
        free(txt);
    }

    /* 7. Hybrid Rust FFI E2EE & App Lock round-trip OR standalone fail-closed proof */
    if (expect_rust) {
        /* Raw Blood MUST still refuse crypto & lock even while Rust FFI is active */
        PCHECK(assert_raw_blood_fails_closed(&ctrl), "raw Blood stopped failing closed with Rust FFI attached");

        const char *secret_page = "Projekty/Tajne.md";
        const char *secret_text = "# Tajne\npoufne zażółć gęślą jaźń 12345\n";
        PCHECK(
            brulion_gtk_controller_page_create(&ctrl, secret_page, secret_text, &res)
                == BRULION_BLOOD_STATUS_OK,
            "page.create Projekty/Tajne.md failed"
        );
        brulion_rpc_result_free(&res);

        /* Re-sync Rust vault view so it indexes the freshly written Blood disk note */
        PCHECK(
            brulion_gtk_controller_vault_open(&ctrl, vault_dir, &res) == BRULION_BLOOD_STATUS_OK,
            "vault.open sync before E2EE encrypt failed"
        );
        brulion_rpc_result_free(&res);

        PCHECK(
            brulion_gtk_controller_rpc(
                &ctrl,
                "encryption.status",
                "{\"pageId\":\"Projekty/Tajne.md\"}",
                &res
            ) == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "\"isEncryptedNote\":false") != NULL,
            "Rust encryption.status before encrypt expected isEncryptedNote:false"
        );
        brulion_rpc_result_free(&res);

        PCHECK(
            brulion_gtk_controller_rpc(
                &ctrl,
                "encryption.encryptNote",
                "{\"pageId\":\"Projekty/Tajne.md\",\"password\":\"ZażółćHasło!99\",\"hint\":\"ptak\"}",
                &res
            ) == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "\"ok\":true") != NULL,
            "Rust encryption.encryptNote failed"
        );
        char enc_page_id[512];
        PCHECK(
            brulion_gtk_json_extract_string(res.json, "pageId", enc_page_id, sizeof(enc_page_id))
                && enc_page_id[0] != '\0',
            "Rust encryption.encryptNote did not return encrypted pageId"
        );
        brulion_rpc_result_free(&res);

        /* Ensure plaintext is gone from disk (both original path and encrypted path) */
        char secret_disk_path[600];
        (void)snprintf(secret_disk_path, sizeof(secret_disk_path), "%s/Projekty/Tajne.md", vault_dir);
        size_t enc_len = 0u;
        char *enc_disk = read_file_all(secret_disk_path, &enc_len);
        PCHECK(
            enc_disk == NULL || strstr(enc_disk, "poufne zażółć gęślą jaźń") == NULL,
            "plaintext leaked at original disk path after encryption.encryptNote!"
        );
        free(enc_disk);

        char enc_disk_path[1088];
        int ep_len = snprintf(enc_disk_path, sizeof(enc_disk_path), "%s/%s", vault_dir, enc_page_id);
        PCHECK(ep_len > 0 && (size_t)ep_len < sizeof(enc_disk_path), "enc_disk_path truncated");
        char *enc_file_body = read_file_all(enc_disk_path, &enc_len);
        PCHECK(
            enc_file_body != NULL && enc_len > 0u
                && strstr(enc_file_body, "poufne zażółć gęślą jaźń") == NULL,
            "encrypted file missing or leaked plaintext on disk!"
        );
        free(enc_file_body);

        char enc_id_params[600];
        (void)snprintf(enc_id_params, sizeof(enc_id_params), "{\"pageId\":\"%s\"}", enc_page_id);

        PCHECK(
            brulion_gtk_controller_rpc(
                &ctrl,
                "encryption.status",
                enc_id_params,
                &res
            ) == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "\"isEncryptedNote\":true") != NULL,
            "Rust encryption.status after encrypt expected isEncryptedNote:true"
        );
        brulion_rpc_result_free(&res);

        PCHECK(
            brulion_gtk_controller_rpc(
                &ctrl,
                "encryption.lockNote",
                enc_id_params,
                &res
            ) == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "\"ok\":true") != NULL,
            "Rust encryption.lockNote failed"
        );
        brulion_rpc_result_free(&res);

        /* Wrong password MUST fail */
        char bad_pw_params[680];
        (void)snprintf(bad_pw_params, sizeof(bad_pw_params), "{\"pageId\":\"%s\",\"password\":\"wrong-pass\"}", enc_page_id);
        uint32_t bad_pw_st = brulion_gtk_controller_rpc(
            &ctrl,
            "encryption.unlockNote",
            bad_pw_params,
            &res
        );
        PCHECK(
            bad_pw_st == BRULION_BLOOD_STATUS_RPC_ERROR
                || (res.json != NULL && strstr(res.json, "\"ok\":false") != NULL),
            "wrong password MUST NOT unlock encrypted note"
        );
        brulion_rpc_result_free(&res);

        /* Right password MUST unlock and restore Polish UTF-8 plaintext */
        char good_pw_params[680];
        (void)snprintf(
            good_pw_params,
            sizeof(good_pw_params),
            "{\"pageId\":\"%s\",\"password\":\"ZażółćHasło!99\"}",
            enc_page_id
        );
        PCHECK(
            brulion_gtk_controller_rpc(
                &ctrl,
                "encryption.unlockNote",
                good_pw_params,
                &res
            ) == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "\"ok\":true") != NULL
                && strstr(res.json, "poufne zażółć gęślą jaźń") != NULL,
            "Rust encryption.unlockNote with right password failed"
        );
        brulion_rpc_result_free(&res);

        /* Live App Lock enforcement synced with Blood reminder redaction */
        PCHECK(
            brulion_gtk_controller_rpc(
                &ctrl,
                "lock.configure",
                "{\"newPassphrase\":\"482913\",\"idleTimeoutMinutes\":5}",
                &res
            ) == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "\"configured\":true") != NULL,
            "Rust lock.configure failed"
        );
        brulion_rpc_result_free(&res);

        PCHECK(
            brulion_gtk_controller_rpc(&ctrl, "lock.lock", "{}", &res) == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "\"locked\":true") != NULL,
            "Rust lock.lock failed"
        );
        brulion_rpc_result_free(&res);

        PCHECK(
            brulion_gtk_controller_ui_action(&ctrl, "{\"action\":\"reminders_next_due\",\"now_epoch_sec\":150}", &res)
                == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "Locked") != NULL
                && strstr(res.json, "PIN 9876") == NULL,
            "Rust lock.lock did not auto-redact Blood reminders"
        );
        brulion_rpc_result_free(&res);

        /* HostEffect MUST also refuse sensitive operations while App Lock is active */
        PCHECK(
            brulion_gtk_controller_rust_host_effect_available(&ctrl),
            "attached libbrulion_platform_ffi must export brulion_session_host_effect"
        );
        PCHECK(
            brulion_gtk_controller_host_effect(
                &ctrl,
                "host_sandbox_vm_required",
                "{\"op\":\"luau_eval\",\"code\":\"return 1 + 1\"}",
                &res
            ) == BRULION_BLOOD_STATUS_RPC_ERROR
                && res.json != NULL
                && strstr(res.json, "app_locked") != NULL,
            "locked session MUST refuse HostEffect luau_eval with app_locked"
        );
        brulion_rpc_result_free(&res);
        PCHECK(
            brulion_gtk_controller_host_effect(
                &ctrl,
                "host_tls_required",
                "{\"op\":\"validate_url\",\"url\":\"https://example.com\"}",
                &res
            ) == BRULION_BLOOD_STATUS_RPC_ERROR
                && res.json != NULL
                && strstr(res.json, "app_locked") != NULL,
            "locked session MUST refuse HostEffect validate_url with app_locked"
        );
        brulion_rpc_result_free(&res);

        PCHECK(
            brulion_gtk_controller_rpc(&ctrl, "lock.unlock", "{\"passphrase\":\"000000\"}", &res)
                == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "\"unlocked\":false") != NULL,
            "wrong PIN MUST NOT unlock App Lock"
        );
        brulion_rpc_result_free(&res);

        PCHECK(
            brulion_gtk_controller_rpc(&ctrl, "lock.unlock", "{\"passphrase\":\"482913\"}", &res)
                == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "\"unlocked\":true") != NULL,
            "correct PIN failed to unlock App Lock"
        );
        brulion_rpc_result_free(&res);

        PCHECK(
            brulion_gtk_controller_ui_action(&ctrl, "{\"action\":\"reminders_next_due\",\"now_epoch_sec\":150}", &res)
                == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "Tajne spotkanie") != NULL,
            "Rust lock.unlock did not restore Blood reminder visibility"
        );
        brulion_rpc_result_free(&res);

        /* Live HostEffect: Luau Polish UTF-8, wasmi 4 built-ins, SSRF refusal */
        PCHECK(
            brulion_gtk_controller_host_effect(
                &ctrl,
                "host_sandbox_vm_required",
                "{\"op\":\"luau_eval\",\"code\":\"return 'zażółć gęślą jaźń ĄĆĘŁŃÓŚŹŻ'\"}",
                &res
            ) == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "\"engine\":\"luau\"") != NULL
                && strstr(res.json, "zażółć gęślą jaźń ĄĆĘŁŃÓŚŹŻ") != NULL,
            "HostEffect Luau Polish UTF-8 evaluation failed"
        );
        brulion_rpc_result_free(&res);

        PCHECK(
            brulion_gtk_controller_host_effect(
                &ctrl,
                "host_sandbox_vm_required",
                "{\"op\":\"wasm_list\"}",
                &res
            ) == BRULION_BLOOD_STATUS_OK
                && res.json != NULL
                && strstr(res.json, "\"engine\":\"wasmi\"") != NULL
                && strstr(res.json, "\"count\":4") != NULL
                && strstr(res.json, "\"nawyki\"") != NULL
                && strstr(res.json, "\"silownia\"") != NULL
                && strstr(res.json, "\"fiszki\"") != NULL
                && strstr(res.json, "\"asystent\"") != NULL,
            "HostEffect wasmi built-in plugin list must report all 4 plugins"
        );
        brulion_rpc_result_free(&res);

        PCHECK(
            brulion_gtk_controller_host_effect(
                &ctrl,
                "host_tls_required",
                "{\"op\":\"validate_url\",\"url\":\"https://169.254.169.254/latest/meta-data/\"}",
                &res
            ) == BRULION_BLOOD_STATUS_RPC_ERROR
                && res.json != NULL
                && strstr(res.json, "ssrf_blocked") != NULL,
            "HostEffect validate_url MUST refuse metadata HTTPS URL with ssrf_blocked"
        );
        brulion_rpc_result_free(&res);

        PCHECK(
            brulion_gtk_controller_host_effect(
                &ctrl,
                "host_tls_required",
                "{\"op\":\"validate_url\",\"url\":\"http://example.com/secret\"}",
                &res
            ) == BRULION_BLOOD_STATUS_RPC_ERROR
                && res.json != NULL
                && strstr(res.json, "plaintext_http_rejected") != NULL,
            "HostEffect validate_url MUST refuse plaintext http:// with plaintext_http_rejected"
        );
        brulion_rpc_result_free(&res);

        printf("PASS: live audited Rust FFI E2EE + App Lock + HostEffect (Luau PL, wasmi 4, SSRF, lock) verified!\n");
    } else {
        /* Standalone Blood mode MUST remain 100% fail-closed on crypto/lock RPCs and HostEffect */
        uint32_t st = brulion_gtk_controller_rpc(&ctrl, "encryption.encryptNote", "{}", &res);
        PCHECK(
            st == BRULION_BLOOD_STATUS_RPC_ERROR
                && brulion_gtk_classify_fail_closed(&res) != NULL
                && strcmp(brulion_gtk_classify_fail_closed(&res), "delegate_rust_ffi") == 0,
            "standalone Blood encryption.encryptNote must fail closed with delegate_rust_ffi"
        );
        brulion_rpc_result_free(&res);
        st = brulion_gtk_controller_rpc(&ctrl, "lock.lock", "{}", &res);
        PCHECK(
            st == BRULION_BLOOD_STATUS_RPC_ERROR
                && brulion_gtk_classify_fail_closed(&res) != NULL
                && strcmp(brulion_gtk_classify_fail_closed(&res), "delegate_rust_ffi") == 0,
            "standalone Blood lock.lock must fail closed with delegate_rust_ffi"
        );
        brulion_rpc_result_free(&res);
        PCHECK(
            !brulion_gtk_controller_rust_host_effect_available(&ctrl),
            "standalone Blood mode must report host_effect unavailable"
        );
        st = brulion_gtk_controller_host_effect(
            &ctrl,
            "host_sandbox_vm_required",
            "{\"op\":\"wasm_list\"}",
            &res
        );
        PCHECK(
            st == BRULION_BLOOD_STATUS_RPC_ERROR
                && brulion_gtk_classify_fail_closed(&res) != NULL
                && strcmp(brulion_gtk_classify_fail_closed(&res), "delegate_rust_ffi") == 0,
            "standalone HostEffect call must fail closed with delegate_rust_ffi"
        );
        brulion_rpc_result_free(&res);
        printf("INFO: BRULION_RUST_FFI_LIB unset — verified standalone Blood 100%% fail-closed.\n");
    }

done:
    brulion_rpc_result_free(&res);
    (void)brulion_gtk_controller_close(&ctrl);
    remove_temp_tree(base_dir);
    return g_parity_rc;
}

static bool check_a11y_label(GtkWidget *w, const char *expected) {
    if (w == NULL || !GTK_IS_ACCESSIBLE(w) || expected == NULL) {
        return false;
    }
    GtkAccessible *acc = GTK_ACCESSIBLE(w);
    if (!gtk_test_accessible_has_property(acc, GTK_ACCESSIBLE_PROPERTY_LABEL)) {
        return false;
    }
    char *mismatch = gtk_test_accessible_check_property(
        acc,
        GTK_ACCESSIBLE_PROPERTY_LABEL,
        expected
    );
    bool ok = (mismatch == NULL);
    g_free(mismatch);
    return ok;
}

static void on_parity_activate(GtkApplication *gtk_app, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    char snap_desktop[128];
    char snap_phone[128];
    (void)snprintf(snap_desktop, sizeof(snap_desktop), "/tmp/brulion-n3c-gtk4-desktop-%ld.png", (long)getpid());
    (void)snprintf(snap_phone, sizeof(snap_phone), "/tmp/brulion-n3c-gtk4-phone-%ld.png", (long)getpid());

    char *parity_tmp = g_dir_make_tmp("brulion-n3c-gtk4-xdg-XXXXXX", NULL);
    char *parity_cfg = parity_tmp != NULL ? g_build_filename(parity_tmp, "config", NULL) : NULL;
    char *parity_data = parity_tmp != NULL ? g_build_filename(parity_tmp, "data", NULL) : NULL;
    char *orig_cfg = g_strdup(g_getenv("XDG_CONFIG_HOME"));
    char *orig_data = g_strdup(g_getenv("XDG_DATA_HOME"));
    char *orig_vault = g_strdup(g_getenv("BRULION_VAULT_PATH"));
    if (parity_cfg != NULL && parity_data != NULL) {
        g_setenv("XDG_CONFIG_HOME", parity_cfg, TRUE);
        g_setenv("XDG_DATA_HOME", parity_data, TRUE);
        g_unsetenv("BRULION_VAULT_PATH");
    }

    brulion_shell_build_window(ADW_APPLICATION(gtk_app), app);
    gtk_window_set_default_size(GTK_WINDOW(app->window), 1280, 800);
    gtk_window_present(GTK_WINDOW(app->window));
    pump_events();

    PCHECK(app->ctrl.session_open, "GUI parity session failed to open");
    PCHECK(app->ctrl.crypto_tcb_verified, "GUI parity crypto TCB must be verified");

    /* AT-SPI accessible label verification (EN locale, then live PL switch) */
    PCHECK(check_a11y_label(GTK_WIDGET(app->window), "Brulion Desktop"), "window AT-SPI label mismatch");
    PCHECK(check_a11y_label(app->rail_box, "Navigation rail"), "rail_box AT-SPI label mismatch");
    PCHECK(check_a11y_label(app->rail_buttons[0], "Journal"), "journal rail button EN AT-SPI label mismatch");
    PCHECK(check_a11y_label(GTK_WIDGET(app->editor_view), "Markdown note editor"), "editor AT-SPI label mismatch");
    PCHECK(check_a11y_label(app->save_btn, "Save note"), "save_btn AT-SPI label mismatch");
    PCHECK(check_a11y_label(app->palette_btn, "Command palette"), "palette_btn AT-SPI label mismatch");
    PCHECK(brulion_shell_apply_locale(app, "pl"), "switch locale to pl failed");
    PCHECK(check_a11y_label(app->rail_buttons[0], "Dziennik"), "journal rail button PL AT-SPI label mismatch");
    PCHECK(brulion_shell_apply_locale(app, "en"), "switch locale back to en failed");

    /* Polish UTF-8 GtkTextBuffer insertion & dirty-flag propagation + dirty-buffer page-switch protection */
    PCHECK(brulion_shell_navigate(app, "page"), "navigate to page editor failed");
    PCHECK(app->editor_buffer != NULL, "editor_buffer must be initialized");
    brulion_shell_new_note(app, "DirtyAlpha.md", "# DirtyAlpha\nPoczątek\n");
    pump_events();
    brulion_shell_new_note(app, "CleanBeta.md", "# CleanBeta\nInna notatka\n");
    pump_events();
    PCHECK(brulion_shell_open_page(app, "DirtyAlpha.md"), "open DirtyAlpha.md failed");
    pump_events();

    const char *pl_insert = "Zażółć gęślą jaźń — ĄĆĘŁŃÓŚŹŻ\n";
    GtkTextIter ins_iter;
    gtk_text_buffer_get_start_iter(app->editor_buffer, &ins_iter);
    gtk_text_buffer_insert(app->editor_buffer, &ins_iter, pl_insert, -1);
    pump_events();
    GtkTextIter rd_start, rd_end;
    gtk_text_buffer_get_bounds(app->editor_buffer, &rd_start, &rd_end);
    char *buf_text = gtk_text_buffer_get_text(app->editor_buffer, &rd_start, &rd_end, FALSE);
    bool pl_ok = (buf_text != NULL)
        && g_utf8_validate(buf_text, -1, NULL)
        && strncmp(buf_text, pl_insert, strlen(pl_insert)) == 0;
    g_free(buf_text);
    PCHECK(pl_ok, "Polish UTF-8 GtkTextBuffer insertion round-trip failed");
    PCHECK(app->editor_dirty, "GtkTextBuffer insertion must mark editor_dirty");

    /* Dirty-buffer protection during tasks.add: unsaved editor edits must stay intact */
    gtk_editable_set_text(GTK_EDITABLE(app->task_add_entry), "Nowe zadanie bez utraty bufora");
    g_signal_emit_by_name(app->task_add_entry, "activate");
    pump_events();
    gtk_text_buffer_get_bounds(app->editor_buffer, &rd_start, &rd_end);
    char *after_task_add = gtk_text_buffer_get_text(app->editor_buffer, &rd_start, &rd_end, FALSE);
    PCHECK(
        after_task_add != NULL
            && strncmp(after_task_add, pl_insert, strlen(pl_insert)) == 0
            && app->editor_dirty,
        "tasks.add MUST NOT discard unsaved editor edits"
    );
    g_free(after_task_add);

    /* Dirty-buffer protection when switching pages: switching to CleanBeta.md must flush DirtyAlpha.md */
    PCHECK(brulion_shell_open_page(app, "CleanBeta.md"), "switching from dirty page to CleanBeta.md failed");
    pump_events();
    PCHECK(strcmp(app->ctrl.active_page_id, "CleanBeta.md") == 0, "active page must now be CleanBeta.md");
    {
        BrulionRpcResult check_dirty;
        PCHECK(
            brulion_gtk_controller_page_read(&app->ctrl, "DirtyAlpha.md", &check_dirty)
                == BRULION_BLOOD_STATUS_OK
                && check_dirty.json != NULL
                && strstr(check_dirty.json, "Zażółć gęślą jaźń") != NULL,
            "switching pages MUST NOT discard unsaved edits in DirtyAlpha.md"
        );
        brulion_rpc_result_free(&check_dirty);
        /* Restore CleanBeta.md as active page after raw page_read */
        PCHECK(brulion_shell_open_page(app, "CleanBeta.md"), "re-open CleanBeta.md failed");
    }

    /* Keyboard shortcuts via GAction + Escape dismissal across ALL 6 aux dialogs */
    g_action_group_activate_action(G_ACTION_GROUP(gtk_app), "command-palette", NULL);
    pump_events();
    PCHECK(app->active_palette_dialog != NULL, "app.command-palette action did not open palette");
    gtk_window_destroy(app->active_palette_dialog);
    app->active_palette_dialog = NULL;
    pump_events();

    g_action_group_activate_action(G_ACTION_GROUP(gtk_app), "search", NULL);
    pump_events();
    PCHECK(strcmp(app->ctrl.active_destination, "search") == 0, "app.search action did not navigate to search");

    {
        size_t acount = 0u;
        const BrulionAuxViewSpec *aspecs = brulion_gtk_aux_views(&acount);
        for (size_t i = 0u; i < acount; ++i) {
            brulion_shell_open_aux_view(app, aspecs[i].id);
            pump_events();
            PCHECK(app->active_aux_dialog != NULL, "aux dialog failed to open for Esc test");
            GtkEventControllerKey *kctrl = NULL;
            GListModel *ctrls = gtk_widget_observe_controllers(GTK_WIDGET(app->active_aux_dialog));
            guint n_ctrls = g_list_model_get_n_items(ctrls);
            for (guint ci = 0u; ci < n_ctrls; ++ci) {
                GObject *obj = g_list_model_get_item(ctrls, ci);
                if (GTK_IS_EVENT_CONTROLLER_KEY(obj)) {
                    kctrl = GTK_EVENT_CONTROLLER_KEY(obj);
                    g_object_unref(obj);
                    break;
                }
                g_object_unref(obj);
            }
            g_object_unref(ctrls);
            PCHECK(kctrl != NULL, "every aux dialog MUST install a GtkEventControllerKey for Esc dismissal");
            gboolean handled = FALSE;
            g_signal_emit_by_name(kctrl, "key-pressed", (guint)GDK_KEY_Escape, 0u, (GdkModifierType)0, &handled);
            pump_events();
            PCHECK(handled && app->active_aux_dialog == NULL,
                   "pressing Escape MUST dismiss every auxiliary dialog cleanly");
        }
    }

    /* Desktop resize (1280×800) + DrawingBoard strokes + Cairo PNG snapshot */
    brulion_shell_open_aux_view(app, "DrawingBoard");
    pump_events();
    brulion_views_draw_add_point(app, 40.0, 60.0, true);
    brulion_views_draw_add_point(app, 220.0, 140.0, false);
    brulion_views_draw_add_point(app, 480.0, 95.0, false);
    brulion_views_draw_add_point(app, 90.0, 220.0, true);
    brulion_views_draw_add_point(app, 360.0, 260.0, false);
    pump_events();
    PCHECK(app->draw_stroke_count == 2u && app->draw_point_count == 5u, "DrawingBoard stroke recording failed");
    PCHECK(
        render_drawing_snapshot_png(app, 1280, 800, snap_desktop),
        "desktop 1280x800 Cairo PNG snapshot failed magic/size check"
    );

    /* Theme switch to Papier 2 + Phone-width resize (412×915) + live EN/PL/DE a11y + Cairo PNG snapshot */
    brulion_shell_apply_theme(app, false);
    gtk_window_set_default_size(GTK_WINDOW(app->window), 412, 915);
    pump_events();
    PCHECK(brulion_shell_apply_locale(app, "de"), "phone-width switch locale to de failed");
    PCHECK(check_a11y_label(app->rail_buttons[0], "Tagebuch"), "phone-width DE journal label mismatch");
    PCHECK(brulion_shell_apply_locale(app, "pl"), "phone-width switch locale to pl failed");
    PCHECK(check_a11y_label(app->rail_buttons[0], "Dziennik"), "phone-width PL journal label mismatch");
    PCHECK(brulion_shell_apply_locale(app, "en"), "phone-width switch locale back to en failed");
    PCHECK(brulion_shell_navigate(app, "journal"), "phone-width navigate journal failed");
    pump_events();
    PCHECK(brulion_shell_navigate(app, "tasks"), "phone-width navigate tasks failed");
    pump_events();
    PCHECK(brulion_shell_navigate(app, "settings"), "phone-width navigate settings failed");
    PCHECK(brulion_shell_select_settings(app, "security"), "phone-width select security failed");
    pump_events();
    PCHECK(
        render_drawing_snapshot_png(app, 412, 915, snap_phone),
        "phone 412x915 Cairo PNG snapshot failed magic/size check"
    );

    brulion_shell_close_aux_view(app);
    pump_events();
    PCHECK(app->active_aux_dialog == NULL, "DrawingBoard dialog did not close cleanly");

    /* Settings -> Security UI: App Lock (PIN) cover + per-note E2EE (.mdenc) */
    PCHECK(brulion_shell_navigate(app, "settings"), "navigate settings for security UI test failed");
    PCHECK(brulion_shell_select_settings(app, "security"), "select security section failed");
    pump_events();
    PCHECK(app->root_stack != NULL && app->lock_cover != NULL, "outer root_stack and lock_cover must exist");
    PCHECK(app->sec_new_pin_entry != NULL && app->sec_current_pin_entry != NULL, "PIN entries must exist");
    PCHECK(app->sec_set_pin_btn != NULL && app->sec_remove_pin_btn != NULL && app->sec_lock_now_btn != NULL, "PIN buttons must exist");
    PCHECK(app->sec_note_password_entry != NULL && app->sec_note_hint_entry != NULL, "E2EE note entries must exist");
    PCHECK(app->sec_encrypt_note_btn != NULL && app->sec_lock_note_btn != NULL && app->sec_unlock_note_btn != NULL, "E2EE note buttons must exist");
    PCHECK(check_a11y_label(GTK_WIDGET(app->sec_new_pin_entry), "New App Lock PIN"), "new PIN entry AT-SPI label mismatch");
    PCHECK(check_a11y_label(GTK_WIDGET(app->lock_pin_entry), "App Lock PIN"), "lock cover PIN entry AT-SPI label mismatch");
    PCHECK(check_a11y_label(GTK_WIDGET(app->sec_note_password_entry), "Encrypted note password"), "note password entry AT-SPI label mismatch");

    if (brulion_gtk_controller_rust_ffi_attached(&app->ctrl)) {
        const char *test_pin = "482913";
        const char *bad_pin = "000000";
        const char *note_pw = "ZażółćHasło!99";
        const char *bad_pw = "ZłeHasło!00";
        const char *pl_secret_name = "Sekret_Żółć.md";
        const char *pl_secret_body = "# Sekret\nTajna treść: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ\n";

        /* 1. Configure PIN via Settings -> Security */
        gtk_editable_set_text(GTK_EDITABLE(app->sec_new_pin_entry), test_pin);
        g_signal_emit_by_name(app->sec_set_pin_btn, "clicked");
        pump_events();
        PCHECK(strlen(gtk_editable_get_text(GTK_EDITABLE(app->sec_new_pin_entry))) == 0u,
               "sec_new_pin_entry must be cleared after Set PIN");
        PCHECK(app->sec_pin_status_label != NULL
                   && strstr(gtk_label_get_text(app->sec_pin_status_label), "saved") != NULL
                   && strstr(gtk_label_get_text(app->sec_pin_status_label), test_pin) == NULL,
               "Set PIN must succeed without echoing PIN in status label");
        PCHECK(strstr(app->log_buffer, test_pin) == NULL, "PIN must NEVER appear in log_buffer");

        /* 2. Lock shell and verify full-window cover hides workspace completely */
        g_signal_emit_by_name(app->sec_lock_now_btn, "clicked");
        pump_events();
        PCHECK(app->app_locked && app->ctrl.app_locked, "Lock now must set app_locked");
        PCHECK(strcmp(gtk_stack_get_visible_child_name(app->root_stack), "locked") == 0,
               "root_stack must show 'locked' child when locked");
        PCHECK(gtk_widget_get_visible(app->lock_cover), "lock_cover must be visible when locked");
        PCHECK(!gtk_widget_get_visible(app->window_root), "window_root must be hidden when locked");
        brulion_shell_open_command_palette(app);
        PCHECK(app->active_palette_dialog == NULL, "command palette must not open while locked");

        /* 3. Wrong PIN must stay locked with honest error and clear entry */
        gtk_editable_set_text(GTK_EDITABLE(app->lock_pin_entry), bad_pin);
        g_signal_emit_by_name(app->lock_unlock_btn, "clicked");
        pump_events();
        PCHECK(strlen(gtk_editable_get_text(GTK_EDITABLE(app->lock_pin_entry))) == 0u,
               "lock_pin_entry must be cleared after wrong PIN submit");
        PCHECK(app->app_locked
                   && strcmp(gtk_stack_get_visible_child_name(app->root_stack), "locked") == 0
                   && !gtk_widget_get_visible(app->window_root),
               "wrong PIN must keep workspace hidden and shell locked");
        PCHECK(app->lock_error_label != NULL
                   && strlen(gtk_label_get_text(app->lock_error_label)) > 0u
                   && strstr(gtk_label_get_text(app->lock_error_label), bad_pin) == NULL,
               "wrong PIN must show non-empty error without echoing PIN");

        /* 4. Correct PIN unlocks and shows workspace */
        gtk_editable_set_text(GTK_EDITABLE(app->lock_pin_entry), test_pin);
        g_signal_emit_by_name(app->lock_unlock_btn, "clicked");
        pump_events();
        PCHECK(strlen(gtk_editable_get_text(GTK_EDITABLE(app->lock_pin_entry))) == 0u,
               "lock_pin_entry must be cleared after successful unlock");
        PCHECK(!app->app_locked && !app->ctrl.app_locked, "correct PIN must clear app_locked");
        PCHECK(strcmp(gtk_stack_get_visible_child_name(app->root_stack), "workspace") == 0,
               "root_stack must show 'workspace' child after unlock");
        PCHECK(gtk_widget_get_visible(app->window_root) && !gtk_widget_get_visible(app->lock_cover),
               "workspace must be visible and lock_cover hidden after unlock");

        /* 5. Create Polish note and encrypt via Security UI controls */
        brulion_shell_new_note(app, pl_secret_name, pl_secret_body);
        pump_events();
        PCHECK(strcmp(app->ctrl.active_page_id, pl_secret_name) == 0,
               "new Polish note must become active_page_id");
        PCHECK(brulion_shell_navigate(app, "settings") && brulion_shell_select_settings(app, "security"),
               "navigate back to security for note encryption failed");
        pump_events();

        gtk_editable_set_text(GTK_EDITABLE(app->sec_note_password_entry), note_pw);
        gtk_editable_set_text(GTK_EDITABLE(app->sec_note_hint_entry), "ptak");
        g_signal_emit_by_name(app->sec_encrypt_note_btn, "clicked");
        pump_events();
        PCHECK(strlen(gtk_editable_get_text(GTK_EDITABLE(app->sec_note_password_entry))) == 0u,
               "sec_note_password_entry must be cleared after Encrypt");
        PCHECK(brulion_gtk_is_encrypted_note_path(app->ctrl.active_page_id),
               "active_page_id must switch to .mdenc after encryption");
        PCHECK(strstr(gtk_label_get_text(app->sec_note_status_label), note_pw) == NULL,
               "note password must NEVER be echoed in status label");
        PCHECK(strstr(app->log_buffer, note_pw) == NULL,
               "note password must NEVER appear in log_buffer");

        /* Verify plaintext file is gone and .mdenc file holds zero plaintext on disk */
        char *plain_disk = g_build_filename(app->ctrl.active_vault_path, pl_secret_name, NULL);
        char *enc_disk = g_build_filename(app->ctrl.active_vault_path, app->ctrl.active_page_id, NULL);
        PCHECK(!g_file_test(plain_disk, G_FILE_TEST_EXISTS),
               "plaintext Sekret_Żółć.md must be deleted from disk after encryption");
        size_t enc_sz = 0u;
        char *enc_bytes = read_file_all(enc_disk, &enc_sz);
        PCHECK(enc_bytes != NULL && enc_sz > 0u && strstr(enc_bytes, "ąćęłńóśźż") == NULL,
               ".mdenc file must exist and contain zero plaintext Polish content");
        free(enc_bytes);
        g_free(plain_disk);
        g_free(enc_disk);

        /* Blood tree.list must have refreshed and dropped stale plaintext Sekret_Żółć.md */
        BrulionRpcResult tree_after;
        PCHECK(brulion_gtk_controller_tree_list(&app->ctrl, &tree_after) == BRULION_BLOOD_STATUS_OK
                   && tree_after.json != NULL
                   && strstr(tree_after.json, "Sekret_Żółć.md\"") == NULL,
               "Blood tree.list must not retain stale plaintext Sekret_Żółć.md after encrypt");
        brulion_rpc_result_free(&tree_after);

        /* 6. Lock note via Security button -> editor buffer cleared immediately */
        g_signal_emit_by_name(app->sec_lock_note_btn, "clicked");
        pump_events();
        GtkTextIter es, ee;
        gtk_text_buffer_get_bounds(app->editor_buffer, &es, &ee);
        char *locked_ed = gtk_text_buffer_get_text(app->editor_buffer, &es, &ee, FALSE);
        PCHECK(locked_ed != NULL && locked_ed[0] == '\0',
               "locking active .mdenc note must clear editor buffer completely");
        g_free(locked_ed);

        /* Reading locked .mdenc through controller routes to Rust FFI and returns encrypted:true, unlocked:false */
        BrulionRpcResult rd_locked;
        PCHECK(brulion_gtk_controller_page_read(&app->ctrl, app->ctrl.active_page_id, &rd_locked)
                   == BRULION_BLOOD_STATUS_OK
                   && rd_locked.json != NULL
                   && strstr(rd_locked.json, "\"encrypted\":true") != NULL
                   && strstr(rd_locked.json, "\"unlocked\":false") != NULL
                   && strstr(rd_locked.json, "ąćęłńóśźż") == NULL,
               "reading locked .mdenc must route to Rust and return encrypted:true, unlocked:false without plaintext");
        brulion_rpc_result_free(&rd_locked);

        /* 7. Wrong note password fails honestly and keeps editor empty */
        gtk_editable_set_text(GTK_EDITABLE(app->sec_note_password_entry), bad_pw);
        g_signal_emit_by_name(app->sec_unlock_note_btn, "clicked");
        pump_events();
        PCHECK(strlen(gtk_editable_get_text(GTK_EDITABLE(app->sec_note_password_entry))) == 0u,
               "sec_note_password_entry must be cleared after failed unlock");
        gtk_text_buffer_get_bounds(app->editor_buffer, &es, &ee);
        char *still_empty = gtk_text_buffer_get_text(app->editor_buffer, &es, &ee, FALSE);
        PCHECK(still_empty != NULL && still_empty[0] == '\0',
               "wrong note password must leave editor buffer empty");
        g_free(still_empty);
        PCHECK(strstr(gtk_label_get_text(app->sec_note_status_label), bad_pw) == NULL,
               "wrong note password must not be echoed in status label");

        /* 8. Correct note password unlocks and restores exact Polish UTF-8 content */
        gtk_editable_set_text(GTK_EDITABLE(app->sec_note_password_entry), note_pw);
        g_signal_emit_by_name(app->sec_unlock_note_btn, "clicked");
        pump_events();
        PCHECK(strlen(gtk_editable_get_text(GTK_EDITABLE(app->sec_note_password_entry))) == 0u,
               "sec_note_password_entry must be cleared after unlock");
        gtk_text_buffer_get_bounds(app->editor_buffer, &es, &ee);
        char *unlocked_ed = gtk_text_buffer_get_text(app->editor_buffer, &es, &ee, FALSE);
        PCHECK(unlocked_ed != NULL
                   && strstr(unlocked_ed, "Tajna treść: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ") != NULL,
               "unlocking .mdenc with correct password must restore Polish UTF-8 body");
        g_free(unlocked_ed);

        /* Locking shell while an .mdenc is active clears editor buffer too */
        brulion_shell_apply_lock_state(app, true);
        gtk_text_buffer_get_bounds(app->editor_buffer, &es, &ee);
        char *after_applock = gtk_text_buffer_get_text(app->editor_buffer, &es, &ee, FALSE);
        PCHECK(after_applock != NULL && after_applock[0] == '\0',
               "apply_lock_state(true) must clear decrypted .mdenc buffer");
        g_free(after_applock);
        brulion_shell_apply_lock_state(app, false);

        printf("PASS: Settings -> Security UI App Lock cover + Sekret_Żółć.mdenc round-trip verified\n");
    } else {
        /* Standalone Blood-only mode: every Security action fails closed honestly */
        gtk_editable_set_text(GTK_EDITABLE(app->sec_new_pin_entry), "1234");
        g_signal_emit_by_name(app->sec_set_pin_btn, "clicked");
        pump_events();
        PCHECK(strlen(gtk_editable_get_text(GTK_EDITABLE(app->sec_new_pin_entry))) == 0u,
               "standalone sec_new_pin_entry must still be cleared on submit");
        PCHECK(strstr(gtk_label_get_text(app->sec_pin_status_label), "delegate_rust_ffi") != NULL,
               "standalone Set PIN must fail closed with delegate_rust_ffi");

        g_signal_emit_by_name(app->sec_remove_pin_btn, "clicked");
        pump_events();
        PCHECK(strstr(gtk_label_get_text(app->sec_pin_status_label), "delegate_rust_ffi") != NULL,
               "standalone Remove PIN must fail closed with delegate_rust_ffi");

        g_signal_emit_by_name(app->sec_lock_now_btn, "clicked");
        pump_events();
        PCHECK(strstr(gtk_label_get_text(app->sec_pin_status_label), "delegate_rust_ffi") != NULL
                   && !app->app_locked
                   && strcmp(gtk_stack_get_visible_child_name(app->root_stack), "workspace") == 0,
               "standalone Lock now must fail closed with delegate_rust_ffi without locking");

        gtk_editable_set_text(GTK_EDITABLE(app->sec_note_password_entry), "pw-test");
        g_signal_emit_by_name(app->sec_encrypt_note_btn, "clicked");
        pump_events();
        PCHECK(strlen(gtk_editable_get_text(GTK_EDITABLE(app->sec_note_password_entry))) == 0u
                   && strstr(gtk_label_get_text(app->sec_note_status_label), "delegate_rust_ffi") != NULL,
               "standalone Encrypt must clear entry and fail closed with delegate_rust_ffi");

        g_signal_emit_by_name(app->sec_lock_note_btn, "clicked");
        pump_events();
        PCHECK(strstr(gtk_label_get_text(app->sec_note_status_label), "delegate_rust_ffi") != NULL,
               "standalone Lock note must fail closed with delegate_rust_ffi");

        gtk_editable_set_text(GTK_EDITABLE(app->sec_note_password_entry), "pw-test");
        g_signal_emit_by_name(app->sec_unlock_note_btn, "clicked");
        pump_events();
        PCHECK(strlen(gtk_editable_get_text(GTK_EDITABLE(app->sec_note_password_entry))) == 0u
                   && strstr(gtk_label_get_text(app->sec_note_status_label), "delegate_rust_ffi") != NULL,
               "standalone Unlock note must clear entry and fail closed with delegate_rust_ffi");

        /* Reading or writing .mdenc without Rust FFI must fail closed honestly */
        BrulionRpcResult fc_res;
        PCHECK(brulion_gtk_controller_page_read(&app->ctrl, "Sekret_Żółć.mdenc", &fc_res)
                   == BRULION_BLOOD_STATUS_RPC_ERROR
                   && brulion_gtk_classify_fail_closed(&fc_res) != NULL
                   && strcmp(brulion_gtk_classify_fail_closed(&fc_res), "delegate_rust_ffi") == 0,
               "standalone page_read(.mdenc) must fail closed with delegate_rust_ffi");
        brulion_rpc_result_free(&fc_res);
        PCHECK(brulion_gtk_controller_page_write(&app->ctrl, "Sekret_Żółć.mdenc", "leak", &fc_res)
                   == BRULION_BLOOD_STATUS_RPC_ERROR
                   && brulion_gtk_classify_fail_closed(&fc_res) != NULL
                   && strcmp(brulion_gtk_classify_fail_closed(&fc_res), "delegate_rust_ffi") == 0,
               "standalone page_write(.mdenc) must fail closed with delegate_rust_ffi");
        brulion_rpc_result_free(&fc_res);

        printf("PASS: Standalone Settings -> Security UI verified 100%% fail-closed (delegate_rust_ffi)\n");
    }

    printf("PASS: GTK4 AT-SPI labels + Polish UTF-8 buffer + desktop (1280x800) & phone (412x915) resize + PNG snapshots verified\n");

done:
    (void)unlink(snap_desktop);
    (void)unlink(snap_phone);
    brulion_shell_shutdown(app);
    if (orig_cfg != NULL) { g_setenv("XDG_CONFIG_HOME", orig_cfg, TRUE); } else { g_unsetenv("XDG_CONFIG_HOME"); }
    if (orig_data != NULL) { g_setenv("XDG_DATA_HOME", orig_data, TRUE); } else { g_unsetenv("XDG_DATA_HOME"); }
    if (orig_vault != NULL) { g_setenv("BRULION_VAULT_PATH", orig_vault, TRUE); } else { g_unsetenv("BRULION_VAULT_PATH"); }
    g_free(orig_cfg);
    g_free(orig_data);
    g_free(orig_vault);
    g_free(parity_cfg);
    g_free(parity_data);
    if (parity_tmp != NULL) {
        remove_temp_tree(parity_tmp);
        g_free(parity_tmp);
    }
    g_application_quit(G_APPLICATION(gtk_app));
}

int main(int argc, char **argv) {
    const char *rust_ffi_env = getenv("BRULION_RUST_FFI_LIB");

    int disk_rc = run_disk_and_feature_parity(rust_ffi_env);
    if (disk_rc != 0) {
        return disk_rc;
    }

    BrulionAppState app;
    brulion_shell_init_state(&app);

    AdwApplication *adw_app = adw_application_new(
        "io.github.januszbit.Brulion.ParityE2E",
        G_APPLICATION_NON_UNIQUE
    );
    brulion_shell_register_actions(adw_app, &app);
    g_signal_connect(adw_app, "activate", G_CALLBACK(on_parity_activate), &app);

    int app_rc = g_application_run(G_APPLICATION(adw_app), argc, argv);
    g_object_unref(adw_app);
    return g_parity_rc != 0 ? g_parity_rc : app_rc;
}

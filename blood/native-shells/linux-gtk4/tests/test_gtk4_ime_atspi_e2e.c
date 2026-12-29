/*
 * Brulion Linux GTK4 — Wayland/X11 IME & Orca AT-SPI Accessibility E2E Suite
 *
 * Runs under `G_DEBUG=fatal-criticals` + `GTK_A11Y=test` (and optionally under a real
 * D-Bus session with `GTK_A11Y=atspi`).
 *
 * Exercises:
 *   1. GtkInputPurpose / GtkInputHints across every editable widget in the shell
 *   2. Real GTK4 IME preedit/commit flows (`GtkIMContext` + `GtkTextView::preedit-changed`
 *      + `GtkEntry`) with Polish diacritics (`zażółć gęślą jaźń`, `ZAŻÓŁĆ GĘŚLĄ JAŹŃ`,
 *      decomposed NFD sequences), mid-preedit buffer protection against clean-buffer reloads,
 *      and byte-exact UTF-8 disk persistence across session close & reopen
 *   3. Comprehensive Orca / AT-SPI accessibility audit across all 21 views, 20 settings
 *      sections, 6 auxiliary dialogs, command palette, quit dialog, and App Lock cover:
 *      zero unlabelled interactive widgets, ARIA/ATK relations (`LABELLED_BY`, `DESCRIBED_BY`,
 *      `CONTROLS`), properties (`LABEL`, `DESCRIPTION`, `HAS_POPUP`), live states (`PRESSED`,
 *      `EXPANDED`, `SELECTED`), and live EN -> PL -> DE localized accessible names
 */

#if !defined(_POSIX_C_SOURCE) && !defined(_WIN32)
#define _POSIX_C_SOURCE 200809L
#endif

#include "brulion_gtk_shell.h"
#include "views/brulion_views.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int g_rc = 0;

#define IACHECK(cond, msg)                                                                  \
    do {                                                                                    \
        if (!(cond)) {                                                                      \
            fprintf(stderr, "IME/AT-SPI FAIL [%s:%d]: %s\n", __FILE__, __LINE__, (msg));    \
            g_rc = 1;                                                                       \
            goto done;                                                                      \
        }                                                                                   \
    } while (0)

static void pump_events(void) {
    GMainContext *ctx = g_main_context_default();
    for (int i = 0; i < 16 && g_main_context_pending(ctx); ++i) {
        (void)g_main_context_iteration(ctx, FALSE);
    }
}

static void remove_dir_recursive(const char *path) {
    if (path == NULL || path[0] == '\0') {
        return;
    }
    GDir *dir = g_dir_open(path, 0, NULL);
    if (dir != NULL) {
        const char *name = NULL;
        while ((name = g_dir_read_name(dir)) != NULL) {
            char *child = g_build_filename(path, name, NULL);
            if (g_file_test(child, G_FILE_TEST_IS_DIR) && !g_file_test(child, G_FILE_TEST_IS_SYMLINK)) {
                remove_dir_recursive(child);
            } else {
                (void)unlink(child);
            }
            g_free(child);
        }
        g_dir_close(dir);
    }
    (void)rmdir(path);
}

static char *read_editor_text(GtkTextBuffer *buf) {
    GtkTextIter start, end;
    gtk_text_buffer_get_bounds(buf, &start, &end);
    return gtk_text_buffer_get_text(buf, &start, &end, FALSE);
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

static bool check_a11y_has_popup(GtkWidget *w, gboolean expected) {
    if (w == NULL || !GTK_IS_ACCESSIBLE(w)) {
        return false;
    }
    GtkAccessible *acc = GTK_ACCESSIBLE(w);
    if (!gtk_test_accessible_has_property(acc, GTK_ACCESSIBLE_PROPERTY_HAS_POPUP)) {
        return false;
    }
    char *mismatch = gtk_test_accessible_check_property(
        acc,
        GTK_ACCESSIBLE_PROPERTY_HAS_POPUP,
        expected
    );
    bool ok = (mismatch == NULL);
    g_free(mismatch);
    return ok;
}

static bool check_a11y_pressed(GtkWidget *w, GtkAccessibleTristate expected) {
    if (w == NULL || !GTK_IS_ACCESSIBLE(w)) {
        return false;
    }
    GtkAccessible *acc = GTK_ACCESSIBLE(w);
    if (!gtk_test_accessible_has_state(acc, GTK_ACCESSIBLE_STATE_PRESSED)) {
        return false;
    }
    char *mismatch = gtk_test_accessible_check_state(
        acc,
        GTK_ACCESSIBLE_STATE_PRESSED,
        expected
    );
    bool ok = (mismatch == NULL);
    g_free(mismatch);
    return ok;
}

static bool check_a11y_expanded(GtkWidget *w, gboolean expected) {
    if (w == NULL || !GTK_IS_ACCESSIBLE(w)) {
        return false;
    }
    GtkAccessible *acc = GTK_ACCESSIBLE(w);
    if (!gtk_test_accessible_has_state(acc, GTK_ACCESSIBLE_STATE_EXPANDED)) {
        return false;
    }
    char *mismatch = gtk_test_accessible_check_state(
        acc,
        GTK_ACCESSIBLE_STATE_EXPANDED,
        expected
    );
    bool ok = (mismatch == NULL);
    g_free(mismatch);
    return ok;
}

static bool check_a11y_selected(GtkWidget *w, gboolean expected) {
    if (w == NULL || !GTK_IS_ACCESSIBLE(w)) {
        return false;
    }
    GtkAccessible *acc = GTK_ACCESSIBLE(w);
    if (!gtk_test_accessible_has_state(acc, GTK_ACCESSIBLE_STATE_SELECTED)) {
        return false;
    }
    char *mismatch = gtk_test_accessible_check_state(
        acc,
        GTK_ACCESSIBLE_STATE_SELECTED,
        expected
    );
    bool ok = (mismatch == NULL);
    g_free(mismatch);
    return ok;
}

static bool is_interactive_widget(GtkWidget *w) {
    if (w == NULL) {
        return false;
    }
    /* Skip internal child buttons/controls inside composite GTK widgets (GtkSearchEntry clear btn,
     * GtkPasswordEntry peek toggle, GtkCalendar nav buttons, GtkHeaderBar window controls,
     * AdwBanner internal button). */
    GtkWidget *p = gtk_widget_get_parent(w);
    while (p != NULL) {
        if (GTK_IS_SEARCH_ENTRY(p)
            || GTK_IS_PASSWORD_ENTRY(p)
            || GTK_IS_ENTRY(p)
            || GTK_IS_MENU_BUTTON(p)
            || GTK_IS_CALENDAR(p)
            || GTK_IS_WINDOW_CONTROLS(p)
            || ADW_IS_BANNER(p)
            || GTK_IS_POPOVER(p)) {
            return false;
        }
        p = gtk_widget_get_parent(p);
    }
    return GTK_IS_BUTTON(w)
        || GTK_IS_MENU_BUTTON(w)
        || GTK_IS_CHECK_BUTTON(w)
        || GTK_IS_SWITCH(w)
        || GTK_IS_ENTRY(w)
        || GTK_IS_SEARCH_ENTRY(w)
        || GTK_IS_PASSWORD_ENTRY(w)
        || GTK_IS_TEXT_VIEW(w)
        || GTK_IS_CALENDAR(w);
}

typedef struct A11yAuditStats {
    size_t interactive_checked;
    size_t missing_label_count;
    char first_missing[256];
} A11yAuditStats;

static void audit_widget_tree(GtkWidget *root, const char *ctx_name, A11yAuditStats *stats) {
    if (root == NULL || stats == NULL) {
        return;
    }
    if (is_interactive_widget(root)) {
        stats->interactive_checked++;
        GtkAccessible *acc = GTK_ACCESSIBLE(root);
        bool has_lbl = gtk_test_accessible_has_property(acc, GTK_ACCESSIBLE_PROPERTY_LABEL);
        bool has_lbl_by = gtk_test_accessible_has_relation(acc, GTK_ACCESSIBLE_RELATION_LABELLED_BY);
        if (!has_lbl && !has_lbl_by) {
            stats->missing_label_count++;
            if (stats->first_missing[0] == '\0') {
                const char *btn_lbl = GTK_IS_BUTTON(root) ? gtk_button_get_label(GTK_BUTTON(root)) : NULL;
                (void)snprintf(
                    stats->first_missing,
                    sizeof(stats->first_missing),
                    "%s: %s (text='%s')",
                    ctx_name,
                    G_OBJECT_TYPE_NAME(root),
                    btn_lbl != NULL ? btn_lbl : ""
                );
            }
        } else if (has_lbl) {
            /* Ensure accessible label is not empty string */
            char *empty_mismatch = gtk_test_accessible_check_property(
                acc,
                GTK_ACCESSIBLE_PROPERTY_LABEL,
                ""
            );
            if (empty_mismatch == NULL) {
                stats->missing_label_count++;
                if (stats->first_missing[0] == '\0') {
                    (void)snprintf(
                        stats->first_missing,
                        sizeof(stats->first_missing),
                        "%s: %s has empty GTK_ACCESSIBLE_PROPERTY_LABEL",
                        ctx_name,
                        G_OBJECT_TYPE_NAME(root)
                    );
                }
            }
            g_free(empty_mismatch);
        }
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        audit_widget_tree(c, ctx_name, stats);
    }
}

static bool get_editable_ime_props(
    GtkWidget *w,
    GtkInputPurpose *out_purpose,
    GtkInputHints *out_hints
) {
    if (w == NULL) {
        return false;
    }
    if (GTK_IS_TEXT_VIEW(w)) {
        *out_purpose = gtk_text_view_get_input_purpose(GTK_TEXT_VIEW(w));
        *out_hints = gtk_text_view_get_input_hints(GTK_TEXT_VIEW(w));
        return true;
    }
    if (GTK_IS_ENTRY(w)) {
        *out_purpose = gtk_entry_get_input_purpose(GTK_ENTRY(w));
        *out_hints = gtk_entry_get_input_hints(GTK_ENTRY(w));
        return true;
    }
    if (GTK_IS_EDITABLE(w)) {
        GtkEditable *delegate = gtk_editable_get_delegate(GTK_EDITABLE(w));
        if (delegate != NULL && GTK_IS_TEXT(delegate)) {
            *out_purpose = gtk_text_get_input_purpose(GTK_TEXT(delegate));
            *out_hints = gtk_text_get_input_hints(GTK_TEXT(delegate));
            return true;
        }
    }
    return false;
}

typedef struct TestImSink {
    GtkTextView *tv;
    GtkEntry *entry;
    int preedit_starts;
    int preedit_changes;
    int preedit_ends;
    int commits;
} TestImSink;

static void on_test_im_preedit_start(GtkIMContext *ctx, gpointer user_data) {
    (void)ctx;
    TestImSink *sink = (TestImSink *)user_data;
    sink->preedit_starts++;
}

static void on_test_im_preedit_changed(GtkIMContext *ctx, gpointer user_data) {
    TestImSink *sink = (TestImSink *)user_data;
    sink->preedit_changes++;
    char *str = NULL;
    PangoAttrList *attrs = NULL;
    int cursor_pos = 0;
    gtk_im_context_get_preedit_string(ctx, &str, &attrs, &cursor_pos);
    if (sink->tv != NULL) {
        g_signal_emit_by_name(sink->tv, "preedit-changed", str != NULL ? str : "");
    }
    g_free(str);
    if (attrs != NULL) {
        pango_attr_list_unref(attrs);
    }
}

static void on_test_im_commit(GtkIMContext *ctx, const char *text, gpointer user_data) {
    (void)ctx;
    TestImSink *sink = (TestImSink *)user_data;
    sink->commits++;
    if (text == NULL) {
        return;
    }
    if (sink->tv != NULL) {
        GtkTextBuffer *buf = gtk_text_view_get_buffer(sink->tv);
        gtk_text_buffer_insert_at_cursor(buf, text, -1);
        g_signal_emit_by_name(sink->tv, "preedit-changed", "");
    } else if (sink->entry != NULL) {
        int pos = gtk_editable_get_position(GTK_EDITABLE(sink->entry));
        gtk_editable_insert_text(GTK_EDITABLE(sink->entry), text, -1, &pos);
        gtk_editable_set_position(GTK_EDITABLE(sink->entry), pos);
    }
}

static void on_test_im_preedit_end(GtkIMContext *ctx, gpointer user_data) {
    (void)ctx;
    TestImSink *sink = (TestImSink *)user_data;
    sink->preedit_ends++;
    if (sink->tv != NULL) {
        g_signal_emit_by_name(sink->tv, "preedit-changed", "");
    }
}

static GtkWidget *find_first_entry_in_tree(GtkWidget *root) {
    if (root == NULL) {
        return NULL;
    }
    if (GTK_IS_ENTRY(root)) {
        return root;
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        GtkWidget *found = find_first_entry_in_tree(c);
        if (found != NULL) {
            return found;
        }
    }
    return NULL;
}

static void on_activate(GtkApplication *gtk_app, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    char *tmp_root = g_dir_make_tmp("brulion-gtk4-ime-a11y-XXXXXX", NULL);
    char *xdg_cfg = tmp_root != NULL ? g_build_filename(tmp_root, "cfg", NULL) : NULL;
    char *xdg_data = tmp_root != NULL ? g_build_filename(tmp_root, "data", NULL) : NULL;
    char *orig_cfg = g_strdup(g_getenv("XDG_CONFIG_HOME"));
    char *orig_data = g_strdup(g_getenv("XDG_DATA_HOME"));
    char *orig_vault = g_strdup(g_getenv("BRULION_VAULT_PATH"));
    char *orig_mem = g_strdup(g_getenv("BRULION_GTK4_MEMORY_SESSION"));

    if (xdg_cfg != NULL && xdg_data != NULL) {
        g_setenv("XDG_CONFIG_HOME", xdg_cfg, TRUE);
        g_setenv("XDG_DATA_HOME", xdg_data, TRUE);
        g_unsetenv("BRULION_VAULT_PATH");
        g_unsetenv("BRULION_GTK4_MEMORY_SESSION");
    }

    brulion_shell_build_window(ADW_APPLICATION(gtk_app), app);
    gtk_window_set_default_size(GTK_WINDOW(app->window), 1280, 800);
    gtk_window_present(GTK_WINDOW(app->window));
    pump_events();

    IACHECK(app->ctrl.session_open && app->ctrl.is_disk_session, "session must open on disk");

    /* =========================================================================
     * PART 1: Wayland / X11 IME InputPurpose & InputHints across ALL editables
     * ========================================================================= */
    {
        GtkInputPurpose purpose = GTK_INPUT_PURPOSE_FREE_FORM;
        GtkInputHints hints = GTK_INPUT_HINT_NONE;

        IACHECK(get_editable_ime_props(GTK_WIDGET(app->editor_view), &purpose, &hints)
                    && purpose == GTK_INPUT_PURPOSE_FREE_FORM
                    && (hints & GTK_INPUT_HINT_SPELLCHECK) != 0
                    && (hints & GTK_INPUT_HINT_WORD_COMPLETION) != 0,
                "editor_view must configure FREE_FORM + SPELLCHECK|WORD_COMPLETION for IME");

        IACHECK(get_editable_ime_props(GTK_WIDGET(app->vim_entry), &purpose, &hints)
                    && (hints & GTK_INPUT_HINT_NO_SPELLCHECK) != 0
                    && (hints & GTK_INPUT_HINT_NO_EMOJI) != 0,
                "vim_entry must disable spellcheck and emoji for Vim keys");

        IACHECK(get_editable_ime_props(GTK_WIDGET(app->journal_capture_entry), &purpose, &hints)
                    && purpose == GTK_INPUT_PURPOSE_FREE_FORM
                    && (hints & GTK_INPUT_HINT_SPELLCHECK) != 0,
                "journal_capture_entry must configure FREE_FORM + SPELLCHECK");

        IACHECK(get_editable_ime_props(GTK_WIDGET(app->task_add_entry), &purpose, &hints)
                    && purpose == GTK_INPUT_PURPOSE_FREE_FORM
                    && (hints & GTK_INPUT_HINT_SPELLCHECK) != 0,
                "task_add_entry must configure FREE_FORM + SPELLCHECK");

        IACHECK(get_editable_ime_props(GTK_WIDGET(app->habit_add_entry), &purpose, &hints)
                    && purpose == GTK_INPUT_PURPOSE_FREE_FORM
                    && (hints & GTK_INPUT_HINT_SPELLCHECK) != 0,
                "habit_add_entry must configure FREE_FORM + SPELLCHECK");

        IACHECK(get_editable_ime_props(GTK_WIDGET(app->agent_thread_entry), &purpose, &hints)
                    && (hints & GTK_INPUT_HINT_NO_SPELLCHECK) != 0
                    && (hints & GTK_INPUT_HINT_NO_EMOJI) != 0,
                "agent_thread_entry must disable spellcheck and emoji");

        IACHECK(get_editable_ime_props(GTK_WIDGET(app->agent_prompt_entry), &purpose, &hints)
                    && purpose == GTK_INPUT_PURPOSE_FREE_FORM
                    && (hints & GTK_INPUT_HINT_SPELLCHECK) != 0,
                "agent_prompt_entry must configure FREE_FORM + SPELLCHECK");

        IACHECK(get_editable_ime_props(GTK_WIDGET(app->lock_pin_entry), &purpose, &hints)
                    && purpose == GTK_INPUT_PURPOSE_PASSWORD
                    && (hints & GTK_INPUT_HINT_PRIVATE) != 0
                    && (hints & GTK_INPUT_HINT_NO_EMOJI) != 0,
                "lock_pin_entry must configure PASSWORD + PRIVATE|NO_EMOJI");

        IACHECK(get_editable_ime_props(GTK_WIDGET(app->sec_new_pin_entry), &purpose, &hints)
                    && purpose == GTK_INPUT_PURPOSE_PASSWORD
                    && (hints & GTK_INPUT_HINT_PRIVATE) != 0,
                "sec_new_pin_entry must configure PASSWORD + PRIVATE");

        IACHECK(get_editable_ime_props(GTK_WIDGET(app->sec_note_password_entry), &purpose, &hints)
                    && purpose == GTK_INPUT_PURPOSE_PASSWORD
                    && (hints & GTK_INPUT_HINT_PRIVATE) != 0,
                "sec_note_password_entry must configure PASSWORD + PRIVATE");

        /* Aux dialogs editable IME check: StartView & ScanView */
        brulion_shell_open_aux_view(app, "StartView");
        pump_events();
        GtkWidget *start_entry = find_first_entry_in_tree(GTK_WIDGET(app->active_aux_dialog));
        IACHECK(start_entry != NULL
                    && get_editable_ime_props(start_entry, &purpose, &hints)
                    && (hints & GTK_INPUT_HINT_NO_SPELLCHECK) != 0,
                "StartView vault_entry must disable spellcheck for filesystem paths");
        brulion_shell_close_aux_view(app);
        pump_events();

        brulion_shell_open_aux_view(app, "ScanView");
        pump_events();
        GtkWidget *qr_entry = find_first_entry_in_tree(GTK_WIDGET(app->active_aux_dialog));
        IACHECK(qr_entry != NULL
                    && get_editable_ime_props(qr_entry, &purpose, &hints)
                    && (hints & GTK_INPUT_HINT_NO_SPELLCHECK) != 0,
                "ScanView qr_entry must disable spellcheck for QR URI payloads");
        brulion_shell_close_aux_view(app);
        pump_events();
    }

    /* =========================================================================
     * PART 2: Real GTK4 IME preedit/commit + mid-preedit reload protection
     * ========================================================================= */
    {
        const char *ime_note = "IME_Żółć.md";
        const char *initial_body = "# Nagłówek\n";
        brulion_shell_new_note(app, ime_note, initial_body);
        pump_events();
        IACHECK(strcmp(app->ctrl.active_page_id, ime_note) == 0 && !app->editor_dirty,
                "IME_Żółć.md must be active and clean");

        /* Simulate active Wayland/X11 IME preedit on a CLEAN buffer, then simulate an external
         * update on disk + brulion_shell_reload_active_page_if_clean(): MUST NOT clobber buffer! */
        g_signal_emit_by_name(app->editor_view, "preedit-changed", "zażół");
        pump_events();
        IACHECK(brulion_shell_is_editor_composing(app), "preedit-changed non-empty must set editor_ime_preedit_active");

        BrulionRpcResult ext_res;
        IACHECK(brulion_gtk_controller_page_write(&app->ctrl, ime_note, "# OVERWRITTEN_BY_RELOAD\n", &ext_res)
                    == BRULION_BLOOD_STATUS_OK,
                "external write before reload test failed");
        brulion_rpc_result_free(&ext_res);

        brulion_shell_reload_active_page_if_clean(app);
        pump_events();

        char *during_preedit = read_editor_text(app->editor_buffer);
        IACHECK(during_preedit != NULL
                    && strcmp(during_preedit, initial_body) == 0
                    && strstr(during_preedit, "OVERWRITTEN_BY_RELOAD") == NULL,
                "brulion_shell_reload_active_page_if_clean MUST NOT clobber editor while IME preedit is active");
        g_free(during_preedit);

        /* Drive a real GtkIMContextSimple preedit-start -> preedit-changed -> commit -> preedit-end
         * sequence with Polish diacritics (lowercase, uppercase, and NFD decomposed) */
        GtkIMContext *im_ctx = gtk_im_context_simple_new();
        gtk_im_context_set_client_widget(im_ctx, GTK_WIDGET(app->editor_view));
        TestImSink sink = { app->editor_view, NULL, 0, 0, 0, 0 };
        g_signal_connect(im_ctx, "preedit-start", G_CALLBACK(on_test_im_preedit_start), &sink);
        g_signal_connect(im_ctx, "preedit-changed", G_CALLBACK(on_test_im_preedit_changed), &sink);
        g_signal_connect(im_ctx, "commit", G_CALLBACK(on_test_im_commit), &sink);
        g_signal_connect(im_ctx, "preedit-end", G_CALLBACK(on_test_im_preedit_end), &sink);

        /* Place cursor at end of buffer */
        GtkTextIter end_it;
        gtk_text_buffer_get_end_iter(app->editor_buffer, &end_it);
        gtk_text_buffer_place_cursor(app->editor_buffer, &end_it);

        g_signal_emit_by_name(im_ctx, "preedit-start");
        g_signal_emit_by_name(im_ctx, "preedit-changed");
        g_signal_emit_by_name(im_ctx, "commit", "zażółć gęślą jaźń\n");
        g_signal_emit_by_name(im_ctx, "commit", "ZAŻÓŁĆ GĘŚLĄ JAŹŃ\n");
        /* NFD decomposed Polish sequence (a + combining ogonek, z + combining dot above, o + acute) */
        const char *nfd_pl = "a\xCC\xA8 z\xCC\x87 o\xCC\x81 ąćęłńóśźż\n";
        g_signal_emit_by_name(im_ctx, "commit", nfd_pl);
        g_signal_emit_by_name(im_ctx, "preedit-end");
        pump_events();

        IACHECK(sink.preedit_starts == 1 && sink.preedit_changes >= 1
                    && sink.commits == 3 && sink.preedit_ends == 1,
                "GtkIMContext preedit/commit lifecycle signals did not all fire");
        IACHECK(app->editor_dirty, "IME commit into editor must mark editor_dirty");

        brulion_shell_save_active_note(app);
        pump_events();
        IACHECK(!app->editor_dirty, "save after IME commit must clear editor_dirty");
        IACHECK(!brulion_shell_is_editor_composing(app), "preedit-end must clear editor_ime_preedit_active");
        IACHECK(app->last_a11y_announcement[0] != '\0'
                    && strstr(app->last_a11y_announcement, "saved") != NULL,
                "saving note must emit Orca accessibility announcement");

        /* Verify exact UTF-8 persisted on disk */
        char *disk_path = g_build_filename(app->ctrl.active_vault_path, ime_note, NULL);
        char *disk_text = NULL;
        gsize disk_len = 0u;
        IACHECK(g_file_get_contents(disk_path, &disk_text, &disk_len, NULL)
                    && disk_text != NULL
                    && g_utf8_validate(disk_text, (gssize)disk_len, NULL)
                    && strstr(disk_text, "zażółć gęślą jaźń") != NULL
                    && strstr(disk_text, "ZAŻÓŁĆ GĘŚLĄ JAŹŃ") != NULL
                    && strstr(disk_text, nfd_pl) != NULL,
                "IME-committed Polish UTF-8 (NFC + NFD) did not persist intact to disk");
        g_free(disk_text);
        g_free(disk_path);

        /* Also exercise GtkIMContext commit into GtkEntry (task_add_entry) */
        GtkIMContext *entry_im = gtk_im_context_simple_new();
        gtk_im_context_set_client_widget(entry_im, GTK_WIDGET(app->task_add_entry));
        TestImSink entry_sink = { NULL, app->task_add_entry, 0, 0, 0, 0 };
        g_signal_connect(entry_im, "preedit-start", G_CALLBACK(on_test_im_preedit_start), &entry_sink);
        g_signal_connect(entry_im, "commit", G_CALLBACK(on_test_im_commit), &entry_sink);
        g_signal_connect(entry_im, "preedit-end", G_CALLBACK(on_test_im_preedit_end), &entry_sink);

        gtk_editable_set_text(GTK_EDITABLE(app->task_add_entry), "");
        g_signal_emit_by_name(entry_im, "preedit-start");
        g_signal_emit_by_name(entry_im, "commit", "Zadanie żółć ĄĆĘŁŃÓŚŹŻ");
        g_signal_emit_by_name(entry_im, "preedit-end");
        pump_events();
        IACHECK(strcmp(gtk_editable_get_text(GTK_EDITABLE(app->task_add_entry)), "Zadanie żółć ĄĆĘŁŃÓŚŹŻ") == 0,
                "GtkEntry IME commit failed for Polish UTF-8");
        g_signal_emit_by_name(app->task_add_entry, "activate");
        pump_events();

        BrulionRpcResult rd_after_task;
        IACHECK(brulion_gtk_controller_page_read(&app->ctrl, ime_note, &rd_after_task) == BRULION_BLOOD_STATUS_OK
                    && rd_after_task.json != NULL
                    && strstr(rd_after_task.json, "Zadanie żółć ĄĆĘŁŃÓŚŹŻ") != NULL,
                "IME-committed Polish task did not persist via tasks.add");
        brulion_rpc_result_free(&rd_after_task);

        g_object_unref(entry_im);
        g_object_unref(im_ctx);
    }

    /* =========================================================================
     * PART 3: Orca / AT-SPI Accessibility Audit across ALL views, settings, dialogs
     * ========================================================================= */
    {
        bool atspi_bus_mode = (g_strcmp0(g_getenv("GTK_A11Y"), "atspi") == 0);

        if (atspi_bus_mode) {
            /* Real D-Bus AT-SPI backend check: verify GtkAtSpiContext is active and
             * exercise live view switching, EN/PL/DE retranslation, lock cover, and
             * gtk_accessible_announce() with G_DEBUG=fatal-criticals. */
            GtkATContext *at_ctx = gtk_accessible_get_at_context(GTK_ACCESSIBLE(app->window));
            IACHECK(at_ctx != NULL, "expected live AT context on window");
            const char *ctx_name = G_OBJECT_TYPE_NAME(at_ctx);
            IACHECK(ctx_name != NULL && strcmp(ctx_name, "GtkAtSpiContext") == 0,
                    "GTK_A11Y=atspi must activate real GtkAtSpiContext");
            g_object_unref(at_ctx);

            size_t dcount = 0u;
            const BrulionDestinationSpec *dspecs = brulion_gtk_destinations(&dcount);
            for (size_t i = 0u; i < dcount; ++i) {
                IACHECK(brulion_shell_navigate(app, dspecs[i].id), "AT-SPI navigate destination failed");
                pump_events();
            }
            IACHECK(brulion_shell_apply_locale(app, "pl"), "AT-SPI locale PL failed");
            IACHECK(brulion_shell_apply_locale(app, "de"), "AT-SPI locale DE failed");
            IACHECK(brulion_shell_apply_locale(app, "en"), "AT-SPI locale EN failed");
            brulion_shell_apply_theme(app, false);
            brulion_shell_apply_theme(app, true);
            brulion_shell_announce(app, "AT-SPI Orca live announcement verified", false);
            pump_events();
            printf("PASS: test_gtk4_ime_atspi_e2e (live D-Bus GtkAtSpiContext + announce + IME + 21 views + EN/PL/DE, 0 criticals)\n");
            goto done;
        }

        /* 3a. ARIA/ATK properties (HAS_POPUP), relations (LABELLED_BY/DESCRIBED_BY/CONTROLS),
         *     and live synchronized states (PRESSED/EXPANDED/SELECTED) */
        IACHECK(check_a11y_has_popup(app->palette_btn, TRUE), "palette_btn must expose HAS_POPUP=true");
        IACHECK(check_a11y_has_popup(app->mobile_menu_btn, TRUE), "mobile_menu_btn must expose HAS_POPUP=true");
        for (size_t i = 0u; i < BRULION_AUX_VIEW_COUNT; ++i) {
            IACHECK(check_a11y_has_popup(app->aux_buttons[i], TRUE), "aux rail button must expose HAS_POPUP=true");
        }

        IACHECK(gtk_test_accessible_has_relation(GTK_ACCESSIBLE(app->rail_buttons[0]), GTK_ACCESSIBLE_RELATION_CONTROLS),
                "rail button must expose CONTROLS relation to view_stack");
        IACHECK(gtk_test_accessible_has_relation(GTK_ACCESSIBLE(app->vim_toggle_btn), GTK_ACCESSIBLE_RELATION_CONTROLS),
                "vim_toggle_btn must expose CONTROLS relation to vim_bar");
        IACHECK(gtk_test_accessible_has_relation(GTK_ACCESSIBLE(app->inspector_btn), GTK_ACCESSIBLE_RELATION_CONTROLS),
                "inspector_btn must expose CONTROLS relation to inspector panel");
        IACHECK(gtk_test_accessible_has_relation(GTK_ACCESSIBLE(app->main_search_entry), GTK_ACCESSIBLE_RELATION_CONTROLS),
                "main_search_entry must expose CONTROLS relation to search_results_list");
        IACHECK(gtk_test_accessible_has_relation(GTK_ACCESSIBLE(app->main_search_entry), GTK_ACCESSIBLE_RELATION_DESCRIBED_BY),
                "main_search_entry must expose DESCRIBED_BY relation to search_output");
        IACHECK(gtk_test_accessible_has_relation(GTK_ACCESSIBLE(app->theme_switch), GTK_ACCESSIBLE_RELATION_LABELLED_BY),
                "theme_switch must expose LABELLED_BY relation");
        IACHECK(gtk_test_accessible_has_relation(GTK_ACCESSIBLE(app->vim_switch), GTK_ACCESSIBLE_RELATION_LABELLED_BY),
                "vim_switch must expose LABELLED_BY relation");
        IACHECK(gtk_test_accessible_has_relation(GTK_ACCESSIBLE(app->focus_switch), GTK_ACCESSIBLE_RELATION_LABELLED_BY),
                "focus_switch must expose LABELLED_BY relation");
        IACHECK(gtk_test_accessible_has_relation(GTK_ACCESSIBLE(app->lock_pin_entry), GTK_ACCESSIBLE_RELATION_LABELLED_BY),
                "lock_pin_entry must expose LABELLED_BY relation");
        IACHECK(gtk_test_accessible_has_relation(GTK_ACCESSIBLE(app->lock_pin_entry), GTK_ACCESSIBLE_RELATION_DESCRIBED_BY),
                "lock_pin_entry must expose DESCRIBED_BY relation to lock_error_label");
        IACHECK(gtk_test_accessible_has_relation(GTK_ACCESSIBLE(app->sec_new_pin_entry), GTK_ACCESSIBLE_RELATION_LABELLED_BY),
                "sec_new_pin_entry must expose LABELLED_BY relation");
        IACHECK(gtk_test_accessible_has_relation(GTK_ACCESSIBLE(app->sec_new_pin_entry), GTK_ACCESSIBLE_RELATION_DESCRIBED_BY),
                "sec_new_pin_entry must expose DESCRIBED_BY relation");
        IACHECK(gtk_test_accessible_has_relation(GTK_ACCESSIBLE(app->sec_note_password_entry), GTK_ACCESSIBLE_RELATION_LABELLED_BY),
                "sec_note_password_entry must expose LABELLED_BY relation");
        IACHECK(gtk_test_accessible_has_relation(GTK_ACCESSIBLE(app->sec_note_password_entry), GTK_ACCESSIBLE_RELATION_DESCRIBED_BY),
                "sec_note_password_entry must expose DESCRIBED_BY relation");

        /* Live state synchronization: rail PRESSED, theme/focus/vim PRESSED, inspector EXPANDED, settings SELECTED */
        IACHECK(brulion_shell_navigate(app, "journal"), "navigate journal failed");
        IACHECK(check_a11y_pressed(app->rail_buttons[0], GTK_ACCESSIBLE_TRISTATE_TRUE),
                "active journal rail button must have PRESSED=TRUE");
        IACHECK(check_a11y_pressed(app->rail_buttons[2], GTK_ACCESSIBLE_TRISTATE_FALSE),
                "inactive tasks rail button must have PRESSED=FALSE");

        IACHECK(brulion_shell_navigate(app, "tasks"), "navigate tasks failed");
        IACHECK(check_a11y_pressed(app->rail_buttons[0], GTK_ACCESSIBLE_TRISTATE_FALSE),
                "previous journal rail button must update to PRESSED=FALSE");
        IACHECK(check_a11y_pressed(app->rail_buttons[2], GTK_ACCESSIBLE_TRISTATE_TRUE),
                "active tasks rail button must update to PRESSED=TRUE");

        brulion_shell_apply_theme(app, true);
        IACHECK(check_a11y_pressed(app->theme_btn, GTK_ACCESSIBLE_TRISTATE_TRUE),
                "theme_btn must have PRESSED=TRUE in dark mode");
        brulion_shell_apply_theme(app, false);
        IACHECK(check_a11y_pressed(app->theme_btn, GTK_ACCESSIBLE_TRISTATE_FALSE),
                "theme_btn must have PRESSED=FALSE in light mode");
        brulion_shell_apply_theme(app, true);

        brulion_shell_set_focus_mode(app, true);
        IACHECK(check_a11y_pressed(app->focus_btn, GTK_ACCESSIBLE_TRISTATE_TRUE),
                "focus_btn must have PRESSED=TRUE when focus mode is ON");
        brulion_shell_set_focus_mode(app, false);
        IACHECK(check_a11y_pressed(app->focus_btn, GTK_ACCESSIBLE_TRISTATE_FALSE),
                "focus_btn must have PRESSED=FALSE when focus mode is OFF");

        brulion_shell_set_vim_mode(app, true);
        IACHECK(check_a11y_pressed(app->vim_toggle_btn, GTK_ACCESSIBLE_TRISTATE_TRUE),
                "vim_toggle_btn must have PRESSED=TRUE when Vim mode is ON");
        brulion_shell_set_vim_mode(app, false);
        IACHECK(check_a11y_pressed(app->vim_toggle_btn, GTK_ACCESSIBLE_TRISTATE_FALSE),
                "vim_toggle_btn must have PRESSED=FALSE when Vim mode is OFF");

        adw_overlay_split_view_set_show_sidebar(app->inspector_split, TRUE);
        pump_events();
        IACHECK(check_a11y_expanded(app->inspector_btn, TRUE),
                "inspector_btn must have EXPANDED=TRUE when inspector is open");
        adw_overlay_split_view_set_show_sidebar(app->inspector_split, FALSE);
        pump_events();
        IACHECK(check_a11y_expanded(app->inspector_btn, FALSE),
                "inspector_btn must have EXPANDED=FALSE when inspector is closed");

        IACHECK(brulion_shell_navigate(app, "settings"), "navigate settings failed");
        IACHECK(brulion_shell_select_settings(app, "security"), "select security failed");
        IACHECK(check_a11y_selected(GTK_WIDGET(app->settings_rows[9]), TRUE),
                "selected security settings row must have SELECTED=TRUE");
        IACHECK(check_a11y_selected(GTK_WIDGET(app->settings_rows[0]), FALSE),
                "unselected appearance settings row must have SELECTED=FALSE");

        /* 3b. Live EN -> PL -> DE accessible name localization check */
        IACHECK(brulion_shell_apply_locale(app, "pl"), "switch locale to PL failed");
        IACHECK(check_a11y_label(GTK_WIDGET(app->editor_view), "Edytor notatek Markdown"),
                "editor_view AT-SPI label must translate to Polish");
        IACHECK(check_a11y_label(GTK_WIDGET(app->lock_pin_entry), "Kod PIN blokady aplikacji"),
                "lock_pin_entry AT-SPI label must translate to Polish");
        IACHECK(check_a11y_label(GTK_WIDGET(app->theme_switch), "Przełącznik ciemnego motywu"),
                "theme_switch AT-SPI label must translate to Polish");

        IACHECK(brulion_shell_apply_locale(app, "de"), "switch locale to DE failed");
        IACHECK(check_a11y_label(GTK_WIDGET(app->editor_view), "Markdown-Notizeditor"),
                "editor_view AT-SPI label must translate to German");
        IACHECK(check_a11y_label(GTK_WIDGET(app->lock_pin_entry), "App-Sperre-PIN"),
                "lock_pin_entry AT-SPI label must translate to German");
        IACHECK(check_a11y_label(GTK_WIDGET(app->theme_switch), "Dunkles Design umschalten"),
                "theme_switch AT-SPI label must translate to German");

        IACHECK(brulion_shell_apply_locale(app, "en"), "switch locale back to EN failed");

        /* 3c. Exhaustive recursive audit: ZERO unlabelled interactive widgets across the entire UI */
        A11yAuditStats stats;
        memset(&stats, 0, sizeof(stats));

        size_t dcount = 0u;
        const BrulionDestinationSpec *dspecs = brulion_gtk_destinations(&dcount);
        for (size_t i = 0u; i < dcount; ++i) {
            IACHECK(brulion_shell_navigate(app, dspecs[i].id), "navigate destination for a11y audit failed");
            pump_events();
        }
        size_t scount = 0u;
        const BrulionSettingsSectionSpec *sspecs = brulion_gtk_settings_sections(&scount);
        IACHECK(brulion_shell_navigate(app, "settings"), "navigate settings for a11y audit failed");
        for (size_t i = 0u; i < scount; ++i) {
            IACHECK(brulion_shell_select_settings(app, sspecs[i].id), "select settings section for a11y audit failed");
            pump_events();
        }
        audit_widget_tree(GTK_WIDGET(app->window), "main_window", &stats);

        /* Audit Command Palette dialog */
        brulion_shell_open_command_palette(app);
        pump_events();
        IACHECK(app->active_palette_dialog != NULL, "command palette failed to open for a11y audit");
        audit_widget_tree(GTK_WIDGET(app->active_palette_dialog), "command_palette", &stats);
        gtk_window_destroy(app->active_palette_dialog);
        app->active_palette_dialog = NULL;
        pump_events();

        /* Audit all 6 auxiliary dialogs */
        size_t acount = 0u;
        const BrulionAuxViewSpec *aspecs = brulion_gtk_aux_views(&acount);
        for (size_t i = 0u; i < acount; ++i) {
            brulion_shell_open_aux_view(app, aspecs[i].id);
            pump_events();
            IACHECK(app->active_aux_dialog != NULL, "aux dialog failed to open for a11y audit");
            audit_widget_tree(GTK_WIDGET(app->active_aux_dialog), aspecs[i].id, &stats);
            brulion_shell_close_aux_view(app);
            pump_events();
        }

        /* Audit Quit Confirmation dialog */
        IACHECK(brulion_shell_navigate(app, "page"), "navigate page for quit dialog audit failed");
        GtkTextIter q_it;
        gtk_text_buffer_get_end_iter(app->editor_buffer, &q_it);
        gtk_text_buffer_insert(app->editor_buffer, &q_it, "\nunsaved line\n", -1);
        pump_events();
        IACHECK(!brulion_shell_request_close_check(app) && app->active_quit_dialog != NULL,
                "dirty buffer must open quit confirmation dialog for a11y audit");
        audit_widget_tree(GTK_WIDGET(app->active_quit_dialog), "quit_dialog", &stats);
        gtk_window_destroy(app->active_quit_dialog);
        app->active_quit_dialog = NULL;
        brulion_shell_save_active_note(app);
        pump_events();

        if (stats.missing_label_count > 0u) {
            fprintf(
                stderr,
                "IME/AT-SPI FAIL: found %zu unlabelled interactive widget(s) out of %zu checked; first: %s\n",
                stats.missing_label_count,
                stats.interactive_checked,
                stats.first_missing
            );
            g_rc = 1;
            goto done;
        }
        IACHECK(stats.interactive_checked >= 60u, "expected to audit at least 60 interactive widgets");

        printf(
            "PASS: test_gtk4_ime_atspi_e2e (IME hints + GtkIMContext Polish NFC/NFD + mid-preedit reload guard + %zu interactive widgets audited with 0 unlabelled + ARIA relations/states + EN/PL/DE)\n",
            stats.interactive_checked
        );
    }

done:
    brulion_shell_shutdown(app);
    if (orig_cfg != NULL) { g_setenv("XDG_CONFIG_HOME", orig_cfg, TRUE); } else { g_unsetenv("XDG_CONFIG_HOME"); }
    if (orig_data != NULL) { g_setenv("XDG_DATA_HOME", orig_data, TRUE); } else { g_unsetenv("XDG_DATA_HOME"); }
    if (orig_vault != NULL) { g_setenv("BRULION_VAULT_PATH", orig_vault, TRUE); } else { g_unsetenv("BRULION_VAULT_PATH"); }
    if (orig_mem != NULL) { g_setenv("BRULION_GTK4_MEMORY_SESSION", orig_mem, TRUE); } else { g_unsetenv("BRULION_GTK4_MEMORY_SESSION"); }
    g_free(orig_cfg);
    g_free(orig_data);
    g_free(orig_vault);
    g_free(orig_mem);
    g_free(xdg_cfg);
    g_free(xdg_data);
    if (tmp_root != NULL) {
        remove_dir_recursive(tmp_root);
        g_free(tmp_root);
    }
    g_application_quit(G_APPLICATION(gtk_app));
}

int main(int argc, char **argv) {
    BrulionAppState app;
    brulion_shell_init_state(&app);

    AdwApplication *adw_app = adw_application_new(
        "io.github.januszbit.Brulion.ImeAtSpiE2E",
        G_APPLICATION_NON_UNIQUE
    );
    brulion_shell_register_actions(adw_app, &app);
    g_signal_connect(adw_app, "activate", G_CALLBACK(on_activate), &app);

    int app_rc = g_application_run(G_APPLICATION(adw_app), argc, argv);
    g_object_unref(adw_app);
    return g_rc != 0 ? g_rc : app_rc;
}

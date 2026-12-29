/*
 * Real GTK4 + Libadwaita GUI E2E Test Suite (`xvfb-run -a meson test`)
 *
 * Launches the real `AdwApplication` and full widget tree backed by live `libbrulion_blood.so`.
 * Runs under `G_DEBUG=fatal-criticals` in `meson.build` so any GTK/Adw critical fails immediately.
 */

#include "brulion_gtk_shell.h"
#include "views/brulion_views.h"

#include <locale.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int g_test_rc = 0;

#define E2E_CHECK(cond, msg)                                                          \
    do {                                                                              \
        if (!(cond)) {                                                                \
            fprintf(stderr, "GUI E2E FAIL [%s:%d]: %s\n", __FILE__, __LINE__, (msg)); \
            g_test_rc = 1;                                                            \
            goto done;                                                                \
        }                                                                             \
    } while (0)

static void pump_events(void) {
    GMainContext *ctx = g_main_context_default();
    for (int i = 0; i < 12 && g_main_context_pending(ctx); ++i) {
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
    if (buf == NULL) {
        return NULL;
    }
    GtkTextIter start, end;
    gtk_text_buffer_get_bounds(buf, &start, &end);
    return gtk_text_buffer_get_text(buf, &start, &end, FALSE);
}

static int get_editor_cursor_line(GtkTextBuffer *buf) {
    if (buf == NULL) {
        return -1;
    }
    GtkTextIter iter;
    gtk_text_buffer_get_iter_at_mark(buf, &iter, gtk_text_buffer_get_insert(buf));
    return gtk_text_iter_get_line(&iter);
}

static int get_editor_cursor_offset(GtkTextBuffer *buf) {
    if (buf == NULL) {
        return -1;
    }
    GtkTextIter iter;
    gtk_text_buffer_get_iter_at_mark(buf, &iter, gtk_text_buffer_get_insert(buf));
    return gtk_text_iter_get_line_offset(&iter);
}

static void feed_vim_via_bar(BrulionAppState *app, const char *keys) {
    gtk_editable_set_text(GTK_EDITABLE(app->vim_entry), keys);
    g_signal_emit_by_name(app->vim_entry, "activate");
    pump_events();
}

static void find_start_view_widgets(
    GtkWidget *root,
    GtkEntry **out_entry,
    GtkButton **out_open_btn,
    GtkLabel **out_status_lbl
) {
    if (root == NULL) {
        return;
    }
    if (*out_entry == NULL && GTK_IS_ENTRY(root)) {
        *out_entry = GTK_ENTRY(root);
    }
    if (*out_open_btn == NULL && GTK_IS_BUTTON(root)) {
        const char *lbl = gtk_button_get_label(GTK_BUTTON(root));
        if (lbl != NULL && strcmp(lbl, "Create / Open Vault") == 0) {
            *out_open_btn = GTK_BUTTON(root);
        }
    }
    if (*out_status_lbl == NULL && GTK_IS_LABEL(root)) {
        const char *txt = gtk_label_get_text(GTK_LABEL(root));
        if (txt != NULL && strstr(txt, "Select a vault path") != NULL) {
            *out_status_lbl = GTK_LABEL(root);
        }
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        find_start_view_widgets(c, out_entry, out_open_btn, out_status_lbl);
    }
}

static int count_page_rows_matching(GtkListBox *list, const char *expected_page_id, GtkListBoxRow **out_row) {
    if (out_row != NULL) {
        *out_row = NULL;
    }
    if (list == NULL || expected_page_id == NULL) {
        return 0;
    }
    int count = 0;
    for (GtkWidget *c = gtk_widget_get_first_child(GTK_WIDGET(list)); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        if (!GTK_IS_LIST_BOX_ROW(c)) {
            continue;
        }
        const char *pid = (const char *)g_object_get_data(G_OBJECT(c), "brulion-page-id");
        if (pid != NULL && strcmp(pid, expected_page_id) == 0) {
            count++;
            if (out_row != NULL && *out_row == NULL) {
                *out_row = GTK_LIST_BOX_ROW(c);
            }
        }
    }
    return count;
}

static int count_total_page_rows(GtkListBox *list) {
    if (list == NULL) {
        return 0;
    }
    int count = 0;
    for (GtkWidget *c = gtk_widget_get_first_child(GTK_WIDGET(list)); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        if (GTK_IS_LIST_BOX_ROW(c) && g_object_get_data(G_OBJECT(c), "brulion-page-id") != NULL) {
            count++;
        }
    }
    return count;
}

static GtkButton *find_button_by_label(GtkWidget *root, const char *label) {
    if (root == NULL || label == NULL) {
        return NULL;
    }
    if (GTK_IS_BUTTON(root)) {
        const char *lbl = gtk_button_get_label(GTK_BUTTON(root));
        if (lbl != NULL && strcmp(lbl, label) == 0) {
            return GTK_BUTTON(root);
        }
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        GtkButton *found = find_button_by_label(c, label);
        if (found != NULL) {
            return found;
        }
    }
    return NULL;
}

static size_t count_substring(const char *haystack, const char *needle) {
    if (haystack == NULL || needle == NULL || needle[0] == '\0') {
        return 0u;
    }
    size_t count = 0u;
    size_t nlen = strlen(needle);
    const char *p = haystack;
    while ((p = strstr(p, needle)) != NULL) {
        count++;
        p += nlen;
    }
    return count;
}

static void shutdown_session_window(BrulionAppState *app) {
    if (app == NULL) {
        return;
    }
    brulion_shell_shutdown(app);
    if (app->window != NULL) {
        gtk_window_destroy(GTK_WINDOW(app->window));
        app->window = NULL;
    }
    pump_events();
}

static int run_disk_persistence_e2e(AdwApplication *adw_app) {
    int rc = 0;
    char *tmp_root = g_dir_make_tmp("brulion-gtk4-persist-XXXXXX", NULL);
    if (tmp_root == NULL) {
        fprintf(stderr, "GUI E2E FAIL: g_dir_make_tmp failed\n");
        return 1;
    }

    char *orig_cfg = g_strdup(g_getenv("XDG_CONFIG_HOME"));
    char *orig_data = g_strdup(g_getenv("XDG_DATA_HOME"));
    char *orig_vault = g_strdup(g_getenv("BRULION_VAULT_PATH"));
    char *orig_mem = g_strdup(g_getenv("BRULION_GTK4_MEMORY_SESSION"));

    char *xdg_cfg = g_build_filename(tmp_root, "config", NULL);
    char *xdg_data = g_build_filename(tmp_root, "data", NULL);
    char *default_vault = g_build_filename(xdg_data, "brulion", "vault", NULL);
    char *second_vault = g_build_filename(tmp_root, "second-vault", NULL);
    char *override_vault = g_build_filename(tmp_root, "override-vault", NULL);
    char *not_a_dir_file = g_build_filename(tmp_root, "not-a-dir", NULL);
    char *last_vault_file = g_build_filename(xdg_cfg, "brulion", "last-vault.txt", NULL);
    char *default_zolc = g_build_filename(default_vault, "Żółć.md", NULL);
    char *default_welcome = g_build_filename(default_vault, "Welcome.md", NULL);
    char *second_zolc = g_build_filename(second_vault, "Żółć.md", NULL);
    char *second_welcome = g_build_filename(second_vault, "Welcome.md", NULL);

    g_setenv("XDG_CONFIG_HOME", xdg_cfg, TRUE);
    g_setenv("XDG_DATA_HOME", xdg_data, TRUE);
    g_unsetenv("BRULION_VAULT_PATH");
    g_unsetenv("BRULION_GTK4_MEMORY_SESSION");

    BrulionAppState s1;
    BrulionAppState s2;
    BrulionAppState s3;
    BrulionAppState s4;
    brulion_shell_init_state(&s1);
    brulion_shell_init_state(&s2);
    brulion_shell_init_state(&s3);
    brulion_shell_init_state(&s4);

    const char *custom_welcome = "# Powitanie\nZmodyfikowane powitanie: ąćęłńóśźż\n";
    const char *polish_body = "# Żółć\nTreść: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ\n";
    const char *second_body = "# Żółć w drugim sejfie\nąćęłńóśźż ĄĆĘŁŃÓŚŹŻ\n";

#define P_CHECK(cond, msg)                                                            \
    do {                                                                              \
        if (!(cond)) {                                                                \
            fprintf(stderr, "PERSIST E2E FAIL [%s:%d]: %s\n", __FILE__, __LINE__, (msg)); \
            rc = 1;                                                                   \
            goto persist_done;                                                        \
        }                                                                             \
    } while (0)

    /* Session 1: default launch must open persistent XDG disk session & seed Welcome.md once */
    brulion_shell_build_window(adw_app, &s1);
    pump_events();
    P_CHECK(s1.ctrl.session_open, "s1 session failed to open");
    P_CHECK(s1.ctrl.is_disk_session, "s1 must open disk session by default (not open_memory)");
    P_CHECK(s1.ctrl.crypto_tcb_verified, "s1 crypto TCB must verify fail-closed");
    P_CHECK(strcmp(s1.ctrl.active_vault_path, default_vault) == 0, "s1 active_vault_path must match XDG default vault");
    P_CHECK(g_file_test(default_vault, G_FILE_TEST_IS_DIR), "s1 default vault directory must exist on disk");
    P_CHECK(g_file_test(default_welcome, G_FILE_TEST_IS_REGULAR), "s1 must seed Welcome.md in empty vault");

    /* Edit and save Welcome.md so Session 2 proves startup never overwrites existing notes */
    P_CHECK(strcmp(s1.ctrl.active_page_id, "Welcome.md") == 0, "s1 must load Welcome.md as active page");
    gtk_text_buffer_set_text(s1.editor_buffer, custom_welcome, -1);
    pump_events();
    P_CHECK(s1.editor_dirty, "editing Welcome.md must set editor_dirty");
    brulion_shell_save_active_note(&s1);
    pump_events();
    P_CHECK(!s1.editor_dirty, "saving Welcome.md must clear editor_dirty");

    /* Create, edit, and save Polish note Żółć.md */
    brulion_shell_new_note(&s1, "Żółć.md", "# Żółć\nSzkic\n");
    pump_events();
    gtk_text_buffer_set_text(s1.editor_buffer, polish_body, -1);
    pump_events();
    brulion_shell_save_active_note(&s1);
    pump_events();
    P_CHECK(!s1.editor_dirty, "saving Żółć.md must clear editor_dirty");

    char *disk_content = NULL;
    P_CHECK(
        g_file_get_contents(default_zolc, &disk_content, NULL, NULL)
            && strstr(disk_content, "ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ") != NULL,
        "s1 Żółć.md content missing on disk"
    );
    g_free(disk_content);
    disk_content = NULL;

    shutdown_session_window(&s1);

    /* Session 2: reopen brand-new window against same XDG dirs */
    brulion_shell_build_window(adw_app, &s2);
    pump_events();
    P_CHECK(s2.ctrl.session_open && s2.ctrl.is_disk_session, "s2 must reopen disk session");
    P_CHECK(strcmp(s2.ctrl.active_vault_path, default_vault) == 0, "s2 vault path mismatch");
    P_CHECK(strcmp(s2.ctrl.active_page_id, "Welcome.md") == 0, "s2 must load first note into active_page_id");
    P_CHECK(!s2.editor_dirty, "s2 freshly loaded note must not be dirty");

    char *ed_welcome = read_editor_text(s2.editor_buffer);
    P_CHECK(
        ed_welcome != NULL && strcmp(ed_welcome, custom_welcome) == 0,
        "s2 must preserve modified Welcome.md instead of overwriting it with seed text"
    );
    g_free(ed_welcome);

    GtkListBoxRow *zolc_row = NULL;
    P_CHECK(count_page_rows_matching(s2.page_list, "Żółć.md", &zolc_row) == 1 && zolc_row != NULL,
            "s2 page_list must contain exactly one Żółć.md row");
    g_signal_emit_by_name(s2.page_list, "row-activated", zolc_row);
    pump_events();
    P_CHECK(strcmp(s2.ctrl.active_page_id, "Żółć.md") == 0, "activating Żółć.md row must set active_page_id");
    P_CHECK(!s2.editor_dirty, "loaded Żółć.md must not be dirty");
    char *ed_zolc = read_editor_text(s2.editor_buffer);
    P_CHECK(
        ed_zolc != NULL && strcmp(ed_zolc, polish_body) == 0,
        "s2 editor_buffer did not load full Polish content of Żółć.md"
    );
    g_free(ed_zolc);

    /* StartView: reject blank path and non-directory path honestly, then switch to second_vault */
    P_CHECK(g_file_set_contents(not_a_dir_file, "file", -1, NULL), "failed to create not-a-dir test file");
    brulion_shell_open_aux_view(&s2, "StartView");
    pump_events();
    P_CHECK(s2.active_aux_dialog != NULL, "StartView failed to open");

    GtkEntry *start_entry = NULL;
    GtkButton *start_open_btn = NULL;
    GtkLabel *start_status = NULL;
    find_start_view_widgets(GTK_WIDGET(s2.active_aux_dialog), &start_entry, &start_open_btn, &start_status);
    P_CHECK(start_entry != NULL && start_open_btn != NULL && start_status != NULL, "StartView controls not found");

    gtk_editable_set_text(GTK_EDITABLE(start_entry), "   ");
    g_signal_emit_by_name(start_open_btn, "clicked");
    pump_events();
    const char *st_blank = gtk_label_get_text(start_status);
    P_CHECK(st_blank != NULL && strstr(st_blank, "\"open\":true") == NULL, "StartView must reject blank path");
    P_CHECK(strcmp(s2.ctrl.active_vault_path, default_vault) == 0, "blank path must not change active vault");

    gtk_editable_set_text(GTK_EDITABLE(start_entry), not_a_dir_file);
    g_signal_emit_by_name(start_open_btn, "clicked");
    pump_events();
    const char *st_file = gtk_label_get_text(start_status);
    P_CHECK(st_file != NULL && strstr(st_file, "\"open\":true") == NULL, "StartView must reject regular file path");
    P_CHECK(strcmp(s2.ctrl.active_vault_path, default_vault) == 0, "invalid path must not change active vault");

    gtk_editable_set_text(GTK_EDITABLE(start_entry), second_vault);
    g_signal_emit_by_name(start_open_btn, "clicked");
    pump_events();
    const char *st_ok = gtk_label_get_text(start_status);
    P_CHECK(st_ok != NULL && strstr(st_ok, "\"open\":true") != NULL, "StartView failed to open/create second_vault");
    P_CHECK(strcmp(s2.ctrl.active_vault_path, second_vault) == 0, "s2 active_vault_path must switch to second_vault");
    P_CHECK(g_file_test(second_vault, G_FILE_TEST_IS_DIR), "second_vault directory must exist on disk");
    P_CHECK(s2.ctrl.active_page_id[0] == '\0', "switching to empty second_vault must clear active_page_id");
    char *empty_ed = read_editor_text(s2.editor_buffer);
    P_CHECK(empty_ed != NULL && empty_ed[0] == '\0', "switching to empty second_vault must clear editor_buffer");
    g_free(empty_ed);

    char *saved_last = NULL;
    P_CHECK(g_file_get_contents(last_vault_file, &saved_last, NULL, NULL), "last-vault.txt was not written");
    g_strstrip(saved_last);
    P_CHECK(strcmp(saved_last, second_vault) == 0, "last-vault.txt must remember second_vault");
    g_free(saved_last);

    brulion_shell_close_aux_view(&s2);
    brulion_shell_new_note(&s2, "Żółć.md", second_body);
    pump_events();
    P_CHECK(
        g_file_get_contents(second_zolc, &disk_content, NULL, NULL)
            && strcmp(disk_content, second_body) == 0,
        "second_vault Żółć.md did not persist on disk"
    );
    g_free(disk_content);
    disk_content = NULL;
    shutdown_session_window(&s2);

    /* Session 3: restart with no BRULION_VAULT_PATH -> must reopen second_vault from last-vault.txt */
    brulion_shell_build_window(adw_app, &s3);
    pump_events();
    P_CHECK(s3.ctrl.is_disk_session, "s3 must open disk session");
    P_CHECK(strcmp(s3.ctrl.active_vault_path, second_vault) == 0, "s3 must reopen remembered second_vault");
    P_CHECK(!g_file_test(second_welcome, G_FILE_TEST_EXISTS), "s3 must not seed Welcome.md into non-empty vault");
    P_CHECK(count_total_page_rows(s3.page_list) == 1, "s3 second_vault must have exactly one page row");
    P_CHECK(count_page_rows_matching(s3.page_list, "Żółć.md", NULL) == 1, "s3 must list Żółć.md");
    P_CHECK(strcmp(s3.ctrl.active_page_id, "Żółć.md") == 0, "s3 must auto-load Żółć.md as first note");
    P_CHECK(!s3.editor_dirty, "s3 auto-loaded note must not be dirty");
    char *s3_ed = read_editor_text(s3.editor_buffer);
    P_CHECK(s3_ed != NULL && strcmp(s3_ed, second_body) == 0, "s3 editor_buffer did not load second_vault Żółć.md");
    g_free(s3_ed);
    shutdown_session_window(&s3);

    /* Session 4: BRULION_VAULT_PATH override must take precedence without clobbering last-vault.txt */
    g_setenv("BRULION_VAULT_PATH", override_vault, TRUE);
    brulion_shell_build_window(adw_app, &s4);
    pump_events();
    P_CHECK(s4.ctrl.is_disk_session, "s4 must open disk session");
    P_CHECK(strcmp(s4.ctrl.active_vault_path, override_vault) == 0, "s4 must honor BRULION_VAULT_PATH");
    P_CHECK(g_file_test(override_vault, G_FILE_TEST_IS_DIR), "override_vault must exist on disk");
    saved_last = NULL;
    P_CHECK(g_file_get_contents(last_vault_file, &saved_last, NULL, NULL), "last-vault.txt missing after override");
    g_strstrip(saved_last);
    P_CHECK(strcmp(saved_last, second_vault) == 0, "BRULION_VAULT_PATH override must not clobber last-vault.txt");
    g_free(saved_last);
    shutdown_session_window(&s4);

    /* Session 5: explicit BRULION_GTK4_MEMORY_SESSION=1 -> StartView transitions cleanly to disk */
    char *mem_to_disk_vault = g_build_filename(tmp_root, "from-memory-vault", NULL);
    char *mem_to_disk_note = g_build_filename(mem_to_disk_vault, "PoPrzełączeniu.md", NULL);
    BrulionAppState s5;
    brulion_shell_init_state(&s5);
    g_unsetenv("BRULION_VAULT_PATH");
    g_setenv("BRULION_GTK4_MEMORY_SESSION", "1", TRUE);
    brulion_shell_build_window(adw_app, &s5);
    pump_events();
    if (!s5.ctrl.session_open || s5.ctrl.is_disk_session) {
        fprintf(stderr, "PERSIST E2E FAIL: BRULION_GTK4_MEMORY_SESSION=1 must open memory session\n");
        rc = 1;
    } else {
        brulion_shell_open_aux_view(&s5, "StartView");
        pump_events();
        GtkEntry *m_entry = NULL;
        GtkButton *m_open_btn = NULL;
        GtkLabel *m_status = NULL;
        if (s5.active_aux_dialog != NULL) {
            find_start_view_widgets(GTK_WIDGET(s5.active_aux_dialog), &m_entry, &m_open_btn, &m_status);
        }
        if (m_entry == NULL || m_open_btn == NULL || m_status == NULL) {
            fprintf(stderr, "PERSIST E2E FAIL: s5 StartView controls not found\n");
            rc = 1;
        } else {
            gtk_editable_set_text(GTK_EDITABLE(m_entry), mem_to_disk_vault);
            g_signal_emit_by_name(m_open_btn, "clicked");
            pump_events();
            if (!s5.ctrl.is_disk_session
                || !s5.ctrl.crypto_tcb_verified
                || strcmp(s5.ctrl.active_vault_path, mem_to_disk_vault) != 0
                || !g_file_test(mem_to_disk_vault, G_FILE_TEST_IS_DIR)) {
                fprintf(stderr, "PERSIST E2E FAIL: s5 StartView failed to transition memory -> disk\n");
                rc = 1;
            } else {
                const char *m_body = "# Przełączenie\nZ pamięci na dysk: ąćęłńóśźż\n";
                brulion_shell_close_aux_view(&s5);
                brulion_shell_new_note(&s5, "PoPrzełączeniu.md", m_body);
                pump_events();
                char *m_disk = NULL;
                if (!g_file_get_contents(mem_to_disk_note, &m_disk, NULL, NULL)
                    || strcmp(m_disk, m_body) != 0) {
                    fprintf(stderr, "PERSIST E2E FAIL: s5 note did not persist after memory -> disk switch\n");
                    rc = 1;
                }
                g_free(m_disk);
            }
        }
    }
    shutdown_session_window(&s5);
    g_free(mem_to_disk_note);
    g_free(mem_to_disk_vault);
    g_unsetenv("BRULION_GTK4_MEMORY_SESSION");

    if (rc == 0) {
        printf("PASS: test_gtk4_gui_e2e disk persistence (XDG default, Żółć.md restart, StartView switch, memory->disk, last-vault.txt, BRULION_VAULT_PATH)\n");
    }

#undef P_CHECK

persist_done:
    shutdown_session_window(&s1);
    shutdown_session_window(&s2);
    shutdown_session_window(&s3);
    shutdown_session_window(&s4);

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
    g_free(default_vault);
    g_free(second_vault);
    g_free(override_vault);
    g_free(not_a_dir_file);
    g_free(last_vault_file);
    g_free(default_zolc);
    g_free(default_welcome);
    g_free(second_zolc);
    g_free(second_welcome);
    remove_dir_recursive(tmp_root);
    g_free(tmp_root);
    return rc;
}

static void on_e2e_activate(GtkApplication *gtk_app, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;

    if (run_disk_persistence_e2e(ADW_APPLICATION(gtk_app)) != 0) {
        g_test_rc = 1;
        g_application_quit(G_APPLICATION(gtk_app));
        return;
    }

    char *gui_tmp = g_dir_make_tmp("brulion-gtk4-gui-XXXXXX", NULL);
    char *gui_cfg = gui_tmp != NULL ? g_build_filename(gui_tmp, "config", NULL) : NULL;
    char *gui_data = gui_tmp != NULL ? g_build_filename(gui_tmp, "data", NULL) : NULL;
    char *orig_cfg = g_strdup(g_getenv("XDG_CONFIG_HOME"));
    char *orig_data = g_strdup(g_getenv("XDG_DATA_HOME"));
    char *orig_vault = g_strdup(g_getenv("BRULION_VAULT_PATH"));
    if (gui_cfg != NULL && gui_data != NULL) {
        g_setenv("XDG_CONFIG_HOME", gui_cfg, TRUE);
        g_setenv("XDG_DATA_HOME", gui_data, TRUE);
        g_unsetenv("BRULION_VAULT_PATH");
    }

    brulion_shell_build_window(ADW_APPLICATION(gtk_app), app);
    gtk_window_present(GTK_WINDOW(app->window));
    pump_events();

    E2E_CHECK(app->ctrl.session_open, "live Blood session failed to open");
    E2E_CHECK(app->ctrl.crypto_tcb_verified, "crypto TCB must verify fail-closed at startup");

    /* 1. Visit ALL 21 canonical DestinationKind views */
    size_t dcount = 0u;
    const BrulionDestinationSpec *dspecs = brulion_gtk_destinations(&dcount);
    E2E_CHECK(dcount == 21u, "expected 21 destinations");
    for (size_t i = 0u; i < dcount; ++i) {
        E2E_CHECK(brulion_shell_navigate(app, dspecs[i].id), "brulion_shell_navigate failed");
        pump_events();
        const char *visible = gtk_stack_get_visible_child_name(app->view_stack);
        E2E_CHECK(visible != NULL && strcmp(visible, dspecs[i].id) == 0, "stack visible child mismatch");
    }

    /* 2. Visit ALL 20 canonical SettingsSectionId sections */
    E2E_CHECK(brulion_shell_navigate(app, "settings"), "navigate to settings failed");
    size_t scount = 0u;
    const BrulionSettingsSectionSpec *sspecs = brulion_gtk_settings_sections(&scount);
    E2E_CHECK(scount == 20u, "expected 20 settings sections");
    for (size_t i = 0u; i < scount; ++i) {
        E2E_CHECK(brulion_shell_select_settings(app, sspecs[i].id), "select_settings failed");
        pump_events();
        const char *vis_sec = gtk_stack_get_visible_child_name(app->settings_stack);
        E2E_CHECK(vis_sec != NULL && strcmp(vis_sec, sspecs[i].id) == 0, "settings stack child mismatch");
    }
    const char *android_txt = gtk_label_get_text(app->settings_status_labels[19]);
    E2E_CHECK(android_txt != NULL && strstr(android_txt, "Android") != NULL, "android section missing honest Linux note");

    /* 3. Open & close ALL 6 auxiliary views/dialogs (including Cairo DrawingBoard strokes) */
    size_t acount = 0u;
    const BrulionAuxViewSpec *aspecs = brulion_gtk_aux_views(&acount);
    E2E_CHECK(acount == 6u, "expected 6 aux views");
    for (size_t i = 0u; i < acount; ++i) {
        brulion_shell_open_aux_view(app, aspecs[i].id);
        pump_events();
        E2E_CHECK(app->active_aux_dialog != NULL, "aux dialog did not open");
        E2E_CHECK(strcmp(app->ctrl.active_aux_view, aspecs[i].id) == 0, "active_aux_view mismatch");

        if (strcmp(aspecs[i].id, "DrawingBoard") == 0) {
            GtkButton *coral_btn = find_button_by_label(GTK_WIDGET(app->active_aux_dialog), "Coral");
            GtkButton *blue_btn = find_button_by_label(GTK_WIDGET(app->active_aux_dialog), "Blue");
            GtkButton *ink_btn = find_button_by_label(GTK_WIDGET(app->active_aux_dialog), "Ink");
            GtkButton *save_btn = find_button_by_label(GTK_WIDGET(app->active_aux_dialog), "Save drawing");
            E2E_CHECK(coral_btn != NULL && blue_btn != NULL && ink_btn != NULL && save_btn != NULL,
                      "DrawingBoard tool buttons missing");

            /* Stroke 1: Coral (#ff7a66), width 3.25, fractional coords */
            g_signal_emit_by_name(coral_btn, "clicked");
            app->draw_width = 3.25;
            brulion_views_draw_add_point(app, 20.25, 20.5, true);
            brulion_views_draw_add_point(app, 90.75, 60.125, false);
            brulion_views_draw_add_point(app, 140.5, 45.25, false);

            /* Stroke 2: Blue (#87b8ff), width 5.5, reversed direction (p1 < p0) */
            g_signal_emit_by_name(blue_btn, "clicked");
            app->draw_width = 5.5;
            brulion_views_draw_add_point(app, 200.5, 110.75, true);
            brulion_views_draw_add_point(app, 160.25, 80.5, false);

            /* Stroke 3: Ink (#ededf0 in dark theme), width 2.5, 100 points (> fixed stack buffer) */
            g_signal_emit_by_name(ink_btn, "clicked");
            app->draw_width = 2.5;
            for (int p = 0; p < 100; ++p) {
                brulion_views_draw_add_point(
                    app,
                    (double)p * 2.5,
                    10.25 + (double)(p % 4) * 0.5,
                    p == 0
                );
            }
            pump_events();
            E2E_CHECK(app->draw_stroke_count == 3u && app->draw_point_count == 105u,
                      "DrawingBoard stroke recording failed");

            /* Exercise comma-decimal LC_NUMERIC locale if installed on host */
            char *orig_num_locale = g_strdup(setlocale(LC_NUMERIC, NULL));
            const char *comma_locale = setlocale(LC_NUMERIC, "pl_PL.UTF-8");
            if (comma_locale == NULL) {
                comma_locale = setlocale(LC_NUMERIC, "de_DE.UTF-8");
            }
            g_signal_emit_by_name(save_btn, "clicked");
            pump_events();
            if (orig_num_locale != NULL) {
                (void)setlocale(LC_NUMERIC, orig_num_locale);
            }
            g_free(orig_num_locale);

            const char *draw_status = gtk_label_get_text(app->draw_status_label);
            E2E_CHECK(draw_status != NULL && strstr(draw_status, "Saved 3 stroke(s) (105 pts)") != NULL,
                      "DrawingBoard Save drawing status did not report saved strokes/points");

            /* Read back via Blood drawing.read and verify every stroke, color, width, and point */
            BrulionRpcResult draw_read;
            uint32_t rst = brulion_gtk_controller_rpc(
                &app->ctrl,
                "drawing.read",
                "{\"path\":\"Rysunki/Sketch.drawing.json\"}",
                &draw_read
            );
            bool read_ok = (rst == BRULION_BLOOD_STATUS_OK && !draw_read.is_rpc_error && draw_read.json != NULL);
            if (!read_ok) {
                fprintf(stderr, "drawing.read failed (status=%u): %s\n", rst, draw_read.json != NULL ? draw_read.json : "null");
            } else {
                size_t elem_count = count_substring(draw_read.json, "\"id\":");
                size_t pressure_count = count_substring(draw_read.json, "\"pressure\":");
                if (elem_count != 3u || pressure_count != 105u
                    || strstr(draw_read.json, "\"stroke-1\"") == NULL
                    || strstr(draw_read.json, "\"stroke-2\"") == NULL
                    || strstr(draw_read.json, "\"stroke-3\"") == NULL
                    || strstr(draw_read.json, "\"#ff7a66\"") == NULL
                    || strstr(draw_read.json, "\"#87b8ff\"") == NULL
                    || strstr(draw_read.json, "\"#ededf0\"") == NULL
                    || strstr(draw_read.json, "3.25") == NULL
                    || strstr(draw_read.json, "5.5") == NULL
                    || strstr(draw_read.json, "2.5") == NULL
                    || strstr(draw_read.json, "20.25") == NULL
                    || strstr(draw_read.json, "20.5") == NULL
                    || strstr(draw_read.json, "120.25") == NULL
                    || strstr(draw_read.json, "39.625") == NULL
                    || strstr(draw_read.json, "70.5") == NULL
                    || strstr(draw_read.json, "24.75") == NULL
                    || strstr(draw_read.json, "160.25") == NULL
                    || strstr(draw_read.json, "80.5") == NULL
                    || strstr(draw_read.json, "40.25") == NULL
                    || strstr(draw_read.json, "30.25") == NULL
                    || strstr(draw_read.json, "247.5") == NULL) {
                    fprintf(stderr, "drawing.read mismatch (elements=%zu, points=%zu): %.600s\n",
                            elem_count, pressure_count, draw_read.json);
                    read_ok = false;
                }
            }
            brulion_rpc_result_free(&draw_read);
            E2E_CHECK(read_ok, "drawing.read did not return all serialized Cairo strokes accurately");

            /* Verify invalid stroke width refuses honestly instead of faking Saved status */
            app->draw_strokes[0].width = -1.0;
            g_signal_emit_by_name(save_btn, "clicked");
            pump_events();
            const char *bad_w_status = gtk_label_get_text(app->draw_status_label);
            E2E_CHECK(bad_w_status != NULL && strstr(bad_w_status, "Saved ") == NULL,
                      "DrawingBoard Save drawing must not claim Saved for invalid stroke width");

            /* Verify non-finite point coordinate refuses honestly */
            app->draw_strokes[0].width = 3.25;
            app->draw_points[0].x = NAN;
            g_signal_emit_by_name(save_btn, "clicked");
            pump_events();
            const char *bad_pt_status = gtk_label_get_text(app->draw_status_label);
            E2E_CHECK(bad_pt_status != NULL && strstr(bad_pt_status, "Saved ") == NULL,
                      "DrawingBoard Save drawing must not claim Saved for non-finite coordinates");

            brulion_views_draw_clear(app);
            E2E_CHECK(app->draw_stroke_count == 0u && app->draw_point_count == 0u, "DrawingBoard clear failed");
        }

        brulion_shell_close_aux_view(app);
        pump_events();
        E2E_CHECK(app->active_aux_dialog == NULL, "aux dialog did not close cleanly");
    }

    /* 4. Theme toggle: Nocny 2 <-> Papier 2 */
    brulion_shell_apply_theme(app, false);
    pump_events();
    E2E_CHECK(!app->ctrl.dark_theme && gtk_widget_has_css_class(GTK_WIDGET(app->window), "papier2"), "Papier 2 class missing");
    brulion_shell_apply_theme(app, true);
    pump_events();
    E2E_CHECK(app->ctrl.dark_theme && !gtk_widget_has_css_class(GTK_WIDGET(app->window), "papier2"), "Nocny 2 restore failed");

    /* 5. Focus Mode toggle (F11) */
    brulion_shell_set_focus_mode(app, true);
    pump_events();
    E2E_CHECK(app->ctrl.focus_mode && !gtk_widget_get_visible(app->rail_scroll), "Focus Mode did not hide rail");
    E2E_CHECK(!gtk_widget_get_visible(app->statusbar), "Focus Mode did not hide statusbar");
    brulion_shell_set_focus_mode(app, false);
    pump_events();
    E2E_CHECK(!app->ctrl.focus_mode && gtk_widget_get_visible(app->rail_scroll), "Focus Mode OFF did not restore rail");

    /* 6. EN / PL / DE localization */
    E2E_CHECK(brulion_shell_apply_locale(app, "pl"), "apply_locale pl failed");
    pump_events();
    E2E_CHECK(strcmp(gtk_label_get_text(app->dest_title_labels[0]), "Dziennik") == 0, "PL Journal title mismatch");
    E2E_CHECK(brulion_shell_apply_locale(app, "de"), "apply_locale de failed");
    pump_events();
    E2E_CHECK(strcmp(gtk_label_get_text(app->dest_title_labels[0]), "Tagebuch") == 0, "DE Journal title mismatch");
    E2E_CHECK(brulion_shell_apply_locale(app, "en"), "apply_locale en failed");

    /* 7. Command palette (Ctrl+K) */
    brulion_shell_open_command_palette(app);
    pump_events();
    E2E_CHECK(app->active_palette_dialog != NULL, "command palette did not open");
    gtk_window_destroy(app->active_palette_dialog);
    app->active_palette_dialog = NULL;
    pump_events();

    /* 8. Vim mode + live vim.feed bar writeback (Polish UTF-8, dirty tracking, cursor, escapes, large buffer) */
    const char *vim_initial = "Pierwsza linia żółć\nDruga linia ąćęłńóśźż\nTrzecia linia";
    const char *vim_after_dd = "Druga linia ąćęłńóśźż\nTrzecia linia";
    const char *vim_after_append = "Druga linia ąćęłńóśźż — ąćęłńóśźż \"cytat\" \\ koniec 😀\nTrzecia linia";
    const char *vim_after_insert = "PREFIKS ąść: Druga linia ąćęłńóśźż — ąćęłńóśźż \"cytat\" \\ koniec 😀\nTrzecia linia";
    brulion_shell_new_note(app, "VimTest.md", vim_initial);
    pump_events();
    E2E_CHECK(!app->editor_dirty, "fresh VimTest.md must not be dirty");
    brulion_shell_set_vim_mode(app, true);
    pump_events();
    E2E_CHECK(app->ctrl.vim_mode && gtk_widget_get_visible(app->vim_bar), "Vim bar did not become visible");

    /* 8a. Pure motion (j): must NOT modify buffer or mark note dirty, and must move cursor */
    feed_vim_via_bar(app, "j");
    E2E_CHECK(strcmp(gtk_editable_get_text(GTK_EDITABLE(app->vim_entry)), "") == 0,
              "vim_entry must clear after feed");
    E2E_CHECK(!app->editor_dirty, "pure Vim motion 'j' must NOT mark note dirty");
    char *vim_buf = read_editor_text(app->editor_buffer);
    E2E_CHECK(vim_buf != NULL && strcmp(vim_buf, vim_initial) == 0,
              "pure Vim motion 'j' must leave editor_buffer unchanged");
    g_free(vim_buf);
    E2E_CHECK(get_editor_cursor_line(app->editor_buffer) == 1
                  && get_editor_cursor_offset(app->editor_buffer) == 0,
              "pure Vim motion 'j' must move cursor to line 1, col 0");

    /* 8b. Delete line (dd): must remove first line, preserve Polish lines, and mark note dirty */
    feed_vim_via_bar(app, "dd");
    vim_buf = read_editor_text(app->editor_buffer);
    bool dd_ok = (vim_buf != NULL
                  && strstr(vim_buf, "Pierwsza linia") == NULL
                  && strcmp(vim_buf, vim_after_dd) == 0);
    if (!dd_ok) {
        fprintf(stderr, "VIM dd mismatch: got [%s]\n", vim_buf != NULL ? vim_buf : "null");
    }
    g_free(vim_buf);
    E2E_CHECK(dd_ok, "Vim 'dd' did not apply deleted line back to editor_buffer");
    E2E_CHECK(app->editor_dirty, "Vim 'dd' must set editor_dirty = true");
    E2E_CHECK(get_editor_cursor_line(app->editor_buffer) == 0,
              "Vim 'dd' must keep cursor safely on line 0");
    brulion_shell_save_active_note(app);
    pump_events();
    E2E_CHECK(!app->editor_dirty, "saving VimTest.md after dd must clear editor_dirty");

    /* 8c. Append Polish text, JSON-escaped quote/backslash, and 4-byte emoji (A ... <Esc>) */
    feed_vim_via_bar(app, "A — ąćęłńóśźż \"cytat\" \\ koniec 😀<Esc>");
    vim_buf = read_editor_text(app->editor_buffer);
    bool append_ok = (vim_buf != NULL && strcmp(vim_buf, vim_after_append) == 0);
    if (!append_ok) {
        fprintf(stderr, "VIM A mismatch: got [%s]\n", vim_buf != NULL ? vim_buf : "null");
    }
    g_free(vim_buf);
    E2E_CHECK(append_ok, "Vim 'A' did not write back Polish text, escapes, and emoji");
    E2E_CHECK(app->editor_dirty, "Vim 'A' edit must set editor_dirty = true");
    brulion_shell_save_active_note(app);
    pump_events();

    /* 8d. Insert Polish prefix at start of line (i ... <Esc>) */
    feed_vim_via_bar(app, "iPREFIKS ąść: <Esc>");
    vim_buf = read_editor_text(app->editor_buffer);
    bool insert_ok = (vim_buf != NULL && strcmp(vim_buf, vim_after_insert) == 0);
    if (!insert_ok) {
        fprintf(stderr, "VIM i mismatch: got [%s]\n", vim_buf != NULL ? vim_buf : "null");
    }
    g_free(vim_buf);
    E2E_CHECK(insert_ok, "Vim 'i' did not write back inserted Polish text");
    E2E_CHECK(app->editor_dirty, "Vim 'i' edit must set editor_dirty = true");
    brulion_shell_save_active_note(app);
    pump_events();

    /* 8e. Trailing newline note: pure motion 'j' must preserve '\n' and stay clean */
    const char *vim_nl_initial = "Linia pierwsza żółć\nLinia druga ąćęłńóśźż\n";
    const char *vim_nl_after_dd = "Linia druga ąćęłńóśźż\n";
    brulion_shell_new_note(app, "VimTrailingNl.md", vim_nl_initial);
    pump_events();
    feed_vim_via_bar(app, "j");
    E2E_CHECK(!app->editor_dirty, "pure Vim motion 'j' on trailing-newline note must NOT mark dirty");
    vim_buf = read_editor_text(app->editor_buffer);
    E2E_CHECK(vim_buf != NULL && strcmp(vim_buf, vim_nl_initial) == 0,
              "pure Vim motion 'j' must preserve trailing newline");
    g_free(vim_buf);
    feed_vim_via_bar(app, "dd");
    vim_buf = read_editor_text(app->editor_buffer);
    E2E_CHECK(vim_buf != NULL && strcmp(vim_buf, vim_nl_after_dd) == 0,
              "Vim 'dd' on trailing-newline note must remove first line and preserve trailing newline");
    g_free(vim_buf);
    E2E_CHECK(app->editor_dirty, "Vim 'dd' on trailing-newline note must mark dirty");
    brulion_shell_save_active_note(app);
    pump_events();

    /* 8f. Large note (> 8 KiB) must not truncate during dynamic writeback */
    GString *large = g_string_new("Pierwsza do usunięcia żółć\n");
    for (int i = 0; i < 320; ++i) {
        g_string_append_printf(large, "Linia %03d ąćęłńóśźż 0123456789\n", i);
    }
    g_string_append(large, "KONIEC_ŻÓŁĆ");
    const char *large_expected_after_dd = large->str + strlen("Pierwsza do usunięcia żółć\n");
    brulion_shell_new_note(app, "VimLarge.md", large->str);
    pump_events();
    feed_vim_via_bar(app, "dd");
    vim_buf = read_editor_text(app->editor_buffer);
    bool large_ok = (vim_buf != NULL
                     && strlen(vim_buf) > 9000u
                     && strcmp(vim_buf, large_expected_after_dd) == 0);
    g_free(vim_buf);
    g_string_free(large, TRUE);
    E2E_CHECK(large_ok, "Vim 'dd' on > 9 KiB note truncated or corrupted editor_buffer");
    E2E_CHECK(app->editor_dirty, "Vim 'dd' on large note must set editor_dirty = true");
    brulion_shell_save_active_note(app);
    pump_events();

    /* 8g. Verify vim.feed status output label stays populated */
    const char *vim_out = gtk_label_get_text(app->vim_output_lbl);
    E2E_CHECK(vim_out != NULL && strstr(vim_out, "\"lines\"") != NULL,
              "vim_output_lbl must display live vim.feed response");
    brulion_shell_set_vim_mode(app, false);
    pump_events();

    /* 9. Polish UTF-8 note create, edit & save */
    brulion_shell_new_note(app, "Projekty/Łódź.md", "# Łódź\n- [ ] Zażółć gęślą jaźń\n");
    pump_events();
    BrulionRpcResult read_res;
    E2E_CHECK(
        brulion_gtk_controller_page_read(&app->ctrl, "Projekty/Łódź.md", &read_res) == BRULION_BLOOD_STATUS_OK
            && read_res.json != NULL
            && strstr(read_res.json, "Zażółć gęślą jaźń") != NULL,
        "Polish UTF-8 note round-trip failed in live GUI shell"
    );
    brulion_rpc_result_free(&read_res);

    /* 10. Honest fail-closed host banner */
    BrulionRpcResult host_res;
    uint32_t hst = brulion_gtk_controller_host_call(&app->ctrl, "github_sync_now", "{}", &host_res);
    E2E_CHECK(hst == BRULION_BLOOD_STATUS_RPC_ERROR, "github_sync_now must fail closed");
    brulion_shell_update_host_banner(app);
    pump_events();
    E2E_CHECK(adw_banner_get_revealed(app->host_banner), "host fail-closed banner must be revealed");
    brulion_rpc_result_free(&host_res);

    /* 11. Quit-guard check: dirty hold blocks close, force release allows close */
    BrulionRpcResult hres;
    E2E_CHECK(
        brulion_gtk_controller_window_hold(&app->ctrl, "main", "unsaved_e2e", "Projekty/Łódź.md", &hres)
            == BRULION_BLOOD_STATUS_OK,
        "window_hold failed"
    );
    brulion_rpc_result_free(&hres);
    E2E_CHECK(!brulion_shell_request_close_check(app), "quit-guard must block close while held");
    E2E_CHECK(app->quit_guard_prompted, "quit-guard prompt flag must be set");
    if (app->active_quit_dialog != NULL) {
        gtk_window_destroy(app->active_quit_dialog);
        app->active_quit_dialog = NULL;
    }
    E2E_CHECK(
        brulion_gtk_controller_window_release(&app->ctrl, "main", &hres) == BRULION_BLOOD_STATUS_OK,
        "window_release failed"
    );
    brulion_rpc_result_free(&hres);
    E2E_CHECK(brulion_shell_request_close_check(app), "quit-guard must allow close after release");

    printf("PASS: test_gtk4_gui_e2e (21 views, 6 aux dialogs, 20 settings, themes, Focus, EN/PL/DE, Vim, UTF-8, quit-guard)\n");

done:
    shutdown_session_window(app);
    if (orig_cfg != NULL) { g_setenv("XDG_CONFIG_HOME", orig_cfg, TRUE); } else { g_unsetenv("XDG_CONFIG_HOME"); }
    if (orig_data != NULL) { g_setenv("XDG_DATA_HOME", orig_data, TRUE); } else { g_unsetenv("XDG_DATA_HOME"); }
    if (orig_vault != NULL) { g_setenv("BRULION_VAULT_PATH", orig_vault, TRUE); } else { g_unsetenv("BRULION_VAULT_PATH"); }
    g_free(orig_cfg);
    g_free(orig_data);
    g_free(orig_vault);
    g_free(gui_cfg);
    g_free(gui_data);
    remove_dir_recursive(gui_tmp);
    g_free(gui_tmp);
    g_application_quit(G_APPLICATION(gtk_app));
}

int main(int argc, char **argv) {
    BrulionAppState app;
    brulion_shell_init_state(&app);

    AdwApplication *adw_app = adw_application_new(
        "io.github.januszbit.Brulion.E2E",
        G_APPLICATION_NON_UNIQUE
    );
    brulion_shell_register_actions(adw_app, &app);
    g_signal_connect(adw_app, "activate", G_CALLBACK(on_e2e_activate), &app);

    int app_rc = g_application_run(G_APPLICATION(adw_app), argc, argv);
    g_object_unref(adw_app);
    return g_test_rc != 0 ? g_test_rc : app_rc;
}

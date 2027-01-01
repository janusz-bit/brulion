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
static int g_adwaita_warning_count = 0;
static char g_last_adwaita_warning[512] = "";

static GLogWriterOutput brulion_e2e_log_writer(
    GLogLevelFlags log_level,
    const GLogField *fields,
    gsize n_fields,
    gpointer user_data
) {
    if ((log_level & (G_LOG_LEVEL_WARNING | G_LOG_LEVEL_CRITICAL | G_LOG_LEVEL_ERROR)) != 0) {
        const char *domain = NULL;
        const char *message = NULL;
        for (gsize i = 0u; i < n_fields; ++i) {
            if (fields[i].key == NULL || fields[i].value == NULL) {
                continue;
            }
            if (strcmp(fields[i].key, "GLIB_DOMAIN") == 0 && fields[i].length == -1) {
                domain = (const char *)fields[i].value;
            } else if (strcmp(fields[i].key, "MESSAGE") == 0 && fields[i].length == -1) {
                message = (const char *)fields[i].value;
            }
        }
        if (domain != NULL && strcmp(domain, "Adwaita") == 0) {
            g_adwaita_warning_count++;
            if (message != NULL) {
                snprintf(g_last_adwaita_warning, sizeof(g_last_adwaita_warning), "%s", message);
            }
        }
    }
    return g_log_writer_default(log_level, fields, n_fields, user_data);
}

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

static void flush_parent_layout(GtkWidget *child) {
    pump_events();
    GtkWidget *parent = child != NULL ? gtk_widget_get_parent(child) : NULL;
    if (parent == NULL) {
        return;
    }
    int w = gtk_widget_get_width(parent);
    int h = gtk_widget_get_height(parent);
    if (w <= 0 || h <= 0) {
        return;
    }
    int min_h = 0;
    int nat_h = 0;
    gtk_widget_measure(parent, GTK_ORIENTATION_VERTICAL, w, &min_h, &nat_h, NULL, NULL);
    gtk_widget_allocate(parent, w, h, -1, NULL);
}

static int measure_widget_nat_height(GtkWidget *w) {
    int min_h = 0;
    int nat_h = 0;
    gtk_widget_measure(w, GTK_ORIENTATION_VERTICAL, 800, &min_h, &nat_h, NULL, NULL);
    return nat_h;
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

static bool is_raw_json_dump(const char *txt) {
    if (txt == NULL || txt[0] == '\0') {
        return false;
    }
    return txt[0] == '{'
        || txt[0] == '['
        || strstr(txt, "\"items\":") != NULL
        || strstr(txt, "\"line_idx\":") != NULL
        || strstr(txt, "\"page_count\":") != NULL
        || strstr(txt, "\"word_count\":") != NULL
        || strstr(txt, "\"snippet\":") != NULL
        || strstr(txt, "\"nodes\":[") != NULL;
}

static GtkCheckButton *find_check_button_containing(GtkWidget *root, const char *needle) {
    if (root == NULL || needle == NULL) {
        return NULL;
    }
    if (GTK_IS_CHECK_BUTTON(root)) {
        const char *lbl = gtk_check_button_get_label(GTK_CHECK_BUTTON(root));
        if (lbl != NULL && strstr(lbl, needle) != NULL) {
            return GTK_CHECK_BUTTON(root);
        }
        GtkWidget *child = gtk_check_button_get_child(GTK_CHECK_BUTTON(root));
        if (GTK_IS_LABEL(child)) {
            const char *clbl = gtk_label_get_text(GTK_LABEL(child));
            if (clbl != NULL && strstr(clbl, needle) != NULL) {
                return GTK_CHECK_BUTTON(root);
            }
        }
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        GtkCheckButton *found = find_check_button_containing(c, needle);
        if (found != NULL) {
            return found;
        }
    }
    return NULL;
}

static GtkListBoxRow *find_row_with_page_id(GtkWidget *root, const char *page_id, GtkListBox **out_list) {
    if (root == NULL || page_id == NULL) {
        return NULL;
    }
    if (GTK_IS_LIST_BOX(root)) {
        for (GtkWidget *c = gtk_widget_get_first_child(root); c != NULL; c = gtk_widget_get_next_sibling(c)) {
            if (!GTK_IS_LIST_BOX_ROW(c)) {
                continue;
            }
            const char *pid = (const char *)g_object_get_data(G_OBJECT(c), "brulion-page-id");
            if (pid != NULL && strcmp(pid, page_id) == 0) {
                if (out_list != NULL) {
                    *out_list = GTK_LIST_BOX(root);
                }
                return GTK_LIST_BOX_ROW(c);
            }
        }
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        GtkListBoxRow *found = find_row_with_page_id(c, page_id, out_list);
        if (found != NULL) {
            return found;
        }
    }
    return NULL;
}

static int run_interactive_views_e2e(AdwApplication *adw_app) {
    int rc = 0;
    char *tmp_root = g_dir_make_tmp("brulion-gtk4-iv-XXXXXX", NULL);
    if (tmp_root == NULL) {
        fprintf(stderr, "INTERACTIVE E2E FAIL: g_dir_make_tmp failed\n");
        return 1;
    }

    char *orig_cfg = g_strdup(g_getenv("XDG_CONFIG_HOME"));
    char *orig_data = g_strdup(g_getenv("XDG_DATA_HOME"));
    char *orig_vault = g_strdup(g_getenv("BRULION_VAULT_PATH"));
    char *orig_mem = g_strdup(g_getenv("BRULION_GTK4_MEMORY_SESSION"));

    char *xdg_cfg = g_build_filename(tmp_root, "config", NULL);
    char *xdg_data = g_build_filename(tmp_root, "data", NULL);
    char *vault_dir = g_build_filename(xdg_data, "brulion", "vault", NULL);

    g_setenv("XDG_CONFIG_HOME", xdg_cfg, TRUE);
    g_setenv("XDG_DATA_HOME", xdg_data, TRUE);
    g_unsetenv("BRULION_VAULT_PATH");
    g_unsetenv("BRULION_GTK4_MEMORY_SESSION");

    BrulionAppState iv;
    brulion_shell_init_state(&iv);
    iv.seed_vault_on_activate = false;

#define IV_CHECK(cond, msg)                                                                \
    do {                                                                                   \
        if (!(cond)) {                                                                     \
            fprintf(stderr, "INTERACTIVE E2E FAIL [%s:%d]: %s\n", __FILE__, __LINE__, (msg)); \
            rc = 1;                                                                        \
            goto iv_done;                                                                  \
        }                                                                                  \
    } while (0)

    brulion_shell_build_window(adw_app, &iv);
    gtk_window_present(GTK_WINDOW(iv.window));
    pump_events();
    IV_CHECK(iv.ctrl.session_open && iv.ctrl.is_disk_session, "iv session must open on disk");

    /* 1. Create two notes and verify sidebar tree.list rows switch between them cleanly */
    const char *alpha_md = "# Alpha\n- [ ] Task alpha\nLink to [[Beta]]\n#alpha\n";
    const char *beta_md = "# Beta\n- [x] Task beta\nUniqueSearchTokenBeta\n#beta\n";
    brulion_shell_new_note(&iv, "Alpha.md", alpha_md);
    pump_events();
    brulion_shell_new_note(&iv, "Beta.md", beta_md);
    pump_events();

    IV_CHECK(count_total_page_rows(iv.page_list) == 2, "iv page_list must have exactly 2 rows");
    GtkListBoxRow *alpha_row = NULL;
    GtkListBoxRow *beta_row = NULL;
    IV_CHECK(count_page_rows_matching(iv.page_list, "Alpha.md", &alpha_row) == 1 && alpha_row != NULL,
             "iv page_list missing Alpha.md row");
    IV_CHECK(count_page_rows_matching(iv.page_list, "Beta.md", &beta_row) == 1 && beta_row != NULL,
             "iv page_list missing Beta.md row");

    g_signal_emit_by_name(iv.page_list, "row-activated", alpha_row);
    pump_events();
    IV_CHECK(strcmp(iv.ctrl.active_page_id, "Alpha.md") == 0, "clicking Alpha.md row must open Alpha.md");
    char *ed_txt = read_editor_text(iv.editor_buffer);
    IV_CHECK(ed_txt != NULL && strstr(ed_txt, "Task alpha") != NULL, "editor must show Alpha.md content");
    g_free(ed_txt);

    g_signal_emit_by_name(iv.page_list, "row-activated", beta_row);
    pump_events();
    IV_CHECK(strcmp(iv.ctrl.active_page_id, "Beta.md") == 0, "clicking Beta.md row must open Beta.md");
    ed_txt = read_editor_text(iv.editor_buffer);
    IV_CHECK(ed_txt != NULL && strstr(ed_txt, "UniqueSearchTokenBeta") != NULL, "editor must show Beta.md content");
    g_free(ed_txt);

    /* Create a real .base file and a real .canvas file on disk */
    char *base_path = g_build_filename(vault_dir, "Notes.base", NULL);
    const char *base_yaml = "views:\n  - type: table\n    name: All\n";
    IV_CHECK(g_file_set_contents(base_path, base_yaml, -1, NULL), "failed to write Notes.base");
    g_free(base_path);

    char *canvas_path = g_build_filename(vault_dir, "Board.canvas", NULL);
    const char *canvas_json =
        "{\"nodes\":["
        "{\"id\":\"n1\",\"type\":\"text\",\"x\":10,\"y\":20,\"width\":160,\"height\":80,\"text\":\"LiveNodeOne\"},"
        "{\"id\":\"n2\",\"type\":\"text\",\"x\":240,\"y\":60,\"width\":160,\"height\":80,\"text\":\"LiveNodeTwo\"}"
        "],\"edges\":[{\"id\":\"e1\",\"fromNode\":\"n1\",\"toNode\":\"n2\",\"label\":\"rel\"}]}";
    IV_CHECK(g_file_set_contents(canvas_path, canvas_json, -1, NULL), "failed to write Board.canvas");
    g_free(canvas_path);

    /* 2. Tasks view: interactive GtkCheckButton checkboxes wired to tasks.toggle */
    IV_CHECK(brulion_shell_navigate(&iv, "tasks"), "navigate to tasks failed");
    pump_events();
    const char *tasks_txt = gtk_label_get_text(iv.tasks_output);
    IV_CHECK(tasks_txt != NULL && !is_raw_json_dump(tasks_txt),
             "tasks_output must not dump raw JSON");
    GtkWidget *tasks_page = gtk_stack_get_child_by_name(iv.view_stack, "tasks");
    GtkCheckButton *cb_alpha = find_check_button_containing(tasks_page, "Task alpha");
    GtkCheckButton *cb_beta = find_check_button_containing(tasks_page, "Task beta");
    IV_CHECK(cb_alpha != NULL, "Tasks view missing GtkCheckButton for 'Task alpha'");
    IV_CHECK(cb_beta != NULL, "Tasks view missing GtkCheckButton for 'Task beta'");
    IV_CHECK(!gtk_check_button_get_active(cb_alpha), "Task alpha checkbox must start unchecked");
    IV_CHECK(gtk_check_button_get_active(cb_beta), "Task beta checkbox must start checked");

    /* Toggle Task alpha ON and verify persisted state via Blood RPC and disk */
    gtk_check_button_set_active(cb_alpha, TRUE);
    pump_events();
    BrulionRpcResult read_res;
    IV_CHECK(brulion_gtk_controller_page_read(&iv.ctrl, "Alpha.md", &read_res) == BRULION_BLOOD_STATUS_OK
             && read_res.json != NULL
             && strstr(read_res.json, "[x] Task alpha") != NULL,
             "toggling Task alpha checkbox must persist [x] via tasks.toggle");
    brulion_rpc_result_free(&read_res);

    /* Navigate away and back to tasks to verify persisted state renders back */
    IV_CHECK(brulion_shell_navigate(&iv, "page"), "navigate to page failed");
    IV_CHECK(brulion_shell_navigate(&iv, "tasks"), "navigate back to tasks failed");
    pump_events();
    cb_alpha = find_check_button_containing(tasks_page, "Task alpha");
    IV_CHECK(cb_alpha != NULL && gtk_check_button_get_active(cb_alpha),
             "Task alpha checkbox must remain checked after revisiting tasks view");

    /* Toggle Task alpha back OFF */
    gtk_check_button_set_active(cb_alpha, FALSE);
    pump_events();
    IV_CHECK(brulion_gtk_controller_page_read(&iv.ctrl, "Alpha.md", &read_res) == BRULION_BLOOD_STATUS_OK
             && read_res.json != NULL
             && strstr(read_res.json, "[ ] Task alpha") != NULL,
             "untoggling Task alpha checkbox must persist [ ] via tasks.toggle");
    brulion_rpc_result_free(&read_res);

    /* 3. Search view: clickable hit row switches active note cleanly */
    IV_CHECK(brulion_shell_navigate(&iv, "search"), "navigate to search failed");
    gtk_editable_set_text(GTK_EDITABLE(iv.main_search_entry), "UniqueSearchTokenBeta");
    g_signal_emit_by_name(iv.main_search_entry, "search-changed");
    pump_events();
    const char *search_txt = gtk_label_get_text(iv.search_output);
    IV_CHECK(search_txt != NULL && !is_raw_json_dump(search_txt),
             "search_output must not dump raw JSON");
    GtkWidget *search_page = gtk_stack_get_child_by_name(iv.view_stack, "search");
    GtkListBox *search_list = NULL;
    GtkListBoxRow *hit_row = find_row_with_page_id(search_page, "Beta.md", &search_list);
    IV_CHECK(hit_row != NULL && search_list != NULL, "Search view missing clickable row for Beta.md");
    g_signal_emit_by_name(search_list, "row-activated", hit_row);
    pump_events();
    IV_CHECK(strcmp(iv.ctrl.active_page_id, "Beta.md") == 0,
             "clicking search hit row must switch active note to Beta.md");

    /* Verify search no-hits empty state */
    IV_CHECK(brulion_shell_navigate(&iv, "search"), "navigate to search for empty check failed");
    gtk_editable_set_text(GTK_EDITABLE(iv.main_search_entry), "NoSuchTokenAnywhereXYZ");
    g_signal_emit_by_name(iv.main_search_entry, "search-changed");
    pump_events();
    search_txt = gtk_label_get_text(iv.search_output);
    IV_CHECK(search_txt != NULL && strstr(search_txt, "No matches") != NULL && !is_raw_json_dump(search_txt),
             "search empty state must show clean 'No matches' message");

    /* Sidebar quick search populates clickable page_list rows and non-JSON inspector */
    gtk_editable_set_text(GTK_EDITABLE(iv.sidebar_search), "UniqueSearchTokenBeta");
    g_signal_emit_by_name(iv.sidebar_search, "search-changed");
    pump_events();
    IV_CHECK(count_total_page_rows(iv.page_list) == 1
             && count_page_rows_matching(iv.page_list, "Beta.md", NULL) == 1,
             "sidebar search must filter page_list to clickable matching Beta.md row");
    const char *insp_txt = gtk_label_get_text(iv.inspector_label);
    IV_CHECK(insp_txt != NULL && !is_raw_json_dump(insp_txt),
             "sidebar search inspector summary must not dump raw JSON");
    gtk_editable_set_text(GTK_EDITABLE(iv.sidebar_search), "");
    g_signal_emit_by_name(iv.sidebar_search, "search-changed");
    pump_events();
    IV_CHECK(count_total_page_rows(iv.page_list) == 2,
             "clearing sidebar search must restore all 2 page_list rows");

    /* 4. All Pages view: clickable rows switch active note cleanly */
    IV_CHECK(brulion_shell_navigate(&iv, "allPages"), "navigate to allPages failed");
    pump_events();
    const char *all_txt = gtk_label_get_text(iv.all_pages_output);
    IV_CHECK(all_txt != NULL && !is_raw_json_dump(all_txt),
             "all_pages_output must not dump raw JSON");
    GtkWidget *all_page = gtk_stack_get_child_by_name(iv.view_stack, "allPages");
    GtkListBox *all_list = NULL;
    GtkListBoxRow *all_alpha_row = find_row_with_page_id(all_page, "Alpha.md", &all_list);
    IV_CHECK(all_alpha_row != NULL && all_list != NULL, "All Pages view missing clickable row for Alpha.md");
    g_signal_emit_by_name(all_list, "row-activated", all_alpha_row);
    pump_events();
    IV_CHECK(strcmp(iv.ctrl.active_page_id, "Alpha.md") == 0,
             "clicking All Pages row must switch active note to Alpha.md");

    /* 5. Journal, Tags, Bases, Calendar, Habits, Flashcards, Gym, Attachments, Code & Ext must NOT dump raw JSON */
    const char *const kNoJsonDests[] = {
        "journal", "calendar", "flashcards", "habits", "gym",
        "bases", "tags", "attachments", "pdf", "webViewer",
        "agents", "projects", "extensions", "extension"
    };
    GtkLabel *const kNoJsonLabels[] = {
        iv.journal_output, iv.calendar_output, iv.flashcards_output, iv.habits_output, iv.gym_output,
        iv.bases_output, iv.tags_output, iv.attachments_output, iv.pdf_output, iv.web_viewer_output,
        iv.agents_output, iv.projects_output, iv.extensions_output, iv.extension_output
    };
    for (size_t i = 0u; i < G_N_ELEMENTS(kNoJsonDests); ++i) {
        IV_CHECK(brulion_shell_navigate(&iv, kNoJsonDests[i]), "navigate to domain view failed");
        pump_events();
        const char *lbl_txt = gtk_label_get_text(kNoJsonLabels[i]);
        if (is_raw_json_dump(lbl_txt)) {
            fprintf(stderr, "INTERACTIVE E2E FAIL: view '%s' dumped raw JSON: %.120s\n",
                    kNoJsonDests[i], lbl_txt != NULL ? lbl_txt : "");
            rc = 1;
            goto iv_done;
        }
    }

    /* 6. Graph view: live node/edge counts from graph.data (NOT hardcoded 5) */
    BrulionRpcResult gres;
    IV_CHECK(brulion_gtk_controller_rpc(&iv.ctrl, "graph.data", "{}", &gres) == BRULION_BLOOD_STATUS_OK
             && gres.json != NULL,
             "graph.data RPC failed");
    size_t live_nodes = count_substring(gres.json, "\"degree\":");
    size_t live_edges = count_substring(gres.json, "\"source\":");
    brulion_rpc_result_free(&gres);
    IV_CHECK(live_nodes != 5u && live_nodes >= 2u, "expected non-5 live graph nodes for Alpha/Beta");

    IV_CHECK(brulion_shell_navigate(&iv, "graph"), "navigate to graph failed");
    pump_events();
    const char *graph_txt = gtk_label_get_text(iv.graph_output);
    IV_CHECK(graph_txt != NULL && !is_raw_json_dump(graph_txt),
             "graph_output must not dump raw JSON");
    IV_CHECK(iv.graph_node_count == live_nodes && iv.graph_edge_count == live_edges,
             "Graph draw cache node/edge counts must exactly match live graph.data");
    char expected_graph_summary[64];
    (void)snprintf(expected_graph_summary, sizeof(expected_graph_summary), "%zu node", live_nodes);
    IV_CHECK(strstr(graph_txt, expected_graph_summary) != NULL,
             "graph_output must report live node count from graph.data");
    char expected_edge_summary[64];
    (void)snprintf(expected_edge_summary, sizeof(expected_edge_summary), "%zu edge", live_edges);
    IV_CHECK(strstr(graph_txt, expected_edge_summary) != NULL,
             "graph_output must report live edge count from graph.data");

    /* Click a node row in Graph view to open its note */
    GtkWidget *graph_page = gtk_stack_get_child_by_name(iv.view_stack, "graph");
    GtkListBox *graph_list = NULL;
    GtkListBoxRow *graph_beta_row = find_row_with_page_id(graph_page, "Beta.md", &graph_list);
    IV_CHECK(graph_beta_row != NULL && graph_list != NULL, "Graph view missing clickable node row for Beta.md");
    g_signal_emit_by_name(graph_list, "row-activated", graph_beta_row);
    pump_events();
    IV_CHECK(strcmp(iv.ctrl.active_page_id, "Beta.md") == 0,
             "clicking Graph node row must open Beta.md");

    /* 7. Canvas view: live boards/nodes/edges from canvas.list + canvas.read */
    IV_CHECK(brulion_shell_navigate(&iv, "canvas"), "navigate to canvas failed");
    pump_events();
    const char *canvas_txt = gtk_label_get_text(iv.canvas_output);
    IV_CHECK(canvas_txt != NULL && !is_raw_json_dump(canvas_txt),
             "canvas_output must not dump raw JSON");
    IV_CHECK(iv.canvas_board_count == 1u && iv.canvas_node_count == 2u && iv.canvas_edge_count == 1u,
             "Canvas draw cache must hold exact live Board.canvas counts (1 board, 2 nodes, 1 edge)");
    IV_CHECK(strstr(canvas_txt, "Board.canvas") != NULL && strstr(canvas_txt, "2 node") != NULL,
             "canvas_output must reflect live Board.canvas node count");

    /* 8. Empty vault states: zero fake placeholder nodes/boards/tasks */
    char *empty_vault = g_build_filename(tmp_root, "empty-vault", NULL);
    char err_buf[256];
    err_buf[0] = '\0';
    IV_CHECK(brulion_shell_open_or_create_disk_vault(&iv, empty_vault, false, NULL, err_buf, sizeof(err_buf)),
             "failed to open empty vault for empty-state checks");
    g_free(empty_vault);
    IV_CHECK(brulion_shell_navigate(&iv, "graph"), "empty vault graph nav failed");
    pump_events();
    IV_CHECK(iv.graph_node_count == 0u && iv.graph_edge_count == 0u,
             "empty vault graph must have 0 nodes and 0 edges");
    IV_CHECK(strstr(gtk_label_get_text(iv.graph_output), "0 node") != NULL,
             "empty vault graph_output must report 0 nodes");
    IV_CHECK(brulion_shell_navigate(&iv, "canvas"), "empty vault canvas nav failed");
    pump_events();
    IV_CHECK(iv.canvas_board_count == 0u && iv.canvas_node_count == 0u && iv.canvas_edge_count == 0u,
             "empty vault canvas must have 0 boards/nodes/edges");
    IV_CHECK(strstr(gtk_label_get_text(iv.canvas_output), "No canvas boards") != NULL,
             "empty vault canvas_output must show honest empty state");
    IV_CHECK(brulion_shell_navigate(&iv, "tasks"), "empty vault tasks nav failed");
    pump_events();
    IV_CHECK(strstr(gtk_label_get_text(iv.tasks_output), "No tasks") != NULL,
             "empty vault tasks_output must show honest empty state");

    printf("PASS: test_gtk4_gui_e2e interactive views (sidebar switching/search, task checkboxes, clickable search/allPages/graph, structured domain views, live Graph/Canvas, empty states)\n");

#undef IV_CHECK

iv_done:
    shutdown_session_window(&iv);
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
    g_free(vault_dir);
    remove_dir_recursive(tmp_root);
    g_free(tmp_root);
    return rc;
}

static void select_calendar_ymd(GtkCalendar *cal, int year, int month, int day) {
    GDateTime *dt = g_date_time_new_local(year, month, day, 12, 0, 0.0);
    if (dt == NULL) {
        return;
    }
#if GTK_CHECK_VERSION(4, 20, 0)
    gtk_calendar_set_date(cal, dt);
#else
    gtk_calendar_select_day(cal, dt);
#endif
    g_date_time_unref(dt);
    g_signal_emit_by_name(cal, "day-selected");
}

static bool widget_tree_contains_text(GtkWidget *root, const char *needle) {
    if (root == NULL || needle == NULL || needle[0] == '\0') {
        return false;
    }
    if (GTK_IS_LABEL(root)) {
        const char *txt = gtk_label_get_text(GTK_LABEL(root));
        if (txt != NULL && strstr(txt, needle) != NULL) {
            return true;
        }
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        if (widget_tree_contains_text(c, needle)) {
            return true;
        }
    }
    return false;
}

static int run_system_date_journal_and_calendar_e2e(AdwApplication *adw_app) {
    int rc = 0;
    char *tmp_root = g_dir_make_tmp("brulion-gtk4-sysdate-XXXXXX", NULL);
    if (tmp_root == NULL) {
        fprintf(stderr, "SYSDATE E2E FAIL: g_dir_make_tmp failed\n");
        return 1;
    }

    char *orig_cfg = g_strdup(g_getenv("XDG_CONFIG_HOME"));
    char *orig_data = g_strdup(g_getenv("XDG_DATA_HOME"));
    char *orig_vault = g_strdup(g_getenv("BRULION_VAULT_PATH"));
    char *orig_mem = g_strdup(g_getenv("BRULION_GTK4_MEMORY_SESSION"));

    char *xdg_cfg = g_build_filename(tmp_root, "config", NULL);
    char *xdg_data = g_build_filename(tmp_root, "data", NULL);

    g_setenv("XDG_CONFIG_HOME", xdg_cfg, TRUE);
    g_setenv("XDG_DATA_HOME", xdg_data, TRUE);
    g_unsetenv("BRULION_VAULT_PATH");
    g_unsetenv("BRULION_GTK4_MEMORY_SESSION");

    BrulionAppState sd;
    brulion_shell_init_state(&sd);
    sd.seed_vault_on_activate = false;

    GDateTime *now_local = g_date_time_new_now_local();
    char today_iso[16];
    char today_month_start[16];
    (void)snprintf(
        today_iso,
        sizeof(today_iso),
        "%04d-%02d-%02d",
        g_date_time_get_year(now_local),
        g_date_time_get_month(now_local),
        g_date_time_get_day_of_month(now_local)
    );
    (void)snprintf(
        today_month_start,
        sizeof(today_month_start),
        "%04d-%02d-01",
        g_date_time_get_year(now_local),
        g_date_time_get_month(now_local)
    );
    g_date_time_unref(now_local);

#define SD_CHECK(cond, msg)                                                                  \
    do {                                                                                     \
        if (!(cond)) {                                                                       \
            fprintf(stderr, "SYSDATE E2E FAIL [%s:%d]: %s\n", __FILE__, __LINE__, (msg));    \
            rc = 1;                                                                          \
            goto sd_done;                                                                    \
        }                                                                                    \
    } while (0)

    brulion_shell_build_window(adw_app, &sd);
    gtk_window_present(GTK_WINDOW(sd.window));
    pump_events();
    SD_CHECK(sd.ctrl.session_open && sd.ctrl.is_disk_session, "sd session must open on disk");

    /* 1. Journal capture on real system date must appear immediately in Journal view */
    SD_CHECK(brulion_shell_navigate(&sd, "journal"), "navigate to journal failed");
    pump_events();
    const char *polish_capture = "Wpis dzisiejszy ąćęłńóśźż";
    GtkWidget *journal_page = gtk_stack_get_child_by_name(sd.view_stack, "journal");
    GtkButton *capture_btn = find_button_by_label(journal_page, "Capture");
    SD_CHECK(capture_btn != NULL, "Journal Capture button missing");

    gtk_editable_set_text(GTK_EDITABLE(sd.journal_capture_entry), polish_capture);
    g_signal_emit_by_name(capture_btn, "clicked");
    pump_events();

    const char *journal_hdr = gtk_label_get_text(sd.journal_output);
    SD_CHECK(
        journal_hdr != NULL
            && (strcmp(today_iso, "2026-12-27") == 0 || strstr(journal_hdr, "2026-12-27") == NULL),
        "Journal header must not be hardcoded to 2026-12-27"
    );
    SD_CHECK(
        widget_tree_contains_text(sd.journal_entries_box, polish_capture),
        "Newly captured Polish entry must appear immediately in Journal view"
    );

    /* 1b. Test-only date injection seam for deterministic non-2026-12-27 Journal view */
    brulion_shell_new_note(&sd, "journals/2026-12-28.md", "# 2026-12-28\n- Wpis wstrzyknięty ąćęłńóśźż\n");
    pump_events();
    SD_CHECK(brulion_gtk_controller_set_today_iso_override(&sd.ctrl, "2026-12-28"), "today_iso override failed");
    SD_CHECK(brulion_shell_navigate(&sd, "journal"), "navigate to journal with override failed");
    pump_events();
    const char *ov_hdr = gtk_label_get_text(sd.journal_output);
    SD_CHECK(ov_hdr != NULL && strstr(ov_hdr, "2026-12-28") != NULL, "Journal header must reflect injected 2026-12-28");
    SD_CHECK(
        widget_tree_contains_text(sd.journal_entries_box, "Wpis wstrzyknięty ąćęłńóśźż"),
        "Journal body must display injected 2026-12-28 Polish entry"
    );
    SD_CHECK(brulion_gtk_controller_set_today_iso_override(&sd.ctrl, NULL), "clearing today_iso override failed");

    /* 2. Calendar: initial load uses current month, and selecting another date queries that month */
    brulion_shell_new_note(&sd, "journals/2026-12-27.md", "# 2026-12-27\n- [ ] Grudzień stary 📅 2026-12-27\n");
    brulion_shell_new_note(&sd, "journals/2027-01-15.md", "# 2027-01-15\n- [ ] Styczeń 📅 2027-01-15\n");
    brulion_shell_new_note(&sd, "journals/2027-03-15.md", "# 2027-03-15\n- [ ] Marzec ąćęłńóśźż 📅 2027-03-15\n");
    char next_year_jan[32];
    int cur_year = 2026;
    (void)sscanf(today_month_start, "%4d", &cur_year);
    (void)snprintf(next_year_jan, sizeof(next_year_jan), "journals/%04d-01-15.md", cur_year + 1);
    char next_year_body[96];
    (void)snprintf(
        next_year_body,
        sizeof(next_year_body),
        "# %04d-01-15\n- [ ] Przyszły styczeń 📅 %04d-01-15\n",
        cur_year + 1,
        cur_year + 1
    );
    brulion_shell_new_note(&sd, next_year_jan, next_year_body);
    pump_events();

    SD_CHECK(brulion_shell_navigate(&sd, "calendar"), "navigate to calendar failed");
    pump_events();

    const char *cal_initial = gtk_label_get_text(sd.calendar_output);
    SD_CHECK(
        cal_initial != NULL && strstr(cal_initial, today_month_start) != NULL,
        "Initial Calendar view must query the current month range"
    );
    SD_CHECK(
        find_row_with_page_id(GTK_WIDGET(sd.calendar_list), next_year_jan, NULL) == NULL,
        "Initial Calendar view must not include a note from next year's January"
    );
    SD_CHECK(
        strstr(today_month_start, "2027-01") != NULL
            || find_row_with_page_id(GTK_WIDGET(sd.calendar_list), "journals/2027-01-15.md", NULL) == NULL,
        "Initial non-January-2027 Calendar view must not include January 2027 from old hardcoded 2026-12-01..2027-01-31 range"
    );

    /* Selecting 2027-03-15 in GtkCalendar must query 2027-03-01..2027-03-31 */
    select_calendar_ymd(sd.calendar_widget, 2027, 3, 15);
    pump_events();
    const char *cal_march = gtk_label_get_text(sd.calendar_output);
    SD_CHECK(
        cal_march != NULL && strstr(cal_march, "2027-03-01") != NULL && strstr(cal_march, "2027-03-31") != NULL,
        "Selecting 2027-03-15 in GtkCalendar must query 2027-03-01..2027-03-31"
    );
    SD_CHECK(
        find_row_with_page_id(GTK_WIDGET(sd.calendar_list), "journals/2027-03-15.md", NULL) != NULL,
        "Calendar list must display journals/2027-03-15.md after selecting March 2027"
    );
    SD_CHECK(
        widget_tree_contains_text(GTK_WIDGET(sd.calendar_list), "Marzec ąćęłńóśźż"),
        "Calendar list must display Polish task text from March 2027"
    );
    SD_CHECK(
        find_row_with_page_id(GTK_WIDGET(sd.calendar_list), "journals/2026-12-27.md", NULL) == NULL,
        "Calendar list must not show December 2026 items when March 2027 is selected"
    );

    /* Selecting non-leap Feb 2025 (no items) -> 2025-02-01..2025-02-28 */
    select_calendar_ymd(sd.calendar_widget, 2025, 2, 14);
    pump_events();
    const char *cal_feb25 = gtk_label_get_text(sd.calendar_output);
    SD_CHECK(
        cal_feb25 != NULL && strstr(cal_feb25, "2025-02-01") != NULL && strstr(cal_feb25, "2025-02-28") != NULL,
        "Selecting 2025-02-14 must query non-leap range 2025-02-01..2025-02-28"
    );
    SD_CHECK(
        count_total_page_rows(sd.calendar_list) == 0,
        "Empty February 2025 range must show zero page rows"
    );

    /* Selecting leap Feb 2028 -> 2028-02-01..2028-02-29 */
    select_calendar_ymd(sd.calendar_widget, 2028, 2, 10);
    pump_events();
    const char *cal_feb28 = gtk_label_get_text(sd.calendar_output);
    SD_CHECK(
        cal_feb28 != NULL && strstr(cal_feb28, "2028-02-01") != NULL && strstr(cal_feb28, "2028-02-29") != NULL,
        "Selecting 2028-02-10 must query leap-year range 2028-02-01..2028-02-29"
    );

    printf("PASS: test_gtk4_gui_e2e system date (live Journal capture visibility + GtkCalendar selection & leap-year ranges)\n");

#undef SD_CHECK

sd_done:
    shutdown_session_window(&sd);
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
    remove_dir_recursive(tmp_root);
    g_free(tmp_root);
    return rc;
}

static int run_host_banner_tcb_e2e(AdwApplication *adw_app) {
    int rc = 0;
    BrulionAppState hb;
    brulion_shell_init_state(&hb);

    char *tmp_root = g_dir_make_tmp("brulion-gtk4-hb-XXXXXX", NULL);
    if (tmp_root == NULL) {
        fprintf(stderr, "HOST BANNER E2E FAIL: failed to create temp dir\n");
        return 1;
    }
    char *xdg_cfg = g_build_filename(tmp_root, "config", NULL);
    char *xdg_data = g_build_filename(tmp_root, "data", NULL);
    char *orig_cfg = g_strdup(g_getenv("XDG_CONFIG_HOME"));
    char *orig_data = g_strdup(g_getenv("XDG_DATA_HOME"));
    char *orig_vault = g_strdup(g_getenv("BRULION_VAULT_PATH"));
    char *orig_mem = g_strdup(g_getenv("BRULION_GTK4_MEMORY_SESSION"));

    g_setenv("XDG_CONFIG_HOME", xdg_cfg, TRUE);
    g_setenv("XDG_DATA_HOME", xdg_data, TRUE);
    g_unsetenv("BRULION_VAULT_PATH");
    g_setenv("BRULION_GTK4_MEMORY_SESSION", "1", TRUE);

    GtkSettings *settings = gtk_settings_get_default();
    gboolean orig_anim = TRUE;
    if (settings != NULL) {
        g_object_get(settings, "gtk-enable-animations", &orig_anim, NULL);
        g_object_set(settings, "gtk-enable-animations", FALSE, NULL);
    }

#define HB_CHECK(cond, msg)                                                                  \
    do {                                                                                     \
        if (!(cond)) {                                                                       \
            fprintf(stderr, "HOST BANNER E2E FAIL [%s:%d]: %s\n", __FILE__, __LINE__, (msg)); \
            rc = 1;                                                                          \
            goto hb_done;                                                                    \
        }                                                                                    \
    } while (0)

    brulion_shell_build_window(adw_app, &hb);
    gtk_window_present(GTK_WINDOW(hb.window));
    pump_events();

    HB_CHECK(hb.ctrl.session_open, "host banner test session failed to open");
    HB_CHECK(hb.ctrl.crypto_tcb_verified, "startup TCB verification must pass");
    const char *rust_ffi_env = g_getenv("BRULION_RUST_FFI_LIB");
    bool expect_rust = (rust_ffi_env != NULL && rust_ffi_env[0] != '\0');
    HB_CHECK(
        brulion_gtk_controller_rust_ffi_attached(&hb.ctrl) == expect_rust,
        "rust_ffi_attached mismatch against BRULION_RUST_FFI_LIB"
    );

    /* Navigate to Journal and Tasks after startup TCB verification. */
    HB_CHECK(brulion_shell_navigate(&hb, "journal"), "navigate to journal failed");
    pump_events();
    HB_CHECK(
        hb.ctrl.last_host_error_code[0] == '\0' && hb.ctrl.last_host_error_detail[0] == '\0',
        "startup TCB verification must clear last_host_error_* (no stale lock.status -> delegate_rust_ffi)"
    );
    HB_CHECK(
        !adw_banner_get_revealed(hb.host_banner),
        "host_banner must remain unrevealed on Journal after startup TCB pass"
    );
    HB_CHECK(
        !gtk_widget_get_visible(GTK_WIDGET(hb.host_banner)),
        "host_banner must be hidden (visible=FALSE) on Journal when no host error is active"
    );
    HB_CHECK(
        gtk_widget_get_height(GTK_WIDGET(hb.host_banner)) == 0,
        "host_banner allocated height must be 0 on Journal when no host error is active"
    );

    HB_CHECK(brulion_shell_navigate(&hb, "tasks"), "navigate to tasks failed");
    pump_events();
    HB_CHECK(
        !adw_banner_get_revealed(hb.host_banner)
            && !gtk_widget_get_visible(GTK_WIDGET(hb.host_banner))
            && gtk_widget_get_height(GTK_WIDGET(hb.host_banner)) == 0,
        "host_banner must stay hidden with 0 px height on Tasks when no host error is active"
    );

    /* Even if outer AdwBanner is made visible while revealed=FALSE, CSS must not draw an empty box. */
    gtk_widget_set_visible(GTK_WIDGET(hb.host_banner), TRUE);
    flush_parent_layout(GTK_WIDGET(hb.host_banner));
    HB_CHECK(
        !adw_banner_get_revealed(hb.host_banner)
            && measure_widget_nat_height(GTK_WIDGET(hb.host_banner)) == 0
            && gtk_widget_get_height(GTK_WIDGET(hb.host_banner)) == 0,
        "AdwBanner with revealed=FALSE must measure and allocate 0 px height (no empty bordered amber box)"
    );
    brulion_shell_apply_theme(&hb, false);
    flush_parent_layout(GTK_WIDGET(hb.host_banner));
    HB_CHECK(
        measure_widget_nat_height(GTK_WIDGET(hb.host_banner)) == 0
            && gtk_widget_get_height(GTK_WIDGET(hb.host_banner)) == 0,
        "Papier 2 AdwBanner with revealed=FALSE must measure and allocate 0 px height"
    );
    brulion_shell_apply_theme(&hb, true);
    brulion_shell_update_host_banner(&hb);
    flush_parent_layout(GTK_WIDGET(hb.host_banner));

    /* Real runtime fail-closed host error must reveal banner with its text and non-zero height. */
    BrulionRpcResult host_res;
    uint32_t hst = brulion_gtk_controller_host_call(&hb.ctrl, "github_sync_now", "{}", &host_res);
    HB_CHECK(hst == BRULION_BLOOD_STATUS_RPC_ERROR, "github_sync_now must fail closed");
    brulion_rpc_result_free(&host_res);
    brulion_shell_update_host_banner(&hb);
    flush_parent_layout(GTK_WIDGET(hb.host_banner));

    HB_CHECK(adw_banner_get_revealed(hb.host_banner), "real host error must reveal host_banner");
    HB_CHECK(gtk_widget_get_visible(GTK_WIDGET(hb.host_banner)), "real host error must show host_banner");
    const char *banner_title = adw_banner_get_title(hb.host_banner);
    HB_CHECK(
        banner_title != NULL && strstr(banner_title, "host_tls_required") != NULL,
        "real host error banner must display host_tls_required text"
    );
    HB_CHECK(
        measure_widget_nat_height(GTK_WIDGET(hb.host_banner)) > 0
            && gtk_widget_get_height(GTK_WIDGET(hb.host_banner)) > 0,
        "revealed real host error banner must have non-zero measured and allocated height"
    );

    /* Verify AdwBanner child CSS node hierarchy matches banner.brulion-host-banner > revealer > widget. */
    GtkWidget *rev = gtk_widget_get_first_child(GTK_WIDGET(hb.host_banner));
    GtkWidget *inner = rev != NULL ? gtk_widget_get_first_child(rev) : NULL;
    HB_CHECK(
        rev != NULL && strcmp(gtk_widget_get_css_name(rev), "revealer") == 0
            && inner != NULL && strcmp(gtk_widget_get_css_name(inner), "widget") == 0,
        "unexpected AdwBanner internal CSS node hierarchy"
    );

    /* Re-running TCB verification while a real host error is active must preserve it. */
    HB_CHECK(brulion_shell_verify_tcb(&hb), "repeat brulion_shell_verify_tcb must pass");
    flush_parent_layout(GTK_WIDGET(hb.host_banner));
    HB_CHECK(
        strcmp(hb.ctrl.last_host_error_code, "host_tls_required") == 0
            && adw_banner_get_revealed(hb.host_banner)
            && gtk_widget_get_height(GTK_WIDGET(hb.host_banner)) > 0,
        "passing TCB verification must preserve an active real runtime host error banner"
    );

    /* Clearing host error collapses banner back to hidden / 0 px height. */
    brulion_gtk_controller_clear_host_error(&hb.ctrl);
    brulion_shell_update_host_banner(&hb);
    flush_parent_layout(GTK_WIDGET(hb.host_banner));
    HB_CHECK(!adw_banner_get_revealed(hb.host_banner), "clearing host error must unreveal host_banner");
    HB_CHECK(!gtk_widget_get_visible(GTK_WIDGET(hb.host_banner)), "clearing host error must hide host_banner");
    HB_CHECK(
        measure_widget_nat_height(GTK_WIDGET(hb.host_banner)) == 0
            && gtk_widget_get_height(GTK_WIDGET(hb.host_banner)) == 0,
        "clearing host error must collapse host_banner measured and allocated height to 0"
    );
    HB_CHECK(
        strcmp(adw_banner_get_title(hb.host_banner), "") == 0,
        "clearing host error must clear stale host_banner title"
    );

    printf(
        "PASS: test_gtk4_gui_e2e host banner & TCB (rust_ffi=%s, Journal/Tasks hidden 0px, CSS guard, real error reveal & clear)\n",
        expect_rust ? "attached" : "standalone"
    );

#undef HB_CHECK

hb_done:
    if (settings != NULL) {
        g_object_set(settings, "gtk-enable-animations", orig_anim, NULL);
    }
    shutdown_session_window(&hb);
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
    remove_dir_recursive(tmp_root);
    g_free(tmp_root);
    return rc;
}

static GtkWidget *find_first_widget_of_type(GtkWidget *root, GType type) {
    if (root == NULL) {
        return NULL;
    }
    if (g_type_is_a(G_OBJECT_TYPE(root), type)) {
        return root;
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        GtkWidget *found = find_first_widget_of_type(c, type);
        if (found != NULL) {
            return found;
        }
    }
    return NULL;
}

static GtkEventControllerKey *find_capture_key_controller(GtkWidget *widget) {
    if (widget == NULL) {
        return NULL;
    }
    GListModel *ctrls = gtk_widget_observe_controllers(widget);
    if (ctrls == NULL) {
        return NULL;
    }
    GtkEventControllerKey *found = NULL;
    guint n = g_list_model_get_n_items(ctrls);
    for (guint i = 0u; i < n; ++i) {
        GObject *obj = g_list_model_get_item(ctrls, i);
        if (GTK_IS_EVENT_CONTROLLER_KEY(obj)
            && gtk_event_controller_get_propagation_phase(GTK_EVENT_CONTROLLER(obj)) == GTK_PHASE_CAPTURE) {
            found = GTK_EVENT_CONTROLLER_KEY(obj);
            g_object_unref(obj);
            break;
        }
        g_object_unref(obj);
    }
    g_object_unref(ctrls);
    return found;
}

static int count_visible_palette_rows(GtkListBox *list) {
    if (list == NULL) {
        return 0;
    }
    int count = 0;
    for (GtkWidget *c = gtk_widget_get_first_child(GTK_WIDGET(list)); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        if (GTK_IS_LIST_BOX_ROW(c)
            && gtk_list_box_row_get_activatable(GTK_LIST_BOX_ROW(c))
            && gtk_widget_get_child_visible(c)) {
            count++;
        }
    }
    return count;
}

static GtkListBoxRow *find_palette_row(GtkListBox *list, const char *dest_id, const char *aux_id) {
    if (list == NULL) {
        return NULL;
    }
    for (GtkWidget *c = gtk_widget_get_first_child(GTK_WIDGET(list)); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        if (!GTK_IS_LIST_BOX_ROW(c)) {
            continue;
        }
        const char *d = (const char *)g_object_get_data(G_OBJECT(c), "brulion-palette-dest");
        const char *a = (const char *)g_object_get_data(G_OBJECT(c), "brulion-palette-aux");
        if (dest_id != NULL && d != NULL && strcmp(d, dest_id) == 0) {
            return GTK_LIST_BOX_ROW(c);
        }
        if (aux_id != NULL && a != NULL && strcmp(a, aux_id) == 0) {
            return GTK_LIST_BOX_ROW(c);
        }
    }
    return NULL;
}

static bool send_palette_key(GtkWindow *dlg, guint keyval) {
    GtkEventControllerKey *ctrl = find_capture_key_controller(GTK_WIDGET(dlg));
    if (ctrl == NULL) {
        return false;
    }
    gboolean handled = FALSE;
    g_signal_emit_by_name(ctrl, "key-pressed", keyval, 0u, (GdkModifierType)0, &handled);
    pump_events();
    return handled != FALSE;
}

static int run_command_palette_e2e(AdwApplication *adw_app, BrulionAppState *app) {
    int rc = 0;

#define CP_CHECK(cond, msg)                                                                  \
    do {                                                                                     \
        if (!(cond)) {                                                                       \
            fprintf(stderr, "PALETTE E2E FAIL [%s:%d]: %s\n", __FILE__, __LINE__, (msg));    \
            rc = 1;                                                                          \
            goto cp_done;                                                                    \
        }                                                                                    \
    } while (0)

    /* Ensure clean starting state */
    CP_CHECK(brulion_shell_apply_locale(app, "en"), "apply_locale en failed");
    CP_CHECK(brulion_shell_navigate(app, "journal"), "navigate to journal failed");
    brulion_shell_set_focus_mode(app, false);
    pump_events();

    /* 1. Open Ctrl+K palette: must contain a focused search filter entry and capture key controller */
    brulion_shell_open_command_palette(app);
    pump_events();
    CP_CHECK(app->active_palette_dialog != NULL, "command palette did not open");

    GtkWidget *search_w = find_first_widget_of_type(GTK_WIDGET(app->active_palette_dialog), GTK_TYPE_SEARCH_ENTRY);
    if (search_w == NULL) {
        search_w = find_first_widget_of_type(GTK_WIDGET(app->active_palette_dialog), GTK_TYPE_ENTRY);
    }
    CP_CHECK(search_w != NULL, "command palette missing search filter entry");

    GtkWidget *list_w = find_first_widget_of_type(GTK_WIDGET(app->active_palette_dialog), GTK_TYPE_LIST_BOX);
    CP_CHECK(list_w != NULL, "command palette missing GtkListBox");
    GtkListBox *list = GTK_LIST_BOX(list_w);

    GtkWidget *vbox = gtk_window_get_child(app->active_palette_dialog);
    CP_CHECK(vbox != NULL && gtk_widget_get_first_child(vbox) == search_w,
             "command palette search entry must be at the top of the palette");

    GtkWidget *focused = gtk_window_get_focus(app->active_palette_dialog);
    CP_CHECK(focused != NULL && (focused == search_w || gtk_widget_is_ancestor(focused, search_w)),
             "command palette search entry must receive initial focus");

    GtkEventControllerKey *key_ctrl = find_capture_key_controller(GTK_WIDGET(app->active_palette_dialog));
    CP_CHECK(key_ctrl != NULL, "command palette missing GTK_PHASE_CAPTURE GtkEventControllerKey");

    int total_rows = count_visible_palette_rows(list);
    CP_CHECK(total_rows == (int)(BRULION_DESTINATION_COUNT + BRULION_AUX_VIEW_COUNT),
             "command palette must list all 21 destinations + 6 aux views initially");

    /* 2. Escape with non-empty query closes palette cleanly and restores main window focus so F11 works */
    gtk_editable_set_text(GTK_EDITABLE(search_w), "tasks");
    pump_events();
    CP_CHECK(send_palette_key(app->active_palette_dialog, GDK_KEY_Escape),
             "Escape key must be handled by palette capture controller");
    CP_CHECK(app->active_palette_dialog == NULL, "Escape must destroy active_palette_dialog and clear to NULL");
    CP_CHECK(strcmp(app->ctrl.active_destination, "journal") == 0,
             "Escape must not change active_destination");

    g_action_group_activate_action(G_ACTION_GROUP(adw_app), "focus-mode", NULL);
    pump_events();
    CP_CHECK(app->ctrl.focus_mode, "F11 (app.focus-mode) must work after closing palette with Escape");
    g_action_group_activate_action(G_ACTION_GROUP(adw_app), "focus-mode", NULL);
    pump_events();
    CP_CHECK(!app->ctrl.focus_mode, "second F11 (app.focus-mode) must disable Focus Mode");

    /* 3. EN filtering, case-insensitivity, Up/Down between visible rows, KP_Enter activation */
    brulion_shell_open_command_palette(app);
    pump_events();
    CP_CHECK(app->active_palette_dialog != NULL, "reopening command palette failed");
    search_w = find_first_widget_of_type(GTK_WIDGET(app->active_palette_dialog), GTK_TYPE_SEARCH_ENTRY);
    if (search_w == NULL) {
        search_w = find_first_widget_of_type(GTK_WIDGET(app->active_palette_dialog), GTK_TYPE_ENTRY);
    }
    list = GTK_LIST_BOX(find_first_widget_of_type(GTK_WIDGET(app->active_palette_dialog), GTK_TYPE_LIST_BOX));
    CP_CHECK(search_w != NULL && list != NULL, "reopened palette controls missing");

    gtk_editable_set_text(GTK_EDITABLE(search_w), "ta");
    pump_events();
    int filtered_ta = count_visible_palette_rows(list);
    CP_CHECK(filtered_ta > 1 && filtered_ta < total_rows,
             "filtering by 'ta' must narrow visible rows to multiple matches");
    GtkListBoxRow *journal_row = find_palette_row(list, "journal", NULL);
    CP_CHECK(journal_row != NULL && !gtk_widget_get_child_visible(GTK_WIDGET(journal_row)),
             "non-matching 'journal' row must be filtered out for query 'ta'");

    GtkListBoxRow *first_sel = gtk_list_box_get_selected_row(list);
    CP_CHECK(first_sel != NULL && gtk_widget_get_child_visible(GTK_WIDGET(first_sel)),
             "filtering must auto-select the first visible matching row");

    CP_CHECK(send_palette_key(app->active_palette_dialog, GDK_KEY_Down),
             "Down key must be handled inside palette");
    GtkListBoxRow *second_sel = gtk_list_box_get_selected_row(list);
    CP_CHECK(second_sel != NULL && second_sel != first_sel
                 && gtk_widget_get_child_visible(GTK_WIDGET(second_sel)),
             "Down key must move selection to the next visible matching row");

    CP_CHECK(send_palette_key(app->active_palette_dialog, GDK_KEY_Up),
             "Up key must be handled inside palette");
    CP_CHECK(gtk_list_box_get_selected_row(list) == first_sel,
             "Up key must move selection back to the first visible matching row");

    gtk_editable_set_text(GTK_EDITABLE(search_w), "TASKS");
    pump_events();
    GtkListBoxRow *tasks_row = find_palette_row(list, "tasks", NULL);
    CP_CHECK(tasks_row != NULL && gtk_widget_get_child_visible(GTK_WIDGET(tasks_row)),
             "uppercase 'TASKS' must match tasks row");
    CP_CHECK(count_visible_palette_rows(list) == 1,
             "uppercase 'TASKS' must filter out non-matching rows");
    CP_CHECK(gtk_list_box_get_selected_row(list) == tasks_row,
             "filtered 'TASKS' row must be selected");

    CP_CHECK(send_palette_key(app->active_palette_dialog, GDK_KEY_KP_Enter),
             "KP_Enter must be handled inside palette");
    CP_CHECK(app->active_palette_dialog == NULL, "KP_Enter must close palette cleanly");
    CP_CHECK(strcmp(app->ctrl.active_destination, "tasks") == 0,
             "KP_Enter must activate matched 'tasks' destination");

    /* 4. Polish locale: case-insensitive + diacritics-aware filtering + Return activation + empty match */
    CP_CHECK(brulion_shell_apply_locale(app, "pl"), "apply_locale pl failed");
    CP_CHECK(brulion_shell_navigate(app, "page"), "navigate to page failed");
    brulion_shell_open_command_palette(app);
    pump_events();
    search_w = find_first_widget_of_type(GTK_WIDGET(app->active_palette_dialog), GTK_TYPE_SEARCH_ENTRY);
    if (search_w == NULL) {
        search_w = find_first_widget_of_type(GTK_WIDGET(app->active_palette_dialog), GTK_TYPE_ENTRY);
    }
    list = GTK_LIST_BOX(find_first_widget_of_type(GTK_WIDGET(app->active_palette_dialog), GTK_TYPE_LIST_BOX));
    CP_CHECK(search_w != NULL && list != NULL, "PL palette controls missing");

    gtk_editable_set_text(GTK_EDITABLE(search_w), "zadania");
    pump_events();
    tasks_row = find_palette_row(list, "tasks", NULL);
    journal_row = find_palette_row(list, "journal", NULL);
    CP_CHECK(tasks_row != NULL && gtk_widget_get_child_visible(GTK_WIDGET(tasks_row)),
             "PL 'zadania' must match Zadania row");
    CP_CHECK(journal_row != NULL && !gtk_widget_get_child_visible(GTK_WIDGET(journal_row)),
             "PL 'zadania' must filter out Dziennik row");
    CP_CHECK(gtk_list_box_get_selected_row(list) == tasks_row,
             "PL 'zadania' must select Zadania row");

    gtk_editable_set_text(GTK_EDITABLE(search_w), "załącz");
    pump_events();
    GtkListBoxRow *att_row = find_palette_row(list, "attachments", NULL);
    CP_CHECK(att_row != NULL && gtk_widget_get_child_visible(GTK_WIDGET(att_row))
                 && count_visible_palette_rows(list) == 1,
             "PL 'załącz' must match only Załączniki row");

    gtk_editable_set_text(GTK_EDITABLE(search_w), "zalaczniki");
    pump_events();
    CP_CHECK(gtk_widget_get_child_visible(GTK_WIDGET(att_row)) && count_visible_palette_rows(list) == 1,
             "PL ASCII 'zalaczniki' must match diacritics label Załączniki");

    gtk_editable_set_text(GTK_EDITABLE(search_w), "zdarzen");
    pump_events();
    GtkListBoxRow *logs_row = find_palette_row(list, NULL, "LogsView");
    CP_CHECK(logs_row != NULL && gtk_widget_get_child_visible(GTK_WIDGET(logs_row))
                 && count_visible_palette_rows(list) == 1,
             "PL ASCII 'zdarzen' must match Dziennik zdarzeń aux view");

    gtk_editable_set_text(GTK_EDITABLE(search_w), "Żółć");
    pump_events();
    CP_CHECK(count_visible_palette_rows(list) == 0,
             "unmatched Polish query 'Żółć' must filter out all rows");
    CP_CHECK(gtk_list_box_get_selected_row(list) == NULL,
             "unmatched query must clear selected row");
    CP_CHECK(send_palette_key(app->active_palette_dialog, GDK_KEY_Return),
             "Return on empty palette filter must be swallowed safely");
    CP_CHECK(app->active_palette_dialog != NULL && strcmp(app->ctrl.active_destination, "page") == 0,
             "Return with 0 visible matches must not activate a hidden row or navigate");

    gtk_editable_set_text(GTK_EDITABLE(search_w), "SILOWNIA");
    pump_events();
    GtkListBoxRow *gym_row = find_palette_row(list, "gym", NULL);
    CP_CHECK(gym_row != NULL && gtk_widget_get_child_visible(GTK_WIDGET(gym_row))
                 && count_visible_palette_rows(list) == 1,
             "PL ASCII uppercase 'SILOWNIA' must match Siłownia row");
    CP_CHECK(gtk_list_box_get_selected_row(list) == gym_row,
             "PL 'SILOWNIA' must select Siłownia row");

    CP_CHECK(send_palette_key(app->active_palette_dialog, GDK_KEY_Return),
             "Return key must activate matched PL row");
    CP_CHECK(app->active_palette_dialog == NULL, "Return must close palette cleanly");
    CP_CHECK(strcmp(app->ctrl.active_destination, "gym") == 0,
             "Return must activate matched Polish 'Siłownia' (gym) destination");

    /* 5. German locale umlaut folding */
    CP_CHECK(brulion_shell_apply_locale(app, "de"), "apply_locale de failed");
    brulion_shell_open_command_palette(app);
    pump_events();
    search_w = find_first_widget_of_type(GTK_WIDGET(app->active_palette_dialog), GTK_TYPE_SEARCH_ENTRY);
    if (search_w == NULL) {
        search_w = find_first_widget_of_type(GTK_WIDGET(app->active_palette_dialog), GTK_TYPE_ENTRY);
    }
    list = GTK_LIST_BOX(find_first_widget_of_type(GTK_WIDGET(app->active_palette_dialog), GTK_TYPE_LIST_BOX));
    gtk_editable_set_text(GTK_EDITABLE(search_w), "schlagworter");
    pump_events();
    GtkListBoxRow *tags_row = find_palette_row(list, "tags", NULL);
    CP_CHECK(tags_row != NULL && gtk_widget_get_child_visible(GTK_WIDGET(tags_row))
                 && count_visible_palette_rows(list) == 1,
             "DE ASCII 'schlagworter' must match Schlagwörter row");
    gtk_editable_set_text(GTK_EDITABLE(search_w), "einfuhrung");
    pump_events();
    GtkListBoxRow *intro_row = find_palette_row(list, NULL, "IntroView");
    CP_CHECK(intro_row != NULL && gtk_widget_get_child_visible(GTK_WIDGET(intro_row))
                 && count_visible_palette_rows(list) == 1,
             "DE ASCII 'einfuhrung' must match Einführung aux view");
    CP_CHECK(send_palette_key(app->active_palette_dialog, GDK_KEY_Escape),
             "Escape must close DE palette");
    CP_CHECK(app->active_palette_dialog == NULL, "DE Escape must clear active_palette_dialog");

    /* 6. Clicking a row activates it and closes palette cleanly; aux view activation works */
    CP_CHECK(brulion_shell_apply_locale(app, "en"), "restore locale en failed");
    brulion_shell_open_command_palette(app);
    pump_events();
    search_w = find_first_widget_of_type(GTK_WIDGET(app->active_palette_dialog), GTK_TYPE_SEARCH_ENTRY);
    if (search_w == NULL) {
        search_w = find_first_widget_of_type(GTK_WIDGET(app->active_palette_dialog), GTK_TYPE_ENTRY);
    }
    list = GTK_LIST_BOX(find_first_widget_of_type(GTK_WIDGET(app->active_palette_dialog), GTK_TYPE_LIST_BOX));
    gtk_editable_set_text(GTK_EDITABLE(search_w), "graph");
    pump_events();
    GtkListBoxRow *graph_row = find_palette_row(list, "graph", NULL);
    CP_CHECK(graph_row != NULL && gtk_widget_get_child_visible(GTK_WIDGET(graph_row)),
             "EN 'graph' row must be visible");
    g_signal_emit_by_name(list, "row-activated", graph_row);
    pump_events();
    CP_CHECK(app->active_palette_dialog == NULL, "clicking row must close palette cleanly");
    CP_CHECK(strcmp(app->ctrl.active_destination, "graph") == 0,
             "clicking graph row must navigate to graph");

    brulion_shell_open_command_palette(app);
    pump_events();
    search_w = find_first_widget_of_type(GTK_WIDGET(app->active_palette_dialog), GTK_TYPE_SEARCH_ENTRY);
    if (search_w == NULL) {
        search_w = find_first_widget_of_type(GTK_WIDGET(app->active_palette_dialog), GTK_TYPE_ENTRY);
    }
    list = GTK_LIST_BOX(find_first_widget_of_type(GTK_WIDGET(app->active_palette_dialog), GTK_TYPE_LIST_BOX));
    gtk_editable_set_text(GTK_EDITABLE(search_w), "Backups");
    pump_events();
    CP_CHECK(send_palette_key(app->active_palette_dialog, GDK_KEY_Return),
             "Return on Backups aux row must be handled");
    CP_CHECK(app->active_palette_dialog == NULL, "Return on aux row must close palette cleanly");
    CP_CHECK(app->active_aux_dialog != NULL && strcmp(app->ctrl.active_aux_view, "BackupsView") == 0,
             "Return on Backups row must open BackupsView aux dialog");
    brulion_shell_close_aux_view(app);
    pump_events();

    printf("PASS: test_gtk4_gui_e2e command palette (focused search, Escape+F11, EN/PL/DE diacritics filter, Up/Down, Return/KP_Enter, click, aux view)\n");

#undef CP_CHECK

cp_done:
    if (app->active_palette_dialog != NULL) {
        gtk_window_destroy(app->active_palette_dialog);
        app->active_palette_dialog = NULL;
    }
    brulion_shell_close_aux_view(app);
    brulion_shell_set_focus_mode(app, false);
    (void)brulion_shell_apply_locale(app, "en");
    pump_events();
    return rc;
}

static void flush_scan_dialog_layout(GtkWindow *dlg) {
    for (int i = 0; i < 6; ++i) {
        pump_events();
        int w = gtk_widget_get_width(GTK_WIDGET(dlg));
        int h = gtk_widget_get_height(GTK_WIDGET(dlg));
        int min_w = 0, nat_w = 0, min_h = 0, nat_h = 0;
        gtk_widget_measure(GTK_WIDGET(dlg), GTK_ORIENTATION_HORIZONTAL, -1, &min_w, &nat_w, NULL, NULL);
        int target_w = w > min_w ? w : min_w;
        if (target_w <= 0) {
            target_w = nat_w > 0 ? nat_w : 660;
        }
        gtk_widget_measure(GTK_WIDGET(dlg), GTK_ORIENTATION_VERTICAL, target_w, &min_h, &nat_h, NULL, NULL);
        int target_h = h > min_h ? h : min_h;
        if (target_h <= 0) {
            target_h = nat_h > 0 ? nat_h : 480;
        }
        if (target_w > 0 && target_h > 0) {
            gtk_widget_allocate(GTK_WIDGET(dlg), target_w, target_h, -1, NULL);
        }
    }
}

static bool scan_check_bounds(
    GtkWindow *dlg,
    GtkButton *close_btn,
    const char *label,
    bool expect_qr_area,
    bool expect_no_raw_json
) {
    flush_scan_dialog_layout(dlg);

    int min_w = 0;
    int nat_w = 0;
    gtk_widget_measure(GTK_WIDGET(dlg), GTK_ORIENTATION_HORIZONTAL, -1, &min_w, &nat_w, NULL, NULL);
    int dlg_w = gtk_widget_get_width(GTK_WIDGET(dlg));
    int dlg_h = gtk_widget_get_height(GTK_WIDGET(dlg));

    if (min_w > 700 || nat_w > 700 || dlg_w > 700) {
        fprintf(
            stderr,
            "SCAN QR E2E FAIL (%s): dialog width overflow min_w=%d nat_w=%d alloc=%dx%d (limit <= 700)\n",
            label, min_w, nat_w, dlg_w, dlg_h
        );
        return false;
    }

    if (!gtk_widget_get_visible(GTK_WIDGET(close_btn))) {
        fprintf(stderr, "SCAN QR E2E FAIL (%s): Close button is not visible\n", label);
        return false;
    }

    graphene_rect_t close_bounds;
    if (!gtk_widget_compute_bounds(GTK_WIDGET(close_btn), GTK_WIDGET(dlg), &close_bounds)) {
        fprintf(stderr, "SCAN QR E2E FAIL (%s): could not compute Close button bounds\n", label);
        return false;
    }
    if (close_bounds.size.width <= 0.0f || close_bounds.size.height <= 0.0f
        || close_bounds.origin.x < -0.5f || close_bounds.origin.y < -0.5f
        || close_bounds.origin.x + close_bounds.size.width > (float)dlg_w + 1.0f
        || close_bounds.origin.y + close_bounds.size.height > (float)dlg_h + 1.0f) {
        fprintf(
            stderr,
            "SCAN QR E2E FAIL (%s): Close button out of dialog bounds x=%.1f y=%.1f w=%.1f h=%.1f dialog=%dx%d\n",
            label,
            close_bounds.origin.x, close_bounds.origin.y,
            close_bounds.size.width, close_bounds.size.height,
            dlg_w, dlg_h
        );
        return false;
    }

    if (expect_qr_area) {
        GtkWidget *area = find_first_widget_of_type(GTK_WIDGET(dlg), GTK_TYPE_DRAWING_AREA);
        if (area == NULL || !gtk_widget_get_visible(area)) {
            fprintf(stderr, "SCAN QR E2E FAIL (%s): QR GtkDrawingArea missing or hidden\n", label);
            return false;
        }
        graphene_rect_t area_bounds;
        if (!gtk_widget_compute_bounds(area, GTK_WIDGET(dlg), &area_bounds)
            || area_bounds.size.width < 120.0f || area_bounds.size.height < 120.0f
            || area_bounds.size.width > 360.0f || area_bounds.size.height > 360.0f
            || area_bounds.origin.x + area_bounds.size.width > (float)dlg_w + 1.0f
            || area_bounds.origin.y + area_bounds.size.height > (float)dlg_h + 1.0f) {
            fprintf(stderr, "SCAN QR E2E FAIL (%s): QR GtkDrawingArea bounds invalid\n", label);
            return false;
        }
    }

    if (expect_no_raw_json) {
        /* Walk labels inside the scrolled window and reject raw QR JSON/SVG dumps */
        GtkWidget *sc = find_first_widget_of_type(GTK_WIDGET(dlg), GTK_TYPE_SCROLLED_WINDOW);
        GtkWidget *lbl_w = sc != NULL ? find_first_widget_of_type(sc, GTK_TYPE_LABEL) : NULL;
        if (lbl_w == NULL) {
            fprintf(stderr, "SCAN QR E2E FAIL (%s): ScanView output label must be inside a GtkScrolledWindow\n", label);
            return false;
        }
        const char *txt = gtk_label_get_text(GTK_LABEL(lbl_w));
        if (txt == NULL || txt[0] == '\0') {
            fprintf(stderr, "SCAN QR E2E FAIL (%s): ScanView output label is empty\n", label);
            return false;
        }
        if (strstr(txt, "\"modules\"") != NULL || strstr(txt, "<svg") != NULL) {
            fprintf(stderr, "SCAN QR E2E FAIL (%s): ScanView dumped raw QR JSON/SVG into label\n", label);
            return false;
        }
        if (gtk_label_get_wrap_mode(GTK_LABEL(lbl_w)) != PANGO_WRAP_WORD_CHAR) {
            fprintf(stderr, "SCAN QR E2E FAIL (%s): ScanView output label must use PANGO_WRAP_WORD_CHAR\n", label);
            return false;
        }
    }

    return true;
}

static int run_scan_qr_e2e(BrulionAppState *app) {
    int rc = 0;

#define SQ_CHECK(cond, msg)                                                                  \
    do {                                                                                     \
        if (!(cond)) {                                                                       \
            fprintf(stderr, "SCAN QR E2E FAIL [%s:%d]: %s\n", __FILE__, __LINE__, (msg));    \
            rc = 1;                                                                          \
            goto sq_done;                                                                    \
        }                                                                                    \
    } while (0)

    const char *long_url =
        "https://example.org/notes/very_long_unbroken_path_segment_with_zero_spaces_"
        "0123456789abcdef_0123456789abcdef_0123456789abcdef_0123456789abcdef/index.md";
    char oversized[360];
    memset(oversized, 'x', sizeof(oversized) - 1u);
    oversized[sizeof(oversized) - 1u] = '\0';

    /* 1. Nocny 2 (dark theme): UTF-8 Polish note link */
    brulion_shell_apply_theme(app, true);
    brulion_shell_open_aux_view(app, "ScanView");
    pump_events();
    SQ_CHECK(app->active_aux_dialog != NULL, "ScanView dialog did not open");
    SQ_CHECK(!gtk_widget_has_css_class(GTK_WIDGET(app->active_aux_dialog), "papier2"),
             "Nocny 2 ScanView must not have papier2 CSS class");

    GtkWidget *entry_w = find_first_widget_of_type(GTK_WIDGET(app->active_aux_dialog), GTK_TYPE_ENTRY);
    GtkButton *enc_btn = find_button_by_label(GTK_WIDGET(app->active_aux_dialog), "Encode QR (qr.encode)");
    GtkButton *close_btn = find_button_by_label(GTK_WIDGET(app->active_aux_dialog), "Close");
    SQ_CHECK(entry_w != NULL && enc_btn != NULL && close_btn != NULL, "ScanView controls missing");
    SQ_CHECK(strcmp(gtk_editable_get_text(GTK_EDITABLE(entry_w)), "brulion://note/Żółć.md") == 0,
             "ScanView default entry should be brulion://note/Żółć.md");

    g_signal_emit_by_name(enc_btn, "clicked");
    SQ_CHECK(
        scan_check_bounds(app->active_aux_dialog, close_btn, "dark-polish", true, true),
        "ScanView overflowed or hid Close/QR on dark-theme Polish payload"
    );
    GtkWidget *sc_dark = find_first_widget_of_type(GTK_WIDGET(app->active_aux_dialog), GTK_TYPE_SCROLLED_WINDOW);
    GtkWidget *lbl_dark = sc_dark != NULL ? find_first_widget_of_type(sc_dark, GTK_TYPE_LABEL) : NULL;
    SQ_CHECK(lbl_dark != NULL
                 && strstr(gtk_label_get_text(GTK_LABEL(lbl_dark)), "QR v") != NULL
                 && strstr(gtk_label_get_text(GTK_LABEL(lbl_dark)), "brulion://note/Żółć.md") != NULL,
             "ScanView summary missing encoded Polish payload metadata");

    /* 2. Long unbroken URL without spaces */
    gtk_editable_set_text(GTK_EDITABLE(entry_w), long_url);
    g_signal_emit_by_name(enc_btn, "clicked");
    SQ_CHECK(
        scan_check_bounds(app->active_aux_dialog, close_btn, "dark-long-url", true, true),
        "ScanView overflowed or hid Close/QR on long unbroken URL"
    );
    SQ_CHECK(strstr(gtk_label_get_text(GTK_LABEL(lbl_dark)), "QR v") != NULL
                 && strstr(gtk_label_get_text(GTK_LABEL(lbl_dark)), long_url) != NULL,
             "ScanView summary missing long unbroken URL metadata");

    /* 3. Oversized unbroken payload (> 271 bytes) -> honest error, still bounded */
    gtk_editable_set_text(GTK_EDITABLE(entry_w), oversized);
    g_signal_emit_by_name(enc_btn, "clicked");
    SQ_CHECK(
        scan_check_bounds(app->active_aux_dialog, close_btn, "dark-oversized", true, true),
        "ScanView overflowed or hid Close on oversized payload error"
    );
    SQ_CHECK(strstr(gtk_label_get_text(GTK_LABEL(lbl_dark)), "QR v") == NULL,
             "ScanView must clear stale QR success summary on oversized payload error");

    /* 4. Escape closes ScanView cleanly */
    SQ_CHECK(send_palette_key(app->active_aux_dialog, GDK_KEY_Escape),
             "Escape key must be handled by ScanView capture key controller");
    SQ_CHECK(app->active_aux_dialog == NULL, "Escape must destroy ScanView dialog");

    /* 5. Papier 2 (light theme): UTF-8 Polish note link + Close button closes cleanly */
    brulion_shell_apply_theme(app, false);
    brulion_shell_open_aux_view(app, "ScanView");
    pump_events();
    SQ_CHECK(app->active_aux_dialog != NULL, "Papier 2 ScanView dialog did not open");
    SQ_CHECK(gtk_widget_has_css_class(GTK_WIDGET(app->active_aux_dialog), "papier2"),
             "Papier 2 ScanView must have papier2 CSS class");

    entry_w = find_first_widget_of_type(GTK_WIDGET(app->active_aux_dialog), GTK_TYPE_ENTRY);
    enc_btn = find_button_by_label(GTK_WIDGET(app->active_aux_dialog), "Encode QR (qr.encode)");
    close_btn = find_button_by_label(GTK_WIDGET(app->active_aux_dialog), "Close");
    SQ_CHECK(entry_w != NULL && enc_btn != NULL && close_btn != NULL, "Papier 2 ScanView controls missing");

    g_signal_emit_by_name(enc_btn, "clicked");
    SQ_CHECK(
        scan_check_bounds(app->active_aux_dialog, close_btn, "light-polish", true, true),
        "ScanView overflowed or hid Close/QR on light-theme Polish payload"
    );

    g_signal_emit_by_name(close_btn, "clicked");
    pump_events();
    SQ_CHECK(app->active_aux_dialog == NULL, "Close button must destroy ScanView dialog");

    printf("PASS: test_gtk4_gui_e2e ScanView QR (bounded <=700px, Close visible, QR area, long URL, oversized error, Escape/Close, Nocny 2 & Papier 2)\n");

#undef SQ_CHECK

sq_done:
    brulion_shell_close_aux_view(app);
    brulion_shell_apply_theme(app, true);
    pump_events();
    return rc;
}

static void flush_window_layout(GtkWindow *win, int expected_w, int expected_h) {
    for (int i = 0; i < 20; ++i) {
        pump_events();
        int w = gtk_widget_get_width(GTK_WIDGET(win));
        int h = gtk_widget_get_height(GTK_WIDGET(win));
        if (w == expected_w && h == expected_h && i >= 2) {
            break;
        }
        g_usleep(5000);
    }
    pump_events();
    int w = gtk_widget_get_width(GTK_WIDGET(win));
    int h = gtk_widget_get_height(GTK_WIDGET(win));
    if (w > 0 && h > 0) {
        int min_w = 0, nat_w = 0, min_h = 0, nat_h = 0;
        gtk_widget_measure(GTK_WIDGET(win), GTK_ORIENTATION_HORIZONTAL, -1, &min_w, &nat_w, NULL, NULL);
        gtk_widget_measure(GTK_WIDGET(win), GTK_ORIENTATION_VERTICAL, w, &min_h, &nat_h, NULL, NULL);
        gtk_widget_allocate(GTK_WIDGET(win), w, h, -1, NULL);
        pump_events();
    }
}

static bool check_header_control_uncovered(
    GtkWidget *window,
    GtkWidget *header_bar,
    GtkWidget *control,
    const char *control_name,
    const graphene_rect_t *header_bounds,
    const graphene_rect_t *sidebar_bounds,
    const char *phase_label
) {
    if (control == NULL || !gtk_widget_get_visible(control) || !gtk_widget_get_mapped(control)) {
        fprintf(stderr, "INSPECTOR E2E FAIL (%s): %s is not visible/mapped\n", phase_label, control_name);
        return false;
    }
    graphene_rect_t cb;
    if (!gtk_widget_compute_bounds(control, window, &cb)) {
        fprintf(stderr, "INSPECTOR E2E FAIL (%s): could not compute bounds for %s\n", phase_label, control_name);
        return false;
    }
    int win_w = gtk_widget_get_width(window);
    int win_h = gtk_widget_get_height(window);
    if (cb.size.width <= 0.0f || cb.size.height <= 0.0f
        || cb.origin.x < -0.5f || cb.origin.y < -0.5f
        || cb.origin.x + cb.size.width > (float)win_w + 1.0f
        || cb.origin.y + cb.size.height > (float)win_h + 1.0f) {
        fprintf(
            stderr,
            "INSPECTOR E2E FAIL (%s): %s out of window bounds x=%.1f y=%.1f w=%.1f h=%.1f win=%dx%d\n",
            phase_label, control_name, cb.origin.x, cb.origin.y, cb.size.width, cb.size.height, win_w, win_h
        );
        return false;
    }
    if (cb.origin.y + cb.size.height > header_bounds->origin.y + header_bounds->size.height + 1.0f) {
        fprintf(
            stderr,
            "INSPECTOR E2E FAIL (%s): %s extends below header_bar (ctrl_bottom=%.1f header_bottom=%.1f)\n",
            phase_label, control_name,
            cb.origin.y + cb.size.height, header_bounds->origin.y + header_bounds->size.height
        );
        return false;
    }
    if (graphene_rect_intersection(&cb, sidebar_bounds, NULL)) {
        fprintf(
            stderr,
            "INSPECTOR E2E FAIL (%s): Inspector sidebar (x=%.1f y=%.1f w=%.1f h=%.1f) intersects %s (x=%.1f y=%.1f w=%.1f h=%.1f)\n",
            phase_label,
            sidebar_bounds->origin.x, sidebar_bounds->origin.y, sidebar_bounds->size.width, sidebar_bounds->size.height,
            control_name,
            cb.origin.x, cb.origin.y, cb.size.width, cb.size.height
        );
        return false;
    }
    double cx = (double)cb.origin.x + (double)cb.size.width * 0.5;
    double cy = (double)cb.origin.y + (double)cb.size.height * 0.5;
    GtkWidget *picked = gtk_widget_pick(window, cx, cy, GTK_PICK_DEFAULT);
    if (picked == NULL || (picked != control && !gtk_widget_is_ancestor(picked, control))) {
        fprintf(
            stderr,
            "INSPECTOR E2E FAIL (%s): hit-test at %s center (%.1f, %.1f) hit %s instead of %s (covered by overlay)\n",
            phase_label, control_name, cx, cy,
            picked != NULL ? G_OBJECT_TYPE_NAME(picked) : "NULL",
            control_name
        );
        return false;
    }
    if (!gtk_widget_is_ancestor(control, header_bar)) {
        fprintf(stderr, "INSPECTOR E2E FAIL (%s): %s is not inside header_bar\n", phase_label, control_name);
        return false;
    }
    return true;
}

static bool verify_inspector_layout_state(
    BrulionAppState *app,
    int expected_w,
    int expected_h,
    bool compact_mode,
    const char *phase_label
) {
    GtkWidget *win_w = GTK_WIDGET(app->window);
    flush_window_layout(GTK_WINDOW(app->window), expected_w, expected_h);

    if (!adw_overlay_split_view_get_show_sidebar(app->inspector_split)) {
        fprintf(stderr, "INSPECTOR E2E FAIL (%s): inspector_split show_sidebar is FALSE\n", phase_label);
        return false;
    }
    GtkWidget *sidebar = adw_overlay_split_view_get_sidebar(app->inspector_split);
    if (sidebar == NULL || !gtk_widget_get_visible(sidebar) || !gtk_widget_get_mapped(sidebar)) {
        fprintf(stderr, "INSPECTOR E2E FAIL (%s): inspector sidebar widget is missing/unmapped\n", phase_label);
        return false;
    }

    graphene_rect_t header_bounds;
    graphene_rect_t sidebar_bounds;
    if (!gtk_widget_compute_bounds(app->header_bar, win_w, &header_bounds)) {
        fprintf(stderr, "INSPECTOR E2E FAIL (%s): could not compute header_bar bounds\n", phase_label);
        return false;
    }
    if (!gtk_widget_compute_bounds(sidebar, win_w, &sidebar_bounds)) {
        fprintf(stderr, "INSPECTOR E2E FAIL (%s): could not compute inspector sidebar bounds\n", phase_label);
        return false;
    }
    if (header_bounds.size.width <= 0.0f || header_bounds.size.height <= 0.0f) {
        fprintf(
            stderr,
            "INSPECTOR E2E FAIL (%s): invalid header_bar bounds w=%.1f h=%.1f\n",
            phase_label, header_bounds.size.width, header_bounds.size.height
        );
        return false;
    }
    if (sidebar_bounds.size.width < 100.0f || sidebar_bounds.size.height < 100.0f) {
        fprintf(
            stderr,
            "INSPECTOR E2E FAIL (%s): inspector sidebar collapsed or zero-sized w=%.1f h=%.1f\n",
            phase_label, sidebar_bounds.size.width, sidebar_bounds.size.height
        );
        return false;
    }

    float header_bottom = header_bounds.origin.y + header_bounds.size.height;
    if (sidebar_bounds.origin.y < header_bottom - 0.5f
        || graphene_rect_intersection(&header_bounds, &sidebar_bounds, NULL)) {
        fprintf(
            stderr,
            "INSPECTOR E2E FAIL (%s): inspector sidebar (x=%.1f y=%.1f w=%.1f h=%.1f) overlaps header_bar (x=%.1f y=%.1f w=%.1f h=%.1f, bottom=%.1f)\n",
            phase_label,
            sidebar_bounds.origin.x, sidebar_bounds.origin.y, sidebar_bounds.size.width, sidebar_bounds.size.height,
            header_bounds.origin.x, header_bounds.origin.y, header_bounds.size.width, header_bounds.size.height,
            header_bottom
        );
        return false;
    }

    /* Common controls visible at both desktop and phone widths */
    if (!check_header_control_uncovered(win_w, app->header_bar, app->palette_btn, "palette_btn", &header_bounds, &sidebar_bounds, phase_label)
        || !check_header_control_uncovered(win_w, app->header_bar, app->inspector_btn, "inspector_btn", &header_bounds, &sidebar_bounds, phase_label)
        || !check_header_control_uncovered(win_w, app->header_bar, app->save_btn, "save_btn", &header_bounds, &sidebar_bounds, phase_label)) {
        return false;
    }

    if (compact_mode) {
        if (!check_header_control_uncovered(win_w, app->header_bar, app->mobile_menu_btn, "mobile_menu_btn", &header_bounds, &sidebar_bounds, phase_label)) {
            return false;
        }
    } else {
        if (!check_header_control_uncovered(win_w, app->header_bar, app->focus_btn, "focus_btn", &header_bounds, &sidebar_bounds, phase_label)
            || !check_header_control_uncovered(win_w, app->header_bar, app->theme_btn, "theme_btn", &header_bounds, &sidebar_bounds, phase_label)
            || !check_header_control_uncovered(win_w, app->header_bar, app->vim_toggle_btn, "vim_toggle_btn", &header_bounds, &sidebar_bounds, phase_label)) {
            return false;
        }
    }
    return true;
}

static int run_inspector_below_headerbar_e2e(AdwApplication *adw_app) {
    int rc = 0;
    BrulionAppState desktop_app;
    BrulionAppState phone_app;
    brulion_shell_init_state(&desktop_app);
    brulion_shell_init_state(&phone_app);

    char *tmp_root = g_dir_make_tmp("brulion-gtk4-insp-XXXXXX", NULL);
    if (tmp_root == NULL) {
        fprintf(stderr, "INSPECTOR E2E FAIL: failed to create temp dir\n");
        return 1;
    }
    char *xdg_cfg = g_build_filename(tmp_root, "config", NULL);
    char *xdg_data = g_build_filename(tmp_root, "data", NULL);
    char *orig_cfg = g_strdup(g_getenv("XDG_CONFIG_HOME"));
    char *orig_data = g_strdup(g_getenv("XDG_DATA_HOME"));
    char *orig_vault = g_strdup(g_getenv("BRULION_VAULT_PATH"));
    char *orig_mem = g_strdup(g_getenv("BRULION_GTK4_MEMORY_SESSION"));

    g_setenv("XDG_CONFIG_HOME", xdg_cfg, TRUE);
    g_setenv("XDG_DATA_HOME", xdg_data, TRUE);
    g_unsetenv("BRULION_VAULT_PATH");
    g_setenv("BRULION_GTK4_MEMORY_SESSION", "1", TRUE);

    GtkSettings *settings = gtk_settings_get_default();
    gboolean orig_anim = TRUE;
    if (settings != NULL) {
        g_object_get(settings, "gtk-enable-animations", &orig_anim, NULL);
        g_object_set(settings, "gtk-enable-animations", FALSE, NULL);
    }

    int adw_warnings_before = g_adwaita_warning_count;
    g_last_adwaita_warning[0] = '\0';

#define INSP_CHECK(cond, msg)                                                                  \
    do {                                                                                       \
        if (!(cond)) {                                                                         \
            fprintf(stderr, "INSPECTOR E2E FAIL [%s:%d]: %s\n", __FILE__, __LINE__, (msg));    \
            rc = 1;                                                                            \
            goto insp_done;                                                                    \
        }                                                                                      \
    } while (0)

    /* 1. Desktop width (1280x800): Nocny 2, Papier 2, host_banner, and Focus Mode (F11) */
    brulion_shell_build_window(adw_app, &desktop_app);
    gtk_window_set_default_size(GTK_WINDOW(desktop_app.window), 1280, 800);
    gtk_window_present(GTK_WINDOW(desktop_app.window));
    flush_window_layout(GTK_WINDOW(desktop_app.window), 1280, 800);

    INSP_CHECK(desktop_app.ctrl.session_open, "desktop inspector test session failed to open");
    INSP_CHECK(gtk_widget_get_width(GTK_WIDGET(desktop_app.window)) >= 1200,
               "desktop test window did not realize at desktop width");
    INSP_CHECK(!adw_overlay_split_view_get_show_sidebar(desktop_app.inspector_split),
               "inspector must start closed");

    /* Open Inspector via real header button click */
    g_signal_emit_by_name(desktop_app.inspector_btn, "clicked");
    INSP_CHECK(
        verify_inspector_layout_state(&desktop_app, 1280, 800, false, "desktop-1280x800-nocny2"),
        "desktop Nocny 2 inspector overlapped header_bar or covered header actions"
    );

    /* Switch to Papier 2 via real theme button click while Inspector is open */
    g_signal_emit_by_name(desktop_app.theme_btn, "clicked");
    INSP_CHECK(!desktop_app.ctrl.dark_theme && gtk_widget_has_css_class(GTK_WIDGET(desktop_app.window), "papier2"),
               "clicking theme_btn while Inspector is open did not switch to Papier 2");
    INSP_CHECK(
        verify_inspector_layout_state(&desktop_app, 1280, 800, false, "desktop-1280x800-papier2"),
        "desktop Papier 2 inspector overlapped header_bar or covered header actions"
    );
    g_signal_emit_by_name(desktop_app.theme_btn, "clicked");
    INSP_CHECK(desktop_app.ctrl.dark_theme, "clicking theme_btn again did not restore Nocny 2");

    /* Reveal host_banner while Inspector is open, verify layout stays clean, then clear */
    BrulionRpcResult hres;
    uint32_t hst = brulion_gtk_controller_host_call(&desktop_app.ctrl, "github_sync_now", "{}", &hres);
    INSP_CHECK(hst == BRULION_BLOOD_STATUS_RPC_ERROR, "github_sync_now must fail closed");
    brulion_rpc_result_free(&hres);
    brulion_shell_update_host_banner(&desktop_app);
    flush_window_layout(GTK_WINDOW(desktop_app.window), 1280, 800);
    INSP_CHECK(adw_banner_get_revealed(desktop_app.host_banner)
                   && gtk_widget_get_visible(GTK_WIDGET(desktop_app.host_banner))
                   && gtk_widget_get_height(GTK_WIDGET(desktop_app.host_banner)) > 0,
               "host_banner did not reveal cleanly while Inspector is open");
    INSP_CHECK(
        verify_inspector_layout_state(&desktop_app, 1280, 800, false, "desktop-1280x800-host-banner"),
        "desktop inspector with host_banner overlapped header_bar"
    );
    brulion_gtk_controller_clear_host_error(&desktop_app.ctrl);
    brulion_shell_update_host_banner(&desktop_app);
    flush_window_layout(GTK_WINDOW(desktop_app.window), 1280, 800);
    INSP_CHECK(!adw_banner_get_revealed(desktop_app.host_banner)
                   && !gtk_widget_get_visible(GTK_WIDGET(desktop_app.host_banner))
                   && gtk_widget_get_height(GTK_WIDGET(desktop_app.host_banner)) == 0,
               "host_banner did not collapse cleanly while Inspector is open");

    /* Toggle Focus Mode (F11) ON and OFF while Inspector is open */
    g_signal_emit_by_name(desktop_app.focus_btn, "clicked");
    INSP_CHECK(desktop_app.ctrl.focus_mode && !gtk_widget_get_visible(desktop_app.rail_scroll)
                   && !gtk_widget_get_visible(desktop_app.statusbar),
               "Focus Mode ON failed while Inspector is open");
    INSP_CHECK(
        verify_inspector_layout_state(&desktop_app, 1280, 800, false, "desktop-1280x800-focus-on"),
        "desktop Focus Mode ON inspector overlapped header_bar"
    );
    g_signal_emit_by_name(desktop_app.focus_btn, "clicked");
    INSP_CHECK(!desktop_app.ctrl.focus_mode && gtk_widget_get_visible(desktop_app.rail_scroll)
                   && gtk_widget_get_visible(desktop_app.statusbar),
               "Focus Mode OFF failed while Inspector is open");
    INSP_CHECK(
        verify_inspector_layout_state(&desktop_app, 1280, 800, false, "desktop-1280x800-focus-off"),
        "desktop Focus Mode OFF inspector overlapped header_bar"
    );

    /* Close Inspector via header button click */
    g_signal_emit_by_name(desktop_app.inspector_btn, "clicked");
    flush_window_layout(GTK_WINDOW(desktop_app.window), 1280, 800);
    INSP_CHECK(!adw_overlay_split_view_get_show_sidebar(desktop_app.inspector_split),
               "clicking inspector_btn must close desktop Inspector");

    shutdown_session_window(&desktop_app);

    /* 2. Phone width (412x915): compact breakpoint, Nocny 2, Papier 2, Focus Mode (F11) */
    brulion_shell_build_window(adw_app, &phone_app);
    gtk_window_set_default_size(GTK_WINDOW(phone_app.window), 412, 915);
    gtk_window_present(GTK_WINDOW(phone_app.window));
    flush_window_layout(GTK_WINDOW(phone_app.window), 412, 915);

    INSP_CHECK(phone_app.ctrl.session_open, "phone inspector test session failed to open");
    INSP_CHECK(gtk_widget_get_width(GTK_WIDGET(phone_app.window)) <= 450,
               "phone test window did not realize at phone width 412x915");
    INSP_CHECK(gtk_widget_get_visible(phone_app.mobile_menu_btn)
                   && !gtk_widget_get_visible(phone_app.vim_toggle_btn)
                   && adw_navigation_split_view_get_collapsed(phone_app.nav_split),
               "compact 412x915 breakpoint did not activate on phone window");

    g_signal_emit_by_name(phone_app.inspector_btn, "clicked");
    INSP_CHECK(
        verify_inspector_layout_state(&phone_app, 412, 915, true, "phone-412x915-nocny2"),
        "phone Nocny 2 inspector overlapped header_bar or covered header actions"
    );

    /* Papier 2 at phone width */
    brulion_shell_apply_theme(&phone_app, false);
    INSP_CHECK(
        verify_inspector_layout_state(&phone_app, 412, 915, true, "phone-412x915-papier2"),
        "phone Papier 2 inspector overlapped header_bar or covered header actions"
    );
    brulion_shell_apply_theme(&phone_app, true);

    /* Focus Mode ON and OFF at phone width (must not emit Adwaita-WARNING or uncollapse nav_split) */
    brulion_shell_set_focus_mode(&phone_app, true);
    INSP_CHECK(phone_app.ctrl.focus_mode && !gtk_widget_get_visible(phone_app.rail_scroll),
               "phone Focus Mode ON failed");
    INSP_CHECK(
        verify_inspector_layout_state(&phone_app, 412, 915, true, "phone-412x915-focus-on"),
        "phone Focus Mode ON inspector overlapped header_bar"
    );
    brulion_shell_set_focus_mode(&phone_app, false);
    INSP_CHECK(!phone_app.ctrl.focus_mode && gtk_widget_get_visible(phone_app.rail_scroll),
               "phone Focus Mode OFF failed");
    INSP_CHECK(adw_navigation_split_view_get_collapsed(phone_app.nav_split),
               "phone Focus Mode OFF must keep nav_split collapsed under compact breakpoint");
    INSP_CHECK(
        verify_inspector_layout_state(&phone_app, 412, 915, true, "phone-412x915-focus-off"),
        "phone Focus Mode OFF inspector overlapped header_bar"
    );

    /* Close Inspector at phone width */
    g_signal_emit_by_name(phone_app.inspector_btn, "clicked");
    flush_window_layout(GTK_WINDOW(phone_app.window), 412, 915);
    INSP_CHECK(!adw_overlay_split_view_get_show_sidebar(phone_app.inspector_split),
               "clicking inspector_btn must close phone Inspector");

    if (g_adwaita_warning_count != adw_warnings_before) {
        fprintf(
            stderr,
            "INSPECTOR E2E FAIL: emitted %d Adwaita warning(s); last: %s\n",
            g_adwaita_warning_count - adw_warnings_before,
            g_last_adwaita_warning
        );
        rc = 1;
        goto insp_done;
    }

    printf("PASS: test_gtk4_gui_e2e inspector below header_bar (1280x800 + 412x915, Nocny 2 & Papier 2, host_banner, Focus F11, hit-tests, 0 Adwaita warnings)\n");

#undef INSP_CHECK

insp_done:
    if (settings != NULL) {
        g_object_set(settings, "gtk-enable-animations", orig_anim, NULL);
    }
    shutdown_session_window(&desktop_app);
    shutdown_session_window(&phone_app);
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
    remove_dir_recursive(tmp_root);
    g_free(tmp_root);
    return rc;
}

static GtkLabel *find_first_label_recursive(GtkWidget *root) {
    if (root == NULL) {
        return NULL;
    }
    if (GTK_IS_LABEL(root)) {
        return GTK_LABEL(root);
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        GtkLabel *found = find_first_label_recursive(c);
        if (found != NULL) {
            return found;
        }
    }
    return NULL;
}

static void collect_labels_text_recursive(GtkWidget *root, GPtrArray *out) {
    if (root == NULL || out == NULL) {
        return;
    }
    if (GTK_IS_LABEL(root) && !GTK_IS_BUTTON(gtk_widget_get_parent(root))) {
        const char *txt = gtk_label_get_text(GTK_LABEL(root));
        if (txt != NULL && txt[0] != '\0') {
            g_ptr_array_add(out, (gpointer)txt);
        }
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        collect_labels_text_recursive(c, out);
    }
}

static void on_test_window_destroy_mark(GtkWidget *w, gpointer user_data) {
    (void)w;
    bool *destroyed = (bool *)user_data;
    if (destroyed != NULL) {
        *destroyed = true;
    }
}

static bool has_no_raw_json_leak(const char *txt) {
    if (txt == NULL) {
        return false;
    }
    return strstr(txt, "result_json") == NULL
        && strchr(txt, '{') == NULL
        && strchr(txt, '}') == NULL
        && strstr(txt, "NeedsConfirmation") == NULL
        && strstr(txt, "hold:") == NULL;
}

static bool check_locale_surface(
    BrulionAppState *app,
    const char *loc,
    const char *expected_save,
    const char *expected_workspace,
    const char *expected_pages,
    const char *expected_ready,
    const char *expected_android_status,
    const char *expected_inspector_default
) {
    bool ok = true;
    size_t scount = 0u;
    const BrulionSettingsSectionSpec *sspecs = brulion_gtk_settings_sections(&scount);
    if (scount != BRULION_SETTINGS_SECTION_COUNT) {
        fprintf(stderr, "LOCALE E2E [%s]: expected %u settings sections, got %zu\n",
                loc, BRULION_SETTINGS_SECTION_COUNT, scount);
        return false;
    }

    for (size_t i = 0u; i < scount; ++i) {
        const char *exp_lbl = brulion_gtk_settings_label(&sspecs[i], loc);
        const char *exp_desc = brulion_gtk_settings_desc(&sspecs[i], loc);

        GtkListBoxRow *row = gtk_list_box_get_row_at_index(app->settings_nav, (int)i);
        GtkLabel *row_lbl = row != NULL ? find_first_label_recursive(GTK_WIDGET(row)) : NULL;
        const char *got_row = row_lbl != NULL ? gtk_label_get_text(row_lbl) : NULL;
        if (got_row == NULL || strcmp(got_row, exp_lbl) != 0) {
            fprintf(stderr, "LOCALE E2E [%s]: settings sidebar row %zu (%s) = '%s', expected '%s'\n",
                    loc, i, sspecs[i].id, got_row != NULL ? got_row : "(null)", exp_lbl);
            ok = false;
        }

        const char *got_title = app->settings_title_labels[i] != NULL
            ? gtk_label_get_text(app->settings_title_labels[i]) : NULL;
        if (got_title == NULL || strcmp(got_title, exp_lbl) != 0) {
            fprintf(stderr, "LOCALE E2E [%s]: settings title %zu (%s) = '%s', expected '%s'\n",
                    loc, i, sspecs[i].id, got_title != NULL ? got_title : "(null)", exp_lbl);
            ok = false;
        }

        const char *got_desc = app->settings_desc_labels[i] != NULL
            ? gtk_label_get_text(app->settings_desc_labels[i]) : NULL;
        if (got_desc == NULL || strcmp(got_desc, exp_desc) != 0) {
            fprintf(stderr, "LOCALE E2E [%s]: settings desc %zu (%s) = '%s', expected '%s'\n",
                    loc, i, sspecs[i].id, got_desc != NULL ? got_desc : "(null)", exp_desc);
            ok = false;
        }

        const char *exp_status = sspecs[i].android_only ? expected_android_status : expected_ready;
        const char *got_status = app->settings_status_labels[i] != NULL
            ? gtk_label_get_text(app->settings_status_labels[i]) : NULL;
        if (got_status == NULL || strcmp(got_status, exp_status) != 0) {
            fprintf(stderr, "LOCALE E2E [%s]: settings status %zu (%s) = '%s', expected '%s'\n",
                    loc, i, sspecs[i].id, got_status != NULL ? got_status : "(null)", exp_status);
            ok = false;
        }
    }

    const char *got_save = app->save_btn != NULL
        ? gtk_button_get_label(GTK_BUTTON(app->save_btn)) : NULL;
    if (got_save == NULL || strcmp(got_save, expected_save) != 0) {
        fprintf(stderr, "LOCALE E2E [%s]: save_btn label = '%s', expected '%s'\n",
                loc, got_save != NULL ? got_save : "(null)", expected_save);
        ok = false;
    }

    AdwNavigationPage *content_page = adw_navigation_split_view_get_content(app->nav_split);
    const char *got_ws = content_page != NULL ? adw_navigation_page_get_title(content_page) : NULL;
    if (got_ws == NULL || strcmp(got_ws, expected_workspace) != 0) {
        fprintf(stderr, "LOCALE E2E [%s]: Workspace title = '%s', expected '%s'\n",
                loc, got_ws != NULL ? got_ws : "(null)", expected_workspace);
        ok = false;
    }

    AdwNavigationPage *sidebar_page = adw_navigation_split_view_get_sidebar(app->nav_split);
    const char *got_pages = sidebar_page != NULL ? adw_navigation_page_get_title(sidebar_page) : NULL;
    if (got_pages == NULL || strcmp(got_pages, expected_pages) != 0) {
        fprintf(stderr, "LOCALE E2E [%s]: Pages title = '%s', expected '%s'\n",
                loc, got_pages != NULL ? got_pages : "(null)", expected_pages);
        ok = false;
    }

    const char *got_insp = app->inspector_label != NULL ? gtk_label_get_text(app->inspector_label) : NULL;
    if (got_insp != NULL
        && (strcmp(got_insp, "Events & backlinks") == 0
            || strcmp(got_insp, "Zdarzenia i linki zwrotne") == 0
            || strcmp(got_insp, "Ereignisse & Backlinks") == 0
            || strcmp(got_insp, "Events & Backlinks") == 0)
        && strcmp(got_insp, expected_inspector_default) != 0) {
        fprintf(stderr, "LOCALE E2E [%s]: inspector default label = '%s', expected '%s'\n",
                loc, got_insp, expected_inspector_default);
        ok = false;
    }

    if (strcmp(loc, "en") != 0) {
        const char *tip_palette = gtk_widget_get_tooltip_text(app->palette_btn);
        const char *tip_focus = gtk_widget_get_tooltip_text(app->focus_btn);
        const char *tip_theme = gtk_widget_get_tooltip_text(app->theme_btn);
        const char *tip_insp = gtk_widget_get_tooltip_text(app->inspector_btn);
        const char *tip_vim = gtk_widget_get_tooltip_text(app->vim_toggle_btn);
        const char *tip_mobile = gtk_widget_get_tooltip_text(app->mobile_menu_btn);
        if (tip_palette == NULL || strstr(tip_palette, "Command palette") != NULL) {
            fprintf(stderr, "LOCALE E2E [%s]: palette_btn tooltip untranslated: '%s'\n",
                    loc, tip_palette != NULL ? tip_palette : "(null)");
            ok = false;
        }
        if (tip_focus == NULL || strstr(tip_focus, "Focus") != NULL) {
            fprintf(stderr, "LOCALE E2E [%s]: focus_btn tooltip untranslated: '%s'\n",
                    loc, tip_focus != NULL ? tip_focus : "(null)");
            ok = false;
        }
        if (tip_theme == NULL || strstr(tip_theme, "Toggle") != NULL) {
            fprintf(stderr, "LOCALE E2E [%s]: theme_btn tooltip untranslated: '%s'\n",
                    loc, tip_theme != NULL ? tip_theme : "(null)");
            ok = false;
        }
        if (tip_insp == NULL || strstr(tip_insp, "Toggle") != NULL) {
            fprintf(stderr, "LOCALE E2E [%s]: inspector_btn tooltip untranslated: '%s'\n",
                    loc, tip_insp != NULL ? tip_insp : "(null)");
            ok = false;
        }
        if (tip_vim == NULL || strstr(tip_vim, "Toggle") != NULL) {
            fprintf(stderr, "LOCALE E2E [%s]: vim_toggle_btn tooltip untranslated: '%s'\n",
                    loc, tip_vim != NULL ? tip_vim : "(null)");
            ok = false;
        }
        if (tip_mobile == NULL || strstr(tip_mobile, "More actions") != NULL) {
            fprintf(stderr, "LOCALE E2E [%s]: mobile_menu_btn tooltip untranslated: '%s'\n",
                    loc, tip_mobile != NULL ? tip_mobile : "(null)");
            ok = false;
        }
    }

    return ok;
}

static bool check_quit_dialog_localized(
    BrulionAppState *app,
    const char *loc,
    const char *expected_title,
    const char *expected_dirty_name,
    const char *expected_save_btn,
    const char *expected_discard_btn,
    const char *expected_keep_btn,
    GtkButton **out_save,
    GtkButton **out_discard,
    GtkButton **out_keep
) {
    bool ok = true;
    GtkWindow *dlg = app->active_quit_dialog;
    if (dlg == NULL) {
        fprintf(stderr, "QUIT E2E [%s]: active_quit_dialog is NULL\n", loc);
        return false;
    }

    const char *title = gtk_window_get_title(dlg);
    if (title == NULL || strcmp(title, expected_title) != 0) {
        fprintf(stderr, "QUIT E2E [%s]: dialog title = '%s', expected '%s'\n",
                loc, title != NULL ? title : "(null)", expected_title);
        ok = false;
    }

    GPtrArray *labels = g_ptr_array_new();
    collect_labels_text_recursive(GTK_WIDGET(dlg), labels);
    bool found_body = false;
    for (guint i = 0u; i < labels->len; ++i) {
        const char *txt = (const char *)g_ptr_array_index(labels, i);
        if (!has_no_raw_json_leak(txt)) {
            fprintf(stderr, "QUIT E2E [%s]: dialog leaked raw JSON/internal string: '%s'\n", loc, txt);
            ok = false;
        }
        if (expected_dirty_name == NULL || strstr(txt, expected_dirty_name) != NULL) {
            found_body = true;
        }
    }
    if (!found_body) {
        fprintf(stderr, "QUIT E2E [%s]: dialog body did not name dirty file '%s'\n",
                loc, expected_dirty_name != NULL ? expected_dirty_name : "(generic)");
        ok = false;
    }
    g_ptr_array_unref(labels);

    GtkButton *save_b = find_button_by_label(GTK_WIDGET(dlg), expected_save_btn);
    GtkButton *discard_b = find_button_by_label(GTK_WIDGET(dlg), expected_discard_btn);
    GtkButton *keep_b = find_button_by_label(GTK_WIDGET(dlg), expected_keep_btn);
    if (save_b == NULL) {
        fprintf(stderr, "QUIT E2E [%s]: missing localized Save & close button '%s'\n", loc, expected_save_btn);
        ok = false;
    }
    if (discard_b == NULL) {
        fprintf(stderr, "QUIT E2E [%s]: missing localized Discard & close button '%s'\n", loc, expected_discard_btn);
        ok = false;
    }
    if (keep_b == NULL) {
        fprintf(stderr, "QUIT E2E [%s]: missing localized Keep editing button '%s'\n", loc, expected_keep_btn);
        ok = false;
    }
    if (out_save != NULL) { *out_save = save_b; }
    if (out_discard != NULL) { *out_discard = discard_b; }
    if (out_keep != NULL) { *out_keep = keep_b; }
    return ok;
}

static int run_locale_retranslate_and_quit_guard_e2e(AdwApplication *adw_app) {
    int rc = 0;
    char *tmp_root = g_dir_make_tmp("brulion-gtk4-locale-quit-XXXXXX", NULL);
    if (tmp_root == NULL) {
        fprintf(stderr, "LOCALE E2E FAIL: g_dir_make_tmp failed\n");
        return 1;
    }
    char *xdg_cfg = g_build_filename(tmp_root, "config", NULL);
    char *xdg_data = g_build_filename(tmp_root, "data", NULL);
    char *orig_cfg = g_strdup(g_getenv("XDG_CONFIG_HOME"));
    char *orig_data = g_strdup(g_getenv("XDG_DATA_HOME"));
    char *orig_vault = g_strdup(g_getenv("BRULION_VAULT_PATH"));
    char *orig_mem = g_strdup(g_getenv("BRULION_GTK4_MEMORY_SESSION"));

    g_setenv("XDG_CONFIG_HOME", xdg_cfg, TRUE);
    g_setenv("XDG_DATA_HOME", xdg_data, TRUE);
    g_unsetenv("BRULION_VAULT_PATH");
    g_unsetenv("BRULION_GTK4_MEMORY_SESSION");

    BrulionAppState app;
    brulion_shell_init_state(&app);
    bool win_destroyed = false;
    brulion_shell_build_window(adw_app, &app);
    g_signal_connect(app.window, "destroy", G_CALLBACK(on_test_window_destroy_mark), &win_destroyed);
    gtk_window_set_default_size(GTK_WINDOW(app.window), 1280, 800);
    gtk_window_present(GTK_WINDOW(app.window));
    pump_events();

    /* Separate window for Discard & close + Allowed.md / hold: checks */
    BrulionAppState app2;
    brulion_shell_init_state(&app2);
    app2.use_memory_session = true;
    bool win2_destroyed = false;

#define LQ_CHECK(cond, msg)                                                           \
    do {                                                                              \
        if (!(cond)) {                                                                \
            fprintf(stderr, "LOCALE/QUIT E2E FAIL: %s\n", (msg));                     \
            rc = 1;                                                                   \
            goto lq_done;                                                             \
        }                                                                             \
    } while (0)

    LQ_CHECK(app.ctrl.session_open, "live disk session failed to open");

    /* 1. Navigate to Settings and verify PL, DE, and EN retranslation of every sidebar row,
     *    title, description, Ready/Android status card, header control, and inspector default. */
    LQ_CHECK(brulion_shell_navigate(&app, "settings"), "navigate to settings failed");
    pump_events();

    LQ_CHECK(brulion_shell_apply_locale(&app, "pl"), "apply_locale pl failed");
    pump_events();
    if (!check_locale_surface(
            &app,
            "pl",
            "Zapisz",
            "Obszar roboczy",
            "Strony",
            "Gotowe",
            "Platforma: Linux (opcje Androida są niedostępne)",
            "Zdarzenia i linki zwrotne"
        )) {
        fprintf(stderr, "LOCALE/QUIT E2E FAIL: Polish locale retranslation incomplete\n");
        rc = 1;
    }

    LQ_CHECK(brulion_shell_apply_locale(&app, "de"), "apply_locale de failed");
    pump_events();
    if (!check_locale_surface(
            &app,
            "de",
            "Speichern",
            "Arbeitsbereich",
            "Seiten",
            "Bereit",
            "Plattform: Linux (Android-Optionen nicht verfügbar)",
            "Ereignisse & Backlinks"
        )) {
        fprintf(stderr, "LOCALE/QUIT E2E FAIL: German locale retranslation incomplete\n");
        rc = 1;
    }

    LQ_CHECK(brulion_shell_apply_locale(&app, "en"), "apply_locale en failed");
    pump_events();
    if (!check_locale_surface(
            &app,
            "en",
            "Save",
            "Workspace",
            "Pages",
            "Ready",
            "Platform: Linux (Android controls disabled honestly)",
            "Events & backlinks"
        )) {
        fprintf(stderr, "LOCALE/QUIT E2E FAIL: English locale restore incomplete\n");
        rc = 1;
    }

    /* 2. Edit a Polish note (Projekty/Żółć.md), test Quit-guard in PL and DE,
     *    verify Keep editing keeps window open & dirty, and Save & close persists text to vault. */
    const char *polish_path = "Projekty/Żółć.md";
    const char *polish_initial = "# Żółć\n\nStara treść\n";
    const char *polish_edited = "# Żółć\n\nEdytowana treść ąćęłńóśźż\n";

    brulion_shell_new_note(&app, polish_path, polish_initial);
    pump_events();
    LQ_CHECK(strcmp(app.ctrl.active_page_id, polish_path) == 0, "active page must be Projekty/Żółć.md");
    LQ_CHECK(!app.editor_dirty, "new note must start clean");

    gtk_text_buffer_set_text(app.editor_buffer, polish_edited, -1);
    pump_events();
    LQ_CHECK(app.editor_dirty, "editing note must mark editor_dirty = true");

    LQ_CHECK(brulion_shell_apply_locale(&app, "pl"), "switch to pl before quit-guard failed");
    pump_events();
    LQ_CHECK(!brulion_shell_request_close_check(&app), "quit-guard must block close when dirty");
    pump_events();

    GtkButton *save_b = NULL;
    GtkButton *discard_b = NULL;
    GtkButton *keep_b = NULL;
    LQ_CHECK(
        check_quit_dialog_localized(
            &app,
            "pl",
            "Niezapisane zmiany",
            polish_path,
            "Zapisz i zamknij",
            "Odrzuć i zamknij",
            "Wróć do edycji",
            &save_b,
            &discard_b,
            &keep_b
        ),
        "Polish Quit-guard dialog check failed"
    );

    /* Keep editing must dismiss dialog and keep window open & dirty */
    g_signal_emit_by_name(keep_b, "clicked");
    pump_events();
    LQ_CHECK(app.active_quit_dialog == NULL, "Keep editing must close Quit-guard dialog");
    LQ_CHECK(!win_destroyed, "Keep editing must keep main window open");
    LQ_CHECK(app.editor_dirty, "Keep editing must preserve editor_dirty");

    /* Re-open Quit-guard, verify live switch to DE retranslates dialog */
    LQ_CHECK(!brulion_shell_request_close_check(&app), "quit-guard must still block close after Keep editing");
    pump_events();
    LQ_CHECK(brulion_shell_apply_locale(&app, "de"), "switch to de while quit-guard open failed");
    pump_events();
    LQ_CHECK(
        check_quit_dialog_localized(
            &app,
            "de",
            "Ungespeicherte Änderungen",
            polish_path,
            "Speichern & schließen",
            "Verwerfen & schließen",
            "Weiterbearbeiten",
            &save_b,
            &discard_b,
            &keep_b
        ),
        "German Quit-guard dialog check failed"
    );

    /* If save cannot proceed (e.g. app locked while dirty), Save & close must stay open
     * honestly and display a localized error without discarding changes. */
    app.app_locked = true;
    g_signal_emit_by_name(save_b, "clicked");
    pump_events();
    app.app_locked = false;
    LQ_CHECK(app.active_quit_dialog != NULL && !win_destroyed && app.editor_dirty,
             "Save & close must stay open and keep editor_dirty when save fails");
    {
        GPtrArray *err_labels = g_ptr_array_new();
        collect_labels_text_recursive(GTK_WIDGET(app.active_quit_dialog), err_labels);
        bool saw_de_err = false;
        for (guint i = 0u; i < err_labels->len; ++i) {
            const char *txt = (const char *)g_ptr_array_index(err_labels, i);
            LQ_CHECK(has_no_raw_json_leak(txt), "Quit-guard save-failure message leaked raw JSON");
            if (strstr(txt, "konnten nicht gespeichert werden") != NULL) {
                saw_de_err = true;
            }
        }
        g_ptr_array_unref(err_labels);
        LQ_CHECK(saw_de_err, "Quit-guard save-failure message was not localized in German");
    }

    /* Save & close must genuinely persist edited Polish text and close cleanly */
    g_signal_emit_by_name(save_b, "clicked");
    pump_events();
    LQ_CHECK(!app.editor_dirty, "Save & close must clear editor_dirty");
    LQ_CHECK(app.active_quit_dialog == NULL, "Save & close must dismiss Quit-guard dialog");
    LQ_CHECK(win_destroyed, "Save & close must close the main window");

    BrulionRpcResult read_res;
    uint32_t rst = brulion_gtk_controller_page_read(&app.ctrl, polish_path, &read_res);
    bool persisted = (rst == BRULION_BLOOD_STATUS_OK
                      && read_res.json != NULL
                      && strstr(read_res.json, "Edytowana treść ąćęłńóśźż") != NULL);
    brulion_rpc_result_free(&read_res);
    LQ_CHECK(persisted, "Save & close did not persist edited Polish text to the vault");

    BrulionRpcResult close_after;
    LQ_CHECK(
        brulion_gtk_controller_window_request_close(&app.ctrl, "main", false, &close_after)
            == BRULION_BLOOD_STATUS_OK
            && close_after.json != NULL
            && strstr(close_after.json, "\\\"Allowed\\\"") != NULL,
        "window_request_close must report Allowed after Save & close"
    );
    brulion_rpc_result_free(&close_after);

    /* 3. Secondary window: dirty note named Allowed.md must still block close,
     *    hold: sentinel without dirty_path must not leak, and Discard & close must close cleanly. */
    brulion_shell_build_window(adw_app, &app2);
    g_signal_connect(app2.window, "destroy", G_CALLBACK(on_test_window_destroy_mark), &win2_destroyed);
    gtk_window_present(GTK_WINDOW(app2.window));
    pump_events();

    BrulionRpcResult hres;
    LQ_CHECK(
        brulion_gtk_controller_window_hold(&app2.ctrl, "main", "unsaved_note", "", &hres)
            == BRULION_BLOOD_STATUS_OK,
        "hold sentinel window_hold failed"
    );
    brulion_rpc_result_free(&hres);
    LQ_CHECK(brulion_shell_apply_locale(&app2, "pl"), "app2 apply_locale pl failed");
    LQ_CHECK(!brulion_shell_request_close_check(&app2), "hold sentinel must block close");
    pump_events();
    LQ_CHECK(
        check_quit_dialog_localized(
            &app2,
            "pl",
            "Niezapisane zmiany",
            NULL,
            "Zapisz i zamknij",
            "Odrzuć i zamknij",
            "Wróć do edycji",
            &save_b,
            &discard_b,
            &keep_b
        ),
        "generic hold sentinel Quit-guard dialog leaked internal string"
    );
    g_signal_emit_by_name(keep_b, "clicked");
    pump_events();
    LQ_CHECK(
        brulion_gtk_controller_window_release(&app2.ctrl, "main", &hres) == BRULION_BLOOD_STATUS_OK,
        "window_release failed"
    );
    brulion_rpc_result_free(&hres);

    /* Note literally named Allowed.md must NOT trigger false-positive Allowed bypass */
    brulion_shell_new_note(&app2, "Allowed.md", "# Allowed\nInitial\n");
    pump_events();
    gtk_text_buffer_set_text(app2.editor_buffer, "# Allowed\nEdited\n", -1);
    pump_events();
    LQ_CHECK(app2.editor_dirty, "Allowed.md must be dirty");
    LQ_CHECK(!brulion_shell_request_close_check(&app2),
             "dirty note named Allowed.md must NOT bypass Quit-guard");
    pump_events();
    LQ_CHECK(
        check_quit_dialog_localized(
            &app2,
            "pl",
            "Niezapisane zmiany",
            "Allowed.md",
            "Zapisz i zamknij",
            "Odrzuć i zamknij",
            "Wróć do edycji",
            &save_b,
            &discard_b,
            &keep_b
        ),
        "Allowed.md Quit-guard dialog check failed"
    );
    g_signal_emit_by_name(discard_b, "clicked");
    pump_events();
    LQ_CHECK(!app2.editor_dirty, "Discard & close must clear editor_dirty");
    LQ_CHECK(win2_destroyed, "Discard & close must close the window");

    printf("PASS: test_gtk4_gui_e2e locale retranslation (EN/PL/DE, 20 settings rows + header + Ready) & Quit-guard (Save & close, Discard & close, Keep editing, Allowed.md, no raw JSON)\n");

#undef LQ_CHECK

lq_done:
    if (win_destroyed) {
        app.window = NULL;
    }
    if (win2_destroyed) {
        app2.window = NULL;
    }
    shutdown_session_window(&app);
    shutdown_session_window(&app2);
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
    remove_dir_recursive(tmp_root);
    g_free(tmp_root);
    return rc;
}

static GtkImage *find_first_image(GtkWidget *root) {
    if (root == NULL) {
        return NULL;
    }
    if (GTK_IS_IMAGE(root)) {
        return GTK_IMAGE(root);
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        GtkImage *found = find_first_image(c);
        if (found != NULL) {
            return found;
        }
    }
    return NULL;
}

static bool icon_list_contains(GPtrArray *list, const char *name) {
    if (list == NULL || name == NULL) {
        return false;
    }
    for (guint i = 0u; i < list->len; ++i) {
        const char *item = (const char *)g_ptr_array_index(list, i);
        if (item != NULL && strcmp(item, name) == 0) {
            return true;
        }
    }
    return false;
}

static void icon_list_add_unique(GPtrArray *list, const char *name) {
    if (list == NULL || name == NULL || name[0] == '\0') {
        return;
    }
    if (!icon_list_contains(list, name)) {
        g_ptr_array_add(list, g_strdup(name));
    }
}

static bool resource_paths_contain(const char *const *paths, const char *needle) {
    if (paths == NULL || needle == NULL) {
        return false;
    }
    for (size_t i = 0u; paths[i] != NULL; ++i) {
        if (strcmp(paths[i], needle) == 0) {
            return true;
        }
    }
    return false;
}

static int verify_icon_snapshot_color(
    GtkIconPaintable *paintable,
    const char *theme_label,
    const char *icon_name,
    const char *color_label,
    const GdkRGBA *fg
) {
    if (!GTK_IS_SYMBOLIC_PAINTABLE(paintable)) {
        return 0;
    }
    /* GTK 4.14's gtk_icon_paintable_snapshot_symbolic() indexes colors[0..3]
     * unconditionally (FOREGROUND, ERROR, WARNING, SUCCESS), so always supply
     * all 4 symbolic palette entries. */
    const GdkRGBA palette[4] = {*fg, *fg, *fg, *fg};
    GtkSnapshot *snap = gtk_snapshot_new();
    gtk_symbolic_paintable_snapshot_symbolic(
        GTK_SYMBOLIC_PAINTABLE(paintable),
        GDK_SNAPSHOT(snap),
        16.0,
        16.0,
        palette,
        4u
    );
    GskRenderNode *node = gtk_snapshot_free_to_node(snap);
    if (node == NULL) {
        fprintf(
            stderr,
            "ICON E2E FAIL [%s] '%s' (%s): snapshot produced NULL GskRenderNode\n",
            theme_label,
            icon_name,
            color_label
        );
        return 1;
    }
    graphene_rect_t bounds;
    gsk_render_node_get_bounds(node, &bounds);
    gsk_render_node_unref(node);
    if (bounds.size.width <= 0.0f || bounds.size.height <= 0.0f) {
        fprintf(
            stderr,
            "ICON E2E FAIL [%s] '%s' (%s): snapshot bounds empty (%.1fx%.1f)\n",
            theme_label,
            icon_name,
            color_label,
            bounds.size.width,
            bounds.size.height
        );
        return 1;
    }
    return 0;
}

static int verify_icon_in_theme_at_size(
    GtkIconTheme *theme,
    const char *theme_label,
    const char *icon_name,
    int size,
    int scale,
    bool require_bundled_resource,
    const char *expected_bundled_prefix
) {
    static const GdkRGBA kNocnyFg = {0.929f, 0.929f, 0.941f, 1.0f};
    static const GdkRGBA kPapierFg = {0.122f, 0.141f, 0.188f, 1.0f};
    int failures = 0;

    if (!gtk_icon_theme_has_icon(theme, icon_name)) {
        fprintf(
            stderr,
            "ICON E2E FAIL [%s %d@%dx]: gtk_icon_theme_has_icon('%s') == FALSE\n",
            theme_label,
            size,
            scale,
            icon_name
        );
        failures++;
        if (require_bundled_resource) {
            return failures;
        }
    }

    GtkIconPaintable *p = gtk_icon_theme_lookup_icon(
        theme,
        icon_name,
        NULL,
        size,
        scale,
        GTK_TEXT_DIR_LTR,
        GTK_ICON_LOOKUP_FORCE_SYMBOLIC
    );
    if (p == NULL) {
        fprintf(
            stderr,
            "ICON E2E FAIL [%s %d@%dx]: gtk_icon_theme_lookup_icon('%s') returned NULL\n",
            theme_label,
            size,
            scale,
            icon_name
        );
        return failures + 1;
    }

    G_GNUC_BEGIN_IGNORE_DEPRECATIONS
    const char *resolved = gtk_icon_paintable_get_icon_name(p);
    gboolean is_sym = gtk_icon_paintable_is_symbolic(p);
    G_GNUC_END_IGNORE_DEPRECATIONS

    if (resolved == NULL || strcmp(resolved, "image-missing") == 0) {
        fprintf(
            stderr,
            "ICON E2E FAIL [%s %d@%dx]: '%s' resolved to '%s'\n",
            theme_label,
            size,
            scale,
            icon_name,
            resolved != NULL ? resolved : "(null)"
        );
        failures++;
    }
    if (!is_sym) {
        fprintf(
            stderr,
            "ICON E2E FAIL [%s %d@%dx]: '%s' is not marked symbolic\n",
            theme_label,
            size,
            scale,
            icon_name
        );
        failures++;
    }

    GFile *f = gtk_icon_paintable_get_file(p);
    if (f != NULL) {
        char *uri = g_file_get_uri(f);
        if (uri == NULL || strstr(uri, "image-missing") != NULL) {
            fprintf(
                stderr,
                "ICON E2E FAIL [%s %d@%dx]: '%s' file URI invalid or missing: '%s'\n",
                theme_label,
                size,
                scale,
                icon_name,
                uri != NULL ? uri : "(null)"
            );
            failures++;
        } else if (require_bundled_resource
                   && expected_bundled_prefix != NULL
                   && !g_str_has_prefix(uri, expected_bundled_prefix)) {
            fprintf(
                stderr,
                "ICON E2E FAIL [%s %d@%dx]: '%s' resolved outside expected bundled GResource prefix '%s': '%s'\n",
                theme_label,
                size,
                scale,
                icon_name,
                expected_bundled_prefix,
                uri
            );
            failures++;
        }
        g_free(uri);
        g_object_unref(f);
    } else if (require_bundled_resource) {
        fprintf(
            stderr,
            "ICON E2E FAIL [%s %d@%dx]: '%s' returned NULL GFile (expected bundled GResource)\n",
            theme_label,
            size,
            scale,
            icon_name
        );
        failures++;
    }

    int iw = gdk_paintable_get_intrinsic_width(GDK_PAINTABLE(p));
    int ih = gdk_paintable_get_intrinsic_height(GDK_PAINTABLE(p));
    if (iw <= 0 || ih <= 0) {
        fprintf(
            stderr,
            "ICON E2E FAIL [%s %d@%dx]: '%s' has non-positive intrinsic size %dx%d\n",
            theme_label,
            size,
            scale,
            icon_name,
            iw,
            ih
        );
        failures++;
    }

    failures += verify_icon_snapshot_color(p, theme_label, icon_name, "nocny2", &kNocnyFg);
    failures += verify_icon_snapshot_color(p, theme_label, icon_name, "papier2", &kPapierFg);

    g_object_unref(p);
    return failures;
}

static int verify_icon_in_theme(
    GtkIconTheme *theme,
    const char *theme_label,
    const char *icon_name,
    bool require_bundled_resource
) {
    return verify_icon_in_theme_at_size(
        theme,
        theme_label,
        icon_name,
        16,
        1,
        require_bundled_resource,
        require_bundled_resource
            ? "resource:///io/github/januszbit/brulion/icons/16x16/actions/"
            : NULL
    );
}

static int verify_bundled_gresource_assets(GPtrArray *icons) {
    static const char *const kRelPatterns[3] = {
        "/io/github/januszbit/brulion/icons/16x16/actions/%s.symbolic.png",
        "/io/github/januszbit/brulion/icons/16x16@2/actions/%s.symbolic.png",
        "/io/github/januszbit/brulion/icons/scalable/actions/%s.svg",
    };
    int failures = 0;

    for (guint i = 0u; i < icons->len; ++i) {
        const char *name = (const char *)g_ptr_array_index(icons, i);
        for (size_t j = 0u; j < 3u; ++j) {
            char *res_path = g_strdup_printf(kRelPatterns[j], name);
            gsize rsize = 0u;
            guint32 rflags = 0u;
            if (!g_resources_get_info(res_path, G_RESOURCE_LOOKUP_FLAGS_NONE, &rsize, &rflags, NULL)
                || rsize == 0u) {
                fprintf(
                    stderr,
                    "ICON E2E FAIL [gresource]: missing or empty bundled resource '%s'\n",
                    res_path
                );
                failures++;
            }
            g_free(res_path);
        }
    }

    gsize lock48_size = 0u;
    guint32 lock48_flags = 0u;
    static const char *const kLock48 =
        "/io/github/januszbit/brulion/icons/48x48/actions/channel-secure-symbolic.symbolic.png";
    if (!g_resources_get_info(kLock48, G_RESOURCE_LOOKUP_FLAGS_NONE, &lock48_size, &lock48_flags, NULL)
        || lock48_size == 0u) {
        fprintf(stderr, "ICON E2E FAIL [gresource]: missing or empty bundled resource '%s'\n", kLock48);
        failures++;
    }
    return failures;
}

static int verify_live_widget_icon_renders(
    GtkWidget *parent,
    GtkWidget *child,
    const char *label,
    const char *expected_icon_name
) {
    if (parent == NULL || child == NULL) {
        fprintf(stderr, "ICON E2E FAIL [widget %s]: NULL parent or child\n", label);
        return 1;
    }
    GtkImage *img = find_first_image(child);
    if (img == NULL) {
        fprintf(stderr, "ICON E2E FAIL [widget %s]: no GtkImage descendant found\n", label);
        return 1;
    }
    const char *actual = gtk_image_get_icon_name(img);
    if (actual == NULL || strcmp(actual, expected_icon_name) != 0) {
        fprintf(
            stderr,
            "ICON E2E FAIL [widget %s]: GtkImage icon_name='%s' expected '%s'\n",
            label,
            actual != NULL ? actual : "(null)",
            expected_icon_name
        );
        return 1;
    }
    GtkSnapshot *snap = gtk_snapshot_new();
    gtk_widget_snapshot_child(parent, child, snap);
    GskRenderNode *node = gtk_snapshot_free_to_node(snap);
    if (node == NULL) {
        fprintf(
            stderr,
            "ICON E2E FAIL [widget %s]: gtk_widget_snapshot_child('%s') produced NULL render node\n",
            label,
            expected_icon_name
        );
        return 1;
    }
    graphene_rect_t bounds;
    gsk_render_node_get_bounds(node, &bounds);
    gsk_render_node_unref(node);
    if (bounds.size.width <= 0.0f || bounds.size.height <= 0.0f) {
        fprintf(
            stderr,
            "ICON E2E FAIL [widget %s]: snapshot bounds empty (%.1fx%.1f) for '%s'\n",
            label,
            bounds.size.width,
            bounds.size.height,
            expected_icon_name
        );
        return 1;
    }
    return 0;
}

static int verify_icons_for_theme_config(
    const char *theme_label,
    GtkIconTheme *theme,
    GPtrArray *icons,
    bool require_bundled_resource
) {
    int failures = 0;
    for (guint i = 0u; i < icons->len; ++i) {
        const char *name = (const char *)g_ptr_array_index(icons, i);
        failures += verify_icon_in_theme(theme, theme_label, name, require_bundled_resource);
    }
    return failures;
}

static int run_symbolic_icons_e2e(BrulionAppState *app) {
    static const char *const kBundledResourcePath = "/io/github/januszbit/brulion/icons";
    int failures = 0;
    GPtrArray *icons = g_ptr_array_new_with_free_func(g_free);

    /* 1. All 21 destination specs and live rail buttons */
    size_t dcount = 0u;
    const BrulionDestinationSpec *dspecs = brulion_gtk_destinations(&dcount);
    for (size_t i = 0u; i < dcount; ++i) {
        icon_list_add_unique(icons, dspecs[i].icon_name);
        if (app->rail_buttons[i] == NULL || !GTK_IS_BUTTON(app->rail_buttons[i])) {
            fprintf(stderr, "ICON E2E FAIL: rail_buttons[%zu] (%s) missing\n", i, dspecs[i].id);
            failures++;
        } else {
            const char *live = gtk_button_get_icon_name(GTK_BUTTON(app->rail_buttons[i]));
            if (live == NULL || strcmp(live, dspecs[i].icon_name) != 0) {
                fprintf(
                    stderr,
                    "ICON E2E FAIL: rail_buttons[%zu] (%s) icon='%s' expected '%s'\n",
                    i,
                    dspecs[i].id,
                    live != NULL ? live : "(null)",
                    dspecs[i].icon_name
                );
                failures++;
            }
            icon_list_add_unique(icons, live);
        }
    }

    /* 2. All 6 auxiliary view specs and live rail aux buttons */
    size_t acount = 0u;
    const BrulionAuxViewSpec *aspecs = brulion_gtk_aux_views(&acount);
    for (size_t i = 0u; i < acount; ++i) {
        icon_list_add_unique(icons, aspecs[i].icon_name);
        if (app->aux_buttons[i] == NULL || !GTK_IS_BUTTON(app->aux_buttons[i])) {
            fprintf(stderr, "ICON E2E FAIL: aux_buttons[%zu] (%s) missing\n", i, aspecs[i].id);
            failures++;
        } else {
            const char *live = gtk_button_get_icon_name(GTK_BUTTON(app->aux_buttons[i]));
            if (live == NULL || strcmp(live, aspecs[i].icon_name) != 0) {
                fprintf(
                    stderr,
                    "ICON E2E FAIL: aux_buttons[%zu] (%s) icon='%s' expected '%s'\n",
                    i,
                    aspecs[i].id,
                    live != NULL ? live : "(null)",
                    aspecs[i].icon_name
                );
                failures++;
            }
            icon_list_add_unique(icons, live);
        }
    }

    /* 3. All 20 settings section specs and live settings row GtkImage widgets */
    size_t scount = 0u;
    const BrulionSettingsSectionSpec *sspecs = brulion_gtk_settings_sections(&scount);
    for (size_t i = 0u; i < scount; ++i) {
        icon_list_add_unique(icons, sspecs[i].icon_name);
        GtkImage *row_img = app->settings_rows[i] != NULL
            ? find_first_image(GTK_WIDGET(app->settings_rows[i]))
            : NULL;
        if (row_img == NULL) {
            fprintf(stderr, "ICON E2E FAIL: settings_rows[%zu] (%s) missing GtkImage\n", i, sspecs[i].id);
            failures++;
        } else {
            const char *live = gtk_image_get_icon_name(row_img);
            if (live == NULL || strcmp(live, sspecs[i].icon_name) != 0) {
                fprintf(
                    stderr,
                    "ICON E2E FAIL: settings_rows[%zu] (%s) icon='%s' expected '%s'\n",
                    i,
                    sspecs[i].id,
                    live != NULL ? live : "(null)",
                    sspecs[i].icon_name
                );
                failures++;
            }
            icon_list_add_unique(icons, live);
        }
    }

    /* 4. All live header/toolbar buttons and lock-cover icon */
    const char *palette_ico = app->palette_btn != NULL ? gtk_button_get_icon_name(GTK_BUTTON(app->palette_btn)) : NULL;
    const char *theme_ico = app->theme_btn != NULL ? gtk_button_get_icon_name(GTK_BUTTON(app->theme_btn)) : NULL;
    const char *focus_ico = app->focus_btn != NULL ? gtk_button_get_icon_name(GTK_BUTTON(app->focus_btn)) : NULL;
    const char *insp_ico = app->inspector_btn != NULL ? gtk_button_get_icon_name(GTK_BUTTON(app->inspector_btn)) : NULL;
    const char *menu_ico = app->mobile_menu_btn != NULL ? gtk_menu_button_get_icon_name(GTK_MENU_BUTTON(app->mobile_menu_btn)) : NULL;
    GtkImage *lock_img = app->lock_cover != NULL ? find_first_image(app->lock_cover) : NULL;
    const char *lock_ico = lock_img != NULL ? gtk_image_get_icon_name(lock_img) : NULL;

    const char *chrome_icons[6] = {palette_ico, theme_ico, focus_ico, insp_ico, menu_ico, lock_ico};
    const char *chrome_labels[6] = {"palette_btn", "theme_btn", "focus_btn", "inspector_btn", "mobile_menu_btn", "lock_cover"};
    for (size_t i = 0u; i < 6u; ++i) {
        if (chrome_icons[i] == NULL || chrome_icons[i][0] == '\0') {
            fprintf(stderr, "ICON E2E FAIL: %s has no icon name\n", chrome_labels[i]);
            failures++;
        } else {
            icon_list_add_unique(icons, chrome_icons[i]);
        }
    }

    if (icons->len < 47u) {
        fprintf(stderr, "ICON E2E FAIL: expected at least 47 unique icons, collected %u\n", icons->len);
        failures++;
    }

    GdkDisplay *display = gdk_display_get_default();
    GtkIconTheme *display_theme = display != NULL ? gtk_icon_theme_get_for_display(display) : NULL;
    if (display_theme == NULL) {
        fprintf(stderr, "ICON E2E FAIL: gtk_icon_theme_get_for_display returned NULL\n");
        g_ptr_array_unref(icons);
        return 1;
    }

    char **res_paths = gtk_icon_theme_get_resource_path(display_theme);
    char **search_paths = gtk_icon_theme_get_search_path(display_theme);
    if (!resource_paths_contain((const char *const *)res_paths, kBundledResourcePath)) {
        fprintf(
            stderr,
            "ICON E2E FAIL: display GtkIconTheme missing bundled resource path '%s'\n",
            kBundledResourcePath
        );
        failures++;
    }

    /* Verify all 47 icons have 16x16, 16x16@2 .symbolic.png + scalable .svg in GResource */
    failures += verify_bundled_gresource_assets(icons);

    /* Check live display theme plus dedicated Adwaita, breeze, hicolor, and isolated bundled-only themes */
    failures += verify_icons_for_theme_config("display-default", display_theme, icons, false);

    static const char *const kThemeNames[3] = {"Adwaita", "breeze", "hicolor"};
    for (size_t i = 0u; i < 3u; ++i) {
        GtkIconTheme *t = gtk_icon_theme_new();
        gtk_icon_theme_set_search_path(t, (const char *const *)search_paths);
        gtk_icon_theme_set_resource_path(t, (const char *const *)res_paths);
        gtk_icon_theme_set_theme_name(t, kThemeNames[i]);
        failures += verify_icons_for_theme_config(kThemeNames[i], t, icons, false);
        g_object_unref(t);
    }

    GtkIconTheme *isolated = gtk_icon_theme_new();
    const char *const empty_search[1] = {NULL};
    const char *const bundled_res[2] = {kBundledResourcePath, NULL};
    gtk_icon_theme_set_search_path(isolated, empty_search);
    gtk_icon_theme_set_theme_name(isolated, "hicolor");
    gtk_icon_theme_set_resource_path(isolated, bundled_res);
    failures += verify_icons_for_theme_config("bundled-gresource-only", isolated, icons, true);
    for (guint i = 0u; i < icons->len; ++i) {
        const char *name = (const char *)g_ptr_array_index(icons, i);
        failures += verify_icon_in_theme_at_size(
            isolated,
            "bundled-gresource-only",
            name,
            16,
            2,
            true,
            "resource:///io/github/januszbit/brulion/icons/16x16@2/actions/"
        );
        failures += verify_icon_in_theme_at_size(
            isolated,
            "bundled-gresource-only",
            name,
            24,
            1,
            true,
            "resource:///io/github/januszbit/brulion/icons/"
        );
    }
    failures += verify_icon_in_theme_at_size(
        isolated,
        "bundled-gresource-only",
        "channel-secure-symbolic",
        48,
        1,
        true,
        "resource:///io/github/januszbit/brulion/icons/48x48/actions/"
    );
    g_object_unref(isolated);

    /* Verify real GTK4 widgets resolve and render bundled symbolic icons cleanly */
    if (dcount > 0u && app->rail_box != NULL && app->rail_buttons[0] != NULL) {
        failures += verify_live_widget_icon_renders(
            app->rail_box,
            app->rail_buttons[0],
            "rail_buttons[0]",
            dspecs[0].icon_name
        );
    }
    if (app->theme_btn != NULL && gtk_widget_get_parent(app->theme_btn) != NULL) {
        failures += verify_live_widget_icon_renders(
            gtk_widget_get_parent(app->theme_btn),
            app->theme_btn,
            "theme_btn",
            "weather-clear-night-symbolic"
        );
    }
    {
        GtkWidget *probe_win = gtk_window_new();
        gtk_window_set_default_size(GTK_WINDOW(probe_win), 80, 80);
        GtkWidget *probe_btn = gtk_button_new_from_icon_name("x-office-calendar-symbolic");
        gtk_window_set_child(GTK_WINDOW(probe_win), probe_btn);
        gtk_window_present(GTK_WINDOW(probe_win));
        pump_events();
        failures += verify_live_widget_icon_renders(
            probe_win,
            probe_btn,
            "probe_calendar_btn",
            "x-office-calendar-symbolic"
        );
        gtk_window_destroy(GTK_WINDOW(probe_win));
        pump_events();
    }

    g_strfreev(search_paths);
    g_strfreev(res_paths);

    if (failures == 0) {
        printf(
            "PASS: test_gtk4_gui_e2e symbolic icons (%u unique icons across display-default, Adwaita, breeze, hicolor, and bundled-gresource-only [16@1x, 16@2x, 24@1x, 48@1x]; live widgets + Nocny 2 & Papier 2 snapshots)\n",
            icons->len
        );
    } else {
        fprintf(
            stderr,
            "ICON E2E FAIL: %d total failure(s) across %u unique icons\n",
            failures,
            icons->len
        );
    }

    g_ptr_array_unref(icons);
    return failures == 0 ? 0 : 1;
}

static int run_tasks_add_and_large_note_e2e(AdwApplication *adw_app) {
    int rc = 0;
    char *tmp_root = g_dir_make_tmp("brulion-gtk4-tasks-large-XXXXXX", NULL);
    if (tmp_root == NULL) {
        fprintf(stderr, "TASKS/LARGE E2E FAIL: g_dir_make_tmp failed\n");
        return 1;
    }

    char *orig_cfg = g_strdup(g_getenv("XDG_CONFIG_HOME"));
    char *orig_data = g_strdup(g_getenv("XDG_DATA_HOME"));
    char *orig_vault = g_strdup(g_getenv("BRULION_VAULT_PATH"));
    char *orig_mem = g_strdup(g_getenv("BRULION_GTK4_MEMORY_SESSION"));

    char *xdg_cfg = g_build_filename(tmp_root, "config", NULL);
    char *xdg_data = g_build_filename(tmp_root, "data", NULL);
    char *vault_dir = g_build_filename(xdg_data, "brulion", "vault", NULL);
    char *welcome_disk = g_build_filename(vault_dir, "Welcome.md", NULL);

    g_setenv("XDG_CONFIG_HOME", xdg_cfg, TRUE);
    g_setenv("XDG_DATA_HOME", xdg_data, TRUE);
    g_unsetenv("BRULION_VAULT_PATH");
    g_unsetenv("BRULION_GTK4_MEMORY_SESSION");

    BrulionAppState tl;
    brulion_shell_init_state(&tl);
    tl.seed_vault_on_activate = false;

    GDateTime *now_local = g_date_time_new_now_local();
    char today_iso[16];
    (void)snprintf(
        today_iso,
        sizeof(today_iso),
        "%04d-%02d-%02d",
        g_date_time_get_year(now_local),
        g_date_time_get_month(now_local),
        g_date_time_get_day_of_month(now_local)
    );
    g_date_time_unref(now_local);

    char today_journal_rel[48];
    (void)snprintf(today_journal_rel, sizeof(today_journal_rel), "journals/%s.md", today_iso);
    char *today_journal_disk = g_build_filename(vault_dir, "journals", NULL);
    char *today_journal_file = g_strdup_printf("%s/%s.md", today_journal_disk, today_iso);
    char *override_journal_file = g_strdup_printf("%s/2026-12-30.md", today_journal_disk);
    char *plan_disk = g_build_filename(vault_dir, "Projekty", "Plan żółć.md", NULL);
    char *large16_disk = g_build_filename(vault_dir, "Projekty", "Długa żółć.md", NULL);
    char *large72_disk = g_build_filename(vault_dir, "Projekty", "Wielka 72KB żółć.md", NULL);

    GString *note16 = NULL;
    GString *note16_edited = NULL;
    GString *note72 = NULL;
    GString *note72_edited = NULL;
    char *disk_text = NULL;
    char *ed_text = NULL;

#define TL_CHECK(cond, msg)                                                                   \
    do {                                                                                      \
        if (!(cond)) {                                                                        \
            fprintf(stderr, "TASKS/LARGE E2E FAIL [%s:%d]: %s\n", __FILE__, __LINE__, (msg)); \
            rc = 1;                                                                           \
            goto tl_done;                                                                     \
        }                                                                                     \
    } while (0)

    brulion_shell_build_window(adw_app, &tl);
    gtk_window_present(GTK_WINDOW(tl.window));
    pump_events();

    TL_CHECK(tl.ctrl.session_open && tl.ctrl.is_disk_session, "tl session must open on disk");
    TL_CHECK(tl.ctrl.active_page_id[0] == '\0', "empty unseeded vault must have empty active_page_id");
    TL_CHECK(!g_file_test(welcome_disk, G_FILE_TEST_EXISTS), "unseeded vault must not contain Welcome.md");

    /* Part A1: tasks.add with NO active note open must fall back to today's journal, never Welcome.md */
    TL_CHECK(brulion_shell_navigate(&tl, "tasks"), "navigate to tasks failed");
    pump_events();
    GtkWidget *tasks_page = gtk_stack_get_child_by_name(tl.view_stack, "tasks");
    GtkButton *add_task_btn = find_button_by_label(tasks_page, "Add task");
    TL_CHECK(add_task_btn != NULL, "Tasks Add task button not found");

    const char *task_today = "Zadanie żółć ąćęłńóśźż \"cytat\" \\ koniec";
    gtk_editable_set_text(GTK_EDITABLE(tl.task_add_entry), task_today);
    g_signal_emit_by_name(add_task_btn, "clicked");
    pump_events();

    TL_CHECK(
        !g_file_test(welcome_disk, G_FILE_TEST_EXISTS),
        "tasks.add without active note must NEVER create Welcome.md"
    );
    TL_CHECK(
        g_file_test(today_journal_file, G_FILE_TEST_IS_REGULAR),
        "tasks.add without active note must create/append today's journal journals/YYYY-MM-DD.md"
    );
    TL_CHECK(
        g_file_get_contents(today_journal_file, &disk_text, NULL, NULL)
            && strstr(disk_text, task_today) != NULL,
        "today's journal file missing newly added Polish task with quotes/backslash"
    );
    g_free(disk_text);
    disk_text = NULL;

    TL_CHECK(
        count_page_rows_matching(tl.page_list, today_journal_rel, NULL) == 1,
        "sidebar page_list must refresh to show newly created today's journal"
    );
    TL_CHECK(
        count_page_rows_matching(tl.page_list, "Welcome.md", NULL) == 0,
        "sidebar page_list must not contain Welcome.md"
    );
    TL_CHECK(
        widget_tree_contains_text(GTK_WIDGET(tl.tasks_list), task_today),
        "tasks_list must display newly added Polish task"
    );

    /* Part A2: tasks.add with NO active note + date override must use override journal, not hardcoded date */
    TL_CHECK(
        brulion_gtk_controller_set_today_iso_override(&tl.ctrl, "2026-12-30"),
        "setting today_iso_override to 2026-12-30 failed"
    );
    const char *task_override = "Zadanie sylwestrowe ĄĆĘŁŃÓŚŹŻ \"plan\" \\ 2026";
    gtk_editable_set_text(GTK_EDITABLE(tl.task_add_entry), task_override);
    g_signal_emit_by_name(add_task_btn, "clicked");
    pump_events();
    TL_CHECK(
        brulion_gtk_controller_set_today_iso_override(&tl.ctrl, NULL),
        "clearing today_iso_override failed"
    );
    TL_CHECK(
        !g_file_test(welcome_disk, G_FILE_TEST_EXISTS),
        "tasks.add with override must NEVER create Welcome.md"
    );
    TL_CHECK(
        g_file_test(override_journal_file, G_FILE_TEST_IS_REGULAR)
            && g_file_get_contents(override_journal_file, &disk_text, NULL, NULL)
            && strstr(disk_text, task_override) != NULL,
        "tasks.add with today override must target journals/2026-12-30.md"
    );
    g_free(disk_text);
    disk_text = NULL;

    /* Part A3: tasks.add with active note Projekty/Plan żółć.md open must target active note */
    brulion_shell_new_note(&tl, "Projekty/Plan żółć.md", "# Plan żółć\nWstęp notatki.\n");
    pump_events();
    TL_CHECK(
        strcmp(tl.ctrl.active_page_id, "Projekty/Plan żółć.md") == 0,
        "active_page_id must be Projekty/Plan żółć.md"
    );
    TL_CHECK(brulion_shell_navigate(&tl, "tasks"), "navigate to tasks with active note failed");
    pump_events();

    const char *task_active = "Zadanie aktywne żółć ąćęłńóśźż \"alfa\" \\ beta";
    gtk_editable_set_text(GTK_EDITABLE(tl.task_add_entry), task_active);
    g_signal_emit_by_name(add_task_btn, "clicked");
    pump_events();

    TL_CHECK(
        !g_file_test(welcome_disk, G_FILE_TEST_EXISTS),
        "tasks.add with active note must NEVER create Welcome.md"
    );
    TL_CHECK(
        g_file_get_contents(plan_disk, &disk_text, NULL, NULL)
            && strstr(disk_text, task_active) != NULL,
        "active note Projekty/Plan żółć.md on disk missing added Polish task"
    );
    g_free(disk_text);
    disk_text = NULL;

    /* Clean active editor buffer must stay in sync so saving does not clobber the added task */
    ed_text = read_editor_text(tl.editor_buffer);
    TL_CHECK(
        ed_text != NULL && strstr(ed_text, task_active) != NULL && !tl.editor_dirty,
        "clean editor_buffer must refresh with task added to active note"
    );
    g_free(ed_text);
    ed_text = NULL;

    /* Part A4: JSON-escaped quotes, backslashes, and newlines via tasks.add RPC */
    {
        const char *nl_task = "Zadanie wieloliniowe żółć \"q\" \\ linia1\nlinia2";
        char *esc_page = brulion_gtk_json_escape("Projekty/Plan żółć.md");
        char *esc_text = brulion_gtk_json_escape(nl_task);
        TL_CHECK(esc_page != NULL && esc_text != NULL, "brulion_gtk_json_escape failed");
        TL_CHECK(strstr(esc_text, "\\n") != NULL && strstr(esc_text, "\\\"") != NULL && strstr(esc_text, "\\\\") != NULL,
                 "brulion_gtk_json_escape must escape newline, quote, and backslash");
        size_t pcap = strlen(esc_page) + strlen(esc_text) + 64u;
        char *payload = (char *)malloc(pcap);
        TL_CHECK(payload != NULL, "malloc failed");
        (void)snprintf(payload, pcap, "{\"pageId\":\"%s\",\"text\":\"%s\"}", esc_page, esc_text);
        BrulionRpcResult tres;
        uint32_t tst = brulion_gtk_controller_rpc(&tl.ctrl, "tasks.add", payload, &tres);
        free(payload);
        free(esc_page);
        free(esc_text);
        TL_CHECK(tst == BRULION_BLOOD_STATUS_OK && !tres.is_rpc_error, "tasks.add RPC with escaped newline failed");
        brulion_rpc_result_free(&tres);
        TL_CHECK(!g_file_test(welcome_disk, G_FILE_TEST_EXISTS), "Welcome.md must never exist after escaped tasks.add");
    }

    /* Part B1: > 16 KB Polish UTF-8 note loaded via on_tree_row_activated & saved back intact */
    note16 = g_string_new("# START_MARKER_ŻÓŁĆ_16KB\n\n");
    for (int i = 0; i < 200; ++i) {
        if (i == 100) {
            g_string_append(note16, "## MIDDLE_MARKER_8192_ŻÓŁĆ \"cytat\" \\ środek\n");
        }
        g_string_append_printf(
            note16,
            "- Wiersz %03d: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ \"cytat_%03d\" \\ ścieżka\\plik_%03d.md — tekst kontrolny\n",
            i,
            i,
            i
        );
    }
    g_string_append(note16, "\nTAIL_MARKER_16KB_ŻÓŁĆ \"koniec\" \\ 😀\n");
    TL_CHECK(note16->len > 16000u, "test fixture note16 must exceed 16 KB");

    {
        BrulionRpcResult cres;
        uint32_t cst = brulion_gtk_controller_page_create(&tl.ctrl, "Projekty/Długa żółć.md", note16->str, &cres);
        brulion_rpc_result_free(&cres);
        TL_CHECK(cst == BRULION_BLOOD_STATUS_OK, "page.create failed for 16 KB note");
    }
    brulion_shell_refresh_tree(&tl);
    pump_events();

    /* Open small note first so editor_buffer holds different content before row-activated */
    TL_CHECK(brulion_shell_open_page(&tl, "Projekty/Plan żółć.md"), "opening small note before large test failed");
    pump_events();

    GtkListBoxRow *row16 = NULL;
    TL_CHECK(
        count_page_rows_matching(tl.page_list, "Projekty/Długa żółć.md", &row16) == 1 && row16 != NULL,
        "16 KB note row missing in page_list"
    );
    g_signal_emit_by_name(tl.page_list, "row-activated", row16);
    pump_events();

    TL_CHECK(
        strcmp(tl.ctrl.active_page_id, "Projekty/Długa żółć.md") == 0,
        "activating 16 KB note row must set active_page_id"
    );
    TL_CHECK(!tl.editor_dirty, "freshly loaded 16 KB note must not be dirty");

    ed_text = read_editor_text(tl.editor_buffer);
    TL_CHECK(
        ed_text != NULL
            && strlen(ed_text) == note16->len
            && strcmp(ed_text, note16->str) == 0
            && strstr(ed_text, "START_MARKER_ŻÓŁĆ_16KB") != NULL
            && strstr(ed_text, "MIDDLE_MARKER_8192_ŻÓŁĆ") != NULL
            && strstr(ed_text, "TAIL_MARKER_16KB_ŻÓŁĆ") != NULL,
        "16 KB Polish note was truncated or corrupted when opened via on_tree_row_activated"
    );
    g_free(ed_text);
    ed_text = NULL;

    /* Edit and save 16 KB note back to disk; assert 100% byte preservation on disk & reload */
    note16_edited = g_string_new_len(note16->str, (gssize)note16->len);
    g_string_append(note16_edited, "SAVED_TAIL_16KB_ĄĆĘŁŃÓŚŹŻ \"zapis\" \\ koniec\n");
    gtk_text_buffer_set_text(tl.editor_buffer, note16_edited->str, -1);
    pump_events();
    TL_CHECK(tl.editor_dirty, "editing 16 KB note must set editor_dirty");
    brulion_shell_save_active_note(&tl);
    pump_events();
    TL_CHECK(!tl.editor_dirty, "saving 16 KB note must clear editor_dirty");

    {
        gsize disk_len = 0u;
        TL_CHECK(
            g_file_get_contents(large16_disk, &disk_text, &disk_len, NULL)
                && disk_len == note16_edited->len
                && memcmp(disk_text, note16_edited->str, disk_len) == 0,
            "saved 16 KB note on disk does not match edited content byte-for-byte"
        );
        g_free(disk_text);
        disk_text = NULL;
    }

    /* Switch away and re-activate via row-activated to prove round-trip reload */
    TL_CHECK(brulion_shell_open_page(&tl, "Projekty/Plan żółć.md"), "switch away from 16 KB note failed");
    pump_events();
    g_signal_emit_by_name(tl.page_list, "row-activated", row16);
    pump_events();
    ed_text = read_editor_text(tl.editor_buffer);
    TL_CHECK(
        ed_text != NULL
            && strlen(ed_text) == note16_edited->len
            && strcmp(ed_text, note16_edited->str) == 0,
        "reloading saved 16 KB note via row-activated truncated or altered content"
    );
    g_free(ed_text);
    ed_text = NULL;

    /* Part B2: > 64 KB (72 KB) Polish UTF-8 note exercises two-phase BUFFER_TOO_SMALL RPC growth */
    note72 = g_string_new("# START_MARKER_72KB_ŻÓŁĆ\n\n");
    for (int i = 0; i < 820; ++i) {
        if (i == 720) {
            g_string_append(note72, "## PAST_64KB_MARKER_ŻÓŁĆ \"quote\" \\ backslash\n");
        }
        g_string_append_printf(
            note72,
            "- Linia %04d: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ \"w_%04d\" \\ katalog\\plik_%04d.md — dane testowe 72KB\n",
            i,
            i,
            i
        );
    }
    g_string_append(note72, "\nTAIL_MARKER_72KB_ŻÓŁĆ \"koniec72\" \\ 😀\n");
    TL_CHECK(note72->len > 72000u, "test fixture note72 must exceed 72 KB (> 64 KiB initial RPC cap)");

    {
        BrulionRpcResult cres;
        uint32_t cst = brulion_gtk_controller_page_create(&tl.ctrl, "Projekty/Wielka 72KB żółć.md", note72->str, &cres);
        brulion_rpc_result_free(&cres);
        TL_CHECK(cst == BRULION_BLOOD_STATUS_OK, "page.create failed for 72 KB note");
    }
    brulion_shell_refresh_tree(&tl);
    pump_events();

    TL_CHECK(brulion_shell_open_page(&tl, "Projekty/Plan żółć.md"), "switch before 72 KB load failed");
    pump_events();

    GtkListBoxRow *row72 = NULL;
    TL_CHECK(
        count_page_rows_matching(tl.page_list, "Projekty/Wielka 72KB żółć.md", &row72) == 1 && row72 != NULL,
        "72 KB note row missing in page_list"
    );
    g_signal_emit_by_name(tl.page_list, "row-activated", row72);
    pump_events();

    ed_text = read_editor_text(tl.editor_buffer);
    TL_CHECK(
        ed_text != NULL
            && strlen(ed_text) == note72->len
            && strcmp(ed_text, note72->str) == 0
            && strstr(ed_text, "PAST_64KB_MARKER_ŻÓŁĆ") != NULL
            && strstr(ed_text, "TAIL_MARKER_72KB_ŻÓŁĆ") != NULL,
        "72 KB Polish note was truncated or corrupted when opened via on_tree_row_activated"
    );
    g_free(ed_text);
    ed_text = NULL;

    note72_edited = g_string_new_len(note72->str, (gssize)note72->len);
    g_string_append(note72_edited, "SAVED_TAIL_72KB_ŻÓŁĆ \"ok\" \\ end\n");
    gtk_text_buffer_set_text(tl.editor_buffer, note72_edited->str, -1);
    pump_events();
    brulion_shell_save_active_note(&tl);
    pump_events();
    TL_CHECK(!tl.editor_dirty, "saving 72 KB note must clear editor_dirty");

    {
        gsize disk_len = 0u;
        TL_CHECK(
            g_file_get_contents(large72_disk, &disk_text, &disk_len, NULL)
                && disk_len == note72_edited->len
                && memcmp(disk_text, note72_edited->str, disk_len) == 0,
            "saved 72 KB note on disk does not match edited content byte-for-byte"
        );
        g_free(disk_text);
        disk_text = NULL;
    }

    printf(
        "PASS: test_gtk4_gui_e2e tasks.add + large notes (no Welcome.md fallback, active/today journal targeting, %zu B & %zu B round-trip)\n",
        note16_edited->len,
        note72_edited->len
    );

#undef TL_CHECK
tl_done:
    shutdown_session_window(&tl);
    g_free(disk_text);
    g_free(ed_text);
    if (note16 != NULL) { g_string_free(note16, TRUE); }
    if (note16_edited != NULL) { g_string_free(note16_edited, TRUE); }
    if (note72 != NULL) { g_string_free(note72, TRUE); }
    if (note72_edited != NULL) { g_string_free(note72_edited, TRUE); }
    g_free(today_journal_disk);
    g_free(today_journal_file);
    g_free(override_journal_file);
    g_free(plan_disk);
    g_free(large16_disk);
    g_free(large72_disk);
    g_free(welcome_disk);
    g_free(vault_dir);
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
    remove_dir_recursive(tmp_root);
    g_free(tmp_root);
    return rc;
}

static void on_e2e_activate(GtkApplication *gtk_app, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;

    if (run_disk_persistence_e2e(ADW_APPLICATION(gtk_app)) != 0
        || run_interactive_views_e2e(ADW_APPLICATION(gtk_app)) != 0
        || run_system_date_journal_and_calendar_e2e(ADW_APPLICATION(gtk_app)) != 0
        || run_tasks_add_and_large_note_e2e(ADW_APPLICATION(gtk_app)) != 0
        || run_host_banner_tcb_e2e(ADW_APPLICATION(gtk_app)) != 0
        || run_inspector_below_headerbar_e2e(ADW_APPLICATION(gtk_app)) != 0
        || run_locale_retranslate_and_quit_guard_e2e(ADW_APPLICATION(gtk_app)) != 0) {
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

    /* 0. Verify all 47 symbolic icons resolve cleanly across Adwaita, breeze, hicolor & bundled GResource */
    E2E_CHECK(run_symbolic_icons_e2e(app) == 0, "symbolic icons verification failed");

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
    E2E_CHECK(run_command_palette_e2e(ADW_APPLICATION(gtk_app), app) == 0, "command palette E2E failed");

    /* 7b. Scan & QR (ScanView) bounded dialog & visual QR rendering */
    E2E_CHECK(run_scan_qr_e2e(app) == 0, "ScanView QR E2E failed");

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
    g_log_set_writer_func(brulion_e2e_log_writer, NULL, NULL);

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

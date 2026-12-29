/*
 * Brulion Linux GTK4 — Wave 1 Interactive Workflows E2E Suite
 *
 * Covers:
 *   1. Interactive Flashcards (flip/reveal, FSRS rating persisted to disk, queue count,
 *      honest backend error surfacing without dropping card)
 *   2. Interactive Habits (today + 7-day history toggle persisted to disk, streak update,
 *      invalid date honest error)
 *   3. Interactive Gym (validation, decimal-comma weight, kg/lb unit, Polish UTF-8 set logging
 *      & plan start persisted to disk)
 *   4. Editable Bases Table (auto-load, filter, sort, add row, inline edit cell, delete/undo row,
 *      bases.saveCells & bases.save conflict detection preserving dirty state)
 *   5. Host-Wired PDF Render (honest fail-closed when host executor missing, PNG magic validation,
 *      corrupt/non-PNG rejection, valid 1x1 PNG texture display, App Lock clears rendered image,
 *      vault-jail traversal refusal, FNV-1a hash parity)
 *   6. AT-SPI accessibility audit (zero unlabelled interactive widgets across all 5 views)
 *      + EN/PL/DE localization + phone-width (412x915) resize sanity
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

#define W1CHECK(cond, msg)                                                                   \
    do {                                                                                     \
        if (!(cond)) {                                                                       \
            fprintf(stderr, "WAVE1 E2E FAIL [%s:%d]: %s\n", __FILE__, __LINE__, (msg));      \
            g_rc = 1;                                                                        \
            goto done;                                                                       \
        }                                                                                    \
    } while (0)

static void pump_events(void) {
    GMainContext *ctx = g_main_context_default();
    for (int i = 0; i < 24 && g_main_context_pending(ctx); ++i) {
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

static bool widget_has_a11y_label(GtkWidget *w) {
    if (w == NULL || !GTK_IS_ACCESSIBLE(w)) {
        return false;
    }
    return gtk_test_accessible_has_property(GTK_ACCESSIBLE(w), GTK_ACCESSIBLE_PROPERTY_LABEL);
}

static void audit_interactive_a11y(GtkWidget *root, const char *view_name, int *out_missing) {
    if (root == NULL) {
        return;
    }
    /* Skip GtkDropDown / GtkSearchEntry internal private child buttons that inherit from composite control */
    bool is_composite = GTK_IS_DROP_DOWN(root) || GTK_IS_SEARCH_ENTRY(root) || GTK_IS_EXPANDER(root);
    bool is_interactive = GTK_IS_BUTTON(root)
        || GTK_IS_CHECK_BUTTON(root)
        || GTK_IS_TOGGLE_BUTTON(root)
        || GTK_IS_ENTRY(root)
        || GTK_IS_SEARCH_ENTRY(root)
        || GTK_IS_DROP_DOWN(root);

    if (is_interactive && !widget_has_a11y_label(root)) {
        fprintf(stderr, "WAVE1 A11Y MISSING LABEL in view '%s': type=%s name=%s\n",
                view_name,
                G_OBJECT_TYPE_NAME(root),
                gtk_widget_get_name(root));
        (*out_missing)++;
    }
    if (is_composite) {
        return;
    }
    for (GtkWidget *child = gtk_widget_get_first_child(root);
         child != NULL;
         child = gtk_widget_get_next_sibling(child)) {
        audit_interactive_a11y(child, view_name, out_missing);
    }
}

static GtkWidget *find_first_check_button(GtkWidget *root) {
    if (root == NULL) {
        return NULL;
    }
    if (GTK_IS_CHECK_BUTTON(root)) {
        return root;
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        GtkWidget *hit = find_first_check_button(c);
        if (hit != NULL) {
            return hit;
        }
    }
    return NULL;
}

static GtkWidget *find_first_toggle_button(GtkWidget *root) {
    if (root == NULL) {
        return NULL;
    }
    if (GTK_IS_TOGGLE_BUTTON(root) && !GTK_IS_CHECK_BUTTON(root)) {
        return root;
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        GtkWidget *hit = find_first_toggle_button(c);
        if (hit != NULL) {
            return hit;
        }
    }
    return NULL;
}

static GtkWidget *find_entry_with_text(GtkWidget *root, const char *needle) {
    if (root == NULL || needle == NULL) {
        return NULL;
    }
    if (GTK_IS_ENTRY(root)) {
        const char *t = gtk_editable_get_text(GTK_EDITABLE(root));
        if (t != NULL && strcmp(t, needle) == 0) {
            return root;
        }
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        GtkWidget *hit = find_entry_with_text(c, needle);
        if (hit != NULL) {
            return hit;
        }
    }
    return NULL;
}

static GtkWidget *find_button_with_prefix(GtkWidget *root, const char *prefix) {
    if (root == NULL || prefix == NULL) {
        return NULL;
    }
    if (GTK_IS_BUTTON(root)) {
        const char *lbl = gtk_button_get_label(GTK_BUTTON(root));
        if (lbl != NULL && g_str_has_prefix(lbl, prefix)) {
            return root;
        }
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        GtkWidget *hit = find_button_with_prefix(c, prefix);
        if (hit != NULL) {
            return hit;
        }
    }
    return NULL;
}

static char *read_disk_file(const char *path) {
    gchar *contents = NULL;
    gsize len = 0u;
    if (!g_file_get_contents(path, &contents, &len, NULL)) {
        return NULL;
    }
    return contents;
}

int main(void) {
    gtk_init();
    adw_init();

    char tmpl[] = "/tmp/brulion-wave1-XXXXXX";
    char *tmp_root = mkdtemp(tmpl);
    if (tmp_root == NULL) {
        fprintf(stderr, "WAVE1 E2E FAIL: mkdtemp failed\n");
        return 1;
    }
    char *cfg_dir = g_build_filename(tmp_root, "cfg", NULL);
    char *data_dir = g_build_filename(tmp_root, "data", NULL);
    char *vault_dir = g_build_filename(tmp_root, "vault", NULL);
    char *att_dir = g_build_filename(vault_dir, "attachments", NULL);
    char *jrn_dir = g_build_filename(vault_dir, "journals", NULL);
    (void)g_mkdir_with_parents(cfg_dir, 0700);
    (void)g_mkdir_with_parents(data_dir, 0700);
    (void)g_mkdir_with_parents(att_dir, 0700);
    (void)g_mkdir_with_parents(jrn_dir, 0700);

    BrulionAppState state;
    BrulionAppState *app = &state;
    brulion_shell_init_state(app);
    app->use_memory_session = false;
    app->seed_vault_on_activate = false;
    (void)brulion_gtk_controller_set_today_iso_override(&app->ctrl, "2026-12-29");

    AdwApplication *adw_app = adw_application_new("io.github.januszbit.brulion.wave1test", G_APPLICATION_NON_UNIQUE);
    g_application_register(G_APPLICATION(adw_app), NULL, NULL);
    brulion_shell_build_window(adw_app, app);
    W1CHECK(app->window != NULL, "GTK4 window failed to build");
    gtk_window_set_default_size(GTK_WINDOW(app->window), 1280, 800);
    gtk_window_present(GTK_WINDOW(app->window));
    pump_events();

    W1CHECK(
        brulion_gtk_controller_open_disk(&app->ctrl, cfg_dir, data_dir) == BRULION_BLOOD_STATUS_OK,
        "failed to open disk Blood session"
    );
    BrulionRpcResult vres;
    char err_buf[256];
    err_buf[0] = '\0';
    W1CHECK(
        brulion_shell_open_or_create_disk_vault(app, vault_dir, true, &vres, err_buf, sizeof(err_buf)),
        "failed to create/open disk vault"
    );
    brulion_rpc_result_free(&vres);

    /* Seed Polish UTF-8 notes, flashcards, Base YAML, and PDF file */
    {
        BrulionRpcResult r;
        const char *fc_note =
            "# Fiszki #flashcards\n"
            "Stolica Polski?:: Warszawa — ąćęłńóśźż\n"
            "2 + 2?:: Cztery\n";
        W1CHECK(
            brulion_gtk_controller_page_create(&app->ctrl, "Fiszki.md", fc_note, &r) == BRULION_BLOOD_STATUS_OK
                && !r.is_rpc_error,
            "failed to create Fiszki.md"
        );
        brulion_rpc_result_free(&r);

        const char *alfa_md = "---\nstatus: todo\nowner: Ania\n---\n# Alfa\n";
        W1CHECK(
            brulion_gtk_controller_page_create(&app->ctrl, "Projekty/Alfa.md", alfa_md, &r) == BRULION_BLOOD_STATUS_OK
                && !r.is_rpc_error,
            "failed to create Projekty/Alfa.md"
        );
        brulion_rpc_result_free(&r);

        const char *beta_md = "---\nstatus: done\nowner: Żaneta\n---\n# Beta\n";
        W1CHECK(
            brulion_gtk_controller_page_create(&app->ctrl, "Projekty/Beta.md", beta_md, &r) == BRULION_BLOOD_STATUS_OK
                && !r.is_rpc_error,
            "failed to create Projekty/Beta.md"
        );
        brulion_rpc_result_free(&r);

        const char *base_yaml =
            "filters:\n"
            "  and:\n"
            "    - file.inFolder(\"Projekty\")\n"
            "views:\n"
            "  - type: table\n"
            "    name: All\n"
            "    order:\n"
            "      - file.name\n"
            "      - status\n"
            "      - owner\n";
        char *base_path = g_build_filename(vault_dir, "Projekty.base", NULL);
        W1CHECK(g_file_set_contents(base_path, base_yaml, -1, NULL), "failed to write Projekty.base");
        g_free(base_path);

        /* Minimal PDF header file inside attachments/ */
        const char *mini_pdf = "%PDF-1.4\n1 0 obj << /Type /Catalog >> endobj\n%%EOF\n";
        char *pdf_path = g_build_filename(att_dir, "sample.pdf", NULL);
        W1CHECK(g_file_set_contents(pdf_path, mini_pdf, -1, NULL), "failed to write sample.pdf");
        g_free(pdf_path);
    }

    /* =========================================================================
     * 1. Interactive Flashcards (flip, FSRS review persistence, honest error)
     * ========================================================================= */
    W1CHECK(brulion_shell_navigate(app, "flashcards"), "navigate to flashcards failed");
    pump_events();
    W1CHECK(app->flashcard_count == 2u, "expected 2 due flashcards loaded");
    W1CHECK(gtk_widget_get_visible(app->flashcards_review_card), "flashcards review card must be visible");
    W1CHECK(!gtk_widget_get_visible(GTK_WIDGET(app->flashcards_answer_label)), "answer must be hidden before flip");
    W1CHECK(!gtk_widget_get_visible(app->flashcards_rating_box), "rating box must be hidden before flip");

    g_signal_emit_by_name(app->flashcards_flip_btn, "clicked");
    pump_events();
    W1CHECK(app->flashcard_revealed, "flip button must reveal active flashcard");
    W1CHECK(gtk_widget_get_visible(GTK_WIDGET(app->flashcards_answer_label)), "answer label must be visible after flip");
    W1CHECK(gtk_widget_get_visible(app->flashcards_rating_box), "rating buttons must be visible after flip");

    /* Honest error surfacing on invalid card ID: must NOT drop card or clear error */
    {
        char *saved_id = app->flashcard_items[0].id;
        app->flashcard_items[0].id = g_strdup("nonexistent-card-id-xyz");
        g_signal_emit_by_name(app->flashcards_rate_btns[0], "clicked");
        pump_events();
        W1CHECK(gtk_widget_get_visible(GTK_WIDGET(app->flashcards_error_label)),
                "flashcards.review failure must surface error banner honestly");
        W1CHECK(app->flashcard_count == 2u, "failed flashcards.review must not decrement queue");
        g_free(app->flashcard_items[0].id);
        app->flashcard_items[0].id = saved_id;
    }

    /* Valid Good rating (grade 3): New -> Learning (still due today, persists <!--SR:) */
    g_signal_emit_by_name(app->flashcards_rate_btns[2], "clicked");
    pump_events();
    W1CHECK(!app->flashcard_revealed, "after rating Good, card must reset to unrevealed");
    W1CHECK(!gtk_widget_get_visible(GTK_WIDGET(app->flashcards_error_label)),
            "successful Good rating must clear flashcards error label");
    {
        char *fc_disk_path = g_build_filename(vault_dir, "Fiszki.md", NULL);
        char *fc_disk = read_disk_file(fc_disk_path);
        g_free(fc_disk_path);
        W1CHECK(fc_disk != NULL && strstr(fc_disk, "<!--SR:") != NULL,
                "flashcards.review must persist <!--SR: scheduling state to disk");
        W1CHECK(strstr(fc_disk, "ąćęłńóśźż") != NULL,
                "flashcards.review must preserve Polish UTF-8 diacritics on disk");
        g_free(fc_disk);
    }

    /* Flip again and rate Easy (grade 4): graduates to Review with future due date -> queue 2->1 */
    g_signal_emit_by_name(app->flashcards_flip_btn, "clicked");
    pump_events();
    g_signal_emit_by_name(app->flashcards_rate_btns[3], "clicked");
    pump_events();
    W1CHECK(app->flashcard_count == 1u, "after rating Easy, due flashcard queue must drop from 2 to 1");
    W1CHECK(!app->flashcard_revealed, "after rating Easy, next card must start unrevealed");

    /* =========================================================================
     * 2. Interactive Habits (today + 7-day history toggle persisted to disk)
     * ========================================================================= */
    W1CHECK(brulion_shell_navigate(app, "habits"), "navigate to habits failed");
    pump_events();
    gtk_editable_set_text(GTK_EDITABLE(app->habit_add_entry), "Czytanie książek");
    g_signal_emit_by_name(app->habit_add_btn, "clicked");
    pump_events();

    GtkWidget *habit_cb = find_first_check_button(GTK_WIDGET(app->habits_list));
    W1CHECK(habit_cb != NULL, "habits list must render clickable GtkCheckButton");
    W1CHECK(!gtk_check_button_get_active(GTK_CHECK_BUTTON(habit_cb)), "new habit must start unchecked today");
    gtk_check_button_set_active(GTK_CHECK_BUTTON(habit_cb), TRUE);
    pump_events();

    {
        char *jpath = g_build_filename(jrn_dir, "2026-12-29.md", NULL);
        char *jbody = read_disk_file(jpath);
        g_free(jpath);
        W1CHECK(jbody != NULL && strstr(jbody, "- [x] Czytanie książek") != NULL,
                "toggling habit today checkbox must persist '- [x] Czytanie książek' to today's journal");
        g_free(jbody);
    }

    GtkWidget *hist_tb = find_first_toggle_button(GTK_WIDGET(app->habits_list));
    W1CHECK(hist_tb != NULL, "habits list must render clickable 7-day history toggle buttons");
    gtk_toggle_button_set_active(GTK_TOGGLE_BUTTON(hist_tb), TRUE);
    pump_events();
    {
        /* First button in 7-day window ending 2026-12-29 is 2026-12-23 */
        char *hpath = g_build_filename(jrn_dir, "2026-12-23.md", NULL);
        char *hbody = read_disk_file(hpath);
        g_free(hpath);
        W1CHECK(hbody != NULL && strstr(hbody, "- [x] Czytanie książek") != NULL,
                "toggling 7-day history button must persist habit check to that historical journal file");
        g_free(hbody);
    }

    /* Invalid date shows honest error */
    gtk_editable_set_text(GTK_EDITABLE(app->habit_date_entry), "invalid-date");
    brulion_views_refresh_notes_dest(app, "habits");
    pump_events();
    W1CHECK(gtk_widget_get_visible(GTK_WIDGET(app->habits_error_label)),
            "invalid habit date must show honest error label");
    gtk_editable_set_text(GTK_EDITABLE(app->habit_date_entry), "");
    brulion_views_refresh_notes_dest(app, "habits");
    pump_events();

    /* =========================================================================
     * 3. Interactive Gym (validation, decimal comma, kg/lb, Polish UTF-8, plan)
     * ========================================================================= */
    W1CHECK(brulion_shell_navigate(app, "gym"), "navigate to gym failed");
    pump_events();

    /* Reject empty exercise honestly */
    gtk_editable_set_text(GTK_EDITABLE(app->gym_exercise_entry), "");
    g_signal_emit_by_name(app->gym_log_set_btn, "clicked");
    pump_events();
    W1CHECK(gtk_widget_get_visible(GTK_WIDGET(app->gym_error_label)),
            "empty exercise must show validation error");

    /* Reject negative weight honestly */
    gtk_editable_set_text(GTK_EDITABLE(app->gym_exercise_entry), "Przysiad");
    gtk_editable_set_text(GTK_EDITABLE(app->gym_weight_entry), "-10");
    g_signal_emit_by_name(app->gym_log_set_btn, "clicked");
    pump_events();
    W1CHECK(gtk_widget_get_visible(GTK_WIDGET(app->gym_error_label)),
            "negative weight must show validation error");

    /* Log set with Polish UTF-8 & decimal comma (82,5 kg) */
    gtk_editable_set_text(GTK_EDITABLE(app->gym_exercise_entry), "Wyciskanie ławka — ąćęłńóśźż");
    gtk_editable_set_text(GTK_EDITABLE(app->gym_weight_entry), "82,5");
    gtk_editable_set_text(GTK_EDITABLE(app->gym_reps_entry), "6");
    gtk_editable_set_text(GTK_EDITABLE(app->gym_sets_entry), "3");
    gtk_drop_down_set_selected(app->gym_unit_combo, 0u);
    g_signal_emit_by_name(app->gym_log_set_btn, "clicked");
    pump_events();
    W1CHECK(!gtk_widget_get_visible(GTK_WIDGET(app->gym_error_label)),
            "valid Polish decimal-comma set must succeed without error");

    /* Start workout plan with Polish UTF-8 name & exercises */
    gtk_editable_set_text(GTK_EDITABLE(app->gym_plan_entry), "Góra A — żółć");
    gtk_editable_set_text(GTK_EDITABLE(app->gym_plan_exercises_entry), "Przysiad, Martwy ciąg");
    g_signal_emit_by_name(app->gym_start_plan_btn, "clicked");
    pump_events();
    W1CHECK(!gtk_widget_get_visible(GTK_WIDGET(app->gym_error_label)),
            "gym.startPlan with Polish UTF-8 must succeed without error");

    {
        char *jpath = g_build_filename(jrn_dir, "2026-12-29.md", NULL);
        char *jbody = read_disk_file(jpath);
        g_free(jpath);
        W1CHECK(jbody != NULL && strstr(jbody, "Wyciskanie ławka — ąćęłńóśźż") != NULL,
                "gym.logSet must preserve Polish UTF-8 exercise name on disk");
        W1CHECK(strstr(jbody, "82.5") != NULL,
                "gym.logSet must parse decimal comma '82,5' to 82.5 kg");
        W1CHECK(strstr(jbody, "## Trening: Góra A — żółć #siłownia") != NULL,
                "gym.startPlan must write Polish workout plan heading to disk");
        W1CHECK(strstr(jbody, "[[Przysiad]]") != NULL && strstr(jbody, "[[Martwy ciąg]]") != NULL,
                "gym.startPlan must write custom exercises to disk");
        g_free(jbody);
    }

    /* =========================================================================
     * 4. Editable Bases Table (filter, sort, add, edit, save, conflict, delete)
     * ========================================================================= */
    W1CHECK(brulion_shell_navigate(app, "bases"), "navigate to bases failed");
    pump_events();
    W1CHECK(strcmp(app->bases_active_path, "Projekty.base") == 0,
            "Bases view must auto-load Projekty.base");
    W1CHECK(app->bases_row_count == 2u, "Projekty.base must load 2 rows (Alfa, Beta)");

    /* Filter case-insensitively with Polish diacritic */
    gtk_editable_set_text(GTK_EDITABLE(app->bases_filter_entry), "żaneta");
    g_signal_emit_by_name(app->bases_filter_entry, "search-changed");
    pump_events();
    W1CHECK(find_entry_with_text(GTK_WIDGET(app->bases_table_grid), "Żaneta") != NULL,
            "filter 'żaneta' must match Beta row");
    W1CHECK(find_entry_with_text(GTK_WIDGET(app->bases_table_grid), "Ania") == NULL,
            "filter 'żaneta' must hide Alfa row");
    gtk_editable_set_text(GTK_EDITABLE(app->bases_filter_entry), "");
    g_signal_emit_by_name(app->bases_filter_entry, "search-changed");
    pump_events();

    /* Sort toggle */
    g_signal_emit_by_name(app->bases_sort_dir_btn, "clicked");
    pump_events();
    W1CHECK(app->bases_sort_desc, "sort direction toggle must flip bases_sort_desc");

    /* Inline edit cell on Alfa.md */
    GtkWidget *todo_entry = find_entry_with_text(GTK_WIDGET(app->bases_table_grid), "todo");
    W1CHECK(todo_entry != NULL, "Bases grid must render editable cell entry containing 'todo'");
    gtk_editable_set_text(GTK_EDITABLE(todo_entry), "in-progress");
    pump_events();
    W1CHECK(app->bases_dirty, "editing a Bases cell must mark table dirty");
    W1CHECK(gtk_widget_get_sensitive(GTK_WIDGET(app->bases_save_btn)),
            "Save changes button must become sensitive when Bases is dirty");

    /* Add new row */
    gtk_editable_set_text(GTK_EDITABLE(app->bases_new_row_entry), "Projekty/Nowy_Żółć.md");
    g_signal_emit_by_name(app->bases_add_row_btn, "clicked");
    pump_events();
    W1CHECK(app->bases_row_count == 3u, "Add row must append new row to Bases model");

    /* Save edits + new row */
    g_signal_emit_by_name(app->bases_save_btn, "clicked");
    pump_events();
    W1CHECK(!app->bases_last_save_failed, "saving valid Bases edits must succeed");
    W1CHECK(!app->bases_dirty, "after clean Save, Bases dirty flag must clear");
    {
        char *alfa_p = g_build_filename(vault_dir, "Projekty", "Alfa.md", NULL);
        char *alfa_disk = read_disk_file(alfa_p);
        g_free(alfa_p);
        W1CHECK(alfa_disk != NULL && strstr(alfa_disk, "in-progress") != NULL,
                "bases.saveCells must persist edited status 'in-progress' to Projekty/Alfa.md");
        g_free(alfa_disk);

        char *new_p = g_build_filename(vault_dir, "Projekty", "Nowy_Żółć.md", NULL);
        W1CHECK(g_file_test(new_p, G_FILE_TEST_EXISTS),
                "Save after Add row must create Projekty/Nowy_Żółć.md on disk");
        g_free(new_p);
    }

    /* Conflict test on bases.saveCells: dirty state MUST be preserved on conflict */
    {
        GtkWidget *done_entry = find_entry_with_text(GTK_WIDGET(app->bases_table_grid), "done");
        W1CHECK(done_entry != NULL, "Bases grid must contain Beta row 'done' cell");
        gtk_editable_set_text(GTK_EDITABLE(done_entry), "archived");
        pump_events();

        /* Simulate external concurrent edit to Projekty/Beta.md in Blood index + disk */
        BrulionRpcResult wres;
        W1CHECK(
            brulion_gtk_controller_page_write(
                &app->ctrl,
                "Projekty/Beta.md",
                "---\nstatus: external-change\nowner: Żaneta\n---\n# Beta\n",
                &wres
            ) == BRULION_BLOOD_STATUS_OK,
            "simulated external write to Projekty/Beta.md failed"
        );
        brulion_rpc_result_free(&wres);

        g_signal_emit_by_name(app->bases_save_btn, "clicked");
        pump_events();
        W1CHECK(app->bases_last_save_failed, "stale bases.saveCells must fail with conflict");
        W1CHECK(app->bases_dirty, "failed Bases save must keep dirty flag set");
        W1CHECK(gtk_widget_get_visible(GTK_WIDGET(app->bases_error_label)),
                "conflict error must be surfaced honestly in bases_error_label");
        W1CHECK(find_entry_with_text(GTK_WIDGET(app->bases_table_grid), "archived") != NULL,
                "dirty user cell edit 'archived' must NOT be lost after conflict error");
    }

    /* Conflict test on bases.save (YAML expectedHash) */
    {
        char *bp = g_build_filename(vault_dir, "Projekty.base", NULL);
        W1CHECK(
            g_file_set_contents(
                bp,
                "views:\n  - type: table\n    name: External\n    order:\n      - file.name\n",
                -1,
                NULL
            ),
            "failed to simulate external Projekty.base edit"
        );
        g_free(bp);

        gtk_text_buffer_set_text(
            app->bases_yaml_buffer,
            "views:\n  - type: table\n    name: LocalEdit\n    order:\n      - file.name\n",
            -1
        );
        pump_events();
        W1CHECK(app->bases_yaml_dirty, "editing YAML buffer must mark bases_yaml_dirty");
        g_signal_emit_by_name(app->bases_yaml_save_btn, "clicked");
        pump_events();
        W1CHECK(app->bases_last_save_failed, "stale bases.save must reject overwritten .base file");
        W1CHECK(app->bases_yaml_dirty, "failed bases.save must preserve bases_yaml_dirty");
        W1CHECK(gtk_widget_get_visible(GTK_WIDGET(app->bases_error_label)),
                "bases.save conflict must display error in bases_error_label");
    }

    /* Delete button toggles undo state cleanly on row */
    {
        GtkWidget *del_btn = find_button_with_prefix(GTK_WIDGET(app->bases_table_grid), "Delete");
        W1CHECK(del_btn != NULL, "Bases grid must render Delete button on rows");
        g_signal_emit_by_name(del_btn, "clicked");
        pump_events();
        W1CHECK(find_button_with_prefix(GTK_WIDGET(app->bases_table_grid), "Undo") != NULL,
                "marking row for deletion must flip button to Undo");
    }

    /* =========================================================================
     * 5. Host-Wired PDF Render + PNG Validation + Vault Jail + FNV-1a
     * ========================================================================= */
    {
        char hex[17];
        brulion_view_fnv1a64_hex((const uint8_t *)"", 0u, hex);
        W1CHECK(strcmp(hex, "cbf29ce484222325") == 0, "FNV-1a empty vector mismatch");

        /* Vault-jail traversal protection */
        uint8_t *b = NULL;
        size_t blen = 0u;
        W1CHECK(!brulion_view_read_vault_file_safe(vault_dir, "../escape.pdf", &b, &blen),
                "relative parent traversal '../escape.pdf' must be refused");
        W1CHECK(!brulion_view_read_vault_file_safe(vault_dir, "/etc/passwd", &b, &blen),
                "absolute path '/etc/passwd' must be refused");
        W1CHECK(brulion_view_read_vault_file_safe(vault_dir, "attachments/sample.pdf", &b, &blen) && blen > 10u,
                "valid vault-relative PDF file must be readable");
        g_free(b);

        /* PNG magic validation */
        static const uint8_t kValidPng[] = {
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
            0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
            0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
            0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
            0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41,
            0x54, 0x08, 0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00,
            0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D,
            0xB0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E,
            0x44, 0xAE, 0x42, 0x60, 0x82
        };
        static const uint8_t kFakeJpg[] = { 0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46 };
        W1CHECK(!brulion_pdf_validate_png_magic(NULL, 0u), "NULL bytes must fail PNG magic check");
        W1CHECK(!brulion_pdf_validate_png_magic(kFakeJpg, sizeof(kFakeJpg)), "JPEG magic must fail PNG magic check");
        W1CHECK(brulion_pdf_validate_png_magic(kValidPng, sizeof(kValidPng)), "valid PNG bytes must pass magic check");

        W1CHECK(brulion_shell_navigate(app, "pdf"), "navigate to pdf view failed");
        pump_events();

        /* Standalone (no host executor) MUST fail closed explaining missing brulion_session_host_effect;
         * hybrid (audited Rust FFI attached) runs the real executor and must either render a valid
         * visible PNG texture or fail closed with a non-empty honest error status. */
        (void)snprintf(app->pdf_active_path, sizeof(app->pdf_active_path), "%s", "attachments/sample.pdf");
        const bool host_fx_available = brulion_gtk_controller_rust_host_effect_available(&app->ctrl);
        g_signal_emit_by_name(app->pdf_render_btn, "clicked");
        pump_events();
        const char *fail_msg = gtk_label_get_text(app->pdf_status_label);
        if (!host_fx_available) {
            W1CHECK(gtk_picture_get_paintable(app->pdf_picture) == NULL,
                    "unattached host executor must never render a placeholder PDF image");
            W1CHECK(!gtk_widget_get_visible(GTK_WIDGET(app->pdf_picture)),
                    "pdf_picture must stay hidden when host executor fails closed");
            W1CHECK(fail_msg != NULL && strstr(fail_msg, "brulion_session_host_effect") != NULL,
                    "PDF status label must honestly explain missing host executor");
        } else {
            const bool rendered = gtk_picture_get_paintable(app->pdf_picture) != NULL;
            W1CHECK(gtk_widget_get_visible(GTK_WIDGET(app->pdf_picture)) == rendered,
                    "pdf_picture visibility must match whether a real PNG texture was rendered");
            W1CHECK(fail_msg != NULL && fail_msg[0] != '\0',
                    "hybrid PDF render must always report an honest status or error message");
        }

        /* Non-PNG bytes returned with STATUS_OK -> MUST reject and clear image */
        BrulionRpcResult bad_res;
        brulion_rpc_result_init(&bad_res);
        bad_res.status = BRULION_BLOOD_STATUS_OK;
        bad_res.json = g_strdup("{\"renderer\":\"test\",\"page\":1,\"dpi\":150,\"pngBase64\":\"bm90LWEtcG5n\"}");
        bad_res.len = strlen(bad_res.json);
        bad_res.is_rpc_error = false;
        W1CHECK(!brulion_pdf_apply_render_response(app, BRULION_BLOOD_STATUS_OK, &bad_res),
                "non-PNG base64 output must be rejected by PNG magic validator");
        g_free(bad_res.json);
        bad_res.json = NULL;
        W1CHECK(gtk_picture_get_paintable(app->pdf_picture) == NULL,
                "rejected PNG bytes must clear pdf_picture");

        /* Valid 1x1 PNG response -> displays GdkTexture */
        gchar *png_b64 = g_base64_encode(kValidPng, sizeof(kValidPng));
        BrulionRpcResult ok_res;
        brulion_rpc_result_init(&ok_res);
        ok_res.status = BRULION_BLOOD_STATUS_OK;
        ok_res.json = g_strdup_printf(
            "{\"renderer\":\"pdftoppm\",\"page\":1,\"dpi\":150,\"width\":1,\"height\":1,\"pngBase64\":\"%s\"}",
            png_b64
        );
        g_free(png_b64);
        ok_res.len = strlen(ok_res.json);
        ok_res.is_rpc_error = false;
        W1CHECK(brulion_pdf_apply_render_response(app, BRULION_BLOOD_STATUS_OK, &ok_res),
                "valid 1x1 PNG response must load into GdkTexture/GtkPicture");
        g_free(ok_res.json);
        ok_res.json = NULL;
        W1CHECK(gtk_picture_get_paintable(app->pdf_picture) != NULL,
                "pdf_picture must hold paintable texture after valid PNG render");
        W1CHECK(gtk_widget_get_visible(GTK_WIDGET(app->pdf_picture)),
                "pdf_picture must become visible after valid PNG render");

        /* App Lock MUST clear rendered PDF image + cached Bases & Flashcards state */
        brulion_shell_apply_lock_state(app, true);
        pump_events();
        W1CHECK(gtk_picture_get_paintable(app->pdf_picture) == NULL,
                "App Lock must clear rendered PDF GdkTexture from GtkPicture");
        W1CHECK(app->pdf_active_path[0] == '\0',
                "App Lock must clear pdf_active_path");
        W1CHECK(app->bases_row_count == 0u && app->flashcard_count == 0u,
                "App Lock must clear cached Bases rows and Flashcards items");
        brulion_shell_apply_lock_state(app, false);
        pump_events();
    }

    /* =========================================================================
     * 6. AT-SPI Accessibility Audit & EN/PL/DE Localization + Phone Width
     * ========================================================================= */
    {
        static const char *const kWave1Views[] = { "flashcards", "habits", "gym", "bases", "pdf" };
        int missing = 0;
        for (size_t i = 0u; i < G_N_ELEMENTS(kWave1Views); ++i) {
            W1CHECK(brulion_shell_navigate(app, kWave1Views[i]), "navigate failed during AT-SPI audit");
            pump_events();
            GtkWidget *page = gtk_stack_get_child_by_name(app->view_stack, kWave1Views[i]);
            audit_interactive_a11y(page, kWave1Views[i], &missing);
        }
        W1CHECK(missing == 0, "all new Wave 1 interactive widgets must have AT-SPI accessible labels");

        /* EN -> PL -> DE localization checks with Polish diacritics */
        W1CHECK(brulion_shell_apply_locale(app, "pl"), "switch locale to pl failed");
        pump_events();
        W1CHECK(check_a11y_label(GTK_WIDGET(app->flashcards_rate_btns[0]), "Powtórz"),
                "PL flashcard Again label mismatch");
        W1CHECK(check_a11y_label(GTK_WIDGET(app->flashcards_rate_btns[3]), "Łatwe"),
                "PL flashcard Easy label mismatch");
        W1CHECK(check_a11y_label(GTK_WIDGET(app->gym_log_set_btn), "Zapisz serię"),
                "PL gym log set label mismatch");
        W1CHECK(check_a11y_label(GTK_WIDGET(app->bases_save_btn), "Zapisz zmiany"),
                "PL bases save label mismatch");
        W1CHECK(check_a11y_label(GTK_WIDGET(app->pdf_render_btn), "Renderuj stronę"),
                "PL pdf render label mismatch");

        W1CHECK(brulion_shell_apply_locale(app, "de"), "switch locale to de failed");
        pump_events();
        W1CHECK(check_a11y_label(GTK_WIDGET(app->flashcards_rate_btns[0]), "Nochmal"),
                "DE flashcard Again label mismatch");
        W1CHECK(check_a11y_label(GTK_WIDGET(app->pdf_render_btn), "Seite rendern"),
                "DE pdf render label mismatch");
        W1CHECK(brulion_shell_apply_locale(app, "en"), "switch locale back to en failed");

        /* Phone-width (412x915) resize sanity across all 5 Wave 1 views */
        gtk_window_set_default_size(GTK_WINDOW(app->window), 412, 915);
        pump_events();
        for (size_t i = 0u; i < G_N_ELEMENTS(kWave1Views); ++i) {
            W1CHECK(brulion_shell_navigate(app, kWave1Views[i]), "phone-width navigate failed");
            pump_events();
        }
    }

    printf("PASS: test_gtk4_wave1_e2e (Flashcards FSRS, Habits 7d toggles, Gym Polish comma, editable Bases + conflicts, PDF host_effect fail-closed + PNG magic + App Lock clear, AT-SPI 0 missing, EN/PL/DE, 412x915)\n");

done:
    brulion_shell_shutdown(app);
    g_object_unref(adw_app);
    remove_dir_recursive(tmp_root);
    g_free(cfg_dir);
    g_free(data_dir);
    g_free(vault_dir);
    g_free(att_dir);
    g_free(jrn_dir);
    return g_rc;
}

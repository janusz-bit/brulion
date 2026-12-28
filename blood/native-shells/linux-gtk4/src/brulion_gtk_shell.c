/*
 * Brulion Linux Desktop Native Shell — GTK4 + Libadwaita Core Shell
 */

#include "brulion_gtk_shell.h"
#include "views/brulion_views.h"

#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

void brulion_shell_set_a11y(GtkWidget *widget, const char *label, const char *desc) {
    if (widget == NULL || !GTK_IS_ACCESSIBLE(widget)) {
        return;
    }
    if (label != NULL && label[0] != '\0') {
        gtk_accessible_update_property(
            GTK_ACCESSIBLE(widget),
            GTK_ACCESSIBLE_PROPERTY_LABEL,
            label,
            -1
        );
    }
    if (desc != NULL && desc[0] != '\0') {
        gtk_accessible_update_property(
            GTK_ACCESSIBLE(widget),
            GTK_ACCESSIBLE_PROPERTY_DESCRIPTION,
            desc,
            -1
        );
    }
}

void brulion_shell_append_log(BrulionAppState *app, const char *line) {
    if (app == NULL || line == NULL || line[0] == '\0') {
        return;
    }
    size_t n = strlen(line);
    if (app->log_len + n + 2u >= sizeof(app->log_buffer)) {
        /* Shift buffer forward to keep newest diagnostic lines. */
        size_t keep = sizeof(app->log_buffer) / 2u;
        if (keep < app->log_len) {
            memmove(app->log_buffer, app->log_buffer + (app->log_len - keep), keep);
            app->log_len = keep;
            app->log_buffer[app->log_len] = '\0';
        } else {
            app->log_len = 0u;
            app->log_buffer[0] = '\0';
        }
    }
    if (app->log_len + n + 2u < sizeof(app->log_buffer)) {
        memcpy(app->log_buffer + app->log_len, line, n);
        app->log_len += n;
        app->log_buffer[app->log_len++] = '\n';
        app->log_buffer[app->log_len] = '\0';
    }
}

void brulion_shell_init_state(BrulionAppState *app) {
    memset(app, 0, sizeof(*app));
    brulion_gtk_controller_init(&app->ctrl);
    app->draw_color_r = 1.0;
    app->draw_color_g = 0.48;
    app->draw_color_b = 0.40;
    app->draw_width = 3.0;
    app->seed_vault_on_activate = true;
}

static void load_css_file_into_display(const char *filename) {
    GdkDisplay *display = gdk_display_get_default();
    if (display == NULL || filename == NULL) {
        return;
    }
    const char *env_dir = g_getenv("BRULION_GTK4_CSS_DIR");
    char env_path[512];
    char src_path[512];
    char sys_path[512];

    const char *candidates[3] = {NULL, NULL, NULL};
    size_t nc = 0u;
    if (env_dir != NULL && env_dir[0] != '\0') {
        (void)snprintf(env_path, sizeof(env_path), "%s/%s", env_dir, filename);
        candidates[nc++] = env_path;
    }
    (void)snprintf(src_path, sizeof(src_path), "src/%s", filename);
    candidates[nc++] = src_path;
    (void)snprintf(sys_path, sizeof(sys_path), "/usr/share/brulion-gtk4/%s", filename);
    candidates[nc++] = sys_path;

    for (size_t i = 0u; i < nc; ++i) {
        if (g_file_test(candidates[i], G_FILE_TEST_EXISTS)) {
            GtkCssProvider *provider = gtk_css_provider_new();
            gtk_css_provider_load_from_path(provider, candidates[i]);
            gtk_style_context_add_provider_for_display(
                display,
                GTK_STYLE_PROVIDER(provider),
                GTK_STYLE_PROVIDER_PRIORITY_APPLICATION
            );
            g_object_unref(provider);
            break;
        }
    }
}

void brulion_shell_update_status_bar(BrulionAppState *app, const char *note) {
    if (app->status_label == NULL) {
        return;
    }
    char *tasks_txt = NULL;
    (void)brulion_gtk_i18n_translate(app->ctrl.locale, "app.name", 0u, false, &tasks_txt);
    const char *app_name = (tasks_txt != NULL && tasks_txt[0] != '\0') ? tasks_txt : "Brulion";

    char *buf = g_strdup_printf(
        "%s GTK4 [%s · %s] · %s · Vault: %s · Rev %" PRIu64 " · TCB: %s%s%s%s",
        app_name,
        app->ctrl.dark_theme ? "Nocny 2" : "Papier 2",
        app->ctrl.locale,
        app->ctrl.active_destination,
        app->ctrl.active_vault_path[0] != '\0' ? app->ctrl.active_vault_path : "(none)",
        app->ctrl.persistence_rev,
        app->ctrl.crypto_tcb_verified ? "Rust FFI verified" : "UNVERIFIED",
        app->ctrl.vim_mode ? " · VIM" : "",
        (note != NULL && note[0] != '\0') ? " · " : "",
        note != NULL ? note : ""
    );
    gtk_label_set_text(app->status_label, buf);
    g_free(buf);
    free(tasks_txt);
}

void brulion_shell_update_host_banner(BrulionAppState *app) {
    if (app->host_banner == NULL) {
        return;
    }
    if (app->ctrl.last_host_error_code[0] != '\0') {
        adw_banner_set_title(app->host_banner, app->ctrl.last_host_error_detail);
        adw_banner_set_revealed(app->host_banner, TRUE);
    } else {
        adw_banner_set_revealed(app->host_banner, FALSE);
    }
}

void brulion_shell_drain_events(BrulionAppState *app) {
    if (!app->ctrl.session_open) {
        return;
    }
    BrulionRpcResult ev;
    if (brulion_gtk_controller_poll_events(&app->ctrl, &ev) == BRULION_BLOOD_STATUS_OK
        && ev.json != NULL
        && ev.len > 2u) {
        if (app->inspector_label != NULL) {
            gtk_label_set_text(app->inspector_label, ev.json);
        }
        brulion_shell_append_log(app, ev.json);
    }
    brulion_rpc_result_free(&ev);
}

static void on_tree_row_activated(GtkListBox *box, GtkListBoxRow *row, gpointer user_data) {
    (void)box;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (row == NULL) {
        return;
    }
    const char *page_id = (const char *)g_object_get_data(G_OBJECT(row), "brulion-page-id");
    if (page_id == NULL) {
        return;
    }
    BrulionRpcResult res;
    if (brulion_gtk_controller_page_read(&app->ctrl, page_id, &res) == BRULION_BLOOD_STATUS_OK
        && res.json != NULL) {
        char body[8192];
        const char *text_to_show = res.json;
        if (brulion_gtk_json_extract_string(res.json, "content", body, sizeof(body))) {
            text_to_show = body;
        }
        app->suppress_editor_dirty = true;
        gtk_text_buffer_set_text(app->editor_buffer, text_to_show, -1);
        app->suppress_editor_dirty = false;
        app->editor_dirty = false;
        (void)brulion_shell_navigate(app, "page");
    }
    brulion_rpc_result_free(&res);
}

void brulion_shell_refresh_tree(BrulionAppState *app) {
    if (app->page_list == NULL || !app->ctrl.session_open) {
        return;
    }
    GtkWidget *child = gtk_widget_get_first_child(GTK_WIDGET(app->page_list));
    while (child != NULL) {
        GtkWidget *next = gtk_widget_get_next_sibling(child);
        gtk_list_box_remove(app->page_list, child);
        child = next;
    }

    BrulionRpcResult tree;
    if (brulion_gtk_controller_tree_list(&app->ctrl, &tree) == BRULION_BLOOD_STATUS_OK && tree.json != NULL) {
        GtkWidget *row_lbl = gtk_label_new(tree.json);
        gtk_label_set_wrap(GTK_LABEL(row_lbl), TRUE);
        gtk_label_set_xalign(GTK_LABEL(row_lbl), 0.0f);
        gtk_widget_add_css_class(row_lbl, "brulion-mono");

        GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
        gtk_list_box_row_set_child(row, row_lbl);
        if (app->ctrl.active_page_id[0] != '\0') {
            g_object_set_data_full(
                G_OBJECT(row),
                "brulion-page-id",
                g_strdup(app->ctrl.active_page_id),
                g_free
            );
        }
        gtk_list_box_append(app->page_list, GTK_WIDGET(row));
    }
    brulion_rpc_result_free(&tree);
}

bool brulion_shell_navigate(BrulionAppState *app, const char *dest_id) {
    if (app == NULL || !brulion_gtk_controller_set_destination(&app->ctrl, dest_id)) {
        return false;
    }

    size_t count = 0u;
    const BrulionDestinationSpec *specs = brulion_gtk_destinations(&count);
    for (size_t i = 0u; i < count; ++i) {
        if (app->rail_buttons[i] == NULL) {
            continue;
        }
        if (strcmp(specs[i].id, dest_id) == 0) {
            gtk_widget_add_css_class(app->rail_buttons[i], "active-destination");
        } else {
            gtk_widget_remove_css_class(app->rail_buttons[i], "active-destination");
        }
    }

    if (app->view_stack != NULL) {
        gtk_stack_set_visible_child_name(app->view_stack, dest_id);
    }

    brulion_views_refresh_notes_dest(app, dest_id);
    brulion_views_refresh_knowledge_dest(app, dest_id);
    brulion_views_refresh_code_ext_dest(app, dest_id);
    if (strcmp(dest_id, "settings") == 0) {
        brulion_views_refresh_settings(app, app->ctrl.active_settings_section);
    } else if (strcmp(dest_id, "search") == 0 && app->main_search_entry != NULL) {
        gtk_widget_grab_focus(GTK_WIDGET(app->main_search_entry));
    }

    brulion_shell_update_status_bar(app, NULL);
    return true;
}

bool brulion_shell_select_settings(BrulionAppState *app, const char *section_id) {
    if (app == NULL || !brulion_gtk_controller_set_settings_section(&app->ctrl, section_id)) {
        return false;
    }
    if (app->settings_nav != NULL) {
        size_t count = 0u;
        const BrulionSettingsSectionSpec *secs = brulion_gtk_settings_sections(&count);
        for (size_t i = 0u; i < count; ++i) {
            if (strcmp(secs[i].id, section_id) == 0) {
                GtkListBoxRow *row = gtk_list_box_get_row_at_index(app->settings_nav, (int)i);
                if (row != NULL) {
                    gtk_list_box_select_row(app->settings_nav, row);
                }
                break;
            }
        }
    }
    brulion_views_refresh_settings(app, section_id);
    brulion_shell_update_status_bar(app, section_id);
    return true;
}

void brulion_shell_apply_theme(BrulionAppState *app, bool dark_theme) {
    if (app == NULL) {
        return;
    }
    app->ctrl.dark_theme = dark_theme;
    AdwStyleManager *sm = adw_style_manager_get_default();
    if (sm != NULL) {
        adw_style_manager_set_color_scheme(
            sm,
            dark_theme ? ADW_COLOR_SCHEME_FORCE_DARK : ADW_COLOR_SCHEME_FORCE_LIGHT
        );
    }
    if (app->window != NULL) {
        if (dark_theme) {
            gtk_widget_remove_css_class(GTK_WIDGET(app->window), "papier2");
        } else {
            gtk_widget_add_css_class(GTK_WIDGET(app->window), "papier2");
        }
    }
    if (app->active_aux_dialog != NULL) {
        if (dark_theme) {
            gtk_widget_remove_css_class(GTK_WIDGET(app->active_aux_dialog), "papier2");
        } else {
            gtk_widget_add_css_class(GTK_WIDGET(app->active_aux_dialog), "papier2");
        }
    }
    if (app->canvas_area != NULL) {
        gtk_widget_queue_draw(GTK_WIDGET(app->canvas_area));
    }
    if (app->graph_area != NULL) {
        gtk_widget_queue_draw(GTK_WIDGET(app->graph_area));
    }
    if (app->draw_area != NULL) {
        gtk_widget_queue_draw(GTK_WIDGET(app->draw_area));
    }
    if (app->theme_switch != NULL && (bool)gtk_switch_get_active(app->theme_switch) != dark_theme) {
        gtk_switch_set_active(app->theme_switch, dark_theme ? TRUE : FALSE);
    }
    brulion_shell_update_status_bar(app, dark_theme ? "Nocny 2" : "Papier 2");
}

void brulion_shell_set_focus_mode(BrulionAppState *app, bool focus_mode) {
    if (app == NULL) {
        return;
    }
    app->ctrl.focus_mode = focus_mode;
    if (app->rail_scroll != NULL) {
        gtk_widget_set_visible(app->rail_scroll, !focus_mode);
    }
    if (app->nav_split != NULL) {
        adw_navigation_split_view_set_collapsed(app->nav_split, focus_mode ? TRUE : FALSE);
        adw_navigation_split_view_set_show_content(app->nav_split, TRUE);
    }
    if (app->statusbar != NULL) {
        gtk_widget_set_visible(app->statusbar, !focus_mode);
    }
    if (app->focus_switch != NULL && (bool)gtk_switch_get_active(app->focus_switch) != focus_mode) {
        gtk_switch_set_active(app->focus_switch, focus_mode ? TRUE : FALSE);
    }
    brulion_shell_update_status_bar(app, focus_mode ? "Focus Mode ON" : "Focus Mode OFF");
}

void brulion_shell_set_vim_mode(BrulionAppState *app, bool vim_mode) {
    if (app == NULL) {
        return;
    }
    app->ctrl.vim_mode = vim_mode;
    if (app->vim_bar != NULL) {
        gtk_widget_set_visible(app->vim_bar, vim_mode ? TRUE : FALSE);
    }
    if (app->vim_switch != NULL && (bool)gtk_switch_get_active(app->vim_switch) != vim_mode) {
        gtk_switch_set_active(app->vim_switch, vim_mode ? TRUE : FALSE);
    }
    if (vim_mode && app->ctrl.session_open) {
        BrulionRpcResult res;
        (void)brulion_gtk_controller_vim_reset(&app->ctrl, NULL, &res);
        brulion_rpc_result_free(&res);
    }
    brulion_shell_update_status_bar(app, vim_mode ? "Vim ON" : "Vim OFF");
}

bool brulion_shell_apply_locale(BrulionAppState *app, const char *locale) {
    if (app == NULL || !brulion_gtk_controller_set_locale(&app->ctrl, locale)) {
        return false;
    }

    size_t dcount = 0u;
    const BrulionDestinationSpec *dspecs = brulion_gtk_destinations(&dcount);
    for (size_t i = 0u; i < dcount; ++i) {
        if (app->rail_buttons[i] != NULL) {
            const char *lbl = brulion_gtk_destination_label(&dspecs[i], locale);
            const char *a11y = brulion_gtk_destination_a11y(&dspecs[i], locale);
            gtk_widget_set_tooltip_text(app->rail_buttons[i], lbl);
            brulion_shell_set_a11y(app->rail_buttons[i], lbl, a11y);
        }
        if (app->dest_title_labels[i] != NULL) {
            gtk_label_set_text(app->dest_title_labels[i], brulion_gtk_destination_label(&dspecs[i], locale));
        }
    }

    size_t acount = 0u;
    const BrulionAuxViewSpec *aspecs = brulion_gtk_aux_views(&acount);
    for (size_t i = 0u; i < acount; ++i) {
        if (app->aux_buttons[i] != NULL) {
            const char *lbl = brulion_gtk_aux_view_label(&aspecs[i], locale);
            const char *a11y = brulion_gtk_aux_view_a11y(&aspecs[i], locale);
            gtk_widget_set_tooltip_text(app->aux_buttons[i], lbl);
            brulion_shell_set_a11y(app->aux_buttons[i], lbl, a11y);
        }
    }

    brulion_views_retranslate_settings(app);
    brulion_shell_update_status_bar(app, locale);
    return true;
}

void brulion_shell_new_note(BrulionAppState *app, const char *path_or_null, const char *content_or_null) {
    if (app == NULL || !app->ctrl.session_open) {
        return;
    }
    char path_buf[128];
    const char *path = path_or_null;
    if (path == NULL || path[0] == '\0') {
        (void)snprintf(path_buf, sizeof(path_buf), "Nowa-%" PRIu64 ".md", app->ctrl.persistence_rev + 1u);
        path = path_buf;
    }
    const char *body = content_or_null != NULL ? content_or_null : "# Nowa notatka\n\n";
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_page_create(&app->ctrl, path, body, &res);
    if (st == BRULION_BLOOD_STATUS_OK && app->editor_buffer != NULL) {
        app->suppress_editor_dirty = true;
        gtk_text_buffer_set_text(app->editor_buffer, body, -1);
        app->suppress_editor_dirty = false;
        app->editor_dirty = false;
        (void)brulion_shell_navigate(app, "page");
        brulion_shell_refresh_tree(app);
        brulion_shell_drain_events(app);
    }
    brulion_shell_update_status_bar(app, st == BRULION_BLOOD_STATUS_OK ? "Note created" : "Create error");
    brulion_rpc_result_free(&res);
}

void brulion_shell_save_active_note(BrulionAppState *app) {
    if (app == NULL || app->ctrl.active_page_id[0] == '\0' || app->editor_buffer == NULL) {
        return;
    }
    GtkTextIter start, end;
    gtk_text_buffer_get_bounds(app->editor_buffer, &start, &end);
    char *text = gtk_text_buffer_get_text(app->editor_buffer, &start, &end, FALSE);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_page_write(&app->ctrl, app->ctrl.active_page_id, text, &res);
    g_free(text);
    if (st == BRULION_BLOOD_STATUS_OK) {
        app->editor_dirty = false;
        BrulionRpcResult rel;
        (void)brulion_gtk_controller_window_release(&app->ctrl, "main", &rel);
        brulion_rpc_result_free(&rel);
    }
    brulion_shell_drain_events(app);
    brulion_shell_update_status_bar(app, st == BRULION_BLOOD_STATUS_OK ? "Saved" : "Save error");
    brulion_rpc_result_free(&res);
}

static void on_palette_row_activated(GtkListBox *box, GtkListBoxRow *row, gpointer user_data) {
    (void)box;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (row == NULL) {
        return;
    }
    const char *dest_id = (const char *)g_object_get_data(G_OBJECT(row), "brulion-palette-dest");
    const char *aux_id = (const char *)g_object_get_data(G_OBJECT(row), "brulion-palette-aux");
    if (app->active_palette_dialog != NULL) {
        gtk_window_destroy(app->active_palette_dialog);
        app->active_palette_dialog = NULL;
    }
    if (dest_id != NULL) {
        (void)brulion_shell_navigate(app, dest_id);
    } else if (aux_id != NULL) {
        brulion_shell_open_aux_view(app, aux_id);
    }
}

static void on_palette_destroy(GtkWidget *w, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (GTK_WIDGET(app->active_palette_dialog) == w) {
        app->active_palette_dialog = NULL;
    }
}

void brulion_shell_open_command_palette(BrulionAppState *app) {
    if (app == NULL || app->window == NULL) {
        return;
    }
    if (app->active_palette_dialog != NULL) {
        gtk_window_present(app->active_palette_dialog);
        return;
    }

    GtkWindow *dlg = GTK_WINDOW(gtk_window_new());
    gtk_window_set_title(dlg, "Command palette (Ctrl+K)");
    gtk_window_set_transient_for(dlg, GTK_WINDOW(app->window));
    gtk_window_set_default_size(dlg, 460, 420);
    gtk_widget_add_css_class(GTK_WIDGET(dlg), "brulion-window");
    if (!app->ctrl.dark_theme) {
        gtk_widget_add_css_class(GTK_WIDGET(dlg), "papier2");
    }
    g_signal_connect(dlg, "destroy", G_CALLBACK(on_palette_destroy), app);

    GtkWidget *vbox = gtk_box_new(GTK_ORIENTATION_VERTICAL, 8);
    gtk_widget_set_margin_top(vbox, 12);
    gtk_widget_set_margin_bottom(vbox, 12);
    gtk_widget_set_margin_start(vbox, 12);
    gtk_widget_set_margin_end(vbox, 12);

    GtkWidget *list = gtk_list_box_new();
    g_signal_connect(list, "row-activated", G_CALLBACK(on_palette_row_activated), app);

    size_t dcount = 0u;
    const BrulionDestinationSpec *dspecs = brulion_gtk_destinations(&dcount);
    for (size_t i = 0u; i < dcount; ++i) {
        char line[128];
        (void)snprintf(line, sizeof(line), "Go to: %s (%s)", brulion_gtk_destination_label(&dspecs[i], app->ctrl.locale), dspecs[i].id);
        GtkWidget *lbl = gtk_label_new(line);
        gtk_label_set_xalign(GTK_LABEL(lbl), 0.0f);
        GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
        gtk_list_box_row_set_child(row, lbl);
        g_object_set_data(G_OBJECT(row), "brulion-palette-dest", (gpointer)dspecs[i].id);
        gtk_list_box_append(GTK_LIST_BOX(list), GTK_WIDGET(row));
    }
    size_t acount = 0u;
    const BrulionAuxViewSpec *aspecs = brulion_gtk_aux_views(&acount);
    for (size_t i = 0u; i < acount; ++i) {
        char line[128];
        (void)snprintf(line, sizeof(line), "Open: %s (%s)", brulion_gtk_aux_view_label(&aspecs[i], app->ctrl.locale), aspecs[i].id);
        GtkWidget *lbl = gtk_label_new(line);
        gtk_label_set_xalign(GTK_LABEL(lbl), 0.0f);
        GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
        gtk_list_box_row_set_child(row, lbl);
        g_object_set_data(G_OBJECT(row), "brulion-palette-aux", (gpointer)aspecs[i].id);
        gtk_list_box_append(GTK_LIST_BOX(list), GTK_WIDGET(row));
    }

    GtkWidget *sc = gtk_scrolled_window_new();
    gtk_widget_set_vexpand(sc, TRUE);
    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(sc), list);
    gtk_box_append(GTK_BOX(vbox), sc);
    gtk_window_set_child(dlg, vbox);
    app->active_palette_dialog = dlg;
    gtk_window_present(dlg);
}

void brulion_shell_open_aux_view(BrulionAppState *app, const char *aux_id) {
    if (app == NULL || aux_id == NULL) {
        return;
    }
    if (app->active_aux_dialog != NULL) {
        gtk_window_destroy(app->active_aux_dialog);
        app->active_aux_dialog = NULL;
    }
    if (!brulion_gtk_controller_set_aux_view(&app->ctrl, aux_id)) {
        return;
    }
    GtkWindow *dlg = brulion_views_create_aux_dialog(app, aux_id);
    if (dlg != NULL) {
        app->active_aux_dialog = dlg;
        gtk_window_present(dlg);
        brulion_shell_append_log(app, aux_id);
    }
}

void brulion_shell_close_aux_view(BrulionAppState *app) {
    if (app == NULL) {
        return;
    }
    if (app->active_aux_dialog != NULL) {
        gtk_window_destroy(app->active_aux_dialog);
        app->active_aux_dialog = NULL;
    }
    (void)brulion_gtk_controller_set_aux_view(&app->ctrl, NULL);
}

static void on_quit_keep_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app->active_quit_dialog != NULL) {
        gtk_window_destroy(app->active_quit_dialog);
        app->active_quit_dialog = NULL;
    }
}

static void on_quit_discard_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    BrulionRpcResult res;
    (void)brulion_gtk_controller_window_request_close(&app->ctrl, "main", true, &res);
    brulion_rpc_result_free(&res);
    app->editor_dirty = false;
    app->allow_next_close = true;
    if (app->active_quit_dialog != NULL) {
        gtk_window_destroy(app->active_quit_dialog);
        app->active_quit_dialog = NULL;
    }
    if (app->window != NULL) {
        gtk_window_close(GTK_WINDOW(app->window));
    }
}

static void on_quit_dialog_destroy(GtkWidget *w, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (GTK_WIDGET(app->active_quit_dialog) == w) {
        app->active_quit_dialog = NULL;
    }
}

bool brulion_shell_request_close_check(BrulionAppState *app) {
    if (app == NULL || !app->ctrl.session_open) {
        return true;
    }
    if (app->allow_next_close) {
        app->allow_next_close = false;
        return true;
    }

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_window_request_close(&app->ctrl, "main", false, &res);
    bool allowed = (st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "Allowed") != NULL);
    if (allowed) {
        brulion_rpc_result_free(&res);
        return true;
    }

    app->quit_guard_prompted = true;
    brulion_shell_append_log(app, "Quit-guard blocked close: NeedsConfirmation");

    if (app->active_quit_dialog == NULL && app->window != NULL) {
        GtkWindow *dlg = GTK_WINDOW(gtk_window_new());
        gtk_window_set_title(dlg, "Unsaved changes");
        gtk_window_set_modal(dlg, TRUE);
        gtk_window_set_transient_for(dlg, GTK_WINDOW(app->window));
        gtk_window_set_default_size(dlg, 400, 160);
        g_signal_connect(dlg, "destroy", G_CALLBACK(on_quit_dialog_destroy), app);

        GtkWidget *box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 12);
        gtk_widget_set_margin_top(box, 16);
        gtk_widget_set_margin_bottom(box, 16);
        gtk_widget_set_margin_start(box, 18);
        gtk_widget_set_margin_end(box, 18);

        GtkWidget *msg = gtk_label_new(res.json != NULL ? res.json : "Window has unsaved changes.");
        gtk_label_set_wrap(GTK_LABEL(msg), TRUE);
        gtk_label_set_xalign(GTK_LABEL(msg), 0.0f);
        gtk_box_append(GTK_BOX(box), msg);

        GtkWidget *btns = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
        gtk_widget_set_halign(btns, GTK_ALIGN_END);
        GtkWidget *keep = gtk_button_new_with_label("Keep editing");
        GtkWidget *discard = gtk_button_new_with_label("Discard & close");
        gtk_widget_add_css_class(discard, "destructive-action");
        g_signal_connect(keep, "clicked", G_CALLBACK(on_quit_keep_clicked), app);
        g_signal_connect(discard, "clicked", G_CALLBACK(on_quit_discard_clicked), app);
        gtk_box_append(GTK_BOX(btns), keep);
        gtk_box_append(GTK_BOX(btns), discard);
        gtk_box_append(GTK_BOX(box), btns);
        gtk_window_set_child(dlg, box);
        app->active_quit_dialog = dlg;
        gtk_window_present(dlg);
    }

    brulion_rpc_result_free(&res);
    return false;
}

static gboolean on_window_close_request(GtkWindow *window, gpointer user_data) {
    (void)window;
    BrulionAppState *app = (BrulionAppState *)user_data;
    return brulion_shell_request_close_check(app) ? FALSE : TRUE;
}

static void on_dest_btn_clicked(GtkButton *btn, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    const char *dest_id = (const char *)g_object_get_data(G_OBJECT(btn), "brulion-dest-id");
    if (dest_id != NULL) {
        (void)brulion_shell_navigate(app, dest_id);
    }
}

static void on_aux_btn_clicked(GtkButton *btn, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    const char *aux_id = (const char *)g_object_get_data(G_OBJECT(btn), "brulion-aux-id");
    if (aux_id != NULL) {
        brulion_shell_open_aux_view(app, aux_id);
    }
}

static void on_sidebar_search_changed(GtkSearchEntry *entry, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    const char *q = gtk_editable_get_text(GTK_EDITABLE(entry));
    if (q == NULL || q[0] == '\0') {
        brulion_shell_refresh_tree(app);
        return;
    }
    BrulionRpcResult res;
    if (brulion_gtk_controller_search(&app->ctrl, q, &res) == BRULION_BLOOD_STATUS_OK && res.json != NULL) {
        gtk_label_set_text(app->inspector_label, res.json);
        adw_overlay_split_view_set_show_sidebar(app->inspector_split, TRUE);
    }
    brulion_rpc_result_free(&res);
}

static void on_save_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    brulion_shell_save_active_note((BrulionAppState *)user_data);
}

static void on_theme_btn_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    brulion_shell_apply_theme(app, !app->ctrl.dark_theme);
}

static void on_focus_btn_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    brulion_shell_set_focus_mode(app, !app->ctrl.focus_mode);
}

static void on_palette_btn_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    brulion_shell_open_command_palette((BrulionAppState *)user_data);
}

static void on_inspector_btn_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    gboolean shown = adw_overlay_split_view_get_show_sidebar(app->inspector_split);
    adw_overlay_split_view_set_show_sidebar(app->inspector_split, !shown);
}

static void on_vim_btn_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    brulion_shell_set_vim_mode(app, !app->ctrl.vim_mode);
}

static void on_action_palette(GSimpleAction *a, GVariant *p, gpointer u) {
    (void)a; (void)p;
    brulion_shell_open_command_palette((BrulionAppState *)u);
}
static void on_action_new_note(GSimpleAction *a, GVariant *p, gpointer u) {
    (void)a; (void)p;
    brulion_shell_new_note((BrulionAppState *)u, NULL, NULL);
}
static void on_action_save(GSimpleAction *a, GVariant *p, gpointer u) {
    (void)a; (void)p;
    brulion_shell_save_active_note((BrulionAppState *)u);
}
static void on_action_search(GSimpleAction *a, GVariant *p, gpointer u) {
    (void)a; (void)p;
    (void)brulion_shell_navigate((BrulionAppState *)u, "search");
}
static void on_action_focus(GSimpleAction *a, GVariant *p, gpointer u) {
    (void)a; (void)p;
    BrulionAppState *app = (BrulionAppState *)u;
    brulion_shell_set_focus_mode(app, !app->ctrl.focus_mode);
}
static void on_action_theme(GSimpleAction *a, GVariant *p, gpointer u) {
    (void)a; (void)p;
    BrulionAppState *app = (BrulionAppState *)u;
    brulion_shell_apply_theme(app, !app->ctrl.dark_theme);
}
static void on_action_vim(GSimpleAction *a, GVariant *p, gpointer u) {
    (void)a; (void)p;
    BrulionAppState *app = (BrulionAppState *)u;
    brulion_shell_set_vim_mode(app, !app->ctrl.vim_mode);
}

void brulion_shell_register_actions(AdwApplication *adw_app, BrulionAppState *app) {
    static const struct {
        const char *name;
        const char *full_name;
        const char *accel;
        GCallback cb;
    } kActions[] = {
        {"command-palette", "app.command-palette", "<Primary>k", G_CALLBACK(on_action_palette)},
        {"new-note", "app.new-note", "<Primary>n", G_CALLBACK(on_action_new_note)},
        {"save-note", "app.save-note", "<Primary>s", G_CALLBACK(on_action_save)},
        {"search", "app.search", "<Primary><Shift>f", G_CALLBACK(on_action_search)},
        {"focus-mode", "app.focus-mode", "F11", G_CALLBACK(on_action_focus)},
        {"toggle-theme", "app.toggle-theme", "<Primary><Shift>t", G_CALLBACK(on_action_theme)},
        {"toggle-vim", "app.toggle-vim", NULL, G_CALLBACK(on_action_vim)},
    };
    for (size_t i = 0u; i < sizeof(kActions) / sizeof(kActions[0]); ++i) {
        GSimpleAction *act = g_simple_action_new(kActions[i].name, NULL);
        g_signal_connect(act, "activate", kActions[i].cb, app);
        g_action_map_add_action(G_ACTION_MAP(adw_app), G_ACTION(act));
        if (kActions[i].accel != NULL) {
            const char *accels[2] = {kActions[i].accel, NULL};
            gtk_application_set_accels_for_action(GTK_APPLICATION(adw_app), kActions[i].full_name, accels);
        }
        g_object_unref(act);
    }
}

void brulion_shell_build_window(AdwApplication *adw_app, BrulionAppState *app) {
    app->adw_app = adw_app;
    if (!app->css_loaded) {
        load_css_file_into_display("nocny2.css");
        load_css_file_into_display("papier2.css");
        app->css_loaded = true;
    }

    app->window = ADW_APPLICATION_WINDOW(adw_application_window_new(GTK_APPLICATION(adw_app)));
    gtk_window_set_title(GTK_WINDOW(app->window), "Brulion");
    gtk_widget_set_size_request(GTK_WIDGET(app->window), 360, 480);
    gtk_window_set_default_size(GTK_WINDOW(app->window), 1320, 840);
    gtk_widget_add_css_class(GTK_WIDGET(app->window), "brulion-window");
    brulion_shell_set_a11y(GTK_WIDGET(app->window), "Brulion Desktop", "Native GTK4 and Libadwaita shell over Blood C11 ABI");
    g_signal_connect(app->window, "close-request", G_CALLBACK(on_window_close_request), app);

    app->window_root = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
    GtkWidget *workspace_hbox = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 0);
    gtk_widget_set_vexpand(workspace_hbox, TRUE);

    /* 1. Scrollable left navigation rail (21 destinations + 6 aux dialogs) */
    app->rail_scroll = gtk_scrolled_window_new();
    gtk_scrolled_window_set_policy(GTK_SCROLLED_WINDOW(app->rail_scroll), GTK_POLICY_NEVER, GTK_POLICY_AUTOMATIC);
    gtk_widget_add_css_class(app->rail_scroll, "brulion-rail");

    app->rail_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 3);
    brulion_shell_set_a11y(app->rail_box, "Navigation rail", "Switch between all 21 Brulion destinations and 6 auxiliary dialogs");

    size_t dcount = 0u;
    const BrulionDestinationSpec *dspecs = brulion_gtk_destinations(&dcount);
    for (size_t i = 0u; i < dcount; ++i) {
        GtkWidget *btn = gtk_button_new_from_icon_name(dspecs[i].icon_name);
        const char *lbl = brulion_gtk_destination_label(&dspecs[i], app->ctrl.locale);
        gtk_widget_set_tooltip_text(btn, lbl);
        brulion_shell_set_a11y(btn, lbl, brulion_gtk_destination_a11y(&dspecs[i], app->ctrl.locale));
        g_object_set_data(G_OBJECT(btn), "brulion-dest-id", (gpointer)dspecs[i].id);
        if (strcmp(dspecs[i].id, app->ctrl.active_destination) == 0) {
            gtk_widget_add_css_class(btn, "active-destination");
        }
        g_signal_connect(btn, "clicked", G_CALLBACK(on_dest_btn_clicked), app);
        gtk_box_append(GTK_BOX(app->rail_box), btn);
        app->rail_buttons[i] = btn;
    }

    gtk_box_append(GTK_BOX(app->rail_box), gtk_separator_new(GTK_ORIENTATION_HORIZONTAL));

    size_t acount = 0u;
    const BrulionAuxViewSpec *aspecs = brulion_gtk_aux_views(&acount);
    for (size_t i = 0u; i < acount; ++i) {
        GtkWidget *btn = gtk_button_new_from_icon_name(aspecs[i].icon_name);
        const char *lbl = brulion_gtk_aux_view_label(&aspecs[i], app->ctrl.locale);
        gtk_widget_set_tooltip_text(btn, lbl);
        brulion_shell_set_a11y(btn, lbl, brulion_gtk_aux_view_a11y(&aspecs[i], app->ctrl.locale));
        g_object_set_data(G_OBJECT(btn), "brulion-aux-id", (gpointer)aspecs[i].id);
        g_signal_connect(btn, "clicked", G_CALLBACK(on_aux_btn_clicked), app);
        gtk_box_append(GTK_BOX(app->rail_box), btn);
        app->aux_buttons[i] = btn;
    }

    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(app->rail_scroll), app->rail_box);
    gtk_box_append(GTK_BOX(workspace_hbox), app->rail_scroll);

    /* 2. AdwNavigationSplitView (Page Tree + Content Stack) */
    app->nav_split = ADW_NAVIGATION_SPLIT_VIEW(adw_navigation_split_view_new());
    gtk_widget_set_hexpand(GTK_WIDGET(app->nav_split), TRUE);
    adw_navigation_split_view_set_min_sidebar_width(app->nav_split, 180.0);
    adw_navigation_split_view_set_max_sidebar_width(app->nav_split, 280.0);
    adw_navigation_split_view_set_show_content(app->nav_split, TRUE);

    GtkWidget *tree_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 8);
    gtk_widget_add_css_class(tree_box, "brulion-tree");
    app->sidebar_search = GTK_SEARCH_ENTRY(gtk_search_entry_new());
    gtk_editable_set_text(GTK_EDITABLE(app->sidebar_search), "");
    brulion_shell_set_a11y(GTK_WIDGET(app->sidebar_search), "Quick vault search", "Searches vault notes and shows hits in Inspector");
    g_signal_connect(app->sidebar_search, "search-changed", G_CALLBACK(on_sidebar_search_changed), app);
    gtk_box_append(GTK_BOX(tree_box), GTK_WIDGET(app->sidebar_search));

    app->page_list = GTK_LIST_BOX(gtk_list_box_new());
    brulion_shell_set_a11y(GTK_WIDGET(app->page_list), "Vault page tree", "Lists pages from Blood tree.list RPC");
    g_signal_connect(app->page_list, "row-activated", G_CALLBACK(on_tree_row_activated), app);
    GtkWidget *tree_scroll = gtk_scrolled_window_new();
    gtk_widget_set_vexpand(tree_scroll, TRUE);
    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(tree_scroll), GTK_WIDGET(app->page_list));
    gtk_box_append(GTK_BOX(tree_box), tree_scroll);

    AdwNavigationPage *sidebar_page = adw_navigation_page_new(tree_box, "Pages");
    adw_navigation_split_view_set_sidebar(app->nav_split, sidebar_page);

    /* 3. Content toolbar + Banners + 21-view GtkStack + Right Inspector */
    app->inspector_split = ADW_OVERLAY_SPLIT_VIEW(adw_overlay_split_view_new());
    adw_overlay_split_view_set_sidebar_position(app->inspector_split, GTK_PACK_END);
    adw_overlay_split_view_set_collapsed(app->inspector_split, TRUE);
    adw_overlay_split_view_set_show_sidebar(app->inspector_split, FALSE);

    GtkWidget *content_toolbar = adw_toolbar_view_new();
    gtk_widget_add_css_class(content_toolbar, "brulion-content");
    app->header_bar = adw_header_bar_new();

    app->palette_btn = gtk_button_new_from_icon_name("system-search-symbolic");
    gtk_widget_set_tooltip_text(app->palette_btn, "Command palette (Ctrl+K)");
    brulion_shell_set_a11y(app->palette_btn, "Command palette", "Open quick switcher (Ctrl+K)");
    g_signal_connect(app->palette_btn, "clicked", G_CALLBACK(on_palette_btn_clicked), app);
    adw_header_bar_pack_start(ADW_HEADER_BAR(app->header_bar), app->palette_btn);

    app->vim_toggle_btn = gtk_button_new_with_label("VIM");
    gtk_widget_set_tooltip_text(app->vim_toggle_btn, "Toggle Vim mode (vim.feed)");
    brulion_shell_set_a11y(app->vim_toggle_btn, "Toggle Vim mode", "Show or hide Vim command bar backed by vim.feed");
    g_signal_connect(app->vim_toggle_btn, "clicked", G_CALLBACK(on_vim_btn_clicked), app);
    adw_header_bar_pack_end(ADW_HEADER_BAR(app->header_bar), app->vim_toggle_btn);

    app->theme_btn = gtk_button_new_from_icon_name("weather-clear-night-symbolic");
    gtk_widget_set_tooltip_text(app->theme_btn, "Toggle Nocny 2 / Papier 2 (Ctrl+Shift+T)");
    brulion_shell_set_a11y(app->theme_btn, "Toggle theme", "Switch between Nocny 2 dark and Papier 2 light");
    g_signal_connect(app->theme_btn, "clicked", G_CALLBACK(on_theme_btn_clicked), app);
    adw_header_bar_pack_end(ADW_HEADER_BAR(app->header_bar), app->theme_btn);

    app->focus_btn = gtk_button_new_from_icon_name("view-fullscreen-symbolic");
    gtk_widget_set_tooltip_text(app->focus_btn, "Focus Mode (F11)");
    brulion_shell_set_a11y(app->focus_btn, "Focus Mode", "Toggle distraction-free writing mode (F11)");
    g_signal_connect(app->focus_btn, "clicked", G_CALLBACK(on_focus_btn_clicked), app);
    adw_header_bar_pack_end(ADW_HEADER_BAR(app->header_bar), app->focus_btn);

    app->save_btn = gtk_button_new_with_label("Save");
    gtk_widget_add_css_class(app->save_btn, "brulion-accent-button");
    brulion_shell_set_a11y(app->save_btn, "Save note", "Persist active note via page.write (Ctrl+S)");
    g_signal_connect(app->save_btn, "clicked", G_CALLBACK(on_save_clicked), app);
    adw_header_bar_pack_end(ADW_HEADER_BAR(app->header_bar), app->save_btn);

    app->inspector_btn = gtk_button_new_from_icon_name("sidebar-show-right-symbolic");
    gtk_widget_set_tooltip_text(app->inspector_btn, "Toggle Inspector");
    brulion_shell_set_a11y(app->inspector_btn, "Toggle Inspector", "Show or hide events and search inspector pane");
    g_signal_connect(app->inspector_btn, "clicked", G_CALLBACK(on_inspector_btn_clicked), app);
    adw_header_bar_pack_end(ADW_HEADER_BAR(app->header_bar), app->inspector_btn);

    GMenu *compact_menu = g_menu_new();
    g_menu_append(compact_menu, "Toggle theme", "app.toggle-theme");
    g_menu_append(compact_menu, "Focus Mode", "app.focus-mode");
    g_menu_append(compact_menu, "Toggle Vim mode", "app.toggle-vim");
    app->mobile_menu_btn = gtk_menu_button_new();
    gtk_menu_button_set_icon_name(GTK_MENU_BUTTON(app->mobile_menu_btn), "view-more-symbolic");
    gtk_menu_button_set_menu_model(GTK_MENU_BUTTON(app->mobile_menu_btn), G_MENU_MODEL(compact_menu));
    g_object_unref(compact_menu);
    gtk_widget_set_tooltip_text(app->mobile_menu_btn, "More actions");
    brulion_shell_set_a11y(app->mobile_menu_btn, "More actions", "Toggle theme, Focus Mode, or Vim mode");
    gtk_widget_set_visible(app->mobile_menu_btn, FALSE);
    adw_header_bar_pack_end(ADW_HEADER_BAR(app->header_bar), app->mobile_menu_btn);

    adw_toolbar_view_add_top_bar(ADW_TOOLBAR_VIEW(content_toolbar), app->header_bar);

    GtkWidget *center_vbox = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
    app->tcb_banner = ADW_BANNER(
        adw_banner_new("E2EE & lock RPCs delegate fail-closed to audited Rust FFI (delegate_rust_ffi)")
    );
    adw_banner_set_revealed(app->tcb_banner, TRUE);
    gtk_widget_add_css_class(GTK_WIDGET(app->tcb_banner), "brulion-tcb-banner");
    gtk_box_append(GTK_BOX(center_vbox), GTK_WIDGET(app->tcb_banner));

    app->host_banner = ADW_BANNER(adw_banner_new(""));
    adw_banner_set_revealed(app->host_banner, FALSE);
    gtk_widget_add_css_class(GTK_WIDGET(app->host_banner), "brulion-host-banner");
    gtk_box_append(GTK_BOX(center_vbox), GTK_WIDGET(app->host_banner));

    app->view_stack = GTK_STACK(gtk_stack_new());
    gtk_widget_set_vexpand(GTK_WIDGET(app->view_stack), TRUE);
    gtk_widget_set_hexpand(GTK_WIDGET(app->view_stack), TRUE);

    brulion_views_build_notes(app);
    brulion_views_build_knowledge(app);
    brulion_views_build_code_ext(app);
    brulion_views_build_settings(app);

    gtk_box_append(GTK_BOX(center_vbox), GTK_WIDGET(app->view_stack));
    adw_toolbar_view_set_content(ADW_TOOLBAR_VIEW(content_toolbar), center_vbox);

    GtkWidget *inspector_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 8);
    gtk_widget_add_css_class(inspector_box, "brulion-inspector");
    app->inspector_label = GTK_LABEL(gtk_label_new("Events & Backlinks"));
    gtk_label_set_wrap(app->inspector_label, TRUE);
    gtk_label_set_wrap_mode(app->inspector_label, PANGO_WRAP_WORD_CHAR);
    gtk_label_set_xalign(app->inspector_label, 0.0f);
    GtkWidget *inspector_scroll = gtk_scrolled_window_new();
    gtk_scrolled_window_set_policy(GTK_SCROLLED_WINDOW(inspector_scroll), GTK_POLICY_NEVER, GTK_POLICY_AUTOMATIC);
    gtk_widget_set_vexpand(inspector_scroll, TRUE);
    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(inspector_scroll), GTK_WIDGET(app->inspector_label));
    gtk_box_append(GTK_BOX(inspector_box), inspector_scroll);

    adw_overlay_split_view_set_content(app->inspector_split, content_toolbar);
    adw_overlay_split_view_set_sidebar(app->inspector_split, inspector_box);

    AdwNavigationPage *content_page = adw_navigation_page_new(GTK_WIDGET(app->inspector_split), "Workspace");
    adw_navigation_split_view_set_content(app->nav_split, content_page);
    gtk_box_append(GTK_BOX(workspace_hbox), GTK_WIDGET(app->nav_split));

    /* 4. Status bar (26px) */
    app->statusbar = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
    gtk_widget_add_css_class(app->statusbar, "brulion-statusbar");
    app->status_label = GTK_LABEL(gtk_label_new("Initializing Brulion Blood C-ABI…"));
    gtk_label_set_xalign(app->status_label, 0.0f);
    gtk_label_set_ellipsize(app->status_label, PANGO_ELLIPSIZE_END);
    gtk_widget_set_hexpand(GTK_WIDGET(app->status_label), TRUE);
    gtk_box_append(GTK_BOX(app->statusbar), GTK_WIDGET(app->status_label));

    gtk_box_append(GTK_BOX(app->window_root), workspace_hbox);
    gtk_box_append(GTK_BOX(app->window_root), app->statusbar);
    adw_application_window_set_content(app->window, app->window_root);

    /* Responsive mobile breakpoint: collapse page tree and compact header bar below 680sp (e.g. 412x915) */
    AdwBreakpoint *compact_bp = adw_breakpoint_new(adw_breakpoint_condition_parse("max-width: 680sp"));
    GValue true_val = G_VALUE_INIT;
    g_value_init(&true_val, G_TYPE_BOOLEAN);
    g_value_set_boolean(&true_val, TRUE);
    GValue false_val = G_VALUE_INIT;
    g_value_init(&false_val, G_TYPE_BOOLEAN);
    g_value_set_boolean(&false_val, FALSE);

    adw_breakpoint_add_setter(compact_bp, G_OBJECT(app->nav_split), "collapsed", &true_val);
    adw_breakpoint_add_setter(compact_bp, G_OBJECT(app->header_bar), "show-title", &false_val);
    adw_breakpoint_add_setter(compact_bp, G_OBJECT(app->vim_toggle_btn), "visible", &false_val);
    adw_breakpoint_add_setter(compact_bp, G_OBJECT(app->theme_btn), "visible", &false_val);
    adw_breakpoint_add_setter(compact_bp, G_OBJECT(app->focus_btn), "visible", &false_val);
    adw_breakpoint_add_setter(compact_bp, G_OBJECT(app->mobile_menu_btn), "visible", &true_val);
    GValue dec_val = G_VALUE_INIT;
    g_value_init(&dec_val, G_TYPE_STRING);
    g_value_set_string(&dec_val, ":close");
    adw_breakpoint_add_setter(compact_bp, G_OBJECT(app->header_bar), "decoration-layout", &dec_val);

    g_value_unset(&dec_val);
    g_value_unset(&true_val);
    g_value_unset(&false_val);
    adw_application_window_add_breakpoint(app->window, compact_bp);

    /* Bootstrap live Blood session & verify fail-closed Rust Crypto TCB */
    if (brulion_gtk_controller_open_memory(&app->ctrl) == BRULION_BLOOD_STATUS_OK) {
        if (app->seed_vault_on_activate) {
            BrulionRpcResult r;
            (void)brulion_gtk_controller_vault_create(&app->ctrl, "/brulion-gtk4", &r);
            brulion_rpc_result_free(&r);

            const char *seed =
                "# Brulion GTK4\n\n"
                "- [ ] Review Nocny 2 (#000000 / #ff7a66) & Papier 2 (#fbfcfd / #b8461c)\n"
                "- [ ] Sprawdzić polskie znaki: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ\n";
            (void)brulion_gtk_controller_page_create(&app->ctrl, "Welcome.md", seed, &r);
            brulion_rpc_result_free(&r);

            app->suppress_editor_dirty = true;
            gtk_text_buffer_set_text(app->editor_buffer, seed, -1);
            app->suppress_editor_dirty = false;
            app->editor_dirty = false;
        }

        BrulionRpcResult tcb_detail;
        bool tcb_ok = brulion_gtk_controller_verify_crypto_tcb(&app->ctrl, &tcb_detail);
        if (tcb_ok) {
            gtk_widget_add_css_class(GTK_WIDGET(app->tcb_banner), "tcb-verified");
            if (brulion_gtk_controller_rust_ffi_attached(&app->ctrl)) {
                adw_banner_set_title(
                    app->tcb_banner,
                    "Audited Rust FFI active: encryption.* & lock.* routed to libbrulion_platform_ffi (raw Blood fails closed)"
                );
                brulion_shell_append_log(app, "Hybrid TCB active: Rust FFI attached, raw Blood fails closed (delegate_rust_ffi)");
            } else {
                brulion_shell_append_log(app, "Crypto TCB verified fail-closed (delegate_rust_ffi)");
            }
        }
        brulion_rpc_result_free(&tcb_detail);

        brulion_shell_refresh_tree(app);
        brulion_shell_drain_events(app);
    }

    (void)brulion_shell_navigate(app, "page");
    brulion_shell_apply_theme(app, true);
    brulion_shell_update_status_bar(app, "Ready");
}

void brulion_shell_shutdown(BrulionAppState *app) {
    if (app == NULL) {
        return;
    }
    if (app->active_quit_dialog != NULL) {
        gtk_window_destroy(app->active_quit_dialog);
        app->active_quit_dialog = NULL;
    }
    if (app->active_palette_dialog != NULL) {
        gtk_window_destroy(app->active_palette_dialog);
        app->active_palette_dialog = NULL;
    }
    if (app->active_aux_dialog != NULL) {
        gtk_window_destroy(app->active_aux_dialog);
        app->active_aux_dialog = NULL;
    }
    (void)brulion_gtk_controller_close(&app->ctrl);
}

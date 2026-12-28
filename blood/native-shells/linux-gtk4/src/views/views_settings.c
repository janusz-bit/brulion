/*
 * Brulion Linux GTK4 Shell — Settings View (all 20 canonical SettingsSectionId sections)
 */

#include "brulion_views.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void update_i18n_preview(BrulionAppState *app) {
    if (app->i18n_preview_label == NULL) {
        return;
    }
    const char *loc = app->ctrl.locale;
    static const uint64_t kCounts[5] = {1u, 2u, 5u, 12u, 23u};
    char buf[512];
    size_t pos = 0u;
    int hdr = snprintf(buf, sizeof(buf), "Blood i18n (%s): ", loc);
    if (hdr > 0) {
        pos = (size_t)hdr;
    }
    for (size_t i = 0u; i < 5u; ++i) {
        char *tr = NULL;
        if (brulion_gtk_i18n_translate(loc, "count.tasks", kCounts[i], true, &tr) == BRULION_BLOOD_STATUS_OK
            && tr != NULL) {
            int n = snprintf(buf + pos, sizeof(buf) - pos, "%s%s", i > 0u ? " · " : "", tr);
            if (n > 0 && pos + (size_t)n < sizeof(buf)) {
                pos += (size_t)n;
            }
        }
        free(tr);
    }
    gtk_label_set_text(app->i18n_preview_label, buf);
}

static gboolean on_theme_switch_state_set(GtkSwitch *sw, gboolean state, gpointer user_data) {
    (void)sw;
    BrulionAppState *app = (BrulionAppState *)user_data;
    brulion_shell_apply_theme(app, state ? true : false);
    return FALSE;
}

static gboolean on_vim_switch_state_set(GtkSwitch *sw, gboolean state, gpointer user_data) {
    (void)sw;
    BrulionAppState *app = (BrulionAppState *)user_data;
    brulion_shell_set_vim_mode(app, state ? true : false);
    return FALSE;
}

static gboolean on_focus_switch_state_set(GtkSwitch *sw, gboolean state, gpointer user_data) {
    (void)sw;
    BrulionAppState *app = (BrulionAppState *)user_data;
    brulion_shell_set_focus_mode(app, state ? true : false);
    return FALSE;
}

static void on_locale_btn_clicked(GtkButton *btn, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    const char *loc = (const char *)g_object_get_data(G_OBJECT(btn), "brulion-locale");
    if (loc != NULL) {
        (void)brulion_shell_apply_locale(app, loc);
        update_i18n_preview(app);
    }
}

static void on_verify_tcb_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    BrulionRpcResult detail;
    bool ok = brulion_gtk_controller_verify_crypto_tcb(&app->ctrl, &detail);
    int idx = 9; /* security */
    if (app->settings_status_labels[idx] != NULL) {
        if (ok && brulion_gtk_controller_rust_ffi_attached(&app->ctrl)) {
            gtk_label_set_text(
                app->settings_status_labels[idx],
                "Hybrid TCB verified: encryption.* & lock.* routed to audited Rust FFI; raw Blood still returns delegate_rust_ffi."
            );
        } else if (ok) {
            gtk_label_set_text(
                app->settings_status_labels[idx],
                "Verified fail-closed: encryption.status & lock.status both returned delegate_rust_ffi."
            );
        } else {
            gtk_label_set_text(
                app->settings_status_labels[idx],
                "UNVERIFIED: expected delegate_rust_ffi from raw Blood and live lock.status when Rust FFI is attached."
            );
        }
    }
    if (app->tcb_banner != NULL) {
        if (ok) {
            gtk_widget_add_css_class(GTK_WIDGET(app->tcb_banner), "tcb-verified");
        } else {
            gtk_widget_remove_css_class(GTK_WIDGET(app->tcb_banner), "tcb-verified");
        }
    }
    brulion_shell_update_status_bar(app, ok ? "TCB verified" : "TCB unverified");
    brulion_rpc_result_free(&detail);
}

static void on_settings_host_probe_clicked(GtkButton *btn, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    size_t idx = (size_t)GPOINTER_TO_SIZE(g_object_get_data(G_OBJECT(btn), "brulion-sec-idx"));
    size_t count = 0u;
    const BrulionSettingsSectionSpec *secs = brulion_gtk_settings_sections(&count);
    if (idx >= count || secs[idx].probe_host_command == NULL) {
        return;
    }

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_host_call(&app->ctrl, secs[idx].probe_host_command, "{}", &res);
    const char *fc = brulion_gtk_classify_fail_closed(&res);
    char msg[512];
    if (fc != NULL) {
        (void)snprintf(
            msg,
            sizeof(msg),
            "Honest fail-closed: %s -> %s (status=%u)",
            secs[idx].probe_host_command,
            fc,
            st
        );
    } else if (res.json != NULL) {
        (void)snprintf(msg, sizeof(msg), "%s", res.json);
    } else {
        (void)snprintf(msg, sizeof(msg), "host_call %s returned status=%u", secs[idx].probe_host_command, st);
    }
    if (app->settings_status_labels[idx] != NULL) {
        gtk_label_set_text(app->settings_status_labels[idx], msg);
    }
    brulion_shell_update_host_banner(app);
    brulion_shell_append_log(app, msg);
    brulion_rpc_result_free(&res);
}

static void on_reminders_probe_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    BrulionRpcResult res;
    (void)brulion_gtk_controller_ui_action(
        &app->ctrl,
        "{\"action\":\"reminders_next_due\",\"now_epoch_sec\":1766879000}",
        &res
    );
    if (app->settings_status_labels[10] != NULL && res.json != NULL) {
        gtk_label_set_text(app->settings_status_labels[10], res.json);
    }
    brulion_rpc_result_free(&res);
}

static void on_settings_row_selected(GtkListBox *box, GtkListBoxRow *row, gpointer user_data) {
    (void)box;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (row == NULL) {
        return;
    }
    const char *sec_id = (const char *)g_object_get_data(G_OBJECT(row), "brulion-settings-id");
    if (sec_id != NULL) {
        (void)brulion_shell_select_settings(app, sec_id);
    }
}

void brulion_views_build_settings(BrulionAppState *app) {
    GtkWidget *root = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 0);
    gtk_widget_set_vexpand(root, TRUE);
    gtk_widget_set_hexpand(root, TRUE);

    /* Left settings section navigation (all 20 sections) */
    GtkWidget *nav_scroll = gtk_scrolled_window_new();
    gtk_scrolled_window_set_policy(GTK_SCROLLED_WINDOW(nav_scroll), GTK_POLICY_NEVER, GTK_POLICY_AUTOMATIC);
    gtk_widget_add_css_class(nav_scroll, "brulion-settings-nav");

    app->settings_nav = GTK_LIST_BOX(gtk_list_box_new());
    gtk_list_box_set_selection_mode(app->settings_nav, GTK_SELECTION_SINGLE);
    brulion_shell_set_a11y(GTK_WIDGET(app->settings_nav), "Settings sections", "Navigate all 20 canonical Brulion settings sections");
    g_signal_connect(app->settings_nav, "row-selected", G_CALLBACK(on_settings_row_selected), app);

    app->settings_stack = GTK_STACK(gtk_stack_new());
    gtk_widget_set_hexpand(GTK_WIDGET(app->settings_stack), TRUE);
    gtk_widget_set_vexpand(GTK_WIDGET(app->settings_stack), TRUE);

    size_t count = 0u;
    const BrulionSettingsSectionSpec *secs = brulion_gtk_settings_sections(&count);
    for (size_t i = 0u; i < count; ++i) {
        const BrulionSettingsSectionSpec *s = &secs[i];

        /* Sidebar row */
        GtkWidget *row_box = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
        GtkWidget *ico = gtk_image_new_from_icon_name(s->icon_name);
        GtkWidget *row_lbl = gtk_label_new(brulion_gtk_settings_label(s, app->ctrl.locale));
        gtk_label_set_xalign(GTK_LABEL(row_lbl), 0.0f);
        gtk_box_append(GTK_BOX(row_box), ico);
        gtk_box_append(GTK_BOX(row_box), row_lbl);

        GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
        gtk_list_box_row_set_child(row, row_box);
        g_object_set_data(G_OBJECT(row), "brulion-settings-id", (gpointer)s->id);
        brulion_shell_set_a11y(
            GTK_WIDGET(row),
            brulion_gtk_settings_label(s, app->ctrl.locale),
            brulion_gtk_settings_desc(s, app->ctrl.locale)
        );
        gtk_list_box_append(app->settings_nav, GTK_WIDGET(row));

        /* Detail page */
        GtkWidget *scroll = gtk_scrolled_window_new();
        GtkWidget *page = gtk_box_new(GTK_ORIENTATION_VERTICAL, 12);
        gtk_widget_set_margin_top(page, 18);
        gtk_widget_set_margin_bottom(page, 18);
        gtk_widget_set_margin_start(page, 22);
        gtk_widget_set_margin_end(page, 22);

        GtkWidget *title = gtk_label_new(brulion_gtk_settings_label(s, app->ctrl.locale));
        gtk_widget_add_css_class(title, "brulion-view-title");
        gtk_label_set_xalign(GTK_LABEL(title), 0.0f);
        app->settings_title_labels[i] = GTK_LABEL(title);
        gtk_box_append(GTK_BOX(page), title);

        GtkWidget *desc = gtk_label_new(brulion_gtk_settings_desc(s, app->ctrl.locale));
        gtk_widget_add_css_class(desc, "brulion-muted");
        gtk_label_set_wrap(GTK_LABEL(desc), TRUE);
        gtk_label_set_xalign(GTK_LABEL(desc), 0.0f);
        app->settings_desc_labels[i] = GTK_LABEL(desc);
        gtk_box_append(GTK_BOX(page), desc);

        /* Section-specific interactive controls */
        if (strcmp(s->id, "appearance") == 0) {
            GtkWidget *r = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 12);
            GtkWidget *lbl = gtk_label_new("Dark surface (Nocny 2 #000000 / Papier 2 #fbfcfd)");
            gtk_widget_set_hexpand(lbl, TRUE);
            gtk_label_set_xalign(GTK_LABEL(lbl), 0.0f);
            app->theme_switch = GTK_SWITCH(gtk_switch_new());
            gtk_switch_set_active(app->theme_switch, app->ctrl.dark_theme ? TRUE : FALSE);
            brulion_shell_set_a11y(GTK_WIDGET(app->theme_switch), "Dark theme toggle", "Switches between Nocny 2 dark and Papier 2 light");
            g_signal_connect(app->theme_switch, "state-set", G_CALLBACK(on_theme_switch_state_set), app);
            gtk_box_append(GTK_BOX(r), lbl);
            gtk_box_append(GTK_BOX(r), GTK_WIDGET(app->theme_switch));
            gtk_box_append(GTK_BOX(page), r);
        } else if (strcmp(s->id, "editor") == 0) {
            GtkWidget *r = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 12);
            GtkWidget *lbl = gtk_label_new("Vim mode (backed by Blood vim.feed RPC)");
            gtk_widget_set_hexpand(lbl, TRUE);
            gtk_label_set_xalign(GTK_LABEL(lbl), 0.0f);
            app->vim_switch = GTK_SWITCH(gtk_switch_new());
            gtk_switch_set_active(app->vim_switch, app->ctrl.vim_mode ? TRUE : FALSE);
            brulion_shell_set_a11y(GTK_WIDGET(app->vim_switch), "Vim mode toggle", "Enables Vim key bar backed by vim.feed");
            g_signal_connect(app->vim_switch, "state-set", G_CALLBACK(on_vim_switch_state_set), app);
            gtk_box_append(GTK_BOX(r), lbl);
            gtk_box_append(GTK_BOX(r), GTK_WIDGET(app->vim_switch));
            gtk_box_append(GTK_BOX(page), r);
        } else if (strcmp(s->id, "layout") == 0) {
            GtkWidget *r = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 12);
            GtkWidget *lbl = gtk_label_new("Focus Mode (F11)");
            gtk_widget_set_hexpand(lbl, TRUE);
            gtk_label_set_xalign(GTK_LABEL(lbl), 0.0f);
            app->focus_switch = GTK_SWITCH(gtk_switch_new());
            gtk_switch_set_active(app->focus_switch, app->ctrl.focus_mode ? TRUE : FALSE);
            brulion_shell_set_a11y(GTK_WIDGET(app->focus_switch), "Focus Mode toggle", "Hides navigation chrome for distraction-free writing");
            g_signal_connect(app->focus_switch, "state-set", G_CALLBACK(on_focus_switch_state_set), app);
            gtk_box_append(GTK_BOX(r), lbl);
            gtk_box_append(GTK_BOX(r), GTK_WIDGET(app->focus_switch));
            gtk_box_append(GTK_BOX(page), r);
        } else if (strcmp(s->id, "language") == 0) {
            GtkWidget *row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
            static const char *const kLocs[3] = {"en", "pl", "de"};
            static const char *const kNames[3] = {"English (EN)", "Polski (PL)", "Deutsch (DE)"};
            for (size_t k = 0u; k < 3u; ++k) {
                GtkWidget *b = gtk_button_new_with_label(kNames[k]);
                g_object_set_data(G_OBJECT(b), "brulion-locale", (gpointer)kLocs[k]);
                g_signal_connect(b, "clicked", G_CALLBACK(on_locale_btn_clicked), app);
                gtk_box_append(GTK_BOX(row), b);
            }
            gtk_box_append(GTK_BOX(page), row);
            gtk_box_append(GTK_BOX(page), brulion_view_make_output_card("Blood i18n ready", &app->i18n_preview_label));
            update_i18n_preview(app);
        } else if (strcmp(s->id, "security") == 0) {
            GtkWidget *btn = gtk_button_new_with_label("Re-verify Rust TCB fail-closed delegation");
            g_signal_connect(btn, "clicked", G_CALLBACK(on_verify_tcb_clicked), app);
            gtk_box_append(GTK_BOX(page), btn);
        } else if (strcmp(s->id, "reminders") == 0) {
            GtkWidget *btn = gtk_button_new_with_label("Check next due reminder (ui_action)");
            g_signal_connect(btn, "clicked", G_CALLBACK(on_reminders_probe_clicked), app);
            gtk_box_append(GTK_BOX(page), btn);
        } else if (s->android_only) {
            GtkWidget *info = gtk_box_new(GTK_ORIENTATION_VERTICAL, 4);
            gtk_widget_add_css_class(info, "brulion-android-only");
            GtkWidget *il = gtk_label_new(
                "Android-only section: exact AlarmManager alarms, Storage Access Framework (SAF), "
                "ShareActivity, camera scanning, and home widgets are not available in Linux GTK4."
            );
            gtk_label_set_wrap(GTK_LABEL(il), TRUE);
            gtk_label_set_xalign(GTK_LABEL(il), 0.0f);
            gtk_box_append(GTK_BOX(info), il);
            gtk_box_append(GTK_BOX(page), info);
        }

        if (s->probe_host_command != NULL) {
            char btext[128];
            (void)snprintf(btext, sizeof(btext), "Probe host command: %s", s->probe_host_command);
            GtkWidget *pbtn = gtk_button_new_with_label(btext);
            g_object_set_data(G_OBJECT(pbtn), "brulion-sec-idx", GSIZE_TO_POINTER(i));
            g_signal_connect(pbtn, "clicked", G_CALLBACK(on_settings_host_probe_clicked), app);
            gtk_box_append(GTK_BOX(page), pbtn);
        }

        gtk_box_append(
            GTK_BOX(page),
            brulion_view_make_output_card(s->android_only ? "Platform: Linux (Android controls disabled honestly)" : "Ready", &app->settings_status_labels[i])
        );

        gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(scroll), page);
        gtk_stack_add_named(app->settings_stack, scroll, s->id);
    }

    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(nav_scroll), GTK_WIDGET(app->settings_nav));
    gtk_box_append(GTK_BOX(root), nav_scroll);
    gtk_box_append(GTK_BOX(root), GTK_WIDGET(app->settings_stack));

    GtkListBoxRow *first = gtk_list_box_get_row_at_index(app->settings_nav, 0);
    if (first != NULL) {
        gtk_list_box_select_row(app->settings_nav, first);
    }

    gtk_stack_add_named(app->view_stack, root, "settings");
}

void brulion_views_refresh_settings(BrulionAppState *app, const char *section_id) {
    if (app->settings_stack == NULL || section_id == NULL) {
        return;
    }
    gtk_stack_set_visible_child_name(app->settings_stack, section_id);
    if (strcmp(section_id, "language") == 0) {
        update_i18n_preview(app);
    } else if (strcmp(section_id, "security") == 0 && app->settings_status_labels[9] != NULL) {
        if (app->ctrl.crypto_tcb_verified && brulion_gtk_controller_rust_ffi_attached(&app->ctrl)) {
            gtk_label_set_text(
                app->settings_status_labels[9],
                "Hybrid TCB verified: encryption.* & lock.* routed to audited Rust FFI; raw Blood fails closed."
            );
        } else {
            gtk_label_set_text(
                app->settings_status_labels[9],
                app->ctrl.crypto_tcb_verified
                    ? "Verified fail-closed: encryption.status & lock.status -> delegate_rust_ffi."
                    : "UNVERIFIED (fail-closed)"
            );
        }
    }
}

void brulion_views_retranslate_settings(BrulionAppState *app) {
    size_t count = 0u;
    const BrulionSettingsSectionSpec *secs = brulion_gtk_settings_sections(&count);
    for (size_t i = 0u; i < count; ++i) {
        if (app->settings_title_labels[i] != NULL) {
            gtk_label_set_text(
                app->settings_title_labels[i],
                brulion_gtk_settings_label(&secs[i], app->ctrl.locale)
            );
        }
        if (app->settings_desc_labels[i] != NULL) {
            gtk_label_set_text(
                app->settings_desc_labels[i],
                brulion_gtk_settings_desc(&secs[i], app->ctrl.locale)
            );
        }
    }
    update_i18n_preview(app);
}

/*
 * Brulion Linux Desktop Native Shell — GTK4 + Libadwaita
 *
 * Implements the Nocny 2 / Papier 2 responsive 3-pane workspace:
 *   Left Navigation Rail (all 13 canonical Brulion destinations)
 *   + AdwNavigationSplitView (Page Tree sidebar + Search + Markdown GtkTextView)
 *   + AdwOverlaySplitView (collapsible 300px Inspector pane)
 *   + Fail-closed Rust-TCB E2EE AdwBanner
 *   + 26px Layer-0 Status Bar
 */

#include "brulion_gtk_controller.h"

#include <adwaita.h>
#include <gtk/gtk.h>
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct DestinationSpec {
    const char *key;
    const char *label;
    const char *icon_name;
} DestinationSpec;

static const DestinationSpec kDestinations[13] = {
    {"notes", "Notes", "document-edit-symbolic"},
    {"journal", "Journal", "x-office-calendar-symbolic"},
    {"calendar", "Calendar", "office-calendar-symbolic"},
    {"tasks", "Tasks", "checkbox-checked-symbolic"},
    {"habits", "Habits", "starred-symbolic"},
    {"flashcards", "Flashcards", "view-paged-symbolic"},
    {"gym", "Gym", "media-playback-start-symbolic"},
    {"graph", "Graph", "network-workgroup-symbolic"},
    {"canvas", "Canvas", "applications-graphics-symbolic"},
    {"bases", "Bases", "view-grid-symbolic"},
    {"code", "Code", "utilities-terminal-symbolic"},
    {"search", "Search", "system-search-symbolic"},
    {"settings", "Settings", "emblem-system-symbolic"},
};

typedef struct BrulionAppState {
    BrulionGtkController ctrl;
    AdwApplicationWindow *window;
    GtkWidget *rail_buttons[13];
    GtkListBox *page_list;
    GtkSearchEntry *search_entry;
    GtkTextView *editor_view;
    GtkTextBuffer *editor_buffer;
    AdwOverlaySplitView *inspector_split;
    AdwBanner *crypto_banner;
    GtkLabel *status_label;
    GtkLabel *inspector_label;
} BrulionAppState;

static void update_status_bar(BrulionAppState *app, const char *note) {
    char buf[512];
    (void)snprintf(
        buf,
        sizeof(buf),
        "Brulion GTK4 · %s · Vault: %s · Rev %" PRIu64 " · Crypto TCB: %s%s%s",
        app->ctrl.active_destination,
        app->ctrl.active_vault_path[0] != '\0' ? app->ctrl.active_vault_path : "(none)",
        app->ctrl.persistence_rev,
        app->ctrl.crypto_tcb_verified ? "Rust FFI verified" : "UNVERIFIED (fail-closed)",
        note != NULL && note[0] != '\0' ? " · " : "",
        note != NULL ? note : ""
    );
    gtk_label_set_text(app->status_label, buf);
}

static void drain_events_to_inspector(BrulionAppState *app) {
    BrulionRpcResult ev;
    if (brulion_gtk_controller_poll_events(&app->ctrl, &ev) == BRULION_BLOOD_STATUS_OK) {
        if (ev.json != NULL && ev.len > 2u) {
            gtk_label_set_text(app->inspector_label, ev.json);
        }
    }
    brulion_rpc_result_free(&ev);
}

static void refresh_tree_rows(BrulionAppState *app) {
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
        gtk_list_box_append(app->page_list, row_lbl);
    }
    brulion_rpc_result_free(&tree);
}

static void on_destination_clicked(GtkButton *btn, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    const char *dest_key = (const char *)g_object_get_data(G_OBJECT(btn), "brulion-dest-key");
    if (dest_key == NULL) {
        return;
    }

    for (size_t i = 0u; i < 13u; ++i) {
        if (strcmp(kDestinations[i].key, dest_key) == 0) {
            gtk_widget_add_css_class(app->rail_buttons[i], "active-destination");
        } else {
            gtk_widget_remove_css_class(app->rail_buttons[i], "active-destination");
        }
    }
    (void)snprintf(app->ctrl.active_destination, sizeof(app->ctrl.active_destination), "%s", dest_key);

    if (strcmp(dest_key, "search") == 0) {
        gtk_widget_grab_focus(GTK_WIDGET(app->search_entry));
    } else if (strcmp(dest_key, "journal") == 0) {
        BrulionRpcResult jres;
        if (brulion_gtk_controller_rpc(&app->ctrl, "journal.dayPage", "{\"date\":\"2026-12-26\"}", &jres)
            == BRULION_BLOOD_STATUS_OK
            && jres.json != NULL) {
            gtk_text_buffer_set_text(app->editor_buffer, jres.json, (int)jres.len);
        }
        brulion_rpc_result_free(&jres);
        drain_events_to_inspector(app);
    }
    update_status_bar(app, NULL);
}

static void on_save_note_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app->ctrl.active_page_id[0] == '\0') {
        return;
    }

    GtkTextIter start, end;
    gtk_text_buffer_get_bounds(app->editor_buffer, &start, &end);
    char *text = gtk_text_buffer_get_text(app->editor_buffer, &start, &end, FALSE);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_page_write(&app->ctrl, app->ctrl.active_page_id, text, &res);
    g_free(text);
    drain_events_to_inspector(app);
    update_status_bar(app, st == BRULION_BLOOD_STATUS_OK ? "Saved" : "Save error");
    brulion_rpc_result_free(&res);
}

static void on_search_changed(GtkSearchEntry *entry, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    const char *q = gtk_editable_get_text(GTK_EDITABLE(entry));
    if (q == NULL || q[0] == '\0') {
        refresh_tree_rows(app);
        return;
    }

    BrulionRpcResult res;
    if (brulion_gtk_controller_search(&app->ctrl, q, &res) == BRULION_BLOOD_STATUS_OK && res.json != NULL) {
        gtk_label_set_text(app->inspector_label, res.json);
        adw_overlay_split_view_set_show_sidebar(app->inspector_split, TRUE);
    }
    brulion_rpc_result_free(&res);
}

static void on_toggle_theme(GSimpleAction *action, GVariant *param, gpointer user_data) {
    (void)action;
    (void)param;
    BrulionAppState *app = (BrulionAppState *)user_data;
    app->ctrl.dark_theme = !app->ctrl.dark_theme;
    if (app->ctrl.dark_theme) {
        gtk_widget_remove_css_class(GTK_WIDGET(app->window), "papier2");
    } else {
        gtk_widget_add_css_class(GTK_WIDGET(app->window), "papier2");
    }
    update_status_bar(app, app->ctrl.dark_theme ? "Nocny 2" : "Papier 2");
}

static void on_toggle_inspector(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    gboolean shown = adw_overlay_split_view_get_show_sidebar(app->inspector_split);
    adw_overlay_split_view_set_show_sidebar(app->inspector_split, !shown);
}

static void load_nocny2_css(void) {
    GtkCssProvider *provider = gtk_css_provider_new();
    const char *candidates[] = {
        "src/nocny2.css",
        "/usr/share/brulion-gtk4/nocny2.css",
    };
    for (size_t i = 0u; i < 2u; ++i) {
        if (g_file_test(candidates[i], G_FILE_TEST_EXISTS)) {
            gtk_css_provider_load_from_path(provider, candidates[i]);
            break;
        }
    }
    gtk_style_context_add_provider_for_display(
        gdk_display_get_default(),
        GTK_STYLE_PROVIDER(provider),
        GTK_STYLE_PROVIDER_PRIORITY_APPLICATION
    );
    g_object_unref(provider);
}

static void on_activate(GtkApplication *gtk_app, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    load_nocny2_css();

    app->window = ADW_APPLICATION_WINDOW(adw_application_window_new(gtk_app));
    gtk_window_set_title(GTK_WINDOW(app->window), "Brulion");
    gtk_window_set_default_size(GTK_WINDOW(app->window), 1280, 820);
    gtk_widget_add_css_class(GTK_WIDGET(app->window), "brulion-window");

    GtkWidget *root_vbox = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
    GtkWidget *workspace_hbox = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 0);
    gtk_widget_set_vexpand(workspace_hbox, TRUE);

    /* 1. Left Rail (56px, all 13 destinations) */
    GtkWidget *rail = gtk_box_new(GTK_ORIENTATION_VERTICAL, 4);
    gtk_widget_add_css_class(rail, "brulion-rail");
    for (size_t i = 0u; i < 13u; ++i) {
        GtkWidget *btn = gtk_button_new_from_icon_name(kDestinations[i].icon_name);
        gtk_widget_set_tooltip_text(btn, kDestinations[i].label);
        g_object_set_data(G_OBJECT(btn), "brulion-dest-key", (gpointer)kDestinations[i].key);
        if (i == 0u) {
            gtk_widget_add_css_class(btn, "active-destination");
        }
        g_signal_connect(btn, "clicked", G_CALLBACK(on_destination_clicked), app);
        gtk_box_append(GTK_BOX(rail), btn);
        app->rail_buttons[i] = btn;
    }
    gtk_box_append(GTK_BOX(workspace_hbox), rail);

    /* 2. AdwNavigationSplitView (Page Tree + Content Editor) */
    AdwNavigationSplitView *nav_split = ADW_NAVIGATION_SPLIT_VIEW(adw_navigation_split_view_new());
    gtk_widget_set_hexpand(GTK_WIDGET(nav_split), TRUE);

    GtkWidget *tree_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 8);
    gtk_widget_add_css_class(tree_box, "brulion-tree");
    app->search_entry = GTK_SEARCH_ENTRY(gtk_search_entry_new());
    gtk_editable_set_text(GTK_EDITABLE(app->search_entry), "");
    g_signal_connect(app->search_entry, "search-changed", G_CALLBACK(on_search_changed), app);
    gtk_box_append(GTK_BOX(tree_box), GTK_WIDGET(app->search_entry));

    app->page_list = GTK_LIST_BOX(gtk_list_box_new());
    GtkWidget *tree_scroll = gtk_scrolled_window_new();
    gtk_widget_set_vexpand(tree_scroll, TRUE);
    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(tree_scroll), GTK_WIDGET(app->page_list));
    gtk_box_append(GTK_BOX(tree_box), tree_scroll);

    AdwNavigationPage *sidebar_page = adw_navigation_page_new(tree_box, "Pages");
    adw_navigation_split_view_set_sidebar(nav_split, sidebar_page);

    /* Main Content + Inspector Overlay Split View */
    app->inspector_split = ADW_OVERLAY_SPLIT_VIEW(adw_overlay_split_view_new());
    adw_overlay_split_view_set_sidebar_position(app->inspector_split, GTK_PACK_END);
    adw_overlay_split_view_set_show_sidebar(app->inspector_split, FALSE);

    GtkWidget *content_toolbar = adw_toolbar_view_new();
    gtk_widget_add_css_class(content_toolbar, "brulion-content");
    GtkWidget *header = adw_header_bar_new();
    GtkWidget *save_btn = gtk_button_new_with_label("Save");
    g_signal_connect(save_btn, "clicked", G_CALLBACK(on_save_note_clicked), app);
    adw_header_bar_pack_end(ADW_HEADER_BAR(header), save_btn);

    GtkWidget *insp_btn = gtk_button_new_from_icon_name("sidebar-show-right-symbolic");
    gtk_widget_set_tooltip_text(insp_btn, "Toggle Inspector");
    g_signal_connect(insp_btn, "clicked", G_CALLBACK(on_toggle_inspector), app);
    adw_header_bar_pack_end(ADW_HEADER_BAR(header), insp_btn);
    adw_toolbar_view_add_top_bar(ADW_TOOLBAR_VIEW(content_toolbar), header);

    GtkWidget *editor_vbox = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
    app->crypto_banner = ADW_BANNER(
        adw_banner_new("End-to-end encryption & lock RPCs delegate fail-closed to audited Rust FFI (contracts/brulion_ffi.h)")
    );
    adw_banner_set_revealed(app->crypto_banner, TRUE);
    gtk_widget_add_css_class(GTK_WIDGET(app->crypto_banner), "brulion-tcb-banner");
    gtk_box_append(GTK_BOX(editor_vbox), GTK_WIDGET(app->crypto_banner));

    app->editor_view = GTK_TEXT_VIEW(gtk_text_view_new());
    gtk_widget_add_css_class(GTK_WIDGET(app->editor_view), "brulion-editor");
    gtk_text_view_set_wrap_mode(app->editor_view, GTK_WRAP_WORD_CHAR);
    app->editor_buffer = gtk_text_view_get_buffer(app->editor_view);

    GtkWidget *editor_scroll = gtk_scrolled_window_new();
    gtk_widget_set_vexpand(editor_scroll, TRUE);
    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(editor_scroll), GTK_WIDGET(app->editor_view));
    gtk_box_append(GTK_BOX(editor_vbox), editor_scroll);
    adw_toolbar_view_set_content(ADW_TOOLBAR_VIEW(content_toolbar), editor_vbox);

    GtkWidget *inspector_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 8);
    gtk_widget_add_css_class(inspector_box, "brulion-inspector");
    app->inspector_label = GTK_LABEL(gtk_label_new("Events & Backlinks"));
    gtk_label_set_wrap(app->inspector_label, TRUE);
    gtk_label_set_xalign(app->inspector_label, 0.0f);
    gtk_box_append(GTK_BOX(inspector_box), GTK_WIDGET(app->inspector_label));

    adw_overlay_split_view_set_content(app->inspector_split, content_toolbar);
    adw_overlay_split_view_set_sidebar(app->inspector_split, inspector_box);

    AdwNavigationPage *content_page = adw_navigation_page_new(GTK_WIDGET(app->inspector_split), "Editor");
    adw_navigation_split_view_set_content(nav_split, content_page);
    gtk_box_append(GTK_BOX(workspace_hbox), GTK_WIDGET(nav_split));

    /* 3. Layer-0 Status Bar (26px) */
    GtkWidget *statusbar = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
    gtk_widget_add_css_class(statusbar, "brulion-statusbar");
    app->status_label = GTK_LABEL(gtk_label_new("Initializing Brulion Blood C-ABI..."));
    gtk_label_set_xalign(app->status_label, 0.0f);
    gtk_box_append(GTK_BOX(statusbar), GTK_WIDGET(app->status_label));

    gtk_box_append(GTK_BOX(root_vbox), workspace_hbox);
    gtk_box_append(GTK_BOX(root_vbox), statusbar);
    adw_application_window_set_content(app->window, root_vbox);

    /* Bootstrap live Blood C-ABI session + fail-closed Rust crypto TCB check */
    if (brulion_gtk_controller_open_memory(&app->ctrl) == BRULION_BLOOD_STATUS_OK) {
        BrulionRpcResult r;
        (void)brulion_gtk_controller_vault_create(&app->ctrl, "/brulion-gtk4", &r);
        brulion_rpc_result_free(&r);

        const char *seed = "# Welcome to Brulion GTK4\n\n- [ ] Review Nocny 2 tokens\n- [ ] Verify Rust-TCB E2EE delegation\n";
        (void)brulion_gtk_controller_page_create(&app->ctrl, "Welcome.md", seed, &r);
        brulion_rpc_result_free(&r);
        gtk_text_buffer_set_text(app->editor_buffer, seed, -1);

        BrulionRpcResult tcb_detail;
        bool tcb_ok = brulion_gtk_controller_verify_crypto_tcb(&app->ctrl, &tcb_detail);
        if (tcb_ok) {
            gtk_widget_add_css_class(GTK_WIDGET(app->crypto_banner), "tcb-verified");
        }
        brulion_rpc_result_free(&tcb_detail);

        refresh_tree_rows(app);
        drain_events_to_inspector(app);
    }

    update_status_bar(app, "Ready");
    gtk_window_present(GTK_WINDOW(app->window));
}

int main(int argc, char **argv) {
    BrulionAppState app;
    memset(&app, 0, sizeof(app));
    brulion_gtk_controller_init(&app.ctrl);

    AdwApplication *adw_app = adw_application_new(
        "io.github.januszbit.Brulion",
        G_APPLICATION_DEFAULT_FLAGS
    );

    GSimpleAction *theme_action = g_simple_action_new("toggle-theme", NULL);
    g_signal_connect(theme_action, "activate", G_CALLBACK(on_toggle_theme), &app);
    g_action_map_add_action(G_ACTION_MAP(adw_app), G_ACTION(theme_action));
    const char *theme_accels[] = {"<Primary><Shift>t", NULL};
    gtk_application_set_accels_for_action(GTK_APPLICATION(adw_app), "app.toggle-theme", theme_accels);

    g_signal_connect(adw_app, "activate", G_CALLBACK(on_activate), &app);
    int status = g_application_run(G_APPLICATION(adw_app), argc, argv);

    (void)brulion_gtk_controller_close(&app.ctrl);
    g_object_unref(theme_action);
    g_object_unref(adw_app);
    return status;
}

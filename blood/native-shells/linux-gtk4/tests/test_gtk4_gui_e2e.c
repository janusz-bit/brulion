/*
 * Real GTK4 + Libadwaita GUI E2E Test Suite (`xvfb-run -a meson test`)
 *
 * Launches the real `AdwApplication` and full widget tree backed by live `libbrulion_blood.so`.
 * Runs under `G_DEBUG=fatal-criticals` in `meson.build` so any GTK/Adw critical fails immediately.
 */

#include "brulion_gtk_shell.h"
#include "views/brulion_views.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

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

static void on_e2e_activate(GtkApplication *gtk_app, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;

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
            brulion_views_draw_add_point(app, 20.0, 20.0, true);
            brulion_views_draw_add_point(app, 90.0, 60.0, false);
            brulion_views_draw_add_point(app, 140.0, 45.0, false);
            pump_events();
            E2E_CHECK(app->draw_stroke_count == 1u && app->draw_point_count == 3u, "DrawingBoard stroke recording failed");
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

    /* 8. Vim mode + live vim.feed bar */
    E2E_CHECK(brulion_shell_navigate(app, "page"), "navigate to page failed");
    brulion_shell_set_vim_mode(app, true);
    pump_events();
    E2E_CHECK(app->ctrl.vim_mode && gtk_widget_get_visible(app->vim_bar), "Vim bar did not become visible");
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
    brulion_shell_shutdown(app);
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

/*
 * Brulion Linux Desktop Native Shell — GTK4 + Libadwaita Entrypoint
 */

#include "brulion_gtk_shell.h"

static void on_activate(GtkApplication *gtk_app, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    brulion_shell_build_window(ADW_APPLICATION(gtk_app), app);
    gtk_window_present(GTK_WINDOW(app->window));
}

int main(int argc, char **argv) {
    BrulionAppState app;
    brulion_shell_init_state(&app);

    AdwApplication *adw_app = adw_application_new(
        "io.github.januszbit.Brulion",
        G_APPLICATION_DEFAULT_FLAGS
    );
    brulion_shell_register_actions(adw_app, &app);
    g_signal_connect(adw_app, "activate", G_CALLBACK(on_activate), &app);

    int status = g_application_run(G_APPLICATION(adw_app), argc, argv);
    brulion_shell_shutdown(&app);
    g_object_unref(adw_app);
    return status;
}

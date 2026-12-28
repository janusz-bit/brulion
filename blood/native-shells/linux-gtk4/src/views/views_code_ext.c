/*
 * Brulion Linux GTK4 Shell — Code & Extensions Views
 * Implements: agents, projects, extensions, extension.
 */

#include "brulion_views.h"

#include <stdio.h>
#include <string.h>

static void on_agent_send_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    const char *tid = gtk_editable_get_text(GTK_EDITABLE(app->agent_thread_entry));
    const char *prompt = gtk_editable_get_text(GTK_EDITABLE(app->agent_prompt_entry));
    if (tid == NULL || tid[0] == '\0') {
        tid = "thread-main";
    }
    if (prompt == NULL || prompt[0] == '\0') {
        return;
    }

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_agent_stream_start(&app->ctrl, tid, prompt, &res);
    if ((st == BRULION_BLOOD_STATUS_OK || st == BRULION_BLOOD_STATUS_RPC_ERROR) && res.json != NULL) {
        gtk_label_set_text(app->agents_output, res.json);
    }
    brulion_rpc_result_free(&res);
    gtk_editable_set_text(GTK_EDITABLE(app->agent_prompt_entry), "");
    brulion_shell_append_log(app, "agent_stream_start dispatched via Blood ui_action");
}

static void on_probe_host_clicked(GtkButton *btn, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    const char *cmd = (const char *)g_object_get_data(G_OBJECT(btn), "brulion-host-cmd");
    GtkLabel *target = (GtkLabel *)g_object_get_data(G_OBJECT(btn), "brulion-host-target");
    if (cmd == NULL || target == NULL) {
        return;
    }
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_host_call(&app->ctrl, cmd, "{}", &res);
    const char *fc = brulion_gtk_classify_fail_closed(&res);
    char buf[1024];
    if (fc != NULL) {
        (void)snprintf(buf, sizeof(buf), "Fail-closed [%s] (status=%u): %s", fc, st, res.json != NULL ? res.json : "");
    } else if (res.json != NULL) {
        (void)snprintf(buf, sizeof(buf), "%s", res.json);
    } else {
        (void)snprintf(buf, sizeof(buf), "Host command status=%u", st);
    }
    gtk_label_set_text(target, buf);
    brulion_shell_update_host_banner(app);
    brulion_shell_append_log(app, buf);
    brulion_rpc_result_free(&res);
}

static void refresh_code_rpc(
    BrulionAppState *app,
    const char *method,
    const char *params,
    GtkLabel *lbl
) {
    if (lbl == NULL || !app->ctrl.session_open) {
        return;
    }
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, method, params, &res);
    if ((st == BRULION_BLOOD_STATUS_OK || st == BRULION_BLOOD_STATUS_RPC_ERROR) && res.json != NULL) {
        gtk_label_set_text(lbl, res.json);
    }
    brulion_shell_update_host_banner(app);
    brulion_rpc_result_free(&res);
}

void brulion_views_build_code_ext(BrulionAppState *app) {
    /* 17. agents */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "agents", &box);
        gtk_box_append(
            GTK_BOX(box),
            brulion_view_make_banner(
                "FIFO prompt queue runs live in Blood ui_action (agent_stream_*). Live LLM inference fails closed with host_llm_provider_required / host_runtime_required.",
                NULL
            )
        );
        GtkWidget *row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
        app->agent_thread_entry = GTK_ENTRY(gtk_entry_new());
        gtk_editable_set_text(GTK_EDITABLE(app->agent_thread_entry), "thread-main");
        gtk_entry_set_placeholder_text(GTK_ENTRY(app->agent_thread_entry), "Thread ID");
        brulion_shell_set_a11y(GTK_WIDGET(app->agent_thread_entry), "Agent thread ID", "Identifies the Blood agent_stream FIFO thread");

        app->agent_prompt_entry = GTK_ENTRY(gtk_entry_new());
        gtk_entry_set_placeholder_text(GTK_ENTRY(app->agent_prompt_entry), "Queue prompt (supports UTF-8 ąćęłńóśźż)…");
        gtk_widget_set_hexpand(GTK_WIDGET(app->agent_prompt_entry), TRUE);
        brulion_shell_set_a11y(GTK_WIDGET(app->agent_prompt_entry), "Agent prompt input", "Queues a prompt into Blood agent_stream_start FIFO");

        GtkWidget *send_btn = gtk_button_new_with_label("Queue prompt");
        gtk_widget_add_css_class(send_btn, "brulion-accent-button");
        g_signal_connect(send_btn, "clicked", G_CALLBACK(on_agent_send_clicked), app);

        gtk_box_append(GTK_BOX(row), GTK_WIDGET(app->agent_thread_entry));
        gtk_box_append(GTK_BOX(row), GTK_WIDGET(app->agent_prompt_entry));
        gtk_box_append(GTK_BOX(row), send_btn);
        gtk_box_append(GTK_BOX(box), row);
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading agents.list…", &app->agents_output));
        gtk_stack_add_named(app->view_stack, scroll, "agents");
    }

    /* 18. projects */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "projects", &box);
        GtkWidget *card = brulion_view_make_output_card("Loading projects.list…", &app->projects_output);
        GtkWidget *probe_btn = gtk_button_new_with_label("Probe AI host runtime (fail-closed)");
        g_object_set_data(G_OBJECT(probe_btn), "brulion-host-cmd", (gpointer)"ai_test_connection");
        g_object_set_data(G_OBJECT(probe_btn), "brulion-host-target", app->projects_output);
        g_signal_connect(probe_btn, "clicked", G_CALLBACK(on_probe_host_clicked), app);
        gtk_box_append(GTK_BOX(box), probe_btn);
        gtk_box_append(GTK_BOX(box), card);
        gtk_stack_add_named(app->view_stack, scroll, "projects");
    }

    /* 19. extensions */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "extensions", &box);
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading extensions.list…", &app->extensions_output));
        gtk_stack_add_named(app->view_stack, scroll, "extensions");
    }

    /* 20. extension */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "extension", &box);
        gtk_box_append(
            GTK_BOX(box),
            brulion_view_make_banner(
                "Sandboxed Luau/WASM guest execution requires host_sandbox_vm_required when invoked outside Blood metadata.",
                NULL
            )
        );
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading extensions.contributions…", &app->extension_output));
        gtk_stack_add_named(app->view_stack, scroll, "extension");
    }
}

void brulion_views_refresh_code_ext_dest(BrulionAppState *app, const char *dest_id) {
    if (strcmp(dest_id, "agents") == 0) {
        refresh_code_rpc(app, "agents.list", "{}", app->agents_output);
    } else if (strcmp(dest_id, "projects") == 0) {
        refresh_code_rpc(app, "projects.list", "{}", app->projects_output);
    } else if (strcmp(dest_id, "extensions") == 0) {
        refresh_code_rpc(app, "extensions.list", "{}", app->extensions_output);
    } else if (strcmp(dest_id, "extension") == 0) {
        refresh_code_rpc(app, "extensions.contributions", "{}", app->extension_output);
    }
}

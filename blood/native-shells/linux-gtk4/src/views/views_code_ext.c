/*
 * Brulion Linux GTK4 Shell — Code & Extensions Views
 * Implements: agents, projects, extensions, extension.
 */

#include "brulion_views.h"

#include <inttypes.h>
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
    if (st == BRULION_BLOOD_STATUS_OK && !res.is_rpc_error) {
        char *msg = g_strdup_printf("Queued prompt on thread \"%s\".", tid);
        gtk_label_set_text(app->agents_output, msg);
        g_free(msg);
    } else {
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(app->agents_output, err);
        g_free(err);
    }
    brulion_rpc_result_free(&res);
    gtk_editable_set_text(GTK_EDITABLE(app->agent_prompt_entry), "");
    brulion_shell_append_log(app, "agent_stream_start dispatched via Blood ui_action");
}

static void on_agent_prompt_activate(GtkEntry *entry, gpointer user_data) {
    (void)entry;
    on_agent_send_clicked(NULL, user_data);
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
    char *err = res.json != NULL ? brulion_view_extract_rpc_error(res.json) : NULL;
    char *buf = NULL;
    if (fc != NULL) {
        buf = g_strdup_printf("Fail-closed [%s] (status=%u): %s", fc, st, err != NULL ? err : "");
    } else if (res.is_rpc_error && err != NULL) {
        buf = g_strdup(err);
    } else if (st == BRULION_BLOOD_STATUS_OK) {
        buf = g_strdup("Host runtime connection succeeded.");
    } else {
        buf = g_strdup_printf("Host command status=%u", st);
    }
    gtk_label_set_text(target, buf);
    brulion_shell_update_host_banner(app);
    brulion_shell_append_log(app, buf);
    g_free(buf);
    g_free(err);
    brulion_rpc_result_free(&res);
}

static void refresh_agents_view(BrulionAppState *app) {
    if (!app->ctrl.session_open) {
        return;
    }
    brulion_view_clear_list(app->agents_list);
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "agents.list", "{}", &res);
    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(app->agents_output, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        return;
    }
    BrulionJsonValue *root = brulion_json_parse(res.json);
    size_t count = 0u;
    if (root != NULL && root->kind == BRULION_JSON_ARRAY) {
        for (size_t i = 0u; i < root->u.arr.len; ++i) {
            const BrulionJsonValue *th = root->u.arr.items[i];
            const char *id = brulion_json_as_string(brulion_json_get(th, "id"), "");
            const char *title = brulion_json_as_string(brulion_json_get(th, "title"), id);
            const char *agent = brulion_json_as_string(brulion_json_get(th, "agent"), "agent");
            const BrulionJsonValue *turns = brulion_json_get(th, "turns");
            size_t tc = (turns != NULL && turns->kind == BRULION_JSON_ARRAY) ? turns->u.arr.len : 0u;
            count++;
            char *sub = g_strdup_printf("id: %s · %zu turn(s)", id, tc);
            GtkWidget *row_w = brulion_view_make_item_row(title[0] != '\0' ? title : id, sub, agent);
            g_free(sub);
            GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
            gtk_list_box_row_set_activatable(row, FALSE);
            gtk_list_box_row_set_child(row, row_w);
            gtk_list_box_append(app->agents_list, GTK_WIDGET(row));
        }
    }
    if (count == 0u) {
        gtk_label_set_text(app->agents_output, "No agent threads yet.");
        brulion_view_append_empty_row(app->agents_list, "Queue a prompt above to start a thread.");
    } else {
        char *msg = g_strdup_printf("%zu agent thread(s).", count);
        gtk_label_set_text(app->agents_output, msg);
        g_free(msg);
    }
    brulion_json_free(root);
    brulion_rpc_result_free(&res);
    brulion_shell_update_host_banner(app);
}

static void refresh_projects_view(BrulionAppState *app) {
    if (!app->ctrl.session_open) {
        return;
    }
    brulion_view_clear_list(app->projects_list);
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "projects.list", "{}", &res);
    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(app->projects_output, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        return;
    }
    BrulionJsonValue *root = brulion_json_parse(res.json);
    size_t count = 0u;
    if (root != NULL && root->kind == BRULION_JSON_ARRAY) {
        for (size_t i = 0u; i < root->u.arr.len; ++i) {
            const BrulionJsonValue *p = root->u.arr.items[i];
            const char *name = brulion_json_as_string(brulion_json_get(p, "name"), "");
            const char *path = brulion_json_as_string(brulion_json_get(p, "path"), "");
            const char *env = brulion_json_as_string(brulion_json_get(p, "env_mode"), "local");
            const char *agent = brulion_json_as_string(brulion_json_get(p, "default_agent"), "");
            count++;
            char *sub = agent[0] != '\0'
                ? g_strdup_printf("%s · default agent: %s", path, agent)
                : g_strdup(path);
            GtkWidget *row_w = brulion_view_make_item_row(name[0] != '\0' ? name : path, sub, env);
            g_free(sub);
            GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
            gtk_list_box_row_set_activatable(row, FALSE);
            gtk_list_box_row_set_child(row, row_w);
            gtk_list_box_append(app->projects_list, GTK_WIDGET(row));
        }
    }
    if (count == 0u) {
        gtk_label_set_text(app->projects_output, "No projects registered yet.");
        brulion_view_append_empty_row(app->projects_list, "No Code mode projects found.");
    } else {
        char *msg = g_strdup_printf("%zu project(s) registered.", count);
        gtk_label_set_text(app->projects_output, msg);
        g_free(msg);
    }
    brulion_json_free(root);
    brulion_rpc_result_free(&res);
    brulion_shell_update_host_banner(app);
}

static void refresh_extensions_view(BrulionAppState *app) {
    if (!app->ctrl.session_open) {
        return;
    }
    brulion_view_clear_list(app->extensions_list);
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "extensions.list", "{}", &res);
    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(app->extensions_output, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        return;
    }
    BrulionJsonValue *root = brulion_json_parse(res.json);
    size_t count = 0u;
    size_t enabled_count = 0u;
    if (root != NULL && root->kind == BRULION_JSON_ARRAY) {
        for (size_t i = 0u; i < root->u.arr.len; ++i) {
            const BrulionJsonValue *ext = root->u.arr.items[i];
            const char *id = brulion_json_as_string(brulion_json_get(ext, "id"), "");
            const char *name = brulion_json_as_string(brulion_json_get(ext, "name"), id);
            const char *desc = brulion_json_as_string(brulion_json_get(ext, "description"), "");
            bool enabled = brulion_json_as_bool(brulion_json_get(ext, "enabled"), false);
            bool approved = brulion_json_as_bool(brulion_json_get(ext, "approved"), false);
            if (enabled) {
                enabled_count++;
            }
            count++;
            const char *badge = enabled
                ? (approved ? "enabled · approved" : "enabled")
                : "disabled";
            char *sub = desc[0] != '\0' ? g_strdup_printf("%s — %s", id, desc) : g_strdup(id);
            GtkWidget *row_w = brulion_view_make_item_row(name, sub, badge);
            g_free(sub);
            GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
            gtk_list_box_row_set_activatable(row, FALSE);
            gtk_list_box_row_set_child(row, row_w);
            gtk_list_box_append(app->extensions_list, GTK_WIDGET(row));
        }
    }
    if (count == 0u) {
        gtk_label_set_text(app->extensions_output, "No extensions found.");
        brulion_view_append_empty_row(app->extensions_list, "No built-in or notebook extensions loaded.");
    } else {
        char *msg = g_strdup_printf("%zu extension(s) · %zu enabled.", count, enabled_count);
        gtk_label_set_text(app->extensions_output, msg);
        g_free(msg);
    }
    brulion_json_free(root);
    brulion_rpc_result_free(&res);
    brulion_shell_update_host_banner(app);
}

static void refresh_extension_contributions_view(BrulionAppState *app) {
    if (!app->ctrl.session_open) {
        return;
    }
    brulion_view_clear_list(app->extension_list);
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "extensions.contributions", "{}", &res);
    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(app->extension_output, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        return;
    }
    BrulionJsonValue *root = brulion_json_parse(res.json);
    size_t count = 0u;
    if (root != NULL && root->kind == BRULION_JSON_ARRAY) {
        for (size_t i = 0u; i < root->u.arr.len; ++i) {
            const BrulionJsonValue *c = root->u.arr.items[i];
            const char *ext_id = brulion_json_as_string(brulion_json_get(c, "ext_id"), "");
            const char *kind = brulion_json_as_string(brulion_json_get(c, "kind"), "contribution");
            const char *cid = brulion_json_as_string(brulion_json_get(c, "id"), "");
            const char *label = brulion_json_as_string(brulion_json_get(c, "label"), cid);
            count++;
            char *sub = g_strdup_printf("%s · %s", ext_id, cid);
            GtkWidget *row_w = brulion_view_make_item_row(label, sub, kind);
            g_free(sub);
            GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
            gtk_list_box_row_set_activatable(row, FALSE);
            gtk_list_box_row_set_child(row, row_w);
            gtk_list_box_append(app->extension_list, GTK_WIDGET(row));
        }
    }
    if (count == 0u) {
        gtk_label_set_text(app->extension_output, "No active extension contributions.");
        brulion_view_append_empty_row(app->extension_list, "Enable and approve an extension to see its contributions.");
    } else {
        char *msg = g_strdup_printf("%zu active contribution(s).", count);
        gtk_label_set_text(app->extension_output, msg);
        g_free(msg);
    }
    brulion_json_free(root);
    brulion_rpc_result_free(&res);
    brulion_shell_update_host_banner(app);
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
        brulion_shell_configure_editable_ime(
            GTK_WIDGET(app->agent_thread_entry),
            GTK_INPUT_PURPOSE_FREE_FORM,
            (GtkInputHints)(GTK_INPUT_HINT_NO_SPELLCHECK | GTK_INPUT_HINT_NO_EMOJI)
        );
        brulion_shell_set_a11y(GTK_WIDGET(app->agent_thread_entry), "Agent thread ID", "Identifies the Blood agent_stream FIFO thread");

        app->agent_prompt_entry = GTK_ENTRY(gtk_entry_new());
        gtk_entry_set_placeholder_text(GTK_ENTRY(app->agent_prompt_entry), "Queue prompt (supports UTF-8 ąćęłńóśźż)…");
        gtk_widget_set_hexpand(GTK_WIDGET(app->agent_prompt_entry), TRUE);
        brulion_shell_configure_editable_ime(
            GTK_WIDGET(app->agent_prompt_entry),
            GTK_INPUT_PURPOSE_FREE_FORM,
            (GtkInputHints)(GTK_INPUT_HINT_SPELLCHECK | GTK_INPUT_HINT_WORD_COMPLETION)
        );
        brulion_shell_set_a11y(GTK_WIDGET(app->agent_prompt_entry), "Agent prompt input", "Queues a prompt into Blood agent_stream_start FIFO");
        g_signal_connect(app->agent_prompt_entry, "activate", G_CALLBACK(on_agent_prompt_activate), app);

        GtkWidget *send_btn = gtk_button_new_with_label("Queue prompt");
        app->agent_send_btn = GTK_BUTTON(send_btn);
        gtk_widget_add_css_class(send_btn, "brulion-accent-button");
        brulion_shell_set_a11y(send_btn, "Queue agent prompt", "Appends the prompt to the agent stream FIFO queue");
        g_signal_connect(send_btn, "clicked", G_CALLBACK(on_agent_send_clicked), app);

        gtk_box_append(GTK_BOX(row), GTK_WIDGET(app->agent_thread_entry));
        gtk_box_append(GTK_BOX(row), GTK_WIDGET(app->agent_prompt_entry));
        gtk_box_append(GTK_BOX(row), send_btn);
        gtk_box_append(GTK_BOX(box), row);
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading agent threads…", &app->agents_output));
        brulion_shell_set_a11y_described_by(GTK_WIDGET(app->agent_prompt_entry), GTK_WIDGET(app->agents_output));
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->agents_list, "Agent threads", "Lists AI agent threads"));
        gtk_stack_add_named(app->view_stack, scroll, "agents");
    }

    /* 18. projects */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "projects", &box);
        GtkWidget *card = brulion_view_make_output_card("Loading projects…", &app->projects_output);
        GtkWidget *probe_btn = gtk_button_new_with_label("Probe AI host runtime (fail-closed)");
        app->projects_probe_btn = GTK_BUTTON(probe_btn);
        brulion_shell_set_a11y(probe_btn, "Probe AI host runtime", "Tests whether an external AI runtime adapter is attached");
        brulion_shell_set_a11y_described_by(probe_btn, GTK_WIDGET(app->projects_output));
        g_object_set_data(G_OBJECT(probe_btn), "brulion-host-cmd", (gpointer)"ai_test_connection");
        g_object_set_data(G_OBJECT(probe_btn), "brulion-host-target", app->projects_output);
        g_signal_connect(probe_btn, "clicked", G_CALLBACK(on_probe_host_clicked), app);
        gtk_box_append(GTK_BOX(box), probe_btn);
        gtk_box_append(GTK_BOX(box), card);
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->projects_list, "Projects list", "Lists Code mode projects"));
        gtk_stack_add_named(app->view_stack, scroll, "projects");
    }

    /* 19. extensions */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "extensions", &box);
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading extensions…", &app->extensions_output));
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->extensions_list, "Extensions list", "Lists built-in and notebook extensions"));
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
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading extension contributions…", &app->extension_output));
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->extension_list, "Extension contributions", "Lists active extension commands and views"));
        gtk_stack_add_named(app->view_stack, scroll, "extension");
    }
}

void brulion_views_refresh_code_ext_dest(BrulionAppState *app, const char *dest_id) {
    if (strcmp(dest_id, "agents") == 0) {
        refresh_agents_view(app);
    } else if (strcmp(dest_id, "projects") == 0) {
        refresh_projects_view(app);
    } else if (strcmp(dest_id, "extensions") == 0) {
        refresh_extensions_view(app);
    } else if (strcmp(dest_id, "extension") == 0) {
        refresh_extension_contributions_view(app);
    }
}

void brulion_views_retranslate_code_ext(BrulionAppState *app) {
    if (app == NULL) {
        return;
    }
    const char *loc = app->ctrl.locale;
    if (app->agent_thread_entry != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->agent_thread_entry),
            brulion_gtk_ui_text(loc, "Agent thread ID", "Identyfikator wątku agenta", "Agent-Thread-ID"),
            brulion_gtk_ui_text(loc, "Identifies the agent conversation thread", "Identyfikuje wątek rozmowy z agentem", "Identifiziert den Agent-Gesprächsthread")
        );
    }
    if (app->agent_prompt_entry != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->agent_prompt_entry),
            brulion_gtk_ui_text(loc, "Agent prompt input", "Pole wiadomości dla agenta", "Eingabefeld für Agent-Prompt"),
            brulion_gtk_ui_text(loc, "Queues a prompt into the agent stream", "Dodaje wiadomość do kolejki agenta", "Reiht einen Prompt in den Agent-Stream ein")
        );
    }
    if (app->agent_send_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Queue agent prompt", "Wyślij polecenie do kolejki", "Prompt einreihen");
        brulion_shell_set_a11y(GTK_WIDGET(app->agent_send_btn), lbl, lbl);
    }
    if (app->projects_probe_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Probe AI host runtime", "Sprawdź środowisko hosta AI", "KI-Host-Laufzeit prüfen");
        brulion_shell_set_a11y(GTK_WIDGET(app->projects_probe_btn), lbl, lbl);
    }
}

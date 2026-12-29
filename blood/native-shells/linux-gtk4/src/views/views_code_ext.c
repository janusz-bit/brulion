/*
 * Brulion Linux GTK4 Shell — Code & Extensions Views
 * Implements:
 *   - agents (Blood agent_stream_* FIFO queue)
 *   - projects (Code mode: projects list, structured unified git-diff viewer,
 *               host-wired PTY terminal via brulion_session_host_effect)
 *   - extensions (extension inventory)
 *   - extension (contributions + bounded recursive declarative ViewTree renderer
 *                backed by extensions.sandboxRenderView & extensions.runCommand)
 */

#include "brulion_views.h"

#include <inttypes.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void set_code_ext_status_label(GtkLabel *lbl, const char *msg, bool is_error) {
    if (lbl == NULL) {
        return;
    }
    if (msg != NULL && msg[0] != '\0') {
        gtk_label_set_text(lbl, msg);
        gtk_widget_set_visible(GTK_WIDGET(lbl), TRUE);
        if (is_error) {
            gtk_widget_add_css_class(GTK_WIDGET(lbl), "brulion-error-label");
            gtk_widget_remove_css_class(GTK_WIDGET(lbl), "brulion-muted");
        } else {
            gtk_widget_remove_css_class(GTK_WIDGET(lbl), "brulion-error-label");
            gtk_widget_add_css_class(GTK_WIDGET(lbl), "brulion-muted");
        }
    } else {
        gtk_label_set_text(lbl, "");
        gtk_widget_set_visible(GTK_WIDGET(lbl), FALSE);
    }
}

/* =========================================================================
 * Agents view
 * ========================================================================= */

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

/* =========================================================================
 * Wave 3: Structured Unified Git-Diff Viewer (Code mode)
 * ========================================================================= */

static void render_code_diff_file_lines(BrulionAppState *app, size_t file_idx) {
    if (app == NULL || app->code_diff_lines_box == NULL) {
        return;
    }
    brulion_view_clear_box(app->code_diff_lines_box);
    if (file_idx >= app->code_diff_doc.file_count) {
        return;
    }
    app->code_diff_selected_file = file_idx;
    const BrulionDiffFile *f = &app->code_diff_doc.files[file_idx];

    for (size_t i = 0u; i < f->line_count; ++i) {
        const BrulionDiffLine *dl = &f->lines[i];
        char *formatted = NULL;
        const char *css_cls = "brulion-diff-context";
        switch (dl->kind) {
            case BRULION_DIFF_ADDED:
                formatted = g_strdup_printf("     %4d + %s", dl->new_line, dl->text != NULL ? dl->text : "");
                css_cls = "brulion-diff-added";
                break;
            case BRULION_DIFF_REMOVED:
                formatted = g_strdup_printf("%4d      - %s", dl->old_line, dl->text != NULL ? dl->text : "");
                css_cls = "brulion-diff-removed";
                break;
            case BRULION_DIFF_HUNK_HEADER:
                formatted = g_strdup(dl->text != NULL ? dl->text : "");
                css_cls = "brulion-diff-hunk";
                break;
            case BRULION_DIFF_FILE_HEADER:
                formatted = g_strdup(dl->text != NULL ? dl->text : "");
                css_cls = "brulion-diff-file-hdr";
                break;
            case BRULION_DIFF_META:
                formatted = g_strdup(dl->text != NULL ? dl->text : "");
                css_cls = "brulion-diff-meta";
                break;
            case BRULION_DIFF_CONTEXT:
            default:
                formatted = g_strdup_printf("%4d %4d   %s", dl->old_line, dl->new_line, dl->text != NULL ? dl->text : "");
                css_cls = "brulion-diff-context";
                break;
        }
        GtkWidget *lbl = gtk_label_new(formatted != NULL ? formatted : "");
        gtk_label_set_xalign(GTK_LABEL(lbl), 0.0f);
        gtk_label_set_selectable(GTK_LABEL(lbl), TRUE);
        gtk_label_set_wrap(GTK_LABEL(lbl), TRUE);
        gtk_label_set_wrap_mode(GTK_LABEL(lbl), PANGO_WRAP_CHAR);
        gtk_widget_add_css_class(lbl, "brulion-mono");
        gtk_widget_add_css_class(lbl, "brulion-diff-line");
        gtk_widget_add_css_class(lbl, css_cls);
        gtk_box_append(GTK_BOX(app->code_diff_lines_box), lbl);
        g_free(formatted);
    }
}

bool brulion_code_select_diff_file(BrulionAppState *app, size_t file_idx) {
    if (app == NULL || app->app_locked || file_idx >= app->code_diff_doc.file_count) {
        return false;
    }
    render_code_diff_file_lines(app, file_idx);
    return true;
}

static void on_diff_file_row_activated(GtkListBox *box, GtkListBoxRow *row, gpointer user_data) {
    (void)box;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || row == NULL) {
        return;
    }
    size_t idx = GPOINTER_TO_SIZE(g_object_get_data(G_OBJECT(row), "brulion-diff-file-idx"));
    if (idx > 0u) {
        (void)brulion_code_select_diff_file(app, idx - 1u);
    }
}

bool brulion_code_load_diff_text(BrulionAppState *app, const char *unified_diff_or_json) {
    if (app == NULL || app->app_locked) {
        return false;
    }
    const char *loc = app->ctrl.locale;
    brulion_git_diff_free(&app->code_diff_doc);
    brulion_view_clear_list(app->code_diff_files_list);
    brulion_view_clear_box(app->code_diff_lines_box);
    app->code_diff_selected_file = 0u;

    if (!brulion_git_diff_parse(unified_diff_or_json, &app->code_diff_doc)) {
        set_code_ext_status_label(
            app->code_diff_error_label,
            brulion_gtk_ui_text(loc, "Could not parse unified git diff.", "Nie udało się przeanalizować diffu Git.", "Git-Diff konnte nicht geparst werden."),
            true
        );
        return false;
    }

    set_code_ext_status_label(app->code_diff_error_label, NULL, false);
    if (app->code_diff_doc.file_count == 0u) {
        set_code_ext_status_label(
            app->code_diff_status_label,
            brulion_gtk_ui_text(loc, "No changes in git diff.", "Brak zmian w diffie Git.", "Keine Änderungen im Git-Diff."),
            false
        );
        brulion_view_append_empty_row(
            app->code_diff_files_list,
            brulion_gtk_ui_text(loc, "Working tree clean.", "Drzewo robocze jest czyste.", "Arbeitsverzeichnis ist sauber.")
        );
        return true;
    }

    for (size_t i = 0u; i < app->code_diff_doc.file_count; ++i) {
        const BrulionDiffFile *f = &app->code_diff_doc.files[i];
        const char *path = (f->new_path != NULL && f->new_path[0] != '\0' && strcmp(f->new_path, "/dev/null") != 0)
            ? f->new_path
            : f->old_path;
        char *badge = g_strdup_printf("+%zu −%zu", f->additions, f->deletions);
        char *sub = g_strdup_printf("%s · %zu hunk(s)", f->status, f->hunk_count);
        GtkWidget *row_w = brulion_view_make_item_row(path != NULL ? path : "(file)", sub, badge);
        g_free(badge);
        g_free(sub);
        GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
        gtk_list_box_row_set_child(row, row_w);
        g_object_set_data(G_OBJECT(row), "brulion-diff-file-idx", GSIZE_TO_POINTER(i + 1u));
        gtk_list_box_append(app->code_diff_files_list, GTK_WIDGET(row));
    }

    char *summary = g_strdup_printf(
        "%zu %s (+%zu −%zu)",
        app->code_diff_doc.file_count,
        brulion_gtk_ui_text(loc, "file(s)", "plik(ów)", "Datei(en)"),
        app->code_diff_doc.total_additions,
        app->code_diff_doc.total_deletions
    );
    set_code_ext_status_label(app->code_diff_status_label, summary, false);
    g_free(summary);

    render_code_diff_file_lines(app, 0u);
    return true;
}

bool brulion_code_load_diff_from_host(BrulionAppState *app, const char *repo_path, bool staged) {
    if (app == NULL || !app->ctrl.session_open) {
        return false;
    }
    const char *loc = app->ctrl.locale;
    if (app->app_locked) {
        set_code_ext_status_label(
            app->code_diff_error_label,
            brulion_gtk_ui_text(loc, "Git diff unavailable while Brulion is locked.", "Diff Git niedostępny podczas blokady aplikacji.", "Git-Diff bei gesperrtem Brulion nicht verfügbar."),
            true
        );
        return false;
    }
    const char *effective_repo = (repo_path != NULL && repo_path[0] != '\0')
        ? repo_path
        : app->ctrl.active_vault_path;
    char *esc = brulion_gtk_json_escape(effective_repo != NULL ? effective_repo : "");
    if (esc == NULL) {
        return false;
    }
    GString *payload = g_string_new(NULL);
    g_string_append_printf(
        payload,
        "{\"op\":\"git_diff\",\"repoPath\":\"%s\",\"staged\":%s}",
        esc,
        staged ? "true" : "false"
    );
    free(esc);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_host_effect(
        &app->ctrl,
        "host_process_runtime_required",
        payload->str,
        &res
    );
    g_string_free(payload, TRUE);

    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char code[64];
        code[0] = '\0';
        if (res.json != NULL) {
            (void)brulion_gtk_json_extract_string(res.json, "code", code, sizeof(code));
        }
        if (strcmp(code, "delegate_rust_ffi") == 0
            || strcmp(code, "host_effect_unavailable") == 0
            || strcmp(code, "host_process_runtime_required") == 0) {
            set_code_ext_status_label(
                app->code_diff_error_label,
                brulion_gtk_ui_text(
                    loc,
                    "Git diff unavailable: host process executor (host_process_runtime_required) is not attached.",
                    "Diff Git niedostępny: wykonawca procesów hosta (host_process_runtime_required) nie jest podłączony.",
                    "Git-Diff nicht verfügbar: Host-Prozess-Executor (host_process_runtime_required) ist nicht verbunden."
                ),
                true
            );
        } else {
            char *err = brulion_view_extract_rpc_error(res.json);
            set_code_ext_status_label(app->code_diff_error_label, err, true);
            g_free(err);
        }
        brulion_rpc_result_free(&res);
        brulion_shell_update_host_banner(app);
        return false;
    }

    bool ok = brulion_code_load_diff_text(app, res.json);
    brulion_rpc_result_free(&res);
    return ok;
}

static void on_code_diff_load_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL) return;
    const char *repo = app->code_repo_entry != NULL ? gtk_editable_get_text(GTK_EDITABLE(app->code_repo_entry)) : "";
    bool staged = app->code_diff_staged_check != NULL && gtk_check_button_get_active(app->code_diff_staged_check);
    (void)brulion_code_load_diff_from_host(app, repo, staged);
}

/* =========================================================================
 * Wave 3: Host-Wired PTY Terminal Panel (Code mode)
 * ========================================================================= */

static void pty_set_buttons_state(BrulionAppState *app) {
    if (app == NULL) return;
    gboolean is_open = (app->code_pty_open && !app->app_locked) ? TRUE : FALSE;
    if (app->code_pty_close_btn != NULL) gtk_widget_set_sensitive(GTK_WIDGET(app->code_pty_close_btn), is_open);
    if (app->code_pty_read_btn != NULL) gtk_widget_set_sensitive(GTK_WIDGET(app->code_pty_read_btn), is_open);
    if (app->code_pty_resize_btn != NULL) gtk_widget_set_sensitive(GTK_WIDGET(app->code_pty_resize_btn), is_open);
    if (app->code_pty_send_btn != NULL) gtk_widget_set_sensitive(GTK_WIDGET(app->code_pty_send_btn), is_open);
}

static void pty_report_failure(BrulionAppState *app, const char *fallback_code, const BrulionRpcResult *res) {
    char code[64];
    code[0] = '\0';
    if (res != NULL && res->json != NULL) {
        (void)brulion_gtk_json_extract_string(res->json, "code", code, sizeof(code));
    }
    if (code[0] == '\0' && fallback_code != NULL) {
        (void)snprintf(code, sizeof(code), "%s", fallback_code);
    }
    char *raw_err = (res != NULL && res->json != NULL) ? brulion_view_extract_rpc_error(res->json) : NULL;
    char msg[320];
    brulion_wave3_format_pty_error(app->ctrl.locale, code, raw_err != NULL ? raw_err : "", msg, sizeof(msg));
    g_free(raw_err);
    set_code_ext_status_label(app->code_pty_error_label, msg, true);
    brulion_shell_update_host_banner(app);
    pty_set_buttons_state(app);
}

bool brulion_code_pty_open(BrulionAppState *app, int cols, int rows, const char *cwd) {
    if (app == NULL || !app->ctrl.session_open) {
        return false;
    }
    if (app->app_locked) {
        pty_report_failure(app, "app_locked", NULL);
        return false;
    }
    if (cols < 10) cols = 80;
    if (cols > 500) cols = 500;
    if (rows < 4) rows = 24;
    if (rows > 200) rows = 200;
    app->code_pty_cols = cols;
    app->code_pty_rows = rows;

    const char *eff_cwd = (cwd != NULL && cwd[0] != '\0') ? cwd : app->ctrl.active_vault_path;
    char *esc_cwd = brulion_gtk_json_escape(eff_cwd != NULL ? eff_cwd : "");
    if (esc_cwd == NULL) {
        return false;
    }
    GString *payload = g_string_new(NULL);
    g_string_append_printf(
        payload,
        "{\"op\":\"pty_spawn\",\"cols\":%d,\"rows\":%d,\"cwd\":\"%s\"}",
        cols,
        rows,
        esc_cwd
    );
    free(esc_cwd);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_host_effect(&app->ctrl, "host_pty_required", payload->str, &res);
    g_string_free(payload, TRUE);

    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        app->code_pty_open = false;
        brulion_gtk_secure_zero(app->code_pty_session_id, sizeof(app->code_pty_session_id));
        pty_report_failure(app, "host_pty_required", &res);
        brulion_rpc_result_free(&res);
        return false;
    }

    char sid[128];
    sid[0] = '\0';
    if (!brulion_gtk_json_extract_string(res.json, "sessionId", sid, sizeof(sid)) || sid[0] == '\0') {
        app->code_pty_open = false;
        pty_report_failure(app, "invalid_pty_response", &res);
        brulion_rpc_result_free(&res);
        return false;
    }
    brulion_rpc_result_free(&res);

    (void)snprintf(app->code_pty_session_id, sizeof(app->code_pty_session_id), "%s", sid);
    app->code_pty_open = true;
    set_code_ext_status_label(app->code_pty_error_label, NULL, false);
    char *status = g_strdup_printf(
        "%s (%d×%d · %s)",
        brulion_gtk_ui_text(app->ctrl.locale, "PTY session open", "Sesja PTY otwarta", "PTY-Sitzung geöffnet"),
        cols,
        rows,
        sid
    );
    set_code_ext_status_label(app->code_pty_status_label, status, false);
    g_free(status);
    pty_set_buttons_state(app);
    return true;
}

bool brulion_code_pty_read(BrulionAppState *app, uint32_t timeout_ms) {
    if (app == NULL || !app->ctrl.session_open) {
        return false;
    }
    if (app->app_locked) {
        pty_report_failure(app, "app_locked", NULL);
        return false;
    }
    if (!app->code_pty_open || app->code_pty_session_id[0] == '\0') {
        pty_report_failure(app, "pty_not_open", NULL);
        return false;
    }
    char *esc_sid = brulion_gtk_json_escape(app->code_pty_session_id);
    if (esc_sid == NULL) {
        return false;
    }
    GString *payload = g_string_new(NULL);
    g_string_append_printf(
        payload,
        "{\"op\":\"pty_read\",\"sessionId\":\"%s\",\"timeoutMs\":%u}",
        esc_sid,
        timeout_ms
    );
    free(esc_sid);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_host_effect(&app->ctrl, "host_pty_required", payload->str, &res);
    g_string_free(payload, TRUE);

    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        pty_report_failure(app, "host_pty_required", &res);
        brulion_rpc_result_free(&res);
        return false;
    }

    char *screen_txt = NULL;
    size_t slen = 0u;
    if (brulion_gtk_json_extract_string_alloc(res.json, "text", &screen_txt, &slen)
        && screen_txt != NULL && app->code_pty_output_buffer != NULL) {
        gtk_text_buffer_set_text(app->code_pty_output_buffer, screen_txt, (gint)slen);
    }
    free(screen_txt);
    set_code_ext_status_label(app->code_pty_error_label, NULL, false);
    brulion_rpc_result_free(&res);
    return true;
}

bool brulion_code_pty_write(BrulionAppState *app, const char *data) {
    if (app == NULL || !app->ctrl.session_open) {
        return false;
    }
    if (app->app_locked) {
        pty_report_failure(app, "app_locked", NULL);
        return false;
    }
    if (!app->code_pty_open || app->code_pty_session_id[0] == '\0') {
        pty_report_failure(app, "pty_not_open", NULL);
        return false;
    }
    char *esc_sid = brulion_gtk_json_escape(app->code_pty_session_id);
    char *esc_data = brulion_gtk_json_escape(data != NULL ? data : "");
    if (esc_sid == NULL || esc_data == NULL) {
        free(esc_sid);
        free(esc_data);
        return false;
    }
    GString *payload = g_string_new(NULL);
    g_string_append_printf(
        payload,
        "{\"op\":\"pty_write\",\"sessionId\":\"%s\",\"data\":\"%s\"}",
        esc_sid,
        esc_data
    );
    free(esc_sid);
    free(esc_data);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_host_effect(&app->ctrl, "host_pty_required", payload->str, &res);
    g_string_free(payload, TRUE);

    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error) {
        pty_report_failure(app, "host_pty_required", &res);
        brulion_rpc_result_free(&res);
        return false;
    }
    brulion_rpc_result_free(&res);
    set_code_ext_status_label(app->code_pty_error_label, NULL, false);
    (void)brulion_code_pty_read(app, 50u);
    return true;
}

bool brulion_code_pty_resize(BrulionAppState *app, int cols, int rows) {
    if (app == NULL || !app->ctrl.session_open) {
        return false;
    }
    if (app->app_locked) {
        pty_report_failure(app, "app_locked", NULL);
        return false;
    }
    if (!app->code_pty_open || app->code_pty_session_id[0] == '\0') {
        pty_report_failure(app, "pty_not_open", NULL);
        return false;
    }
    if (cols < 10) cols = 10;
    if (cols > 500) cols = 500;
    if (rows < 4) rows = 4;
    if (rows > 200) rows = 200;

    char *esc_sid = brulion_gtk_json_escape(app->code_pty_session_id);
    if (esc_sid == NULL) {
        return false;
    }
    GString *payload = g_string_new(NULL);
    g_string_append_printf(
        payload,
        "{\"op\":\"pty_resize\",\"sessionId\":\"%s\",\"cols\":%d,\"rows\":%d}",
        esc_sid,
        cols,
        rows
    );
    free(esc_sid);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_host_effect(&app->ctrl, "host_pty_required", payload->str, &res);
    g_string_free(payload, TRUE);

    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error) {
        pty_report_failure(app, "host_pty_required", &res);
        brulion_rpc_result_free(&res);
        return false;
    }
    brulion_rpc_result_free(&res);
    app->code_pty_cols = cols;
    app->code_pty_rows = rows;
    set_code_ext_status_label(app->code_pty_error_label, NULL, false);
    return true;
}

bool brulion_code_pty_close(BrulionAppState *app) {
    if (app == NULL) {
        return false;
    }
    if (app->code_pty_session_id[0] == '\0') {
        app->code_pty_open = false;
        pty_set_buttons_state(app);
        return true;
    }
    char *esc_sid = brulion_gtk_json_escape(app->code_pty_session_id);
    bool ok = true;
    if (esc_sid != NULL && app->ctrl.session_open && !app->app_locked) {
        GString *payload = g_string_new(NULL);
        g_string_append_printf(payload, "{\"op\":\"pty_kill\",\"sessionId\":\"%s\"}", esc_sid);
        BrulionRpcResult res;
        uint32_t st = brulion_gtk_controller_host_effect(&app->ctrl, "host_pty_required", payload->str, &res);
        g_string_free(payload, TRUE);
        if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error) {
            ok = false;
            pty_report_failure(app, "host_pty_required", &res);
        }
        brulion_rpc_result_free(&res);
    }
    free(esc_sid);
    brulion_gtk_secure_zero(app->code_pty_session_id, sizeof(app->code_pty_session_id));
    app->code_pty_open = false;
    if (ok) {
        set_code_ext_status_label(
            app->code_pty_status_label,
            brulion_gtk_ui_text(app->ctrl.locale, "PTY session closed.", "Sesja PTY zamknięta.", "PTY-Sitzung geschlossen."),
            false
        );
    }
    pty_set_buttons_state(app);
    return ok;
}

static void on_pty_open_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL) return;
    const char *cwd = app->code_pty_cwd_entry != NULL ? gtk_editable_get_text(GTK_EDITABLE(app->code_pty_cwd_entry)) : "";
    (void)brulion_code_pty_open(app, app->code_pty_cols > 0 ? app->code_pty_cols : 80, app->code_pty_rows > 0 ? app->code_pty_rows : 24, cwd);
}

static void on_pty_close_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    (void)brulion_code_pty_close((BrulionAppState *)user_data);
}

static void on_pty_read_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    (void)brulion_code_pty_read((BrulionAppState *)user_data, 50u);
}

static void on_pty_resize_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    (void)brulion_code_pty_resize((BrulionAppState *)user_data, 100, 30);
}

static void on_pty_send_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || app->code_pty_input_entry == NULL) return;
    const char *txt = gtk_editable_get_text(GTK_EDITABLE(app->code_pty_input_entry));
    if (txt == NULL || txt[0] == '\0') return;
    char *with_nl = g_strdup_printf("%s\n", txt);
    if (brulion_code_pty_write(app, with_nl)) {
        gtk_editable_set_text(GTK_EDITABLE(app->code_pty_input_entry), "");
    }
    g_free(with_nl);
}

static void on_pty_input_activate(GtkEntry *entry, gpointer user_data) {
    (void)entry;
    on_pty_send_clicked(NULL, user_data);
}

/* =========================================================================
 * Wave 3: Declarative Extension ViewTree Bounded Recursive GTK4 Renderer
 * ========================================================================= */

typedef struct ExtActionCtx {
    BrulionAppState *app;
    char *ext_id;
    char *command_id;
    char *args_json;
    char *link_target;
} ExtActionCtx;

static void ext_action_ctx_free(gpointer data) {
    ExtActionCtx *ctx = (ExtActionCtx *)data;
    if (ctx == NULL) return;
    g_free(ctx->ext_id);
    g_free(ctx->command_id);
    g_free(ctx->args_json);
    g_free(ctx->link_target);
    g_free(ctx);
}

bool brulion_ext_run_command(
    BrulionAppState *app,
    const char *ext_id,
    const char *command_id,
    const char *args
) {
    if (app == NULL || !app->ctrl.session_open) {
        return false;
    }
    if (app->app_locked) {
        char msg[256];
        brulion_wave3_format_ext_error(app->ctrl.locale, "app_locked", "", msg, sizeof(msg));
        set_code_ext_status_label(app->ext_viewtree_error_label, msg, true);
        return false;
    }
    const char *eid = (ext_id != NULL && ext_id[0] != '\0') ? ext_id : app->ext_active_id;
    if (eid == NULL || eid[0] == '\0' || command_id == NULL || command_id[0] == '\0') {
        char msg[256];
        brulion_wave3_format_ext_error(app->ctrl.locale, "invalid_params", "Extension ID and command ID are required.", msg, sizeof(msg));
        set_code_ext_status_label(app->ext_viewtree_error_label, msg, true);
        return false;
    }

    char *esc_e = brulion_gtk_json_escape(eid);
    char *esc_c = brulion_gtk_json_escape(command_id);
    char *esc_a = brulion_gtk_json_escape(args != NULL ? args : "");
    if (esc_e == NULL || esc_c == NULL || esc_a == NULL) {
        free(esc_e);
        free(esc_c);
        free(esc_a);
        return false;
    }
    GString *payload = g_string_new(NULL);
    g_string_append_printf(
        payload,
        "{\"extId\":\"%s\",\"commandId\":\"%s\",\"args\":\"%s\"}",
        esc_e,
        esc_c,
        esc_a
    );
    free(esc_e);
    free(esc_c);
    free(esc_a);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "extensions.runCommand", payload->str, &res);
    g_string_free(payload, TRUE);

    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char code[64];
        code[0] = '\0';
        if (res.json != NULL) {
            (void)brulion_gtk_json_extract_string(res.json, "code", code, sizeof(code));
        }
        char *raw = res.json != NULL ? brulion_view_extract_rpc_error(res.json) : NULL;
        char msg[320];
        brulion_wave3_format_ext_error(app->ctrl.locale, code, raw != NULL ? raw : "", msg, sizeof(msg));
        g_free(raw);
        set_code_ext_status_label(app->ext_viewtree_error_label, msg, true);
        brulion_rpc_result_free(&res);
        brulion_shell_update_host_banner(app);
        return false;
    }

    (void)snprintf(app->ext_last_command_id, sizeof(app->ext_last_command_id), "%s", command_id);
    (void)snprintf(app->ext_last_command_result, sizeof(app->ext_last_command_result), "%s", res.json);
    brulion_rpc_result_free(&res);

    set_code_ext_status_label(app->ext_viewtree_error_label, NULL, false);
    char *ok_msg = g_strdup_printf(
        "%s: %s",
        brulion_gtk_ui_text(app->ctrl.locale, "Executed command", "Wykonano polecenie", "Befehl ausgeführt"),
        command_id
    );
    set_code_ext_status_label(app->ext_viewtree_status_label, ok_msg, false);
    g_free(ok_msg);
    return true;
}

static void on_vt_button_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    ExtActionCtx *ctx = (ExtActionCtx *)user_data;
    if (ctx == NULL || ctx->app == NULL) return;
    if (ctx->command_id != NULL && ctx->command_id[0] != '\0') {
        (void)brulion_ext_run_command(ctx->app, ctx->ext_id, ctx->command_id, ctx->args_json);
    }
}

static void on_vt_link_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    ExtActionCtx *ctx = (ExtActionCtx *)user_data;
    if (ctx == NULL || ctx->app == NULL || ctx->link_target == NULL || ctx->link_target[0] == '\0') {
        return;
    }
    if (ctx->app->app_locked) {
        char msg[256];
        brulion_wave3_format_ext_error(ctx->app->ctrl.locale, "app_locked", "", msg, sizeof(msg));
        set_code_ext_status_label(ctx->app->ext_viewtree_error_label, msg, true);
        return;
    }
    if (!brulion_viewtree_is_safe_link(ctx->link_target)) {
        char msg[256];
        brulion_wave3_format_ext_error(ctx->app->ctrl.locale, "view_tree_unsafe_link", ctx->link_target, msg, sizeof(msg));
        set_code_ext_status_label(ctx->app->ext_viewtree_error_label, msg, true);
        return;
    }
    if (strchr(ctx->link_target, ':') != NULL) {
        char *msg = g_strdup_printf("Safe link: %s", ctx->link_target);
        set_code_ext_status_label(ctx->app->ext_viewtree_status_label, msg, false);
        g_free(msg);
    } else {
        (void)brulion_shell_open_page(ctx->app, ctx->link_target);
    }
}

static void on_vt_toggle_toggled(GtkCheckButton *cb, gpointer user_data) {
    ExtActionCtx *ctx = (ExtActionCtx *)user_data;
    if (ctx == NULL || ctx->app == NULL) return;
    if (ctx->command_id != NULL && ctx->command_id[0] != '\0') {
        const char *arg = gtk_check_button_get_active(cb) ? "true" : "false";
        (void)brulion_ext_run_command(ctx->app, ctx->ext_id, ctx->command_id, arg);
    }
}

static GtkWidget *build_viewtree_widget_rec(
    BrulionAppState *app,
    const BrulionViewTreeNode *node,
    size_t *out_count
) {
    if (app == NULL || node == NULL || node->depth > BRULION_VIEWTREE_MAX_DEPTH
        || *out_count >= BRULION_VIEWTREE_MAX_NODES) {
        return NULL;
    }
    (*out_count)++;

    const char *disp = (node->text != NULL && node->text[0] != '\0')
        ? node->text
        : ((node->title != NULL && node->title[0] != '\0') ? node->title : node->id);

    switch (node->kind) {
        case BRULION_VT_COLUMN:
        case BRULION_VT_LIST:
        case BRULION_VT_CARD: {
            GtkWidget *box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 6);
            if (node->kind == BRULION_VT_CARD) {
                gtk_widget_add_css_class(box, "brulion-view-card");
                gtk_widget_add_css_class(box, "brulion-ext-card");
            }
            if (node->title != NULL && node->title[0] != '\0' && node->kind == BRULION_VT_CARD) {
                GtkWidget *tl = gtk_label_new(node->title);
                gtk_label_set_xalign(GTK_LABEL(tl), 0.0f);
                gtk_widget_add_css_class(tl, "brulion-view-title");
                gtk_box_append(GTK_BOX(box), tl);
            }
            for (size_t i = 0u; i < node->child_count; ++i) {
                GtkWidget *cw = build_viewtree_widget_rec(app, node->children[i], out_count);
                if (cw != NULL) {
                    gtk_box_append(GTK_BOX(box), cw);
                }
            }
            return box;
        }
        case BRULION_VT_ROW:
        case BRULION_VT_GRID: {
            GtkWidget *row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
            for (size_t i = 0u; i < node->child_count; ++i) {
                GtkWidget *cw = build_viewtree_widget_rec(app, node->children[i], out_count);
                if (cw != NULL) {
                    gtk_box_append(GTK_BOX(row), cw);
                }
            }
            return row;
        }
        case BRULION_VT_HEADING: {
            GtkWidget *lbl = gtk_label_new(disp != NULL ? disp : "");
            gtk_label_set_xalign(GTK_LABEL(lbl), 0.0f);
            gtk_label_set_wrap(GTK_LABEL(lbl), TRUE);
            gtk_widget_add_css_class(lbl, "brulion-view-title");
            return lbl;
        }
        case BRULION_VT_BADGE:
        case BRULION_VT_STATS: {
            char *btxt = (node->value != NULL && node->value[0] != '\0')
                ? g_strdup_printf("%s: %s", disp != NULL ? disp : "", node->value)
                : g_strdup(disp != NULL ? disp : "");
            GtkWidget *lbl = gtk_label_new(btxt);
            gtk_widget_add_css_class(lbl, "brulion-agent-badge");
            gtk_widget_add_css_class(lbl, "brulion-ext-badge");
            g_free(btxt);
            return lbl;
        }
        case BRULION_VT_DIVIDER:
            return gtk_separator_new(GTK_ORIENTATION_HORIZONTAL);
        case BRULION_VT_PROGRESS: {
            GtkWidget *pbox = gtk_box_new(GTK_ORIENTATION_VERTICAL, 4);
            char *ptxt = g_strdup_printf("%s (%.0f/%.0f)", disp != NULL ? disp : "Progress", node->numeric_value, node->numeric_max);
            GtkWidget *pl = gtk_label_new(ptxt);
            gtk_label_set_xalign(GTK_LABEL(pl), 0.0f);
            gtk_widget_add_css_class(pl, "brulion-muted");
            GtkWidget *bar = gtk_progress_bar_new();
            double frac = (node->numeric_max > 0.0) ? (node->numeric_value / node->numeric_max) : 0.0;
            if (frac < 0.0) frac = 0.0;
            if (frac > 1.0) frac = 1.0;
            gtk_progress_bar_set_fraction(GTK_PROGRESS_BAR(bar), frac);
            brulion_shell_set_a11y(bar, ptxt, ptxt);
            g_free(ptxt);
            gtk_box_append(GTK_BOX(pbox), pl);
            gtk_box_append(GTK_BOX(pbox), bar);
            return pbox;
        }
        case BRULION_VT_BUTTON:
        case BRULION_VT_OPEN: {
            const char *blbl = (disp != NULL && disp[0] != '\0') ? disp : "Action";
            GtkWidget *btn = gtk_button_new_with_label(blbl);
            gtk_widget_set_halign(btn, GTK_ALIGN_START);
            if (node->tone != NULL && g_ascii_strcasecmp(node->tone, "accent") == 0) {
                gtk_widget_add_css_class(btn, "brulion-accent-button");
            }
            brulion_shell_set_a11y(btn, blbl, node->action_id != NULL && node->action_id[0] != '\0' ? node->action_id : blbl);
            ExtActionCtx *ctx = g_new0(ExtActionCtx, 1);
            ctx->app = app;
            ctx->ext_id = g_strdup(node->ext_id);
            ctx->command_id = g_strdup(node->action_id);
            ctx->args_json = g_strdup(node->args_json);
            g_signal_connect_data(
                btn,
                "clicked",
                G_CALLBACK(on_vt_button_clicked),
                ctx,
                (GClosureNotify)(void (*)(void))ext_action_ctx_free,
                0
            );
            return btn;
        }
        case BRULION_VT_LINK: {
            const char *llbl = (disp != NULL && disp[0] != '\0') ? disp : node->target;
            GtkWidget *btn = gtk_button_new_with_label(llbl != NULL ? llbl : "Link");
            gtk_widget_add_css_class(btn, "flat");
            gtk_widget_add_css_class(btn, "brulion-outliner-chip");
            gtk_widget_add_css_class(btn, "is-wikilink");
            gtk_widget_set_halign(btn, GTK_ALIGN_START);
            brulion_shell_set_a11y(btn, llbl != NULL ? llbl : "Extension link", node->target != NULL ? node->target : "Open target");
            ExtActionCtx *ctx = g_new0(ExtActionCtx, 1);
            ctx->app = app;
            ctx->link_target = g_strdup(node->target);
            g_signal_connect_data(
                btn,
                "clicked",
                G_CALLBACK(on_vt_link_clicked),
                ctx,
                (GClosureNotify)(void (*)(void))ext_action_ctx_free,
                0
            );
            return btn;
        }
        case BRULION_VT_INPUT: {
            GtkWidget *ibox = gtk_box_new(GTK_ORIENTATION_VERTICAL, 4);
            const char *ilbl = (node->title != NULL && node->title[0] != '\0')
                ? node->title
                : (node->text != NULL && node->text[0] != '\0' ? node->text : node->id);
            if (ilbl != NULL && ilbl[0] != '\0') {
                GtkWidget *l = gtk_label_new(ilbl);
                gtk_label_set_xalign(GTK_LABEL(l), 0.0f);
                gtk_widget_add_css_class(l, "brulion-muted");
                gtk_box_append(GTK_BOX(ibox), l);
            }
            GtkWidget *entry = gtk_entry_new();
            if (node->placeholder != NULL && node->placeholder[0] != '\0') {
                gtk_entry_set_placeholder_text(GTK_ENTRY(entry), node->placeholder);
            }
            if (node->value != NULL && node->value[0] != '\0') {
                gtk_editable_set_text(GTK_EDITABLE(entry), node->value);
            }
            brulion_shell_configure_editable_ime(entry, GTK_INPUT_PURPOSE_FREE_FORM, GTK_INPUT_HINT_SPELLCHECK);
            brulion_shell_set_a11y(entry, ilbl != NULL && ilbl[0] != '\0' ? ilbl : "Extension input", "Declarative extension input field");
            gtk_box_append(GTK_BOX(ibox), entry);
            return ibox;
        }
        case BRULION_VT_TOGGLE:
        case BRULION_VT_CHECK: {
            const char *tlbl = (disp != NULL && disp[0] != '\0') ? disp : "Toggle";
            GtkWidget *cb = gtk_check_button_new_with_label(tlbl);
            gtk_check_button_set_active(GTK_CHECK_BUTTON(cb), node->checked ? TRUE : FALSE);
            brulion_shell_set_a11y(cb, tlbl, "Declarative extension toggle control");
            if (node->action_id != NULL && node->action_id[0] != '\0') {
                ExtActionCtx *ctx = g_new0(ExtActionCtx, 1);
                ctx->app = app;
                ctx->ext_id = g_strdup(node->ext_id);
                ctx->command_id = g_strdup(node->action_id);
                g_signal_connect_data(
                    cb,
                    "toggled",
                    G_CALLBACK(on_vt_toggle_toggled),
                    ctx,
                    (GClosureNotify)(void (*)(void))ext_action_ctx_free,
                    0
                );
            }
            return cb;
        }
        case BRULION_VT_TEXT:
        case BRULION_VT_MARKDOWN:
        case BRULION_VT_EMPTY:
        case BRULION_VT_UNKNOWN:
        default: {
            GtkWidget *lbl = gtk_label_new(disp != NULL ? disp : "");
            gtk_label_set_xalign(GTK_LABEL(lbl), 0.0f);
            gtk_label_set_wrap(GTK_LABEL(lbl), TRUE);
            if (node->kind == BRULION_VT_EMPTY) {
                gtk_widget_add_css_class(lbl, "brulion-muted");
            }
            return lbl;
        }
    }
}

bool brulion_ext_apply_viewtree_json(
    BrulionAppState *app,
    const char *ext_id,
    const char *view_id,
    const char *json
) {
    if (app == NULL) {
        return false;
    }
    brulion_view_clear_box(app->ext_viewtree_container);
    app->ext_viewtree_rendered_nodes = 0u;
    if (app->app_locked) {
        char msg[256];
        brulion_wave3_format_ext_error(app->ctrl.locale, "app_locked", "", msg, sizeof(msg));
        set_code_ext_status_label(app->ext_viewtree_error_label, msg, true);
        return false;
    }

    BrulionViewTreeDoc doc;
    if (!brulion_viewtree_decode(json, ext_id, view_id, &doc)) {
        char msg[320];
        brulion_wave3_format_ext_error(app->ctrl.locale, doc.error_code, doc.error_message, msg, sizeof(msg));
        set_code_ext_status_label(app->ext_viewtree_error_label, msg, true);
        set_code_ext_status_label(app->ext_viewtree_status_label, NULL, false);
        brulion_viewtree_doc_free(&doc);
        return false;
    }

    (void)snprintf(app->ext_active_id, sizeof(app->ext_active_id), "%s", doc.ext_id != NULL ? doc.ext_id : "");
    (void)snprintf(app->ext_active_view_id, sizeof(app->ext_active_view_id), "%s", doc.view_id != NULL ? doc.view_id : "");

    size_t rendered = 0u;
    GtkWidget *root_w = build_viewtree_widget_rec(app, doc.root, &rendered);
    if (root_w != NULL && app->ext_viewtree_container != NULL) {
        gtk_box_append(GTK_BOX(app->ext_viewtree_container), root_w);
    }
    app->ext_viewtree_rendered_nodes = rendered;

    if (app->ext_viewtree_title_label != NULL) {
        gtk_label_set_text(app->ext_viewtree_title_label, doc.title != NULL && doc.title[0] != '\0' ? doc.title : "Extension View");
    }
    set_code_ext_status_label(app->ext_viewtree_error_label, NULL, false);
    char *st_msg = g_strdup_printf(
        "%s: %s (%zu)",
        brulion_gtk_ui_text(app->ctrl.locale, "Rendered ViewTree", "Wyrenderowano widok", "ViewTree gerendert"),
        doc.title != NULL ? doc.title : "",
        rendered
    );
    set_code_ext_status_label(app->ext_viewtree_status_label, st_msg, false);
    g_free(st_msg);
    brulion_viewtree_doc_free(&doc);
    return true;
}

bool brulion_ext_render_view(BrulionAppState *app, const char *ext_id, const char *view_id) {
    if (app == NULL || !app->ctrl.session_open) {
        return false;
    }
    if (app->app_locked) {
        brulion_view_clear_box(app->ext_viewtree_container);
        app->ext_viewtree_rendered_nodes = 0u;
        char msg[256];
        brulion_wave3_format_ext_error(app->ctrl.locale, "app_locked", "", msg, sizeof(msg));
        set_code_ext_status_label(app->ext_viewtree_error_label, msg, true);
        return false;
    }
    const char *eid = (ext_id != NULL && ext_id[0] != '\0') ? ext_id : "nawyki";
    const char *vid = (view_id != NULL && view_id[0] != '\0') ? view_id : "overview";

    char *esc_e = brulion_gtk_json_escape(eid);
    char *esc_v = brulion_gtk_json_escape(vid);
    if (esc_e == NULL || esc_v == NULL) {
        free(esc_e);
        free(esc_v);
        return false;
    }
    GString *payload = g_string_new(NULL);
    g_string_append_printf(payload, "{\"extId\":\"%s\",\"viewId\":\"%s\"}", esc_e, esc_v);
    free(esc_e);
    free(esc_v);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "extensions.sandboxRenderView", payload->str, &res);
    g_string_free(payload, TRUE);

    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        brulion_view_clear_box(app->ext_viewtree_container);
        app->ext_viewtree_rendered_nodes = 0u;
        char code[64];
        code[0] = '\0';
        if (res.json != NULL) {
            (void)brulion_gtk_json_extract_string(res.json, "code", code, sizeof(code));
        }
        char *raw = res.json != NULL ? brulion_view_extract_rpc_error(res.json) : NULL;
        char msg[320];
        brulion_wave3_format_ext_error(app->ctrl.locale, code, raw != NULL ? raw : "", msg, sizeof(msg));
        g_free(raw);
        set_code_ext_status_label(app->ext_viewtree_error_label, msg, true);
        brulion_rpc_result_free(&res);
        brulion_shell_update_host_banner(app);
        return false;
    }

    bool ok = brulion_ext_apply_viewtree_json(app, eid, vid, res.json);
    brulion_rpc_result_free(&res);
    return ok;
}

static void on_ext_render_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL) return;
    const char *eid = app->ext_id_entry != NULL ? gtk_editable_get_text(GTK_EDITABLE(app->ext_id_entry)) : "nawyki";
    const char *vid = app->ext_view_id_entry != NULL ? gtk_editable_get_text(GTK_EDITABLE(app->ext_view_id_entry)) : "overview";
    (void)brulion_ext_render_view(app, eid, vid);
}

static void on_extension_contrib_row_activated(GtkListBox *box, GtkListBoxRow *row, gpointer user_data) {
    (void)box;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || row == NULL) return;
    const char *eid = (const char *)g_object_get_data(G_OBJECT(row), "brulion-contrib-ext");
    const char *cid = (const char *)g_object_get_data(G_OBJECT(row), "brulion-contrib-id");
    const char *kind = (const char *)g_object_get_data(G_OBJECT(row), "brulion-contrib-kind");
    if (eid == NULL || cid == NULL) return;
    if (kind != NULL && g_ascii_strcasecmp(kind, "view") == 0) {
        (void)brulion_ext_render_view(app, eid, cid);
    } else {
        (void)brulion_ext_run_command(app, eid, cid, "");
    }
}

void brulion_views_clear_code_ext_caches(BrulionAppState *app) {
    if (app == NULL) {
        return;
    }
    /* Scrub Extension ViewTree */
    brulion_view_clear_box(app->ext_viewtree_container);
    app->ext_viewtree_rendered_nodes = 0u;
    app->ext_active_id[0] = '\0';
    app->ext_active_view_id[0] = '\0';
    app->ext_last_command_id[0] = '\0';
    brulion_gtk_secure_zero(app->ext_last_command_result, sizeof(app->ext_last_command_result));
    set_code_ext_status_label(app->ext_viewtree_status_label, NULL, false);
    set_code_ext_status_label(app->ext_viewtree_error_label, NULL, false);

    /* Scrub Code mode git-diff */
    brulion_git_diff_free(&app->code_diff_doc);
    app->code_diff_selected_file = 0u;
    brulion_view_clear_list(app->code_diff_files_list);
    brulion_view_clear_box(app->code_diff_lines_box);
    set_code_ext_status_label(app->code_diff_status_label, NULL, false);
    set_code_ext_status_label(app->code_diff_error_label, NULL, false);

    /* Scrub PTY session & terminal buffers */
    if (app->code_pty_session_id[0] != '\0') {
        brulion_gtk_secure_zero(app->code_pty_session_id, sizeof(app->code_pty_session_id));
    }
    app->code_pty_open = false;
    if (app->code_pty_output_buffer != NULL) {
        gtk_text_buffer_set_text(app->code_pty_output_buffer, "", -1);
    }
    if (app->code_pty_input_entry != NULL) {
        gtk_editable_set_text(GTK_EDITABLE(app->code_pty_input_entry), "");
    }
    set_code_ext_status_label(app->code_pty_status_label, NULL, false);
    set_code_ext_status_label(app->code_pty_error_label, NULL, false);
    pty_set_buttons_state(app);
}

/* =========================================================================
 * Refreshers
 * ========================================================================= */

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
    if (app->code_repo_entry != NULL
        && gtk_editable_get_text(GTK_EDITABLE(app->code_repo_entry))[0] == '\0'
        && app->ctrl.active_vault_path[0] != '\0') {
        gtk_editable_set_text(GTK_EDITABLE(app->code_repo_entry), app->ctrl.active_vault_path);
    }
    if (app->code_pty_cwd_entry != NULL
        && gtk_editable_get_text(GTK_EDITABLE(app->code_pty_cwd_entry))[0] == '\0'
        && app->ctrl.active_vault_path[0] != '\0') {
        gtk_editable_set_text(GTK_EDITABLE(app->code_pty_cwd_entry), app->ctrl.active_vault_path);
    }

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
            gtk_list_box_row_set_activatable(row, TRUE);
            g_object_set_data_full(G_OBJECT(row), "brulion-contrib-ext", g_strdup(ext_id), g_free);
            g_object_set_data_full(G_OBJECT(row), "brulion-contrib-id", g_strdup(cid), g_free);
            g_object_set_data_full(G_OBJECT(row), "brulion-contrib-kind", g_strdup(kind), g_free);
            gtk_list_box_row_set_child(row, row_w);
            gtk_list_box_append(app->extension_list, GTK_WIDGET(row));
        }
    }
    if (count == 0u) {
        gtk_label_set_text(app->extension_output, "No active extension contributions.");
        brulion_view_append_empty_row(app->extension_list, "Enable and approve an extension to see its contributions.");
    } else {
        char *msg = g_strdup_printf("%zu active contribution(s) — click to render or run.", count);
        gtk_label_set_text(app->extension_output, msg);
        g_free(msg);
    }
    brulion_json_free(root);
    brulion_rpc_result_free(&res);
    brulion_shell_update_host_banner(app);
}

/* =========================================================================
 * View Builders
 * ========================================================================= */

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

    /* 18. projects (Code mode: projects + structured unified git-diff viewer + host-wired PTY) */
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

        /* Structured Unified Git-Diff Viewer */
        GtkWidget *diff_hdr = gtk_label_new("Git diff viewer");
        gtk_label_set_xalign(GTK_LABEL(diff_hdr), 0.0f);
        gtk_widget_add_css_class(diff_hdr, "brulion-view-title");
        gtk_box_append(GTK_BOX(box), diff_hdr);

        GtkWidget *diff_bar = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6);
        app->code_repo_entry = GTK_ENTRY(gtk_entry_new());
        gtk_entry_set_placeholder_text(app->code_repo_entry, "Repository path");
        gtk_widget_set_hexpand(GTK_WIDGET(app->code_repo_entry), TRUE);
        brulion_shell_configure_editable_ime(
            GTK_WIDGET(app->code_repo_entry),
            GTK_INPUT_PURPOSE_FREE_FORM,
            (GtkInputHints)(GTK_INPUT_HINT_NO_SPELLCHECK | GTK_INPUT_HINT_NO_EMOJI)
        );
        brulion_shell_set_a11y(GTK_WIDGET(app->code_repo_entry), "Git repository path", "Path to git repository for diff inspection");
        gtk_box_append(GTK_BOX(diff_bar), GTK_WIDGET(app->code_repo_entry));

        GtkWidget *staged_cb = gtk_check_button_new_with_label("Staged");
        app->code_diff_staged_check = GTK_CHECK_BUTTON(staged_cb);
        brulion_shell_set_a11y(staged_cb, "Show staged diff", "Inspect staged (--cached) git changes");
        gtk_box_append(GTK_BOX(diff_bar), staged_cb);

        GtkWidget *diff_btn = gtk_button_new_with_label("Load git diff");
        app->code_diff_load_btn = GTK_BUTTON(diff_btn);
        brulion_shell_set_a11y(diff_btn, "Load git diff", "Run host git_diff executor and render structured unified diff");
        g_signal_connect(diff_btn, "clicked", G_CALLBACK(on_code_diff_load_clicked), app);
        gtk_box_append(GTK_BOX(diff_bar), diff_btn);
        gtk_box_append(GTK_BOX(box), diff_bar);

        GtkWidget *diff_status = gtk_label_new("");
        gtk_label_set_xalign(GTK_LABEL(diff_status), 0.0f);
        gtk_widget_add_css_class(diff_status, "brulion-muted");
        gtk_widget_set_visible(diff_status, FALSE);
        app->code_diff_status_label = GTK_LABEL(diff_status);
        gtk_box_append(GTK_BOX(box), diff_status);

        GtkWidget *diff_err = gtk_label_new("");
        gtk_label_set_xalign(GTK_LABEL(diff_err), 0.0f);
        gtk_label_set_wrap(GTK_LABEL(diff_err), TRUE);
        gtk_widget_add_css_class(diff_err, "brulion-error-label");
        gtk_widget_set_visible(diff_err, FALSE);
        app->code_diff_error_label = GTK_LABEL(diff_err);
        gtk_box_append(GTK_BOX(box), diff_err);

        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->code_diff_files_list, "Changed files", "Click a file to inspect its unified git diff hunks"));
        g_signal_connect(app->code_diff_files_list, "row-activated", G_CALLBACK(on_diff_file_row_activated), app);

        GtkWidget *diff_scroll = gtk_scrolled_window_new();
        gtk_scrolled_window_set_policy(GTK_SCROLLED_WINDOW(diff_scroll), GTK_POLICY_AUTOMATIC, GTK_POLICY_AUTOMATIC);
        gtk_widget_set_size_request(diff_scroll, -1, 180);
        gtk_widget_add_css_class(diff_scroll, "brulion-diff-surface");
        app->code_diff_lines_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 1);
        gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(diff_scroll), app->code_diff_lines_box);
        gtk_box_append(GTK_BOX(box), diff_scroll);

        /* Host-Wired PTY Terminal Panel */
        GtkWidget *pty_hdr = gtk_label_new("Terminal (PTY)");
        gtk_label_set_xalign(GTK_LABEL(pty_hdr), 0.0f);
        gtk_widget_add_css_class(pty_hdr, "brulion-view-title");
        gtk_box_append(GTK_BOX(box), pty_hdr);

        GtkWidget *pty_bar = gtk_flow_box_new();
        gtk_flow_box_set_selection_mode(GTK_FLOW_BOX(pty_bar), GTK_SELECTION_NONE);
        gtk_flow_box_set_column_spacing(GTK_FLOW_BOX(pty_bar), 6);
        gtk_flow_box_set_row_spacing(GTK_FLOW_BOX(pty_bar), 6);
        gtk_flow_box_set_min_children_per_line(GTK_FLOW_BOX(pty_bar), 2);
        gtk_flow_box_set_max_children_per_line(GTK_FLOW_BOX(pty_bar), 5);

        app->code_pty_cwd_entry = GTK_ENTRY(gtk_entry_new());
        gtk_entry_set_placeholder_text(app->code_pty_cwd_entry, "Working directory");
        brulion_shell_configure_editable_ime(
            GTK_WIDGET(app->code_pty_cwd_entry),
            GTK_INPUT_PURPOSE_FREE_FORM,
            (GtkInputHints)(GTK_INPUT_HINT_NO_SPELLCHECK | GTK_INPUT_HINT_NO_EMOJI)
        );
        brulion_shell_set_a11y(GTK_WIDGET(app->code_pty_cwd_entry), "Terminal working directory", "Working directory for spawned PTY session");
        gtk_flow_box_insert(GTK_FLOW_BOX(pty_bar), GTK_WIDGET(app->code_pty_cwd_entry), -1);

        GtkWidget *pty_open = gtk_button_new_with_label("Open terminal");
        app->code_pty_open_btn = GTK_BUTTON(pty_open);
        gtk_widget_add_css_class(pty_open, "brulion-accent-button");
        brulion_shell_set_a11y(pty_open, "Open PTY terminal", "Spawn a host-wired PTY session via brulion_session_host_effect");
        g_signal_connect(pty_open, "clicked", G_CALLBACK(on_pty_open_clicked), app);
        gtk_flow_box_insert(GTK_FLOW_BOX(pty_bar), pty_open, -1);

        GtkWidget *pty_read = gtk_button_new_with_label("Read");
        app->code_pty_read_btn = GTK_BUTTON(pty_read);
        gtk_widget_set_sensitive(pty_read, FALSE);
        brulion_shell_set_a11y(pty_read, "Read terminal output", "Poll latest PTY screen output");
        g_signal_connect(pty_read, "clicked", G_CALLBACK(on_pty_read_clicked), app);
        gtk_flow_box_insert(GTK_FLOW_BOX(pty_bar), pty_read, -1);

        GtkWidget *pty_resize = gtk_button_new_with_label("Resize");
        app->code_pty_resize_btn = GTK_BUTTON(pty_resize);
        gtk_widget_set_sensitive(pty_resize, FALSE);
        brulion_shell_set_a11y(pty_resize, "Resize terminal", "Resize active PTY terminal dimensions");
        g_signal_connect(pty_resize, "clicked", G_CALLBACK(on_pty_resize_clicked), app);
        gtk_flow_box_insert(GTK_FLOW_BOX(pty_bar), pty_resize, -1);

        GtkWidget *pty_close = gtk_button_new_with_label("Close terminal");
        app->code_pty_close_btn = GTK_BUTTON(pty_close);
        gtk_widget_set_sensitive(pty_close, FALSE);
        brulion_shell_set_a11y(pty_close, "Close PTY terminal", "Terminate the active PTY session");
        g_signal_connect(pty_close, "clicked", G_CALLBACK(on_pty_close_clicked), app);
        gtk_flow_box_insert(GTK_FLOW_BOX(pty_bar), pty_close, -1);
        gtk_box_append(GTK_BOX(box), pty_bar);

        GtkWidget *pty_status = gtk_label_new("");
        gtk_label_set_xalign(GTK_LABEL(pty_status), 0.0f);
        gtk_widget_add_css_class(pty_status, "brulion-muted");
        gtk_widget_set_visible(pty_status, FALSE);
        app->code_pty_status_label = GTK_LABEL(pty_status);
        gtk_box_append(GTK_BOX(box), pty_status);

        GtkWidget *pty_err = gtk_label_new("");
        gtk_label_set_xalign(GTK_LABEL(pty_err), 0.0f);
        gtk_label_set_wrap(GTK_LABEL(pty_err), TRUE);
        gtk_widget_add_css_class(pty_err, "brulion-error-label");
        gtk_widget_set_visible(pty_err, FALSE);
        app->code_pty_error_label = GTK_LABEL(pty_err);
        gtk_box_append(GTK_BOX(box), pty_err);

        GtkWidget *pty_scroll = gtk_scrolled_window_new();
        gtk_scrolled_window_set_policy(GTK_SCROLLED_WINDOW(pty_scroll), GTK_POLICY_AUTOMATIC, GTK_POLICY_AUTOMATIC);
        gtk_widget_set_size_request(pty_scroll, -1, 150);
        app->code_pty_output_view = GTK_TEXT_VIEW(gtk_text_view_new());
        gtk_text_view_set_editable(app->code_pty_output_view, FALSE);
        gtk_text_view_set_cursor_visible(app->code_pty_output_view, FALSE);
        gtk_text_view_set_wrap_mode(app->code_pty_output_view, GTK_WRAP_WORD_CHAR);
        gtk_widget_add_css_class(GTK_WIDGET(app->code_pty_output_view), "brulion-mono");
        gtk_widget_add_css_class(GTK_WIDGET(app->code_pty_output_view), "brulion-pty-surface");
        brulion_shell_set_a11y(GTK_WIDGET(app->code_pty_output_view), "Terminal output", "Live output buffer from host-wired PTY session");
        app->code_pty_output_buffer = gtk_text_view_get_buffer(app->code_pty_output_view);
        gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(pty_scroll), GTK_WIDGET(app->code_pty_output_view));
        gtk_box_append(GTK_BOX(box), pty_scroll);

        GtkWidget *pty_in_row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6);
        app->code_pty_input_entry = GTK_ENTRY(gtk_entry_new());
        gtk_entry_set_placeholder_text(app->code_pty_input_entry, "Send command to PTY…");
        gtk_widget_set_hexpand(GTK_WIDGET(app->code_pty_input_entry), TRUE);
        brulion_shell_configure_editable_ime(
            GTK_WIDGET(app->code_pty_input_entry),
            GTK_INPUT_PURPOSE_FREE_FORM,
            (GtkInputHints)(GTK_INPUT_HINT_NO_SPELLCHECK | GTK_INPUT_HINT_NO_EMOJI)
        );
        brulion_shell_set_a11y(GTK_WIDGET(app->code_pty_input_entry), "Terminal command input", "Send a line of input to the open PTY session");
        g_signal_connect(app->code_pty_input_entry, "activate", G_CALLBACK(on_pty_input_activate), app);
        gtk_box_append(GTK_BOX(pty_in_row), GTK_WIDGET(app->code_pty_input_entry));

        GtkWidget *pty_send = gtk_button_new_with_label("Send");
        app->code_pty_send_btn = GTK_BUTTON(pty_send);
        gtk_widget_set_sensitive(pty_send, FALSE);
        brulion_shell_set_a11y(pty_send, "Send terminal input", "Writes command input to the open PTY session");
        g_signal_connect(pty_send, "clicked", G_CALLBACK(on_pty_send_clicked), app);
        gtk_box_append(GTK_BOX(pty_in_row), pty_send);
        gtk_box_append(GTK_BOX(box), pty_in_row);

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

    /* 20. extension (contributions + bounded declarative ViewTree renderer) */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "extension", &box);
        gtk_box_append(
            GTK_BOX(box),
            brulion_view_make_banner(
                "Declarative ViewTree renderer bounded to depth 16 / 512 nodes; sandboxed Luau/WASM guest execution requires host_sandbox_vm_required.",
                NULL
            )
        );

        GtkWidget *ctrl_row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6);
        app->ext_id_entry = GTK_ENTRY(gtk_entry_new());
        gtk_editable_set_text(GTK_EDITABLE(app->ext_id_entry), "nawyki");
        gtk_entry_set_placeholder_text(app->ext_id_entry, "Extension ID");
        brulion_shell_configure_editable_ime(GTK_WIDGET(app->ext_id_entry), GTK_INPUT_PURPOSE_FREE_FORM, GTK_INPUT_HINT_NO_SPELLCHECK);
        brulion_shell_set_a11y(GTK_WIDGET(app->ext_id_entry), "Extension ID", "Identifier of the extension to render");
        gtk_box_append(GTK_BOX(ctrl_row), GTK_WIDGET(app->ext_id_entry));

        app->ext_view_id_entry = GTK_ENTRY(gtk_entry_new());
        gtk_editable_set_text(GTK_EDITABLE(app->ext_view_id_entry), "overview");
        gtk_entry_set_placeholder_text(app->ext_view_id_entry, "View ID");
        gtk_widget_set_hexpand(GTK_WIDGET(app->ext_view_id_entry), TRUE);
        brulion_shell_configure_editable_ime(GTK_WIDGET(app->ext_view_id_entry), GTK_INPUT_PURPOSE_FREE_FORM, GTK_INPUT_HINT_NO_SPELLCHECK);
        brulion_shell_set_a11y(GTK_WIDGET(app->ext_view_id_entry), "Extension view ID", "View identifier passed to extensions.sandboxRenderView");
        gtk_box_append(GTK_BOX(ctrl_row), GTK_WIDGET(app->ext_view_id_entry));

        GtkWidget *rbtn = gtk_button_new_with_label("Render view");
        app->ext_render_btn = GTK_BUTTON(rbtn);
        gtk_widget_add_css_class(rbtn, "brulion-accent-button");
        brulion_shell_set_a11y(rbtn, "Render extension view", "Renders declarative ViewTree via extensions.sandboxRenderView");
        g_signal_connect(rbtn, "clicked", G_CALLBACK(on_ext_render_clicked), app);
        gtk_box_append(GTK_BOX(ctrl_row), rbtn);
        gtk_box_append(GTK_BOX(box), ctrl_row);

        GtkWidget *vt_title = gtk_label_new("Extension ViewTree");
        gtk_label_set_xalign(GTK_LABEL(vt_title), 0.0f);
        gtk_widget_add_css_class(vt_title, "brulion-view-title");
        app->ext_viewtree_title_label = GTK_LABEL(vt_title);
        gtk_box_append(GTK_BOX(box), vt_title);

        GtkWidget *vt_status = gtk_label_new("");
        gtk_label_set_xalign(GTK_LABEL(vt_status), 0.0f);
        gtk_widget_add_css_class(vt_status, "brulion-muted");
        gtk_widget_set_visible(vt_status, FALSE);
        app->ext_viewtree_status_label = GTK_LABEL(vt_status);
        gtk_box_append(GTK_BOX(box), vt_status);

        GtkWidget *vt_err = gtk_label_new("");
        gtk_label_set_xalign(GTK_LABEL(vt_err), 0.0f);
        gtk_label_set_wrap(GTK_LABEL(vt_err), TRUE);
        gtk_widget_add_css_class(vt_err, "brulion-error-label");
        gtk_widget_set_visible(vt_err, FALSE);
        app->ext_viewtree_error_label = GTK_LABEL(vt_err);
        gtk_box_append(GTK_BOX(box), vt_err);

        app->ext_viewtree_container = gtk_box_new(GTK_ORIENTATION_VERTICAL, 8);
        gtk_widget_add_css_class(app->ext_viewtree_container, "brulion-view-card");
        gtk_widget_add_css_class(app->ext_viewtree_container, "brulion-ext-viewtree");
        gtk_box_append(GTK_BOX(box), app->ext_viewtree_container);

        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading extension contributions…", &app->extension_output));
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->extension_list, "Extension contributions", "Lists active extension commands and views"));
        g_signal_connect(app->extension_list, "row-activated", G_CALLBACK(on_extension_contrib_row_activated), app);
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
    if (app->code_diff_load_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Load git diff", "Wczytaj diff Git", "Git-Diff laden");
        gtk_button_set_label(app->code_diff_load_btn, lbl);
        brulion_shell_set_a11y(GTK_WIDGET(app->code_diff_load_btn), lbl, lbl);
    }
    if (app->code_diff_staged_check != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Staged", "Poczekalnia", "Bereitgestellt");
        gtk_check_button_set_label(app->code_diff_staged_check, lbl);
        brulion_shell_set_a11y(GTK_WIDGET(app->code_diff_staged_check), lbl, lbl);
    }
    if (app->code_repo_entry != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Git repository path", "Ścieżka repozytorium Git", "Git-Repository-Pfad");
        brulion_shell_set_a11y(GTK_WIDGET(app->code_repo_entry), lbl, lbl);
    }
    if (app->code_pty_cwd_entry != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Terminal working directory", "Katalog roboczy terminala", "Terminal-Arbeitsverzeichnis");
        brulion_shell_set_a11y(GTK_WIDGET(app->code_pty_cwd_entry), lbl, lbl);
    }
    if (app->code_pty_open_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Open terminal", "Otwórz terminal", "Terminal öffnen");
        gtk_button_set_label(app->code_pty_open_btn, lbl);
        brulion_shell_set_a11y(GTK_WIDGET(app->code_pty_open_btn), lbl, lbl);
    }
    if (app->code_pty_read_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Read", "Odczytaj", "Lesen");
        gtk_button_set_label(app->code_pty_read_btn, lbl);
        brulion_shell_set_a11y(GTK_WIDGET(app->code_pty_read_btn), lbl, lbl);
    }
    if (app->code_pty_resize_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Resize", "Zmień rozmiar", "Größe ändern");
        gtk_button_set_label(app->code_pty_resize_btn, lbl);
        brulion_shell_set_a11y(GTK_WIDGET(app->code_pty_resize_btn), lbl, lbl);
    }
    if (app->code_pty_close_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Close terminal", "Zamknij terminal", "Terminal schließen");
        gtk_button_set_label(app->code_pty_close_btn, lbl);
        brulion_shell_set_a11y(GTK_WIDGET(app->code_pty_close_btn), lbl, lbl);
    }
    if (app->code_pty_input_entry != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Terminal command input", "Pole poleceń terminala", "Terminal-Befehlseingabe");
        brulion_shell_set_a11y(GTK_WIDGET(app->code_pty_input_entry), lbl, lbl);
    }
    if (app->code_pty_output_view != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Terminal output", "Wyjście terminala", "Terminal-Ausgabe");
        brulion_shell_set_a11y(GTK_WIDGET(app->code_pty_output_view), lbl, lbl);
    }
    if (app->code_pty_send_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Send", "Wyślij", "Senden");
        gtk_button_set_label(app->code_pty_send_btn, lbl);
        brulion_shell_set_a11y(GTK_WIDGET(app->code_pty_send_btn), lbl, lbl);
    }
    if (app->ext_id_entry != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Extension ID", "ID rozszerzenia", "Erweiterungs-ID");
        brulion_shell_set_a11y(GTK_WIDGET(app->ext_id_entry), lbl, lbl);
    }
    if (app->ext_view_id_entry != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Extension view ID", "ID widoku rozszerzenia", "Erweiterungsansicht-ID");
        brulion_shell_set_a11y(GTK_WIDGET(app->ext_view_id_entry), lbl, lbl);
    }
    if (app->ext_render_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Render view", "Renderuj widok", "Ansicht rendern");
        gtk_button_set_label(app->ext_render_btn, lbl);
        brulion_shell_set_a11y(GTK_WIDGET(app->ext_render_btn), lbl, lbl);
    }
}

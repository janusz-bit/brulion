/*
 * Brulion Linux Desktop Native Shell — GTK4 + Libadwaita Core Shell
 */

#include "brulion_gtk_shell.h"
#include "brulion-icons-resources.h"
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
    if (GTK_IS_DROP_DOWN(widget)) {
        for (GtkWidget *c = gtk_widget_get_first_child(widget);
             c != NULL;
             c = gtk_widget_get_next_sibling(c)) {
            if (GTK_IS_TOGGLE_BUTTON(c)) {
                brulion_shell_set_a11y(c, label, desc);
            }
        }
    }
}

void brulion_shell_set_a11y_labelled_by(GtkWidget *widget, GtkWidget *label_widget) {
    if (widget == NULL || label_widget == NULL
        || !GTK_IS_ACCESSIBLE(widget) || !GTK_IS_ACCESSIBLE(label_widget)) {
        return;
    }
    gtk_accessible_update_relation(
        GTK_ACCESSIBLE(widget),
        GTK_ACCESSIBLE_RELATION_LABELLED_BY,
        GTK_ACCESSIBLE(label_widget),
        NULL,
        -1
    );
}

void brulion_shell_set_a11y_described_by(GtkWidget *widget, GtkWidget *desc_widget) {
    if (widget == NULL || desc_widget == NULL
        || !GTK_IS_ACCESSIBLE(widget) || !GTK_IS_ACCESSIBLE(desc_widget)) {
        return;
    }
    gtk_accessible_update_relation(
        GTK_ACCESSIBLE(widget),
        GTK_ACCESSIBLE_RELATION_DESCRIBED_BY,
        GTK_ACCESSIBLE(desc_widget),
        NULL,
        -1
    );
}

void brulion_shell_set_a11y_controls(GtkWidget *widget, GtkWidget *controlled_widget) {
    if (widget == NULL || controlled_widget == NULL
        || !GTK_IS_ACCESSIBLE(widget) || !GTK_IS_ACCESSIBLE(controlled_widget)) {
        return;
    }
    gtk_accessible_update_relation(
        GTK_ACCESSIBLE(widget),
        GTK_ACCESSIBLE_RELATION_CONTROLS,
        GTK_ACCESSIBLE(controlled_widget),
        NULL,
        -1
    );
}

void brulion_shell_set_a11y_has_popup(GtkWidget *widget, bool has_popup) {
    if (widget == NULL || !GTK_IS_ACCESSIBLE(widget)) {
        return;
    }
    gtk_accessible_update_property(
        GTK_ACCESSIBLE(widget),
        GTK_ACCESSIBLE_PROPERTY_HAS_POPUP,
        has_popup ? TRUE : FALSE,
        -1
    );
}

void brulion_shell_set_a11y_pressed(GtkWidget *widget, bool pressed) {
    if (widget == NULL || !GTK_IS_ACCESSIBLE(widget)) {
        return;
    }
    gtk_accessible_update_state(
        GTK_ACCESSIBLE(widget),
        GTK_ACCESSIBLE_STATE_PRESSED,
        pressed ? GTK_ACCESSIBLE_TRISTATE_TRUE : GTK_ACCESSIBLE_TRISTATE_FALSE,
        -1
    );
}

void brulion_shell_set_a11y_expanded(GtkWidget *widget, bool expanded) {
    if (widget == NULL || !GTK_IS_ACCESSIBLE(widget)) {
        return;
    }
    gtk_accessible_update_state(
        GTK_ACCESSIBLE(widget),
        GTK_ACCESSIBLE_STATE_EXPANDED,
        expanded ? TRUE : FALSE,
        -1
    );
}

void brulion_shell_set_a11y_selected(GtkWidget *widget, bool selected) {
    if (widget == NULL || !GTK_IS_ACCESSIBLE(widget)) {
        return;
    }
    gtk_accessible_update_state(
        GTK_ACCESSIBLE(widget),
        GTK_ACCESSIBLE_STATE_SELECTED,
        selected ? TRUE : FALSE,
        -1
    );
}

void brulion_shell_set_a11y_busy(GtkWidget *widget, bool busy) {
    if (widget == NULL || !GTK_IS_ACCESSIBLE(widget)) {
        return;
    }
    gtk_accessible_update_state(
        GTK_ACCESSIBLE(widget),
        GTK_ACCESSIBLE_STATE_BUSY,
        busy ? TRUE : FALSE,
        -1
    );
}

void brulion_shell_announce(BrulionAppState *app, const char *message, bool assertive) {
    if (app == NULL || message == NULL || message[0] == '\0') {
        return;
    }
    (void)snprintf(
        app->last_a11y_announcement,
        sizeof(app->last_a11y_announcement),
        "%s",
        message
    );
#if GTK_CHECK_VERSION(4, 14, 0)
    GtkWidget *target = app->window != NULL
        ? GTK_WIDGET(app->window)
        : (app->status_label != NULL ? GTK_WIDGET(app->status_label) : NULL);
    if (target != NULL && GTK_IS_ACCESSIBLE(target) && gtk_widget_get_realized(target)) {
        GtkATContext *at_ctx = gtk_accessible_get_at_context(GTK_ACCESSIBLE(target));
        if (at_ctx != NULL) {
            const char *ctx_type = G_OBJECT_TYPE_NAME(at_ctx);
            /* Guard against GTK4 GtkTestATContext / base GtkATContext leaving the
             * announce vfunc NULL under GTK_A11Y=test / GTK_A11Y=none. Real AT-SPI
             * (GtkAtSpiContext) implements announce for Orca screen reader output. */
            if (ctx_type != NULL
                && strcmp(ctx_type, "GtkTestATContext") != 0
                && strcmp(ctx_type, "GtkATContext") != 0) {
                gtk_accessible_announce(
                    GTK_ACCESSIBLE(target),
                    message,
                    assertive
                        ? GTK_ACCESSIBLE_ANNOUNCEMENT_PRIORITY_HIGH
                        : GTK_ACCESSIBLE_ANNOUNCEMENT_PRIORITY_MEDIUM
                );
            }
            g_object_unref(at_ctx);
        }
    }
#else
    (void)assertive;
#endif
}

void brulion_shell_configure_editable_ime(
    GtkWidget *widget,
    GtkInputPurpose purpose,
    GtkInputHints hints
) {
    if (widget == NULL) {
        return;
    }
    if (GTK_IS_TEXT_VIEW(widget)) {
        gtk_text_view_set_input_purpose(GTK_TEXT_VIEW(widget), purpose);
        gtk_text_view_set_input_hints(GTK_TEXT_VIEW(widget), hints);
        return;
    }
    if (GTK_IS_ENTRY(widget)) {
        gtk_entry_set_input_purpose(GTK_ENTRY(widget), purpose);
        gtk_entry_set_input_hints(GTK_ENTRY(widget), hints);
        return;
    }
    if (GTK_IS_EDITABLE(widget)) {
        GtkEditable *delegate = gtk_editable_get_delegate(GTK_EDITABLE(widget));
        if (delegate != NULL && GTK_IS_TEXT(delegate)) {
            gtk_text_set_input_purpose(GTK_TEXT(delegate), purpose);
            gtk_text_set_input_hints(GTK_TEXT(delegate), hints);
        }
    }
}

bool brulion_shell_is_editor_composing(const BrulionAppState *app) {
    return app != NULL && app->editor_ime_preedit_active;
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
    (void)snprintf(app->draw_stroke_hex, sizeof(app->draw_stroke_hex), "#ff7a66");
    (void)snprintf(app->draw_fill_hex, sizeof(app->draw_fill_hex), "transparent");
    app->draw_tool = BRULION_DRAW_TOOL_FREEDRAW;
    brulion_draw_doc_init(&app->draw_doc, "#141417");
    brulion_viewport_init(&app->canvas_vp);
    brulion_viewport_init(&app->graph_vp);
    app->code_pty_cols = 80;
    app->code_pty_rows = 24;
    app->bases_sort_col = -1;
    app->pdf_current_page = 1u;
    app->pdf_current_dpi = 150u;
    app->outliner_editing_idx = SIZE_MAX;
    app->seed_vault_on_activate = true;
}

static bool string_array_contains(const char *const *items, const char *needle) {
    if (items == NULL || needle == NULL) {
        return false;
    }
    for (size_t i = 0u; items[i] != NULL; ++i) {
        if (strcmp(items[i], needle) == 0) {
            return true;
        }
    }
    return false;
}

void brulion_shell_register_icons(GdkDisplay *display) {
    static bool s_icons_registered = false;
    if (!s_icons_registered) {
        brulion_icons_register_resource();
        s_icons_registered = true;
    }
    if (display == NULL) {
        display = gdk_display_get_default();
    }
    if (display == NULL) {
        return;
    }
    GtkIconTheme *theme = gtk_icon_theme_get_for_display(display);
    if (theme == NULL) {
        return;
    }
    char **paths = gtk_icon_theme_get_resource_path(theme);
    if (!string_array_contains((const char *const *)paths, BRULION_GTK4_ICON_RESOURCE_PATH)) {
        gtk_icon_theme_add_resource_path(theme, BRULION_GTK4_ICON_RESOURCE_PATH);
    }
    g_strfreev(paths);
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
        bool was_revealed = (bool)adw_banner_get_revealed(app->host_banner);
        const char *prev_title = adw_banner_get_title(app->host_banner);
        adw_banner_set_title(app->host_banner, app->ctrl.last_host_error_detail);
        gtk_widget_set_visible(GTK_WIDGET(app->host_banner), TRUE);
        adw_banner_set_revealed(app->host_banner, TRUE);
        if (!was_revealed || prev_title == NULL
            || strcmp(prev_title, app->ctrl.last_host_error_detail) != 0) {
            brulion_shell_announce(app, app->ctrl.last_host_error_detail, true);
        }
    } else {
        adw_banner_set_title(app->host_banner, "");
        adw_banner_set_revealed(app->host_banner, FALSE);
        gtk_widget_set_visible(GTK_WIDGET(app->host_banner), FALSE);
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
            app->inspector_is_default = false;
            gtk_label_set_text(app->inspector_label, ev.json);
        }
        brulion_shell_append_log(app, ev.json);
    }
    brulion_rpc_result_free(&ev);
}

static void set_err_buf(char *err_buf, size_t err_cap, const char *msg) {
    if (err_buf == NULL || err_cap == 0u) {
        return;
    }
    (void)snprintf(err_buf, err_cap, "%s", msg != NULL ? msg : "Unknown error");
}

static void record_shell_host_error(BrulionAppState *app, const char *code, const char *detail) {
    if (app == NULL) {
        return;
    }
    (void)snprintf(
        app->ctrl.last_host_error_code,
        sizeof(app->ctrl.last_host_error_code),
        "%s",
        code != NULL ? code : "disk_vault_error"
    );
    (void)snprintf(
        app->ctrl.last_host_error_detail,
        sizeof(app->ctrl.last_host_error_detail),
        "%s",
        detail != NULL ? detail : "Disk vault operation failed"
    );
    brulion_shell_update_host_banner(app);
    brulion_shell_append_log(app, app->ctrl.last_host_error_detail);
}

static char *resolve_xdg_brulion_dir(const char *env_name, bool is_config) {
    const char *env_val = g_getenv(env_name);
    if (env_val != NULL && env_val[0] != '\0' && g_path_is_absolute(env_val)) {
        return g_build_filename(env_val, "brulion", NULL);
    }
    const char *base = is_config ? g_get_user_config_dir() : g_get_user_data_dir();
    if (base == NULL || base[0] == '\0') {
        return NULL;
    }
    return g_build_filename(base, "brulion", NULL);
}

char *brulion_shell_resolve_config_dir(void) {
    return resolve_xdg_brulion_dir("XDG_CONFIG_HOME", true);
}

char *brulion_shell_resolve_data_dir(void) {
    return resolve_xdg_brulion_dir("XDG_DATA_HOME", false);
}

char *brulion_shell_resolve_initial_vault_path(const char *config_dir, const char *data_dir) {
    const char *env_vault = g_getenv("BRULION_VAULT_PATH");
    if (env_vault != NULL && env_vault[0] != '\0') {
        char *trimmed = g_strdup(env_vault);
        g_strstrip(trimmed);
        if (trimmed[0] != '\0') {
            return trimmed;
        }
        g_free(trimmed);
    }

    if (config_dir != NULL && config_dir[0] != '\0') {
        char *last_file = g_build_filename(config_dir, "last-vault.txt", NULL);
        char *raw = NULL;
        if (g_file_get_contents(last_file, &raw, NULL, NULL) && raw != NULL) {
            g_strstrip(raw);
            if (raw[0] != '\0') {
                g_free(last_file);
                return raw;
            }
            g_free(raw);
        }
        g_free(last_file);
    }

    if (data_dir != NULL && data_dir[0] != '\0') {
        return g_build_filename(data_dir, "vault", NULL);
    }
    return NULL;
}

bool brulion_shell_save_last_vault_path(
    const char *config_dir,
    const char *vault_path,
    char *err_buf,
    size_t err_cap
) {
    if (config_dir == NULL || config_dir[0] == '\0' || vault_path == NULL || vault_path[0] == '\0') {
        set_err_buf(err_buf, err_cap, "Invalid config directory or vault path.");
        return false;
    }
    if (g_mkdir_with_parents(config_dir, 0700) != 0) {
        set_err_buf(err_buf, err_cap, "Failed to create config directory for last-vault.txt.");
        return false;
    }
    char *last_file = g_build_filename(config_dir, "last-vault.txt", NULL);
    char *content = g_strdup_printf("%s\n", vault_path);
    GError *gerr = NULL;
    bool ok = (bool)g_file_set_contents(last_file, content, -1, &gerr);
    if (!ok) {
        set_err_buf(err_buf, err_cap, gerr != NULL ? gerr->message : "Failed to save last-vault.txt.");
    }
    g_clear_error(&gerr);
    g_free(content);
    g_free(last_file);
    return ok;
}

static int json_hex_nibble(char c) {
    if (c >= '0' && c <= '9') {
        return c - '0';
    }
    if (c >= 'a' && c <= 'f') {
        return 10 + (c - 'a');
    }
    if (c >= 'A' && c <= 'F') {
        return 10 + (c - 'A');
    }
    return -1;
}

static const char *skip_json_ws(const char *p) {
    while (p != NULL && (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r')) {
        p++;
    }
    return p;
}

static const char *find_top_level_json_array(const char *json, const char *key) {
    if (json == NULL || key == NULL) {
        return NULL;
    }
    size_t key_len = strlen(key);
    int depth = 0;
    const char *p = json;
    while (*p != '\0') {
        char c = *p;
        if (c == '{' || c == '[') {
            depth++;
            p++;
            continue;
        }
        if (c == '}' || c == ']') {
            if (depth > 0) {
                depth--;
            }
            p++;
            continue;
        }
        if (c == '"') {
            const char *start = p + 1;
            p = start;
            while (*p != '\0' && *p != '"') {
                if (*p == '\\' && p[1] != '\0') {
                    p += 2;
                } else {
                    p++;
                }
            }
            if (*p != '"') {
                return NULL;
            }
            size_t tok_len = (size_t)(p - start);
            p++;
            if (depth == 1 && tok_len == key_len && strncmp(start, key, key_len) == 0) {
                const char *colon = skip_json_ws(p);
                if (*colon == ':') {
                    const char *val = skip_json_ws(colon + 1);
                    if (*val == '[') {
                        return val + 1;
                    }
                    return NULL;
                }
            }
            continue;
        }
        p++;
    }
    return NULL;
}

static char *decode_next_json_array_string(const char **cursor) {
    if (cursor == NULL || *cursor == NULL) {
        return NULL;
    }
    const char *p = skip_json_ws(*cursor);
    if (*p == ',') {
        p = skip_json_ws(p + 1);
    }
    if (*p != '"') {
        *cursor = p;
        return NULL;
    }
    p++;
    GString *out = g_string_new(NULL);
    while (*p != '\0' && *p != '"') {
        if (*p == '\\') {
            p++;
            if (*p == '\0') {
                break;
            }
            switch (*p) {
                case '"': g_string_append_c(out, '"'); p++; break;
                case '\\': g_string_append_c(out, '\\'); p++; break;
                case '/': g_string_append_c(out, '/'); p++; break;
                case 'b': g_string_append_c(out, '\b'); p++; break;
                case 'f': g_string_append_c(out, '\f'); p++; break;
                case 'n': g_string_append_c(out, '\n'); p++; break;
                case 'r': g_string_append_c(out, '\r'); p++; break;
                case 't': g_string_append_c(out, '\t'); p++; break;
                case 'u': {
                    if (p[1] && p[2] && p[3] && p[4]) {
                        int d0 = json_hex_nibble(p[1]);
                        int d1 = json_hex_nibble(p[2]);
                        int d2 = json_hex_nibble(p[3]);
                        int d3 = json_hex_nibble(p[4]);
                        if (d0 >= 0 && d1 >= 0 && d2 >= 0 && d3 >= 0) {
                            gunichar cp = (gunichar)((d0 << 12) | (d1 << 8) | (d2 << 4) | d3);
                            p += 5;
                            if (cp >= 0xD800u && cp <= 0xDBFFu && p[0] == '\\' && p[1] == 'u'
                                && p[2] && p[3] && p[4] && p[5]) {
                                int l0 = json_hex_nibble(p[2]);
                                int l1 = json_hex_nibble(p[3]);
                                int l2 = json_hex_nibble(p[4]);
                                int l3 = json_hex_nibble(p[5]);
                                if (l0 >= 0 && l1 >= 0 && l2 >= 0 && l3 >= 0) {
                                    gunichar low = (gunichar)((l0 << 12) | (l1 << 8) | (l2 << 4) | l3);
                                    if (low >= 0xDC00u && low <= 0xDFFFu) {
                                        cp = 0x10000u + (((cp - 0xD800u) << 10) | (low - 0xDC00u));
                                        p += 6;
                                    }
                                }
                            }
                            g_string_append_unichar(out, cp);
                            break;
                        }
                    }
                    g_string_append_c(out, *p++);
                    break;
                }
                default:
                    g_string_append_c(out, *p++);
                    break;
            }
        } else {
            g_string_append_c(out, *p++);
        }
    }
    if (*p == '"') {
        p++;
    }
    *cursor = p;
    return g_string_free(out, FALSE);
}

#define BRULION_JSON_MAX_DEPTH 64

typedef struct BrulionJsonParser {
    const char *p;
    int depth;
} BrulionJsonParser;

static void json_skip_ws_p(BrulionJsonParser *ps) {
    ps->p = skip_json_ws(ps->p);
}

static BrulionJsonValue *json_alloc(BrulionJsonKind kind) {
    BrulionJsonValue *v = (BrulionJsonValue *)calloc(1u, sizeof(BrulionJsonValue));
    if (v != NULL) {
        v->kind = kind;
    }
    return v;
}

static char *json_parse_string_raw(BrulionJsonParser *ps) {
    json_skip_ws_p(ps);
    if (ps->p == NULL || *ps->p != '"') {
        return NULL;
    }
    const char *scan = ps->p + 1;
    bool closed = false;
    while (*scan != '\0') {
        if (*scan == '\\') {
            if (scan[1] == '\0') {
                return NULL;
            }
            scan += 2;
            continue;
        }
        if (*scan == '"') {
            closed = true;
            break;
        }
        scan++;
    }
    if (!closed) {
        return NULL;
    }
    const char *cur = ps->p;
    char *s = decode_next_json_array_string(&cur);
    if (s == NULL) {
        return NULL;
    }
    ps->p = cur;
    return s;
}

static BrulionJsonValue *json_parse_value(BrulionJsonParser *ps);

static BrulionJsonValue *json_parse_array(BrulionJsonParser *ps) {
    if (ps->depth >= BRULION_JSON_MAX_DEPTH) {
        return NULL;
    }
    ps->p++; /* skip '[' */
    ps->depth++;
    BrulionJsonValue *arr = json_alloc(BRULION_JSON_ARRAY);
    if (arr == NULL) {
        ps->depth--;
        return NULL;
    }
    size_t cap = 0u;
    json_skip_ws_p(ps);
    if (*ps->p == ']') {
        ps->p++;
        ps->depth--;
        return arr;
    }
    for (;;) {
        BrulionJsonValue *item = json_parse_value(ps);
        if (item == NULL) {
            brulion_json_free(arr);
            ps->depth--;
            return NULL;
        }
        if (arr->u.arr.len >= cap) {
            size_t next_cap = cap == 0u ? 8u : cap * 2u;
            BrulionJsonValue **next = (BrulionJsonValue **)realloc(
                arr->u.arr.items,
                next_cap * sizeof(BrulionJsonValue *)
            );
            if (next == NULL) {
                brulion_json_free(item);
                brulion_json_free(arr);
                ps->depth--;
                return NULL;
            }
            arr->u.arr.items = next;
            cap = next_cap;
        }
        arr->u.arr.items[arr->u.arr.len++] = item;
        json_skip_ws_p(ps);
        if (*ps->p == ',') {
            ps->p++;
            continue;
        }
        if (*ps->p == ']') {
            ps->p++;
            ps->depth--;
            return arr;
        }
        brulion_json_free(arr);
        ps->depth--;
        return NULL;
    }
}

static BrulionJsonValue *json_parse_object(BrulionJsonParser *ps) {
    if (ps->depth >= BRULION_JSON_MAX_DEPTH) {
        return NULL;
    }
    ps->p++; /* skip '{' */
    ps->depth++;
    BrulionJsonValue *obj = json_alloc(BRULION_JSON_OBJECT);
    if (obj == NULL) {
        ps->depth--;
        return NULL;
    }
    size_t cap = 0u;
    json_skip_ws_p(ps);
    if (*ps->p == '}') {
        ps->p++;
        ps->depth--;
        return obj;
    }
    for (;;) {
        char *key = json_parse_string_raw(ps);
        if (key == NULL) {
            brulion_json_free(obj);
            ps->depth--;
            return NULL;
        }
        json_skip_ws_p(ps);
        if (*ps->p != ':') {
            g_free(key);
            brulion_json_free(obj);
            ps->depth--;
            return NULL;
        }
        ps->p++;
        BrulionJsonValue *val = json_parse_value(ps);
        if (val == NULL) {
            g_free(key);
            brulion_json_free(obj);
            ps->depth--;
            return NULL;
        }
        if (obj->u.obj.len >= cap) {
            size_t next_cap = cap == 0u ? 8u : cap * 2u;
            BrulionJsonPair *next = (BrulionJsonPair *)realloc(
                obj->u.obj.pairs,
                next_cap * sizeof(BrulionJsonPair)
            );
            if (next == NULL) {
                g_free(key);
                brulion_json_free(val);
                brulion_json_free(obj);
                ps->depth--;
                return NULL;
            }
            obj->u.obj.pairs = next;
            cap = next_cap;
        }
        obj->u.obj.pairs[obj->u.obj.len].key = key;
        obj->u.obj.pairs[obj->u.obj.len].value = val;
        obj->u.obj.len++;
        json_skip_ws_p(ps);
        if (*ps->p == ',') {
            ps->p++;
            continue;
        }
        if (*ps->p == '}') {
            ps->p++;
            ps->depth--;
            return obj;
        }
        brulion_json_free(obj);
        ps->depth--;
        return NULL;
    }
}

static BrulionJsonValue *json_parse_value(BrulionJsonParser *ps) {
    json_skip_ws_p(ps);
    if (ps->p == NULL || *ps->p == '\0') {
        return NULL;
    }
    char c = *ps->p;
    if (c == '{') {
        return json_parse_object(ps);
    }
    if (c == '[') {
        return json_parse_array(ps);
    }
    if (c == '"') {
        char *s = json_parse_string_raw(ps);
        if (s == NULL) {
            return NULL;
        }
        BrulionJsonValue *v = json_alloc(BRULION_JSON_STRING);
        if (v == NULL) {
            g_free(s);
            return NULL;
        }
        v->u.str_val = s;
        return v;
    }
    if (strncmp(ps->p, "true", 4) == 0) {
        ps->p += 4;
        BrulionJsonValue *v = json_alloc(BRULION_JSON_BOOL);
        if (v != NULL) {
            v->u.bool_val = true;
        }
        return v;
    }
    if (strncmp(ps->p, "false", 5) == 0) {
        ps->p += 5;
        BrulionJsonValue *v = json_alloc(BRULION_JSON_BOOL);
        if (v != NULL) {
            v->u.bool_val = false;
        }
        return v;
    }
    if (strncmp(ps->p, "null", 4) == 0) {
        ps->p += 4;
        return json_alloc(BRULION_JSON_NULL);
    }
    if (c == '-' || (c >= '0' && c <= '9')) {
        char *end = NULL;
        double num = g_ascii_strtod(ps->p, &end);
        if (end == ps->p) {
            return NULL;
        }
        ps->p = end;
        BrulionJsonValue *v = json_alloc(BRULION_JSON_NUMBER);
        if (v != NULL) {
            v->u.num_val = num;
        }
        return v;
    }
    return NULL;
}

BrulionJsonValue *brulion_json_parse(const char *src) {
    if (src == NULL || src[0] == '\0') {
        return NULL;
    }
    BrulionJsonParser ps = { src, 0 };
    BrulionJsonValue *root = json_parse_value(&ps);
    if (root == NULL) {
        return NULL;
    }
    json_skip_ws_p(&ps);
    if (*ps.p != '\0') {
        brulion_json_free(root);
        return NULL;
    }
    return root;
}

void brulion_json_free(BrulionJsonValue *val) {
    if (val == NULL) {
        return;
    }
    switch (val->kind) {
        case BRULION_JSON_STRING:
            g_free(val->u.str_val);
            break;
        case BRULION_JSON_ARRAY:
            for (size_t i = 0u; i < val->u.arr.len; ++i) {
                brulion_json_free(val->u.arr.items[i]);
            }
            free(val->u.arr.items);
            break;
        case BRULION_JSON_OBJECT:
            for (size_t i = 0u; i < val->u.obj.len; ++i) {
                g_free(val->u.obj.pairs[i].key);
                brulion_json_free(val->u.obj.pairs[i].value);
            }
            free(val->u.obj.pairs);
            break;
        default:
            break;
    }
    free(val);
}

const BrulionJsonValue *brulion_json_get(const BrulionJsonValue *obj, const char *key) {
    if (obj == NULL || obj->kind != BRULION_JSON_OBJECT || key == NULL) {
        return NULL;
    }
    for (size_t i = 0u; i < obj->u.obj.len; ++i) {
        if (obj->u.obj.pairs[i].key != NULL && strcmp(obj->u.obj.pairs[i].key, key) == 0) {
            return obj->u.obj.pairs[i].value;
        }
    }
    return NULL;
}

const char *brulion_json_as_string(const BrulionJsonValue *val, const char *fallback) {
    if (val != NULL && val->kind == BRULION_JSON_STRING && val->u.str_val != NULL) {
        return val->u.str_val;
    }
    return fallback;
}

double brulion_json_as_number(const BrulionJsonValue *val, double fallback) {
    if (val != NULL && val->kind == BRULION_JSON_NUMBER) {
        return val->u.num_val;
    }
    return fallback;
}

uint64_t brulion_json_as_u64(const BrulionJsonValue *val, uint64_t fallback) {
    if (val != NULL && val->kind == BRULION_JSON_NUMBER && val->u.num_val >= 0.0) {
        return (uint64_t)val->u.num_val;
    }
    return fallback;
}

bool brulion_json_as_bool(const BrulionJsonValue *val, bool fallback) {
    if (val != NULL && val->kind == BRULION_JSON_BOOL) {
        return val->u.bool_val;
    }
    return fallback;
}

void brulion_view_clear_box(GtkWidget *box) {
    if (box == NULL) {
        return;
    }
    GtkWidget *child = gtk_widget_get_first_child(box);
    while (child != NULL) {
        GtkWidget *next = gtk_widget_get_next_sibling(child);
        gtk_box_remove(GTK_BOX(box), child);
        child = next;
    }
}

void brulion_view_clear_list(GtkListBox *list) {
    if (list == NULL) {
        return;
    }
    GtkWidget *child = gtk_widget_get_first_child(GTK_WIDGET(list));
    while (child != NULL) {
        GtkWidget *next = gtk_widget_get_next_sibling(child);
        gtk_list_box_remove(list, child);
        child = next;
    }
}

GtkWidget *brulion_view_make_list_card(GtkListBox **out_list, const char *a11y_label, const char *a11y_desc) {
    GtkWidget *card = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
    gtk_widget_add_css_class(card, "brulion-view-card");

    GtkListBox *list = GTK_LIST_BOX(gtk_list_box_new());
    gtk_list_box_set_selection_mode(list, GTK_SELECTION_NONE);
    gtk_list_box_set_activate_on_single_click(list, TRUE);
    if (a11y_label != NULL) {
        brulion_shell_set_a11y(GTK_WIDGET(list), a11y_label, a11y_desc != NULL ? a11y_desc : a11y_label);
    }
    gtk_box_append(GTK_BOX(card), GTK_WIDGET(list));
    if (out_list != NULL) {
        *out_list = list;
    }
    return card;
}

GtkWidget *brulion_view_make_item_row(const char *title, const char *subtitle, const char *badge) {
    GtkWidget *row_box = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 10);
    gtk_widget_set_margin_top(row_box, 6);
    gtk_widget_set_margin_bottom(row_box, 6);
    gtk_widget_set_margin_start(row_box, 6);
    gtk_widget_set_margin_end(row_box, 6);

    GtkWidget *text_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 2);
    gtk_widget_set_hexpand(text_box, TRUE);

    GtkWidget *title_lbl = gtk_label_new(title != NULL ? title : "");
    gtk_label_set_xalign(GTK_LABEL(title_lbl), 0.0f);
    gtk_label_set_wrap(GTK_LABEL(title_lbl), TRUE);
    gtk_box_append(GTK_BOX(text_box), title_lbl);

    if (subtitle != NULL && subtitle[0] != '\0') {
        GtkWidget *sub_lbl = gtk_label_new(subtitle);
        gtk_label_set_xalign(GTK_LABEL(sub_lbl), 0.0f);
        gtk_label_set_wrap(GTK_LABEL(sub_lbl), TRUE);
        gtk_widget_add_css_class(sub_lbl, "brulion-muted");
        gtk_box_append(GTK_BOX(text_box), sub_lbl);
    }

    gtk_box_append(GTK_BOX(row_box), text_box);

    if (badge != NULL && badge[0] != '\0') {
        GtkWidget *badge_lbl = gtk_label_new(badge);
        gtk_widget_add_css_class(badge_lbl, "brulion-agent-badge");
        gtk_widget_set_valign(badge_lbl, GTK_ALIGN_CENTER);
        gtk_box_append(GTK_BOX(row_box), badge_lbl);
    }
    return row_box;
}

void brulion_view_append_empty_row(GtkListBox *list, const char *message) {
    if (list == NULL) {
        return;
    }
    GtkWidget *lbl = gtk_label_new(message != NULL ? message : "Nothing here yet.");
    gtk_label_set_xalign(GTK_LABEL(lbl), 0.0f);
    gtk_label_set_wrap(GTK_LABEL(lbl), TRUE);
    gtk_widget_add_css_class(lbl, "brulion-muted");
    gtk_widget_set_margin_top(lbl, 6);
    gtk_widget_set_margin_bottom(lbl, 6);
    gtk_widget_set_margin_start(lbl, 6);
    gtk_widget_set_margin_end(lbl, 6);
    GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
    gtk_list_box_row_set_activatable(row, FALSE);
    gtk_list_box_row_set_child(row, lbl);
    gtk_list_box_append(list, GTK_WIDGET(row));
}

void brulion_view_on_page_row_activated(GtkListBox *box, GtkListBoxRow *row, gpointer user_data) {
    (void)box;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || row == NULL) {
        return;
    }
    const char *page_id = (const char *)g_object_get_data(G_OBJECT(row), "brulion-page-id");
    if (page_id != NULL && page_id[0] != '\0') {
        (void)brulion_shell_open_page(app, page_id);
    }
}

char *brulion_view_format_bytes(uint64_t bytes) {
    if (bytes < 1024u) {
        return g_strdup_printf("%" PRIu64 " B", bytes);
    }
    if (bytes < 1024u * 1024u) {
        return g_strdup_printf("%.1f KiB", (double)bytes / 1024.0);
    }
    return g_strdup_printf("%.1f MiB", (double)bytes / (1024.0 * 1024.0));
}

char *brulion_view_extract_rpc_error(const char *json) {
    if (json == NULL || json[0] == '\0') {
        return g_strdup("Request failed.");
    }
    BrulionJsonValue *root = brulion_json_parse(json);
    if (root == NULL) {
        return g_strdup("Request failed.");
    }
    const char *code = brulion_json_as_string(brulion_json_get(root, "code"), NULL);
    const char *msg = brulion_json_as_string(brulion_json_get(root, "message"), NULL);
    if (msg == NULL) {
        msg = brulion_json_as_string(brulion_json_get(root, "error"), NULL);
    }
    char *out = NULL;
    if (code != NULL && msg != NULL && msg[0] != '\0') {
        out = g_strdup_printf("%s (%s)", msg, code);
    } else if (msg != NULL && msg[0] != '\0') {
        out = g_strdup(msg);
    } else if (code != NULL && code[0] != '\0') {
        out = g_strdup_printf("Error: %s", code);
    } else {
        out = g_strdup("Request failed.");
    }
    brulion_json_free(root);
    return out;
}

void brulion_views_clear_cached_data(BrulionAppState *app) {
    if (app == NULL) {
        return;
    }
    for (size_t i = 0u; i < app->graph_node_count; ++i) {
        g_free(app->graph_nodes[i].id);
        g_free(app->graph_nodes[i].title);
    }
    free(app->graph_nodes);
    app->graph_nodes = NULL;
    app->graph_node_count = 0u;

    for (size_t i = 0u; i < app->graph_edge_count; ++i) {
        g_free(app->graph_edges[i].source);
        g_free(app->graph_edges[i].target);
    }
    free(app->graph_edges);
    app->graph_edges = NULL;
    app->graph_edge_count = 0u;

    for (size_t i = 0u; i < app->canvas_node_count; ++i) {
        g_free(app->canvas_nodes[i].id);
        g_free(app->canvas_nodes[i].kind);
        g_free(app->canvas_nodes[i].label);
        g_free(app->canvas_nodes[i].file);
        g_free(app->canvas_nodes[i].url);
        g_free(app->canvas_nodes[i].color);
    }
    free(app->canvas_nodes);
    app->canvas_nodes = NULL;
    app->canvas_node_count = 0u;

    for (size_t i = 0u; i < app->canvas_edge_count; ++i) {
        g_free(app->canvas_edges[i].id);
        g_free(app->canvas_edges[i].from_node);
        g_free(app->canvas_edges[i].to_node);
        g_free(app->canvas_edges[i].label);
    }
    free(app->canvas_edges);
    app->canvas_edges = NULL;
    app->canvas_edge_count = 0u;
    app->canvas_board_count = 0u;
    app->canvas_active_path[0] = '\0';

    brulion_views_clear_flashcards_cache(app);
    brulion_views_clear_knowledge_wave1_caches(app);
    brulion_views_clear_outliner_state(app);
    brulion_views_clear_code_ext_caches(app);
    brulion_views_clear_draw_caches(app);
}

void brulion_shell_clear_editor_buffer(BrulionAppState *app) {
    if (app == NULL || app->editor_buffer == NULL) {
        return;
    }
    if (app->editor_view != NULL) {
        gtk_text_view_reset_im_context(app->editor_view);
    }
    app->editor_ime_preedit_active = false;
    app->suppress_editor_dirty = true;
    gtk_text_buffer_set_text(app->editor_buffer, "", -1);
    app->suppress_editor_dirty = false;
    app->editor_dirty = false;
    brulion_views_clear_outliner_state(app);
}

static bool load_page_into_editor(BrulionAppState *app, const char *page_id) {
    if (app == NULL || page_id == NULL || page_id[0] == '\0' || app->editor_buffer == NULL) {
        return false;
    }
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_page_read(&app->ctrl, page_id, &res);
    if (st != BRULION_BLOOD_STATUS_OK || res.json == NULL) {
        if (brulion_gtk_is_encrypted_note_path(page_id)) {
            brulion_shell_clear_editor_buffer(app);
        }
        brulion_rpc_result_free(&res);
        return false;
    }
    bool is_encrypted = false;
    bool is_unlocked = true;
    if (brulion_gtk_json_extract_bool(res.json, "encrypted", &is_encrypted)
        && is_encrypted
        && brulion_gtk_json_extract_bool(res.json, "unlocked", &is_unlocked)
        && !is_unlocked) {
        brulion_shell_clear_editor_buffer(app);
        brulion_rpc_result_free(&res);
        return true;
    }
    char *body = NULL;
    size_t body_len = 0u;
    bool ok = brulion_gtk_json_extract_string_alloc(res.json, "content", &body, &body_len);
    if (ok && body != NULL) {
        if (app->editor_view != NULL) {
            gtk_text_view_reset_im_context(app->editor_view);
        }
        app->editor_ime_preedit_active = false;
        app->suppress_editor_dirty = true;
        gtk_text_buffer_set_text(app->editor_buffer, body, -1);
        app->suppress_editor_dirty = false;
        app->editor_dirty = false;
        brulion_views_refresh_outliner(app);
    }
    if (body != NULL) {
        brulion_gtk_secure_zero(body, body_len);
        free(body);
    }
    brulion_rpc_result_free(&res);
    return ok;
}

void brulion_shell_reload_active_page_if_clean(BrulionAppState *app) {
    if (app == NULL || !app->ctrl.session_open || app->editor_dirty
        || app->editor_ime_preedit_active
        || app->ctrl.active_page_id[0] == '\0') {
        return;
    }
    char page_copy[sizeof(app->ctrl.active_page_id)];
    (void)snprintf(page_copy, sizeof(page_copy), "%s", app->ctrl.active_page_id);
    (void)load_page_into_editor(app, page_copy);
}

bool brulion_shell_load_first_page(BrulionAppState *app) {
    if (app == NULL || !app->ctrl.session_open) {
        return false;
    }
    BrulionRpcResult tree;
    bool loaded = false;
    if (brulion_gtk_controller_tree_list(&app->ctrl, &tree) == BRULION_BLOOD_STATUS_OK && tree.json != NULL) {
        const char *cursor = find_top_level_json_array(tree.json, "pages");
        if (cursor != NULL) {
            char *first_page = decode_next_json_array_string(&cursor);
            if (first_page != NULL && first_page[0] != '\0') {
                loaded = load_page_into_editor(app, first_page);
            }
            g_free(first_page);
        }
    }
    brulion_rpc_result_free(&tree);

    if (!loaded) {
        app->ctrl.active_page_id[0] = '\0';
        brulion_shell_clear_editor_buffer(app);
    }
    return loaded;
}

bool brulion_shell_verify_tcb(BrulionAppState *app) {
    if (app == NULL || !app->ctrl.session_open) {
        return false;
    }
    BrulionRpcResult tcb_detail;
    bool tcb_ok = brulion_gtk_controller_verify_crypto_tcb(&app->ctrl, &tcb_detail);
    if (app->tcb_banner != NULL) {
        if (tcb_ok) {
            gtk_widget_add_css_class(GTK_WIDGET(app->tcb_banner), "tcb-verified");
            if (brulion_gtk_controller_rust_ffi_attached(&app->ctrl)) {
                adw_banner_set_title(
                    app->tcb_banner,
                    "Audited Rust FFI active: encryption.* & lock.* routed to libbrulion_platform_ffi (raw Blood fails closed)"
                );
                brulion_shell_append_log(app, "Hybrid TCB active: Rust FFI attached, raw Blood fails closed (delegate_rust_ffi)");
            } else {
                adw_banner_set_title(
                    app->tcb_banner,
                    "E2EE & lock RPCs delegate fail-closed to audited Rust FFI (delegate_rust_ffi)"
                );
                brulion_shell_append_log(app, "Crypto TCB verified fail-closed (delegate_rust_ffi)");
            }
        } else {
            gtk_widget_remove_css_class(GTK_WIDGET(app->tcb_banner), "tcb-verified");
            adw_banner_set_title(
                app->tcb_banner,
                "Crypto TCB verification failed — E2EE & lock RPCs unavailable"
            );
            brulion_shell_append_log(app, "Crypto TCB verification FAILED");
        }
    }
    brulion_shell_update_host_banner(app);
    brulion_rpc_result_free(&tcb_detail);
    return tcb_ok;
}

bool brulion_shell_open_or_create_disk_vault(
    BrulionAppState *app,
    const char *vault_path,
    bool persist_last_vault,
    BrulionRpcResult *out_res,
    char *err_buf,
    size_t err_cap
) {
    if (out_res != NULL) {
        brulion_rpc_result_init(out_res);
    }
    if (app == NULL || vault_path == NULL) {
        set_err_buf(err_buf, err_cap, "Vault path cannot be empty.");
        return false;
    }

    char *trimmed = g_strdup(vault_path);
    g_strstrip(trimmed);
    if (trimmed[0] == '\0') {
        g_free(trimmed);
        set_err_buf(err_buf, err_cap, "Vault path cannot be empty.");
        return false;
    }

    bool existed_as_dir = g_file_test(trimmed, G_FILE_TEST_IS_DIR);
    if (g_file_test(trimmed, G_FILE_TEST_EXISTS) && !existed_as_dir) {
        set_err_buf(err_buf, err_cap, "Vault path exists and is not a directory.");
        g_free(trimmed);
        return false;
    }

    char *config_dir = brulion_shell_resolve_config_dir();
    char *data_dir = brulion_shell_resolve_data_dir();
    if (config_dir == NULL || data_dir == NULL) {
        set_err_buf(err_buf, err_cap, "Could not resolve XDG config/data directories.");
        g_free(config_dir);
        g_free(data_dir);
        g_free(trimmed);
        return false;
    }
    if (g_mkdir_with_parents(config_dir, 0700) != 0 || g_mkdir_with_parents(data_dir, 0700) != 0) {
        set_err_buf(err_buf, err_cap, "Failed to create Brulion XDG config/data directories.");
        g_free(config_dir);
        g_free(data_dir);
        g_free(trimmed);
        return false;
    }

    if (!existed_as_dir) {
        if (g_mkdir_with_parents(trimmed, 0700) != 0 || !g_file_test(trimmed, G_FILE_TEST_IS_DIR)) {
            set_err_buf(err_buf, err_cap, "Failed to create vault directory on disk.");
            g_free(config_dir);
            g_free(data_dir);
            g_free(trimmed);
            return false;
        }
    }

    /* Transition cleanly from an in-memory session to a persistent disk session before opening. */
    if (!app->ctrl.session_open || !app->ctrl.is_disk_session) {
        uint32_t open_st = brulion_gtk_controller_open_disk(&app->ctrl, config_dir, data_dir);
        if (open_st != BRULION_BLOOD_STATUS_OK) {
            set_err_buf(err_buf, err_cap, "Failed to open disk-backed Blood session.");
            g_free(config_dir);
            g_free(data_dir);
            g_free(trimmed);
            return false;
        }
        app->use_memory_session = false;
        (void)brulion_shell_verify_tcb(app);
    }

    BrulionRpcResult res;
    brulion_rpc_result_init(&res);
    uint32_t st = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    bool need_create = !existed_as_dir;

    if (existed_as_dir) {
        st = brulion_gtk_controller_vault_open(&app->ctrl, trimmed, &res);
        if (st == BRULION_BLOOD_STATUS_RPC_ERROR
            && res.json != NULL
            && strstr(res.json, "vault_not_found") != NULL) {
            brulion_rpc_result_free(&res);
            need_create = true;
        }
    }

    if (need_create) {
        if (g_mkdir_with_parents(trimmed, 0700) != 0 || !g_file_test(trimmed, G_FILE_TEST_IS_DIR)) {
            set_err_buf(err_buf, err_cap, "Failed to create vault directory on disk.");
            brulion_rpc_result_free(&res);
            g_free(config_dir);
            g_free(data_dir);
            g_free(trimmed);
            return false;
        }
        st = brulion_gtk_controller_vault_create(&app->ctrl, trimmed, &res);
    }

    bool ok = (st == BRULION_BLOOD_STATUS_OK)
        && (res.json != NULL)
        && (strstr(res.json, "\"open\":true") != NULL)
        && g_file_test(trimmed, G_FILE_TEST_IS_DIR);

    if (!ok) {
        if (res.json != NULL && res.json[0] != '\0') {
            set_err_buf(err_buf, err_cap, res.json);
        } else {
            set_err_buf(err_buf, err_cap, "Failed to open or create vault on disk.");
        }
        if (out_res != NULL) {
            *out_res = res;
        } else {
            brulion_rpc_result_free(&res);
        }
        g_free(config_dir);
        g_free(data_dir);
        g_free(trimmed);
        return false;
    }

    if (persist_last_vault && !brulion_shell_save_last_vault_path(config_dir, trimmed, err_buf, err_cap)) {
        if (out_res != NULL) {
            *out_res = res;
        } else {
            brulion_rpc_result_free(&res);
        }
        g_free(config_dir);
        g_free(data_dir);
        g_free(trimmed);
        return false;
    }

    brulion_gtk_controller_clear_host_error(&app->ctrl);
    brulion_shell_update_host_banner(app);
    if (brulion_gtk_controller_rust_ffi_attached(&app->ctrl)) {
        BrulionRpcResult lock_st;
        brulion_rpc_result_init(&lock_st);
        (void)brulion_gtk_controller_rpc(&app->ctrl, "lock.status", "{}", &lock_st);
        brulion_rpc_result_free(&lock_st);
    }
    brulion_views_clear_cached_data(app);
    if (!app->ctrl.app_locked) {
        (void)brulion_shell_load_first_page(app);
        brulion_shell_refresh_tree(app);
    } else {
        brulion_shell_clear_editor_buffer(app);
    }
    brulion_shell_apply_lock_state(app, app->ctrl.app_locked);
    brulion_shell_drain_events(app);

    if (out_res != NULL) {
        *out_res = res;
    } else {
        brulion_rpc_result_free(&res);
    }
    g_free(config_dir);
    g_free(data_dir);
    g_free(trimmed);
    return true;
}

bool brulion_shell_open_page(BrulionAppState *app, const char *page_id) {
    if (app == NULL || page_id == NULL || page_id[0] == '\0') {
        return false;
    }
    if (app->ctrl.active_page_id[0] != '\0' && strcmp(app->ctrl.active_page_id, page_id) == 0) {
        /* Already viewing this page: preserve unsaved edits or active IME preedit. */
        if (app->editor_dirty || app->editor_ime_preedit_active) {
            return brulion_shell_navigate(app, "page");
        }
    } else if (app->editor_dirty && app->ctrl.active_page_id[0] != '\0') {
        /* Flush unsaved edits on the current note before switching pages so work is never discarded. */
        brulion_shell_save_active_note(app);
        if (app->editor_dirty) {
            brulion_shell_announce(
                app,
                brulion_gtk_ui_text(
                    app->ctrl.locale,
                    "Could not save current note before switching pages.",
                    "Nie udało się zapisać bieżącej notatki przed przełączeniem strony.",
                    "Aktuelle Notiz konnte vor dem Seitenwechsel nicht gespeichert werden."
                ),
                true
            );
            return false;
        }
    }
    if (load_page_into_editor(app, page_id)) {
        return brulion_shell_navigate(app, "page");
    }
    return false;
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
    (void)brulion_shell_open_page(app, page_id);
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
    int appended = 0;
    if (brulion_gtk_controller_tree_list(&app->ctrl, &tree) == BRULION_BLOOD_STATUS_OK && tree.json != NULL) {
        const char *cursor = find_top_level_json_array(tree.json, "pages");
        if (cursor != NULL) {
            for (;;) {
                char *page_path = decode_next_json_array_string(&cursor);
                if (page_path == NULL) {
                    break;
                }
                GtkWidget *row_lbl = gtk_label_new(page_path);
                gtk_label_set_wrap(GTK_LABEL(row_lbl), TRUE);
                gtk_label_set_xalign(GTK_LABEL(row_lbl), 0.0f);
                gtk_widget_add_css_class(row_lbl, "brulion-mono");

                GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
                gtk_list_box_row_set_child(row, row_lbl);
                brulion_shell_set_a11y(GTK_WIDGET(row), page_path, page_path);
                g_object_set_data_full(
                    G_OBJECT(row),
                    "brulion-page-id",
                    page_path,
                    g_free
                );
                gtk_list_box_append(app->page_list, GTK_WIDGET(row));
                appended++;
            }
        }
    }
    if (appended == 0) {
        GtkWidget *empty_lbl = gtk_label_new("No notes yet");
        gtk_label_set_xalign(GTK_LABEL(empty_lbl), 0.0f);
        gtk_widget_add_css_class(empty_lbl, "dim-label");
        GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
        gtk_list_box_row_set_child(row, empty_lbl);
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
        bool is_active = (strcmp(specs[i].id, dest_id) == 0);
        if (is_active) {
            gtk_widget_add_css_class(app->rail_buttons[i], "active-destination");
        } else {
            gtk_widget_remove_css_class(app->rail_buttons[i], "active-destination");
        }
        brulion_shell_set_a11y_pressed(app->rail_buttons[i], is_active);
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
            bool is_sel = (strcmp(secs[i].id, section_id) == 0);
            GtkListBoxRow *row = gtk_list_box_get_row_at_index(app->settings_nav, (int)i);
            if (row != NULL) {
                brulion_shell_set_a11y_selected(GTK_WIDGET(row), is_sel);
                if (is_sel) {
                    gtk_list_box_select_row(app->settings_nav, row);
                }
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
    brulion_shell_set_a11y_pressed(app->theme_btn, dark_theme);
    brulion_shell_update_status_bar(app, dark_theme ? "Nocny 2" : "Papier 2");
    brulion_shell_announce(
        app,
        dark_theme ? "Theme switched to Nocny 2 dark" : "Theme switched to Papier 2 light",
        false
    );
}

static void clear_password_entry_widget(GtkPasswordEntry *entry) {
    if (entry != NULL) {
        gtk_editable_set_text(GTK_EDITABLE(entry), "");
    }
}

static void on_lock_unlock_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || app->lock_pin_entry == NULL) {
        return;
    }

    const char *raw_pin = gtk_editable_get_text(GTK_EDITABLE(app->lock_pin_entry));
    size_t pin_len = raw_pin != NULL ? strlen(raw_pin) : 0u;
    char *pin_copy = (char *)malloc(pin_len + 1u);
    if (pin_copy == NULL) {
        clear_password_entry_widget(app->lock_pin_entry);
        if (app->lock_error_label != NULL) {
            gtk_label_set_text(app->lock_error_label, "Out of memory while checking PIN.");
        }
        return;
    }
    if (pin_len > 0u) {
        memcpy(pin_copy, raw_pin, pin_len);
    }
    pin_copy[pin_len] = '\0';
    clear_password_entry_widget(app->lock_pin_entry);

    char *esc = brulion_gtk_json_escape(pin_copy);
    brulion_gtk_secure_zero(pin_copy, pin_len + 1u);
    free(pin_copy);
    if (esc == NULL) {
        if (app->lock_error_label != NULL) {
            gtk_label_set_text(app->lock_error_label, "Failed to encode unlock request.");
        }
        return;
    }
    size_t esc_len = strlen(esc);
    size_t cap = esc_len + 32u;
    char *payload = (char *)malloc(cap);
    if (payload == NULL) {
        brulion_gtk_secure_zero(esc, esc_len);
        free(esc);
        if (app->lock_error_label != NULL) {
            gtk_label_set_text(app->lock_error_label, "Out of memory while encoding unlock request.");
        }
        return;
    }
    (void)snprintf(payload, cap, "{\"passphrase\":\"%s\"}", esc);
    brulion_gtk_secure_zero(esc, esc_len);
    free(esc);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "lock.unlock", payload, &res);
    brulion_gtk_secure_zero(payload, cap);
    free(payload);

    bool unlocked = false;
    if (st == BRULION_BLOOD_STATUS_OK && res.json != NULL) {
        bool flag = false;
        if (brulion_gtk_json_extract_bool(res.json, "unlocked", &flag) && flag) {
            unlocked = true;
        }
    }

    if (unlocked) {
        brulion_shell_apply_lock_state(app, false);
        if (brulion_gtk_is_encrypted_note_path(app->ctrl.active_page_id)) {
            brulion_shell_clear_editor_buffer(app);
        }
        brulion_shell_refresh_tree(app);
        if (strcmp(app->ctrl.active_destination, "settings") == 0
            && strcmp(app->ctrl.active_settings_section, "security") == 0) {
            brulion_views_refresh_settings(app, "security");
        }
        brulion_shell_update_status_bar(app, "Unlocked");
    } else {
        const char *fc = brulion_gtk_classify_fail_closed(&res);
        char err_msg[256];
        if (fc != NULL) {
            (void)snprintf(
                err_msg,
                sizeof(err_msg),
                "Honest fail-closed: lock.unlock -> %s",
                fc
            );
        } else if (res.json != NULL
                   && brulion_gtk_json_extract_string(res.json, "error", err_msg, sizeof(err_msg))
                   && err_msg[0] != '\0') {
            /* use extracted error */
        } else if (res.json != NULL
                   && brulion_gtk_json_extract_string(res.json, "message", err_msg, sizeof(err_msg))
                   && err_msg[0] != '\0') {
            /* use extracted message */
        } else {
            (void)snprintf(err_msg, sizeof(err_msg), "Wrong PIN. Brulion remains locked.");
        }
        if (app->lock_error_label != NULL) {
            gtk_label_set_text(app->lock_error_label, err_msg);
        }
        brulion_shell_announce(app, err_msg, true);
        app->app_locked = true;
        app->ctrl.app_locked = true;
    }
    brulion_rpc_result_free(&res);
}

static void on_lock_pin_activate(GtkPasswordEntry *entry, gpointer user_data) {
    (void)entry;
    on_lock_unlock_clicked(NULL, user_data);
}

static GtkWidget *build_lock_cover(BrulionAppState *app) {
    GtkWidget *outer = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
    gtk_widget_add_css_class(outer, "brulion-content");
    gtk_widget_set_hexpand(outer, TRUE);
    gtk_widget_set_vexpand(outer, TRUE);
    gtk_widget_set_halign(outer, GTK_ALIGN_FILL);
    gtk_widget_set_valign(outer, GTK_ALIGN_FILL);

    GtkWidget *card = gtk_box_new(GTK_ORIENTATION_VERTICAL, 14);
    gtk_widget_add_css_class(card, "brulion-view-card");
    gtk_widget_set_halign(card, GTK_ALIGN_CENTER);
    gtk_widget_set_valign(card, GTK_ALIGN_CENTER);
    gtk_widget_set_size_request(card, 320, -1);
    gtk_widget_set_margin_top(card, 24);
    gtk_widget_set_margin_bottom(card, 24);
    gtk_widget_set_margin_start(card, 24);
    gtk_widget_set_margin_end(card, 24);

    GtkWidget *icon = gtk_image_new_from_icon_name("channel-secure-symbolic");
    gtk_image_set_pixel_size(GTK_IMAGE(icon), 48);
    gtk_widget_set_halign(icon, GTK_ALIGN_CENTER);
    gtk_box_append(GTK_BOX(card), icon);

    GtkWidget *title = gtk_label_new("Brulion is locked");
    gtk_widget_add_css_class(title, "brulion-view-title");
    gtk_widget_set_halign(title, GTK_ALIGN_CENTER);
    app->lock_title_label = GTK_LABEL(title);
    gtk_box_append(GTK_BOX(card), title);

    GtkWidget *subtitle = gtk_label_new("Enter your PIN to unlock this notebook.");
    gtk_widget_add_css_class(subtitle, "brulion-muted");
    gtk_label_set_wrap(GTK_LABEL(subtitle), TRUE);
    gtk_label_set_justify(GTK_LABEL(subtitle), GTK_JUSTIFY_CENTER);
    app->lock_subtitle_label = GTK_LABEL(subtitle);
    gtk_box_append(GTK_BOX(card), subtitle);

    app->lock_pin_entry = GTK_PASSWORD_ENTRY(gtk_password_entry_new());
    gtk_password_entry_set_show_peek_icon(app->lock_pin_entry, TRUE);
    gtk_widget_set_hexpand(GTK_WIDGET(app->lock_pin_entry), TRUE);
    brulion_shell_configure_editable_ime(
        GTK_WIDGET(app->lock_pin_entry),
        GTK_INPUT_PURPOSE_PASSWORD,
        (GtkInputHints)(GTK_INPUT_HINT_PRIVATE | GTK_INPUT_HINT_NO_EMOJI)
    );
    brulion_shell_set_a11y(
        GTK_WIDGET(app->lock_pin_entry),
        "App Lock PIN",
        "Enter your PIN to unlock Brulion"
    );
    brulion_shell_set_a11y_labelled_by(GTK_WIDGET(app->lock_pin_entry), title);
    g_signal_connect(app->lock_pin_entry, "activate", G_CALLBACK(on_lock_pin_activate), app);
    gtk_box_append(GTK_BOX(card), GTK_WIDGET(app->lock_pin_entry));

    app->lock_unlock_btn = GTK_BUTTON(gtk_button_new_with_label("Unlock"));
    gtk_widget_add_css_class(GTK_WIDGET(app->lock_unlock_btn), "brulion-accent-button");
    gtk_widget_set_hexpand(GTK_WIDGET(app->lock_unlock_btn), TRUE);
    brulion_shell_set_a11y(
        GTK_WIDGET(app->lock_unlock_btn),
        "Unlock Brulion",
        "Verify PIN and show the workspace"
    );
    g_signal_connect(app->lock_unlock_btn, "clicked", G_CALLBACK(on_lock_unlock_clicked), app);
    gtk_box_append(GTK_BOX(card), GTK_WIDGET(app->lock_unlock_btn));

    app->lock_error_label = GTK_LABEL(gtk_label_new(""));
    gtk_widget_add_css_class(GTK_WIDGET(app->lock_error_label), "brulion-muted");
    gtk_label_set_wrap(GTK_LABEL(app->lock_error_label), TRUE);
    gtk_label_set_justify(GTK_LABEL(app->lock_error_label), GTK_JUSTIFY_CENTER);
    brulion_shell_set_a11y(
        GTK_WIDGET(app->lock_error_label),
        "Unlock error",
        "Displays why unlocking failed"
    );
    brulion_shell_set_a11y_described_by(
        GTK_WIDGET(app->lock_pin_entry),
        GTK_WIDGET(app->lock_error_label)
    );
    gtk_box_append(GTK_BOX(card), GTK_WIDGET(app->lock_error_label));

    gtk_box_append(GTK_BOX(outer), card);
    return outer;
}

void brulion_shell_apply_lock_state(BrulionAppState *app, bool locked) {
    if (app == NULL) {
        return;
    }
    bool was_locked = app->app_locked;
    app->app_locked = locked;
    app->ctrl.app_locked = locked;

    if (locked) {
        brulion_views_clear_cached_data(app);
        /* Close any dialogs that might display titles or content over the lock screen. */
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
        if (brulion_gtk_is_encrypted_note_path(app->ctrl.active_page_id)) {
            brulion_shell_clear_editor_buffer(app);
        }
        if (!was_locked) {
            clear_password_entry_widget(app->lock_pin_entry);
            if (app->lock_error_label != NULL) {
                gtk_label_set_text(app->lock_error_label, "");
            }
        }
        if (app->window != NULL) {
            gtk_window_set_title(GTK_WINDOW(app->window), "Brulion");
        }
        if (app->window_root != NULL) {
            gtk_widget_set_visible(app->window_root, FALSE);
        }
        if (app->lock_cover != NULL) {
            gtk_widget_set_visible(app->lock_cover, TRUE);
        }
        if (app->root_stack != NULL) {
            gtk_stack_set_visible_child_name(app->root_stack, "locked");
        }
        if (app->lock_pin_entry != NULL) {
            gtk_widget_grab_focus(GTK_WIDGET(app->lock_pin_entry));
        }
        if (!was_locked) {
            brulion_shell_announce(
                app,
                brulion_gtk_ui_text(
                    app->ctrl.locale,
                    "Brulion is locked.",
                    "Brulion jest zablokowany.",
                    "Brulion ist gesperrt."
                ),
                true
            );
        }
    } else {
        clear_password_entry_widget(app->lock_pin_entry);
        if (app->lock_error_label != NULL) {
            gtk_label_set_text(app->lock_error_label, "");
        }
        if (app->lock_cover != NULL) {
            gtk_widget_set_visible(app->lock_cover, FALSE);
        }
        if (app->window_root != NULL) {
            gtk_widget_set_visible(app->window_root, TRUE);
        }
        if (app->root_stack != NULL) {
            gtk_stack_set_visible_child_name(app->root_stack, "workspace");
        }
        if (was_locked) {
            brulion_shell_announce(
                app,
                brulion_gtk_ui_text(
                    app->ctrl.locale,
                    "Brulion unlocked.",
                    "Brulion odblokowany.",
                    "Brulion entsperrt."
                ),
                false
            );
        }
    }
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
        bool compact = (app->window != NULL
            && adw_application_window_get_current_breakpoint(app->window) != NULL);
        adw_navigation_split_view_set_collapsed(app->nav_split, (focus_mode || compact) ? TRUE : FALSE);
        adw_navigation_split_view_set_show_content(app->nav_split, TRUE);
    }
    if (app->statusbar != NULL) {
        gtk_widget_set_visible(app->statusbar, !focus_mode);
    }
    if (app->focus_switch != NULL && (bool)gtk_switch_get_active(app->focus_switch) != focus_mode) {
        gtk_switch_set_active(app->focus_switch, focus_mode ? TRUE : FALSE);
    }
    brulion_shell_set_a11y_pressed(app->focus_btn, focus_mode);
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
    brulion_shell_set_a11y_pressed(app->vim_toggle_btn, vim_mode);
    if (vim_mode && app->ctrl.session_open) {
        BrulionRpcResult res;
        (void)brulion_gtk_controller_vim_reset(&app->ctrl, NULL, &res);
        brulion_rpc_result_free(&res);
    }
    brulion_shell_update_status_bar(app, vim_mode ? "Vim ON" : "Vim OFF");
}

static void quit_dialog_retranslate(BrulionAppState *app);

static void apply_shell_chrome_locale(BrulionAppState *app, const char *locale) {
    if (app == NULL) {
        return;
    }
    if (app->window != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->window),
            "Brulion Desktop",
            brulion_gtk_ui_text(
                locale,
                "Native GTK4 and Libadwaita shell over Blood C11 ABI",
                "Natywna powłoka GTK4 i Libadwaita dla Bruliona",
                "Native GTK4- und Libadwaita-Oberfläche für Brulion"
            )
        );
    }
    if (app->rail_box != NULL) {
        brulion_shell_set_a11y(
            app->rail_box,
            brulion_gtk_ui_text(locale, "Navigation rail", "Pasek nawigacji", "Navigationsleiste"),
            brulion_gtk_ui_text(
                locale,
                "Switch between all 21 Brulion destinations and 6 auxiliary dialogs",
                "Przełączaj między 21 widokami Bruliona i 6 oknami pomocniczymi",
                "Zwischen allen 21 Ansichten und 6 Hilfsdialogen wechseln"
            )
        );
    }
    if (app->sidebar_search != NULL) {
        gtk_search_entry_set_placeholder_text(
            app->sidebar_search,
            brulion_gtk_ui_text(locale, "Filter notes…", "Filtruj notatki…", "Notizen filtern…")
        );
        brulion_shell_set_a11y(
            GTK_WIDGET(app->sidebar_search),
            brulion_gtk_ui_text(
                locale,
                "Quick vault search",
                "Szybkie wyszukiwanie w notatniku",
                "Schnellsuche im Notizbuch"
            ),
            brulion_gtk_ui_text(
                locale,
                "Searches vault notes and shows hits in inspector",
                "Wyszukuje notatki i pokazuje wyniki w inspektorze",
                "Durchsucht Notizen und zeigt Treffer im Inspektor"
            )
        );
    }
    if (app->page_list != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->page_list),
            brulion_gtk_ui_text(
                locale,
                "Vault page tree",
                "Drzewo stron notatnika",
                "Seitenbaum des Notizbuchs"
            ),
            brulion_gtk_ui_text(
                locale,
                "Lists pages from the active notebook",
                "Wyświetla strony aktywnego notatnika",
                "Zeigt Seiten des aktiven Notizbuchs"
            )
        );
    }
    if (app->sidebar_page != NULL) {
        adw_navigation_page_set_title(
            app->sidebar_page,
            brulion_gtk_ui_text(locale, "Pages", "Strony", "Seiten")
        );
    }
    if (app->content_page != NULL) {
        adw_navigation_page_set_title(
            app->content_page,
            brulion_gtk_ui_text(locale, "Workspace", "Obszar roboczy", "Arbeitsbereich")
        );
    }
    if (app->palette_btn != NULL) {
        gtk_widget_set_tooltip_text(
            app->palette_btn,
            brulion_gtk_ui_text(
                locale,
                "Command palette (Ctrl+K)",
                "Paleta poleceń (Ctrl+K)",
                "Befehlspalette (Strg+K)"
            )
        );
        brulion_shell_set_a11y(
            app->palette_btn,
            brulion_gtk_ui_text(locale, "Command palette", "Paleta poleceń", "Befehlspalette"),
            brulion_gtk_ui_text(
                locale,
                "Open quick switcher (Ctrl+K)",
                "Otwórz szybki wybór (Ctrl+K)",
                "Schnellwechsel öffnen (Strg+K)"
            )
        );
    }
    if (app->vim_toggle_btn != NULL) {
        gtk_widget_set_tooltip_text(
            app->vim_toggle_btn,
            brulion_gtk_ui_text(
                locale,
                "Toggle Vim mode",
                "Przełącz tryb Vim",
                "Vim-Modus umschalten"
            )
        );
        brulion_shell_set_a11y(
            app->vim_toggle_btn,
            brulion_gtk_ui_text(
                locale,
                "Toggle Vim mode",
                "Przełącz tryb Vim",
                "Vim-Modus umschalten"
            ),
            brulion_gtk_ui_text(
                locale,
                "Show or hide Vim command bar",
                "Pokaż lub ukryj pasek poleceń Vim",
                "Vim-Befehlsleiste ein- oder ausblenden"
            )
        );
    }
    if (app->theme_btn != NULL) {
        gtk_widget_set_tooltip_text(
            app->theme_btn,
            brulion_gtk_ui_text(
                locale,
                "Toggle Nocny 2 / Papier 2 (Ctrl+Shift+T)",
                "Przełącz motyw Nocny 2 / Papier 2 (Ctrl+Shift+T)",
                "Design Nocny 2 / Papier 2 wechseln (Strg+Umschalt+T)"
            )
        );
        brulion_shell_set_a11y(
            app->theme_btn,
            brulion_gtk_ui_text(locale, "Toggle theme", "Przełącz motyw", "Design wechseln"),
            brulion_gtk_ui_text(
                locale,
                "Switch between Nocny 2 dark and Papier 2 light",
                "Przełącz między ciemnym Nocny 2 i jasnym Papier 2",
                "Zwischen dunklem Nocny 2 und hellem Papier 2 wechseln"
            )
        );
    }
    if (app->focus_btn != NULL) {
        gtk_widget_set_tooltip_text(
            app->focus_btn,
            brulion_gtk_ui_text(
                locale,
                "Focus mode (F11)",
                "Tryb skupienia (F11)",
                "Fokusmodus (F11)"
            )
        );
        brulion_shell_set_a11y(
            app->focus_btn,
            brulion_gtk_ui_text(locale, "Focus mode", "Tryb skupienia", "Fokusmodus"),
            brulion_gtk_ui_text(
                locale,
                "Toggle distraction-free writing mode (F11)",
                "Przełącz tryb pisania bez rozproszeń (F11)",
                "Ablenkungsfreien Schreibmodus umschalten (F11)"
            )
        );
    }
    if (app->save_btn != NULL) {
        gtk_button_set_label(
            GTK_BUTTON(app->save_btn),
            brulion_gtk_ui_text(locale, "Save", "Zapisz", "Speichern")
        );
        gtk_widget_set_tooltip_text(
            app->save_btn,
            brulion_gtk_ui_text(
                locale,
                "Save note (Ctrl+S)",
                "Zapisz notatkę (Ctrl+S)",
                "Notiz speichern (Strg+S)"
            )
        );
        brulion_shell_set_a11y(
            app->save_btn,
            brulion_gtk_ui_text(locale, "Save note", "Zapisz notatkę", "Notiz speichern"),
            brulion_gtk_ui_text(
                locale,
                "Persist active note (Ctrl+S)",
                "Zapisz aktywną notatkę (Ctrl+S)",
                "Aktive Notiz speichern (Strg+S)"
            )
        );
    }
    if (app->inspector_btn != NULL) {
        gtk_widget_set_tooltip_text(
            app->inspector_btn,
            brulion_gtk_ui_text(
                locale,
                "Toggle inspector",
                "Przełącz inspektor",
                "Inspektor umschalten"
            )
        );
        brulion_shell_set_a11y(
            app->inspector_btn,
            brulion_gtk_ui_text(
                locale,
                "Toggle inspector",
                "Przełącz inspektor",
                "Inspektor umschalten"
            ),
            brulion_gtk_ui_text(
                locale,
                "Show or hide events and search inspector pane",
                "Pokaż lub ukryj panel zdarzeń i wyszukiwania",
                "Ereignis- und Suchinspektor ein- oder ausblenden"
            )
        );
    }
    if (app->mobile_menu_btn != NULL) {
        GMenu *compact_menu = g_menu_new();
        g_menu_append(
            compact_menu,
            brulion_gtk_ui_text(locale, "Toggle theme", "Przełącz motyw", "Design wechseln"),
            "app.toggle-theme"
        );
        g_menu_append(
            compact_menu,
            brulion_gtk_ui_text(locale, "Focus mode", "Tryb skupienia", "Fokusmodus"),
            "app.focus-mode"
        );
        g_menu_append(
            compact_menu,
            brulion_gtk_ui_text(
                locale,
                "Toggle Vim mode",
                "Przełącz tryb Vim",
                "Vim-Modus umschalten"
            ),
            "app.toggle-vim"
        );
        gtk_menu_button_set_menu_model(
            GTK_MENU_BUTTON(app->mobile_menu_btn),
            G_MENU_MODEL(compact_menu)
        );
        g_object_unref(compact_menu);
        const char *more_lbl = brulion_gtk_ui_text(
            locale,
            "More actions",
            "Więcej akcji",
            "Weitere Aktionen"
        );
        gtk_widget_set_tooltip_text(app->mobile_menu_btn, more_lbl);
        brulion_shell_set_a11y(
            app->mobile_menu_btn,
            more_lbl,
            brulion_gtk_ui_text(
                locale,
                "Toggle theme, focus mode, or Vim mode",
                "Przełącz motyw, tryb skupienia lub tryb Vim",
                "Design, Fokusmodus oder Vim-Modus umschalten"
            )
        );
    }
    if (app->inspector_is_default && app->inspector_label != NULL) {
        gtk_label_set_text(
            app->inspector_label,
            brulion_gtk_ui_text(
                locale,
                "Events & backlinks",
                "Zdarzenia i linki zwrotne",
                "Ereignisse & Backlinks"
            )
        );
    }
    if (app->lock_title_label != NULL) {
        gtk_label_set_text(
            app->lock_title_label,
            brulion_gtk_ui_text(
                locale,
                "Brulion is locked",
                "Brulion jest zablokowany",
                "Brulion ist gesperrt"
            )
        );
    }
    if (app->lock_subtitle_label != NULL) {
        gtk_label_set_text(
            app->lock_subtitle_label,
            brulion_gtk_ui_text(
                locale,
                "Enter your PIN to unlock this notebook.",
                "Wpisz kod PIN, aby odblokować ten notatnik.",
                "Geben Sie Ihre PIN ein, um dieses Notizbuch zu entsperren."
            )
        );
    }
    if (app->lock_pin_entry != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->lock_pin_entry),
            brulion_gtk_ui_text(
                locale,
                "App Lock PIN",
                "Kod PIN blokady aplikacji",
                "App-Sperre-PIN"
            ),
            brulion_gtk_ui_text(
                locale,
                "Enter your PIN to unlock Brulion",
                "Wpisz kod PIN, aby odblokować Bruliona",
                "Geben Sie Ihre PIN ein, um Brulion zu entsperren"
            )
        );
    }
    if (app->lock_unlock_btn != NULL) {
        gtk_button_set_label(
            app->lock_unlock_btn,
            brulion_gtk_ui_text(locale, "Unlock", "Odblokuj", "Entsperren")
        );
        brulion_shell_set_a11y(
            GTK_WIDGET(app->lock_unlock_btn),
            brulion_gtk_ui_text(locale, "Unlock Brulion", "Odblokuj Bruliona", "Brulion entsperren"),
            brulion_gtk_ui_text(
                locale,
                "Verify PIN and show the workspace",
                "Zweryfikuj kod PIN i pokaż obszar roboczy",
                "PIN prüfen und Arbeitsbereich anzeigen"
            )
        );
    }
    if (app->lock_error_label != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->lock_error_label),
            brulion_gtk_ui_text(locale, "Unlock error", "Błąd odblokowania", "Entsperrfehler"),
            brulion_gtk_ui_text(
                locale,
                "Displays why unlocking failed",
                "Wyświetla przyczynę niepowodzenia odblokowania",
                "Zeigt an, warum das Entsperren fehlgeschlagen ist"
            )
        );
    }
    if (app->statusbar != NULL) {
        brulion_shell_set_a11y(
            app->statusbar,
            brulion_gtk_ui_text(locale, "Status bar", "Pasek stanu", "Statusleiste"),
            brulion_gtk_ui_text(
                locale,
                "Displays active theme, language, vault, and security state",
                "Wyświetla aktywny motyw, język, skarbiec i status bezpieczeństwa",
                "Zeigt aktives Design, Sprache, Tresor und Sicherheitsstatus"
            )
        );
    }
    if (app->tcb_banner != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->tcb_banner),
            brulion_gtk_ui_text(locale, "Security status", "Status bezpieczeństwa", "Sicherheitsstatus"),
            brulion_gtk_ui_text(
                locale,
                "Shows audited Rust cryptography delegation state",
                "Pokazuje stan delegacji kryptografii do audytowanego Rust FFI",
                "Zeigt den Status der geprüften Rust-Kryptografie-Delegation"
            )
        );
    }
    if (app->host_banner != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->host_banner),
            brulion_gtk_ui_text(locale, "Host runtime alert", "Powiadomienie środowiska hosta", "Host-Laufzeithinweis"),
            brulion_gtk_ui_text(
                locale,
                "Displays fail-closed host runtime notices",
                "Wyświetla komunikaty o brakujących adapterach hosta",
                "Zeigt Fail-Closed-Hinweise der Host-Laufzeit"
            )
        );
    }
    quit_dialog_retranslate(app);
}

bool brulion_shell_apply_locale(BrulionAppState *app, const char *locale) {
    if (app == NULL || !brulion_gtk_controller_set_locale(&app->ctrl, locale)) {
        return false;
    }

    const char *loc = app->ctrl.locale;
    size_t dcount = 0u;
    const BrulionDestinationSpec *dspecs = brulion_gtk_destinations(&dcount);
    for (size_t i = 0u; i < dcount; ++i) {
        if (app->rail_buttons[i] != NULL) {
            const char *lbl = brulion_gtk_destination_label(&dspecs[i], loc);
            const char *a11y = brulion_gtk_destination_a11y(&dspecs[i], loc);
            gtk_widget_set_tooltip_text(app->rail_buttons[i], lbl);
            brulion_shell_set_a11y(app->rail_buttons[i], lbl, a11y);
        }
        if (app->dest_title_labels[i] != NULL) {
            const char *lbl = brulion_gtk_destination_label(&dspecs[i], loc);
            gtk_label_set_text(app->dest_title_labels[i], lbl);
            brulion_shell_set_a11y(
                GTK_WIDGET(app->dest_title_labels[i]),
                lbl,
                brulion_gtk_destination_a11y(&dspecs[i], loc)
            );
        }
    }

    size_t acount = 0u;
    const BrulionAuxViewSpec *aspecs = brulion_gtk_aux_views(&acount);
    for (size_t i = 0u; i < acount; ++i) {
        if (app->aux_buttons[i] != NULL) {
            const char *lbl = brulion_gtk_aux_view_label(&aspecs[i], loc);
            const char *a11y = brulion_gtk_aux_view_a11y(&aspecs[i], loc);
            gtk_widget_set_tooltip_text(app->aux_buttons[i], lbl);
            brulion_shell_set_a11y(app->aux_buttons[i], lbl, a11y);
        }
    }

    apply_shell_chrome_locale(app, loc);
    brulion_views_retranslate_notes(app);
    brulion_views_retranslate_knowledge(app);
    brulion_views_retranslate_code_ext(app);
    brulion_views_retranslate_settings(app);
    brulion_shell_update_status_bar(app, loc);
    brulion_shell_announce(
        app,
        brulion_gtk_ui_text(
            loc,
            "Language switched to English",
            "Język zmieniony na polski",
            "Sprache auf Deutsch umgestellt"
        ),
        false
    );
    return true;
}

void brulion_shell_new_note(BrulionAppState *app, const char *path_or_null, const char *content_or_null) {
    if (app == NULL || !app->ctrl.session_open || app->app_locked) {
        return;
    }
    if (app->editor_dirty && app->ctrl.active_page_id[0] != '\0') {
        brulion_shell_save_active_note(app);
        if (app->editor_dirty) {
            return;
        }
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
        if (app->editor_view != NULL) {
            gtk_text_view_reset_im_context(app->editor_view);
        }
        app->editor_ime_preedit_active = false;
        app->suppress_editor_dirty = true;
        gtk_text_buffer_set_text(app->editor_buffer, body, -1);
        app->suppress_editor_dirty = false;
        app->editor_dirty = false;
        brulion_views_refresh_outliner(app);
        (void)brulion_shell_navigate(app, "page");
        brulion_shell_refresh_tree(app);
        brulion_shell_drain_events(app);
    }
    brulion_shell_update_status_bar(app, st == BRULION_BLOOD_STATUS_OK ? "Note created" : "Create error");
    brulion_shell_announce(
        app,
        st == BRULION_BLOOD_STATUS_OK
            ? brulion_gtk_ui_text(app->ctrl.locale, "Note created", "Utworzono notatkę", "Notiz erstellt")
            : brulion_gtk_ui_text(app->ctrl.locale, "Could not create note", "Nie udało się utworzyć notatki", "Notiz konnte nicht erstellt werden"),
        st != BRULION_BLOOD_STATUS_OK
    );
    brulion_rpc_result_free(&res);
}

void brulion_shell_save_active_note(BrulionAppState *app) {
    if (app == NULL || app->app_locked || app->ctrl.active_page_id[0] == '\0' || app->editor_buffer == NULL) {
        return;
    }
    GtkTextIter start, end;
    gtk_text_buffer_get_bounds(app->editor_buffer, &start, &end);
    char *text = gtk_text_buffer_get_text(app->editor_buffer, &start, &end, FALSE);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_page_write(&app->ctrl, app->ctrl.active_page_id, text, &res);
    g_free(text);
    bool saved_ok = (st == BRULION_BLOOD_STATUS_OK && !res.is_rpc_error);
    if (saved_ok) {
        app->editor_dirty = false;
        BrulionRpcResult rel;
        (void)brulion_gtk_controller_window_release(&app->ctrl, "main", &rel);
        brulion_rpc_result_free(&rel);
    }
    brulion_shell_drain_events(app);
    brulion_shell_update_status_bar(app, saved_ok ? "Saved" : "Save error");
    brulion_shell_announce(
        app,
        saved_ok
            ? brulion_gtk_ui_text(app->ctrl.locale, "Note saved", "Notatka zapisana", "Notiz gespeichert")
            : brulion_gtk_ui_text(app->ctrl.locale, "Failed to save note", "Nie udało się zapisać notatki", "Speichern der Notiz fehlgeschlagen"),
        !saved_ok
    );
    brulion_rpc_result_free(&res);
}

typedef struct BrulionPaletteState {
    BrulionAppState *app;
    GtkSearchEntry *search_entry;
    GtkListBox *list;
    GtkScrolledWindow *scroll;
    char *query_folded;
} BrulionPaletteState;

static void palette_state_free(gpointer data) {
    BrulionPaletteState *ps = (BrulionPaletteState *)data;
    if (ps == NULL) {
        return;
    }
    g_free(ps->query_folded);
    g_free(ps);
}

static char *fold_palette_text(const char *src) {
    if (src == NULL || src[0] == '\0') {
        return g_strdup("");
    }
    char *valid = NULL;
    const char *utf8 = src;
    if (!g_utf8_validate(src, -1, NULL)) {
        valid = g_utf8_make_valid(src, -1);
        utf8 = valid;
    }
    char *casefolded = g_utf8_casefold(utf8, -1);
    g_free(valid);
    if (casefolded == NULL) {
        return g_strdup("");
    }
    char *decomposed = g_utf8_normalize(casefolded, -1, G_NORMALIZE_NFD);
    g_free(casefolded);
    if (decomposed == NULL) {
        return g_strdup("");
    }

    GString *out = g_string_sized_new(strlen(decomposed));
    for (const char *p = decomposed; *p != '\0'; p = g_utf8_next_char(p)) {
        gunichar cp = g_utf8_get_char(p);
        if (g_unichar_ismark(cp)) {
            continue;
        }
        if (cp == 0x0142u) { /* Polish small letter l with stroke 'ł' (Ł already casefolded) */
            g_string_append_c(out, 'l');
        } else if (cp == 0x0111u) { /* Latin small letter d with stroke 'đ' */
            g_string_append_c(out, 'd');
        } else {
            g_string_append_unichar(out, cp);
        }
    }
    g_free(decomposed);
    return g_string_free(out, FALSE);
}

static bool palette_row_matches(const BrulionPaletteState *ps, GtkListBoxRow *row) {
    if (ps == NULL || row == NULL) {
        return false;
    }
    if (ps->query_folded == NULL || ps->query_folded[0] == '\0') {
        return true;
    }
    const char *haystack = (const char *)g_object_get_data(G_OBJECT(row), "brulion-palette-search");
    return haystack != NULL && strstr(haystack, ps->query_folded) != NULL;
}

static gboolean palette_filter_func(GtkListBoxRow *row, gpointer user_data) {
    return palette_row_matches((const BrulionPaletteState *)user_data, row) ? TRUE : FALSE;
}

static void scroll_palette_row_into_view(BrulionPaletteState *ps, GtkListBoxRow *row) {
    if (ps == NULL || ps->scroll == NULL || ps->list == NULL || row == NULL) {
        return;
    }
    GtkAdjustment *adj = gtk_scrolled_window_get_vadjustment(ps->scroll);
    if (adj == NULL) {
        return;
    }
    graphene_rect_t bounds;
    if (!gtk_widget_compute_bounds(GTK_WIDGET(row), GTK_WIDGET(ps->list), &bounds)) {
        return;
    }
    double row_top = (double)bounds.origin.y;
    double row_bottom = row_top + (double)bounds.size.height;
    double view_top = gtk_adjustment_get_value(adj);
    double page_size = gtk_adjustment_get_page_size(adj);
    if (page_size <= 0.0) {
        return;
    }
    if (row_top < view_top) {
        gtk_adjustment_set_value(adj, row_top);
    } else if (row_bottom > view_top + page_size) {
        gtk_adjustment_set_value(adj, row_bottom - page_size);
    }
}

static GtkListBoxRow *find_first_visible_palette_row(BrulionPaletteState *ps) {
    if (ps == NULL || ps->list == NULL) {
        return NULL;
    }
    for (GtkWidget *c = gtk_widget_get_first_child(GTK_WIDGET(ps->list));
         c != NULL;
         c = gtk_widget_get_next_sibling(c)) {
        if (!GTK_IS_LIST_BOX_ROW(c)) {
            continue;
        }
        GtkListBoxRow *row = GTK_LIST_BOX_ROW(c);
        if (gtk_list_box_row_get_activatable(row) && palette_row_matches(ps, row)) {
            return row;
        }
    }
    return NULL;
}

static void select_first_visible_palette_row(BrulionPaletteState *ps) {
    if (ps == NULL || ps->list == NULL) {
        return;
    }
    GtkListBoxRow *first = find_first_visible_palette_row(ps);
    if (first != NULL) {
        gtk_list_box_select_row(ps->list, first);
        scroll_palette_row_into_view(ps, first);
    } else {
        gtk_list_box_unselect_all(ps->list);
    }
}

static void move_palette_selection(BrulionPaletteState *ps, int delta) {
    if (ps == NULL || ps->list == NULL || delta == 0) {
        return;
    }
    GtkListBoxRow *selected = gtk_list_box_get_selected_row(ps->list);
    GtkListBoxRow *target = NULL;
    GtkListBoxRow *prev_visible = NULL;
    bool seen_selected = false;

    for (GtkWidget *c = gtk_widget_get_first_child(GTK_WIDGET(ps->list));
         c != NULL;
         c = gtk_widget_get_next_sibling(c)) {
        if (!GTK_IS_LIST_BOX_ROW(c)) {
            continue;
        }
        GtkListBoxRow *row = GTK_LIST_BOX_ROW(c);
        if (!gtk_list_box_row_get_activatable(row) || !palette_row_matches(ps, row)) {
            continue;
        }
        if (selected == NULL || !palette_row_matches(ps, selected)) {
            target = row;
            break;
        }
        if (row == selected) {
            if (delta < 0) {
                target = prev_visible != NULL ? prev_visible : row;
                break;
            }
            seen_selected = true;
            prev_visible = row;
            continue;
        }
        if (seen_selected && delta > 0) {
            target = row;
            break;
        }
        prev_visible = row;
    }

    if (target == NULL && prev_visible != NULL) {
        target = prev_visible;
    }
    if (target != NULL) {
        gtk_list_box_select_row(ps->list, target);
        if (gtk_widget_get_focus_child(GTK_WIDGET(ps->list)) != NULL) {
            gtk_widget_grab_focus(GTK_WIDGET(target));
        }
        scroll_palette_row_into_view(ps, target);
    }
}

static void close_command_palette(BrulionAppState *app, bool restore_focus) {
    if (app == NULL) {
        return;
    }
    GtkWindow *dlg = app->active_palette_dialog;
    app->active_palette_dialog = NULL;
    if (dlg != NULL) {
        gtk_window_destroy(dlg);
    }
    if (restore_focus && app->window != NULL) {
        gtk_window_present(GTK_WINDOW(app->window));
    }
}

static void on_palette_row_activated(GtkListBox *box, GtkListBoxRow *row, gpointer user_data) {
    (void)box;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || row == NULL) {
        return;
    }
    const char *dest_id = (const char *)g_object_get_data(G_OBJECT(row), "brulion-palette-dest");
    const char *aux_id = (const char *)g_object_get_data(G_OBJECT(row), "brulion-palette-aux");
    if (dest_id == NULL && aux_id == NULL) {
        return;
    }
    close_command_palette(app, dest_id != NULL);
    if (dest_id != NULL) {
        (void)brulion_shell_navigate(app, dest_id);
    } else {
        brulion_shell_open_aux_view(app, aux_id);
    }
}

static void activate_selected_or_first_palette_row(BrulionPaletteState *ps) {
    if (ps == NULL || ps->app == NULL || ps->list == NULL) {
        return;
    }
    GtkListBoxRow *row = gtk_list_box_get_selected_row(ps->list);
    if (row == NULL || !gtk_list_box_row_get_activatable(row) || !palette_row_matches(ps, row)) {
        row = find_first_visible_palette_row(ps);
    }
    if (row != NULL) {
        on_palette_row_activated(ps->list, row, ps->app);
    }
}

static void on_palette_search_changed(GtkEditable *editable, gpointer user_data) {
    BrulionPaletteState *ps = (BrulionPaletteState *)user_data;
    if (ps == NULL || editable == NULL || ps->list == NULL) {
        return;
    }
    char *trimmed = g_strdup(gtk_editable_get_text(editable));
    if (trimmed != NULL) {
        g_strstrip(trimmed);
    }
    g_free(ps->query_folded);
    ps->query_folded = fold_palette_text(trimmed);
    g_free(trimmed);
    gtk_list_box_invalidate_filter(ps->list);
    select_first_visible_palette_row(ps);
}

static void on_palette_search_activate(GtkSearchEntry *entry, gpointer user_data) {
    (void)entry;
    activate_selected_or_first_palette_row((BrulionPaletteState *)user_data);
}

static void on_palette_stop_search(GtkSearchEntry *entry, gpointer user_data) {
    (void)entry;
    BrulionPaletteState *ps = (BrulionPaletteState *)user_data;
    if (ps != NULL) {
        close_command_palette(ps->app, true);
    }
}

static gboolean on_palette_key_pressed(
    GtkEventControllerKey *controller,
    guint keyval,
    guint keycode,
    GdkModifierType state,
    gpointer user_data
) {
    (void)controller;
    (void)keycode;
    BrulionPaletteState *ps = (BrulionPaletteState *)user_data;
    if (ps == NULL || ps->app == NULL) {
        return FALSE;
    }
    if (keyval == GDK_KEY_Escape) {
        close_command_palette(ps->app, true);
        return TRUE;
    }
    const GdkModifierType nav_blocked =
        (GdkModifierType)(GDK_CONTROL_MASK | GDK_ALT_MASK | GDK_SUPER_MASK);
    if ((state & nav_blocked) != 0) {
        return FALSE;
    }
    if (keyval == GDK_KEY_Return || keyval == GDK_KEY_KP_Enter || keyval == GDK_KEY_ISO_Enter) {
        activate_selected_or_first_palette_row(ps);
        return TRUE;
    }
    if (keyval == GDK_KEY_Down || keyval == GDK_KEY_KP_Down) {
        move_palette_selection(ps, 1);
        return TRUE;
    }
    if (keyval == GDK_KEY_Up || keyval == GDK_KEY_KP_Up) {
        move_palette_selection(ps, -1);
        return TRUE;
    }
    return FALSE;
}

static void on_palette_destroy(GtkWidget *w, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (GTK_WIDGET(app->active_palette_dialog) == w) {
        app->active_palette_dialog = NULL;
    }
}

void brulion_shell_open_command_palette(BrulionAppState *app) {
    if (app == NULL || app->window == NULL || app->app_locked) {
        return;
    }
    if (app->active_palette_dialog != NULL) {
        gtk_window_present(app->active_palette_dialog);
        BrulionPaletteState *existing = (BrulionPaletteState *)g_object_get_data(
            G_OBJECT(app->active_palette_dialog),
            "brulion-palette-state"
        );
        if (existing != NULL && existing->search_entry != NULL) {
            gtk_widget_grab_focus(GTK_WIDGET(existing->search_entry));
        }
        return;
    }

    GtkWindow *dlg = GTK_WINDOW(gtk_window_new());
    gtk_window_set_title(
        dlg,
        brulion_gtk_ui_text(
            app->ctrl.locale,
            "Command palette (Ctrl+K)",
            "Paleta poleceń (Ctrl+K)",
            "Befehlspalette (Strg+K)"
        )
    );
    gtk_window_set_transient_for(dlg, GTK_WINDOW(app->window));
    gtk_window_set_default_size(dlg, 460, 420);
    gtk_widget_add_css_class(GTK_WIDGET(dlg), "brulion-window");
    if (!app->ctrl.dark_theme) {
        gtk_widget_add_css_class(GTK_WIDGET(dlg), "papier2");
    }
    brulion_shell_set_a11y(
        GTK_WIDGET(dlg),
        brulion_gtk_ui_text(app->ctrl.locale, "Command palette", "Paleta poleceń", "Befehlspalette"),
        brulion_gtk_ui_text(
            app->ctrl.locale,
            "Quick switcher for all destinations and dialogs",
            "Szybki wybór widoków i okien dialogowych",
            "Schnellwechsel für alle Ansichten und Dialoge"
        )
    );
    g_signal_connect(dlg, "destroy", G_CALLBACK(on_palette_destroy), app);

    GtkWidget *vbox = gtk_box_new(GTK_ORIENTATION_VERTICAL, 8);
    gtk_widget_set_margin_top(vbox, 12);
    gtk_widget_set_margin_bottom(vbox, 12);
    gtk_widget_set_margin_start(vbox, 12);
    gtk_widget_set_margin_end(vbox, 12);

    GtkSearchEntry *search_entry = GTK_SEARCH_ENTRY(gtk_search_entry_new());
    brulion_shell_configure_editable_ime(
        GTK_WIDGET(search_entry),
        GTK_INPUT_PURPOSE_FREE_FORM,
        GTK_INPUT_HINT_NONE
    );
    gtk_search_entry_set_placeholder_text(
        search_entry,
        brulion_gtk_ui_text(
            app->ctrl.locale,
            "Filter commands…",
            "Filtruj polecenia…",
            "Befehle filtern…"
        )
    );
    gtk_widget_add_css_class(GTK_WIDGET(search_entry), "brulion-palette-search");
    brulion_shell_set_a11y(
        GTK_WIDGET(search_entry),
        brulion_gtk_ui_text(
            app->ctrl.locale,
            "Command palette search",
            "Szukaj w palecie poleceń",
            "Befehlspalette durchsuchen"
        ),
        brulion_gtk_ui_text(
            app->ctrl.locale,
            "Type to filter destinations and dialogs, Up/Down to choose, Enter to open, Escape to close",
            "Wpisz, aby filtrować widoki i okna, strzałki góra/dół wybierają, Enter otwiera, Escape zamyka",
            "Tippen zum Filtern, Pfeiltasten zum Wählen, Eingabetaste zum Öffnen, Escape zum Schließen"
        )
    );
    gtk_box_append(GTK_BOX(vbox), GTK_WIDGET(search_entry));

    GtkListBox *list = GTK_LIST_BOX(gtk_list_box_new());
    gtk_list_box_set_selection_mode(list, GTK_SELECTION_SINGLE);
    gtk_list_box_set_activate_on_single_click(list, TRUE);
    gtk_widget_add_css_class(GTK_WIDGET(list), "brulion-palette-list");
    brulion_shell_set_a11y(
        GTK_WIDGET(list),
        brulion_gtk_ui_text(
            app->ctrl.locale,
            "Command palette results",
            "Wyniki palety poleceń",
            "Ergebnisse der Befehlspalette"
        ),
        brulion_gtk_ui_text(
            app->ctrl.locale,
            "Matching destinations and auxiliary dialogs",
            "Pasujące widoki i okna pomocnicze",
            "Passende Ansichten und Hilfsdialoge"
        )
    );
    g_signal_connect(list, "row-activated", G_CALLBACK(on_palette_row_activated), app);
    brulion_shell_set_a11y_controls(GTK_WIDGET(search_entry), GTK_WIDGET(list));

    GtkWidget *empty_lbl = gtk_label_new(
        brulion_gtk_ui_text(
            app->ctrl.locale,
            "No matching commands",
            "Brak pasujących poleceń",
            "Keine passenden Befehle"
        )
    );
    gtk_widget_add_css_class(empty_lbl, "brulion-muted");
    gtk_widget_set_margin_top(empty_lbl, 16);
    gtk_widget_set_margin_bottom(empty_lbl, 16);
    gtk_list_box_set_placeholder(list, empty_lbl);

    size_t dcount = 0u;
    const BrulionDestinationSpec *dspecs = brulion_gtk_destinations(&dcount);
    for (size_t i = 0u; i < dcount; ++i) {
        char line[128];
        (void)snprintf(
            line,
            sizeof(line),
            "Go to: %s (%s)",
            brulion_gtk_destination_label(&dspecs[i], app->ctrl.locale),
            dspecs[i].id
        );
        GtkWidget *lbl = gtk_label_new(line);
        gtk_label_set_xalign(GTK_LABEL(lbl), 0.0f);
        GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
        gtk_list_box_row_set_child(row, lbl);
        g_object_set_data(G_OBJECT(row), "brulion-palette-dest", (gpointer)dspecs[i].id);
        g_object_set_data_full(
            G_OBJECT(row),
            "brulion-palette-search",
            fold_palette_text(line),
            g_free
        );
        gtk_list_box_append(list, GTK_WIDGET(row));
    }
    size_t acount = 0u;
    const BrulionAuxViewSpec *aspecs = brulion_gtk_aux_views(&acount);
    for (size_t i = 0u; i < acount; ++i) {
        char line[128];
        (void)snprintf(
            line,
            sizeof(line),
            "Open: %s (%s)",
            brulion_gtk_aux_view_label(&aspecs[i], app->ctrl.locale),
            aspecs[i].id
        );
        GtkWidget *lbl = gtk_label_new(line);
        gtk_label_set_xalign(GTK_LABEL(lbl), 0.0f);
        GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
        gtk_list_box_row_set_child(row, lbl);
        g_object_set_data(G_OBJECT(row), "brulion-palette-aux", (gpointer)aspecs[i].id);
        g_object_set_data_full(
            G_OBJECT(row),
            "brulion-palette-search",
            fold_palette_text(line),
            g_free
        );
        gtk_list_box_append(list, GTK_WIDGET(row));
    }

    GtkWidget *sc = gtk_scrolled_window_new();
    gtk_widget_set_vexpand(sc, TRUE);
    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(sc), GTK_WIDGET(list));
    gtk_box_append(GTK_BOX(vbox), sc);
    gtk_window_set_child(dlg, vbox);

    BrulionPaletteState *ps = (BrulionPaletteState *)g_malloc0(sizeof(BrulionPaletteState));
    ps->app = app;
    ps->search_entry = search_entry;
    ps->list = list;
    ps->scroll = GTK_SCROLLED_WINDOW(sc);
    ps->query_folded = g_strdup("");
    g_object_set_data_full(G_OBJECT(dlg), "brulion-palette-state", ps, palette_state_free);

    gtk_list_box_set_filter_func(list, palette_filter_func, ps, NULL);
    select_first_visible_palette_row(ps);

    /* Connect to GtkEditable::changed rather than GtkSearchEntry::search-changed
     * so local filtering is synchronous (no 150 ms debounce race before Return). */
    g_signal_connect(search_entry, "changed", G_CALLBACK(on_palette_search_changed), ps);
    g_signal_connect(search_entry, "activate", G_CALLBACK(on_palette_search_activate), ps);
    g_signal_connect(search_entry, "stop-search", G_CALLBACK(on_palette_stop_search), ps);

    GtkEventController *key_ctrl = gtk_event_controller_key_new();
    gtk_event_controller_set_propagation_phase(key_ctrl, GTK_PHASE_CAPTURE);
    g_signal_connect(key_ctrl, "key-pressed", G_CALLBACK(on_palette_key_pressed), ps);
    gtk_widget_add_controller(GTK_WIDGET(dlg), key_ctrl);

    app->active_palette_dialog = dlg;
    gtk_window_present(dlg);
    gtk_widget_grab_focus(GTK_WIDGET(search_entry));
}

void brulion_shell_open_aux_view(BrulionAppState *app, const char *aux_id) {
    if (app == NULL || aux_id == NULL || app->app_locked) {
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

typedef struct BrulionQuitDialogState {
    BrulionAppState *app;
    GtkWindow *dialog;
    GtkLabel *msg_label;
    GtkButton *keep_btn;
    GtkButton *discard_btn;
    GtkButton *save_btn;
    GPtrArray *dirty_paths; /* owned char* elements */
    bool save_failed;
} BrulionQuitDialogState;

static void quit_dialog_state_free(gpointer data) {
    BrulionQuitDialogState *qs = (BrulionQuitDialogState *)data;
    if (qs == NULL) {
        return;
    }
    if (qs->dirty_paths != NULL) {
        g_ptr_array_unref(qs->dirty_paths);
    }
    g_free(qs);
}

static bool quit_is_displayable_dirty_path(const char *path) {
    if (path == NULL || path[0] == '\0') {
        return false;
    }
    if (strncmp(path, "hold:", 5u) == 0) {
        return false;
    }
    if (strchr(path, '{') != NULL || strchr(path, '}') != NULL
        || strstr(path, "result_json") != NULL) {
        return false;
    }
    return true;
}

static void quit_append_unique_path(GPtrArray *arr, const char *path) {
    if (arr == NULL || !quit_is_displayable_dirty_path(path)) {
        return;
    }
    for (guint i = 0u; i < arr->len; ++i) {
        const char *existing = (const char *)g_ptr_array_index(arr, i);
        if (existing != NULL && strcmp(existing, path) == 0) {
            return;
        }
    }
    g_ptr_array_add(arr, g_strdup(path));
}

/* Parses Blood `window_request_close` response JSON (including nested `result_json`)
 * using the leak-free DOM parser. Returns true ONLY when the unwrapped outcome is
 * strictly `"Allowed"`; never uses substring matching against dirty filenames. */
static bool parse_close_check_result(
    uint32_t rpc_status,
    const char *json,
    const BrulionAppState *app,
    GPtrArray **out_dirty_paths
) {
    GPtrArray *paths = g_ptr_array_new_with_free_func(g_free);
    bool allowed = false;

    if (rpc_status == BRULION_BLOOD_STATUS_OK && json != NULL && json[0] != '\0') {
        BrulionJsonValue *outer = brulion_json_parse(json);
        BrulionJsonValue *inner = NULL;
        if (outer != NULL) {
            const BrulionJsonValue *ok_val = brulion_json_get(outer, "ok");
            bool outer_ok = (ok_val == NULL) || brulion_json_as_bool(ok_val, false);
            const BrulionJsonValue *inner_val = outer;

            const BrulionJsonValue *res_json = brulion_json_get(outer, "result_json");
            if (res_json != NULL && res_json->kind == BRULION_JSON_STRING
                && res_json->u.str_val != NULL) {
                inner = brulion_json_parse(res_json->u.str_val);
                inner_val = inner;
            }

            if (outer_ok && inner_val != NULL) {
                if (inner_val->kind == BRULION_JSON_STRING
                    && inner_val->u.str_val != NULL
                    && strcmp(inner_val->u.str_val, "Allowed") == 0) {
                    allowed = true;
                } else if (inner_val->kind == BRULION_JSON_OBJECT) {
                    const BrulionJsonValue *dirty_arr = NULL;
                    const BrulionJsonValue *needs = brulion_json_get(inner_val, "NeedsConfirmation");
                    if (needs != NULL && needs->kind == BRULION_JSON_OBJECT) {
                        dirty_arr = brulion_json_get(needs, "dirty_paths");
                    }
                    if (dirty_arr == NULL) {
                        dirty_arr = brulion_json_get(inner_val, "dirty_paths");
                    }
                    if (dirty_arr != NULL && dirty_arr->kind == BRULION_JSON_ARRAY) {
                        for (size_t i = 0u; i < dirty_arr->u.arr.len; ++i) {
                            const char *item = brulion_json_as_string(dirty_arr->u.arr.items[i], NULL);
                            quit_append_unique_path(paths, item);
                        }
                    }
                }
            }
            brulion_json_free(inner);
            brulion_json_free(outer);
        }
    }

    if (!allowed && paths->len == 0u && app != NULL
        && app->editor_dirty && app->ctrl.active_page_id[0] != '\0') {
        quit_append_unique_path(paths, app->ctrl.active_page_id);
    }

    if (out_dirty_paths != NULL) {
        *out_dirty_paths = paths;
    } else {
        g_ptr_array_unref(paths);
    }
    return allowed;
}

static char *quit_format_body(const BrulionQuitDialogState *qs, const char *locale) {
    if (qs == NULL) {
        return g_strdup(
            brulion_gtk_ui_text(
                locale,
                "You have unsaved changes. Save before closing?",
                "Masz niezapisane zmiany. Zapisać przed zamknięciem?",
                "Es gibt ungespeicherte Änderungen. Vor dem Schließen speichern?"
            )
        );
    }
    if (qs->save_failed) {
        return g_strdup(
            brulion_gtk_ui_text(
                locale,
                "Could not save your changes. The window stays open so nothing is lost.",
                "Nie udało się zapisać zmian. Okno pozostaje otwarte, aby nic nie zginęło.",
                "Die Änderungen konnten nicht gespeichert werden. Das Fenster bleibt geöffnet, damit nichts verloren geht."
            )
        );
    }
    if (qs->dirty_paths != NULL && qs->dirty_paths->len == 1u) {
        const char *path = (const char *)g_ptr_array_index(qs->dirty_paths, 0u);
        return g_strdup_printf(
            brulion_gtk_ui_text(
                locale,
                "Unsaved changes in “%s”. Save before closing?",
                "Niezapisane zmiany w „%s”. Zapisać przed zamknięciem?",
                "Ungespeicherte Änderungen in „%s“. Vor dem Schließen speichern?"
            ),
            path
        );
    }
    if (qs->dirty_paths != NULL && qs->dirty_paths->len > 1u) {
        GString *list = g_string_new(NULL);
        for (guint i = 0u; i < qs->dirty_paths->len; ++i) {
            const char *path = (const char *)g_ptr_array_index(qs->dirty_paths, i);
            g_string_append_printf(list, "\n• %s", path);
        }
        char *body = g_strdup_printf(
            brulion_gtk_ui_text(
                locale,
                "Unsaved changes in these notes. Save before closing?%s",
                "Niezapisane zmiany w tych notatkach. Zapisać przed zamknięciem?%s",
                "Ungespeicherte Änderungen in diesen Notizen. Vor dem Schließen speichern?%s"
            ),
            list->str
        );
        g_string_free(list, TRUE);
        return body;
    }
    return g_strdup(
        brulion_gtk_ui_text(
            locale,
            "You have unsaved changes. Save before closing?",
            "Masz niezapisane zmiany. Zapisać przed zamknięciem?",
            "Es gibt ungespeicherte Änderungen. Vor dem Schließen speichern?"
        )
    );
}

static void quit_dialog_retranslate(BrulionAppState *app) {
    if (app == NULL || app->active_quit_dialog == NULL) {
        return;
    }
    BrulionQuitDialogState *qs = (BrulionQuitDialogState *)g_object_get_data(
        G_OBJECT(app->active_quit_dialog),
        "brulion-quit-state"
    );
    if (qs == NULL) {
        return;
    }
    const char *loc = app->ctrl.locale;
    gtk_window_set_title(
        qs->dialog,
        brulion_gtk_ui_text(loc, "Unsaved changes", "Niezapisane zmiany", "Ungespeicherte Änderungen")
    );

    char *body = quit_format_body(qs, loc);
    gtk_label_set_text(qs->msg_label, body);
    g_free(body);

    const char *keep_lbl = brulion_gtk_ui_text(
        loc,
        "Keep editing",
        "Wróć do edycji",
        "Weiterbearbeiten"
    );
    const char *discard_lbl = brulion_gtk_ui_text(
        loc,
        "Discard & close",
        "Odrzuć i zamknij",
        "Verwerfen & schließen"
    );
    const char *save_lbl = brulion_gtk_ui_text(
        loc,
        "Save & close",
        "Zapisz i zamknij",
        "Speichern & schließen"
    );

    gtk_button_set_label(qs->keep_btn, keep_lbl);
    brulion_shell_set_a11y(
        GTK_WIDGET(qs->keep_btn),
        keep_lbl,
        brulion_gtk_ui_text(
            loc,
            "Cancel closing and return to the editor",
            "Anuluj zamykanie i wróć do edytora",
            "Schließen abbrechen und zum Editor zurückkehren"
        )
    );
    gtk_button_set_label(qs->discard_btn, discard_lbl);
    brulion_shell_set_a11y(
        GTK_WIDGET(qs->discard_btn),
        discard_lbl,
        brulion_gtk_ui_text(
            loc,
            "Discard unsaved changes and close the window",
            "Odrzuć niezapisane zmiany i zamknij okno",
            "Ungespeicherte Änderungen verwerfen und das Fenster schließen"
        )
    );
    gtk_button_set_label(qs->save_btn, save_lbl);
    brulion_shell_set_a11y(
        GTK_WIDGET(qs->save_btn),
        save_lbl,
        brulion_gtk_ui_text(
            loc,
            "Save changes and close the window",
            "Zapisz zmiany i zamknij okno",
            "Änderungen speichern und das Fenster schließen"
        )
    );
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

static void on_quit_save_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || app->active_quit_dialog == NULL) {
        return;
    }
    BrulionQuitDialogState *qs = (BrulionQuitDialogState *)g_object_get_data(
        G_OBJECT(app->active_quit_dialog),
        "brulion-quit-state"
    );

    if (app->editor_dirty) {
        brulion_shell_save_active_note(app);
        if (app->editor_dirty) {
            if (qs != NULL) {
                qs->save_failed = true;
                quit_dialog_retranslate(app);
            }
            brulion_shell_append_log(app, "Quit-guard Save & close aborted: save failed");
            return;
        }
    }

    BrulionRpcResult check;
    uint32_t st = brulion_gtk_controller_window_request_close(&app->ctrl, "main", false, &check);
    GPtrArray *remaining = NULL;
    bool allowed = parse_close_check_result(st, check.json, app, &remaining);
    brulion_rpc_result_free(&check);

    if (!allowed) {
        if (qs != NULL) {
            if (qs->dirty_paths != NULL) {
                g_ptr_array_unref(qs->dirty_paths);
            }
            qs->dirty_paths = remaining;
            remaining = NULL;
            qs->save_failed = true;
            quit_dialog_retranslate(app);
        }
        if (remaining != NULL) {
            g_ptr_array_unref(remaining);
        }
        brulion_shell_append_log(app, "Quit-guard Save & close stayed open: hold still active");
        return;
    }

    if (remaining != NULL) {
        g_ptr_array_unref(remaining);
    }
    app->allow_next_close = true;
    gtk_window_destroy(app->active_quit_dialog);
    app->active_quit_dialog = NULL;
    if (app->window != NULL) {
        gtk_window_close(GTK_WINDOW(app->window));
    }
}

static gboolean on_quit_dialog_key_pressed(
    GtkEventControllerKey *controller,
    guint keyval,
    guint keycode,
    GdkModifierType state,
    gpointer user_data
) {
    (void)controller;
    (void)keycode;
    (void)state;
    if (keyval == GDK_KEY_Escape) {
        on_quit_keep_clicked(NULL, user_data);
        return TRUE;
    }
    return FALSE;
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
    GPtrArray *dirty_paths = NULL;
    bool allowed = parse_close_check_result(st, res.json, app, &dirty_paths);
    brulion_rpc_result_free(&res);
    if (allowed) {
        if (dirty_paths != NULL) {
            g_ptr_array_unref(dirty_paths);
        }
        return true;
    }

    app->quit_guard_prompted = true;
    brulion_shell_append_log(app, "Quit-guard blocked close: NeedsConfirmation");

    if (app->active_quit_dialog != NULL) {
        BrulionQuitDialogState *existing = (BrulionQuitDialogState *)g_object_get_data(
            G_OBJECT(app->active_quit_dialog),
            "brulion-quit-state"
        );
        if (existing != NULL) {
            if (existing->dirty_paths != NULL) {
                g_ptr_array_unref(existing->dirty_paths);
            }
            existing->dirty_paths = dirty_paths;
            dirty_paths = NULL;
            existing->save_failed = false;
            quit_dialog_retranslate(app);
        }
        if (dirty_paths != NULL) {
            g_ptr_array_unref(dirty_paths);
        }
        gtk_window_present(app->active_quit_dialog);
        return false;
    }

    if (app->window != NULL) {
        GtkWindow *dlg = GTK_WINDOW(gtk_window_new());
        gtk_window_set_modal(dlg, TRUE);
        gtk_window_set_transient_for(dlg, GTK_WINDOW(app->window));
        gtk_window_set_default_size(dlg, 460, 170);
        gtk_widget_add_css_class(GTK_WIDGET(dlg), "brulion-window");
        if (!app->ctrl.dark_theme) {
            gtk_widget_add_css_class(GTK_WIDGET(dlg), "papier2");
        }
        brulion_shell_set_a11y(
            GTK_WIDGET(dlg),
            brulion_gtk_ui_text(app->ctrl.locale, "Unsaved changes", "Niezapisane zmiany", "Ungespeicherte Änderungen"),
            brulion_gtk_ui_text(
                app->ctrl.locale,
                "Confirm whether to save or discard unsaved notes before closing",
                "Potwierdź zapisanie lub odrzucenie niezapisanych zmian przed zamknięciem",
                "Bestätigen, ob ungespeicherte Notizen vor dem Schließen gespeichert oder verworfen werden sollen"
            )
        );
        g_signal_connect(dlg, "destroy", G_CALLBACK(on_quit_dialog_destroy), app);

        GtkWidget *box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 14);
        gtk_widget_set_margin_top(box, 18);
        gtk_widget_set_margin_bottom(box, 16);
        gtk_widget_set_margin_start(box, 18);
        gtk_widget_set_margin_end(box, 18);

        GtkWidget *msg = gtk_label_new("");
        gtk_label_set_wrap(GTK_LABEL(msg), TRUE);
        gtk_label_set_wrap_mode(GTK_LABEL(msg), PANGO_WRAP_WORD_CHAR);
        gtk_label_set_xalign(GTK_LABEL(msg), 0.0f);
        brulion_shell_set_a11y_described_by(GTK_WIDGET(dlg), msg);
        gtk_box_append(GTK_BOX(box), msg);

        GtkWidget *btns = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
        gtk_widget_set_halign(btns, GTK_ALIGN_END);
        GtkWidget *keep = gtk_button_new();
        GtkWidget *discard = gtk_button_new();
        GtkWidget *save = gtk_button_new();
        gtk_widget_add_css_class(discard, "destructive-action");
        gtk_widget_add_css_class(save, "brulion-accent-button");
        g_signal_connect(keep, "clicked", G_CALLBACK(on_quit_keep_clicked), app);
        g_signal_connect(discard, "clicked", G_CALLBACK(on_quit_discard_clicked), app);
        g_signal_connect(save, "clicked", G_CALLBACK(on_quit_save_clicked), app);
        gtk_box_append(GTK_BOX(btns), keep);
        gtk_box_append(GTK_BOX(btns), discard);
        gtk_box_append(GTK_BOX(btns), save);
        gtk_box_append(GTK_BOX(box), btns);
        gtk_window_set_child(dlg, box);

        BrulionQuitDialogState *qs = (BrulionQuitDialogState *)g_malloc0(sizeof(BrulionQuitDialogState));
        qs->app = app;
        qs->dialog = dlg;
        qs->msg_label = GTK_LABEL(msg);
        qs->keep_btn = GTK_BUTTON(keep);
        qs->discard_btn = GTK_BUTTON(discard);
        qs->save_btn = GTK_BUTTON(save);
        qs->dirty_paths = dirty_paths;
        dirty_paths = NULL;
        qs->save_failed = false;
        g_object_set_data_full(G_OBJECT(dlg), "brulion-quit-state", qs, quit_dialog_state_free);

        GtkEventController *key_ctrl = gtk_event_controller_key_new();
        gtk_event_controller_set_propagation_phase(key_ctrl, GTK_PHASE_CAPTURE);
        g_signal_connect(key_ctrl, "key-pressed", G_CALLBACK(on_quit_dialog_key_pressed), app);
        gtk_widget_add_controller(GTK_WIDGET(dlg), key_ctrl);

        app->active_quit_dialog = dlg;
        quit_dialog_retranslate(app);
        gtk_window_present(dlg);
        gtk_widget_grab_focus(keep);
    }

    if (dirty_paths != NULL) {
        g_ptr_array_unref(dirty_paths);
    }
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
        BrulionJsonValue *root = brulion_json_parse(res.json);
        brulion_view_clear_list(app->page_list);
        GString *summary = g_string_new(NULL);
        size_t hits = 0u;
        if (root != NULL && root->kind == BRULION_JSON_ARRAY) {
            hits = root->u.arr.len;
            g_string_append_printf(summary, "%zu match(es) for \"%s\"", hits, q);
            for (size_t i = 0u; i < hits; ++i) {
                const BrulionJsonValue *item = root->u.arr.items[i];
                const char *path = brulion_json_as_string(brulion_json_get(item, "path"), NULL);
                const char *title = brulion_json_as_string(brulion_json_get(item, "title"), path);
                if (path == NULL || path[0] == '\0') {
                    continue;
                }
                GtkWidget *row_lbl = gtk_label_new(path);
                gtk_label_set_wrap(GTK_LABEL(row_lbl), TRUE);
                gtk_label_set_xalign(GTK_LABEL(row_lbl), 0.0f);
                gtk_widget_add_css_class(row_lbl, "brulion-mono");

                GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
                gtk_list_box_row_set_child(row, row_lbl);
                g_object_set_data_full(G_OBJECT(row), "brulion-page-id", g_strdup(path), g_free);
                gtk_list_box_append(app->page_list, GTK_WIDGET(row));

                if (i < 12u) {
                    g_string_append_printf(summary, "\n• %s", title != NULL ? title : path);
                }
            }
        }
        if (hits == 0u) {
            brulion_view_append_empty_row(app->page_list, "No matching notes");
            g_string_truncate(summary, 0u);
            g_string_append_printf(summary, "No matches for \"%s\".", q);
        }
        if (app->inspector_label != NULL) {
            app->inspector_is_default = false;
            gtk_label_set_text(app->inspector_label, summary->str);
        }
        g_string_free(summary, TRUE);
        brulion_json_free(root);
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

static void on_compact_breakpoint_unapply(AdwBreakpoint *bp, gpointer user_data) {
    (void)bp;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app != NULL && app->ctrl.focus_mode && app->nav_split != NULL) {
        adw_navigation_split_view_set_collapsed(app->nav_split, TRUE);
        adw_navigation_split_view_set_show_content(app->nav_split, TRUE);
    }
}

static void on_inspector_show_sidebar_notify(GObject *obj, GParamSpec *pspec, gpointer user_data) {
    (void)pspec;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || app->inspector_btn == NULL) {
        return;
    }
    bool shown = (bool)adw_overlay_split_view_get_show_sidebar(ADW_OVERLAY_SPLIT_VIEW(obj));
    brulion_shell_set_a11y_expanded(app->inspector_btn, shown);
    brulion_shell_set_a11y_pressed(app->inspector_btn, shown);
}

static void on_main_window_destroy(GtkWidget *w, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app != NULL && GTK_WIDGET(app->window) == w) {
        app->window = NULL;
        app->inspector_box = NULL;
        app->lock_title_label = NULL;
        app->lock_subtitle_label = NULL;
        app->lock_pin_entry = NULL;
        app->lock_unlock_btn = NULL;
        app->lock_error_label = NULL;
        app->lock_cover = NULL;
        app->root_stack = NULL;
        app->sec_current_pin_entry = NULL;
        app->sec_new_pin_entry = NULL;
        app->sec_set_pin_btn = NULL;
        app->sec_remove_pin_btn = NULL;
        app->sec_lock_now_btn = NULL;
        app->sec_pin_status_label = NULL;
        app->sec_note_password_entry = NULL;
        app->sec_note_hint_entry = NULL;
        app->sec_encrypt_note_btn = NULL;
        app->sec_lock_note_btn = NULL;
        app->sec_unlock_note_btn = NULL;
        app->sec_note_status_label = NULL;
        app->active_quit_dialog = NULL;
        app->active_palette_dialog = NULL;
        app->active_aux_dialog = NULL;
    }
}

void brulion_shell_build_window(AdwApplication *adw_app, BrulionAppState *app) {
    app->adw_app = adw_app;
    brulion_shell_register_icons(gdk_display_get_default());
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
    g_signal_connect(app->window, "destroy", G_CALLBACK(on_main_window_destroy), app);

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
            brulion_shell_set_a11y_pressed(btn, true);
        } else {
            brulion_shell_set_a11y_pressed(btn, false);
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
        brulion_shell_set_a11y_has_popup(btn, true);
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
    brulion_shell_configure_editable_ime(
        GTK_WIDGET(app->sidebar_search),
        GTK_INPUT_PURPOSE_FREE_FORM,
        GTK_INPUT_HINT_NONE
    );
    brulion_shell_set_a11y(GTK_WIDGET(app->sidebar_search), "Quick vault search", "Searches vault notes and shows hits in Inspector");
    g_signal_connect(app->sidebar_search, "search-changed", G_CALLBACK(on_sidebar_search_changed), app);
    gtk_box_append(GTK_BOX(tree_box), GTK_WIDGET(app->sidebar_search));

    app->page_list = GTK_LIST_BOX(gtk_list_box_new());
    brulion_shell_set_a11y(GTK_WIDGET(app->page_list), "Vault page tree", "Lists pages from Blood tree.list RPC");
    brulion_shell_set_a11y_controls(GTK_WIDGET(app->sidebar_search), GTK_WIDGET(app->page_list));
    g_signal_connect(app->page_list, "row-activated", G_CALLBACK(on_tree_row_activated), app);
    GtkWidget *tree_scroll = gtk_scrolled_window_new();
    gtk_widget_set_vexpand(tree_scroll, TRUE);
    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(tree_scroll), GTK_WIDGET(app->page_list));
    gtk_box_append(GTK_BOX(tree_box), tree_scroll);

    app->sidebar_page = adw_navigation_page_new(tree_box, "Pages");
    adw_navigation_split_view_set_sidebar(app->nav_split, app->sidebar_page);

    /* 3. Content toolbar + Header bar + Below-header Inspector OverlaySplitView */
    GtkWidget *content_toolbar = adw_toolbar_view_new();
    gtk_widget_add_css_class(content_toolbar, "brulion-content");
    app->header_bar = adw_header_bar_new();

    app->palette_btn = gtk_button_new_from_icon_name("system-search-symbolic");
    gtk_widget_set_tooltip_text(app->palette_btn, "Command palette (Ctrl+K)");
    brulion_shell_set_a11y(app->palette_btn, "Command palette", "Open quick switcher (Ctrl+K)");
    brulion_shell_set_a11y_has_popup(app->palette_btn, true);
    g_signal_connect(app->palette_btn, "clicked", G_CALLBACK(on_palette_btn_clicked), app);
    adw_header_bar_pack_start(ADW_HEADER_BAR(app->header_bar), app->palette_btn);

    app->vim_toggle_btn = gtk_button_new_with_label("VIM");
    gtk_widget_set_tooltip_text(app->vim_toggle_btn, "Toggle Vim mode (vim.feed)");
    brulion_shell_set_a11y(app->vim_toggle_btn, "Toggle Vim mode", "Show or hide Vim command bar backed by vim.feed");
    brulion_shell_set_a11y_pressed(app->vim_toggle_btn, app->ctrl.vim_mode);
    g_signal_connect(app->vim_toggle_btn, "clicked", G_CALLBACK(on_vim_btn_clicked), app);
    adw_header_bar_pack_end(ADW_HEADER_BAR(app->header_bar), app->vim_toggle_btn);

    app->theme_btn = gtk_button_new_from_icon_name("weather-clear-night-symbolic");
    gtk_widget_set_tooltip_text(app->theme_btn, "Toggle Nocny 2 / Papier 2 (Ctrl+Shift+T)");
    brulion_shell_set_a11y(app->theme_btn, "Toggle theme", "Switch between Nocny 2 dark and Papier 2 light");
    brulion_shell_set_a11y_pressed(app->theme_btn, app->ctrl.dark_theme);
    g_signal_connect(app->theme_btn, "clicked", G_CALLBACK(on_theme_btn_clicked), app);
    adw_header_bar_pack_end(ADW_HEADER_BAR(app->header_bar), app->theme_btn);

    app->focus_btn = gtk_button_new_from_icon_name("view-fullscreen-symbolic");
    gtk_widget_set_tooltip_text(app->focus_btn, "Focus Mode (F11)");
    brulion_shell_set_a11y(app->focus_btn, "Focus Mode", "Toggle distraction-free writing mode (F11)");
    brulion_shell_set_a11y_pressed(app->focus_btn, app->ctrl.focus_mode);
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
    brulion_shell_set_a11y_expanded(app->inspector_btn, false);
    brulion_shell_set_a11y_pressed(app->inspector_btn, false);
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
    brulion_shell_set_a11y_has_popup(app->mobile_menu_btn, true);
    gtk_widget_set_visible(app->mobile_menu_btn, FALSE);
    adw_header_bar_pack_end(ADW_HEADER_BAR(app->header_bar), app->mobile_menu_btn);

    adw_toolbar_view_add_top_bar(ADW_TOOLBAR_VIEW(content_toolbar), app->header_bar);

    app->inspector_split = ADW_OVERLAY_SPLIT_VIEW(adw_overlay_split_view_new());
    adw_overlay_split_view_set_sidebar_position(app->inspector_split, GTK_PACK_END);
    adw_overlay_split_view_set_collapsed(app->inspector_split, TRUE);
    adw_overlay_split_view_set_show_sidebar(app->inspector_split, FALSE);
    g_signal_connect(
        app->inspector_split,
        "notify::show-sidebar",
        G_CALLBACK(on_inspector_show_sidebar_notify),
        app
    );
    gtk_widget_set_hexpand(GTK_WIDGET(app->inspector_split), TRUE);
    gtk_widget_set_vexpand(GTK_WIDGET(app->inspector_split), TRUE);

    GtkWidget *center_vbox = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
    app->tcb_banner = ADW_BANNER(
        adw_banner_new("E2EE & lock RPCs delegate fail-closed to audited Rust FFI (delegate_rust_ffi)")
    );
    adw_banner_set_revealed(app->tcb_banner, TRUE);
    gtk_widget_add_css_class(GTK_WIDGET(app->tcb_banner), "brulion-tcb-banner");
    gtk_box_append(GTK_BOX(center_vbox), GTK_WIDGET(app->tcb_banner));

    app->host_banner = ADW_BANNER(adw_banner_new(""));
    adw_banner_set_revealed(app->host_banner, FALSE);
    gtk_widget_set_visible(GTK_WIDGET(app->host_banner), FALSE);
    gtk_widget_add_css_class(GTK_WIDGET(app->host_banner), "brulion-host-banner");
    gtk_box_append(GTK_BOX(center_vbox), GTK_WIDGET(app->host_banner));

    app->view_stack = GTK_STACK(gtk_stack_new());
    gtk_widget_set_vexpand(GTK_WIDGET(app->view_stack), TRUE);
    gtk_widget_set_hexpand(GTK_WIDGET(app->view_stack), TRUE);
    for (size_t i = 0u; i < dcount; ++i) {
        if (app->rail_buttons[i] != NULL) {
            brulion_shell_set_a11y_controls(app->rail_buttons[i], GTK_WIDGET(app->view_stack));
        }
    }

    brulion_views_build_notes(app);
    brulion_views_build_knowledge(app);
    brulion_views_build_code_ext(app);
    brulion_views_build_settings(app);

    if (app->vim_toggle_btn != NULL && app->vim_bar != NULL) {
        brulion_shell_set_a11y_controls(app->vim_toggle_btn, app->vim_bar);
    }

    gtk_box_append(GTK_BOX(center_vbox), GTK_WIDGET(app->view_stack));

    GtkWidget *inspector_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 8);
    app->inspector_box = inspector_box;
    gtk_widget_add_css_class(inspector_box, "brulion-inspector");
    brulion_shell_set_a11y(inspector_box, "Inspector panel", "Displays live events, search hits, and backlinks");
    brulion_shell_set_a11y_controls(app->inspector_btn, inspector_box);
    app->inspector_is_default = true;
    app->inspector_label = GTK_LABEL(gtk_label_new("Events & backlinks"));
    gtk_label_set_wrap(app->inspector_label, TRUE);
    gtk_label_set_wrap_mode(app->inspector_label, PANGO_WRAP_WORD_CHAR);
    gtk_label_set_xalign(app->inspector_label, 0.0f);
    GtkWidget *inspector_scroll = gtk_scrolled_window_new();
    gtk_scrolled_window_set_policy(GTK_SCROLLED_WINDOW(inspector_scroll), GTK_POLICY_NEVER, GTK_POLICY_AUTOMATIC);
    gtk_widget_set_vexpand(inspector_scroll, TRUE);
    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(inspector_scroll), GTK_WIDGET(app->inspector_label));
    gtk_box_append(GTK_BOX(inspector_box), inspector_scroll);

    adw_overlay_split_view_set_content(app->inspector_split, center_vbox);
    adw_overlay_split_view_set_sidebar(app->inspector_split, inspector_box);
    adw_toolbar_view_set_content(ADW_TOOLBAR_VIEW(content_toolbar), GTK_WIDGET(app->inspector_split));

    app->content_page = adw_navigation_page_new(content_toolbar, "Workspace");
    adw_navigation_split_view_set_content(app->nav_split, app->content_page);
    gtk_box_append(GTK_BOX(workspace_hbox), GTK_WIDGET(app->nav_split));

    apply_shell_chrome_locale(app, app->ctrl.locale);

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

    app->lock_cover = build_lock_cover(app);
    gtk_widget_set_visible(app->lock_cover, FALSE);

    /* Apply locale once more now that lock_cover and statusbar exist. */
    apply_shell_chrome_locale(app, app->ctrl.locale);

    app->root_stack = GTK_STACK(gtk_stack_new());
    gtk_stack_set_transition_type(app->root_stack, GTK_STACK_TRANSITION_TYPE_NONE);
    gtk_stack_add_named(app->root_stack, app->window_root, "workspace");
    gtk_stack_add_named(app->root_stack, app->lock_cover, "locked");
    gtk_stack_set_visible_child_name(app->root_stack, "workspace");
    adw_application_window_set_content(app->window, GTK_WIDGET(app->root_stack));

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
    g_signal_connect(compact_bp, "unapply", G_CALLBACK(on_compact_breakpoint_unapply), app);
    adw_application_window_add_breakpoint(app->window, compact_bp);

    /* Bootstrap live Blood session & verify fail-closed Rust Crypto TCB */
    bool use_memory = app->use_memory_session;
    if (!use_memory) {
        const char *mem_env = g_getenv("BRULION_GTK4_MEMORY_SESSION");
        if (mem_env != NULL && (strcmp(mem_env, "1") == 0 || g_ascii_strcasecmp(mem_env, "true") == 0)) {
            use_memory = true;
        }
    }

    const char *startup_status = "Ready";
    if (use_memory) {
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
            (void)brulion_shell_verify_tcb(app);
            brulion_shell_refresh_tree(app);
            brulion_shell_drain_events(app);
        } else {
            startup_status = "Session error";
            record_shell_host_error(app, "session_open_failed", "Failed to open in-memory Blood session.");
        }
    } else {
        char *config_dir = brulion_shell_resolve_config_dir();
        char *data_dir = brulion_shell_resolve_data_dir();
        char *vault_path = brulion_shell_resolve_initial_vault_path(config_dir, data_dir);
        char err_buf[512];
        err_buf[0] = '\0';

        if (config_dir == NULL || data_dir == NULL || vault_path == NULL) {
            startup_status = "Disk path error";
            record_shell_host_error(app, "xdg_path_error", "Could not resolve XDG config/data/vault directories.");
        } else if (!brulion_shell_open_or_create_disk_vault(app, vault_path, false, NULL, err_buf, sizeof(err_buf))) {
            startup_status = "Vault error";
            record_shell_host_error(app, "disk_vault_error", err_buf[0] != '\0' ? err_buf : "Failed to open disk vault.");
        } else {
            /* Only seed Welcome.md into a brand-new empty vault; never overwrite existing notes. */
            if (app->ctrl.active_page_id[0] == '\0' && app->seed_vault_on_activate) {
                const char *seed =
                    "# Brulion GTK4\n\n"
                    "- [ ] Review Nocny 2 (#000000 / #ff7a66) & Papier 2 (#fbfcfd / #b8461c)\n"
                    "- [ ] Sprawdzić polskie znaki: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ\n";
                BrulionRpcResult r;
                if (brulion_gtk_controller_page_create(&app->ctrl, "Welcome.md", seed, &r)
                    == BRULION_BLOOD_STATUS_OK) {
                    app->suppress_editor_dirty = true;
                    gtk_text_buffer_set_text(app->editor_buffer, seed, -1);
                    app->suppress_editor_dirty = false;
                    app->editor_dirty = false;
                }
                brulion_rpc_result_free(&r);
                brulion_shell_refresh_tree(app);
                brulion_shell_drain_events(app);
            }
        }

        g_free(vault_path);
        g_free(data_dir);
        g_free(config_dir);
    }

    (void)brulion_shell_navigate(app, "page");
    brulion_shell_apply_theme(app, true);
    brulion_shell_apply_lock_state(app, app->ctrl.app_locked);
    brulion_shell_update_status_bar(app, app->ctrl.app_locked ? "Locked" : startup_status);
}

void brulion_shell_shutdown(BrulionAppState *app) {
    if (app == NULL) {
        return;
    }
    if (app->window != NULL) {
        clear_password_entry_widget(app->lock_pin_entry);
        clear_password_entry_widget(app->sec_current_pin_entry);
        clear_password_entry_widget(app->sec_new_pin_entry);
        clear_password_entry_widget(app->sec_note_password_entry);
    }
    app->inspector_box = NULL;
    app->lock_title_label = NULL;
    app->lock_subtitle_label = NULL;
    app->lock_pin_entry = NULL;
    app->lock_unlock_btn = NULL;
    app->lock_error_label = NULL;
    app->lock_cover = NULL;
    app->root_stack = NULL;
    app->editor_ime_preedit_active = false;
    app->journal_capture_btn = NULL;
    app->task_add_btn = NULL;
    app->habit_add_btn = NULL;
    app->flashcards_refresh_btn = NULL;
    app->gym_refresh_btn = NULL;
    app->agent_send_btn = NULL;
    app->projects_probe_btn = NULL;
    app->settings_theme_label = NULL;
    app->settings_vim_label = NULL;
    app->settings_focus_label = NULL;
    for (size_t k = 0u; k < 3u; ++k) {
        app->lang_buttons[k] = NULL;
    }
    app->sec_current_pin_entry = NULL;
    app->sec_new_pin_entry = NULL;
    app->sec_set_pin_btn = NULL;
    app->sec_remove_pin_btn = NULL;
    app->sec_lock_now_btn = NULL;
    app->sec_pin_status_label = NULL;
    app->sec_note_password_entry = NULL;
    app->sec_note_hint_entry = NULL;
    app->sec_encrypt_note_btn = NULL;
    app->sec_lock_note_btn = NULL;
    app->sec_unlock_note_btn = NULL;
    app->sec_note_status_label = NULL;
    if (app->habits_refresh_idle_id != 0u) {
        g_source_remove(app->habits_refresh_idle_id);
        app->habits_refresh_idle_id = 0u;
    }
    if (app->bases_rebuild_idle_id != 0u) {
        g_source_remove(app->bases_rebuild_idle_id);
        app->bases_rebuild_idle_id = 0u;
    }
    app->flashcards_review_card = NULL;
    app->flashcards_deck_label = NULL;
    app->flashcards_question_label = NULL;
    app->flashcards_answer_label = NULL;
    app->flashcards_open_note_btn = NULL;
    app->flashcards_flip_btn = NULL;
    app->flashcards_rating_box = NULL;
    for (size_t k = 0u; k < 4u; ++k) {
        app->flashcards_rate_btns[k] = NULL;
    }
    app->flashcards_error_label = NULL;
    app->habit_date_entry = NULL;
    app->habits_error_label = NULL;
    app->gym_exercise_entry = NULL;
    app->gym_weight_entry = NULL;
    app->gym_reps_entry = NULL;
    app->gym_sets_entry = NULL;
    app->gym_unit_combo = NULL;
    app->gym_log_set_btn = NULL;
    app->gym_plan_entry = NULL;
    app->gym_plan_exercises_entry = NULL;
    app->gym_start_plan_btn = NULL;
    app->gym_error_label = NULL;
    app->bases_filter_entry = NULL;
    app->bases_sort_combo = NULL;
    app->bases_sort_dir_btn = NULL;
    app->bases_new_row_entry = NULL;
    app->bases_add_row_btn = NULL;
    app->bases_save_btn = NULL;
    app->bases_table_grid = NULL;
    app->bases_error_label = NULL;
    app->bases_yaml_expander = NULL;
    app->bases_yaml_view = NULL;
    app->bases_yaml_buffer = NULL;
    app->bases_yaml_save_btn = NULL;
    app->pdf_prev_btn = NULL;
    app->pdf_page_label = NULL;
    app->pdf_next_btn = NULL;
    app->pdf_zoom_combo = NULL;
    app->pdf_render_btn = NULL;
    app->pdf_status_label = NULL;
    app->pdf_picture = NULL;
    app->pdf_preview_scroll = NULL;
    app->editor_mode_bar = NULL;
    app->editor_outliner_toggle_btn = NULL;
    app->editor_source_toggle_btn = NULL;
    app->editor_outliner_count_lbl = NULL;
    app->editor_outliner_add_btn = NULL;
    app->outliner_error_lbl = NULL;
    app->editor_mode_stack = NULL;
    app->outliner_scroll = NULL;
    app->outliner_list_box = NULL;
    app->canvas_viewport_label = NULL;
    app->canvas_error_label = NULL;
    app->canvas_zoom_in_btn = NULL;
    app->canvas_zoom_out_btn = NULL;
    app->canvas_reset_btn = NULL;
    app->canvas_open_note_btn = NULL;
    app->canvas_save_btn = NULL;
    app->canvas_node_kind_combo = NULL;
    app->canvas_node_label_entry = NULL;
    app->canvas_add_node_btn = NULL;
    app->canvas_delete_node_btn = NULL;
    app->canvas_edge_from_entry = NULL;
    app->canvas_edge_to_entry = NULL;
    app->canvas_edge_label_entry = NULL;
    app->canvas_add_edge_btn = NULL;
    app->canvas_delete_edge_btn = NULL;
    app->graph_viewport_label = NULL;
    app->graph_zoom_in_btn = NULL;
    app->graph_zoom_out_btn = NULL;
    app->graph_reset_btn = NULL;
    app->graph_open_note_btn = NULL;
    app->code_repo_entry = NULL;
    app->code_diff_load_btn = NULL;
    app->code_diff_staged_check = NULL;
    app->code_diff_status_label = NULL;
    app->code_diff_error_label = NULL;
    app->code_diff_files_list = NULL;
    app->code_diff_lines_box = NULL;
    app->code_pty_cwd_entry = NULL;
    app->code_pty_open_btn = NULL;
    app->code_pty_close_btn = NULL;
    app->code_pty_read_btn = NULL;
    app->code_pty_resize_btn = NULL;
    app->code_pty_input_entry = NULL;
    app->code_pty_send_btn = NULL;
    app->code_pty_status_label = NULL;
    app->code_pty_error_label = NULL;
    app->code_pty_output_view = NULL;
    app->code_pty_output_buffer = NULL;
    app->ext_id_entry = NULL;
    app->ext_view_id_entry = NULL;
    app->ext_render_btn = NULL;
    app->ext_viewtree_title_label = NULL;
    app->ext_viewtree_status_label = NULL;
    app->ext_viewtree_error_label = NULL;
    app->ext_viewtree_container = NULL;
    app->draw_text_entry = NULL;
    app->draw_path_entry = NULL;
    app->draw_undo_btn = NULL;
    app->draw_redo_btn = NULL;
    app->draw_delete_btn = NULL;
    app->draw_load_btn = NULL;
    app->draw_export_excalidraw_btn = NULL;
    app->draw_import_excalidraw_btn = NULL;
    for (size_t i = 0u; i < 7u; ++i) {
        app->draw_tool_btns[i] = NULL;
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
    brulion_views_clear_cached_data(app);
    brulion_draw_doc_free(&app->draw_doc);
    (void)brulion_gtk_controller_close(&app->ctrl);
}

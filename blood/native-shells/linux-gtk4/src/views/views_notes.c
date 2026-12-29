/*
 * Brulion Linux GTK4 Shell — Notes & Daily Tracking Views
 * Implements: page, journal, calendar, tasks, flashcards, habits, gym.
 */

#include "brulion_views.h"

#include <inttypes.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int destination_index_of(const char *dest_id) {
    size_t count = 0u;
    const BrulionDestinationSpec *specs = brulion_gtk_destinations(&count);
    for (size_t i = 0u; i < count; ++i) {
        if (strcmp(specs[i].id, dest_id) == 0) {
            return (int)i;
        }
    }
    return -1;
}

GtkWidget *brulion_view_make_scrolled_shell(
    BrulionAppState *app,
    const char *dest_id,
    GtkWidget **out_inner_box
) {
    const BrulionDestinationSpec *spec = brulion_gtk_find_destination(dest_id);
    int idx = destination_index_of(dest_id);

    GtkWidget *scroll = gtk_scrolled_window_new();
    gtk_widget_set_vexpand(scroll, TRUE);
    gtk_widget_set_hexpand(scroll, TRUE);

    GtkWidget *vbox = gtk_box_new(GTK_ORIENTATION_VERTICAL, 12);
    gtk_widget_set_margin_top(vbox, 16);
    gtk_widget_set_margin_bottom(vbox, 16);
    gtk_widget_set_margin_start(vbox, 20);
    gtk_widget_set_margin_end(vbox, 20);

    const char *title = spec != NULL ? brulion_gtk_destination_label(spec, app->ctrl.locale) : dest_id;
    GtkWidget *title_lbl = gtk_label_new(title);
    gtk_widget_add_css_class(title_lbl, "brulion-view-title");
    gtk_label_set_xalign(GTK_LABEL(title_lbl), 0.0f);
    brulion_shell_set_a11y(title_lbl, title, spec != NULL ? brulion_gtk_destination_a11y(spec, app->ctrl.locale) : title);
    gtk_box_append(GTK_BOX(vbox), title_lbl);
    if (idx >= 0) {
        app->dest_title_labels[idx] = GTK_LABEL(title_lbl);
    }

    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(scroll), vbox);
    if (out_inner_box != NULL) {
        *out_inner_box = vbox;
    }
    return scroll;
}

GtkWidget *brulion_view_make_output_card(const char *initial_text, GtkLabel **out_label) {
    GtkWidget *card = gtk_box_new(GTK_ORIENTATION_VERTICAL, 6);
    gtk_widget_add_css_class(card, "brulion-view-card");

    GtkWidget *lbl = gtk_label_new(initial_text != NULL ? initial_text : "");
    gtk_label_set_wrap(GTK_LABEL(lbl), TRUE);
    gtk_label_set_wrap_mode(GTK_LABEL(lbl), PANGO_WRAP_WORD_CHAR);
    gtk_label_set_max_width_chars(GTK_LABEL(lbl), 60);
    gtk_label_set_selectable(GTK_LABEL(lbl), TRUE);
    gtk_label_set_xalign(GTK_LABEL(lbl), 0.0f);
    gtk_widget_add_css_class(lbl, "brulion-mono");
    gtk_box_append(GTK_BOX(card), lbl);
    if (out_label != NULL) {
        *out_label = GTK_LABEL(lbl);
    }
    return card;
}

GtkWidget *brulion_view_make_banner(const char *text, const char *extra_css) {
    GtkWidget *box = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
    gtk_widget_add_css_class(box, "brulion-host-banner");
    if (extra_css != NULL && extra_css[0] != '\0') {
        gtk_widget_add_css_class(box, extra_css);
    }
    GtkWidget *lbl = gtk_label_new(text != NULL ? text : "");
    gtk_label_set_wrap(GTK_LABEL(lbl), TRUE);
    gtk_label_set_wrap_mode(GTK_LABEL(lbl), PANGO_WRAP_WORD_CHAR);
    gtk_label_set_max_width_chars(GTK_LABEL(lbl), 64);
    gtk_label_set_xalign(GTK_LABEL(lbl), 0.0f);
    gtk_box_append(GTK_BOX(box), lbl);
    return box;
}

static void on_editor_preedit_changed(GtkTextView *tv, const char *preedit, gpointer user_data) {
    (void)tv;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL) {
        return;
    }
    app->editor_ime_preedit_active = (preedit != NULL && preedit[0] != '\0');
}

static void on_editor_buffer_changed(GtkTextBuffer *buf, gpointer user_data) {
    (void)buf;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app->suppress_editor_dirty || !app->ctrl.session_open || app->ctrl.active_page_id[0] == '\0') {
        return;
    }
    if (!app->editor_dirty) {
        app->editor_dirty = true;
        BrulionRpcResult hold;
        (void)brulion_gtk_controller_window_hold(
            &app->ctrl,
            "main",
            "unsaved_note",
            app->ctrl.active_page_id,
            &hold
        );
        brulion_rpc_result_free(&hold);
        brulion_shell_update_status_bar(app, "Unsaved");
    }
}

static const char *vim_skip_json_ws(const char *p) {
    while (p != NULL && (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r')) {
        p++;
    }
    return p;
}

static bool vim_is_json_delim(char c) {
    return c == '\0' || c == ',' || c == '}' || c == ']'
        || c == ' ' || c == '\t' || c == '\n' || c == '\r';
}

static int vim_json_hex_nibble(char c) {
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

static const char *vim_find_top_level_value(const char *json, const char *key) {
    if (json == NULL || key == NULL || key[0] == '\0') {
        return NULL;
    }
    size_t key_len = strlen(key);
    int depth = 0;
    const char *p = json;
    while (*p != '\0') {
        char ch = *p;
        if (ch == '{' || ch == '[') {
            depth++;
            p++;
            continue;
        }
        if (ch == '}' || ch == ']') {
            if (depth > 0) {
                depth--;
            }
            p++;
            continue;
        }
        if (ch == '"') {
            p++;
            const char *start = p;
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
                const char *colon = vim_skip_json_ws(p);
                if (*colon == ':') {
                    return vim_skip_json_ws(colon + 1);
                }
            }
            continue;
        }
        p++;
    }
    return NULL;
}

static bool vim_decode_json_string(const char **cursor, GString *out) {
    if (cursor == NULL || *cursor == NULL || out == NULL || **cursor != '"') {
        return false;
    }
    const char *p = *cursor + 1;
    while (*p != '\0' && *p != '"') {
        unsigned char uc = (unsigned char)*p;
        if (uc == '\\') {
            p++;
            if (*p == '\0') {
                return false;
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
                    if (p[1] == '\0' || p[2] == '\0' || p[3] == '\0' || p[4] == '\0') {
                        return false;
                    }
                    int d0 = vim_json_hex_nibble(p[1]);
                    int d1 = vim_json_hex_nibble(p[2]);
                    int d2 = vim_json_hex_nibble(p[3]);
                    int d3 = vim_json_hex_nibble(p[4]);
                    if (d0 < 0 || d1 < 0 || d2 < 0 || d3 < 0) {
                        return false;
                    }
                    gunichar cp = (gunichar)((d0 << 12) | (d1 << 8) | (d2 << 4) | d3);
                    p += 5;
                    if (cp >= 0xD800u && cp <= 0xDBFFu) {
                        if (p[0] == '\\' && p[1] == 'u'
                            && p[2] != '\0' && p[3] != '\0' && p[4] != '\0' && p[5] != '\0') {
                            int l0 = vim_json_hex_nibble(p[2]);
                            int l1 = vim_json_hex_nibble(p[3]);
                            int l2 = vim_json_hex_nibble(p[4]);
                            int l3 = vim_json_hex_nibble(p[5]);
                            if (l0 >= 0 && l1 >= 0 && l2 >= 0 && l3 >= 0) {
                                gunichar low = (gunichar)((l0 << 12) | (l1 << 8) | (l2 << 4) | l3);
                                if (low >= 0xDC00u && low <= 0xDFFFu) {
                                    cp = 0x10000u + (((cp - 0xD800u) << 10) | (low - 0xDC00u));
                                    p += 6;
                                } else {
                                    cp = 0xFFFDu;
                                }
                            } else {
                                cp = 0xFFFDu;
                            }
                        } else {
                            cp = 0xFFFDu;
                        }
                    } else if (cp >= 0xDC00u && cp <= 0xDFFFu) {
                        cp = 0xFFFDu;
                    }
                    if (!g_unichar_validate(cp)) {
                        cp = 0xFFFDu;
                    }
                    g_string_append_unichar(out, cp);
                    break;
                }
                default:
                    return false;
            }
        } else if (uc < 0x20u) {
            return false;
        } else {
            g_string_append_c(out, *p++);
        }
    }
    if (*p != '"') {
        return false;
    }
    *cursor = p + 1;
    return true;
}

static char *vim_extract_lines_text(const char *json, bool *out_found) {
    if (out_found != NULL) {
        *out_found = false;
    }
    const char *p = vim_find_top_level_value(json, "lines");
    if (p == NULL || *p != '[') {
        return NULL;
    }
    if (out_found != NULL) {
        *out_found = true;
    }
    p = vim_skip_json_ws(p + 1);
    GString *out = g_string_new(NULL);
    if (*p == ']') {
        return g_string_free(out, FALSE);
    }
    for (;;) {
        if (!vim_decode_json_string(&p, out)) {
            g_string_free(out, TRUE);
            return NULL;
        }
        p = vim_skip_json_ws(p);
        if (*p == ']') {
            if (!g_utf8_validate(out->str, (gssize)out->len, NULL)) {
                g_string_free(out, TRUE);
                return NULL;
            }
            return g_string_free(out, FALSE);
        }
        if (*p != ',') {
            g_string_free(out, TRUE);
            return NULL;
        }
        p = vim_skip_json_ws(p + 1);
        g_string_append_c(out, '\n');
    }
}

static bool vim_extract_top_level_u64(const char *json, const char *key, uint64_t *out_val) {
    if (out_val == NULL) {
        return false;
    }
    const char *p = vim_find_top_level_value(json, key);
    if (p == NULL || *p < '0' || *p > '9') {
        return false;
    }
    uint64_t val = 0u;
    while (*p >= '0' && *p <= '9') {
        uint64_t digit = (uint64_t)(*p - '0');
        if (val > (UINT64_MAX - digit) / 10u) {
            return false;
        }
        val = val * 10u + digit;
        p++;
    }
    if (!vim_is_json_delim(*p)) {
        return false;
    }
    *out_val = val;
    return true;
}

static bool vim_extract_top_level_bool(const char *json, const char *key, bool *out_val) {
    if (out_val == NULL) {
        return false;
    }
    const char *p = vim_find_top_level_value(json, key);
    if (p == NULL) {
        return false;
    }
    if (strncmp(p, "true", 4u) == 0 && vim_is_json_delim(p[4])) {
        *out_val = true;
        return true;
    }
    if (strncmp(p, "false", 5u) == 0 && vim_is_json_delim(p[5])) {
        *out_val = false;
        return true;
    }
    return false;
}

static void vim_place_cursor_safe(GtkTextBuffer *buf, uint64_t row, uint64_t col) {
    if (buf == NULL) {
        return;
    }
    gint line_count = gtk_text_buffer_get_line_count(buf);
    if (line_count <= 0) {
        return;
    }
    gint target_line = row >= (uint64_t)line_count ? (line_count - 1) : (gint)row;
    GtkTextIter line_start;
    gtk_text_buffer_get_iter_at_line(buf, &line_start, target_line);
    GtkTextIter line_end = line_start;
    if (!gtk_text_iter_ends_line(&line_end)) {
        gtk_text_iter_forward_to_line_end(&line_end);
    }
    gint max_col = gtk_text_iter_get_line_offset(&line_end);
    if (max_col < 0) {
        max_col = 0;
    }
    gint target_col = col > (uint64_t)max_col ? max_col : (gint)col;
    GtkTextIter target;
    gtk_text_buffer_get_iter_at_line_offset(buf, &target, target_line, target_col);
    gtk_text_buffer_place_cursor(buf, &target);
}

static void on_vim_entry_activate(GtkEntry *entry, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || app->editor_buffer == NULL) {
        return;
    }
    const char *keys = gtk_editable_get_text(GTK_EDITABLE(entry));
    if (keys == NULL || keys[0] == '\0') {
        return;
    }

    GtkTextIter start, end;
    gtk_text_buffer_get_bounds(app->editor_buffer, &start, &end);
    char *text = gtk_text_buffer_get_text(app->editor_buffer, &start, &end, FALSE);
    const char *orig_text = text != NULL ? text : "";

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_vim_feed(&app->ctrl, orig_text, keys, &res);

    if (st == BRULION_BLOOD_STATUS_OK && !res.is_rpc_error && res.json != NULL) {
        char buf_mode[32];
        if (brulion_gtk_json_extract_string(res.json, "mode", buf_mode, sizeof(buf_mode))) {
            gtk_label_set_text(app->vim_mode_lbl, buf_mode);
        } else {
            gtk_label_set_text(app->vim_mode_lbl, app->ctrl.vim_mode_label);
        }

        bool has_lines = false;
        char *rebuilt = vim_extract_lines_text(res.json, &has_lines);
        if (has_lines && rebuilt == NULL) {
            gtk_label_set_text(app->vim_output_lbl, "vim.feed: malformed lines payload");
        } else {
            if (has_lines && rebuilt != NULL) {
                bool has_dirty = false;
                bool vim_dirty = false;
                has_dirty = vim_extract_top_level_bool(res.json, "dirty", &vim_dirty);

                size_t orig_len = strlen(orig_text);
                size_t rebuilt_len = strlen(rebuilt);
                bool orig_has_trailing_nl = (orig_len > 0u && orig_text[orig_len - 1u] == '\n');
                if (orig_has_trailing_nl && !(rebuilt_len == 0u && has_dirty && vim_dirty)) {
                    char *with_nl = (char *)g_realloc(rebuilt, rebuilt_len + 2u);
                    with_nl[rebuilt_len] = '\n';
                    with_nl[rebuilt_len + 1u] = '\0';
                    rebuilt = with_nl;
                }

                if (strcmp(rebuilt, orig_text) != 0) {
                    gtk_text_buffer_set_text(app->editor_buffer, rebuilt, -1);
                }

                uint64_t cur_row = 0u;
                uint64_t cur_col = 0u;
                bool has_row = vim_extract_top_level_u64(res.json, "cursor_line", &cur_row);
                bool has_col = vim_extract_top_level_u64(res.json, "cursor_col", &cur_col);
                if (has_row || has_col) {
                    vim_place_cursor_safe(
                        app->editor_buffer,
                        has_row ? cur_row : 0u,
                        has_col ? cur_col : 0u
                    );
                }
            }
            gtk_label_set_text(app->vim_output_lbl, res.json);
        }
        g_free(rebuilt);
    } else if (res.json != NULL) {
        gtk_label_set_text(app->vim_output_lbl, res.json);
    } else {
        gtk_label_set_text(app->vim_output_lbl, "vim.feed failed");
    }

    g_free(text);
    gtk_editable_set_text(GTK_EDITABLE(entry), "");
    brulion_shell_append_log(app, "vim.feed executed");
    brulion_rpc_result_free(&res);
}

static void refresh_journal_view_for_date(BrulionAppState *app, const char *date_override_or_null);

static bool extract_iso_date_from_journal_path(const char *path, char *out_buf, size_t out_cap) {
    if (path == NULL || out_buf == NULL || out_cap < 11u) {
        return false;
    }
    const char *slash = strrchr(path, '/');
    const char *base = slash != NULL ? slash + 1 : path;
    size_t blen = strlen(base);
    if (blen < 13u || strcmp(base + (blen - 3u), ".md") != 0) {
        return false;
    }
    if (blen - 3u != 10u) {
        return false;
    }
    char candidate[16];
    memcpy(candidate, base, 10u);
    candidate[10] = '\0';
    if (!brulion_gtk_is_valid_iso_date(candidate)) {
        return false;
    }
    (void)snprintf(out_buf, out_cap, "%s", candidate);
    return true;
}

static void on_journal_capture_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    const char *text = gtk_editable_get_text(GTK_EDITABLE(app->journal_capture_entry));
    if (text == NULL || text[0] == '\0') {
        return;
    }
    char *esc = brulion_gtk_json_escape(text);
    if (esc == NULL) {
        return;
    }
    char today_iso[16];
    if (!brulion_gtk_controller_today_iso(&app->ctrl, today_iso, sizeof(today_iso))) {
        free(esc);
        return;
    }
    char refresh_date[16];
    (void)snprintf(refresh_date, sizeof(refresh_date), "%s", today_iso);

    size_t cap = strlen(esc) + 64u;
    char *payload = (char *)malloc(cap);
    if (payload != NULL) {
        (void)snprintf(payload, cap, "{\"date\":\"%s\",\"text\":\"%s\"}", today_iso, esc);
        BrulionRpcResult res;
        uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "journal.capture", payload, &res);
        if (st == BRULION_BLOOD_STATUS_OK && !res.is_rpc_error && res.json != NULL
            && app->ctrl.today_iso_override[0] == '\0') {
            char jpath[256];
            char captured_iso[16];
            if (brulion_gtk_json_extract_string(res.json, "journal_path", jpath, sizeof(jpath))
                && extract_iso_date_from_journal_path(jpath, captured_iso, sizeof(captured_iso))) {
                (void)snprintf(refresh_date, sizeof(refresh_date), "%s", captured_iso);
            }
        }
        brulion_rpc_result_free(&res);
        free(payload);
    }
    free(esc);
    gtk_editable_set_text(GTK_EDITABLE(app->journal_capture_entry), "");
    refresh_journal_view_for_date(app, refresh_date);
    brulion_shell_drain_events(app);
    brulion_shell_refresh_tree(app);
}

static void on_journal_capture_activate(GtkEntry *entry, gpointer user_data) {
    (void)entry;
    on_journal_capture_clicked(NULL, user_data);
}

static void on_task_add_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || !app->ctrl.session_open || app->task_add_entry == NULL) {
        return;
    }
    const char *text = gtk_editable_get_text(GTK_EDITABLE(app->task_add_entry));
    if (text == NULL || text[0] == '\0') {
        return;
    }
    char target_page[sizeof(app->ctrl.active_page_id)];
    if (!brulion_gtk_controller_resolve_task_target_page(&app->ctrl, target_page, sizeof(target_page))) {
        if (app->tasks_output != NULL) {
            gtk_label_set_text(app->tasks_output, "Could not resolve target note for new task.");
        }
        return;
    }
    char *esc = brulion_gtk_json_escape(text);
    char *page_esc = brulion_gtk_json_escape(target_page);
    if (esc == NULL || page_esc == NULL) {
        free(esc);
        free(page_esc);
        return;
    }
    size_t pcap = strlen(esc) + strlen(page_esc) + 64u;
    char *payload = (char *)malloc(pcap);
    if (payload == NULL) {
        free(esc);
        free(page_esc);
        return;
    }
    (void)snprintf(payload, pcap, "{\"pageId\":\"%s\",\"text\":\"%s\"}", page_esc, esc);
    free(esc);
    free(page_esc);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "tasks.add", payload, &res);
    free(payload);

    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error) {
        char *err = brulion_view_extract_rpc_error(res.json);
        if (app->tasks_output != NULL) {
            gtk_label_set_text(app->tasks_output, err);
        }
        g_free(err);
        brulion_rpc_result_free(&res);
        brulion_shell_update_host_banner(app);
        return;
    }
    brulion_rpc_result_free(&res);

    gtk_editable_set_text(GTK_EDITABLE(app->task_add_entry), "");
    if (app->ctrl.active_page_id[0] != '\0' && strcmp(target_page, app->ctrl.active_page_id) == 0) {
        brulion_shell_reload_active_page_if_clean(app);
    }
    brulion_views_refresh_notes_dest(app, "tasks");
    brulion_shell_drain_events(app);
    brulion_shell_refresh_tree(app);
}

static void on_task_add_activate(GtkEntry *entry, gpointer user_data) {
    (void)entry;
    on_task_add_clicked(NULL, user_data);
}

static void set_inline_error_label(GtkLabel *lbl, const char *msg) {
    if (lbl == NULL) {
        return;
    }
    if (msg != NULL && msg[0] != '\0') {
        gtk_label_set_text(lbl, msg);
        gtk_widget_set_visible(GTK_WIDGET(lbl), TRUE);
    } else {
        gtk_label_set_text(lbl, "");
        gtk_widget_set_visible(GTK_WIDGET(lbl), FALSE);
    }
}

static bool parse_decimal_positive(const char *raw, double *out_val) {
    if (raw == NULL || out_val == NULL) {
        return false;
    }
    while (*raw == ' ' || *raw == '\t' || *raw == '\n' || *raw == '\r') {
        raw++;
    }
    if (*raw == '\0' || *raw == '-' || *raw == '+') {
        return false;
    }
    char norm[64];
    size_t j = 0u;
    bool seen_sep = false;
    bool seen_digit = false;
    const char *p = raw;
    while (*p != '\0') {
        if (*p >= '0' && *p <= '9') {
            if (j + 1u >= sizeof(norm)) {
                return false;
            }
            norm[j++] = *p++;
            seen_digit = true;
        } else if ((*p == ',' || *p == '.') && !seen_sep) {
            if (j + 1u >= sizeof(norm)) {
                return false;
            }
            norm[j++] = '.';
            seen_sep = true;
            p++;
        } else if (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r') {
            while (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r') {
                p++;
            }
            break;
        } else {
            return false;
        }
    }
    if (!seen_digit || *p != '\0') {
        return false;
    }
    norm[j] = '\0';
    char *endptr = NULL;
    double val = g_ascii_strtod(norm, &endptr);
    if (endptr == norm || (endptr != NULL && *endptr != '\0') || !isfinite(val)) {
        return false;
    }
    if (!(val > 0.0) || val > 1000000.0) {
        return false;
    }
    *out_val = val;
    return true;
}

static bool parse_u64_positive(const char *raw, uint64_t *out_val) {
    if (raw == NULL || out_val == NULL) {
        return false;
    }
    while (*raw == ' ' || *raw == '\t' || *raw == '\n' || *raw == '\r') {
        raw++;
    }
    if (*raw < '0' || *raw > '9') {
        return false;
    }
    uint64_t val = 0u;
    while (*raw >= '0' && *raw <= '9') {
        uint64_t digit = (uint64_t)(*raw - '0');
        if (val > (UINT64_MAX - digit) / 10u) {
            return false;
        }
        val = val * 10u + digit;
        raw++;
    }
    while (*raw == ' ' || *raw == '\t' || *raw == '\n' || *raw == '\r') {
        raw++;
    }
    if (*raw != '\0' || val == 0u || val > 100000u) {
        return false;
    }
    *out_val = val;
    return true;
}

static bool iso_date_minus_days(const char *base_iso, int days_back, char out_iso[16]) {
    int y = 0, m = 0, d = 0;
    if (!brulion_gtk_parse_iso_date(base_iso, &y, &m, &d)) {
        return false;
    }
    if (!g_date_valid_dmy((GDateDay)d, (GDateMonth)m, (GDateYear)y)) {
        return false;
    }
    GDate date;
    g_date_clear(&date, 1);
    g_date_set_dmy(&date, (GDateDay)d, (GDateMonth)m, (GDateYear)y);
    if (days_back > 0) {
        g_date_subtract_days(&date, (guint)days_back);
    } else if (days_back < 0) {
        g_date_add_days(&date, (guint)(-days_back));
    }
    if (!g_date_valid(&date)) {
        return false;
    }
    (void)snprintf(
        out_iso,
        16u,
        "%04d-%02d-%02d",
        (int)g_date_get_year(&date),
        (int)g_date_get_month(&date),
        (int)g_date_get_day(&date)
    );
    return true;
}

static bool journal_content_has_checked_habit(const char *content, const char *habit_name) {
    if (content == NULL || habit_name == NULL || habit_name[0] == '\0') {
        return false;
    }
    char *needle_cf = g_utf8_casefold(habit_name, -1);
    if (needle_cf == NULL) {
        return false;
    }
    bool found = false;
    char **lines = g_strsplit(content, "\n", -1);
    if (lines != NULL) {
        for (size_t i = 0u; lines[i] != NULL; ++i) {
            const char *line = lines[i];
            if (strstr(line, "- [x]") == NULL && strstr(line, "- [X]") == NULL) {
                continue;
            }
            char *line_cf = g_utf8_casefold(line, -1);
            if (line_cf != NULL && strstr(line_cf, needle_cf) != NULL) {
                found = true;
                g_free(line_cf);
                break;
            }
            g_free(line_cf);
        }
        g_strfreev(lines);
    }
    g_free(needle_cf);
    return found;
}

static void update_flashcard_review_card(BrulionAppState *app) {
    if (app == NULL || app->flashcards_review_card == NULL) {
        return;
    }
    const char *loc = app->ctrl.locale;
    if (app->flashcard_count == 0u || app->flashcard_active_idx >= app->flashcard_count) {
        gtk_widget_set_visible(app->flashcards_review_card, FALSE);
        if (app->flashcards_answer_label != NULL) {
            gtk_label_set_text(app->flashcards_answer_label, "");
            gtk_widget_set_visible(GTK_WIDGET(app->flashcards_answer_label), FALSE);
        }
        if (app->flashcards_rating_box != NULL) {
            gtk_widget_set_visible(app->flashcards_rating_box, FALSE);
        }
        return;
    }

    const BrulionFlashcardItem *card = &app->flashcard_items[app->flashcard_active_idx];
    gtk_widget_set_visible(app->flashcards_review_card, TRUE);

    if (app->flashcards_deck_label != NULL) {
        char *meta = (card->deck != NULL && card->deck[0] != '\0' && card->path != NULL && card->path[0] != '\0')
            ? g_strdup_printf("%s · %s (%zu/%zu)", card->deck, card->path, app->flashcard_active_idx + 1u, app->flashcard_count)
            : g_strdup_printf("%s (%zu/%zu)", (card->path != NULL && card->path[0] != '\0') ? card->path : card->deck, app->flashcard_active_idx + 1u, app->flashcard_count);
        gtk_label_set_text(app->flashcards_deck_label, meta);
        g_free(meta);
    }
    if (app->flashcards_open_note_btn != NULL) {
        bool has_path = (card->path != NULL && card->path[0] != '\0');
        gtk_widget_set_visible(GTK_WIDGET(app->flashcards_open_note_btn), has_path);
        if (has_path) {
            g_object_set_data_full(G_OBJECT(app->flashcards_open_note_btn), "brulion-page-id", g_strdup(card->path), g_free);
            brulion_shell_set_a11y(
                GTK_WIDGET(app->flashcards_open_note_btn),
                brulion_gtk_ui_text(loc, "Open source note", "Otwórz notatkę źródłową", "Quellnotiz öffnen"),
                card->path
            );
        }
    }
    if (app->flashcards_question_label != NULL) {
        gtk_label_set_text(app->flashcards_question_label, card->question != NULL ? card->question : "");
    }
    if (app->flashcards_answer_label != NULL) {
        const char *ans = (card->answer != NULL && card->answer[0] != '\0')
            ? card->answer
            : brulion_gtk_ui_text(loc, "(empty answer)", "(pusta odpowiedź)", "(leere Antwort)");
        gtk_label_set_text(app->flashcards_answer_label, ans);
        gtk_widget_set_visible(GTK_WIDGET(app->flashcards_answer_label), app->flashcard_revealed ? TRUE : FALSE);
    }
    if (app->flashcards_flip_btn != NULL) {
        const char *lbl = app->flashcard_revealed
            ? brulion_gtk_ui_text(loc, "Hide answer", "Ukryj odpowiedź", "Antwort verbergen")
            : brulion_gtk_ui_text(loc, "Show answer", "Pokaż odpowiedź", "Antwort zeigen");
        gtk_button_set_label(app->flashcards_flip_btn, lbl);
        brulion_shell_set_a11y(
            GTK_WIDGET(app->flashcards_flip_btn),
            lbl,
            brulion_gtk_ui_text(
                loc,
                "Flip the active flashcard to reveal or hide its answer",
                "Odwróć aktywną fiszkę, aby pokazać lub ukryć odpowiedź",
                "Aktive Lernkarte umdrehen, um die Antwort zu zeigen oder zu verbergen"
            )
        );
        brulion_shell_set_a11y_pressed(GTK_WIDGET(app->flashcards_flip_btn), app->flashcard_revealed);
    }
    if (app->flashcards_rating_box != NULL) {
        gtk_widget_set_visible(app->flashcards_rating_box, app->flashcard_revealed ? TRUE : FALSE);
    }
}

void brulion_views_clear_flashcards_cache(BrulionAppState *app) {
    if (app == NULL) {
        return;
    }
    for (size_t i = 0u; i < app->flashcard_count; ++i) {
        g_free(app->flashcard_items[i].id);
        g_free(app->flashcard_items[i].question);
        g_free(app->flashcard_items[i].answer);
        g_free(app->flashcard_items[i].deck);
        g_free(app->flashcard_items[i].path);
    }
    free(app->flashcard_items);
    app->flashcard_items = NULL;
    app->flashcard_count = 0u;
    app->flashcard_active_idx = 0u;
    app->flashcard_revealed = false;
    set_inline_error_label(app->flashcards_error_label, NULL);
    update_flashcard_review_card(app);
}

static void on_flashcard_flip_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || app->flashcard_count == 0u) {
        return;
    }
    app->flashcard_revealed = !app->flashcard_revealed;
    update_flashcard_review_card(app);
}

static void on_flashcard_rate_clicked(GtkButton *btn, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || !app->ctrl.session_open || app->flashcard_count == 0u
        || app->flashcard_active_idx >= app->flashcard_count) {
        return;
    }
    const char *grade = (const char *)g_object_get_data(G_OBJECT(btn), "brulion-fsrs-grade");
    if (grade == NULL || grade[0] == '\0') {
        return;
    }
    const BrulionFlashcardItem *card = &app->flashcard_items[app->flashcard_active_idx];
    if (card->id == NULL || card->id[0] == '\0') {
        set_inline_error_label(
            app->flashcards_error_label,
            brulion_gtk_ui_text(
                app->ctrl.locale,
                "Active flashcard has no ID; cannot submit review.",
                "Aktywna fiszka nie ma identyfikatora; nie można zapisać oceny.",
                "Die aktive Lernkarte hat keine ID; Bewertung kann nicht gespeichert werden."
            )
        );
        return;
    }

    char *esc_id = brulion_gtk_json_escape(card->id);
    char *esc_grade = brulion_gtk_json_escape(grade);
    if (esc_id == NULL || esc_grade == NULL) {
        free(esc_id);
        free(esc_grade);
        return;
    }
    size_t pcap = strlen(esc_id) + strlen(esc_grade) + 64u;
    char *payload = (char *)malloc(pcap);
    if (payload == NULL) {
        free(esc_id);
        free(esc_grade);
        return;
    }
    (void)snprintf(payload, pcap, "{\"cardId\":\"%s\",\"grade\":\"%s\"}", esc_id, esc_grade);
    free(esc_id);
    free(esc_grade);

    char source_path[512];
    (void)snprintf(source_path, sizeof(source_path), "%s", card->path != NULL ? card->path : "");

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "flashcards.review", payload, &res);
    free(payload);

    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error) {
        char *err = brulion_view_extract_rpc_error(res.json);
        set_inline_error_label(app->flashcards_error_label, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        brulion_shell_update_host_banner(app);
        return;
    }
    brulion_rpc_result_free(&res);

    set_inline_error_label(app->flashcards_error_label, NULL);
    app->flashcard_revealed = false;
    brulion_shell_drain_events(app);
    if (source_path[0] != '\0' && strcmp(source_path, app->ctrl.active_page_id) == 0) {
        brulion_shell_reload_active_page_if_clean(app);
    }
    brulion_views_refresh_notes_dest(app, "flashcards");
    brulion_shell_announce(
        app,
        brulion_gtk_ui_text(
            app->ctrl.locale,
            "Flashcard rating saved",
            "Ocena fiszki została zapisana",
            "Lernkartenbewertung gespeichert"
        ),
        false
    );
}

static void on_flashcard_row_activated(GtkListBox *box, GtkListBoxRow *row, gpointer user_data) {
    (void)box;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || row == NULL || app->flashcard_count == 0u) {
        return;
    }
    gpointer idx_ptr = g_object_get_data(G_OBJECT(row), "brulion-flashcard-idx");
    if (idx_ptr != NULL) {
        size_t idx = (size_t)GPOINTER_TO_SIZE(idx_ptr) - 1u;
        if (idx < app->flashcard_count) {
            app->flashcard_active_idx = idx;
            app->flashcard_revealed = false;
            set_inline_error_label(app->flashcards_error_label, NULL);
            update_flashcard_review_card(app);
            return;
        }
    }
    brulion_view_on_page_row_activated(box, row, user_data);
}

typedef struct BrulionHabitToggleRef {
    char *name;
    char date_iso[16];
} BrulionHabitToggleRef;

static void habit_toggle_ref_free(gpointer data) {
    BrulionHabitToggleRef *ref = (BrulionHabitToggleRef *)data;
    if (ref != NULL) {
        g_free(ref->name);
        g_free(ref);
    }
}

static gboolean habits_refresh_idle_cb(gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL) {
        return G_SOURCE_REMOVE;
    }
    app->habits_refresh_idle_id = 0u;
    if (app->ctrl.session_open && app->habits_list != NULL && !app->app_locked) {
        brulion_views_refresh_notes_dest(app, "habits");
        brulion_shell_refresh_tree(app);
    }
    return G_SOURCE_REMOVE;
}

static void submit_habit_toggle(BrulionAppState *app, const char *name, const char *date_iso, GtkWidget *revert_widget, bool revert_active) {
    if (app == NULL || !app->ctrl.session_open || name == NULL || name[0] == '\0') {
        return;
    }
    const char *loc = app->ctrl.locale;
    char effective_date[16];
    if (date_iso != NULL && brulion_gtk_is_valid_iso_date(date_iso)) {
        (void)snprintf(effective_date, sizeof(effective_date), "%s", date_iso);
    } else if (!brulion_gtk_controller_today_iso(&app->ctrl, effective_date, sizeof(effective_date))) {
        set_inline_error_label(
            app->habits_error_label,
            brulion_gtk_ui_text(loc, "Invalid date (expected YYYY-MM-DD).", "Nieprawidłowa data (wymagany format RRRR-MM-DD).", "Ungültiges Datum (JJJJ-MM-TT erwartet).")
        );
        return;
    }

    char *esc = brulion_gtk_json_escape(name);
    if (esc == NULL) {
        return;
    }
    size_t cap = strlen(esc) + 64u;
    char *payload = (char *)malloc(cap);
    if (payload == NULL) {
        free(esc);
        return;
    }
    (void)snprintf(payload, cap, "{\"name\":\"%s\",\"date\":\"%s\"}", esc, effective_date);
    free(esc);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "habits.toggle", payload, &res);
    free(payload);

    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error) {
        char *err = brulion_view_extract_rpc_error(res.json);
        set_inline_error_label(app->habits_error_label, err);
        g_free(err);
        if (revert_widget != NULL) {
            app->suppress_habit_toggle = true;
            if (GTK_IS_CHECK_BUTTON(revert_widget)) {
                gtk_check_button_set_active(GTK_CHECK_BUTTON(revert_widget), revert_active ? TRUE : FALSE);
            } else if (GTK_IS_TOGGLE_BUTTON(revert_widget)) {
                gtk_toggle_button_set_active(GTK_TOGGLE_BUTTON(revert_widget), revert_active ? TRUE : FALSE);
            }
            app->suppress_habit_toggle = false;
        }
        brulion_rpc_result_free(&res);
        brulion_shell_update_host_banner(app);
        return;
    }
    char saved_path[512];
    saved_path[0] = '\0';
    if (res.json != NULL) {
        (void)brulion_gtk_json_extract_string(res.json, "path", saved_path, sizeof(saved_path));
    }
    brulion_rpc_result_free(&res);

    set_inline_error_label(app->habits_error_label, NULL);
    brulion_shell_drain_events(app);
    if (saved_path[0] != '\0' && strcmp(saved_path, app->ctrl.active_page_id) == 0) {
        brulion_shell_reload_active_page_if_clean(app);
    }
    if (app->habits_refresh_idle_id == 0u) {
        app->habits_refresh_idle_id = g_idle_add(habits_refresh_idle_cb, app);
    }
    brulion_shell_announce(
        app,
        brulion_gtk_ui_text(loc, "Habit updated", "Nawyk zaktualizowany", "Gewohnheit aktualisiert"),
        false
    );
}

static void on_habit_check_toggled(GtkCheckButton *cb, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || app->suppress_habit_toggle || !app->ctrl.session_open) {
        return;
    }
    const BrulionHabitToggleRef *ref = (const BrulionHabitToggleRef *)g_object_get_data(G_OBJECT(cb), "brulion-habit-ref");
    if (ref == NULL || ref->name == NULL) {
        return;
    }
    bool prev = !gtk_check_button_get_active(cb);
    submit_habit_toggle(app, ref->name, ref->date_iso, GTK_WIDGET(cb), prev);
}

static void on_habit_day_toggled(GtkToggleButton *tb, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || app->suppress_habit_toggle || !app->ctrl.session_open) {
        return;
    }
    const BrulionHabitToggleRef *ref = (const BrulionHabitToggleRef *)g_object_get_data(G_OBJECT(tb), "brulion-habit-ref");
    if (ref == NULL || ref->name == NULL) {
        return;
    }
    bool prev = !gtk_toggle_button_get_active(tb);
    submit_habit_toggle(app, ref->name, ref->date_iso, GTK_WIDGET(tb), prev);
}

static void on_habit_date_activate(GtkEntry *entry, gpointer user_data) {
    (void)entry;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app != NULL) {
        brulion_views_refresh_notes_dest(app, "habits");
    }
}

static void on_habit_add_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || !app->ctrl.session_open || app->habit_add_entry == NULL) {
        return;
    }
    const char *name = gtk_editable_get_text(GTK_EDITABLE(app->habit_add_entry));
    if (name == NULL || name[0] == '\0') {
        return;
    }
    char *esc = brulion_gtk_json_escape(name);
    if (esc == NULL) {
        return;
    }
    size_t cap = strlen(esc) + 64u;
    char *payload = (char *)malloc(cap);
    if (payload == NULL) {
        free(esc);
        return;
    }
    (void)snprintf(payload, cap, "{\"name\":\"%s\",\"schedule\":\"daily\"}", esc);
    free(esc);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "habits.create", payload, &res);
    free(payload);

    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error) {
        char *err = brulion_view_extract_rpc_error(res.json);
        set_inline_error_label(app->habits_error_label, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        brulion_shell_update_host_banner(app);
        return;
    }
    brulion_rpc_result_free(&res);

    set_inline_error_label(app->habits_error_label, NULL);
    gtk_editable_set_text(GTK_EDITABLE(app->habit_add_entry), "");
    brulion_views_refresh_notes_dest(app, "habits");
    brulion_shell_drain_events(app);
}

static void on_habit_add_activate(GtkEntry *entry, gpointer user_data) {
    (void)entry;
    on_habit_add_clicked(NULL, user_data);
}

static void on_gym_log_set_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || !app->ctrl.session_open) {
        return;
    }
    const char *loc = app->ctrl.locale;
    const char *exercise_raw = app->gym_exercise_entry != NULL
        ? gtk_editable_get_text(GTK_EDITABLE(app->gym_exercise_entry))
        : "";
    char *exercise = g_strdup(exercise_raw != NULL ? exercise_raw : "");
    g_strstrip(exercise);
    if (exercise[0] == '\0') {
        g_free(exercise);
        set_inline_error_label(
            app->gym_error_label,
            brulion_gtk_ui_text(
                loc,
                "Enter an exercise name before logging a set.",
                "Wpisz nazwę ćwiczenia przed zapisaniem serii.",
                "Gib vor dem Speichern eines Satzes einen Übungsnamen ein."
            )
        );
        return;
    }

    const char *weight_raw = app->gym_weight_entry != NULL
        ? gtk_editable_get_text(GTK_EDITABLE(app->gym_weight_entry))
        : "";
    double weight_input = 0.0;
    if (!parse_decimal_positive(weight_raw, &weight_input)) {
        g_free(exercise);
        set_inline_error_label(
            app->gym_error_label,
            brulion_gtk_ui_text(
                loc,
                "Enter a valid positive weight (comma or dot decimal, e.g. 82,5).",
                "Wpisz poprawny dodatni ciężar (przecinek lub kropka, np. 82,5).",
                "Gib ein gültiges positives Gewicht ein (Komma oder Punkt, z. B. 82,5)."
            )
        );
        return;
    }

    const char *reps_raw = app->gym_reps_entry != NULL
        ? gtk_editable_get_text(GTK_EDITABLE(app->gym_reps_entry))
        : "8";
    uint64_t reps = 0u;
    if (!parse_u64_positive(reps_raw, &reps)) {
        g_free(exercise);
        set_inline_error_label(
            app->gym_error_label,
            brulion_gtk_ui_text(
                loc,
                "Reps must be a positive whole number.",
                "Liczba powtórzeń musi być dodatnią liczbą całkowitą.",
                "Wiederholungen müssen eine positive ganze Zahl sein."
            )
        );
        return;
    }

    const char *sets_raw = app->gym_sets_entry != NULL
        ? gtk_editable_get_text(GTK_EDITABLE(app->gym_sets_entry))
        : "1";
    uint64_t sets = 0u;
    if (!parse_u64_positive(sets_raw, &sets)) {
        g_free(exercise);
        set_inline_error_label(
            app->gym_error_label,
            brulion_gtk_ui_text(
                loc,
                "Sets must be a positive whole number.",
                "Liczba serii musi być dodatnią liczbą całkowitą.",
                "Sätze müssen eine positive ganze Zahl sein."
            )
        );
        return;
    }

    guint unit_idx = app->gym_unit_combo != NULL
        ? gtk_drop_down_get_selected(app->gym_unit_combo)
        : 0u;
    double weight_kg = (unit_idx == 1u) ? (weight_input * 0.45359237) : weight_input;

    char weight_buf[48];
    g_ascii_formatd(weight_buf, (int)sizeof(weight_buf), "%.2f", weight_kg);

    char today_iso[16];
    char *esc_ex = brulion_gtk_json_escape(exercise);
    g_free(exercise);
    if (esc_ex == NULL) {
        return;
    }

    size_t cap = strlen(esc_ex) + 160u;
    char *payload = (char *)malloc(cap);
    if (payload == NULL) {
        free(esc_ex);
        return;
    }
    if (brulion_gtk_controller_today_iso(&app->ctrl, today_iso, sizeof(today_iso))) {
        (void)snprintf(
            payload,
            cap,
            "{\"exercise\":\"%s\",\"weightKg\":%s,\"reps\":%" PRIu64 ",\"sets\":%" PRIu64 ",\"date\":\"%s\"}",
            esc_ex,
            weight_buf,
            reps,
            sets,
            today_iso
        );
    } else {
        (void)snprintf(
            payload,
            cap,
            "{\"exercise\":\"%s\",\"weightKg\":%s,\"reps\":%" PRIu64 ",\"sets\":%" PRIu64 "}",
            esc_ex,
            weight_buf,
            reps,
            sets
        );
    }
    free(esc_ex);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "gym.logSet", payload, &res);
    free(payload);

    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error) {
        char *err = brulion_view_extract_rpc_error(res.json);
        set_inline_error_label(app->gym_error_label, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        brulion_shell_update_host_banner(app);
        return;
    }
    char saved_path[512];
    saved_path[0] = '\0';
    if (res.json != NULL) {
        (void)brulion_gtk_json_extract_string(res.json, "path", saved_path, sizeof(saved_path));
    }
    brulion_rpc_result_free(&res);

    set_inline_error_label(app->gym_error_label, NULL);
    brulion_shell_drain_events(app);
    if (saved_path[0] != '\0' && strcmp(saved_path, app->ctrl.active_page_id) == 0) {
        brulion_shell_reload_active_page_if_clean(app);
    }
    brulion_views_refresh_notes_dest(app, "gym");
    brulion_shell_refresh_tree(app);
    brulion_shell_announce(
        app,
        brulion_gtk_ui_text(loc, "Workout set logged", "Seria treningowa zapisana", "Trainingssatz gespeichert"),
        false
    );
}

static void on_gym_start_plan_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || !app->ctrl.session_open) {
        return;
    }
    const char *loc = app->ctrl.locale;
    const char *plan_raw = app->gym_plan_entry != NULL
        ? gtk_editable_get_text(GTK_EDITABLE(app->gym_plan_entry))
        : "";
    char *plan = g_strdup(plan_raw != NULL ? plan_raw : "");
    g_strstrip(plan);
    if (plan[0] == '\0') {
        g_free(plan);
        plan = g_strdup("FBW A");
    }

    char *esc_plan = brulion_gtk_json_escape(plan);
    g_free(plan);
    if (esc_plan == NULL) {
        return;
    }

    GString *payload = g_string_new(NULL);
    g_string_append_printf(payload, "{\"plan\":\"%s\"", esc_plan);
    free(esc_plan);

    const char *ex_list_raw = app->gym_plan_exercises_entry != NULL
        ? gtk_editable_get_text(GTK_EDITABLE(app->gym_plan_exercises_entry))
        : "";
    if (ex_list_raw != NULL && ex_list_raw[0] != '\0') {
        char **parts = g_strsplit(ex_list_raw, ",", -1);
        if (parts != NULL) {
            bool any = false;
            for (size_t i = 0u; parts[i] != NULL; ++i) {
                g_strstrip(parts[i]);
                if (parts[i][0] == '\0') {
                    continue;
                }
                char *esc_ex = brulion_gtk_json_escape(parts[i]);
                if (esc_ex == NULL) {
                    continue;
                }
                if (!any) {
                    g_string_append(payload, ",\"exercises\":[");
                    any = true;
                } else {
                    g_string_append_c(payload, ',');
                }
                g_string_append_printf(payload, "\"%s\"", esc_ex);
                free(esc_ex);
            }
            if (any) {
                g_string_append_c(payload, ']');
            }
            g_strfreev(parts);
        }
    }

    char today_iso[16];
    if (brulion_gtk_controller_today_iso(&app->ctrl, today_iso, sizeof(today_iso))) {
        g_string_append_printf(payload, ",\"date\":\"%s\"", today_iso);
    }
    g_string_append_c(payload, '}');

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "gym.startPlan", payload->str, &res);
    g_string_free(payload, TRUE);

    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error) {
        char *err = brulion_view_extract_rpc_error(res.json);
        set_inline_error_label(app->gym_error_label, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        brulion_shell_update_host_banner(app);
        return;
    }
    char saved_path[512];
    saved_path[0] = '\0';
    if (res.json != NULL) {
        (void)brulion_gtk_json_extract_string(res.json, "path", saved_path, sizeof(saved_path));
    }
    brulion_rpc_result_free(&res);

    set_inline_error_label(app->gym_error_label, NULL);
    brulion_shell_drain_events(app);
    if (saved_path[0] != '\0' && strcmp(saved_path, app->ctrl.active_page_id) == 0) {
        brulion_shell_reload_active_page_if_clean(app);
    }
    brulion_views_refresh_notes_dest(app, "gym");
    brulion_shell_refresh_tree(app);
    brulion_shell_announce(
        app,
        brulion_gtk_ui_text(loc, "Workout plan started", "Plan treningowy rozpoczęty", "Trainingsplan gestartet"),
        false
    );
}

static void update_calendar_selection_from_widget(BrulionAppState *app, GtkCalendar *cal) {
    if (app == NULL || cal == NULL) {
        return;
    }
    GDateTime *dt = gtk_calendar_get_date(cal);
    if (dt != NULL) {
        app->calendar_selected_year = g_date_time_get_year(dt);
        app->calendar_selected_month = g_date_time_get_month(dt);
        app->calendar_selected_day = g_date_time_get_day_of_month(dt);
        app->calendar_has_selection = true;
        g_date_time_unref(dt);
    }
}

static void on_calendar_day_selected(GtkCalendar *cal, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    update_calendar_selection_from_widget(app, cal);
    brulion_views_refresh_notes_dest(app, "calendar");
}

static void on_refresh_dest_clicked(GtkButton *btn, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    const char *dest_id = (const char *)g_object_get_data(G_OBJECT(btn), "brulion-refresh-dest");
    if (dest_id != NULL) {
        brulion_views_refresh_notes_dest(app, dest_id);
    }
}

static void build_page_editor_view(BrulionAppState *app) {
    GtkWidget *page_vbox = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
    gtk_widget_set_vexpand(page_vbox, TRUE);
    gtk_widget_set_hexpand(page_vbox, TRUE);

    app->editor_view = GTK_TEXT_VIEW(gtk_text_view_new());
    gtk_widget_add_css_class(GTK_WIDGET(app->editor_view), "brulion-editor");
    gtk_text_view_set_wrap_mode(app->editor_view, GTK_WRAP_WORD_CHAR);
    brulion_shell_configure_editable_ime(
        GTK_WIDGET(app->editor_view),
        GTK_INPUT_PURPOSE_FREE_FORM,
        (GtkInputHints)(GTK_INPUT_HINT_SPELLCHECK | GTK_INPUT_HINT_WORD_COMPLETION)
    );
    brulion_shell_set_a11y(
        GTK_WIDGET(app->editor_view),
        "Markdown note editor",
        "Primary UTF-8 Markdown editor backed by Blood page.read and page.write RPCs"
    );
    g_signal_connect(app->editor_view, "preedit-changed", G_CALLBACK(on_editor_preedit_changed), app);
    app->editor_buffer = gtk_text_view_get_buffer(app->editor_view);
    g_signal_connect(app->editor_buffer, "changed", G_CALLBACK(on_editor_buffer_changed), app);

    GtkWidget *scroll = gtk_scrolled_window_new();
    gtk_widget_set_vexpand(scroll, TRUE);
    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(scroll), GTK_WIDGET(app->editor_view));
    gtk_box_append(GTK_BOX(page_vbox), scroll);

    /* Vim command bar (hidden unless Vim mode enabled) */
    app->vim_bar = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
    gtk_widget_add_css_class(app->vim_bar, "brulion-vim-bar");
    app->vim_mode_lbl = GTK_LABEL(gtk_label_new("NORMAL"));
    gtk_widget_add_css_class(GTK_WIDGET(app->vim_mode_lbl), "brulion-agent-badge");
    gtk_box_append(GTK_BOX(app->vim_bar), GTK_WIDGET(app->vim_mode_lbl));

    app->vim_entry = GTK_ENTRY(gtk_entry_new());
    gtk_entry_set_placeholder_text(app->vim_entry, "Vim keys (e.g. j, dd, i, :w) -> vim.feed");
    gtk_widget_set_hexpand(GTK_WIDGET(app->vim_entry), TRUE);
    brulion_shell_configure_editable_ime(
        GTK_WIDGET(app->vim_entry),
        GTK_INPUT_PURPOSE_FREE_FORM,
        (GtkInputHints)(GTK_INPUT_HINT_NO_SPELLCHECK | GTK_INPUT_HINT_NO_EMOJI)
    );
    brulion_shell_set_a11y(GTK_WIDGET(app->vim_entry), "Vim key sequence input", "Feeds keys directly to Blood vim.feed RPC");
    g_signal_connect(app->vim_entry, "activate", G_CALLBACK(on_vim_entry_activate), app);
    gtk_box_append(GTK_BOX(app->vim_bar), GTK_WIDGET(app->vim_entry));

    app->vim_output_lbl = GTK_LABEL(gtk_label_new("vim.feed ready"));
    gtk_label_set_ellipsize(app->vim_output_lbl, PANGO_ELLIPSIZE_END);
    gtk_label_set_max_width_chars(app->vim_output_lbl, 42);
    brulion_shell_set_a11y_described_by(GTK_WIDGET(app->vim_entry), GTK_WIDGET(app->vim_output_lbl));
    gtk_box_append(GTK_BOX(app->vim_bar), GTK_WIDGET(app->vim_output_lbl));
    gtk_widget_set_visible(app->vim_bar, FALSE);
    gtk_box_append(GTK_BOX(page_vbox), app->vim_bar);

    gtk_stack_add_named(app->view_stack, page_vbox, "page");
}

static void on_open_page_btn_clicked(GtkButton *btn, gpointer user_data);

void brulion_views_build_notes(BrulionAppState *app) {
    /* 1. page */
    build_page_editor_view(app);

    /* 2. journal */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "journal", &box);
        GtkWidget *row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
        app->journal_capture_entry = GTK_ENTRY(gtk_entry_new());
        gtk_entry_set_placeholder_text(app->journal_capture_entry, "Quick capture to today's journal…");
        gtk_widget_set_hexpand(GTK_WIDGET(app->journal_capture_entry), TRUE);
        brulion_shell_configure_editable_ime(
            GTK_WIDGET(app->journal_capture_entry),
            GTK_INPUT_PURPOSE_FREE_FORM,
            (GtkInputHints)(GTK_INPUT_HINT_SPELLCHECK | GTK_INPUT_HINT_WORD_COMPLETION)
        );
        brulion_shell_set_a11y(GTK_WIDGET(app->journal_capture_entry), "Journal quick capture", "Appends an entry via journal.capture RPC");
        g_signal_connect(app->journal_capture_entry, "activate", G_CALLBACK(on_journal_capture_activate), app);
        GtkWidget *cap_btn = gtk_button_new_with_label("Capture");
        app->journal_capture_btn = GTK_BUTTON(cap_btn);
        gtk_widget_add_css_class(cap_btn, "brulion-accent-button");
        brulion_shell_set_a11y(cap_btn, "Capture to journal", "Appends the quick capture text to today's journal");
        g_signal_connect(cap_btn, "clicked", G_CALLBACK(on_journal_capture_clicked), app);
        gtk_box_append(GTK_BOX(row), GTK_WIDGET(app->journal_capture_entry));
        gtk_box_append(GTK_BOX(row), cap_btn);
        gtk_box_append(GTK_BOX(box), row);
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading journal…", &app->journal_output));
        brulion_shell_set_a11y_described_by(GTK_WIDGET(app->journal_capture_entry), GTK_WIDGET(app->journal_output));
        app->journal_entries_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 6);
        gtk_widget_add_css_class(app->journal_entries_box, "brulion-view-card");
        gtk_box_append(GTK_BOX(box), app->journal_entries_box);
        gtk_stack_add_named(app->view_stack, scroll, "journal");
    }

    /* 3. calendar */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "calendar", &box);
        app->calendar_widget = GTK_CALENDAR(gtk_calendar_new());
        brulion_shell_set_a11y(GTK_WIDGET(app->calendar_widget), "Calendar picker", "Select date to query calendar.range");
        g_signal_connect(app->calendar_widget, "day-selected", G_CALLBACK(on_calendar_day_selected), app);
        g_signal_connect(app->calendar_widget, "next-month", G_CALLBACK(on_calendar_day_selected), app);
        g_signal_connect(app->calendar_widget, "prev-month", G_CALLBACK(on_calendar_day_selected), app);
        g_signal_connect(app->calendar_widget, "next-year", G_CALLBACK(on_calendar_day_selected), app);
        g_signal_connect(app->calendar_widget, "prev-year", G_CALLBACK(on_calendar_day_selected), app);
        gtk_box_append(GTK_BOX(box), GTK_WIDGET(app->calendar_widget));
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading calendar items…", &app->calendar_output));
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->calendar_list, "Calendar items", "Lists journal pages, tasks, and reminders in range"));
        brulion_shell_set_a11y_described_by(GTK_WIDGET(app->calendar_widget), GTK_WIDGET(app->calendar_output));
        brulion_shell_set_a11y_controls(GTK_WIDGET(app->calendar_widget), GTK_WIDGET(app->calendar_list));
        g_signal_connect(app->calendar_list, "row-activated", G_CALLBACK(brulion_view_on_page_row_activated), app);
        gtk_stack_add_named(app->view_stack, scroll, "calendar");
    }

    /* 4. tasks */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "tasks", &box);
        GtkWidget *row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
        app->task_add_entry = GTK_ENTRY(gtk_entry_new());
        gtk_entry_set_placeholder_text(app->task_add_entry, "New task…");
        gtk_widget_set_hexpand(GTK_WIDGET(app->task_add_entry), TRUE);
        brulion_shell_configure_editable_ime(
            GTK_WIDGET(app->task_add_entry),
            GTK_INPUT_PURPOSE_FREE_FORM,
            (GtkInputHints)(GTK_INPUT_HINT_SPELLCHECK | GTK_INPUT_HINT_WORD_COMPLETION)
        );
        brulion_shell_set_a11y(GTK_WIDGET(app->task_add_entry), "New task text", "Adds a task via tasks.add RPC");
        g_signal_connect(app->task_add_entry, "activate", G_CALLBACK(on_task_add_activate), app);
        GtkWidget *add_btn = gtk_button_new_with_label("Add task");
        app->task_add_btn = GTK_BUTTON(add_btn);
        gtk_widget_add_css_class(add_btn, "brulion-accent-button");
        brulion_shell_set_a11y(add_btn, "Add task", "Creates a new task in the active note or today's journal");
        g_signal_connect(add_btn, "clicked", G_CALLBACK(on_task_add_clicked), app);
        gtk_box_append(GTK_BOX(row), GTK_WIDGET(app->task_add_entry));
        gtk_box_append(GTK_BOX(row), add_btn);
        gtk_box_append(GTK_BOX(box), row);
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading tasks…", &app->tasks_output));
        brulion_shell_set_a11y_described_by(GTK_WIDGET(app->task_add_entry), GTK_WIDGET(app->tasks_output));
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->tasks_list, "Task list", "Interactive tasks backed by tasks.list and tasks.toggle"));
        gtk_stack_add_named(app->view_stack, scroll, "tasks");
    }

    /* 5. flashcards (interactive flip + FSRS rating) */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "flashcards", &box);
        GtkWidget *ref = gtk_button_new_with_label("Refresh due cards");
        app->flashcards_refresh_btn = GTK_BUTTON(ref);
        brulion_shell_set_a11y(ref, "Refresh due flashcards", "Reloads due flashcards from the vault");
        g_object_set_data(G_OBJECT(ref), "brulion-refresh-dest", (gpointer)"flashcards");
        g_signal_connect(ref, "clicked", G_CALLBACK(on_refresh_dest_clicked), app);
        gtk_box_append(GTK_BOX(box), ref);

        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading due flashcards…", &app->flashcards_output));

        GtkWidget *err_lbl = gtk_label_new("");
        gtk_label_set_wrap(GTK_LABEL(err_lbl), TRUE);
        gtk_label_set_wrap_mode(GTK_LABEL(err_lbl), PANGO_WRAP_WORD_CHAR);
        gtk_label_set_max_width_chars(GTK_LABEL(err_lbl), 60);
        gtk_label_set_xalign(GTK_LABEL(err_lbl), 0.0f);
        gtk_widget_add_css_class(err_lbl, "brulion-error-label");
        gtk_widget_set_visible(err_lbl, FALSE);
        app->flashcards_error_label = GTK_LABEL(err_lbl);
        gtk_box_append(GTK_BOX(box), err_lbl);

        /* Active review card */
        GtkWidget *card = gtk_box_new(GTK_ORIENTATION_VERTICAL, 10);
        gtk_widget_add_css_class(card, "brulion-view-card");
        app->flashcards_review_card = card;

        GtkWidget *meta_row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
        GtkWidget *deck_lbl = gtk_label_new("");
        gtk_label_set_xalign(GTK_LABEL(deck_lbl), 0.0f);
        gtk_label_set_wrap(GTK_LABEL(deck_lbl), TRUE);
        gtk_label_set_wrap_mode(GTK_LABEL(deck_lbl), PANGO_WRAP_WORD_CHAR);
        gtk_widget_set_hexpand(deck_lbl, TRUE);
        gtk_widget_add_css_class(deck_lbl, "brulion-muted");
        app->flashcards_deck_label = GTK_LABEL(deck_lbl);
        gtk_box_append(GTK_BOX(meta_row), deck_lbl);

        GtkWidget *open_btn = gtk_button_new_with_label("Open note");
        gtk_widget_add_css_class(open_btn, "flat");
        brulion_shell_set_a11y(open_btn, "Open source note", "Open the flashcard's source note in the editor");
        g_signal_connect(open_btn, "clicked", G_CALLBACK(on_open_page_btn_clicked), app);
        app->flashcards_open_note_btn = GTK_BUTTON(open_btn);
        gtk_box_append(GTK_BOX(meta_row), open_btn);
        gtk_box_append(GTK_BOX(card), meta_row);

        GtkWidget *q_lbl = gtk_label_new("");
        gtk_label_set_xalign(GTK_LABEL(q_lbl), 0.0f);
        gtk_label_set_wrap(GTK_LABEL(q_lbl), TRUE);
        gtk_label_set_wrap_mode(GTK_LABEL(q_lbl), PANGO_WRAP_WORD_CHAR);
        gtk_label_set_max_width_chars(GTK_LABEL(q_lbl), 60);
        gtk_label_set_selectable(GTK_LABEL(q_lbl), TRUE);
        gtk_widget_add_css_class(q_lbl, "brulion-flashcard-question");
        app->flashcards_question_label = GTK_LABEL(q_lbl);
        gtk_box_append(GTK_BOX(card), q_lbl);

        GtkWidget *a_lbl = gtk_label_new("");
        gtk_label_set_xalign(GTK_LABEL(a_lbl), 0.0f);
        gtk_label_set_wrap(GTK_LABEL(a_lbl), TRUE);
        gtk_label_set_wrap_mode(GTK_LABEL(a_lbl), PANGO_WRAP_WORD_CHAR);
        gtk_label_set_max_width_chars(GTK_LABEL(a_lbl), 60);
        gtk_label_set_selectable(GTK_LABEL(a_lbl), TRUE);
        gtk_widget_add_css_class(a_lbl, "brulion-flashcard-answer");
        gtk_widget_set_visible(a_lbl, FALSE);
        app->flashcards_answer_label = GTK_LABEL(a_lbl);
        gtk_box_append(GTK_BOX(card), a_lbl);

        GtkWidget *flip_btn = gtk_button_new_with_label("Show answer");
        gtk_widget_set_halign(flip_btn, GTK_ALIGN_START);
        gtk_widget_add_css_class(flip_btn, "brulion-accent-button");
        brulion_shell_set_a11y(flip_btn, "Show answer", "Flip the active flashcard to reveal or hide its answer");
        brulion_shell_set_a11y_pressed(flip_btn, false);
        g_signal_connect(flip_btn, "clicked", G_CALLBACK(on_flashcard_flip_clicked), app);
        app->flashcards_flip_btn = GTK_BUTTON(flip_btn);
        gtk_box_append(GTK_BOX(card), flip_btn);

        GtkWidget *rate_flow = gtk_flow_box_new();
        gtk_flow_box_set_selection_mode(GTK_FLOW_BOX(rate_flow), GTK_SELECTION_NONE);
        gtk_flow_box_set_column_spacing(GTK_FLOW_BOX(rate_flow), 8);
        gtk_flow_box_set_row_spacing(GTK_FLOW_BOX(rate_flow), 6);
        gtk_flow_box_set_min_children_per_line(GTK_FLOW_BOX(rate_flow), 2);
        gtk_flow_box_set_max_children_per_line(GTK_FLOW_BOX(rate_flow), 4);
        gtk_widget_set_visible(rate_flow, FALSE);
        app->flashcards_rating_box = rate_flow;

        static const char *const kRateGrades[4] = { "again", "hard", "good", "easy" };
        static const char *const kRateLabels[4] = { "Again", "Hard", "Good", "Easy" };
        static const char *const kRateDescs[4] = {
            "Rate flashcard as Again (FSRS grade 1)",
            "Rate flashcard as Hard (FSRS grade 2)",
            "Rate flashcard as Good (FSRS grade 3)",
            "Rate flashcard as Easy (FSRS grade 4)"
        };
        for (size_t i = 0u; i < 4u; ++i) {
            GtkWidget *rb = gtk_button_new_with_label(kRateLabels[i]);
            brulion_shell_set_a11y(rb, kRateLabels[i], kRateDescs[i]);
            g_object_set_data(G_OBJECT(rb), "brulion-fsrs-grade", (gpointer)kRateGrades[i]);
            if (i == 0u) {
                gtk_widget_add_css_class(rb, "destructive-action");
            } else if (i == 2u) {
                gtk_widget_add_css_class(rb, "brulion-accent-button");
            }
            g_signal_connect(rb, "clicked", G_CALLBACK(on_flashcard_rate_clicked), app);
            app->flashcards_rate_btns[i] = GTK_BUTTON(rb);
            gtk_flow_box_insert(GTK_FLOW_BOX(rate_flow), rb, -1);
        }
        gtk_box_append(GTK_BOX(card), rate_flow);
        gtk_widget_set_visible(card, FALSE);
        gtk_box_append(GTK_BOX(box), card);

        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->flashcards_list, "Due flashcards", "Select a due flashcard to review"));
        brulion_shell_set_a11y_controls(ref, GTK_WIDGET(app->flashcards_list));
        g_signal_connect(app->flashcards_list, "row-activated", G_CALLBACK(on_flashcard_row_activated), app);
        gtk_stack_add_named(app->view_stack, scroll, "flashcards");
    }

    /* 6. habits (interactive today + 7-day history toggles) */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "habits", &box);
        GtkWidget *row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
        app->habit_add_entry = GTK_ENTRY(gtk_entry_new());
        gtk_entry_set_placeholder_text(app->habit_add_entry, "New habit name…");
        gtk_widget_set_hexpand(GTK_WIDGET(app->habit_add_entry), TRUE);
        brulion_shell_configure_editable_ime(
            GTK_WIDGET(app->habit_add_entry),
            GTK_INPUT_PURPOSE_FREE_FORM,
            (GtkInputHints)(GTK_INPUT_HINT_SPELLCHECK | GTK_INPUT_HINT_WORD_COMPLETION)
        );
        brulion_shell_set_a11y(GTK_WIDGET(app->habit_add_entry), "New habit name", "Creates a habit via habits.create RPC");
        g_signal_connect(app->habit_add_entry, "activate", G_CALLBACK(on_habit_add_activate), app);
        GtkWidget *add_btn = gtk_button_new_with_label("Add habit");
        app->habit_add_btn = GTK_BUTTON(add_btn);
        gtk_widget_add_css_class(add_btn, "brulion-accent-button");
        brulion_shell_set_a11y(add_btn, "Add habit", "Creates a new daily habit in the vault");
        g_signal_connect(add_btn, "clicked", G_CALLBACK(on_habit_add_clicked), app);
        gtk_box_append(GTK_BOX(row), GTK_WIDGET(app->habit_add_entry));
        gtk_box_append(GTK_BOX(row), add_btn);
        gtk_box_append(GTK_BOX(box), row);

        GtkWidget *date_row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
        app->habit_date_entry = GTK_ENTRY(gtk_entry_new());
        gtk_entry_set_placeholder_text(app->habit_date_entry, "YYYY-MM-DD (defaults to today)");
        gtk_widget_set_hexpand(GTK_WIDGET(app->habit_date_entry), TRUE);
        brulion_shell_configure_editable_ime(
            GTK_WIDGET(app->habit_date_entry),
            GTK_INPUT_PURPOSE_FREE_FORM,
            (GtkInputHints)(GTK_INPUT_HINT_NO_SPELLCHECK | GTK_INPUT_HINT_NO_EMOJI)
        );
        brulion_shell_set_a11y(GTK_WIDGET(app->habit_date_entry), "Habit log date", "ISO YYYY-MM-DD date used for habit check-off and 7-day history");
        g_signal_connect(app->habit_date_entry, "activate", G_CALLBACK(on_habit_date_activate), app);
        GtkWidget *date_ref_btn = gtk_button_new_with_label("Show date");
        brulion_shell_set_a11y(date_ref_btn, "Show habit date", "Reloads habit completion state for the entered date");
        g_object_set_data(G_OBJECT(date_ref_btn), "brulion-refresh-dest", (gpointer)"habits");
        g_signal_connect(date_ref_btn, "clicked", G_CALLBACK(on_refresh_dest_clicked), app);
        gtk_box_append(GTK_BOX(date_row), GTK_WIDGET(app->habit_date_entry));
        gtk_box_append(GTK_BOX(date_row), date_ref_btn);
        gtk_box_append(GTK_BOX(box), date_row);

        GtkWidget *err_lbl = gtk_label_new("");
        gtk_label_set_wrap(GTK_LABEL(err_lbl), TRUE);
        gtk_label_set_wrap_mode(GTK_LABEL(err_lbl), PANGO_WRAP_WORD_CHAR);
        gtk_label_set_max_width_chars(GTK_LABEL(err_lbl), 60);
        gtk_label_set_xalign(GTK_LABEL(err_lbl), 0.0f);
        gtk_widget_add_css_class(err_lbl, "brulion-error-label");
        gtk_widget_set_visible(err_lbl, FALSE);
        app->habits_error_label = GTK_LABEL(err_lbl);
        gtk_box_append(GTK_BOX(box), err_lbl);

        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading habits…", &app->habits_output));
        brulion_shell_set_a11y_described_by(GTK_WIDGET(app->habit_add_entry), GTK_WIDGET(app->habits_output));
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->habits_list, "Habits summary", "Interactive habit toggles and 7-day history"));
        gtk_stack_add_named(app->view_stack, scroll, "habits");
    }

    /* 7. gym (interactive set logging + plan start) */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "gym", &box);
        GtkWidget *ref = gtk_button_new_with_label("Refresh workout summary");
        app->gym_refresh_btn = GTK_BUTTON(ref);
        brulion_shell_set_a11y(ref, "Refresh workout summary", "Reloads gym personal records and volume summary");
        g_object_set_data(G_OBJECT(ref), "brulion-refresh-dest", (gpointer)"gym");
        g_signal_connect(ref, "clicked", G_CALLBACK(on_refresh_dest_clicked), app);
        gtk_box_append(GTK_BOX(box), ref);

        GtkWidget *err_lbl = gtk_label_new("");
        gtk_label_set_wrap(GTK_LABEL(err_lbl), TRUE);
        gtk_label_set_wrap_mode(GTK_LABEL(err_lbl), PANGO_WRAP_WORD_CHAR);
        gtk_label_set_max_width_chars(GTK_LABEL(err_lbl), 60);
        gtk_label_set_xalign(GTK_LABEL(err_lbl), 0.0f);
        gtk_widget_add_css_class(err_lbl, "brulion-error-label");
        gtk_widget_set_visible(err_lbl, FALSE);
        app->gym_error_label = GTK_LABEL(err_lbl);
        gtk_box_append(GTK_BOX(box), err_lbl);

        /* Log set card (stacked compact rows for phone-width safety) */
        GtkWidget *log_card = gtk_box_new(GTK_ORIENTATION_VERTICAL, 8);
        gtk_widget_add_css_class(log_card, "brulion-view-card");

        app->gym_exercise_entry = GTK_ENTRY(gtk_entry_new());
        gtk_entry_set_placeholder_text(app->gym_exercise_entry, "Exercise (e.g. Przysiad ze sztangą)…");
        gtk_widget_set_hexpand(GTK_WIDGET(app->gym_exercise_entry), TRUE);
        brulion_shell_configure_editable_ime(
            GTK_WIDGET(app->gym_exercise_entry),
            GTK_INPUT_PURPOSE_FREE_FORM,
            (GtkInputHints)(GTK_INPUT_HINT_SPELLCHECK | GTK_INPUT_HINT_WORD_COMPLETION)
        );
        brulion_shell_set_a11y(GTK_WIDGET(app->gym_exercise_entry), "Exercise name", "Name of the exercise to log via gym.logSet");
        gtk_box_append(GTK_BOX(log_card), GTK_WIDGET(app->gym_exercise_entry));

        GtkWidget *weight_row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
        app->gym_weight_entry = GTK_ENTRY(gtk_entry_new());
        gtk_entry_set_placeholder_text(app->gym_weight_entry, "Weight (e.g. 82,5)");
        gtk_widget_set_hexpand(GTK_WIDGET(app->gym_weight_entry), TRUE);
        brulion_shell_configure_editable_ime(
            GTK_WIDGET(app->gym_weight_entry),
            GTK_INPUT_PURPOSE_NUMBER,
            (GtkInputHints)(GTK_INPUT_HINT_NO_SPELLCHECK | GTK_INPUT_HINT_NO_EMOJI)
        );
        brulion_shell_set_a11y(GTK_WIDGET(app->gym_weight_entry), "Weight", "Weight lifted (accepts decimal comma or dot)");
        gtk_box_append(GTK_BOX(weight_row), GTK_WIDGET(app->gym_weight_entry));

        static const char *const kGymUnits[] = { "kg", "lb", NULL };
        app->gym_unit_combo = GTK_DROP_DOWN(gtk_drop_down_new_from_strings(kGymUnits));
        brulion_shell_set_a11y(GTK_WIDGET(app->gym_unit_combo), "Weight unit", "Select kilograms or pounds");
        gtk_box_append(GTK_BOX(weight_row), GTK_WIDGET(app->gym_unit_combo));
        gtk_box_append(GTK_BOX(log_card), weight_row);

        GtkWidget *reps_row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
        app->gym_reps_entry = GTK_ENTRY(gtk_entry_new());
        gtk_entry_set_placeholder_text(app->gym_reps_entry, "Reps");
        gtk_editable_set_text(GTK_EDITABLE(app->gym_reps_entry), "8");
        gtk_widget_set_hexpand(GTK_WIDGET(app->gym_reps_entry), TRUE);
        brulion_shell_configure_editable_ime(
            GTK_WIDGET(app->gym_reps_entry),
            GTK_INPUT_PURPOSE_NUMBER,
            (GtkInputHints)(GTK_INPUT_HINT_NO_SPELLCHECK | GTK_INPUT_HINT_NO_EMOJI)
        );
        brulion_shell_set_a11y(GTK_WIDGET(app->gym_reps_entry), "Repetitions", "Number of repetitions per set");
        gtk_box_append(GTK_BOX(reps_row), GTK_WIDGET(app->gym_reps_entry));

        app->gym_sets_entry = GTK_ENTRY(gtk_entry_new());
        gtk_entry_set_placeholder_text(app->gym_sets_entry, "Sets");
        gtk_editable_set_text(GTK_EDITABLE(app->gym_sets_entry), "3");
        gtk_widget_set_hexpand(GTK_WIDGET(app->gym_sets_entry), TRUE);
        brulion_shell_configure_editable_ime(
            GTK_WIDGET(app->gym_sets_entry),
            GTK_INPUT_PURPOSE_NUMBER,
            (GtkInputHints)(GTK_INPUT_HINT_NO_SPELLCHECK | GTK_INPUT_HINT_NO_EMOJI)
        );
        brulion_shell_set_a11y(GTK_WIDGET(app->gym_sets_entry), "Sets", "Number of sets performed");
        gtk_box_append(GTK_BOX(reps_row), GTK_WIDGET(app->gym_sets_entry));

        GtkWidget *log_btn = gtk_button_new_with_label("Log set");
        app->gym_log_set_btn = GTK_BUTTON(log_btn);
        gtk_widget_add_css_class(log_btn, "brulion-accent-button");
        brulion_shell_set_a11y(log_btn, "Log set", "Logs the workout set to today's journal via gym.logSet");
        g_signal_connect(log_btn, "clicked", G_CALLBACK(on_gym_log_set_clicked), app);
        gtk_box_append(GTK_BOX(reps_row), log_btn);
        gtk_box_append(GTK_BOX(log_card), reps_row);
        gtk_box_append(GTK_BOX(box), log_card);

        /* Start plan card */
        GtkWidget *plan_card = gtk_box_new(GTK_ORIENTATION_VERTICAL, 8);
        gtk_widget_add_css_class(plan_card, "brulion-view-card");

        GtkWidget *plan_row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
        app->gym_plan_entry = GTK_ENTRY(gtk_entry_new());
        gtk_entry_set_placeholder_text(app->gym_plan_entry, "Plan name (e.g. FBW A)…");
        gtk_widget_set_hexpand(GTK_WIDGET(app->gym_plan_entry), TRUE);
        brulion_shell_configure_editable_ime(
            GTK_WIDGET(app->gym_plan_entry),
            GTK_INPUT_PURPOSE_FREE_FORM,
            (GtkInputHints)(GTK_INPUT_HINT_SPELLCHECK | GTK_INPUT_HINT_WORD_COMPLETION)
        );
        brulion_shell_set_a11y(GTK_WIDGET(app->gym_plan_entry), "Workout plan name", "Name of the workout plan to start via gym.startPlan");
        gtk_box_append(GTK_BOX(plan_row), GTK_WIDGET(app->gym_plan_entry));

        GtkWidget *start_btn = gtk_button_new_with_label("Start plan");
        app->gym_start_plan_btn = GTK_BUTTON(start_btn);
        brulion_shell_set_a11y(start_btn, "Start plan", "Adds the workout plan template to today's journal via gym.startPlan");
        g_signal_connect(start_btn, "clicked", G_CALLBACK(on_gym_start_plan_clicked), app);
        gtk_box_append(GTK_BOX(plan_row), start_btn);
        gtk_box_append(GTK_BOX(plan_card), plan_row);

        app->gym_plan_exercises_entry = GTK_ENTRY(gtk_entry_new());
        gtk_entry_set_placeholder_text(app->gym_plan_exercises_entry, "Exercises (optional, comma-separated)…");
        gtk_widget_set_hexpand(GTK_WIDGET(app->gym_plan_exercises_entry), TRUE);
        brulion_shell_configure_editable_ime(
            GTK_WIDGET(app->gym_plan_exercises_entry),
            GTK_INPUT_PURPOSE_FREE_FORM,
            (GtkInputHints)(GTK_INPUT_HINT_SPELLCHECK | GTK_INPUT_HINT_WORD_COMPLETION)
        );
        brulion_shell_set_a11y(GTK_WIDGET(app->gym_plan_exercises_entry), "Plan exercises", "Optional comma-separated list of exercises for the workout plan");
        gtk_box_append(GTK_BOX(plan_card), GTK_WIDGET(app->gym_plan_exercises_entry));
        gtk_box_append(GTK_BOX(box), plan_card);

        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading workout summary…", &app->gym_output));
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->gym_list, "Workout summary", "Lists personal records, muscle volume, and weight trend"));
        brulion_shell_set_a11y_controls(ref, GTK_WIDGET(app->gym_list));
        gtk_stack_add_named(app->view_stack, scroll, "gym");
    }
}

typedef struct BrulionTaskRef {
    char *page_id;
    uint64_t line_idx;
} BrulionTaskRef;

static void task_ref_free(gpointer data) {
    BrulionTaskRef *ref = (BrulionTaskRef *)data;
    if (ref != NULL) {
        g_free(ref->page_id);
        g_free(ref);
    }
}

static void on_task_check_toggled(GtkCheckButton *cb, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || app->suppress_task_toggle || !app->ctrl.session_open) {
        return;
    }
    const BrulionTaskRef *ref = (const BrulionTaskRef *)g_object_get_data(G_OBJECT(cb), "brulion-task-ref");
    if (ref == NULL || ref->page_id == NULL) {
        return;
    }
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_task_toggle(&app->ctrl, ref->page_id, ref->line_idx, &res);
    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error) {
        char *err = brulion_view_extract_rpc_error(res.json);
        if (app->tasks_output != NULL) {
            gtk_label_set_text(app->tasks_output, err);
        }
        g_free(err);
        app->suppress_task_toggle = true;
        gtk_check_button_set_active(cb, !gtk_check_button_get_active(cb));
        app->suppress_task_toggle = false;
        brulion_rpc_result_free(&res);
        return;
    }
    brulion_rpc_result_free(&res);
    brulion_shell_drain_events(app);
    brulion_views_refresh_notes_dest(app, "tasks");
}

static void on_open_page_btn_clicked(GtkButton *btn, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    const char *page_id = (const char *)g_object_get_data(G_OBJECT(btn), "brulion-page-id");
    if (page_id != NULL && page_id[0] != '\0') {
        (void)brulion_shell_open_page(app, page_id);
    }
}

static bool task_status_is_done(const BrulionJsonValue *task) {
    const BrulionJsonValue *st = brulion_json_get(task, "status");
    const char *s = brulion_json_as_string(st, NULL);
    if (s != NULL) {
        return g_ascii_strcasecmp(s, "Done") == 0
            || g_ascii_strcasecmp(s, "Completed") == 0;
    }
    if (st != NULL && st->kind == BRULION_JSON_OBJECT && st->u.obj.len > 0u) {
        if (strcmp(st->u.obj.pairs[0].key, "Done") == 0) {
            return true;
        }
    }
    return brulion_json_as_bool(brulion_json_get(task, "completed"), false);
}

static void refresh_journal_view_for_date(BrulionAppState *app, const char *date_override_or_null) {
    if (!app->ctrl.session_open || app->journal_output == NULL) {
        return;
    }
    brulion_view_clear_box(app->journal_entries_box);
    char date_iso[16];
    if (date_override_or_null != NULL && brulion_gtk_is_valid_iso_date(date_override_or_null)) {
        (void)snprintf(date_iso, sizeof(date_iso), "%s", date_override_or_null);
    } else if (!brulion_gtk_controller_today_iso(&app->ctrl, date_iso, sizeof(date_iso))) {
        gtk_label_set_text(app->journal_output, "Could not determine current date.");
        return;
    }
    char params[64];
    (void)snprintf(params, sizeof(params), "{\"date\":\"%s\"}", date_iso);
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "journal.dayPage", params, &res);
    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(app->journal_output, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        brulion_shell_update_host_banner(app);
        return;
    }
    BrulionJsonValue *root = brulion_json_parse(res.json);
    const char *path = brulion_json_as_string(brulion_json_get(root, "path"), "");
    const char *title = brulion_json_as_string(brulion_json_get(root, "title"), path);
    const char *content = brulion_json_as_string(brulion_json_get(root, "content"), "");

    char *hdr = (path[0] != '\0')
        ? g_strdup_printf("%s · %s", title, path)
        : g_strdup(title[0] != '\0' ? title : "Journal");
    gtk_label_set_text(app->journal_output, hdr);
    g_free(hdr);

    if (app->journal_entries_box != NULL) {
        GtkWidget *body_lbl = gtk_label_new(
            (content[0] != '\0') ? content : "Journal page is empty — capture a note above."
        );
        gtk_label_set_xalign(GTK_LABEL(body_lbl), 0.0f);
        gtk_label_set_wrap(GTK_LABEL(body_lbl), TRUE);
        gtk_label_set_selectable(GTK_LABEL(body_lbl), TRUE);
        if (content[0] == '\0') {
            gtk_widget_add_css_class(body_lbl, "brulion-muted");
        }
        gtk_box_append(GTK_BOX(app->journal_entries_box), body_lbl);

        if (path[0] != '\0') {
            GtkWidget *open_btn = gtk_button_new_with_label("Open journal page in editor");
            gtk_widget_set_halign(open_btn, GTK_ALIGN_START);
            brulion_shell_set_a11y(open_btn, "Open journal page in editor", path);
            g_object_set_data_full(G_OBJECT(open_btn), "brulion-page-id", g_strdup(path), g_free);
            g_signal_connect(open_btn, "clicked", G_CALLBACK(on_open_page_btn_clicked), app);
            gtk_box_append(GTK_BOX(app->journal_entries_box), open_btn);
        }
    }

    brulion_json_free(root);
    brulion_rpc_result_free(&res);
    brulion_shell_update_host_banner(app);
}

static void refresh_journal_view(BrulionAppState *app) {
    refresh_journal_view_for_date(app, NULL);
}

static void refresh_calendar_view(BrulionAppState *app) {
    if (!app->ctrl.session_open || app->calendar_output == NULL) {
        return;
    }
    brulion_view_clear_list(app->calendar_list);

    int year = 0;
    int month = 0;
    int day = 0;
    bool have_ym = false;
    if (app->calendar_has_selection) {
        year = app->calendar_selected_year;
        month = app->calendar_selected_month;
        have_ym = (year >= 1 && year <= 9999 && month >= 1 && month <= 12);
    } else if (app->ctrl.today_iso_override[0] != '\0'
               && brulion_gtk_parse_iso_date(app->ctrl.today_iso_override, &year, &month, &day)) {
        have_ym = true;
    } else if (app->calendar_widget != NULL) {
        GDateTime *dt = gtk_calendar_get_date(app->calendar_widget);
        if (dt != NULL) {
            year = g_date_time_get_year(dt);
            month = g_date_time_get_month(dt);
            g_date_time_unref(dt);
            have_ym = (year >= 1 && year <= 9999 && month >= 1 && month <= 12);
        }
    }
    if (!have_ym) {
        char today_iso[16];
        if (brulion_gtk_controller_today_iso(&app->ctrl, today_iso, sizeof(today_iso))
            && brulion_gtk_parse_iso_date(today_iso, &year, &month, &day)) {
            have_ym = true;
        }
    }

    char start_iso[16];
    char end_iso[16];
    if (!have_ym
        || !brulion_gtk_format_month_range(year, month, start_iso, sizeof(start_iso), end_iso, sizeof(end_iso))) {
        gtk_label_set_text(app->calendar_output, "Could not determine calendar range.");
        return;
    }

    char params[96];
    (void)snprintf(params, sizeof(params), "{\"start\":\"%s\",\"end\":\"%s\"}", start_iso, end_iso);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(
        &app->ctrl,
        "calendar.range",
        params,
        &res
    );
    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(app->calendar_output, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        brulion_shell_update_host_banner(app);
        return;
    }
    BrulionJsonValue *root = brulion_json_parse(res.json);
    size_t count = 0u;
    if (root != NULL && root->kind == BRULION_JSON_ARRAY) {
        count = root->u.arr.len;
        for (size_t i = 0u; i < count; ++i) {
            const BrulionJsonValue *item = root->u.arr.items[i];
            const char *date = brulion_json_as_string(brulion_json_get(item, "date"), "");
            const char *kind = brulion_json_as_string(brulion_json_get(item, "kind"), "item");
            const char *title = brulion_json_as_string(brulion_json_get(item, "title"), date);
            const char *path = brulion_json_as_string(brulion_json_get(item, "path"), NULL);
            char *sub = (path != NULL && path[0] != '\0')
                ? g_strdup_printf("%s · %s", date, path)
                : g_strdup(date);
            GtkWidget *row_w = brulion_view_make_item_row(title, sub, kind);
            g_free(sub);
            GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
            gtk_list_box_row_set_child(row, row_w);
            if (path != NULL && path[0] != '\0') {
                g_object_set_data_full(G_OBJECT(row), "brulion-page-id", g_strdup(path), g_free);
            } else {
                gtk_list_box_row_set_activatable(row, FALSE);
            }
            gtk_list_box_append(app->calendar_list, GTK_WIDGET(row));
        }
    }
    if (count == 0u) {
        char *empty_msg = g_strdup_printf("No calendar items in %s..%s.", start_iso, end_iso);
        gtk_label_set_text(app->calendar_output, empty_msg);
        g_free(empty_msg);
        brulion_view_append_empty_row(app->calendar_list, "No journal entries, tasks, or reminders scheduled.");
    } else {
        char *msg = g_strdup_printf("%zu calendar item(s) in %s..%s — click a row to open.", count, start_iso, end_iso);
        gtk_label_set_text(app->calendar_output, msg);
        g_free(msg);
    }
    brulion_json_free(root);
    brulion_rpc_result_free(&res);
    brulion_shell_update_host_banner(app);
}

static void refresh_tasks_view(BrulionAppState *app) {
    if (!app->ctrl.session_open || app->tasks_output == NULL) {
        return;
    }
    brulion_view_clear_list(app->tasks_list);
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "tasks.list", "{\"includeDone\":true}", &res);
    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(app->tasks_output, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        brulion_shell_update_host_banner(app);
        return;
    }

    BrulionJsonValue *root = brulion_json_parse(res.json);
    size_t count = 0u;
    size_t done_count = 0u;
    app->suppress_task_toggle = true;
    if (root != NULL && root->kind == BRULION_JSON_ARRAY) {
        for (size_t i = 0u; i < root->u.arr.len; ++i) {
            const BrulionJsonValue *t = root->u.arr.items[i];
            const char *path = brulion_json_as_string(brulion_json_get(t, "path"), NULL);
            const char *text = brulion_json_as_string(brulion_json_get(t, "text"), "");
            uint64_t line_idx = brulion_json_as_u64(brulion_json_get(t, "line_idx"), 0u);
            bool done = task_status_is_done(t);
            if (path == NULL || path[0] == '\0') {
                continue;
            }
            count++;
            if (done) {
                done_count++;
            }

            GtkWidget *row_box = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 10);
            gtk_widget_set_margin_top(row_box, 4);
            gtk_widget_set_margin_bottom(row_box, 4);
            gtk_widget_set_margin_start(row_box, 6);
            gtk_widget_set_margin_end(row_box, 6);

            const char *task_lbl = text[0] != '\0' ? text : "(empty task)";
            GtkCheckButton *cb = GTK_CHECK_BUTTON(gtk_check_button_new_with_label(task_lbl));
            gtk_widget_set_hexpand(GTK_WIDGET(cb), TRUE);
            gtk_check_button_set_active(cb, done ? TRUE : FALSE);
            brulion_shell_set_a11y(GTK_WIDGET(cb), task_lbl, path);
            BrulionTaskRef *ref = (BrulionTaskRef *)malloc(sizeof(BrulionTaskRef));
            if (ref != NULL) {
                ref->page_id = g_strdup(path);
                ref->line_idx = line_idx;
                g_object_set_data_full(G_OBJECT(cb), "brulion-task-ref", ref, task_ref_free);
            }
            g_signal_connect(cb, "toggled", G_CALLBACK(on_task_check_toggled), app);
            gtk_box_append(GTK_BOX(row_box), GTK_WIDGET(cb));

            GtkWidget *open_btn = gtk_button_new_with_label(path);
            gtk_widget_add_css_class(open_btn, "flat");
            gtk_widget_add_css_class(open_btn, "brulion-muted");
            brulion_shell_set_a11y(open_btn, path, "Open source note in editor");
            g_object_set_data_full(G_OBJECT(open_btn), "brulion-page-id", g_strdup(path), g_free);
            g_signal_connect(open_btn, "clicked", G_CALLBACK(on_open_page_btn_clicked), app);
            gtk_box_append(GTK_BOX(row_box), open_btn);

            GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
            gtk_list_box_row_set_activatable(row, FALSE);
            gtk_list_box_row_set_child(row, row_box);
            gtk_list_box_append(app->tasks_list, GTK_WIDGET(row));
        }
    }
    app->suppress_task_toggle = false;

    if (count == 0u) {
        gtk_label_set_text(app->tasks_output, "No tasks yet — add one above or write '- [ ] ...' in a note.");
        brulion_view_append_empty_row(app->tasks_list, "No tasks found in vault.");
    } else {
        char *msg = g_strdup_printf("%zu task(s) · %zu completed.", count, done_count);
        gtk_label_set_text(app->tasks_output, msg);
        g_free(msg);
    }

    brulion_json_free(root);
    brulion_rpc_result_free(&res);
    brulion_shell_update_host_banner(app);
}

static void refresh_flashcards_view(BrulionAppState *app) {
    if (!app->ctrl.session_open || app->flashcards_output == NULL) {
        return;
    }
    brulion_view_clear_list(app->flashcards_list);
    brulion_views_clear_flashcards_cache(app);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "flashcards.due", "{}", &res);
    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(app->flashcards_output, err);
        set_inline_error_label(app->flashcards_error_label, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        brulion_shell_update_host_banner(app);
        return;
    }

    BrulionJsonValue *root = brulion_json_parse(res.json);
    size_t count = 0u;
    if (root != NULL && root->kind == BRULION_JSON_ARRAY && root->u.arr.len > 0u) {
        app->flashcard_items = (BrulionFlashcardItem *)calloc(root->u.arr.len, sizeof(BrulionFlashcardItem));
        if (app->flashcard_items != NULL) {
            for (size_t i = 0u; i < root->u.arr.len; ++i) {
                const BrulionJsonValue *card = root->u.arr.items[i];
                const char *id = brulion_json_as_string(brulion_json_get(card, "id"), "");
                const char *q = brulion_json_as_string(brulion_json_get(card, "question"), "(flashcard)");
                const char *a = brulion_json_as_string(brulion_json_get(card, "answer"), "");
                const char *deck = brulion_json_as_string(brulion_json_get(card, "deck"), "");
                const char *path = brulion_json_as_string(brulion_json_get(card, "path"), "");

                size_t idx = app->flashcard_count++;
                app->flashcard_items[idx].id = g_strdup(id);
                app->flashcard_items[idx].question = g_strdup(q);
                app->flashcard_items[idx].answer = g_strdup(a);
                app->flashcard_items[idx].deck = g_strdup(deck);
                app->flashcard_items[idx].path = g_strdup(path);

                char *sub = (deck[0] != '\0' && path[0] != '\0')
                    ? g_strdup_printf("deck: %s · %s", deck, path)
                    : g_strdup(path[0] != '\0' ? path : deck);
                GtkWidget *row_w = brulion_view_make_item_row(q, sub, idx == 0u ? "active" : "due");
                g_free(sub);
                GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
                gtk_list_box_row_set_child(row, row_w);
                g_object_set_data(G_OBJECT(row), "brulion-flashcard-idx", GSIZE_TO_POINTER(idx + 1u));
                if (path[0] != '\0') {
                    g_object_set_data_full(G_OBJECT(row), "brulion-page-id", g_strdup(path), g_free);
                }
                gtk_list_box_append(app->flashcards_list, GTK_WIDGET(row));
            }
            count = app->flashcard_count;
        }
    }

    app->flashcard_active_idx = 0u;
    app->flashcard_revealed = false;
    update_flashcard_review_card(app);

    if (count == 0u) {
        gtk_label_set_text(app->flashcards_output, "No flashcards due right now.");
        brulion_view_append_empty_row(app->flashcards_list, "You're all caught up!");
    } else {
        char *msg = g_strdup_printf("%zu flashcard(s) due for review.", count);
        gtk_label_set_text(app->flashcards_output, msg);
        g_free(msg);
    }
    brulion_json_free(root);
    brulion_rpc_result_free(&res);
    brulion_shell_update_host_banner(app);
}

static char *load_journal_body_for_date(BrulionAppState *app, const char *date_iso) {
    if (app == NULL || !app->ctrl.session_open || date_iso == NULL || !brulion_gtk_is_valid_iso_date(date_iso)) {
        return g_strdup("");
    }
    char params[64];
    (void)snprintf(params, sizeof(params), "{\"date\":\"%s\"}", date_iso);
    BrulionRpcResult jres;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "journal.dayPage", params, &jres);
    char *body = NULL;
    if (st == BRULION_BLOOD_STATUS_OK && !jres.is_rpc_error && jres.json != NULL) {
        BrulionJsonValue *jroot = brulion_json_parse(jres.json);
        const char *content = brulion_json_as_string(brulion_json_get(jroot, "content"), "");
        body = g_strdup(content);
        brulion_json_free(jroot);
    }
    brulion_rpc_result_free(&jres);
    return body != NULL ? body : g_strdup("");
}

static void refresh_habits_view(BrulionAppState *app) {
    if (!app->ctrl.session_open || app->habits_output == NULL) {
        return;
    }
    const char *loc = app->ctrl.locale;
    brulion_view_clear_list(app->habits_list);

    char target_iso[16];
    const char *entered = app->habit_date_entry != NULL
        ? gtk_editable_get_text(GTK_EDITABLE(app->habit_date_entry))
        : "";
    if (entered != NULL && entered[0] != '\0') {
        if (!brulion_gtk_is_valid_iso_date(entered)) {
            set_inline_error_label(
                app->habits_error_label,
                brulion_gtk_ui_text(
                    loc,
                    "Invalid date format; expected YYYY-MM-DD.",
                    "Nieprawidłowy format daty; wymagany format RRRR-MM-DD.",
                    "Ungültiges Datumsformat; JJJJ-MM-TT erwartet."
                )
            );
            return;
        }
        (void)snprintf(target_iso, sizeof(target_iso), "%s", entered);
    } else if (!brulion_gtk_controller_today_iso(&app->ctrl, target_iso, sizeof(target_iso))) {
        gtk_label_set_text(app->habits_output, "Could not determine current date.");
        return;
    }

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "habits.summary", "{}", &res);
    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(app->habits_output, err);
        set_inline_error_label(app->habits_error_label, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        brulion_shell_update_host_banner(app);
        return;
    }

    /* Preload 7-day journal contents ending at target_iso (index 0 = target_iso - 6, index 6 = target_iso) */
    char day_isos[7][16];
    char *day_bodies[7];
    for (int d = 0; d < 7; ++d) {
        int back = 6 - d;
        if (iso_date_minus_days(target_iso, back, day_isos[d])) {
            day_bodies[d] = load_journal_body_for_date(app, day_isos[d]);
        } else {
            day_isos[d][0] = '\0';
            day_bodies[d] = g_strdup("");
        }
    }

    BrulionJsonValue *root = brulion_json_parse(res.json);
    size_t count = 0u;
    app->suppress_habit_toggle = true;
    if (root != NULL && root->kind == BRULION_JSON_ARRAY) {
        count = root->u.arr.len;
        for (size_t i = 0u; i < count; ++i) {
            const BrulionJsonValue *h = root->u.arr.items[i];
            const char *name = brulion_json_as_string(brulion_json_get(h, "name"), "(habit)");
            const char *sched = brulion_json_as_string(brulion_json_get(h, "schedule"), "daily");
            uint64_t total = brulion_json_as_u64(brulion_json_get(h, "total_checks"), 0u);
            uint64_t cur = brulion_json_as_u64(brulion_json_get(h, "current_streak"), 0u);
            uint64_t best = brulion_json_as_u64(brulion_json_get(h, "longest_streak"), 0u);

            bool done_today = journal_content_has_checked_habit(day_bodies[6], name);

            GtkWidget *outer = gtk_box_new(GTK_ORIENTATION_VERTICAL, 6);
            gtk_widget_set_margin_top(outer, 6);
            gtk_widget_set_margin_bottom(outer, 6);
            gtk_widget_set_margin_start(outer, 6);
            gtk_widget_set_margin_end(outer, 6);

            GtkWidget *top = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 10);
            GtkCheckButton *cb = GTK_CHECK_BUTTON(gtk_check_button_new_with_label(name));
            gtk_widget_set_hexpand(GTK_WIDGET(cb), TRUE);
            gtk_check_button_set_active(cb, done_today ? TRUE : FALSE);
            char *cb_a11y = g_strdup_printf("%s (%s)", name, target_iso);
            brulion_shell_set_a11y(
                GTK_WIDGET(cb),
                cb_a11y,
                brulion_gtk_ui_text(
                    loc,
                    "Toggle habit completion for the selected date",
                    "Przełącz wykonanie nawyku dla wybranej daty",
                    "Gewohnheitsstatus für das gewählte Datum umschalten"
                )
            );
            g_free(cb_a11y);
            BrulionHabitToggleRef *tref = (BrulionHabitToggleRef *)malloc(sizeof(BrulionHabitToggleRef));
            if (tref != NULL) {
                tref->name = g_strdup(name);
                (void)snprintf(tref->date_iso, sizeof(tref->date_iso), "%s", target_iso);
                g_object_set_data_full(G_OBJECT(cb), "brulion-habit-ref", tref, habit_toggle_ref_free);
            }
            g_signal_connect(cb, "toggled", G_CALLBACK(on_habit_check_toggled), app);
            gtk_box_append(GTK_BOX(top), GTK_WIDGET(cb));

            char *badge = g_strdup_printf("streak %" PRIu64, cur);
            GtkWidget *badge_lbl = gtk_label_new(badge);
            gtk_widget_add_css_class(badge_lbl, "brulion-agent-badge");
            gtk_widget_set_valign(badge_lbl, GTK_ALIGN_CENTER);
            g_free(badge);
            gtk_box_append(GTK_BOX(top), badge_lbl);
            gtk_box_append(GTK_BOX(outer), top);

            char *sub = g_strdup_printf("%s · %" PRIu64 " total check(s) · best streak: %" PRIu64, sched, total, best);
            GtkWidget *sub_lbl = gtk_label_new(sub);
            gtk_label_set_xalign(GTK_LABEL(sub_lbl), 0.0f);
            gtk_label_set_wrap(GTK_LABEL(sub_lbl), TRUE);
            gtk_widget_add_css_class(sub_lbl, "brulion-muted");
            g_free(sub);
            gtk_box_append(GTK_BOX(outer), sub_lbl);

            /* 7-day clickable history toggles wrapped cleanly for phone width */
            GtkWidget *hist_flow = gtk_flow_box_new();
            gtk_flow_box_set_selection_mode(GTK_FLOW_BOX(hist_flow), GTK_SELECTION_NONE);
            gtk_flow_box_set_column_spacing(GTK_FLOW_BOX(hist_flow), 4);
            gtk_flow_box_set_row_spacing(GTK_FLOW_BOX(hist_flow), 4);
            gtk_flow_box_set_min_children_per_line(GTK_FLOW_BOX(hist_flow), 4);
            gtk_flow_box_set_max_children_per_line(GTK_FLOW_BOX(hist_flow), 7);

            for (int d = 0; d < 7; ++d) {
                if (day_isos[d][0] == '\0') {
                    continue;
                }
                bool checked = journal_content_has_checked_habit(day_bodies[d], name);
                const char *short_day = (strlen(day_isos[d]) == 10u) ? (day_isos[d] + 8) : day_isos[d];
                GtkWidget *tb = gtk_toggle_button_new_with_label(short_day);
                gtk_widget_add_css_class(tb, "brulion-habit-day-btn");
                gtk_toggle_button_set_active(GTK_TOGGLE_BUTTON(tb), checked ? TRUE : FALSE);
                char *day_a11y = g_strdup_printf("%s — %s", name, day_isos[d]);
                brulion_shell_set_a11y(
                    tb,
                    day_a11y,
                    brulion_gtk_ui_text(
                        loc,
                        "Toggle habit history entry for this day",
                        "Przełącz wpis historii nawyku dla tego dnia",
                        "Gewohnheitsverlauf für diesen Tag umschalten"
                    )
                );
                g_free(day_a11y);
                brulion_shell_set_a11y_pressed(tb, checked);

                BrulionHabitToggleRef *href = (BrulionHabitToggleRef *)malloc(sizeof(BrulionHabitToggleRef));
                if (href != NULL) {
                    href->name = g_strdup(name);
                    (void)snprintf(href->date_iso, sizeof(href->date_iso), "%s", day_isos[d]);
                    g_object_set_data_full(G_OBJECT(tb), "brulion-habit-ref", href, habit_toggle_ref_free);
                }
                g_signal_connect(tb, "toggled", G_CALLBACK(on_habit_day_toggled), app);
                gtk_flow_box_insert(GTK_FLOW_BOX(hist_flow), tb, -1);
            }
            gtk_box_append(GTK_BOX(outer), hist_flow);

            GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
            gtk_list_box_row_set_activatable(row, FALSE);
            gtk_list_box_row_set_child(row, outer);
            gtk_list_box_append(app->habits_list, GTK_WIDGET(row));
        }
    }
    app->suppress_habit_toggle = false;

    for (int d = 0; d < 7; ++d) {
        g_free(day_bodies[d]);
    }

    if (count == 0u) {
        gtk_label_set_text(app->habits_output, "No habits configured yet — add one above.");
        brulion_view_append_empty_row(app->habits_list, "Track daily or weekly habits here.");
    } else {
        char *msg = g_strdup_printf("%zu habit(s) tracked · showing %s.", count, target_iso);
        gtk_label_set_text(app->habits_output, msg);
        g_free(msg);
    }
    brulion_json_free(root);
    brulion_rpc_result_free(&res);
    brulion_shell_update_host_banner(app);
}

static void refresh_gym_view(BrulionAppState *app) {
    if (!app->ctrl.session_open || app->gym_output == NULL) {
        return;
    }
    brulion_view_clear_list(app->gym_list);
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "gym.summary", "{}", &res);
    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(app->gym_output, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        brulion_shell_update_host_banner(app);
        return;
    }
    BrulionJsonValue *root = brulion_json_parse(res.json);
    uint64_t sessions = brulion_json_as_u64(brulion_json_get(root, "session_count"), 0u);
    double tonnage = brulion_json_as_number(brulion_json_get(root, "total_tonnage_kg"), 0.0);
    const BrulionJsonValue *prs = brulion_json_get(root, "personal_records");
    const BrulionJsonValue *mvol = brulion_json_get(root, "muscle_volume");
    const BrulionJsonValue *wtrend = brulion_json_get(root, "weight_trend");

    size_t rows_added = 0u;
    if (prs != NULL && prs->kind == BRULION_JSON_ARRAY) {
        for (size_t i = 0u; i < prs->u.arr.len; ++i) {
            const BrulionJsonValue *pr = prs->u.arr.items[i];
            const char *name = brulion_json_as_string(brulion_json_get(pr, "exercise_name"), "Exercise");
            double max_w = brulion_json_as_number(brulion_json_get(pr, "max_weight_kg"), 0.0);
            double e1rm = brulion_json_as_number(brulion_json_get(pr, "max_e1rm_kg"), 0.0);
            char *sub = g_strdup_printf("Max %.1f kg · est. 1RM %.1f kg", max_w, e1rm);
            GtkWidget *row_w = brulion_view_make_item_row(name, sub, "PR");
            g_free(sub);
            GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
            gtk_list_box_row_set_activatable(row, FALSE);
            gtk_list_box_row_set_child(row, row_w);
            gtk_list_box_append(app->gym_list, GTK_WIDGET(row));
            rows_added++;
        }
    }
    if (mvol != NULL && mvol->kind == BRULION_JSON_ARRAY) {
        for (size_t i = 0u; i < mvol->u.arr.len; ++i) {
            const BrulionJsonValue *mv = mvol->u.arr.items[i];
            const char *wk = brulion_json_as_string(brulion_json_get(mv, "week_label"), "");
            const char *muscle = brulion_json_as_string(brulion_json_get(mv, "muscle"), "muscle");
            double sets = brulion_json_as_number(brulion_json_get(mv, "effective_sets"), 0.0);
            double ton = brulion_json_as_number(brulion_json_get(mv, "tonnage_kg"), 0.0);
            char *sub = g_strdup_printf("%s · %.1f effective sets · %.1f kg", wk, sets, ton);
            GtkWidget *row_w = brulion_view_make_item_row(muscle, sub, "volume");
            g_free(sub);
            GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
            gtk_list_box_row_set_activatable(row, FALSE);
            gtk_list_box_row_set_child(row, row_w);
            gtk_list_box_append(app->gym_list, GTK_WIDGET(row));
            rows_added++;
        }
    }
    const BrulionJsonValue *latest_kg = brulion_json_get(wtrend, "latest_kg");
    if (latest_kg != NULL && latest_kg->kind == BRULION_JSON_NUMBER) {
        char *title = g_strdup_printf("Latest bodyweight: %.1f kg", latest_kg->u.num_val);
        GtkWidget *row_w = brulion_view_make_item_row(title, "Bodyweight trend", "weight");
        g_free(title);
        GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
        gtk_list_box_row_set_activatable(row, FALSE);
        gtk_list_box_row_set_child(row, row_w);
        gtk_list_box_append(app->gym_list, GTK_WIDGET(row));
        rows_added++;
    }

    if (sessions == 0u && rows_added == 0u) {
        gtk_label_set_text(app->gym_output, "No workouts logged yet.");
        brulion_view_append_empty_row(app->gym_list, "Log sets in your daily journal with #siłownia or gym.logSet.");
    } else {
        char *msg = g_strdup_printf("%" PRIu64 " session(s) · %.1f kg total tonnage.", sessions, tonnage);
        gtk_label_set_text(app->gym_output, msg);
        g_free(msg);
        if (rows_added == 0u) {
            brulion_view_append_empty_row(app->gym_list, "No personal records or volume summaries yet.");
        }
    }
    brulion_json_free(root);
    brulion_rpc_result_free(&res);
    brulion_shell_update_host_banner(app);
}

void brulion_views_refresh_notes_dest(BrulionAppState *app, const char *dest_id) {
    if (strcmp(dest_id, "journal") == 0) {
        refresh_journal_view(app);
    } else if (strcmp(dest_id, "calendar") == 0) {
        refresh_calendar_view(app);
    } else if (strcmp(dest_id, "tasks") == 0) {
        refresh_tasks_view(app);
    } else if (strcmp(dest_id, "flashcards") == 0) {
        refresh_flashcards_view(app);
    } else if (strcmp(dest_id, "habits") == 0) {
        refresh_habits_view(app);
    } else if (strcmp(dest_id, "gym") == 0) {
        refresh_gym_view(app);
    }
}

void brulion_views_retranslate_notes(BrulionAppState *app) {
    if (app == NULL) {
        return;
    }
    const char *loc = app->ctrl.locale;
    if (app->editor_view != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->editor_view),
            brulion_gtk_ui_text(loc, "Markdown note editor", "Edytor notatek Markdown", "Markdown-Notizeditor"),
            brulion_gtk_ui_text(
                loc,
                "Primary UTF-8 Markdown editor backed by Blood page.read and page.write RPCs",
                "Główny edytor notatek Markdown UTF-8",
                "Primärer UTF-8-Markdown-Editor"
            )
        );
    }
    if (app->vim_entry != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->vim_entry),
            brulion_gtk_ui_text(loc, "Vim key sequence input", "Pole sekwencji klawiszy Vim", "Vim-Tastenfolge eingeben"),
            brulion_gtk_ui_text(loc, "Feeds keys directly to Blood vim.feed RPC", "Przekazuje klawisze do silnika Vim", "Sendet Tasten direkt an die Vim-Engine")
        );
    }
    if (app->journal_capture_entry != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->journal_capture_entry),
            brulion_gtk_ui_text(loc, "Journal quick capture", "Szybki wpis do dziennika", "Schnelleingabe ins Tagebuch"),
            brulion_gtk_ui_text(loc, "Appends an entry to today's journal", "Dodaje wpis do dzisiejszego dziennika", "Fügt dem heutigen Tagebuch einen Eintrag hinzu")
        );
    }
    if (app->journal_capture_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Capture to journal", "Dodaj do dziennika", "Ins Tagebuch übernehmen");
        brulion_shell_set_a11y(GTK_WIDGET(app->journal_capture_btn), lbl, lbl);
    }
    if (app->calendar_widget != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->calendar_widget),
            brulion_gtk_ui_text(loc, "Calendar picker", "Wybór daty w kalendarzu", "Kalenderauswahl"),
            brulion_gtk_ui_text(loc, "Select date to query calendar items", "Wybierz datę, aby wyświetlić elementy kalendarza", "Datum wählen, um Kalendereinträge anzuzeigen")
        );
    }
    if (app->task_add_entry != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->task_add_entry),
            brulion_gtk_ui_text(loc, "New task text", "Treść nowego zadania", "Neuer Aufgabentext"),
            brulion_gtk_ui_text(loc, "Adds a task to the active note or today's journal", "Dodaje zadanie do aktywnej notatki lub dzisiejszego dziennika", "Fügt der aktiven Notiz oder dem Tagebuch eine Aufgabe hinzu")
        );
    }
    if (app->task_add_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Add task", "Dodaj zadanie", "Aufgabe hinzufügen");
        brulion_shell_set_a11y(GTK_WIDGET(app->task_add_btn), lbl, lbl);
    }
    if (app->habit_add_entry != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->habit_add_entry),
            brulion_gtk_ui_text(loc, "New habit name", "Nazwa nowego nawyku", "Neuer Gewohnheitsname"),
            brulion_gtk_ui_text(loc, "Creates a daily habit", "Tworzy codzienny nawyk", "Erstellt eine tägliche Gewohnheit")
        );
    }
    if (app->habit_add_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Add habit", "Dodaj nawyk", "Gewohnheit hinzufügen");
        brulion_shell_set_a11y(GTK_WIDGET(app->habit_add_btn), lbl, lbl);
    }
    if (app->flashcards_refresh_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Refresh due flashcards", "Odśwież fiszki do powtórki", "Fällige Lernkarten aktualisieren");
        brulion_shell_set_a11y(GTK_WIDGET(app->flashcards_refresh_btn), lbl, lbl);
    }
    update_flashcard_review_card(app);
    static const char *const kRateEn[4] = { "Again", "Hard", "Good", "Easy" };
    static const char *const kRatePl[4] = { "Powtórz", "Trudne", "Dobrze", "Łatwe" };
    static const char *const kRateDe[4] = { "Nochmal", "Schwer", "Gut", "Einfach" };
    for (size_t i = 0u; i < 4u; ++i) {
        if (app->flashcards_rate_btns[i] != NULL) {
            const char *lbl = brulion_gtk_ui_text(loc, kRateEn[i], kRatePl[i], kRateDe[i]);
            gtk_button_set_label(app->flashcards_rate_btns[i], lbl);
            brulion_shell_set_a11y(GTK_WIDGET(app->flashcards_rate_btns[i]), lbl, lbl);
        }
    }
    if (app->habit_date_entry != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->habit_date_entry),
            brulion_gtk_ui_text(loc, "Habit log date", "Data wpisu nawyku", "Gewohnheitsdatum"),
            brulion_gtk_ui_text(loc, "ISO YYYY-MM-DD date", "Data w formacie RRRR-MM-DD", "ISO-Datum JJJJ-MM-TT")
        );
    }
    if (app->gym_refresh_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Refresh workout summary", "Odśwież podsumowanie treningu", "Trainingsübersicht aktualisieren");
        brulion_shell_set_a11y(GTK_WIDGET(app->gym_refresh_btn), lbl, lbl);
    }
    if (app->gym_exercise_entry != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->gym_exercise_entry),
            brulion_gtk_ui_text(loc, "Exercise name", "Nazwa ćwiczenia", "Übungsname"),
            brulion_gtk_ui_text(loc, "Name of the exercise to log", "Nazwa ćwiczenia do zapisania", "Name der zu speichernden Übung")
        );
    }
    if (app->gym_weight_entry != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->gym_weight_entry),
            brulion_gtk_ui_text(loc, "Weight", "Ciężar", "Gewicht"),
            brulion_gtk_ui_text(loc, "Weight lifted (comma or dot decimal)", "Podniesiony ciężar (przecinek lub kropka)", "Gehobenes Gewicht (Komma oder Punkt)")
        );
    }
    if (app->gym_reps_entry != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->gym_reps_entry),
            brulion_gtk_ui_text(loc, "Repetitions", "Powtórzenia", "Wiederholungen"),
            brulion_gtk_ui_text(loc, "Number of repetitions per set", "Liczba powtórzeń w serii", "Anzahl der Wiederholungen pro Satz")
        );
    }
    if (app->gym_sets_entry != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->gym_sets_entry),
            brulion_gtk_ui_text(loc, "Sets", "Serie", "Sätze"),
            brulion_gtk_ui_text(loc, "Number of sets performed", "Liczba wykonanych serii", "Anzahl der ausgeführten Sätze")
        );
    }
    if (app->gym_unit_combo != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->gym_unit_combo),
            brulion_gtk_ui_text(loc, "Weight unit", "Jednostka ciężaru", "Gewichtseinheit"),
            brulion_gtk_ui_text(loc, "Select kilograms or pounds", "Wybierz kilogramy lub funty", "Kilogramm oder Pfund wählen")
        );
    }
    if (app->gym_log_set_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Log set", "Zapisz serię", "Satz speichern");
        gtk_button_set_label(app->gym_log_set_btn, lbl);
        brulion_shell_set_a11y(GTK_WIDGET(app->gym_log_set_btn), lbl, lbl);
    }
    if (app->gym_plan_entry != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->gym_plan_entry),
            brulion_gtk_ui_text(loc, "Workout plan name", "Nazwa planu treningowego", "Trainingsplanname"),
            brulion_gtk_ui_text(loc, "Name of the workout plan to start", "Nazwa planu do rozpoczęcia", "Name des zu startenden Plans")
        );
    }
    if (app->gym_plan_exercises_entry != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->gym_plan_exercises_entry),
            brulion_gtk_ui_text(loc, "Plan exercises", "Ćwiczenia w planie", "Planübungen"),
            brulion_gtk_ui_text(loc, "Optional comma-separated exercises", "Opcjonalna lista ćwiczeń oddzielona przecinkami", "Optionale kommagetrennte Übungen")
        );
    }
    if (app->gym_start_plan_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Start plan", "Rozpocznij plan", "Plan starten");
        gtk_button_set_label(app->gym_start_plan_btn, lbl);
        brulion_shell_set_a11y(GTK_WIDGET(app->gym_start_plan_btn), lbl, lbl);
    }
}

/*
 * Brulion Linux GTK4 Shell — Notes & Daily Tracking Views
 * Implements: page, journal, calendar, tasks, flashcards, habits, gym.
 */

#include "brulion_views.h"

#include <inttypes.h>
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

static void on_habit_add_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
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
    if (payload != NULL) {
        (void)snprintf(payload, cap, "{\"name\":\"%s\",\"schedule\":\"daily\"}", esc);
        BrulionRpcResult res;
        (void)brulion_gtk_controller_rpc(&app->ctrl, "habits.create", payload, &res);
        brulion_rpc_result_free(&res);
        free(payload);
    }
    free(esc);
    gtk_editable_set_text(GTK_EDITABLE(app->habit_add_entry), "");
    brulion_views_refresh_notes_dest(app, "habits");
    brulion_shell_drain_events(app);
}

static void on_habit_add_activate(GtkEntry *entry, gpointer user_data) {
    (void)entry;
    on_habit_add_clicked(NULL, user_data);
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

    /* 5. flashcards */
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
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->flashcards_list, "Due flashcards", "Lists flashcards due for review"));
        brulion_shell_set_a11y_controls(ref, GTK_WIDGET(app->flashcards_list));
        g_signal_connect(app->flashcards_list, "row-activated", G_CALLBACK(brulion_view_on_page_row_activated), app);
        gtk_stack_add_named(app->view_stack, scroll, "flashcards");
    }

    /* 6. habits */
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
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading habits…", &app->habits_output));
        brulion_shell_set_a11y_described_by(GTK_WIDGET(app->habit_add_entry), GTK_WIDGET(app->habits_output));
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->habits_list, "Habits summary", "Lists habit streaks and totals"));
        gtk_stack_add_named(app->view_stack, scroll, "habits");
    }

    /* 7. gym */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "gym", &box);
        GtkWidget *ref = gtk_button_new_with_label("Refresh workout summary");
        app->gym_refresh_btn = GTK_BUTTON(ref);
        brulion_shell_set_a11y(ref, "Refresh workout summary", "Reloads gym personal records and volume summary");
        g_object_set_data(G_OBJECT(ref), "brulion-refresh-dest", (gpointer)"gym");
        g_signal_connect(ref, "clicked", G_CALLBACK(on_refresh_dest_clicked), app);
        gtk_box_append(GTK_BOX(box), ref);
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
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "flashcards.due", "{}", &res);
    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(app->flashcards_output, err);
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
            const BrulionJsonValue *card = root->u.arr.items[i];
            const char *q = brulion_json_as_string(brulion_json_get(card, "question"), "(flashcard)");
            const char *deck = brulion_json_as_string(brulion_json_get(card, "deck"), "");
            const char *path = brulion_json_as_string(brulion_json_get(card, "path"), NULL);
            char *sub = (deck[0] != '\0' && path != NULL)
                ? g_strdup_printf("deck: %s · %s", deck, path)
                : g_strdup(path != NULL ? path : deck);
            GtkWidget *row_w = brulion_view_make_item_row(q, sub, "due");
            g_free(sub);
            GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
            gtk_list_box_row_set_child(row, row_w);
            if (path != NULL && path[0] != '\0') {
                g_object_set_data_full(G_OBJECT(row), "brulion-page-id", g_strdup(path), g_free);
            } else {
                gtk_list_box_row_set_activatable(row, FALSE);
            }
            gtk_list_box_append(app->flashcards_list, GTK_WIDGET(row));
        }
    }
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

static void refresh_habits_view(BrulionAppState *app) {
    if (!app->ctrl.session_open || app->habits_output == NULL) {
        return;
    }
    brulion_view_clear_list(app->habits_list);
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "habits.summary", "{}", &res);
    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(app->habits_output, err);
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
            const BrulionJsonValue *h = root->u.arr.items[i];
            const char *name = brulion_json_as_string(brulion_json_get(h, "name"), "(habit)");
            const char *sched = brulion_json_as_string(brulion_json_get(h, "schedule"), "daily");
            uint64_t total = brulion_json_as_u64(brulion_json_get(h, "total_checks"), 0u);
            uint64_t cur = brulion_json_as_u64(brulion_json_get(h, "current_streak"), 0u);
            uint64_t best = brulion_json_as_u64(brulion_json_get(h, "longest_streak"), 0u);
            char *sub = g_strdup_printf("%s · %" PRIu64 " total check(s) · best streak: %" PRIu64, sched, total, best);
            char *badge = g_strdup_printf("streak %" PRIu64, cur);
            GtkWidget *row_w = brulion_view_make_item_row(name, sub, badge);
            g_free(sub);
            g_free(badge);
            GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
            gtk_list_box_row_set_activatable(row, FALSE);
            gtk_list_box_row_set_child(row, row_w);
            gtk_list_box_append(app->habits_list, GTK_WIDGET(row));
        }
    }
    if (count == 0u) {
        gtk_label_set_text(app->habits_output, "No habits configured yet — add one above.");
        brulion_view_append_empty_row(app->habits_list, "Track daily or weekly habits here.");
    } else {
        char *msg = g_strdup_printf("%zu habit(s) tracked.", count);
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
    if (app->gym_refresh_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Refresh workout summary", "Odśwież podsumowanie treningu", "Trainingsübersicht aktualisieren");
        brulion_shell_set_a11y(GTK_WIDGET(app->gym_refresh_btn), lbl, lbl);
    }
}

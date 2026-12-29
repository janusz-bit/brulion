/*
 * Brulion Linux GTK4 Shell — Notes & Daily Tracking Views
 * Implements: page, journal, calendar, tasks, flashcards, habits, gym.
 */

#include "brulion_views.h"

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
    gtk_label_set_xalign(GTK_LABEL(lbl), 0.0f);
    gtk_box_append(GTK_BOX(box), lbl);
    return box;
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
    size_t cap = strlen(esc) + 64u;
    char *payload = (char *)malloc(cap);
    if (payload != NULL) {
        (void)snprintf(payload, cap, "{\"date\":\"2026-12-27\",\"text\":\"%s\"}", esc);
        BrulionRpcResult res;
        (void)brulion_gtk_controller_rpc(&app->ctrl, "journal.capture", payload, &res);
        brulion_rpc_result_free(&res);
        free(payload);
    }
    free(esc);
    gtk_editable_set_text(GTK_EDITABLE(app->journal_capture_entry), "");
    brulion_views_refresh_notes_dest(app, "journal");
    brulion_shell_drain_events(app);
    brulion_shell_refresh_tree(app);
}

static void on_task_add_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    const char *text = gtk_editable_get_text(GTK_EDITABLE(app->task_add_entry));
    if (text == NULL || text[0] == '\0') {
        return;
    }
    char *esc = brulion_gtk_json_escape(text);
    if (esc == NULL) {
        return;
    }
    size_t cap = strlen(esc) + 96u;
    char *payload = (char *)malloc(cap);
    if (payload != NULL) {
        (void)snprintf(payload, cap, "{\"pageId\":\"Welcome.md\",\"text\":\"%s\"}", esc);
        BrulionRpcResult res;
        (void)brulion_gtk_controller_rpc(&app->ctrl, "tasks.add", payload, &res);
        brulion_rpc_result_free(&res);
        free(payload);
    }
    free(esc);
    gtk_editable_set_text(GTK_EDITABLE(app->task_add_entry), "");
    brulion_views_refresh_notes_dest(app, "tasks");
    brulion_shell_drain_events(app);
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

static void on_calendar_day_selected(GtkCalendar *cal, gpointer user_data) {
    (void)cal;
    BrulionAppState *app = (BrulionAppState *)user_data;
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
    brulion_shell_set_a11y(
        GTK_WIDGET(app->editor_view),
        "Markdown note editor",
        "Primary UTF-8 Markdown editor backed by Blood page.read and page.write RPCs"
    );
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
    brulion_shell_set_a11y(GTK_WIDGET(app->vim_entry), "Vim key sequence input", "Feeds keys directly to Blood vim.feed RPC");
    g_signal_connect(app->vim_entry, "activate", G_CALLBACK(on_vim_entry_activate), app);
    gtk_box_append(GTK_BOX(app->vim_bar), GTK_WIDGET(app->vim_entry));

    app->vim_output_lbl = GTK_LABEL(gtk_label_new("vim.feed ready"));
    gtk_label_set_ellipsize(app->vim_output_lbl, PANGO_ELLIPSIZE_END);
    gtk_label_set_max_width_chars(app->vim_output_lbl, 42);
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
        brulion_shell_set_a11y(GTK_WIDGET(app->journal_capture_entry), "Journal quick capture", "Appends an entry via journal.capture RPC");
        GtkWidget *cap_btn = gtk_button_new_with_label("Capture");
        gtk_widget_add_css_class(cap_btn, "brulion-accent-button");
        g_signal_connect(cap_btn, "clicked", G_CALLBACK(on_journal_capture_clicked), app);
        gtk_box_append(GTK_BOX(row), GTK_WIDGET(app->journal_capture_entry));
        gtk_box_append(GTK_BOX(row), cap_btn);
        gtk_box_append(GTK_BOX(box), row);
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading journal.dayPage…", &app->journal_output));
        gtk_stack_add_named(app->view_stack, scroll, "journal");
    }

    /* 3. calendar */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "calendar", &box);
        app->calendar_widget = GTK_CALENDAR(gtk_calendar_new());
        brulion_shell_set_a11y(GTK_WIDGET(app->calendar_widget), "Calendar picker", "Select date to query calendar.range");
        g_signal_connect(app->calendar_widget, "day-selected", G_CALLBACK(on_calendar_day_selected), app);
        gtk_box_append(GTK_BOX(box), GTK_WIDGET(app->calendar_widget));
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading calendar.range…", &app->calendar_output));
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
        brulion_shell_set_a11y(GTK_WIDGET(app->task_add_entry), "New task text", "Adds a task via tasks.add RPC");
        GtkWidget *add_btn = gtk_button_new_with_label("Add task");
        gtk_widget_add_css_class(add_btn, "brulion-accent-button");
        g_signal_connect(add_btn, "clicked", G_CALLBACK(on_task_add_clicked), app);
        gtk_box_append(GTK_BOX(row), GTK_WIDGET(app->task_add_entry));
        gtk_box_append(GTK_BOX(row), add_btn);
        gtk_box_append(GTK_BOX(box), row);
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading tasks.list…", &app->tasks_output));
        gtk_stack_add_named(app->view_stack, scroll, "tasks");
    }

    /* 5. flashcards */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "flashcards", &box);
        GtkWidget *ref = gtk_button_new_with_label("Refresh due cards");
        g_object_set_data(G_OBJECT(ref), "brulion-refresh-dest", (gpointer)"flashcards");
        g_signal_connect(ref, "clicked", G_CALLBACK(on_refresh_dest_clicked), app);
        gtk_box_append(GTK_BOX(box), ref);
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading flashcards.due…", &app->flashcards_output));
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
        brulion_shell_set_a11y(GTK_WIDGET(app->habit_add_entry), "New habit name", "Creates a habit via habits.create RPC");
        GtkWidget *add_btn = gtk_button_new_with_label("Add habit");
        gtk_widget_add_css_class(add_btn, "brulion-accent-button");
        g_signal_connect(add_btn, "clicked", G_CALLBACK(on_habit_add_clicked), app);
        gtk_box_append(GTK_BOX(row), GTK_WIDGET(app->habit_add_entry));
        gtk_box_append(GTK_BOX(row), add_btn);
        gtk_box_append(GTK_BOX(box), row);
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading habits.summary…", &app->habits_output));
        gtk_stack_add_named(app->view_stack, scroll, "habits");
    }

    /* 7. gym */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "gym", &box);
        GtkWidget *ref = gtk_button_new_with_label("Refresh workout summary");
        g_object_set_data(G_OBJECT(ref), "brulion-refresh-dest", (gpointer)"gym");
        g_signal_connect(ref, "clicked", G_CALLBACK(on_refresh_dest_clicked), app);
        gtk_box_append(GTK_BOX(box), ref);
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading gym.summary…", &app->gym_output));
        gtk_stack_add_named(app->view_stack, scroll, "gym");
    }
}

static void refresh_label_from_rpc(
    BrulionAppState *app,
    const char *method,
    const char *params_json,
    GtkLabel *target
) {
    if (target == NULL || !app->ctrl.session_open) {
        return;
    }
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, method, params_json, &res);
    if ((st == BRULION_BLOOD_STATUS_OK || st == BRULION_BLOOD_STATUS_RPC_ERROR) && res.json != NULL) {
        gtk_label_set_text(target, res.json);
    } else {
        gtk_label_set_text(target, "RPC call unavailable");
    }
    brulion_shell_update_host_banner(app);
    brulion_rpc_result_free(&res);
}

void brulion_views_refresh_notes_dest(BrulionAppState *app, const char *dest_id) {
    if (strcmp(dest_id, "journal") == 0) {
        refresh_label_from_rpc(app, "journal.dayPage", "{\"date\":\"2026-12-27\"}", app->journal_output);
    } else if (strcmp(dest_id, "calendar") == 0) {
        refresh_label_from_rpc(
            app,
            "calendar.range",
            "{\"start\":\"2026-12-01\",\"end\":\"2027-01-31\"}",
            app->calendar_output
        );
    } else if (strcmp(dest_id, "tasks") == 0) {
        refresh_label_from_rpc(app, "tasks.list", "{\"includeDone\":true}", app->tasks_output);
    } else if (strcmp(dest_id, "flashcards") == 0) {
        refresh_label_from_rpc(app, "flashcards.due", "{}", app->flashcards_output);
    } else if (strcmp(dest_id, "habits") == 0) {
        refresh_label_from_rpc(app, "habits.summary", "{}", app->habits_output);
    } else if (strcmp(dest_id, "gym") == 0) {
        refresh_label_from_rpc(app, "gym.summary", "{}", app->gym_output);
    }
}

/*
 * Brulion Linux GTK4 Shell — All 6 Auxiliary Views & Dialogs
 * Implements: StartView, IntroView, DrawingBoard (real Cairo stroke canvas),
 *             ScanView, BackupsView, LogsView.
 */

#include "brulion_views.h"

#include <inttypes.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct StartCtx {
    BrulionAppState *app;
    GtkEntry *vault_entry;
    GtkLabel *status_lbl;
} StartCtx;

#define BRULION_QR_MIN_SIZE 21u
#define BRULION_QR_MAX_SIZE 177u
#define BRULION_QR_QUIET_ZONE 4u

typedef struct ScanCtx {
    BrulionAppState *app;
    GtkEntry *qr_entry;
    GtkDrawingArea *qr_area;
    GtkLabel *output_lbl;
    uint8_t *qr_modules;
    size_t qr_size;
    uint64_t qr_version;
    uint64_t qr_mask;
    bool qr_valid;
} ScanCtx;

typedef struct BackupsCtx {
    BrulionAppState *app;
    GtkLabel *output_lbl;
} BackupsCtx;

typedef struct LogsCtx {
    BrulionAppState *app;
    GtkLabel *output_lbl;
} LogsCtx;

/* -------------------------------------------------------------------------
 * DrawingBoard — real Cairo freehand stroke canvas
 * ------------------------------------------------------------------------- */

void brulion_views_draw_add_point(BrulionAppState *app, double x, double y, bool new_stroke) {
    if (app->draw_point_count >= BRULION_DRAW_MAX_POINTS) {
        return;
    }
    if (new_stroke) {
        if (app->draw_stroke_count >= BRULION_DRAW_MAX_STROKES) {
            return;
        }
        BrulionDrawStroke *s = &app->draw_strokes[app->draw_stroke_count++];
        s->start = app->draw_point_count;
        s->count = 0u;
        s->r = app->draw_color_r;
        s->g = app->draw_color_g;
        s->b = app->draw_color_b;
        s->width = app->draw_width > 0.5 ? app->draw_width : 2.5;
    } else if (app->draw_stroke_count == 0u) {
        return;
    }
    app->draw_points[app->draw_point_count].x = x;
    app->draw_points[app->draw_point_count].y = y;
    app->draw_point_count++;
    app->draw_strokes[app->draw_stroke_count - 1u].count++;
    if (app->draw_area != NULL) {
        gtk_widget_queue_draw(GTK_WIDGET(app->draw_area));
    }
}

void brulion_views_draw_clear(BrulionAppState *app) {
    app->draw_point_count = 0u;
    app->draw_stroke_count = 0u;
    if (app->draw_area != NULL) {
        gtk_widget_queue_draw(GTK_WIDGET(app->draw_area));
    }
    if (app->draw_status_label != NULL) {
        gtk_label_set_text(app->draw_status_label, "Canvas cleared (0 strokes).");
    }
}

void brulion_views_draw_render(BrulionAppState *app, cairo_t *cr, int width, int height) {
    (void)width;
    (void)height;
    if (app == NULL || cr == NULL) {
        return;
    }

    if (app->ctrl.dark_theme) {
        cairo_set_source_rgb(cr, 0.08, 0.08, 0.09);
    } else {
        cairo_set_source_rgb(cr, 0.99, 0.99, 1.0);
    }
    cairo_paint(cr);

    cairo_set_line_cap(cr, CAIRO_LINE_CAP_ROUND);
    cairo_set_line_join(cr, CAIRO_LINE_JOIN_ROUND);

    for (size_t i = 0u; i < app->draw_stroke_count; ++i) {
        const BrulionDrawStroke *s = &app->draw_strokes[i];
        if (s->count == 0u) {
            continue;
        }
        cairo_set_source_rgb(cr, s->r, s->g, s->b);
        cairo_set_line_width(cr, s->width);
        const BrulionDrawPoint *p0 = &app->draw_points[s->start];
        if (s->count == 1u) {
            cairo_arc(cr, p0->x, p0->y, s->width * 0.5, 0.0, 2.0 * G_PI);
            cairo_fill(cr);
            continue;
        }
        cairo_move_to(cr, p0->x, p0->y);
        for (size_t k = 1u; k < s->count; ++k) {
            const BrulionDrawPoint *pk = &app->draw_points[s->start + k];
            cairo_line_to(cr, pk->x, pk->y);
        }
        cairo_stroke(cr);
    }
}

static void draw_board_render(
    GtkDrawingArea *area,
    cairo_t *cr,
    int width,
    int height,
    gpointer user_data
) {
    (void)area;
    brulion_views_draw_render((BrulionAppState *)user_data, cr, width, height);
}

static void on_drag_begin(GtkGestureDrag *gesture, double start_x, double start_y, gpointer user_data) {
    (void)gesture;
    BrulionAppState *app = (BrulionAppState *)user_data;
    brulion_views_draw_add_point(app, start_x, start_y, true);
}

static void on_drag_update(GtkGestureDrag *gesture, double offset_x, double offset_y, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    double sx = 0.0;
    double sy = 0.0;
    if (gtk_gesture_drag_get_start_point(gesture, &sx, &sy)) {
        brulion_views_draw_add_point(app, sx + offset_x, sy + offset_y, false);
    }
}

static void on_draw_color_clicked(GtkButton *btn, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    const char *c = (const char *)g_object_get_data(G_OBJECT(btn), "brulion-ink");
    if (c == NULL) {
        return;
    }
    if (strcmp(c, "coral") == 0) {
        app->draw_color_r = 1.0; app->draw_color_g = 0.48; app->draw_color_b = 0.40;
    } else if (strcmp(c, "blue") == 0) {
        app->draw_color_r = 0.53; app->draw_color_g = 0.72; app->draw_color_b = 1.0;
    } else {
        app->draw_color_r = app->ctrl.dark_theme ? 0.93 : 0.12;
        app->draw_color_g = app->ctrl.dark_theme ? 0.93 : 0.14;
        app->draw_color_b = app->ctrl.dark_theme ? 0.94 : 0.19;
    }
}

static void on_draw_clear_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    brulion_views_draw_clear((BrulionAppState *)user_data);
}

static bool append_json_double(GString *out, double val) {
    if (out == NULL || !isfinite(val) || fabs(val) > 1000000.0) {
        return false;
    }
    if (val == 0.0) {
        val = 0.0;
    }
    char buf[G_ASCII_DTOSTR_BUF_SIZE + 16];
    char *res = g_ascii_formatd(buf, sizeof(buf), "%.6f", val);
    if (res == NULL || res[0] == '\0') {
        return false;
    }
    char *dot = strchr(res, '.');
    if (dot != NULL) {
        size_t len = strlen(res);
        while (len > 0u && res[len - 1u] == '0') {
            res[--len] = '\0';
        }
        if (len > 0u && res[len - 1u] == '.') {
            res[--len] = '\0';
        }
    }
    g_string_append(out, res);
    return true;
}

static bool format_rgb_hex(double r, double g, double b, char out[8]) {
    if (!isfinite(r) || !isfinite(g) || !isfinite(b)) {
        return false;
    }
    double cr = fmin(1.0, fmax(0.0, r));
    double cg = fmin(1.0, fmax(0.0, g));
    double cb = fmin(1.0, fmax(0.0, b));
    unsigned int ri = (unsigned int)floor(cr * 255.0 + 0.5);
    unsigned int gi = (unsigned int)floor(cg * 255.0 + 0.5);
    unsigned int bi = (unsigned int)floor(cb * 255.0 + 0.5);
    int n = snprintf(out, 8u, "#%02x%02x%02x", ri, gi, bi);
    return n == 7;
}

static bool parse_element_count(const char *json, uint64_t *out_count) {
    if (json == NULL || out_count == NULL) {
        return false;
    }
    const char *key = strstr(json, "\"element_count\"");
    if (key == NULL) {
        return false;
    }
    const char *p = key + strlen("\"element_count\"");
    while (*p == ' ' || *p == '\t' || *p == '\r' || *p == '\n') {
        p++;
    }
    if (*p != ':') {
        return false;
    }
    p++;
    while (*p == ' ' || *p == '\t' || *p == '\r' || *p == '\n') {
        p++;
    }
    if (*p < '0' || *p > '9') {
        return false;
    }
    char *endptr = NULL;
    guint64 val = g_ascii_strtoull(p, &endptr, 10);
    if (endptr == p) {
        return false;
    }
    *out_count = (uint64_t)val;
    return true;
}

static GString *build_drawing_save_payload(
    const BrulionAppState *app,
    const char *path,
    size_t *out_strokes,
    size_t *out_points,
    char *err_buf,
    size_t err_cap
) {
    if (app == NULL || path == NULL || path[0] == '\0') {
        (void)snprintf(err_buf, err_cap, "Could not save drawing: invalid app state or path.");
        return NULL;
    }
    if (app->draw_stroke_count > BRULION_DRAW_MAX_STROKES
        || app->draw_point_count > BRULION_DRAW_MAX_POINTS) {
        (void)snprintf(err_buf, err_cap, "Could not save drawing: stroke buffer bounds exceeded.");
        return NULL;
    }

    char *esc_path = brulion_gtk_json_escape(path);
    if (esc_path == NULL) {
        (void)snprintf(err_buf, err_cap, "Could not save drawing: out of memory escaping path.");
        return NULL;
    }

    const char *bg = app->ctrl.dark_theme ? "#141417" : "#fcfcff";
    GString *out = g_string_sized_new(256u + app->draw_point_count * 40u);
    g_string_append_printf(
        out,
        "{\"path\":\"%s\",\"doc\":{\"version\":1,\"background\":\"%s\",\"elements\":[",
        esc_path,
        bg
    );
    free(esc_path);

    size_t emitted = 0u;
    size_t total_points = 0u;

    for (size_t i = 0u; i < app->draw_stroke_count; ++i) {
        const BrulionDrawStroke *s = &app->draw_strokes[i];
        if (s->start > app->draw_point_count || s->count > app->draw_point_count - s->start) {
            (void)snprintf(err_buf, err_cap, "Could not save drawing: stroke %zu point range out of bounds.", i + 1u);
            g_string_free(out, TRUE);
            return NULL;
        }
        if (s->count == 0u) {
            continue;
        }
        if (!isfinite(s->width) || s->width <= 0.0 || s->width > 200.0) {
            (void)snprintf(err_buf, err_cap, "Could not save drawing: stroke %zu has invalid width.", i + 1u);
            g_string_free(out, TRUE);
            return NULL;
        }
        char color_hex[8];
        if (!format_rgb_hex(s->r, s->g, s->b, color_hex)) {
            (void)snprintf(err_buf, err_cap, "Could not save drawing: stroke %zu has invalid color.", i + 1u);
            g_string_free(out, TRUE);
            return NULL;
        }

        const BrulionDrawPoint *pts = &app->draw_points[s->start];
        if (!isfinite(pts[0].x) || !isfinite(pts[0].y)) {
            (void)snprintf(err_buf, err_cap, "Could not save drawing: stroke %zu has non-finite point.", i + 1u);
            g_string_free(out, TRUE);
            return NULL;
        }
        double min_x = pts[0].x;
        double min_y = pts[0].y;
        double max_x = min_x;
        double max_y = min_y;
        for (size_t k = 1u; k < s->count; ++k) {
            if (!isfinite(pts[k].x) || !isfinite(pts[k].y)) {
                (void)snprintf(err_buf, err_cap, "Could not save drawing: stroke %zu has non-finite point.", i + 1u);
                g_string_free(out, TRUE);
                return NULL;
            }
            if (pts[k].x < min_x) { min_x = pts[k].x; }
            if (pts[k].y < min_y) { min_y = pts[k].y; }
            if (pts[k].x > max_x) { max_x = pts[k].x; }
            if (pts[k].y > max_y) { max_y = pts[k].y; }
        }

        if (emitted > 0u) {
            g_string_append_c(out, ',');
        }
        emitted++;

        g_string_append_printf(out, "{\"id\":\"stroke-%zu\",\"type\":\"freedraw\",\"x\":", emitted);
        bool ok = append_json_double(out, min_x);
        g_string_append(out, ",\"y\":");
        ok = ok && append_json_double(out, min_y);
        g_string_append(out, ",\"width\":");
        ok = ok && append_json_double(out, max_x - min_x);
        g_string_append(out, ",\"height\":");
        ok = ok && append_json_double(out, max_y - min_y);
        g_string_append_printf(out, ",\"strokeColor\":\"%s\",\"backgroundColor\":\"transparent\",\"strokeWidth\":", color_hex);
        ok = ok && append_json_double(out, s->width);
        g_string_append(out, ",\"opacity\":100,\"points\":[");
        for (size_t k = 0u; k < s->count && ok; ++k) {
            if (k > 0u) {
                g_string_append_c(out, ',');
            }
            g_string_append(out, "{\"x\":");
            ok = append_json_double(out, pts[k].x - min_x);
            g_string_append(out, ",\"y\":");
            ok = ok && append_json_double(out, pts[k].y - min_y);
            g_string_append(out, ",\"pressure\":0.5}");
        }
        if (!ok) {
            (void)snprintf(err_buf, err_cap, "Could not save drawing: failed to format stroke %zu coordinates.", i + 1u);
            g_string_free(out, TRUE);
            return NULL;
        }
        g_string_append(out, "]}");
        total_points += s->count;
    }

    g_string_append(out, "]}}");
    if (out_strokes != NULL) {
        *out_strokes = emitted;
    }
    if (out_points != NULL) {
        *out_points = total_points;
    }
    return out;
}

static void on_draw_save_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    size_t saved_strokes = 0u;
    size_t saved_points = 0u;
    char msg[512];
    msg[0] = '\0';

    GString *payload = build_drawing_save_payload(
        app,
        "Rysunki/Sketch.drawing.json",
        &saved_strokes,
        &saved_points,
        msg,
        sizeof(msg)
    );
    if (payload == NULL) {
        if (app->draw_status_label != NULL) {
            gtk_label_set_text(app->draw_status_label, msg);
        }
        brulion_shell_append_log(app, msg);
        return;
    }

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(
        &app->ctrl,
        "drawing.save",
        payload->str,
        &res
    );
    g_string_free(payload, TRUE);

    uint64_t reported_count = 0u;
    bool has_valid_reply = (st == BRULION_BLOOD_STATUS_OK
                            && !res.is_rpc_error
                            && res.json != NULL
                            && res.json[0] != '\0'
                            && strstr(res.json, "\"error\"") == NULL
                            && strstr(res.json, "\"ok\":false") == NULL
                            && parse_element_count(res.json, &reported_count));

    if (has_valid_reply && reported_count == (uint64_t)saved_strokes) {
        (void)snprintf(
            msg,
            sizeof(msg),
            "Saved %zu stroke(s) (%zu pts) via drawing.save.",
            saved_strokes,
            saved_points
        );
    } else if (has_valid_reply) {
        (void)snprintf(
            msg,
            sizeof(msg),
            "Could not save drawing: saved %" PRIu64 " of %zu stroke(s).",
            reported_count,
            saved_strokes
        );
    } else {
        (void)snprintf(
            msg,
            sizeof(msg),
            "Could not save drawing (status=%u): %s",
            st,
            res.json != NULL ? res.json : "error"
        );
    }
    if (app->draw_status_label != NULL) {
        gtk_label_set_text(app->draw_status_label, msg);
    }
    brulion_shell_append_log(app, msg);
    brulion_rpc_result_free(&res);
}

/* -------------------------------------------------------------------------
 * Aux dialog button callbacks
 * ------------------------------------------------------------------------- */

static void on_start_open_vault(GtkButton *btn, gpointer user_data) {
    (void)btn;
    StartCtx *ctx = (StartCtx *)user_data;
    const char *raw_path = gtk_editable_get_text(GTK_EDITABLE(ctx->vault_entry));
    char *trimmed = g_strdup(raw_path != NULL ? raw_path : "");
    g_strstrip(trimmed);
    if (trimmed[0] == '\0') {
        gtk_label_set_text(ctx->status_lbl, "Vault path cannot be empty.");
        brulion_shell_update_status_bar(ctx->app, "Invalid vault path");
        g_free(trimmed);
        return;
    }

    BrulionRpcResult res;
    char err_buf[512];
    err_buf[0] = '\0';
    bool ok = brulion_shell_open_or_create_disk_vault(
        ctx->app,
        trimmed,
        true,
        &res,
        err_buf,
        sizeof(err_buf)
    );
    if (ok && res.json != NULL) {
        gtk_label_set_text(ctx->status_lbl, res.json);
        brulion_shell_update_status_bar(ctx->app, "Vault switched");
    } else {
        const char *msg = err_buf[0] != '\0' ? err_buf : "Vault open/create failed.";
        gtk_label_set_text(ctx->status_lbl, msg);
        brulion_shell_update_status_bar(ctx->app, "Vault switch failed");
        brulion_shell_append_log(ctx->app, msg);
    }
    brulion_rpc_result_free(&res);
    g_free(trimmed);
}

static void on_start_vault_activate(GtkEntry *entry, gpointer user_data) {
    (void)entry;
    on_start_open_vault(NULL, user_data);
}

static void scan_ctx_free(gpointer data) {
    ScanCtx *ctx = (ScanCtx *)data;
    if (ctx == NULL) {
        return;
    }
    free(ctx->qr_modules);
    g_free(ctx);
}

static bool parse_qr_matrix_json(
    const char *json,
    uint8_t **out_modules,
    size_t *out_size,
    uint64_t *out_version,
    uint64_t *out_mask
) {
    if (json == NULL || out_modules == NULL || out_size == NULL
        || out_version == NULL || out_mask == NULL) {
        return false;
    }
    *out_modules = NULL;
    *out_size = 0u;
    *out_version = 0u;
    *out_mask = 0u;

    BrulionJsonValue *root = brulion_json_parse(json);
    if (root == NULL || root->kind != BRULION_JSON_OBJECT) {
        brulion_json_free(root);
        return false;
    }

    const BrulionJsonValue *size_val = brulion_json_get(root, "size");
    const BrulionJsonValue *mods_val = brulion_json_get(root, "modules");
    if (size_val == NULL || size_val->kind != BRULION_JSON_NUMBER
        || !isfinite(size_val->u.num_val) || size_val->u.num_val < (double)BRULION_QR_MIN_SIZE
        || size_val->u.num_val > (double)BRULION_QR_MAX_SIZE
        || floor(size_val->u.num_val) != size_val->u.num_val
        || mods_val == NULL || mods_val->kind != BRULION_JSON_ARRAY) {
        brulion_json_free(root);
        return false;
    }

    size_t sz = (size_t)size_val->u.num_val;
    if ((sz - 17u) % 4u != 0u) {
        brulion_json_free(root);
        return false;
    }
    size_t total = sz * sz;
    if (mods_val->u.arr.len != total) {
        brulion_json_free(root);
        return false;
    }

    uint8_t *mods = (uint8_t *)malloc(total);
    if (mods == NULL) {
        brulion_json_free(root);
        return false;
    }
    for (size_t i = 0u; i < total; ++i) {
        const BrulionJsonValue *cell = mods_val->u.arr.items[i];
        if (cell == NULL || cell->kind != BRULION_JSON_BOOL) {
            free(mods);
            brulion_json_free(root);
            return false;
        }
        mods[i] = cell->u.bool_val ? 1u : 0u;
    }

    uint64_t ver = (uint64_t)((sz - 17u) / 4u);
    const BrulionJsonValue *ver_val = brulion_json_get(root, "version");
    if (ver_val != NULL && ver_val->kind == BRULION_JSON_NUMBER
        && isfinite(ver_val->u.num_val) && ver_val->u.num_val >= 1.0 && ver_val->u.num_val <= 40.0
        && floor(ver_val->u.num_val) == ver_val->u.num_val) {
        ver = (uint64_t)ver_val->u.num_val;
    }

    uint64_t mask = 0u;
    const BrulionJsonValue *mask_val = brulion_json_get(root, "mask");
    if (mask_val != NULL && mask_val->kind == BRULION_JSON_NUMBER
        && isfinite(mask_val->u.num_val) && mask_val->u.num_val >= 0.0 && mask_val->u.num_val <= 7.0
        && floor(mask_val->u.num_val) == mask_val->u.num_val) {
        mask = (uint64_t)mask_val->u.num_val;
    }

    brulion_json_free(root);
    *out_modules = mods;
    *out_size = sz;
    *out_version = ver;
    *out_mask = mask;
    return true;
}

static void scan_qr_draw_render(
    GtkDrawingArea *area,
    cairo_t *cr,
    int width,
    int height,
    gpointer user_data
) {
    (void)area;
    const ScanCtx *ctx = (const ScanCtx *)user_data;
    if (ctx == NULL || cr == NULL || width <= 0 || height <= 0) {
        return;
    }

    bool dark_theme = ctx->app != NULL && ctx->app->ctrl.dark_theme;
    if (dark_theme) {
        cairo_set_source_rgb(cr, 0.08, 0.08, 0.09);
    } else {
        cairo_set_source_rgb(cr, 0.94, 0.95, 0.96);
    }
    cairo_paint(cr);

    if (!ctx->qr_valid || ctx->qr_modules == NULL || ctx->qr_size < BRULION_QR_MIN_SIZE) {
        if (dark_theme) {
            cairo_set_source_rgb(cr, 0.23, 0.23, 0.26);
        } else {
            cairo_set_source_rgb(cr, 0.72, 0.75, 0.80);
        }
        cairo_set_line_width(cr, 1.5);
        cairo_rectangle(cr, 18.0, 18.0, (double)width - 36.0, (double)height - 36.0);
        cairo_stroke(cr);
        return;
    }

    size_t total_modules = ctx->qr_size + 2u * BRULION_QR_QUIET_ZONE;
    double min_dim = (double)(width < height ? width : height);
    double cell = floor(min_dim / (double)total_modules);
    if (cell < 1.0) {
        cell = min_dim / (double)total_modules;
    }
    double side = cell * (double)total_modules;
    double ox = floor(((double)width - side) * 0.5);
    double oy = floor(((double)height - side) * 0.5);

    cairo_set_antialias(cr, CAIRO_ANTIALIAS_NONE);
    /* Always render a high-contrast white quiet zone and black modules for scannability. */
    cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
    cairo_rectangle(cr, ox, oy, side, side);
    cairo_fill(cr);

    cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
    for (size_t y = 0u; y < ctx->qr_size; ++y) {
        size_t x = 0u;
        while (x < ctx->qr_size) {
            if (ctx->qr_modules[y * ctx->qr_size + x] != 0u) {
                size_t run = 1u;
                while (x + run < ctx->qr_size
                       && ctx->qr_modules[y * ctx->qr_size + x + run] != 0u) {
                    run++;
                }
                cairo_rectangle(
                    cr,
                    ox + (double)(x + BRULION_QR_QUIET_ZONE) * cell,
                    oy + (double)(y + BRULION_QR_QUIET_ZONE) * cell,
                    (double)run * cell,
                    cell
                );
                x += run;
            } else {
                x++;
            }
        }
    }
    cairo_fill(cr);
}

static gboolean on_aux_dialog_key_pressed(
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
        GtkWindow *win = GTK_WINDOW(user_data);
        GtkWindow *parent = gtk_window_get_transient_for(win);
        gtk_window_destroy(win);
        if (parent != NULL) {
            gtk_window_present(parent);
        }
        return TRUE;
    }
    return FALSE;
}

static void on_scan_encode_qr(GtkButton *btn, gpointer user_data) {
    (void)btn;
    ScanCtx *ctx = (ScanCtx *)user_data;
    const char *text = gtk_editable_get_text(GTK_EDITABLE(ctx->qr_entry));
    if (text == NULL || text[0] == '\0') {
        text = "brulion://note/Welcome.md";
    }
    char *esc = brulion_gtk_json_escape(text);
    if (esc == NULL) {
        return;
    }
    free(ctx->qr_modules);
    ctx->qr_modules = NULL;
    ctx->qr_size = 0u;
    ctx->qr_version = 0u;
    ctx->qr_mask = 0u;
    ctx->qr_valid = false;

    size_t cap = strlen(esc) + 48u;
    char *payload = (char *)malloc(cap);
    if (payload != NULL) {
        (void)snprintf(payload, cap, "{\"text\":\"%s\"}", esc);
        BrulionRpcResult res;
        uint32_t st = brulion_gtk_controller_rpc(&ctx->app->ctrl, "qr.encode", payload, &res);
        if (st == BRULION_BLOOD_STATUS_OK && !res.is_rpc_error && res.json != NULL) {
            uint8_t *mods = NULL;
            size_t sz = 0u;
            uint64_t ver = 0u;
            uint64_t mask = 0u;
            if (parse_qr_matrix_json(res.json, &mods, &sz, &ver, &mask)) {
                ctx->qr_modules = mods;
                ctx->qr_size = sz;
                ctx->qr_version = ver;
                ctx->qr_mask = mask;
                ctx->qr_valid = true;

                char *summary = g_strdup_printf(
                    "QR v%" PRIu64 " · %zu×%zu modules · mask %" PRIu64 " · %zu B\n\nPayload:\n%s",
                    ver,
                    sz,
                    sz,
                    mask,
                    strlen(text),
                    text
                );
                gtk_label_set_text(ctx->output_lbl, summary);
                if (ctx->qr_area != NULL) {
                    char a11y_desc[192];
                    (void)snprintf(
                        a11y_desc,
                        sizeof(a11y_desc),
                        "QR code version %" PRIu64 ", %zu by %zu modules, %zu bytes",
                        ver,
                        sz,
                        sz,
                        strlen(text)
                    );
                    brulion_shell_set_a11y(GTK_WIDGET(ctx->qr_area), "Encoded QR code", a11y_desc);
                }
                g_free(summary);
            } else {
                gtk_label_set_text(
                    ctx->output_lbl,
                    "Could not parse QR matrix returned by qr.encode."
                );
                if (ctx->qr_area != NULL) {
                    brulion_shell_set_a11y(
                        GTK_WIDGET(ctx->qr_area),
                        "QR code preview",
                        "No valid QR matrix available"
                    );
                }
            }
        } else if ((st == BRULION_BLOOD_STATUS_OK || st == BRULION_BLOOD_STATUS_RPC_ERROR)
                   && res.json != NULL) {
            char *err_msg = brulion_view_extract_rpc_error(res.json);
            gtk_label_set_text(ctx->output_lbl, err_msg);
            g_free(err_msg);
            if (ctx->qr_area != NULL) {
                brulion_shell_set_a11y(
                    GTK_WIDGET(ctx->qr_area),
                    "QR code preview",
                    "QR encoding failed"
                );
            }
        } else {
            gtk_label_set_text(ctx->output_lbl, "qr.encode unavailable");
            if (ctx->qr_area != NULL) {
                brulion_shell_set_a11y(
                    GTK_WIDGET(ctx->qr_area),
                    "QR code preview",
                    "QR encoding unavailable"
                );
            }
        }
        brulion_rpc_result_free(&res);
        free(payload);
    }
    if (ctx->qr_area != NULL) {
        gtk_widget_queue_draw(GTK_WIDGET(ctx->qr_area));
    }
    free(esc);
}

static void on_scan_qr_activate(GtkEntry *entry, gpointer user_data) {
    (void)entry;
    on_scan_encode_qr(NULL, user_data);
}

static void on_backups_create(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BackupsCtx *ctx = (BackupsCtx *)user_data;
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&ctx->app->ctrl, "backups.create", "{}", &res);
    gtk_label_set_text(
        ctx->output_lbl,
        (st == BRULION_BLOOD_STATUS_OK || st == BRULION_BLOOD_STATUS_RPC_ERROR) && res.json != NULL
            ? res.json
            : "backups.create unavailable"
    );
    brulion_shell_append_log(ctx->app, "backups.create invoked");
    brulion_rpc_result_free(&res);
}

static void on_backups_list(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BackupsCtx *ctx = (BackupsCtx *)user_data;
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&ctx->app->ctrl, "backups.list", "{}", &res);
    gtk_label_set_text(
        ctx->output_lbl,
        (st == BRULION_BLOOD_STATUS_OK || st == BRULION_BLOOD_STATUS_RPC_ERROR) && res.json != NULL
            ? res.json
            : "backups.list unavailable"
    );
    brulion_rpc_result_free(&res);
}

static void on_logs_refresh(GtkButton *btn, gpointer user_data) {
    (void)btn;
    LogsCtx *ctx = (LogsCtx *)user_data;
    brulion_shell_drain_events(ctx->app);
    BrulionRpcResult ui_st;
    (void)brulion_gtk_controller_ui_state(&ctx->app->ctrl, &ui_st);
    char *combined = g_strdup_printf(
        "Rev: %" PRIu64 " | TCB: %s | Last fail-closed: %s\n\nUI State:\n%s\n\nSession Log:\n%s",
        ctx->app->ctrl.persistence_rev,
        ctx->app->ctrl.crypto_tcb_verified ? "verified (delegate_rust_ffi)" : "UNVERIFIED",
        ctx->app->ctrl.last_host_error_code[0] != '\0' ? ctx->app->ctrl.last_host_error_code : "(none)",
        ui_st.json != NULL ? ui_st.json : "{}",
        ctx->app->log_buffer
    );
    gtk_label_set_text(ctx->output_lbl, combined);
    g_free(combined);
    brulion_rpc_result_free(&ui_st);
}

static void on_aux_dialog_destroy(GtkWidget *w, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (GTK_WIDGET(app->active_aux_dialog) == w) {
        app->active_aux_dialog = NULL;
        app->draw_area = NULL;
        app->draw_status_label = NULL;
        app->ctrl.active_aux_view[0] = '\0';
    }
}

static void on_close_dialog_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    GtkWindow *win = GTK_WINDOW(user_data);
    GtkWindow *parent = gtk_window_get_transient_for(win);
    gtk_window_destroy(win);
    if (parent != NULL) {
        gtk_window_present(parent);
    }
}

GtkWindow *brulion_views_create_aux_dialog(BrulionAppState *app, const char *aux_id) {
    const BrulionAuxViewSpec *spec = brulion_gtk_find_aux_view(aux_id);
    if (spec == NULL) {
        return NULL;
    }

    GtkWindow *win = GTK_WINDOW(gtk_window_new());
    gtk_window_set_title(win, brulion_gtk_aux_view_label(spec, app->ctrl.locale));
    gtk_window_set_transient_for(win, GTK_WINDOW(app->window));
    int default_w = 520;
    int default_h = 440;
    if (strcmp(aux_id, "ScanView") == 0) {
        default_w = 660;
        default_h = 480;
    } else if (strcmp(aux_id, "DrawingBoard") == 0) {
        default_w = 640;
    }
    gtk_window_set_default_size(win, default_w, default_h);
    gtk_widget_add_css_class(GTK_WIDGET(win), "brulion-window");
    if (!app->ctrl.dark_theme) {
        gtk_widget_add_css_class(GTK_WIDGET(win), "papier2");
    }
    brulion_shell_set_a11y(
        GTK_WIDGET(win),
        brulion_gtk_aux_view_label(spec, app->ctrl.locale),
        brulion_gtk_aux_view_a11y(spec, app->ctrl.locale)
    );
    g_signal_connect(win, "destroy", G_CALLBACK(on_aux_dialog_destroy), app);

    GtkWidget *root = gtk_box_new(GTK_ORIENTATION_VERTICAL, 12);
    gtk_widget_set_margin_top(root, 16);
    gtk_widget_set_margin_bottom(root, 16);
    gtk_widget_set_margin_start(root, 18);
    gtk_widget_set_margin_end(root, 18);

    GtkWidget *title = gtk_label_new(brulion_gtk_aux_view_label(spec, app->ctrl.locale));
    gtk_widget_add_css_class(title, "brulion-view-title");
    gtk_label_set_xalign(GTK_LABEL(title), 0.0f);
    gtk_box_append(GTK_BOX(root), title);

    if (strcmp(aux_id, "StartView") == 0) {
        StartCtx *ctx = g_new0(StartCtx, 1);
        ctx->app = app;
        ctx->vault_entry = GTK_ENTRY(gtk_entry_new());
        brulion_shell_configure_editable_ime(
            GTK_WIDGET(ctx->vault_entry),
            GTK_INPUT_PURPOSE_FREE_FORM,
            (GtkInputHints)(GTK_INPUT_HINT_NO_SPELLCHECK | GTK_INPUT_HINT_NO_EMOJI)
        );
        brulion_shell_set_a11y(
            GTK_WIDGET(ctx->vault_entry),
            "Vault directory path",
            "Enter filesystem path of the notebook folder to open or create"
        );
        char *initial_path = NULL;
        if (app->ctrl.is_disk_session && app->ctrl.active_vault_path[0] != '\0') {
            initial_path = g_strdup(app->ctrl.active_vault_path);
        } else {
            char *cfg = brulion_shell_resolve_config_dir();
            char *data = brulion_shell_resolve_data_dir();
            initial_path = brulion_shell_resolve_initial_vault_path(cfg, data);
            g_free(cfg);
            g_free(data);
        }
        gtk_editable_set_text(GTK_EDITABLE(ctx->vault_entry), initial_path != NULL ? initial_path : "");
        g_free(initial_path);
        g_signal_connect(ctx->vault_entry, "activate", G_CALLBACK(on_start_vault_activate), ctx);
        gtk_box_append(GTK_BOX(root), GTK_WIDGET(ctx->vault_entry));
        GtkWidget *open_btn = gtk_button_new_with_label("Create / Open Vault");
        gtk_widget_add_css_class(open_btn, "brulion-accent-button");
        brulion_shell_set_a11y(open_btn, "Create or open vault", "Opens an existing vault or creates a new one at the given path");
        g_signal_connect(open_btn, "clicked", G_CALLBACK(on_start_open_vault), ctx);
        gtk_box_append(GTK_BOX(root), open_btn);
        gtk_box_append(GTK_BOX(root), brulion_view_make_output_card("Select a vault path to open or create in Blood.", &ctx->status_lbl));
        brulion_shell_set_a11y_described_by(GTK_WIDGET(ctx->vault_entry), GTK_WIDGET(ctx->status_lbl));
        g_object_set_data_full(G_OBJECT(win), "brulion-aux-ctx", ctx, g_free);
    } else if (strcmp(aux_id, "IntroView") == 0) {
        GtkWidget *body = gtk_label_new(
            "Welcome to Brulion (Linux GTK4 + Libadwaita native shell over pure Blood C11 ABI).\n\n"
            "• 21 canonical DestinationKind views wired to live Blood RPCs\n"
            "• 20 SettingsSectionId sections (Android-only features honestly labeled)\n"
            "• Nocny 2 (#000000 / #ff7a66) & Papier 2 (#fbfcfd / #b8461c) themes\n"
            "• EN / PL / DE localization with exact Polish CLDR plurals\n"
            "• Ctrl+K palette · Ctrl+N note · Ctrl+S save · Ctrl+Shift+F search · F11 Focus Mode\n"
            "• Fail-closed Rust Crypto TCB delegation (delegate_rust_ffi)"
        );
        gtk_label_set_wrap(GTK_LABEL(body), TRUE);
        gtk_label_set_xalign(GTK_LABEL(body), 0.0f);
        gtk_box_append(GTK_BOX(root), body);
    } else if (strcmp(aux_id, "DrawingBoard") == 0) {
        GtkWidget *tools = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6);
        static const char *const kInkIds[3] = {"coral", "blue", "fg"};
        static const char *const kInkLabels[3] = {"Coral", "Blue", "Ink"};
        for (size_t i = 0u; i < 3u; ++i) {
            GtkWidget *cb = gtk_button_new_with_label(kInkLabels[i]);
            brulion_shell_set_a11y(cb, kInkLabels[i], "Select drawing ink color");
            g_object_set_data(G_OBJECT(cb), "brulion-ink", (gpointer)kInkIds[i]);
            g_signal_connect(cb, "clicked", G_CALLBACK(on_draw_color_clicked), app);
            gtk_box_append(GTK_BOX(tools), cb);
        }
        GtkWidget *clr = gtk_button_new_with_label("Clear");
        brulion_shell_set_a11y(clr, "Clear drawing", "Clears all strokes from the drawing board");
        g_signal_connect(clr, "clicked", G_CALLBACK(on_draw_clear_clicked), app);
        GtkWidget *save = gtk_button_new_with_label("Save drawing");
        gtk_widget_add_css_class(save, "brulion-accent-button");
        brulion_shell_set_a11y(save, "Save drawing", "Persists the drawing strokes into the vault");
        g_signal_connect(save, "clicked", G_CALLBACK(on_draw_save_clicked), app);
        gtk_box_append(GTK_BOX(tools), clr);
        gtk_box_append(GTK_BOX(tools), save);
        gtk_box_append(GTK_BOX(root), tools);

        app->draw_area = GTK_DRAWING_AREA(gtk_drawing_area_new());
        gtk_widget_add_css_class(GTK_WIDGET(app->draw_area), "brulion-canvas-surface");
        gtk_widget_set_vexpand(GTK_WIDGET(app->draw_area), TRUE);
        gtk_drawing_area_set_content_width(app->draw_area, 580);
        gtk_drawing_area_set_content_height(app->draw_area, 280);
        gtk_drawing_area_set_draw_func(app->draw_area, draw_board_render, app, NULL);
        brulion_shell_set_a11y(GTK_WIDGET(app->draw_area), "Cairo Drawing board", "Drag with pointer to draw freehand strokes");

        GtkGesture *drag = gtk_gesture_drag_new();
        g_signal_connect(drag, "drag-begin", G_CALLBACK(on_drag_begin), app);
        g_signal_connect(drag, "drag-update", G_CALLBACK(on_drag_update), app);
        gtk_widget_add_controller(GTK_WIDGET(app->draw_area), GTK_EVENT_CONTROLLER(drag));

        gtk_box_append(GTK_BOX(root), GTK_WIDGET(app->draw_area));
        app->draw_status_label = GTK_LABEL(gtk_label_new("Drag on the board to draw strokes; Save calls drawing.save."));
        gtk_label_set_xalign(app->draw_status_label, 0.0f);
        gtk_box_append(GTK_BOX(root), GTK_WIDGET(app->draw_status_label));
    } else if (strcmp(aux_id, "ScanView") == 0) {
        ScanCtx *ctx = g_new0(ScanCtx, 1);
        ctx->app = app;
        gtk_box_append(
            GTK_BOX(root),
            brulion_view_make_banner(
                "Camera barcode scanning is unavailable on Linux GTK4 (no camera runtime attached). QR encoding via Blood qr.encode works locally.",
                NULL
            )
        );
        ctx->qr_entry = GTK_ENTRY(gtk_entry_new());
        gtk_editable_set_width_chars(GTK_EDITABLE(ctx->qr_entry), 40);
        gtk_widget_set_hexpand(GTK_WIDGET(ctx->qr_entry), TRUE);
        brulion_shell_configure_editable_ime(
            GTK_WIDGET(ctx->qr_entry),
            GTK_INPUT_PURPOSE_URL,
            (GtkInputHints)(GTK_INPUT_HINT_NO_SPELLCHECK | GTK_INPUT_HINT_NO_EMOJI)
        );
        brulion_shell_set_a11y(
            GTK_WIDGET(ctx->qr_entry),
            "QR code payload",
            "Enter text or brulion:// URI to encode into a QR code"
        );
        gtk_editable_set_text(GTK_EDITABLE(ctx->qr_entry), "brulion://note/Żółć.md");
        g_signal_connect(ctx->qr_entry, "activate", G_CALLBACK(on_scan_qr_activate), ctx);
        gtk_box_append(GTK_BOX(root), GTK_WIDGET(ctx->qr_entry));
        GtkWidget *enc_btn = gtk_button_new_with_label("Encode QR (qr.encode)");
        gtk_widget_add_css_class(enc_btn, "brulion-accent-button");
        brulion_shell_set_a11y(enc_btn, "Encode QR code", "Generates a QR matrix for the entered payload");
        g_signal_connect(enc_btn, "clicked", G_CALLBACK(on_scan_encode_qr), ctx);
        gtk_box_append(GTK_BOX(root), enc_btn);

        GtkWidget *content_row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 12);
        gtk_widget_set_hexpand(content_row, TRUE);
        gtk_widget_set_vexpand(content_row, TRUE);

        ctx->qr_area = GTK_DRAWING_AREA(gtk_drawing_area_new());
        gtk_widget_add_css_class(GTK_WIDGET(ctx->qr_area), "brulion-canvas-surface");
        gtk_widget_set_hexpand(GTK_WIDGET(ctx->qr_area), FALSE);
        gtk_widget_set_vexpand(GTK_WIDGET(ctx->qr_area), FALSE);
        gtk_widget_set_halign(GTK_WIDGET(ctx->qr_area), GTK_ALIGN_CENTER);
        gtk_widget_set_valign(GTK_WIDGET(ctx->qr_area), GTK_ALIGN_CENTER);
        gtk_drawing_area_set_content_width(ctx->qr_area, 196);
        gtk_drawing_area_set_content_height(ctx->qr_area, 196);
        gtk_drawing_area_set_draw_func(ctx->qr_area, scan_qr_draw_render, ctx, NULL);
        brulion_shell_set_a11y(
            GTK_WIDGET(ctx->qr_area),
            "QR code preview",
            "Click Encode QR to render a QR matrix from Blood qr.encode"
        );
        gtk_box_append(GTK_BOX(content_row), GTK_WIDGET(ctx->qr_area));

        GtkWidget *sc = gtk_scrolled_window_new();
        gtk_scrolled_window_set_policy(
            GTK_SCROLLED_WINDOW(sc),
            GTK_POLICY_NEVER,
            GTK_POLICY_AUTOMATIC
        );
        gtk_scrolled_window_set_propagate_natural_width(GTK_SCROLLED_WINDOW(sc), FALSE);
        gtk_scrolled_window_set_propagate_natural_height(GTK_SCROLLED_WINDOW(sc), FALSE);
        gtk_scrolled_window_set_min_content_width(GTK_SCROLLED_WINDOW(sc), 220);
        gtk_scrolled_window_set_min_content_height(GTK_SCROLLED_WINDOW(sc), 120);
        gtk_widget_set_hexpand(sc, TRUE);
        gtk_widget_set_vexpand(sc, TRUE);
        gtk_scrolled_window_set_child(
            GTK_SCROLLED_WINDOW(sc),
            brulion_view_make_output_card("Ready to encode QR payload.", &ctx->output_lbl)
        );
        brulion_shell_set_a11y_described_by(GTK_WIDGET(ctx->qr_entry), GTK_WIDGET(ctx->output_lbl));
        gtk_box_append(GTK_BOX(content_row), sc);
        gtk_box_append(GTK_BOX(root), content_row);

        g_object_set_data_full(G_OBJECT(win), "brulion-aux-ctx", ctx, scan_ctx_free);
    } else if (strcmp(aux_id, "BackupsView") == 0) {
        BackupsCtx *ctx = g_new0(BackupsCtx, 1);
        ctx->app = app;
        GtkWidget *brow = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
        GtkWidget *create_btn = gtk_button_new_with_label("Create backup");
        gtk_widget_add_css_class(create_btn, "brulion-accent-button");
        brulion_shell_set_a11y(create_btn, "Create backup", "Creates a new snapshot backup of the active vault");
        GtkWidget *list_btn = gtk_button_new_with_label("Refresh list");
        brulion_shell_set_a11y(list_btn, "Refresh backup list", "Reloads available vault backups");
        g_signal_connect(create_btn, "clicked", G_CALLBACK(on_backups_create), ctx);
        g_signal_connect(list_btn, "clicked", G_CALLBACK(on_backups_list), ctx);
        gtk_box_append(GTK_BOX(brow), create_btn);
        gtk_box_append(GTK_BOX(brow), list_btn);
        gtk_box_append(GTK_BOX(root), brow);
        gtk_box_append(GTK_BOX(root), brulion_view_make_output_card("Loading backups.list…", &ctx->output_lbl));
        on_backups_list(NULL, ctx);
        g_object_set_data_full(G_OBJECT(win), "brulion-aux-ctx", ctx, g_free);
    } else if (strcmp(aux_id, "LogsView") == 0) {
        LogsCtx *ctx = g_new0(LogsCtx, 1);
        ctx->app = app;
        GtkWidget *ref_btn = gtk_button_new_with_label("Refresh diagnostics & events");
        brulion_shell_set_a11y(ref_btn, "Refresh diagnostics and events", "Updates session diagnostics, persistence revision, and event logs");
        g_signal_connect(ref_btn, "clicked", G_CALLBACK(on_logs_refresh), ctx);
        gtk_box_append(GTK_BOX(root), ref_btn);
        GtkWidget *sc = gtk_scrolled_window_new();
        gtk_widget_set_vexpand(sc, TRUE);
        gtk_scrolled_window_set_child(
            GTK_SCROLLED_WINDOW(sc),
            brulion_view_make_output_card("Loading diagnostics…", &ctx->output_lbl)
        );
        gtk_box_append(GTK_BOX(root), sc);
        on_logs_refresh(NULL, ctx);
        g_object_set_data_full(G_OBJECT(win), "brulion-aux-ctx", ctx, g_free);
    }

    GtkWidget *close_btn = gtk_button_new_with_label("Close");
    gtk_widget_set_halign(close_btn, GTK_ALIGN_END);
    brulion_shell_set_a11y(
        close_btn,
        brulion_gtk_ui_text(app->ctrl.locale, "Close dialog", "Zamknij okno", "Dialog schließen"),
        brulion_gtk_ui_text(app->ctrl.locale, "Close this dialog and return to workspace", "Zamknij to okno i wróć do obszaru roboczego", "Diesen Dialog schließen und zum Arbeitsbereich zurückkehren")
    );
    g_signal_connect(close_btn, "clicked", G_CALLBACK(on_close_dialog_clicked), win);
    gtk_box_append(GTK_BOX(root), close_btn);

    GtkEventController *key_ctrl = gtk_event_controller_key_new();
    gtk_event_controller_set_propagation_phase(key_ctrl, GTK_PHASE_CAPTURE);
    g_signal_connect(key_ctrl, "key-pressed", G_CALLBACK(on_aux_dialog_key_pressed), win);
    gtk_widget_add_controller(GTK_WIDGET(win), key_ctrl);

    gtk_window_set_child(win, root);
    return win;
}

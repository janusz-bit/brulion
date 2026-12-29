/*
 * Brulion Linux GTK4 Shell — All 6 Auxiliary Views & Dialogs
 * Implements: StartView, IntroView, DrawingBoard (real Cairo stroke canvas),
 *             ScanView, BackupsView, LogsView.
 */

#if !defined(_XOPEN_SOURCE) && !defined(_WIN32)
#define _XOPEN_SOURCE 700
#endif
#if !defined(_POSIX_C_SOURCE) && !defined(_WIN32)
#define _POSIX_C_SOURCE 200809L
#endif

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
 * DrawingBoard — Excalidraw-compatible vector & Cairo stroke canvas
 * ------------------------------------------------------------------------- */

static bool parse_hex_rgba_draw(const char *hex, double *r, double *g, double *b, double *a) {
    if (hex == NULL || hex[0] == '\0' || g_ascii_strcasecmp(hex, "transparent") == 0) {
        return false;
    }
    if (hex[0] == '#' && strlen(hex) == 7u) {
        unsigned int rv = 0u, gv = 0u, bv = 0u;
        if (sscanf(hex + 1, "%2x%2x%2x", &rv, &gv, &bv) == 3) {
            *r = (double)rv / 255.0;
            *g = (double)gv / 255.0;
            *b = (double)bv / 255.0;
            *a = 1.0;
            return true;
        }
    }
    return false;
}

static void update_draw_toolbar_sensitivity(BrulionAppState *app) {
    if (app == NULL) {
        return;
    }
    if (app->draw_undo_btn != NULL) {
        gtk_widget_set_sensitive(GTK_WIDGET(app->draw_undo_btn), app->draw_doc.undo_count > 0u ? TRUE : FALSE);
    }
    if (app->draw_redo_btn != NULL) {
        gtk_widget_set_sensitive(GTK_WIDGET(app->draw_redo_btn), app->draw_doc.redo_count > 0u ? TRUE : FALSE);
    }
    if (app->draw_delete_btn != NULL) {
        gtk_widget_set_sensitive(GTK_WIDGET(app->draw_delete_btn), app->draw_doc.selected_id[0] != '\0' ? TRUE : FALSE);
    }
    for (size_t i = 0u; i < 7u; ++i) {
        if (app->draw_tool_btns[i] != NULL) {
            if ((size_t)app->draw_tool == i) {
                gtk_widget_add_css_class(app->draw_tool_btns[i], "brulion-accent-button");
            } else {
                gtk_widget_remove_css_class(app->draw_tool_btns[i], "brulion-accent-button");
            }
        }
    }
}

void brulion_views_draw_set_tool(BrulionAppState *app, BrulionDrawTool tool) {
    if (app == NULL) {
        return;
    }
    app->draw_tool = tool;
    update_draw_toolbar_sensitivity(app);
}

void brulion_views_clear_draw_caches(BrulionAppState *app) {
    if (app == NULL) {
        return;
    }
    app->draw_point_count = 0u;
    app->draw_stroke_count = 0u;
    brulion_draw_doc_clear(&app->draw_doc, false);
    free(app->draw_live_pts);
    app->draw_live_pts = NULL;
    app->draw_live_pt_count = 0u;
    app->draw_live_pt_cap = 0u;
    app->draw_shape_dragging = false;
    if (app->draw_text_entry != NULL) {
        gtk_editable_set_text(GTK_EDITABLE(app->draw_text_entry), "");
    }
    update_draw_toolbar_sensitivity(app);
    if (app->draw_area != NULL) {
        gtk_widget_queue_draw(GTK_WIDGET(app->draw_area));
    }
}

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
    brulion_draw_doc_clear(&app->draw_doc, true);
    app->draw_shape_dragging = false;
    app->draw_live_pt_count = 0u;
    update_draw_toolbar_sensitivity(app);
    if (app->draw_area != NULL) {
        gtk_widget_queue_draw(GTK_WIDGET(app->draw_area));
    }
    if (app->draw_status_label != NULL) {
        gtk_label_set_text(app->draw_status_label, "Canvas cleared (0 elements).");
    }
}

static void render_draw_element(cairo_t *cr, const BrulionDrawElement *el, bool dark_theme, bool selected) {
    double sr = dark_theme ? 0.93 : 0.12;
    double sg = dark_theme ? 0.93 : 0.14;
    double sb = dark_theme ? 0.94 : 0.19;
    double sa = 1.0;
    (void)parse_hex_rgba_draw(el->stroke_color, &sr, &sg, &sb, &sa);
    double op = (double)(el->opacity > 0 ? el->opacity : 100) / 100.0;
    double lw = el->stroke_width > 0.5 ? el->stroke_width : 2.0;

    double fr = 0.0, fg = 0.0, fb = 0.0, fa = 0.0;
    bool has_fill = parse_hex_rgba_draw(el->bg_color, &fr, &fg, &fb, &fa);

    switch (el->kind) {
        case BRULION_DRAW_EL_RECTANGLE:
            cairo_rectangle(cr, el->x, el->y, el->width, el->height);
            if (has_fill) {
                cairo_set_source_rgba(cr, fr, fg, fb, fa * op);
                cairo_fill_preserve(cr);
            }
            cairo_set_source_rgba(cr, sr, sg, sb, sa * op);
            cairo_set_line_width(cr, lw);
            cairo_stroke(cr);
            break;
        case BRULION_DRAW_EL_ELLIPSE: {
            double rx = el->width * 0.5;
            double ry = el->height * 0.5;
            if (rx < 1.0) rx = 1.0;
            if (ry < 1.0) ry = 1.0;
            cairo_save(cr);
            cairo_translate(cr, el->x + rx, el->y + ry);
            cairo_scale(cr, rx, ry);
            cairo_arc(cr, 0.0, 0.0, 1.0, 0.0, 2.0 * G_PI);
            cairo_restore(cr);
            if (has_fill) {
                cairo_set_source_rgba(cr, fr, fg, fb, fa * op);
                cairo_fill_preserve(cr);
            }
            cairo_set_source_rgba(cr, sr, sg, sb, sa * op);
            cairo_set_line_width(cr, lw);
            cairo_stroke(cr);
            break;
        }
        case BRULION_DRAW_EL_DIAMOND: {
            double mx = el->x + el->width * 0.5;
            double my = el->y + el->height * 0.5;
            cairo_move_to(cr, mx, el->y);
            cairo_line_to(cr, el->x + el->width, my);
            cairo_line_to(cr, mx, el->y + el->height);
            cairo_line_to(cr, el->x, my);
            cairo_close_path(cr);
            if (has_fill) {
                cairo_set_source_rgba(cr, fr, fg, fb, fa * op);
                cairo_fill_preserve(cr);
            }
            cairo_set_source_rgba(cr, sr, sg, sb, sa * op);
            cairo_set_line_width(cr, lw);
            cairo_stroke(cr);
            break;
        }
        case BRULION_DRAW_EL_LINE:
        case BRULION_DRAW_EL_ARROW: {
            double x1 = el->x;
            double y1 = el->y;
            double x2 = el->x + el->width;
            double y2 = el->y + el->height;
            if (el->point_count >= 2u && el->points != NULL) {
                x1 = el->x + el->points[0].x;
                y1 = el->y + el->points[0].y;
                x2 = el->x + el->points[el->point_count - 1u].x;
                y2 = el->y + el->points[el->point_count - 1u].y;
            }
            cairo_set_source_rgba(cr, sr, sg, sb, sa * op);
            cairo_set_line_width(cr, lw);
            cairo_move_to(cr, x1, y1);
            cairo_line_to(cr, x2, y2);
            cairo_stroke(cr);
            if (el->kind == BRULION_DRAW_EL_ARROW) {
                double ang = atan2(y2 - y1, x2 - x1);
                double head = 10.0 + lw;
                cairo_move_to(cr, x2, y2);
                cairo_line_to(cr, x2 - head * cos(ang - 0.45), y2 - head * sin(ang - 0.45));
                cairo_move_to(cr, x2, y2);
                cairo_line_to(cr, x2 - head * cos(ang + 0.45), y2 - head * sin(ang + 0.45));
                cairo_stroke(cr);
            }
            break;
        }
        case BRULION_DRAW_EL_TEXT: {
            if (el->text != NULL && el->text[0] != '\0') {
                cairo_set_source_rgba(cr, sr, sg, sb, sa * op);
                PangoLayout *layout = pango_cairo_create_layout(cr);
                PangoFontDescription *desc = pango_font_description_from_string("Inter 12");
                pango_layout_set_font_description(layout, desc);
                pango_font_description_free(desc);
                pango_layout_set_text(layout, el->text, -1);
                cairo_move_to(cr, el->x, el->y);
                pango_cairo_show_layout(cr, layout);
                g_object_unref(layout);
            }
            break;
        }
        case BRULION_DRAW_EL_FREEDRAW:
        default: {
            if (el->point_count == 0u || el->points == NULL) {
                break;
            }
            cairo_set_source_rgba(cr, sr, sg, sb, sa * op);
            cairo_set_line_width(cr, lw);
            if (el->point_count == 1u) {
                cairo_arc(cr, el->x + el->points[0].x, el->y + el->points[0].y, lw * 0.5, 0.0, 2.0 * G_PI);
                cairo_fill(cr);
            } else {
                cairo_move_to(cr, el->x + el->points[0].x, el->y + el->points[0].y);
                for (size_t k = 1u; k < el->point_count; ++k) {
                    cairo_line_to(cr, el->x + el->points[k].x, el->y + el->points[k].y);
                }
                cairo_stroke(cr);
            }
            break;
        }
    }

    if (selected) {
        static const double dashes[2] = { 4.0, 3.0 };
        cairo_save(cr);
        cairo_set_dash(cr, dashes, 2, 0.0);
        if (dark_theme) {
            cairo_set_source_rgba(cr, 0.62, 0.76, 0.90, 0.95);
        } else {
            cairo_set_source_rgba(cr, 0.18, 0.44, 0.82, 0.95);
        }
        cairo_set_line_width(cr, 1.5);
        double bw = el->width > 20.0 ? el->width : 20.0;
        double bh = el->height > 18.0 ? el->height : 18.0;
        cairo_rectangle(cr, el->x - 4.0, el->y - 4.0, bw + 8.0, bh + 8.0);
        cairo_stroke(cr);
        cairo_restore(cr);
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

    /* Render legacy strokes */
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

    /* Render Excalidraw-compatible vector elements */
    for (size_t i = 0u; i < app->draw_doc.count; ++i) {
        const BrulionDrawElement *el = &app->draw_doc.elements[i];
        bool sel = (app->draw_doc.selected_id[0] != '\0' && strcmp(app->draw_doc.selected_id, el->id) == 0);
        render_draw_element(cr, el, app->ctrl.dark_theme, sel);
    }

    /* Live in-progress shape drag preview */
    if (app->draw_shape_dragging) {
        cairo_set_source_rgba(cr, app->draw_color_r, app->draw_color_g, app->draw_color_b, 0.75);
        cairo_set_line_width(cr, app->draw_width > 0.5 ? app->draw_width : 2.5);
        if (app->draw_tool == BRULION_DRAW_TOOL_FREEDRAW && app->draw_live_pt_count > 1u && app->draw_live_pts != NULL) {
            cairo_move_to(cr, app->draw_live_pts[0].x, app->draw_live_pts[0].y);
            for (size_t i = 1u; i < app->draw_live_pt_count; ++i) {
                cairo_line_to(cr, app->draw_live_pts[i].x, app->draw_live_pts[i].y);
            }
            cairo_stroke(cr);
        } else if (app->draw_tool == BRULION_DRAW_TOOL_RECT) {
            double x = fmin(app->draw_drag_start_x, app->draw_drag_cur_x);
            double y = fmin(app->draw_drag_start_y, app->draw_drag_cur_y);
            double w = fabs(app->draw_drag_cur_x - app->draw_drag_start_x);
            double h = fabs(app->draw_drag_cur_y - app->draw_drag_start_y);
            cairo_rectangle(cr, x, y, w, h);
            cairo_stroke(cr);
        } else if (app->draw_tool == BRULION_DRAW_TOOL_ELLIPSE) {
            double x = fmin(app->draw_drag_start_x, app->draw_drag_cur_x);
            double y = fmin(app->draw_drag_start_y, app->draw_drag_cur_y);
            double rx = fmax(1.0, fabs(app->draw_drag_cur_x - app->draw_drag_start_x) * 0.5);
            double ry = fmax(1.0, fabs(app->draw_drag_cur_y - app->draw_drag_start_y) * 0.5);
            cairo_save(cr);
            cairo_translate(cr, x + rx, y + ry);
            cairo_scale(cr, rx, ry);
            cairo_arc(cr, 0.0, 0.0, 1.0, 0.0, 2.0 * G_PI);
            cairo_restore(cr);
            cairo_stroke(cr);
        } else if (app->draw_tool == BRULION_DRAW_TOOL_LINE || app->draw_tool == BRULION_DRAW_TOOL_ARROW) {
            cairo_move_to(cr, app->draw_drag_start_x, app->draw_drag_start_y);
            cairo_line_to(cr, app->draw_drag_cur_x, app->draw_drag_cur_y);
            cairo_stroke(cr);
        }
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

static void draw_live_push_pt(BrulionAppState *app, double x, double y) {
    if (app->draw_live_pt_count >= BRULION_DRAW_MAX_POINTS) {
        return;
    }
    if (app->draw_live_pt_count >= app->draw_live_pt_cap) {
        size_t next = app->draw_live_pt_cap == 0u ? 64u : app->draw_live_pt_cap * 2u;
        BrulionDrawVecPoint *grown = (BrulionDrawVecPoint *)realloc(
            app->draw_live_pts,
            next * sizeof(BrulionDrawVecPoint)
        );
        if (grown == NULL) {
            return;
        }
        app->draw_live_pts = grown;
        app->draw_live_pt_cap = next;
    }
    app->draw_live_pts[app->draw_live_pt_count].x = x;
    app->draw_live_pts[app->draw_live_pt_count].y = y;
    app->draw_live_pts[app->draw_live_pt_count].pressure = 0.5;
    app->draw_live_pt_count++;
}

static void on_drag_begin(GtkGestureDrag *gesture, double start_x, double start_y, gpointer user_data) {
    (void)gesture;
    BrulionAppState *app = (BrulionAppState *)user_data;
    app->draw_drag_start_x = start_x;
    app->draw_drag_start_y = start_y;
    app->draw_drag_cur_x = start_x;
    app->draw_drag_cur_y = start_y;
    app->draw_move_last_x = 0.0;
    app->draw_move_last_y = 0.0;

    if (app->draw_tool == BRULION_DRAW_TOOL_SELECT) {
        (void)brulion_draw_doc_select_at(&app->draw_doc, start_x, start_y);
        update_draw_toolbar_sensitivity(app);
        if (app->draw_area != NULL) {
            gtk_widget_queue_draw(GTK_WIDGET(app->draw_area));
        }
        return;
    }
    if (app->draw_tool == BRULION_DRAW_TOOL_TEXT) {
        const char *txt = app->draw_text_entry != NULL
            ? gtk_editable_get_text(GTK_EDITABLE(app->draw_text_entry))
            : "";
        if (txt == NULL || txt[0] == '\0') {
            txt = "Tekst";
        }
        (void)brulion_draw_doc_add_text(&app->draw_doc, start_x, start_y, txt, app->draw_stroke_hex, app->draw_width);
        update_draw_toolbar_sensitivity(app);
        if (app->draw_area != NULL) {
            gtk_widget_queue_draw(GTK_WIDGET(app->draw_area));
        }
        return;
    }
    app->draw_shape_dragging = true;
    app->draw_live_pt_count = 0u;
    if (app->draw_tool == BRULION_DRAW_TOOL_FREEDRAW) {
        draw_live_push_pt(app, start_x, start_y);
    }
}

static void on_drag_update(GtkGestureDrag *gesture, double offset_x, double offset_y, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    double sx = 0.0;
    double sy = 0.0;
    if (!gtk_gesture_drag_get_start_point(gesture, &sx, &sy)) {
        return;
    }
    if (app->draw_tool == BRULION_DRAW_TOOL_SELECT) {
        double dx = offset_x - app->draw_move_last_x;
        double dy = offset_y - app->draw_move_last_y;
        app->draw_move_last_x = offset_x;
        app->draw_move_last_y = offset_y;
        (void)brulion_draw_doc_move_selected(&app->draw_doc, dx, dy);
        if (app->draw_area != NULL) {
            gtk_widget_queue_draw(GTK_WIDGET(app->draw_area));
        }
        return;
    }
    if (!app->draw_shape_dragging) {
        return;
    }
    app->draw_drag_cur_x = sx + offset_x;
    app->draw_drag_cur_y = sy + offset_y;
    if (app->draw_tool == BRULION_DRAW_TOOL_FREEDRAW) {
        draw_live_push_pt(app, app->draw_drag_cur_x, app->draw_drag_cur_y);
    }
    if (app->draw_area != NULL) {
        gtk_widget_queue_draw(GTK_WIDGET(app->draw_area));
    }
}

static void on_drag_end(GtkGestureDrag *gesture, double offset_x, double offset_y, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    double sx = 0.0;
    double sy = 0.0;
    if (!app->draw_shape_dragging || !gtk_gesture_drag_get_start_point(gesture, &sx, &sy)) {
        app->draw_shape_dragging = false;
        return;
    }
    double ex = sx + offset_x;
    double ey = sy + offset_y;
    app->draw_shape_dragging = false;

    if (app->draw_tool == BRULION_DRAW_TOOL_FREEDRAW) {
        draw_live_push_pt(app, ex, ey);
        (void)brulion_draw_doc_add_freedraw(&app->draw_doc, app->draw_live_pts, app->draw_live_pt_count, app->draw_stroke_hex, app->draw_width);
        app->draw_live_pt_count = 0u;
    } else if (app->draw_tool == BRULION_DRAW_TOOL_RECT) {
        (void)brulion_draw_doc_add_rect(&app->draw_doc, sx, sy, ex - sx, ey - sy, app->draw_stroke_hex, app->draw_fill_hex, app->draw_width);
    } else if (app->draw_tool == BRULION_DRAW_TOOL_ELLIPSE) {
        (void)brulion_draw_doc_add_ellipse(&app->draw_doc, sx, sy, ex - sx, ey - sy, app->draw_stroke_hex, app->draw_fill_hex, app->draw_width);
    } else if (app->draw_tool == BRULION_DRAW_TOOL_LINE) {
        (void)brulion_draw_doc_add_line(&app->draw_doc, sx, sy, ex, ey, app->draw_stroke_hex, app->draw_width);
    } else if (app->draw_tool == BRULION_DRAW_TOOL_ARROW) {
        (void)brulion_draw_doc_add_arrow(&app->draw_doc, sx, sy, ex, ey, app->draw_stroke_hex, app->draw_width);
    }
    update_draw_toolbar_sensitivity(app);
    if (app->draw_area != NULL) {
        gtk_widget_queue_draw(GTK_WIDGET(app->draw_area));
    }
}

static void on_draw_tool_clicked(GtkButton *btn, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    int t = GPOINTER_TO_INT(g_object_get_data(G_OBJECT(btn), "brulion-draw-tool"));
    brulion_views_draw_set_tool(app, (BrulionDrawTool)t);
}

static void on_draw_undo_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    (void)brulion_draw_doc_undo(&app->draw_doc);
    update_draw_toolbar_sensitivity(app);
    if (app->draw_area != NULL) {
        gtk_widget_queue_draw(GTK_WIDGET(app->draw_area));
    }
}

static void on_draw_redo_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    (void)brulion_draw_doc_redo(&app->draw_doc);
    update_draw_toolbar_sensitivity(app);
    if (app->draw_area != NULL) {
        gtk_widget_queue_draw(GTK_WIDGET(app->draw_area));
    }
}

static void on_draw_delete_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    (void)brulion_draw_doc_delete_selected(&app->draw_doc);
    update_draw_toolbar_sensitivity(app);
    if (app->draw_area != NULL) {
        gtk_widget_queue_draw(GTK_WIDGET(app->draw_area));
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
        (void)snprintf(app->draw_stroke_hex, sizeof(app->draw_stroke_hex), "#ff7a66");
    } else if (strcmp(c, "blue") == 0) {
        app->draw_color_r = 0.53; app->draw_color_g = 0.72; app->draw_color_b = 1.0;
        (void)snprintf(app->draw_stroke_hex, sizeof(app->draw_stroke_hex), "#87b8ff");
    } else if (strcmp(c, "green") == 0) {
        app->draw_color_r = 0.50; app->draw_color_g = 0.82; app->draw_color_b = 0.66;
        (void)snprintf(app->draw_stroke_hex, sizeof(app->draw_stroke_hex), "#7fd1a8");
    } else {
        app->draw_color_r = app->ctrl.dark_theme ? 0.93 : 0.12;
        app->draw_color_g = app->ctrl.dark_theme ? 0.93 : 0.14;
        app->draw_color_b = app->ctrl.dark_theme ? 0.94 : 0.19;
        (void)snprintf(app->draw_stroke_hex, sizeof(app->draw_stroke_hex), "%s", app->ctrl.dark_theme ? "#ededf0" : "#1f2430");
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

    /* Append Wave 3 Excalidraw-compatible vector elements from draw_doc */
    if (app->draw_doc.count > 0u) {
        char *v1 = brulion_draw_doc_serialize_v1(&app->draw_doc);
        if (v1 == NULL) {
            (void)snprintf(err_buf, err_cap, "Could not save drawing: failed to serialize vector elements.");
            g_string_free(out, TRUE);
            return NULL;
        }
        const char *elems_key = strstr(v1, "\"elements\":[");
        if (elems_key != NULL) {
            const char *arr_start = elems_key + strlen("\"elements\":[");
            const char *arr_end = strrchr(v1, ']');
            if (arr_end != NULL && arr_end > arr_start) {
                if (emitted > 0u) {
                    g_string_append_c(out, ',');
                }
                g_string_append_len(out, arr_start, (gssize)(arr_end - arr_start));
                emitted += app->draw_doc.count;
            }
        }
        free(v1);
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

bool brulion_views_draw_save_file(BrulionAppState *app, const char *rel_path) {
    if (app == NULL || app->app_locked || !app->ctrl.session_open) {
        return false;
    }
    const char *path = (rel_path != NULL && rel_path[0] != '\0')
        ? rel_path
        : "Rysunki/Sketch.drawing.json";
    size_t saved_elements = 0u;
    size_t saved_points = 0u;
    char msg[512];
    msg[0] = '\0';

    GString *payload = build_drawing_save_payload(
        app,
        path,
        &saved_elements,
        &saved_points,
        msg,
        sizeof(msg)
    );
    if (payload == NULL) {
        if (app->draw_status_label != NULL) {
            gtk_label_set_text(app->draw_status_label, msg);
        }
        brulion_shell_append_log(app, msg);
        return false;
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

    bool ok = false;
    if (has_valid_reply && reported_count == (uint64_t)saved_elements) {
        ok = true;
        app->draw_doc.dirty = false;
        if (app->draw_doc.count == 0u) {
            (void)snprintf(
                msg,
                sizeof(msg),
                "Saved %zu stroke(s) (%zu pts) via drawing.save.",
                saved_elements,
                saved_points
            );
        } else {
            (void)snprintf(
                msg,
                sizeof(msg),
                "Saved %zu element(s) (%zu pts) to %s via drawing.save.",
                saved_elements,
                saved_points,
                path
            );
        }
    } else if (has_valid_reply) {
        (void)snprintf(
            msg,
            sizeof(msg),
            "Could not save drawing: saved %" PRIu64 " of %zu element(s).",
            reported_count,
            saved_elements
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
    return ok;
}

bool brulion_views_draw_load_file(BrulionAppState *app, const char *rel_path) {
    if (app == NULL || app->app_locked || !app->ctrl.session_open
        || rel_path == NULL || rel_path[0] == '\0') {
        return false;
    }
    char *esc = brulion_gtk_json_escape(rel_path);
    if (esc == NULL) {
        return false;
    }
    GString *params = g_string_new(NULL);
    g_string_append_printf(params, "{\"path\":\"%s\"}", esc);
    free(esc);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "drawing.read", params->str, &res);
    g_string_free(params, TRUE);

    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char *err = brulion_view_extract_rpc_error(res.json);
        if (app->draw_status_label != NULL) {
            gtk_label_set_text(app->draw_status_label, err);
        }
        g_free(err);
        brulion_rpc_result_free(&res);
        return false;
    }

    char err_buf[256];
    bool ok = brulion_draw_doc_load_json(&app->draw_doc, res.json, err_buf, sizeof(err_buf));
    brulion_rpc_result_free(&res);
    if (!ok) {
        if (app->draw_status_label != NULL) {
            gtk_label_set_text(app->draw_status_label, err_buf);
        }
        return false;
    }
    app->draw_stroke_count = 0u;
    app->draw_point_count = 0u;
    update_draw_toolbar_sensitivity(app);
    if (app->draw_area != NULL) {
        gtk_widget_queue_draw(GTK_WIDGET(app->draw_area));
    }
    if (app->draw_status_label != NULL) {
        char *msg = g_strdup_printf("Loaded %zu element(s) from %s.", app->draw_doc.count, rel_path);
        gtk_label_set_text(app->draw_status_label, msg);
        g_free(msg);
    }
    return true;
}

bool brulion_views_draw_export_excalidraw_file(BrulionAppState *app, const char *rel_path) {
    if (app == NULL || app->app_locked || app->ctrl.active_vault_path[0] == '\0'
        || !brulion_canvas_is_safe_file_path(rel_path)) {
        return false;
    }
    char *root_real = realpath(app->ctrl.active_vault_path, NULL);
    if (root_real == NULL) {
        return false;
    }
    char *json = brulion_draw_doc_serialize_excalidraw_v2(&app->draw_doc);
    if (json == NULL) {
        free(root_real);
        return false;
    }
    char *full = g_build_filename(root_real, rel_path, NULL);
    char *parent = g_path_get_dirname(full);
    bool ok = false;
    if (g_mkdir_with_parents(parent, 0700) == 0) {
        char *parent_real = realpath(parent, NULL);
        size_t rlen = strlen(root_real);
        bool inside = (parent_real != NULL
                       && strncmp(parent_real, root_real, rlen) == 0
                       && (parent_real[rlen] == '\0' || parent_real[rlen] == '/' || (rlen > 0u && root_real[rlen - 1u] == '/')));
        if (inside && !g_file_test(full, G_FILE_TEST_IS_SYMLINK)) {
            ok = (bool)g_file_set_contents(full, json, -1, NULL);
        }
        free(parent_real);
    }
    g_free(parent);
    g_free(full);
    free(root_real);
    free(json);
    if (app->draw_status_label != NULL) {
        char *msg = ok
            ? g_strdup_printf("Exported Excalidraw v2 JSON (%zu elements) to %s.", app->draw_doc.count, rel_path)
            : g_strdup_printf("Failed exporting Excalidraw v2 JSON to %s.", rel_path);
        gtk_label_set_text(app->draw_status_label, msg);
        g_free(msg);
    }
    return ok;
}

bool brulion_views_draw_import_excalidraw_file(BrulionAppState *app, const char *rel_path) {
    if (app == NULL || app->app_locked || app->ctrl.active_vault_path[0] == '\0'
        || !brulion_canvas_is_safe_file_path(rel_path)) {
        return false;
    }
    uint8_t *bytes = NULL;
    size_t len = 0u;
    if (!brulion_view_read_vault_file_safe(app->ctrl.active_vault_path, rel_path, &bytes, &len)) {
        if (app->draw_status_label != NULL) {
            gtk_label_set_text(app->draw_status_label, "Could not read Excalidraw file inside vault.");
        }
        return false;
    }
    char *raw = g_strndup((const char *)bytes, len);
    g_free(bytes);
    char err_buf[256];
    bool ok = brulion_draw_doc_load_json(&app->draw_doc, raw, err_buf, sizeof(err_buf));
    g_free(raw);
    if (!ok) {
        if (app->draw_status_label != NULL) {
            gtk_label_set_text(app->draw_status_label, err_buf);
        }
        return false;
    }
    app->draw_stroke_count = 0u;
    app->draw_point_count = 0u;
    update_draw_toolbar_sensitivity(app);
    if (app->draw_area != NULL) {
        gtk_widget_queue_draw(GTK_WIDGET(app->draw_area));
    }
    if (app->draw_status_label != NULL) {
        char *msg = g_strdup_printf("Imported %zu Excalidraw element(s) from %s.", app->draw_doc.count, rel_path);
        gtk_label_set_text(app->draw_status_label, msg);
        g_free(msg);
    }
    return true;
}

static void on_draw_save_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    const char *p = app->draw_path_entry != NULL
        ? gtk_editable_get_text(GTK_EDITABLE(app->draw_path_entry))
        : "Rysunki/Sketch.drawing.json";
    (void)brulion_views_draw_save_file(app, p);
}

static void on_draw_load_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    const char *p = app->draw_path_entry != NULL
        ? gtk_editable_get_text(GTK_EDITABLE(app->draw_path_entry))
        : "Rysunki/Sketch.drawing.json";
    (void)brulion_views_draw_load_file(app, p);
}

static void on_draw_export_excalidraw_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    (void)brulion_views_draw_export_excalidraw_file(app, "Rysunki/Sketch.excalidraw.json");
}

static void on_draw_import_excalidraw_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    (void)brulion_views_draw_import_excalidraw_file(app, "Rysunki/Sketch.excalidraw.json");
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
        /* Tool palette row: Select, Pen, Rect, Ellipse, Line, Arrow, Text */
        GtkWidget *tool_flow = gtk_flow_box_new();
        gtk_flow_box_set_selection_mode(GTK_FLOW_BOX(tool_flow), GTK_SELECTION_NONE);
        gtk_flow_box_set_column_spacing(GTK_FLOW_BOX(tool_flow), 4);
        gtk_flow_box_set_row_spacing(GTK_FLOW_BOX(tool_flow), 4);
        gtk_flow_box_set_min_children_per_line(GTK_FLOW_BOX(tool_flow), 3);
        gtk_flow_box_set_max_children_per_line(GTK_FLOW_BOX(tool_flow), 7);
        static const char *const kToolLabels[7] = { "Select", "Pen", "Rect", "Ellipse", "Line", "Arrow", "Text" };
        for (size_t i = 0u; i < 7u; ++i) {
            GtkWidget *tb = gtk_button_new_with_label(kToolLabels[i]);
            brulion_shell_set_a11y(tb, kToolLabels[i], "Select vector drawing tool");
            g_object_set_data(G_OBJECT(tb), "brulion-draw-tool", GINT_TO_POINTER((int)i));
            g_signal_connect(tb, "clicked", G_CALLBACK(on_draw_tool_clicked), app);
            app->draw_tool_btns[i] = tb;
            gtk_flow_box_insert(GTK_FLOW_BOX(tool_flow), tb, -1);
        }
        gtk_box_append(GTK_BOX(root), tool_flow);

        /* Ink colors + Undo/Redo/Delete/Clear */
        GtkWidget *tools = gtk_flow_box_new();
        gtk_flow_box_set_selection_mode(GTK_FLOW_BOX(tools), GTK_SELECTION_NONE);
        gtk_flow_box_set_column_spacing(GTK_FLOW_BOX(tools), 4);
        gtk_flow_box_set_row_spacing(GTK_FLOW_BOX(tools), 4);
        gtk_flow_box_set_min_children_per_line(GTK_FLOW_BOX(tools), 3);
        gtk_flow_box_set_max_children_per_line(GTK_FLOW_BOX(tools), 8);
        static const char *const kInkIds[4] = {"coral", "blue", "green", "fg"};
        static const char *const kInkLabels[4] = {"Coral", "Blue", "Green", "Ink"};
        for (size_t i = 0u; i < 4u; ++i) {
            GtkWidget *cb = gtk_button_new_with_label(kInkLabels[i]);
            brulion_shell_set_a11y(cb, kInkLabels[i], "Select drawing ink color");
            g_object_set_data(G_OBJECT(cb), "brulion-ink", (gpointer)kInkIds[i]);
            g_signal_connect(cb, "clicked", G_CALLBACK(on_draw_color_clicked), app);
            gtk_flow_box_insert(GTK_FLOW_BOX(tools), cb, -1);
        }
        GtkWidget *undo_btn = gtk_button_new_with_label("Undo");
        app->draw_undo_btn = GTK_BUTTON(undo_btn);
        brulion_shell_set_a11y(undo_btn, "Undo drawing edit", "Reverts the last drawing change");
        g_signal_connect(undo_btn, "clicked", G_CALLBACK(on_draw_undo_clicked), app);
        gtk_flow_box_insert(GTK_FLOW_BOX(tools), undo_btn, -1);

        GtkWidget *redo_btn = gtk_button_new_with_label("Redo");
        app->draw_redo_btn = GTK_BUTTON(redo_btn);
        brulion_shell_set_a11y(redo_btn, "Redo drawing edit", "Re-applies the undone drawing change");
        g_signal_connect(redo_btn, "clicked", G_CALLBACK(on_draw_redo_clicked), app);
        gtk_flow_box_insert(GTK_FLOW_BOX(tools), redo_btn, -1);

        GtkWidget *del_btn = gtk_button_new_with_label("Delete");
        app->draw_delete_btn = GTK_BUTTON(del_btn);
        gtk_widget_add_css_class(del_btn, "destructive-action");
        brulion_shell_set_a11y(del_btn, "Delete selected shape", "Removes the selected vector element");
        g_signal_connect(del_btn, "clicked", G_CALLBACK(on_draw_delete_clicked), app);
        gtk_flow_box_insert(GTK_FLOW_BOX(tools), del_btn, -1);

        GtkWidget *clr = gtk_button_new_with_label("Clear");
        brulion_shell_set_a11y(clr, "Clear drawing", "Clears all elements from the drawing board");
        g_signal_connect(clr, "clicked", G_CALLBACK(on_draw_clear_clicked), app);
        gtk_flow_box_insert(GTK_FLOW_BOX(tools), clr, -1);
        gtk_box_append(GTK_BOX(root), tools);

        /* Text tool input + file save/load & Excalidraw v2 round-trip bar */
        GtkWidget *text_row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6);
        app->draw_text_entry = GTK_ENTRY(gtk_entry_new());
        gtk_entry_set_placeholder_text(app->draw_text_entry, "Text element (UTF-8 ąćęłńóśźż)…");
        gtk_widget_set_hexpand(GTK_WIDGET(app->draw_text_entry), TRUE);
        brulion_shell_configure_editable_ime(GTK_WIDGET(app->draw_text_entry), GTK_INPUT_PURPOSE_FREE_FORM, GTK_INPUT_HINT_SPELLCHECK);
        brulion_shell_set_a11y(GTK_WIDGET(app->draw_text_entry), "Drawing text label", "UTF-8 text placed when clicking with the Text tool");
        gtk_box_append(GTK_BOX(text_row), GTK_WIDGET(app->draw_text_entry));

        app->draw_path_entry = GTK_ENTRY(gtk_entry_new());
        gtk_editable_set_text(GTK_EDITABLE(app->draw_path_entry), "Rysunki/Sketch.drawing.json");
        brulion_shell_configure_editable_ime(GTK_WIDGET(app->draw_path_entry), GTK_INPUT_PURPOSE_FREE_FORM, GTK_INPUT_HINT_NO_SPELLCHECK);
        brulion_shell_set_a11y(GTK_WIDGET(app->draw_path_entry), "Drawing file path", "Vault-relative .drawing.json path");
        gtk_box_append(GTK_BOX(text_row), GTK_WIDGET(app->draw_path_entry));
        gtk_box_append(GTK_BOX(root), text_row);

        GtkWidget *io_row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6);
        GtkWidget *save = gtk_button_new_with_label("Save drawing");
        gtk_widget_add_css_class(save, "brulion-accent-button");
        brulion_shell_set_a11y(save, "Save drawing", "Persists the drawing elements into the vault via drawing.save");
        g_signal_connect(save, "clicked", G_CALLBACK(on_draw_save_clicked), app);
        gtk_box_append(GTK_BOX(io_row), save);

        GtkWidget *load = gtk_button_new_with_label("Load");
        app->draw_load_btn = GTK_BUTTON(load);
        brulion_shell_set_a11y(load, "Load drawing", "Loads a .drawing.json file via drawing.read");
        g_signal_connect(load, "clicked", G_CALLBACK(on_draw_load_clicked), app);
        gtk_box_append(GTK_BOX(io_row), load);

        GtkWidget *exp = gtk_button_new_with_label("Export Excalidraw v2");
        app->draw_export_excalidraw_btn = GTK_BUTTON(exp);
        brulion_shell_set_a11y(exp, "Export Excalidraw v2", "Exports vector elements as Excalidraw v2 JSON to disk");
        g_signal_connect(exp, "clicked", G_CALLBACK(on_draw_export_excalidraw_clicked), app);
        gtk_box_append(GTK_BOX(io_row), exp);

        GtkWidget *imp = gtk_button_new_with_label("Import Excalidraw v2");
        app->draw_import_excalidraw_btn = GTK_BUTTON(imp);
        brulion_shell_set_a11y(imp, "Import Excalidraw v2", "Imports Excalidraw v2 JSON from disk");
        g_signal_connect(imp, "clicked", G_CALLBACK(on_draw_import_excalidraw_clicked), app);
        gtk_box_append(GTK_BOX(io_row), imp);
        gtk_box_append(GTK_BOX(root), io_row);

        app->draw_area = GTK_DRAWING_AREA(gtk_drawing_area_new());
        gtk_widget_add_css_class(GTK_WIDGET(app->draw_area), "brulion-canvas-surface");
        gtk_widget_set_vexpand(GTK_WIDGET(app->draw_area), TRUE);
        gtk_drawing_area_set_content_width(app->draw_area, 580);
        gtk_drawing_area_set_content_height(app->draw_area, 280);
        gtk_drawing_area_set_draw_func(app->draw_area, draw_board_render, app, NULL);
        brulion_shell_set_a11y(GTK_WIDGET(app->draw_area), "Cairo Drawing board", "Vector Excalidraw-compatible drawing board");

        GtkGesture *drag = gtk_gesture_drag_new();
        g_signal_connect(drag, "drag-begin", G_CALLBACK(on_drag_begin), app);
        g_signal_connect(drag, "drag-update", G_CALLBACK(on_drag_update), app);
        g_signal_connect(drag, "drag-end", G_CALLBACK(on_drag_end), app);
        gtk_widget_add_controller(GTK_WIDGET(app->draw_area), GTK_EVENT_CONTROLLER(drag));

        gtk_box_append(GTK_BOX(root), GTK_WIDGET(app->draw_area));
        app->draw_status_label = GTK_LABEL(gtk_label_new("Vector tools ready (.drawing.json v1 & Excalidraw v2)."));
        gtk_label_set_xalign(app->draw_status_label, 0.0f);
        gtk_box_append(GTK_BOX(root), GTK_WIDGET(app->draw_status_label));
        update_draw_toolbar_sensitivity(app);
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

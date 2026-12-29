/*
 * Brulion Linux GTK4 Shell — Knowledge, Graph, Canvas, Search & Media Views
 * Implements: canvas, bases, allPages, tags, graph, search, attachments, pdf, webViewer.
 */

#include "brulion_views.h"

#include <inttypes.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void parse_canvas_color(const char *color, bool dark_theme, double *r, double *g, double *b) {
    if (color != NULL && color[0] == '#' && strlen(color) == 7u) {
        unsigned int rv = 0u, gv = 0u, bv = 0u;
        if (sscanf(color + 1, "%2x%2x%2x", &rv, &gv, &bv) == 3) {
            *r = (double)rv / 255.0;
            *g = (double)gv / 255.0;
            *b = (double)bv / 255.0;
            return;
        }
    }
    if (dark_theme) {
        *r = 1.0;
        *g = 0.48;
        *b = 0.40;
    } else {
        *r = 0.72;
        *g = 0.27;
        *b = 0.11;
    }
}

static void draw_centered_empty_text(cairo_t *cr, int width, int height, bool dark_theme, const char *text) {
    cairo_text_extents_t ext;
    cairo_select_font_face(cr, "Inter", CAIRO_FONT_SLANT_NORMAL, CAIRO_FONT_WEIGHT_NORMAL);
    cairo_set_font_size(cr, 13.0);
    cairo_text_extents(cr, text, &ext);
    if (dark_theme) {
        cairo_set_source_rgb(cr, 0.66, 0.66, 0.69);
    } else {
        cairo_set_source_rgb(cr, 0.36, 0.38, 0.44);
    }
    double tx = ((double)width - ext.width) * 0.5 - ext.x_bearing;
    double ty = ((double)height - ext.height) * 0.5 - ext.y_bearing;
    cairo_move_to(cr, tx, ty);
    cairo_show_text(cr, text);
}

static void draw_canvas_preview(
    GtkDrawingArea *area,
    cairo_t *cr,
    int width,
    int height,
    gpointer user_data
) {
    (void)area;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (width <= 0 || height <= 0) {
        return;
    }

    if (app->ctrl.dark_theme) {
        cairo_set_source_rgb(cr, 0.08, 0.08, 0.09);
    } else {
        cairo_set_source_rgb(cr, 0.98, 0.99, 1.0);
    }
    cairo_paint(cr);

    /* Subtle dot grid */
    cairo_set_source_rgba(cr, 0.55, 0.55, 0.62, 0.25);
    for (int y = 24; y < height; y += 28) {
        for (int x = 24; x < width; x += 28) {
            cairo_arc(cr, (double)x, (double)y, 1.2, 0.0, 2.0 * G_PI);
            cairo_fill(cr);
        }
    }

    if (app->canvas_node_count == 0u) {
        const char *msg = app->canvas_board_count == 0u
            ? "No canvas boards in vault"
            : "Selected canvas board has no nodes";
        draw_centered_empty_text(cr, width, height, app->ctrl.dark_theme, msg);
        return;
    }

    /* Compute bounding box to auto-fit live canvas coordinates into the viewport */
    double min_x = isfinite(app->canvas_nodes[0].x) ? app->canvas_nodes[0].x : 0.0;
    double min_y = isfinite(app->canvas_nodes[0].y) ? app->canvas_nodes[0].y : 0.0;
    double w0 = (isfinite(app->canvas_nodes[0].width) && app->canvas_nodes[0].width > 1.0) ? app->canvas_nodes[0].width : 120.0;
    double h0 = (isfinite(app->canvas_nodes[0].height) && app->canvas_nodes[0].height > 1.0) ? app->canvas_nodes[0].height : 60.0;
    double max_x = min_x + w0;
    double max_y = min_y + h0;
    for (size_t i = 1u; i < app->canvas_node_count; ++i) {
        const BrulionCanvasNodeItem *n = &app->canvas_nodes[i];
        double nx = isfinite(n->x) ? n->x : 0.0;
        double ny = isfinite(n->y) ? n->y : 0.0;
        double nw = (isfinite(n->width) && n->width > 1.0) ? n->width : 120.0;
        double nh = (isfinite(n->height) && n->height > 1.0) ? n->height : 60.0;
        if (nx < min_x) min_x = nx;
        if (ny < min_y) min_y = ny;
        if (nx + nw > max_x) max_x = nx + nw;
        if (ny + nh > max_y) max_y = ny + nh;
    }

    double pad = 24.0;
    double bw = max_x - min_x;
    double bh = max_y - min_y;
    if (bw < 1.0) bw = 1.0;
    if (bh < 1.0) bh = 1.0;
    double sx = ((double)width - 2.0 * pad) / bw;
    double sy = ((double)height - 2.0 * pad) / bh;
    double scale = sx < sy ? sx : sy;
    if (scale > 1.2) scale = 1.2;
    if (scale < 0.05) scale = 0.05;
    double off_x = ((double)width - bw * scale) * 0.5 - min_x * scale;
    double off_y = ((double)height - bh * scale) * 0.5 - min_y * scale;

    /* Draw live edges */
    cairo_set_source_rgba(cr, 0.55, 0.58, 0.68, 0.72);
    cairo_set_line_width(cr, 1.75);
    for (size_t i = 0u; i < app->canvas_edge_count; ++i) {
        const BrulionCanvasEdgeItem *e = &app->canvas_edges[i];
        const BrulionCanvasNodeItem *from = NULL;
        const BrulionCanvasNodeItem *to = NULL;
        for (size_t j = 0u; j < app->canvas_node_count; ++j) {
            if (e->from_node != NULL && strcmp(app->canvas_nodes[j].id, e->from_node) == 0) {
                from = &app->canvas_nodes[j];
            }
            if (e->to_node != NULL && strcmp(app->canvas_nodes[j].id, e->to_node) == 0) {
                to = &app->canvas_nodes[j];
            }
        }
        if (from == NULL || to == NULL) {
            continue;
        }
        double fx = (from->x + (from->width > 1.0 ? from->width : 120.0) * 0.5) * scale + off_x;
        double fy = (from->y + (from->height > 1.0 ? from->height : 60.0) * 0.5) * scale + off_y;
        double tx = (to->x + (to->width > 1.0 ? to->width : 120.0) * 0.5) * scale + off_x;
        double ty = (to->y + (to->height > 1.0 ? to->height : 60.0) * 0.5) * scale + off_y;
        cairo_move_to(cr, fx, fy);
        cairo_line_to(cr, tx, ty);
        cairo_stroke(cr);
    }

    /* Draw live nodes */
    cairo_select_font_face(cr, "Inter", CAIRO_FONT_SLANT_NORMAL, CAIRO_FONT_WEIGHT_BOLD);
    cairo_set_font_size(cr, 12.0);
    for (size_t i = 0u; i < app->canvas_node_count; ++i) {
        const BrulionCanvasNodeItem *n = &app->canvas_nodes[i];
        double rx = n->x * scale + off_x;
        double ry = n->y * scale + off_y;
        double rw = (n->width > 1.0 ? n->width : 120.0) * scale;
        double rh = (n->height > 1.0 ? n->height : 60.0) * scale;
        if (rw < 28.0) rw = 28.0;
        if (rh < 22.0) rh = 22.0;

        if (app->ctrl.dark_theme) {
            cairo_set_source_rgba(cr, 0.08, 0.08, 0.10, 0.92);
        } else {
            cairo_set_source_rgba(cr, 1.0, 1.0, 1.0, 0.95);
        }
        cairo_rectangle(cr, rx, ry, rw, rh);
        cairo_fill_preserve(cr);

        double ar = 0.0, ag = 0.0, ab = 0.0;
        parse_canvas_color(n->color, app->ctrl.dark_theme, &ar, &ag, &ab);
        cairo_set_source_rgba(cr, ar, ag, ab, 0.88);
        cairo_set_line_width(cr, 2.0);
        cairo_stroke(cr);

        if (app->ctrl.dark_theme) {
            cairo_set_source_rgb(cr, 0.93, 0.93, 0.94);
        } else {
            cairo_set_source_rgb(cr, 0.12, 0.14, 0.19);
        }
        const char *lbl = (n->label != NULL && n->label[0] != '\0') ? n->label : n->id;
        char short_lbl[48];
        (void)snprintf(short_lbl, sizeof(short_lbl), "%.44s", lbl != NULL ? lbl : "");
        cairo_move_to(cr, rx + 8.0, ry + 20.0);
        cairo_show_text(cr, short_lbl);
    }
}

static void draw_graph_preview(
    GtkDrawingArea *area,
    cairo_t *cr,
    int width,
    int height,
    gpointer user_data
) {
    (void)area;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (width <= 0 || height <= 0) {
        return;
    }

    if (app->ctrl.dark_theme) {
        cairo_set_source_rgb(cr, 0.05, 0.05, 0.07);
    } else {
        cairo_set_source_rgb(cr, 0.96, 0.97, 0.98);
    }
    cairo_paint(cr);

    size_t n_nodes = app->graph_node_count;
    if (n_nodes == 0u) {
        draw_centered_empty_text(
            cr,
            width,
            height,
            app->ctrl.dark_theme,
            "No graph nodes yet — add notes and [[wikilinks]]"
        );
        return;
    }

    double *xs = (double *)malloc(n_nodes * sizeof(double));
    double *ys = (double *)malloc(n_nodes * sizeof(double));
    if (xs == NULL || ys == NULL) {
        free(xs);
        free(ys);
        return;
    }

    double cx = (double)width * 0.5;
    double cy = (double)height * 0.5;
    double rx = (double)(width > 240 ? width / 3 : 70);
    double ry = (double)(height > 180 ? height / 3 : 50);

    if (n_nodes == 1u) {
        xs[0] = cx;
        ys[0] = cy;
    } else {
        for (size_t i = 0u; i < n_nodes; ++i) {
            double ang = ((double)i * 2.0 * G_PI) / (double)n_nodes - G_PI / 2.0;
            xs[i] = cx + cos(ang) * rx;
            ys[i] = cy + sin(ang) * ry;
        }
    }

    /* Draw live wikilink edges */
    cairo_set_source_rgba(cr, 0.55, 0.58, 0.68, 0.60);
    cairo_set_line_width(cr, 1.5);
    for (size_t e = 0u; e < app->graph_edge_count; ++e) {
        const char *src = app->graph_edges[e].source;
        const char *tgt = app->graph_edges[e].target;
        size_t si = n_nodes;
        size_t ti = n_nodes;
        for (size_t i = 0u; i < n_nodes; ++i) {
            if (src != NULL && strcmp(app->graph_nodes[i].id, src) == 0) si = i;
            if (tgt != NULL && strcmp(app->graph_nodes[i].id, tgt) == 0) ti = i;
        }
        if (si < n_nodes && ti < n_nodes) {
            cairo_move_to(cr, xs[si], ys[si]);
            cairo_line_to(cr, xs[ti], ys[ti]);
            cairo_stroke(cr);
        }
    }

    /* Draw live nodes scaled by degree */
    cairo_select_font_face(cr, "Inter", CAIRO_FONT_SLANT_NORMAL, CAIRO_FONT_WEIGHT_NORMAL);
    cairo_set_font_size(cr, 11.0);
    for (size_t i = 0u; i < n_nodes; ++i) {
        const BrulionGraphNode *node = &app->graph_nodes[i];
        double radius = 6.0 + (double)(node->degree < 6u ? node->degree : 6u) * 1.5;
        bool is_active = (app->ctrl.active_page_id[0] != '\0' && strcmp(app->ctrl.active_page_id, node->id) == 0);
        if (is_active) {
            if (app->ctrl.dark_theme) {
                cairo_set_source_rgb(cr, 1.0, 0.48, 0.40);
            } else {
                cairo_set_source_rgb(cr, 0.72, 0.27, 0.11);
            }
        } else {
            if (app->ctrl.dark_theme) {
                cairo_set_source_rgb(cr, 0.73, 0.64, 1.0);
            } else {
                cairo_set_source_rgb(cr, 0.37, 0.25, 0.79);
            }
        }
        cairo_arc(cr, xs[i], ys[i], radius, 0.0, 2.0 * G_PI);
        cairo_fill(cr);

        if (app->ctrl.dark_theme) {
            cairo_set_source_rgb(cr, 0.93, 0.93, 0.94);
        } else {
            cairo_set_source_rgb(cr, 0.12, 0.14, 0.19);
        }
        const char *lbl = (node->title != NULL && node->title[0] != '\0') ? node->title : node->id;
        cairo_move_to(cr, xs[i] + radius + 5.0, ys[i] + 4.0);
        cairo_show_text(cr, lbl);
    }

    free(xs);
    free(ys);
}

static void clear_canvas_doc_cache(BrulionAppState *app) {
    for (size_t i = 0u; i < app->canvas_node_count; ++i) {
        g_free(app->canvas_nodes[i].id);
        g_free(app->canvas_nodes[i].kind);
        g_free(app->canvas_nodes[i].label);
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
}

static void load_canvas_board(BrulionAppState *app, const char *path) {
    clear_canvas_doc_cache(app);
    if (path == NULL || path[0] == '\0' || !app->ctrl.session_open) {
        app->canvas_active_path[0] = '\0';
        return;
    }
    (void)snprintf(app->canvas_active_path, sizeof(app->canvas_active_path), "%s", path);

    char *esc = brulion_gtk_json_escape(path);
    if (esc == NULL) {
        return;
    }
    size_t pcap = strlen(esc) + 32u;
    char *params = (char *)malloc(pcap);
    if (params == NULL) {
        free(esc);
        return;
    }
    (void)snprintf(params, pcap, "{\"path\":\"%s\"}", esc);
    free(esc);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "canvas.read", params, &res);
    free(params);

    if (st == BRULION_BLOOD_STATUS_OK && !res.is_rpc_error && res.json != NULL) {
        BrulionJsonValue *root = brulion_json_parse(res.json);
        const BrulionJsonValue *nodes = brulion_json_get(root, "nodes");
        const BrulionJsonValue *edges = brulion_json_get(root, "edges");

        if (nodes != NULL && nodes->kind == BRULION_JSON_ARRAY && nodes->u.arr.len > 0u) {
            app->canvas_nodes = (BrulionCanvasNodeItem *)calloc(nodes->u.arr.len, sizeof(BrulionCanvasNodeItem));
            if (app->canvas_nodes != NULL) {
                for (size_t i = 0u; i < nodes->u.arr.len; ++i) {
                    const BrulionJsonValue *nv = nodes->u.arr.items[i];
                    if (nv == NULL || nv->kind != BRULION_JSON_OBJECT) {
                        continue;
                    }
                    BrulionCanvasNodeItem *dst = &app->canvas_nodes[app->canvas_node_count++];
                    dst->id = g_strdup(brulion_json_as_string(brulion_json_get(nv, "id"), ""));
                    const char *kind = brulion_json_as_string(brulion_json_get(nv, "kind"), NULL);
                    if (kind == NULL) {
                        kind = brulion_json_as_string(brulion_json_get(nv, "type"), "text");
                    }
                    dst->kind = g_strdup(kind);
                    dst->x = brulion_json_as_number(brulion_json_get(nv, "x"), 0.0);
                    dst->y = brulion_json_as_number(brulion_json_get(nv, "y"), 0.0);
                    dst->width = brulion_json_as_number(brulion_json_get(nv, "width"), 140.0);
                    dst->height = brulion_json_as_number(brulion_json_get(nv, "height"), 70.0);
                    const char *lbl = brulion_json_as_string(brulion_json_get(nv, "label"), "");
                    if (lbl[0] == '\0') {
                        lbl = brulion_json_as_string(brulion_json_get(nv, "text"), "");
                    }
                    if (lbl[0] == '\0') {
                        lbl = brulion_json_as_string(brulion_json_get(nv, "file"), "");
                    }
                    if (lbl[0] == '\0') {
                        lbl = dst->id;
                    }
                    dst->label = g_strdup(lbl);
                    dst->color = g_strdup(brulion_json_as_string(brulion_json_get(nv, "color"), ""));
                }
            }
        }
        if (edges != NULL && edges->kind == BRULION_JSON_ARRAY && edges->u.arr.len > 0u) {
            app->canvas_edges = (BrulionCanvasEdgeItem *)calloc(edges->u.arr.len, sizeof(BrulionCanvasEdgeItem));
            if (app->canvas_edges != NULL) {
                for (size_t i = 0u; i < edges->u.arr.len; ++i) {
                    const BrulionJsonValue *ev = edges->u.arr.items[i];
                    if (ev == NULL || ev->kind != BRULION_JSON_OBJECT) {
                        continue;
                    }
                    BrulionCanvasEdgeItem *dst = &app->canvas_edges[app->canvas_edge_count++];
                    dst->id = g_strdup(brulion_json_as_string(brulion_json_get(ev, "id"), ""));
                    const char *fn = brulion_json_as_string(brulion_json_get(ev, "from_node"), NULL);
                    if (fn == NULL) {
                        fn = brulion_json_as_string(brulion_json_get(ev, "fromNode"), "");
                    }
                    const char *tn = brulion_json_as_string(brulion_json_get(ev, "to_node"), NULL);
                    if (tn == NULL) {
                        tn = brulion_json_as_string(brulion_json_get(ev, "toNode"), "");
                    }
                    dst->from_node = g_strdup(fn);
                    dst->to_node = g_strdup(tn);
                    dst->label = g_strdup(brulion_json_as_string(brulion_json_get(ev, "label"), ""));
                }
            }
        }
        brulion_json_free(root);
    }
    brulion_rpc_result_free(&res);
}

static void update_canvas_summary_label(BrulionAppState *app) {
    if (app->canvas_output == NULL) {
        return;
    }
    if (app->canvas_board_count == 0u) {
        gtk_label_set_text(app->canvas_output, "No canvas boards in vault yet.");
        return;
    }
    char *summary = g_strdup_printf(
        "%zu board(s) · %s (%zu node(s), %zu edge(s))",
        app->canvas_board_count,
        app->canvas_active_path[0] != '\0' ? app->canvas_active_path : "none selected",
        app->canvas_node_count,
        app->canvas_edge_count
    );
    gtk_label_set_text(app->canvas_output, summary);
    g_free(summary);
}

static void on_canvas_row_activated(GtkListBox *box, GtkListBoxRow *row, gpointer user_data) {
    (void)box;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || row == NULL) {
        return;
    }
    const char *path = (const char *)g_object_get_data(G_OBJECT(row), "brulion-canvas-path");
    if (path != NULL && path[0] != '\0') {
        load_canvas_board(app, path);
        update_canvas_summary_label(app);
        if (app->canvas_area != NULL) {
            gtk_widget_queue_draw(GTK_WIDGET(app->canvas_area));
        }
    }
}

static void on_base_row_activated(GtkListBox *box, GtkListBoxRow *row, gpointer user_data) {
    (void)box;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || row == NULL || app->bases_detail == NULL) {
        return;
    }
    const char *path = (const char *)g_object_get_data(G_OBJECT(row), "brulion-base-path");
    if (path == NULL || path[0] == '\0') {
        return;
    }
    char *esc = brulion_gtk_json_escape(path);
    if (esc == NULL) {
        return;
    }
    size_t pcap = strlen(esc) + 32u;
    char *params = (char *)malloc(pcap);
    if (params == NULL) {
        free(esc);
        return;
    }
    (void)snprintf(params, pcap, "{\"path\":\"%s\"}", esc);
    free(esc);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "bases.evaluate", params, &res);
    free(params);
    if (st == BRULION_BLOOD_STATUS_OK && !res.is_rpc_error && res.json != NULL) {
        BrulionJsonValue *root = brulion_json_parse(res.json);
        const BrulionJsonValue *rows = brulion_json_get(root, "rows");
        size_t rc = (rows != NULL && rows->kind == BRULION_JSON_ARRAY) ? rows->u.arr.len : 0u;
        char *txt = g_strdup_printf("%s evaluated: %zu row(s).", path, rc);
        gtk_label_set_text(app->bases_detail, txt);
        g_free(txt);
        brulion_json_free(root);
    } else {
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(app->bases_detail, err);
        g_free(err);
    }
    brulion_rpc_result_free(&res);
}

static void on_main_search_changed(GtkSearchEntry *entry, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    const char *q = gtk_editable_get_text(GTK_EDITABLE(entry));
    brulion_view_clear_list(app->search_results_list);
    if (q == NULL || q[0] == '\0') {
        gtk_label_set_text(app->search_output, "Type a query to search your vault.");
        return;
    }
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_search(&app->ctrl, q, &res);
    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(app->search_output, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        return;
    }
    BrulionJsonValue *root = brulion_json_parse(res.json);
    size_t count = 0u;
    if (root != NULL && root->kind == BRULION_JSON_ARRAY) {
        count = root->u.arr.len;
        for (size_t i = 0u; i < count; ++i) {
            const BrulionJsonValue *hit = root->u.arr.items[i];
            const char *path = brulion_json_as_string(brulion_json_get(hit, "path"), NULL);
            const char *title = brulion_json_as_string(brulion_json_get(hit, "title"), path);
            const char *snippet = brulion_json_as_string(brulion_json_get(hit, "snippet"), "");
            uint64_t score = brulion_json_as_u64(brulion_json_get(hit, "score"), 0u);
            if (path == NULL || path[0] == '\0') {
                continue;
            }
            char *sub = snippet[0] != '\0'
                ? g_strdup_printf("%s — %s", path, snippet)
                : g_strdup(path);
            char *badge = score > 0u ? g_strdup_printf("score %" PRIu64, score) : NULL;
            GtkWidget *row_w = brulion_view_make_item_row(title, sub, badge);
            g_free(sub);
            g_free(badge);

            GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
            gtk_list_box_row_set_child(row, row_w);
            g_object_set_data_full(G_OBJECT(row), "brulion-page-id", g_strdup(path), g_free);
            gtk_list_box_append(app->search_results_list, GTK_WIDGET(row));
        }
    }
    if (count == 0u) {
        char *msg = g_strdup_printf("No matches for \"%s\".", q);
        gtk_label_set_text(app->search_output, msg);
        brulion_view_append_empty_row(app->search_results_list, "No matching notes found.");
        g_free(msg);
    } else {
        char *msg = g_strdup_printf("%zu match(es) for \"%s\" — click a result to open.", count, q);
        gtk_label_set_text(app->search_output, msg);
        g_free(msg);
    }
    brulion_json_free(root);
    brulion_rpc_result_free(&res);
}

static void refresh_canvas_view(BrulionAppState *app) {
    if (!app->ctrl.session_open) {
        return;
    }
    brulion_view_clear_list(app->canvas_list);
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "canvas.list", "{}", &res);
    app->canvas_board_count = 0u;
    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        clear_canvas_doc_cache(app);
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(app->canvas_output, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        if (app->canvas_area != NULL) {
            gtk_widget_queue_draw(GTK_WIDGET(app->canvas_area));
        }
        return;
    }
    BrulionJsonValue *root = brulion_json_parse(res.json);
    const char *first_path = NULL;
    bool active_still_exists = false;
    if (root != NULL && root->kind == BRULION_JSON_ARRAY) {
        for (size_t i = 0u; i < root->u.arr.len; ++i) {
            const char *path = brulion_json_as_string(root->u.arr.items[i], NULL);
            if (path == NULL || path[0] == '\0') {
                continue;
            }
            if (first_path == NULL) {
                first_path = path;
            }
            if (app->canvas_active_path[0] != '\0' && strcmp(app->canvas_active_path, path) == 0) {
                active_still_exists = true;
            }
            app->canvas_board_count++;
            GtkWidget *row_w = brulion_view_make_item_row(path, "Click to preview board", "canvas");
            GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
            gtk_list_box_row_set_child(row, row_w);
            g_object_set_data_full(G_OBJECT(row), "brulion-canvas-path", g_strdup(path), g_free);
            gtk_list_box_append(app->canvas_list, GTK_WIDGET(row));
        }
    }
    if (app->canvas_board_count == 0u) {
        clear_canvas_doc_cache(app);
        app->canvas_active_path[0] = '\0';
        brulion_view_append_empty_row(app->canvas_list, "No .canvas files in vault.");
    } else if (active_still_exists) {
        load_canvas_board(app, app->canvas_active_path);
    } else if (first_path != NULL) {
        load_canvas_board(app, first_path);
    }
    update_canvas_summary_label(app);
    brulion_json_free(root);
    brulion_rpc_result_free(&res);
    brulion_shell_update_host_banner(app);
    if (app->canvas_area != NULL) {
        gtk_widget_queue_draw(GTK_WIDGET(app->canvas_area));
    }
}

static void refresh_bases_view(BrulionAppState *app) {
    if (!app->ctrl.session_open) {
        return;
    }
    brulion_view_clear_list(app->bases_list);
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "bases.list", "{}", &res);
    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(app->bases_output, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        return;
    }
    BrulionJsonValue *root = brulion_json_parse(res.json);
    size_t count = 0u;
    if (root != NULL && root->kind == BRULION_JSON_ARRAY) {
        for (size_t i = 0u; i < root->u.arr.len; ++i) {
            const char *path = brulion_json_as_string(root->u.arr.items[i], NULL);
            if (path == NULL || path[0] == '\0') {
                continue;
            }
            count++;
            GtkWidget *row_w = brulion_view_make_item_row(path, "Click to evaluate base", "base");
            GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
            gtk_list_box_row_set_child(row, row_w);
            g_object_set_data_full(G_OBJECT(row), "brulion-base-path", g_strdup(path), g_free);
            gtk_list_box_append(app->bases_list, GTK_WIDGET(row));
        }
    }
    if (count == 0u) {
        gtk_label_set_text(app->bases_output, "No .base files in vault yet.");
        brulion_view_append_empty_row(app->bases_list, "No bases found.");
    } else {
        char *msg = g_strdup_printf("%zu base(s) in vault — click one to evaluate.", count);
        gtk_label_set_text(app->bases_output, msg);
        g_free(msg);
    }
    brulion_json_free(root);
    brulion_rpc_result_free(&res);
    brulion_shell_update_host_banner(app);
}

static void refresh_all_pages_view(BrulionAppState *app) {
    if (!app->ctrl.session_open) {
        return;
    }
    brulion_view_clear_list(app->all_pages_list);
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "pages.listMeta", "{}", &res);
    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(app->all_pages_output, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        return;
    }
    BrulionJsonValue *root = brulion_json_parse(res.json);
    size_t count = 0u;
    if (root != NULL && root->kind == BRULION_JSON_ARRAY) {
        for (size_t i = 0u; i < root->u.arr.len; ++i) {
            const BrulionJsonValue *p = root->u.arr.items[i];
            const char *path = brulion_json_as_string(brulion_json_get(p, "path"), NULL);
            const char *title = brulion_json_as_string(brulion_json_get(p, "title"), path);
            const char *folder = brulion_json_as_string(brulion_json_get(p, "folder"), "");
            uint64_t words = brulion_json_as_u64(brulion_json_get(p, "word_count"), 0u);
            uint64_t tasks = brulion_json_as_u64(brulion_json_get(p, "task_count"), 0u);
            uint64_t links = brulion_json_as_u64(brulion_json_get(p, "link_count"), 0u);
            bool fav = brulion_json_as_bool(brulion_json_get(p, "favorite"), false);
            if (path == NULL || path[0] == '\0') {
                continue;
            }
            count++;
            char *sub = folder[0] != '\0'
                ? g_strdup_printf("%s · folder: %s · %" PRIu64 " task(s) · %" PRIu64 " link(s)", path, folder, tasks, links)
                : g_strdup_printf("%s · %" PRIu64 " task(s) · %" PRIu64 " link(s)", path, tasks, links);
            char *badge = g_strdup_printf("%s%" PRIu64 " w", fav ? "★ " : "", words);
            GtkWidget *row_w = brulion_view_make_item_row(title, sub, badge);
            g_free(sub);
            g_free(badge);

            GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
            gtk_list_box_row_set_child(row, row_w);
            g_object_set_data_full(G_OBJECT(row), "brulion-page-id", g_strdup(path), g_free);
            gtk_list_box_append(app->all_pages_list, GTK_WIDGET(row));
        }
    }
    if (count == 0u) {
        gtk_label_set_text(app->all_pages_output, "No pages in vault yet.");
        brulion_view_append_empty_row(app->all_pages_list, "Create a note to get started.");
    } else {
        char *msg = g_strdup_printf("%zu page(s) in vault — click a row to open.", count);
        gtk_label_set_text(app->all_pages_output, msg);
        g_free(msg);
    }
    brulion_json_free(root);
    brulion_rpc_result_free(&res);
    brulion_shell_update_host_banner(app);
}

static void refresh_tags_view(BrulionAppState *app) {
    if (!app->ctrl.session_open) {
        return;
    }
    brulion_view_clear_list(app->tags_list);
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "tags.list", "{}", &res);
    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(app->tags_output, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        return;
    }
    BrulionJsonValue *root = brulion_json_parse(res.json);
    size_t count = 0u;
    if (root != NULL && root->kind == BRULION_JSON_ARRAY) {
        for (size_t i = 0u; i < root->u.arr.len; ++i) {
            const BrulionJsonValue *t = root->u.arr.items[i];
            const char *tag = brulion_json_as_string(brulion_json_get(t, "tag"), NULL);
            uint64_t pcnt = brulion_json_as_u64(brulion_json_get(t, "page_count"), 0u);
            const BrulionJsonValue *pids = brulion_json_get(t, "page_ids");
            if (tag == NULL || tag[0] == '\0') {
                continue;
            }
            count++;
            GString *pages_str = g_string_new(NULL);
            const char *first_pid = NULL;
            if (pids != NULL && pids->kind == BRULION_JSON_ARRAY) {
                for (size_t j = 0u; j < pids->u.arr.len; ++j) {
                    const char *pid = brulion_json_as_string(pids->u.arr.items[j], NULL);
                    if (pid == NULL || pid[0] == '\0') {
                        continue;
                    }
                    if (first_pid == NULL) {
                        first_pid = pid;
                    }
                    if (j > 0u) {
                        g_string_append(pages_str, ", ");
                    }
                    g_string_append(pages_str, pid);
                }
            }
            char *title = (tag[0] == '#') ? g_strdup(tag) : g_strdup_printf("#%s", tag);
            char *badge = g_strdup_printf("%" PRIu64 " page(s)", pcnt);
            GtkWidget *row_w = brulion_view_make_item_row(title, pages_str->str, badge);
            g_free(title);
            g_free(badge);
            g_string_free(pages_str, TRUE);

            GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
            gtk_list_box_row_set_child(row, row_w);
            if (first_pid != NULL) {
                g_object_set_data_full(G_OBJECT(row), "brulion-page-id", g_strdup(first_pid), g_free);
            } else {
                gtk_list_box_row_set_activatable(row, FALSE);
            }
            gtk_list_box_append(app->tags_list, GTK_WIDGET(row));
        }
    }
    if (count == 0u) {
        gtk_label_set_text(app->tags_output, "No tags found in vault.");
        brulion_view_append_empty_row(app->tags_list, "Add #tags to notes to organize them.");
    } else {
        char *msg = g_strdup_printf("%zu tag(s) — click a tag to open its first note.", count);
        gtk_label_set_text(app->tags_output, msg);
        g_free(msg);
    }
    brulion_json_free(root);
    brulion_rpc_result_free(&res);
    brulion_shell_update_host_banner(app);
}

static void refresh_graph_view(BrulionAppState *app) {
    if (!app->ctrl.session_open) {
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

    brulion_view_clear_list(app->graph_list);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "graph.data", "{}", &res);
    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(app->graph_output, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        if (app->graph_area != NULL) {
            gtk_widget_queue_draw(GTK_WIDGET(app->graph_area));
        }
        return;
    }

    BrulionJsonValue *root = brulion_json_parse(res.json);
    const BrulionJsonValue *nodes = brulion_json_get(root, "nodes");
    const BrulionJsonValue *edges = brulion_json_get(root, "edges");

    if (nodes != NULL && nodes->kind == BRULION_JSON_ARRAY && nodes->u.arr.len > 0u) {
        app->graph_nodes = (BrulionGraphNode *)calloc(nodes->u.arr.len, sizeof(BrulionGraphNode));
        if (app->graph_nodes != NULL) {
            for (size_t i = 0u; i < nodes->u.arr.len; ++i) {
                const BrulionJsonValue *nv = nodes->u.arr.items[i];
                const char *id = brulion_json_as_string(brulion_json_get(nv, "id"), NULL);
                if (id == NULL || id[0] == '\0') {
                    continue;
                }
                const char *title = brulion_json_as_string(brulion_json_get(nv, "title"), id);
                uint64_t deg = brulion_json_as_u64(brulion_json_get(nv, "degree"), 0u);
                BrulionGraphNode *dst = &app->graph_nodes[app->graph_node_count++];
                dst->id = g_strdup(id);
                dst->title = g_strdup(title);
                dst->degree = deg;

                char *badge = g_strdup_printf("deg %" PRIu64, deg);
                GtkWidget *row_w = brulion_view_make_item_row(title, id, badge);
                g_free(badge);
                GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
                gtk_list_box_row_set_child(row, row_w);
                g_object_set_data_full(G_OBJECT(row), "brulion-page-id", g_strdup(id), g_free);
                gtk_list_box_append(app->graph_list, GTK_WIDGET(row));
            }
        }
    }
    if (edges != NULL && edges->kind == BRULION_JSON_ARRAY && edges->u.arr.len > 0u) {
        app->graph_edges = (BrulionGraphEdge *)calloc(edges->u.arr.len, sizeof(BrulionGraphEdge));
        if (app->graph_edges != NULL) {
            for (size_t i = 0u; i < edges->u.arr.len; ++i) {
                const BrulionJsonValue *ev = edges->u.arr.items[i];
                const char *src = brulion_json_as_string(brulion_json_get(ev, "source"), NULL);
                const char *tgt = brulion_json_as_string(brulion_json_get(ev, "target"), NULL);
                if (src == NULL || tgt == NULL) {
                    continue;
                }
                BrulionGraphEdge *dst = &app->graph_edges[app->graph_edge_count++];
                dst->source = g_strdup(src);
                dst->target = g_strdup(tgt);
            }
        }
    }

    if (app->graph_node_count == 0u) {
        gtk_label_set_text(app->graph_output, "0 node(s), 0 edge(s) — graph is empty.");
        brulion_view_append_empty_row(app->graph_list, "Add notes and [[wikilinks]] to populate the graph.");
    } else {
        char *msg = g_strdup_printf(
            "%zu node(s), %zu edge(s) from live graph.data — click a node to open.",
            app->graph_node_count,
            app->graph_edge_count
        );
        gtk_label_set_text(app->graph_output, msg);
        g_free(msg);
    }

    brulion_json_free(root);
    brulion_rpc_result_free(&res);
    brulion_shell_update_host_banner(app);
    if (app->graph_area != NULL) {
        gtk_widget_queue_draw(GTK_WIDGET(app->graph_area));
    }
}

static void refresh_attachments_view(BrulionAppState *app, bool pdf_only) {
    if (!app->ctrl.session_open) {
        return;
    }
    GtkLabel *lbl = pdf_only ? app->pdf_output : app->attachments_output;
    GtkListBox *list = pdf_only ? app->pdf_list : app->attachments_list;
    brulion_view_clear_list(list);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "attachments.list", "{}", &res);
    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(lbl, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        return;
    }
    BrulionJsonValue *root = brulion_json_parse(res.json);
    size_t count = 0u;
    if (root != NULL && root->kind == BRULION_JSON_ARRAY) {
        for (size_t i = 0u; i < root->u.arr.len; ++i) {
            const BrulionJsonValue *a = root->u.arr.items[i];
            const char *ext = brulion_json_as_string(brulion_json_get(a, "extension"), "");
            if (pdf_only && g_ascii_strcasecmp(ext, "pdf") != 0) {
                continue;
            }
            const char *fname = brulion_json_as_string(brulion_json_get(a, "file_name"), "");
            const char *rel = brulion_json_as_string(brulion_json_get(a, "rel_path"), fname);
            uint64_t size = brulion_json_as_u64(brulion_json_get(a, "size_bytes"), 0u);
            const BrulionJsonValue *refs = brulion_json_get(a, "referenced_by");
            size_t ref_count = (refs != NULL && refs->kind == BRULION_JSON_ARRAY) ? refs->u.arr.len : 0u;
            count++;
            char *sz = brulion_view_format_bytes(size);
            char *sub = g_strdup_printf("%s · referenced by %zu note(s)", rel, ref_count);
            GtkWidget *row_w = brulion_view_make_item_row(fname[0] != '\0' ? fname : rel, sub, sz);
            g_free(sz);
            g_free(sub);
            GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
            gtk_list_box_row_set_activatable(row, FALSE);
            gtk_list_box_row_set_child(row, row_w);
            gtk_list_box_append(list, GTK_WIDGET(row));
        }
    }
    if (count == 0u) {
        gtk_label_set_text(lbl, pdf_only ? "No PDF files in vault." : "No attachments in vault.");
        brulion_view_append_empty_row(list, pdf_only ? "No PDF metadata available." : "Place files in attachments/ or assets/.");
    } else {
        char *msg = g_strdup_printf("%zu %s found.", count, pdf_only ? "PDF file(s)" : "attachment(s)");
        gtk_label_set_text(lbl, msg);
        g_free(msg);
    }
    brulion_json_free(root);
    brulion_rpc_result_free(&res);
    brulion_shell_update_host_banner(app);
}

static void refresh_bookmarks_view(BrulionAppState *app) {
    if (!app->ctrl.session_open) {
        return;
    }
    brulion_view_clear_list(app->web_viewer_list);
    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "bookmarks.list", "{}", &res);
    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char *err = brulion_view_extract_rpc_error(res.json);
        gtk_label_set_text(app->web_viewer_output, err);
        g_free(err);
        brulion_rpc_result_free(&res);
        return;
    }
    BrulionJsonValue *root = brulion_json_parse(res.json);
    size_t count = 0u;
    if (root != NULL && root->kind == BRULION_JSON_ARRAY) {
        for (size_t i = 0u; i < root->u.arr.len; ++i) {
            const char *bm = brulion_json_as_string(root->u.arr.items[i], NULL);
            if (bm == NULL || bm[0] == '\0') {
                continue;
            }
            count++;
            GtkWidget *row_w = brulion_view_make_item_row(bm, NULL, "bookmark");
            GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
            gtk_list_box_row_set_activatable(row, FALSE);
            gtk_list_box_row_set_child(row, row_w);
            gtk_list_box_append(app->web_viewer_list, GTK_WIDGET(row));
        }
    }
    if (count == 0u) {
        gtk_label_set_text(app->web_viewer_output, "No saved bookmarks yet.");
        brulion_view_append_empty_row(app->web_viewer_list, "No bookmarks stored.");
    } else {
        char *msg = g_strdup_printf("%zu saved bookmark(s).", count);
        gtk_label_set_text(app->web_viewer_output, msg);
        g_free(msg);
    }
    brulion_json_free(root);
    brulion_rpc_result_free(&res);
    brulion_shell_update_host_banner(app);
}

void brulion_views_build_knowledge(BrulionAppState *app) {
    /* 8. canvas */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "canvas", &box);
        app->canvas_area = GTK_DRAWING_AREA(gtk_drawing_area_new());
        gtk_widget_add_css_class(GTK_WIDGET(app->canvas_area), "brulion-canvas-surface");
        gtk_drawing_area_set_content_width(app->canvas_area, 520);
        gtk_drawing_area_set_content_height(app->canvas_area, 220);
        gtk_drawing_area_set_draw_func(app->canvas_area, draw_canvas_preview, app, NULL);
        brulion_shell_set_a11y(GTK_WIDGET(app->canvas_area), "Canvas board", "Cairo spatial canvas backed by canvas.list and canvas.read RPCs");
        gtk_box_append(GTK_BOX(box), GTK_WIDGET(app->canvas_area));
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading canvas boards…", &app->canvas_output));
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->canvas_list, "Canvas boards", "Lists .canvas files in vault"));
        g_signal_connect(app->canvas_list, "row-activated", G_CALLBACK(on_canvas_row_activated), app);
        gtk_stack_add_named(app->view_stack, scroll, "canvas");
    }

    /* 9. bases */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "bases", &box);
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading bases…", &app->bases_output));
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->bases_list, "Bases list", "Lists .base files in vault"));
        g_signal_connect(app->bases_list, "row-activated", G_CALLBACK(on_base_row_activated), app);
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Select a base to evaluate.", &app->bases_detail));
        gtk_stack_add_named(app->view_stack, scroll, "bases");
    }

    /* 10. allPages */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "allPages", &box);
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading pages…", &app->all_pages_output));
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->all_pages_list, "All pages list", "Click a row to open the note"));
        g_signal_connect(app->all_pages_list, "row-activated", G_CALLBACK(brulion_view_on_page_row_activated), app);
        gtk_stack_add_named(app->view_stack, scroll, "allPages");
    }

    /* 11. tags */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "tags", &box);
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading tags…", &app->tags_output));
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->tags_list, "Tags list", "Lists vault tags with page counts"));
        g_signal_connect(app->tags_list, "row-activated", G_CALLBACK(brulion_view_on_page_row_activated), app);
        gtk_stack_add_named(app->view_stack, scroll, "tags");
    }

    /* 12. graph */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "graph", &box);
        app->graph_area = GTK_DRAWING_AREA(gtk_drawing_area_new());
        gtk_widget_add_css_class(GTK_WIDGET(app->graph_area), "brulion-canvas-surface");
        gtk_drawing_area_set_content_width(app->graph_area, 520);
        gtk_drawing_area_set_content_height(app->graph_area, 260);
        gtk_drawing_area_set_draw_func(app->graph_area, draw_graph_preview, app, NULL);
        brulion_shell_set_a11y(GTK_WIDGET(app->graph_area), "Link graph canvas", "Cairo knowledge graph view backed by graph.data RPC");
        gtk_box_append(GTK_BOX(box), GTK_WIDGET(app->graph_area));
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading graph…", &app->graph_output));
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->graph_list, "Graph nodes", "Click a node to open its note"));
        g_signal_connect(app->graph_list, "row-activated", G_CALLBACK(brulion_view_on_page_row_activated), app);
        gtk_stack_add_named(app->view_stack, scroll, "graph");
    }

    /* 13. search */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "search", &box);
        app->main_search_entry = GTK_SEARCH_ENTRY(gtk_search_entry_new());
        gtk_editable_set_text(GTK_EDITABLE(app->main_search_entry), "");
        brulion_shell_configure_editable_ime(
            GTK_WIDGET(app->main_search_entry),
            GTK_INPUT_PURPOSE_FREE_FORM,
            GTK_INPUT_HINT_NONE
        );
        brulion_shell_set_a11y(GTK_WIDGET(app->main_search_entry), "Full-text vault search", "Runs live search.query RPC against Blood index");
        g_signal_connect(app->main_search_entry, "search-changed", G_CALLBACK(on_main_search_changed), app);
        gtk_box_append(GTK_BOX(box), GTK_WIDGET(app->main_search_entry));
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Type a query to search your vault.", &app->search_output));
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->search_results_list, "Search results", "Click a match to open the note"));
        brulion_shell_set_a11y_described_by(GTK_WIDGET(app->main_search_entry), GTK_WIDGET(app->search_output));
        brulion_shell_set_a11y_controls(GTK_WIDGET(app->main_search_entry), GTK_WIDGET(app->search_results_list));
        g_signal_connect(app->search_results_list, "row-activated", G_CALLBACK(brulion_view_on_page_row_activated), app);
        gtk_stack_add_named(app->view_stack, scroll, "search");
    }

    /* 14. attachments */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "attachments", &box);
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading attachments…", &app->attachments_output));
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->attachments_list, "Attachments list", "Lists vault attachments"));
        gtk_stack_add_named(app->view_stack, scroll, "attachments");
    }

    /* 15. pdf (honest fail-closed notice: no PDF rasterizer linked in pure GTK4 shell) */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "pdf", &box);
        gtk_box_append(
            GTK_BOX(box),
            brulion_view_make_banner(
                "PDF rendering requires host_pdf_codec_required (Poppler/PDFium adapter not attached). Listing PDF metadata honestly.",
                NULL
            )
        );
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading PDF metadata…", &app->pdf_output));
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->pdf_list, "PDF metadata list", "Lists PDF files in vault"));
        gtk_stack_add_named(app->view_stack, scroll, "pdf");
    }

    /* 16. webViewer (honest fail-closed notice: no WebKitGTK runtime linked here) */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "webViewer", &box);
        gtk_box_append(
            GTK_BOX(box),
            brulion_view_make_banner(
                "Embedded web browsing requires host_tls_required / WebView runtime adapter. Showing saved bookmarks locally.",
                NULL
            )
        );
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading bookmarks…", &app->web_viewer_output));
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->web_viewer_list, "Bookmarks list", "Lists saved bookmarks"));
        gtk_stack_add_named(app->view_stack, scroll, "webViewer");
    }
}

void brulion_views_refresh_knowledge_dest(BrulionAppState *app, const char *dest_id) {
    if (strcmp(dest_id, "canvas") == 0) {
        refresh_canvas_view(app);
    } else if (strcmp(dest_id, "bases") == 0) {
        refresh_bases_view(app);
    } else if (strcmp(dest_id, "allPages") == 0) {
        refresh_all_pages_view(app);
    } else if (strcmp(dest_id, "tags") == 0) {
        refresh_tags_view(app);
    } else if (strcmp(dest_id, "graph") == 0) {
        refresh_graph_view(app);
    } else if (strcmp(dest_id, "search") == 0) {
        if (app->main_search_entry != NULL) {
            const char *q = gtk_editable_get_text(GTK_EDITABLE(app->main_search_entry));
            if (q != NULL && q[0] != '\0') {
                on_main_search_changed(app->main_search_entry, app);
            }
        }
    } else if (strcmp(dest_id, "attachments") == 0) {
        refresh_attachments_view(app, false);
    } else if (strcmp(dest_id, "pdf") == 0) {
        refresh_attachments_view(app, true);
    } else if (strcmp(dest_id, "webViewer") == 0) {
        refresh_bookmarks_view(app);
    }
}

void brulion_views_retranslate_knowledge(BrulionAppState *app) {
    if (app == NULL) {
        return;
    }
    const char *loc = app->ctrl.locale;
    if (app->main_search_entry != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->main_search_entry),
            brulion_gtk_ui_text(loc, "Full-text vault search", "Wyszukiwanie pełnotekstowe w skarbcu", "Volltextsuche im Tresor"),
            brulion_gtk_ui_text(loc, "Search all notes in the vault", "Przeszukuje wszystkie notatki w skarbcu", "Durchsucht alle Notizen im Tresor")
        );
    }
    if (app->canvas_area != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->canvas_area),
            brulion_gtk_ui_text(loc, "Canvas board", "Tablica", "Leinwand"),
            brulion_gtk_ui_text(loc, "Spatial canvas board preview", "Podgląd tablicy przestrzennej", "Vorschau der räumlichen Leinwand")
        );
    }
    if (app->graph_area != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->graph_area),
            brulion_gtk_ui_text(loc, "Link graph canvas", "Graf powiązań", "Verknüpfungsgraph"),
            brulion_gtk_ui_text(loc, "Knowledge graph of note links", "Graf powiązań między notatkami", "Wissensgraph der Notizverknüpfungen")
        );
    }
}

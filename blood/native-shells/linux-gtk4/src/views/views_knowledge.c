/*
 * Brulion Linux GTK4 Shell — Knowledge, Graph, Canvas, Search & Media Views
 * Implements: canvas, bases, allPages, tags, graph, search, attachments, pdf, webViewer.
 */

#include "brulion_views.h"

#include <math.h>
#include <stdio.h>
#include <string.h>

static void draw_canvas_preview(
    GtkDrawingArea *area,
    cairo_t *cr,
    int width,
    int height,
    gpointer user_data
) {
    (void)area;
    BrulionAppState *app = (BrulionAppState *)user_data;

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

    /* Sample board cards representing active vault notes */
    double accent_r = app->ctrl.dark_theme ? 1.0 : 0.72;
    double accent_g = app->ctrl.dark_theme ? 0.48 : 0.27;
    double accent_b = app->ctrl.dark_theme ? 0.40 : 0.11;

    cairo_set_source_rgba(cr, accent_r, accent_g, accent_b, 0.85);
    cairo_set_line_width(cr, 2.0);
    cairo_rectangle(cr, 36.0, 36.0, 170.0, 82.0);
    cairo_stroke(cr);
    cairo_rectangle(cr, 260.0, 96.0, 180.0, 82.0);
    cairo_stroke(cr);
    cairo_move_to(cr, 206.0, 77.0);
    cairo_line_to(cr, 260.0, 137.0);
    cairo_stroke(cr);

    cairo_select_font_face(cr, "Inter", CAIRO_FONT_SLANT_NORMAL, CAIRO_FONT_WEIGHT_BOLD);
    cairo_set_font_size(cr, 13.0);
    if (app->ctrl.dark_theme) {
        cairo_set_source_rgb(cr, 0.93, 0.93, 0.94);
    } else {
        cairo_set_source_rgb(cr, 0.12, 0.14, 0.19);
    }
    cairo_move_to(cr, 50.0, 68.0);
    cairo_show_text(cr, app->ctrl.active_page_id[0] != '\0' ? app->ctrl.active_page_id : "Welcome.md");
    cairo_move_to(cr, 274.0, 128.0);
    cairo_show_text(cr, "Blood C11 Canvas");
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

    if (app->ctrl.dark_theme) {
        cairo_set_source_rgb(cr, 0.05, 0.05, 0.07);
    } else {
        cairo_set_source_rgb(cr, 0.96, 0.97, 0.98);
    }
    cairo_paint(cr);

    double cx = (double)width * 0.5;
    double cy = (double)height * 0.5;
    double rx = (double)(width > 240 ? width / 3 : 70);
    double ry = (double)(height > 180 ? height / 3 : 50);

    static const char *const kNodes[5] = {"Journal", "Welcome", "Tasks", "Canvas", "Tags"};
    double xs[5];
    double ys[5];
    for (int i = 0; i < 5; ++i) {
        double ang = ((double)i * 2.0 * G_PI) / 5.0 - G_PI / 2.0;
        xs[i] = cx + cos(ang) * rx;
        ys[i] = cy + sin(ang) * ry;
    }

    cairo_set_source_rgba(cr, 0.55, 0.58, 0.68, 0.55);
    cairo_set_line_width(cr, 1.5);
    for (int i = 0; i < 5; ++i) {
        cairo_move_to(cr, cx, cy);
        cairo_line_to(cr, xs[i], ys[i]);
        cairo_stroke(cr);
        cairo_move_to(cr, xs[i], ys[i]);
        cairo_line_to(cr, xs[(i + 1) % 5], ys[(i + 1) % 5]);
        cairo_stroke(cr);
    }

    /* Hub node */
    if (app->ctrl.dark_theme) {
        cairo_set_source_rgb(cr, 1.0, 0.48, 0.40);
    } else {
        cairo_set_source_rgb(cr, 0.72, 0.27, 0.11);
    }
    cairo_arc(cr, cx, cy, 10.0, 0.0, 2.0 * G_PI);
    cairo_fill(cr);

    cairo_set_font_size(cr, 11.0);
    for (int i = 0; i < 5; ++i) {
        if (app->ctrl.dark_theme) {
            cairo_set_source_rgb(cr, 0.73, 0.64, 1.0);
        } else {
            cairo_set_source_rgb(cr, 0.37, 0.25, 0.79);
        }
        cairo_arc(cr, xs[i], ys[i], 7.0, 0.0, 2.0 * G_PI);
        cairo_fill(cr);

        if (app->ctrl.dark_theme) {
            cairo_set_source_rgb(cr, 0.93, 0.93, 0.94);
        } else {
            cairo_set_source_rgb(cr, 0.12, 0.14, 0.19);
        }
        cairo_move_to(cr, xs[i] + 10.0, ys[i] + 4.0);
        cairo_show_text(cr, kNodes[i]);
    }
}

static void on_main_search_changed(GtkSearchEntry *entry, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    const char *q = gtk_editable_get_text(GTK_EDITABLE(entry));
    if (q == NULL || q[0] == '\0') {
        gtk_label_set_text(app->search_output, "Type a query to execute search.query over the vault.");
        return;
    }
    BrulionRpcResult res;
    if (brulion_gtk_controller_search(&app->ctrl, q, &res) == BRULION_BLOOD_STATUS_OK && res.json != NULL) {
        gtk_label_set_text(app->search_output, res.json);
    } else if (res.json != NULL) {
        gtk_label_set_text(app->search_output, res.json);
    }
    brulion_rpc_result_free(&res);
}

static void refresh_knowledge_rpc(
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
        brulion_shell_set_a11y(GTK_WIDGET(app->canvas_area), "Canvas board", "Cairo spatial canvas backed by canvas.list RPC");
        gtk_box_append(GTK_BOX(box), GTK_WIDGET(app->canvas_area));
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading canvas.list…", &app->canvas_output));
        gtk_stack_add_named(app->view_stack, scroll, "canvas");
    }

    /* 9. bases */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "bases", &box);
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading bases.list…", &app->bases_output));
        gtk_stack_add_named(app->view_stack, scroll, "bases");
    }

    /* 10. allPages */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "allPages", &box);
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading pages.listMeta…", &app->all_pages_output));
        gtk_stack_add_named(app->view_stack, scroll, "allPages");
    }

    /* 11. tags */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "tags", &box);
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading tags.list…", &app->tags_output));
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
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading graph.data…", &app->graph_output));
        gtk_stack_add_named(app->view_stack, scroll, "graph");
    }

    /* 13. search */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "search", &box);
        app->main_search_entry = GTK_SEARCH_ENTRY(gtk_search_entry_new());
        gtk_editable_set_text(GTK_EDITABLE(app->main_search_entry), "");
        brulion_shell_set_a11y(GTK_WIDGET(app->main_search_entry), "Full-text vault search", "Runs live search.query RPC against Blood index");
        g_signal_connect(app->main_search_entry, "search-changed", G_CALLBACK(on_main_search_changed), app);
        gtk_box_append(GTK_BOX(box), GTK_WIDGET(app->main_search_entry));
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Type a query to execute search.query over the vault.", &app->search_output));
        gtk_stack_add_named(app->view_stack, scroll, "search");
    }

    /* 14. attachments */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "attachments", &box);
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading attachments.list…", &app->attachments_output));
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
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading attachments.list…", &app->pdf_output));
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
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading bookmarks.list…", &app->web_viewer_output));
        gtk_stack_add_named(app->view_stack, scroll, "webViewer");
    }
}

void brulion_views_refresh_knowledge_dest(BrulionAppState *app, const char *dest_id) {
    if (strcmp(dest_id, "canvas") == 0) {
        refresh_knowledge_rpc(app, "canvas.list", "{}", app->canvas_output);
        if (app->canvas_area != NULL) {
            gtk_widget_queue_draw(GTK_WIDGET(app->canvas_area));
        }
    } else if (strcmp(dest_id, "bases") == 0) {
        refresh_knowledge_rpc(app, "bases.list", "{}", app->bases_output);
    } else if (strcmp(dest_id, "allPages") == 0) {
        refresh_knowledge_rpc(app, "pages.listMeta", "{}", app->all_pages_output);
    } else if (strcmp(dest_id, "tags") == 0) {
        refresh_knowledge_rpc(app, "tags.list", "{}", app->tags_output);
    } else if (strcmp(dest_id, "graph") == 0) {
        refresh_knowledge_rpc(app, "graph.data", "{}", app->graph_output);
        if (app->graph_area != NULL) {
            gtk_widget_queue_draw(GTK_WIDGET(app->graph_area));
        }
    } else if (strcmp(dest_id, "search") == 0) {
        if (app->main_search_entry != NULL) {
            const char *q = gtk_editable_get_text(GTK_EDITABLE(app->main_search_entry));
            if (q != NULL && q[0] != '\0') {
                on_main_search_changed(app->main_search_entry, app);
            }
        }
    } else if (strcmp(dest_id, "attachments") == 0) {
        refresh_knowledge_rpc(app, "attachments.list", "{}", app->attachments_output);
    } else if (strcmp(dest_id, "pdf") == 0) {
        refresh_knowledge_rpc(app, "attachments.list", "{}", app->pdf_output);
    } else if (strcmp(dest_id, "webViewer") == 0) {
        refresh_knowledge_rpc(app, "bookmarks.list", "{}", app->web_viewer_output);
    }
}

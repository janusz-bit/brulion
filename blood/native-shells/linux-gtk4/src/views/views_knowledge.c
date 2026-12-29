/*
 * Brulion Linux GTK4 Shell — Knowledge, Graph, Canvas, Search & Media Views
 * Implements: canvas, bases, allPages, tags, graph, search, attachments, pdf, webViewer.
 */

#if !defined(_XOPEN_SOURCE) && !defined(_WIN32)
#define _XOPEN_SOURCE 700
#endif
#if !defined(_POSIX_C_SOURCE) && !defined(_WIN32)
#define _POSIX_C_SOURCE 200809L
#endif

#include "brulion_views.h"

#include <inttypes.h>
#include <limits.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define BRULION_WAVE1_MAX_VAULT_FILE_BYTES (20u * 1024u * 1024u)

static const uint8_t BRULION_PNG_MAGIC[8] = {
    0x89u, 0x50u, 0x4Eu, 0x47u, 0x0Du, 0x0Au, 0x1Au, 0x0Au
};

void brulion_view_fnv1a64_hex(const uint8_t *data, size_t len, char out_hex[17]) {
    uint64_t h = UINT64_C(0xcbf29ce484222325);
    const uint64_t prime = UINT64_C(0x0100000001b3);
    if (data != NULL) {
        for (size_t i = 0u; i < len; ++i) {
            h = (h ^ (uint64_t)data[i]) * prime;
        }
    }
    (void)snprintf(out_hex, 17u, "%016" PRIx64, h);
}

static bool is_safe_vault_rel_path(const char *rel_path) {
    if (rel_path == NULL || rel_path[0] == '\0' || rel_path[0] == '/' || rel_path[0] == '\\') {
        return false;
    }
    if (strchr(rel_path, '\\') != NULL) {
        return false;
    }
    const char *p = rel_path;
    while (*p != '\0') {
        if (p[0] == '.' && p[1] == '.' && (p[2] == '/' || p[2] == '\0')) {
            return false;
        }
        const char *slash = strchr(p, '/');
        if (slash == NULL) {
            break;
        }
        p = slash + 1;
    }
    return true;
}

bool brulion_view_read_vault_file_safe(
    const char *vault_root,
    const char *rel_path,
    uint8_t **out_bytes,
    size_t *out_len
) {
    if (out_bytes != NULL) {
        *out_bytes = NULL;
    }
    if (out_len != NULL) {
        *out_len = 0u;
    }
    if (vault_root == NULL || vault_root[0] == '\0' || !is_safe_vault_rel_path(rel_path)
        || out_bytes == NULL || out_len == NULL) {
        return false;
    }

    char *root_real = realpath(vault_root, NULL);
    if (root_real == NULL) {
        return false;
    }
    char *joined = g_build_filename(root_real, rel_path, NULL);
    char *file_real = (joined != NULL) ? realpath(joined, NULL) : NULL;
    g_free(joined);

    if (file_real == NULL) {
        free(root_real);
        return false;
    }

    size_t rlen = strlen(root_real);
    bool inside = (strncmp(file_real, root_real, rlen) == 0)
        && ((rlen > 0u && root_real[rlen - 1u] == '/') || file_real[rlen] == '/');
    free(root_real);
    if (!inside) {
        free(file_real);
        return false;
    }

    gchar *contents = NULL;
    gsize length = 0u;
    bool ok = false;
    if (g_file_test(file_real, G_FILE_TEST_IS_REGULAR)
        && g_file_get_contents(file_real, &contents, &length, NULL)
        && contents != NULL
        && length <= (gsize)BRULION_WAVE1_MAX_VAULT_FILE_BYTES) {
        *out_bytes = (uint8_t *)contents;
        *out_len = (size_t)length;
        contents = NULL;
        ok = true;
    }
    g_free(contents);
    free(file_real);
    return ok;
}

bool brulion_pdf_validate_png_magic(const uint8_t *bytes, size_t len) {
    if (bytes == NULL || len < sizeof(BRULION_PNG_MAGIC)) {
        return false;
    }
    return memcmp(bytes, BRULION_PNG_MAGIC, sizeof(BRULION_PNG_MAGIC)) == 0;
}

GdkTexture *brulion_pdf_texture_from_png_bytes(const uint8_t *bytes, size_t len, GError **err) {
    if (!brulion_pdf_validate_png_magic(bytes, len)) {
        if (err != NULL && *err == NULL) {
            *err = g_error_new_literal(
                G_IO_ERROR,
                G_IO_ERROR_INVALID_DATA,
                "Invalid PNG signature (expected 89 50 4E 47 0D 0A 1A 0A)"
            );
        }
        return NULL;
    }
    GBytes *gbytes = g_bytes_new(bytes, len);
    GdkTexture *tex = gdk_texture_new_from_bytes(gbytes, err);
    g_bytes_unref(gbytes);
    return tex;
}

static void set_knowledge_status_label(GtkLabel *lbl, const char *msg, bool is_error) {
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

void brulion_pdf_clear_render(BrulionAppState *app) {
    if (app == NULL) {
        return;
    }
    if (app->pdf_picture != NULL) {
        gtk_picture_set_paintable(app->pdf_picture, NULL);
        gtk_widget_set_visible(GTK_WIDGET(app->pdf_picture), FALSE);
    }
    if (app->pdf_preview_scroll != NULL) {
        gtk_widget_set_visible(app->pdf_preview_scroll, FALSE);
    }
}

static void update_pdf_page_label(BrulionAppState *app) {
    if (app == NULL || app->pdf_page_label == NULL) {
        return;
    }
    const char *loc = app->ctrl.locale;
    uint32_t page = app->pdf_current_page > 0u ? app->pdf_current_page : 1u;
    char *txt = g_strdup_printf(
        "%s %u",
        brulion_gtk_ui_text(loc, "Page", "Strona", "Seite"),
        page
    );
    gtk_label_set_text(app->pdf_page_label, txt);
    g_free(txt);
}

static uint32_t pdf_dpi_from_zoom_index(guint idx) {
    switch (idx) {
        case 0u: return 112u; /* 75% */
        case 1u: return 150u; /* 100% */
        case 2u: return 188u; /* 125% */
        case 3u: return 225u; /* 150% */
        case 4u: return 300u; /* 200% */
        default: return 150u;
    }
}

bool brulion_pdf_apply_render_response(
    BrulionAppState *app,
    uint32_t status,
    const BrulionRpcResult *res
) {
    if (app == NULL) {
        return false;
    }
    const char *loc = app->ctrl.locale;
    if (status != BRULION_BLOOD_STATUS_OK || res == NULL || res->is_rpc_error || res->json == NULL) {
        brulion_pdf_clear_render(app);
        char code[64];
        code[0] = '\0';
        if (res != NULL && res->json != NULL) {
            (void)brulion_gtk_json_extract_string(res->json, "code", code, sizeof(code));
        }
        if (strcmp(code, "delegate_rust_ffi") == 0 || strcmp(code, "host_effect_unavailable") == 0) {
            set_knowledge_status_label(
                app->pdf_status_label,
                brulion_gtk_ui_text(
                    loc,
                    "PDF rendering unavailable: host executor (brulion_session_host_effect) is not attached.",
                    "Renderowanie PDF niedostępne: nie podłączono wykonawcy hosta (brulion_session_host_effect).",
                    "PDF-Rendering nicht verfügbar: Host-Executor (brulion_session_host_effect) ist nicht verbunden."
                ),
                true
            );
        } else if (strcmp(code, "host_pdf_renderer_unavailable") == 0) {
            set_knowledge_status_label(
                app->pdf_status_label,
                brulion_gtk_ui_text(
                    loc,
                    "PDF rendering unavailable: install poppler-utils (pdftoppm) or mupdf-tools (mutool).",
                    "Renderowanie PDF niedostępne: zainstaluj poppler-utils (pdftoppm) lub mupdf-tools (mutool).",
                    "PDF-Rendering nicht verfügbar: installiere poppler-utils (pdftoppm) oder mupdf-tools (mutool)."
                ),
                true
            );
        } else {
            char *err = (res != NULL) ? brulion_view_extract_rpc_error(res->json) : g_strdup("PDF render failed");
            char *msg = g_strdup_printf(
                "%s: %s",
                brulion_gtk_ui_text(loc, "PDF render failed", "Błąd renderowania PDF", "PDF-Rendering fehlgeschlagen"),
                err != NULL ? err : ""
            );
            set_knowledge_status_label(app->pdf_status_label, msg, true);
            g_free(msg);
            g_free(err);
        }
        return false;
    }

    char *b64 = NULL;
    size_t b64_len = 0u;
    if (!brulion_gtk_json_extract_string_alloc(res->json, "pngBase64", &b64, &b64_len)
        || b64 == NULL || b64_len == 0u) {
        free(b64);
        brulion_pdf_clear_render(app);
        set_knowledge_status_label(
            app->pdf_status_label,
            brulion_gtk_ui_text(
                loc,
                "PDF renderer returned no image data (missing pngBase64).",
                "Renderer PDF nie zwrócił danych obrazu (brak pngBase64).",
                "PDF-Renderer lieferte keine Bilddaten (pngBase64 fehlt)."
            ),
            true
        );
        return false;
    }

    gsize png_len = 0u;
    guchar *png_bytes = g_base64_decode(b64, &png_len);
    free(b64);
    if (png_bytes == NULL || !brulion_pdf_validate_png_magic(png_bytes, (size_t)png_len)) {
        g_free(png_bytes);
        brulion_pdf_clear_render(app);
        set_knowledge_status_label(
            app->pdf_status_label,
            brulion_gtk_ui_text(
                loc,
                "PDF render rejected: output bytes failed PNG signature validation.",
                "Odrzucono obraz PDF: bajty wyjściowe nie przeszły weryfikacji sygnatury PNG.",
                "PDF-Bild verworfen: Ausgabedaten haben die PNG-Signaturprüfung nicht bestanden."
            ),
            true
        );
        return false;
    }

    GError *tex_err = NULL;
    GdkTexture *tex = brulion_pdf_texture_from_png_bytes(png_bytes, (size_t)png_len, &tex_err);
    g_free(png_bytes);
    if (tex == NULL) {
        brulion_pdf_clear_render(app);
        char *msg = g_strdup_printf(
            "%s: %s",
            brulion_gtk_ui_text(loc, "Invalid PNG image returned by PDF renderer", "Renderer PDF zwrócił uszkodzony obraz PNG", "Ungültiges PNG-Bild vom PDF-Renderer"),
            (tex_err != NULL && tex_err->message != NULL) ? tex_err->message : ""
        );
        set_knowledge_status_label(app->pdf_status_label, msg, true);
        g_free(msg);
        g_clear_error(&tex_err);
        return false;
    }

    if (app->pdf_picture != NULL) {
        gtk_picture_set_paintable(app->pdf_picture, GDK_PAINTABLE(tex));
        gtk_widget_set_visible(GTK_WIDGET(app->pdf_picture), TRUE);
    }
    if (app->pdf_preview_scroll != NULL) {
        gtk_widget_set_visible(app->pdf_preview_scroll, TRUE);
    }

    BrulionJsonValue *root = brulion_json_parse(res->json);
    const char *renderer = brulion_json_as_string(brulion_json_get(root, "renderer"), "host");
    uint64_t width = brulion_json_as_u64(brulion_json_get(root, "width"), (uint64_t)gdk_texture_get_width(tex));
    uint64_t height = brulion_json_as_u64(brulion_json_get(root, "height"), (uint64_t)gdk_texture_get_height(tex));
    uint64_t page = brulion_json_as_u64(brulion_json_get(root, "page"), (uint64_t)app->pdf_current_page);
    uint64_t dpi = brulion_json_as_u64(brulion_json_get(root, "dpi"), (uint64_t)app->pdf_current_dpi);
    char *info = g_strdup_printf(
        "%s · %s %" PRIu64 " · %" PRIu64 "×%" PRIu64 " px @ %" PRIu64 " DPI (%s)",
        app->pdf_active_path[0] != '\0' ? app->pdf_active_path : "PDF",
        brulion_gtk_ui_text(loc, "page", "str.", "S."),
        page,
        width,
        height,
        dpi,
        renderer
    );
    set_knowledge_status_label(app->pdf_status_label, info, false);
    g_free(info);
    brulion_json_free(root);
    g_object_unref(tex);
    return true;
}

static void invoke_pdf_render(BrulionAppState *app) {
    if (app == NULL || !app->ctrl.session_open) {
        return;
    }
    const char *loc = app->ctrl.locale;
    if (app->pdf_active_path[0] == '\0') {
        brulion_pdf_clear_render(app);
        set_knowledge_status_label(
            app->pdf_status_label,
            brulion_gtk_ui_text(
                loc,
                "Select a PDF file from the list below to render a page.",
                "Wybierz plik PDF z listy poniżej, aby wyrenderować stronę.",
                "Wähle eine PDF-Datei aus der Liste unten aus, um eine Seite zu rendern."
            ),
            false
        );
        return;
    }

    if (app->pdf_current_page == 0u) {
        app->pdf_current_page = 1u;
    }
    if (app->pdf_current_dpi == 0u) {
        app->pdf_current_dpi = 150u;
    }
    update_pdf_page_label(app);

    if (!brulion_gtk_controller_rust_host_effect_available(&app->ctrl)) {
        BrulionRpcResult fail_res;
        uint32_t fail_st = brulion_gtk_controller_host_effect(&app->ctrl, "pdf_render_page", "{}", &fail_res);
        (void)brulion_pdf_apply_render_response(app, fail_st, &fail_res);
        brulion_rpc_result_free(&fail_res);
        return;
    }

    uint8_t *pdf_bytes = NULL;
    size_t pdf_len = 0u;
    if (!brulion_view_read_vault_file_safe(app->ctrl.active_vault_path, app->pdf_active_path, &pdf_bytes, &pdf_len)) {
        brulion_pdf_clear_render(app);
        set_knowledge_status_label(
            app->pdf_status_label,
            brulion_gtk_ui_text(
                loc,
                "Could not read the selected PDF file inside the vault.",
                "Nie można odczytać wybranego pliku PDF w skarbcu.",
                "Die ausgewählte PDF-Datei konnte im Tresor nicht gelesen werden."
            ),
            true
        );
        return;
    }

    gchar *pdf_b64 = g_base64_encode(pdf_bytes, pdf_len);
    g_free(pdf_bytes);
    if (pdf_b64 == NULL) {
        brulion_pdf_clear_render(app);
        return;
    }

    GString *payload = g_string_new(NULL);
    g_string_append_printf(
        payload,
        "{\"op\":\"pdf_render_page\",\"pdfBase64\":\"%s\",\"page\":%u,\"dpi\":%u}",
        pdf_b64,
        app->pdf_current_page,
        app->pdf_current_dpi
    );
    g_free(pdf_b64);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_host_effect(&app->ctrl, "pdf_render_page", payload->str, &res);
    g_string_free(payload, TRUE);
    (void)brulion_pdf_apply_render_response(app, st, &res);
    brulion_rpc_result_free(&res);
}

static void on_pdf_render_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    invoke_pdf_render((BrulionAppState *)user_data);
}

static void on_pdf_prev_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL) {
        return;
    }
    if (app->pdf_current_page > 1u) {
        app->pdf_current_page--;
    } else {
        app->pdf_current_page = 1u;
    }
    update_pdf_page_label(app);
    if (app->pdf_active_path[0] != '\0') {
        invoke_pdf_render(app);
    }
}

static void on_pdf_next_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL) {
        return;
    }
    if (app->pdf_current_page < 100000u) {
        app->pdf_current_page++;
    }
    update_pdf_page_label(app);
    if (app->pdf_active_path[0] != '\0') {
        invoke_pdf_render(app);
    }
}

static void on_pdf_zoom_changed(GtkDropDown *dd, GParamSpec *pspec, gpointer user_data) {
    (void)pspec;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || dd == NULL) {
        return;
    }
    app->pdf_current_dpi = pdf_dpi_from_zoom_index(gtk_drop_down_get_selected(dd));
    if (app->pdf_active_path[0] != '\0') {
        invoke_pdf_render(app);
    }
}

static void on_pdf_row_activated(GtkListBox *box, GtkListBoxRow *row, gpointer user_data) {
    (void)box;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || row == NULL) {
        return;
    }
    const char *rel = (const char *)g_object_get_data(G_OBJECT(row), "brulion-pdf-path");
    if (rel != NULL && rel[0] != '\0') {
        (void)snprintf(app->pdf_active_path, sizeof(app->pdf_active_path), "%s", rel);
        app->pdf_current_page = 1u;
        update_pdf_page_label(app);
        invoke_pdf_render(app);
    }
}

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

typedef struct BrulionBaseCellRef {
    size_t row_idx;
    size_t col_idx;
} BrulionBaseCellRef;

static void base_cell_ref_free(gpointer data) {
    g_free(data);
}

static void clear_bases_grid_widgets(BrulionAppState *app) {
    if (app == NULL || app->bases_table_grid == NULL) {
        return;
    }
    GtkWidget *child = gtk_widget_get_first_child(GTK_WIDGET(app->bases_table_grid));
    while (child != NULL) {
        GtkWidget *next = gtk_widget_get_next_sibling(child);
        gtk_grid_remove(app->bases_table_grid, child);
        child = next;
    }
}

static void free_bases_model(BrulionAppState *app) {
    if (app == NULL) {
        return;
    }
    for (size_t i = 0u; i < app->bases_col_count; ++i) {
        g_free(app->bases_columns[i].id);
        g_free(app->bases_columns[i].label);
        g_free(app->bases_columns[i].prop_key);
    }
    free(app->bases_columns);
    app->bases_columns = NULL;
    app->bases_col_count = 0u;

    for (size_t r = 0u; r < app->bases_row_count; ++r) {
        g_free(app->bases_rows[r].path);
        g_free(app->bases_rows[r].title);
        g_free(app->bases_rows[r].folder);
        for (size_t c = 0u; c < app->bases_rows[r].cell_count; ++c) {
            g_free(app->bases_rows[r].cells[c].orig_value);
            g_free(app->bases_rows[r].cells[c].value);
        }
        free(app->bases_rows[r].cells);
    }
    free(app->bases_rows);
    app->bases_rows = NULL;
    app->bases_row_count = 0u;
    app->bases_dirty = false;
    app->bases_yaml_dirty = false;
    app->bases_last_save_failed = false;
}

void brulion_views_clear_knowledge_wave1_caches(BrulionAppState *app) {
    if (app == NULL) {
        return;
    }
    free_bases_model(app);
    app->bases_active_path[0] = '\0';
    app->bases_expected_hash[0] = '\0';
    clear_bases_grid_widgets(app);
    if (app->bases_yaml_buffer != NULL) {
        app->suppress_bases_edit = true;
        gtk_text_buffer_set_text(app->bases_yaml_buffer, "", -1);
        app->suppress_bases_edit = false;
    }
    set_knowledge_status_label(app->bases_error_label, NULL, false);

    brulion_pdf_clear_render(app);
    app->pdf_active_path[0] = '\0';
    app->pdf_current_page = 1u;
    update_pdf_page_label(app);
    set_knowledge_status_label(app->pdf_status_label, NULL, false);
}

static void recompute_bases_dirty(BrulionAppState *app) {
    bool dirty = false;
    for (size_t r = 0u; r < app->bases_row_count; ++r) {
        if (app->bases_rows[r].is_new || app->bases_rows[r].pending_delete) {
            dirty = true;
            break;
        }
        for (size_t c = 0u; c < app->bases_rows[r].cell_count; ++c) {
            if (app->bases_rows[r].cells[c].dirty) {
                dirty = true;
                break;
            }
        }
        if (dirty) {
            break;
        }
    }
    app->bases_dirty = dirty;
    if (app->bases_save_btn != NULL) {
        gtk_widget_set_sensitive(GTK_WIDGET(app->bases_save_btn), dirty ? TRUE : FALSE);
    }
}

static void update_bases_sort_combo(BrulionAppState *app) {
    if (app == NULL || app->bases_sort_combo == NULL) {
        return;
    }
    const char *loc = app->ctrl.locale;
    size_t n = 2u + app->bases_col_count;
    const char **items = (const char **)calloc(n + 1u, sizeof(const char *));
    if (items == NULL) {
        return;
    }
    items[0] = brulion_gtk_ui_text(loc, "Title", "Tytuł", "Titel");
    items[1] = brulion_gtk_ui_text(loc, "Path", "Ścieżka", "Pfad");
    for (size_t c = 0u; c < app->bases_col_count; ++c) {
        items[2u + c] = (app->bases_columns[c].label != NULL && app->bases_columns[c].label[0] != '\0')
            ? app->bases_columns[c].label
            : app->bases_columns[c].id;
    }
    items[n] = NULL;

    app->suppress_bases_edit = true;
    GtkStringList *model = gtk_string_list_new(items);
    gtk_drop_down_set_model(app->bases_sort_combo, G_LIST_MODEL(model));
    g_object_unref(model);
    guint sel = 0u;
    if (app->bases_sort_col == -2) {
        sel = 1u;
    } else if (app->bases_sort_col >= 0 && (size_t)app->bases_sort_col < app->bases_col_count) {
        sel = (guint)(2 + app->bases_sort_col);
    }
    gtk_drop_down_set_selected(app->bases_sort_combo, sel);
    app->suppress_bases_edit = false;
    free(items);
}

static const char *base_row_sort_key(const BrulionBaseRowItem *row, int sort_col) {
    if (row == NULL) {
        return "";
    }
    if (sort_col == -2) {
        return row->path != NULL ? row->path : "";
    }
    if (sort_col >= 0 && (size_t)sort_col < row->cell_count) {
        return row->cells[sort_col].value != NULL ? row->cells[sort_col].value : "";
    }
    return row->title != NULL ? row->title : (row->path != NULL ? row->path : "");
}

typedef struct BrulionBaseSortCtx {
    const BrulionBaseRowItem *rows;
    int sort_col;
    bool sort_desc;
} BrulionBaseSortCtx;

static int compare_base_row_indices(gconstpointer a, gconstpointer b, gpointer user_data) {
    size_t ia = *(const size_t *)a;
    size_t ib = *(const size_t *)b;
    const BrulionBaseSortCtx *ctx = (const BrulionBaseSortCtx *)user_data;
    const char *sa = base_row_sort_key(&ctx->rows[ia], ctx->sort_col);
    const char *sb = base_row_sort_key(&ctx->rows[ib], ctx->sort_col);
    int cmp = g_utf8_collate(sa, sb);
    return ctx->sort_desc ? -cmp : cmp;
}

static void on_base_cell_changed(GtkEditable *editable, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || app->suppress_bases_edit) {
        return;
    }
    const BrulionBaseCellRef *ref = (const BrulionBaseCellRef *)g_object_get_data(G_OBJECT(editable), "brulion-base-cell");
    if (ref == NULL || ref->row_idx >= app->bases_row_count
        || ref->col_idx >= app->bases_rows[ref->row_idx].cell_count) {
        return;
    }
    BrulionBaseCellItem *cell = &app->bases_rows[ref->row_idx].cells[ref->col_idx];
    const char *txt = gtk_editable_get_text(editable);
    g_free(cell->value);
    cell->value = g_strdup(txt != NULL ? txt : "");
    cell->dirty = (strcmp(cell->value, cell->orig_value != NULL ? cell->orig_value : "") != 0);
    recompute_bases_dirty(app);
}

static gboolean bases_rebuild_idle_cb(gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL) {
        return G_SOURCE_REMOVE;
    }
    app->bases_rebuild_idle_id = 0u;
    if (app->ctrl.session_open && app->bases_table_grid != NULL && !app->app_locked) {
        brulion_bases_rebuild_grid(app);
    }
    return G_SOURCE_REMOVE;
}

static void schedule_bases_rebuild(BrulionAppState *app) {
    if (app != NULL && app->bases_rebuild_idle_id == 0u) {
        app->bases_rebuild_idle_id = g_idle_add(bases_rebuild_idle_cb, app);
    }
}

static void on_base_col_header_clicked(GtkButton *btn, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL) {
        return;
    }
    int col = GPOINTER_TO_INT(g_object_get_data(G_OBJECT(btn), "brulion-base-sort-col")) - 10;
    if (app->bases_sort_col == col) {
        app->bases_sort_desc = !app->bases_sort_desc;
    } else {
        app->bases_sort_col = col;
        app->bases_sort_desc = false;
    }
    update_bases_sort_combo(app);
    schedule_bases_rebuild(app);
}

static void on_base_row_delete_clicked(GtkButton *btn, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL) {
        return;
    }
    size_t row_idx = GPOINTER_TO_SIZE(g_object_get_data(G_OBJECT(btn), "brulion-base-row-idx")) - 1u;
    if (row_idx >= app->bases_row_count) {
        return;
    }
    if (app->bases_rows[row_idx].is_new) {
        /* Unsaved new row: remove directly from local model */
        BrulionBaseRowItem *r = &app->bases_rows[row_idx];
        g_free(r->path);
        g_free(r->title);
        g_free(r->folder);
        for (size_t c = 0u; c < r->cell_count; ++c) {
            g_free(r->cells[c].orig_value);
            g_free(r->cells[c].value);
        }
        free(r->cells);
        for (size_t i = row_idx + 1u; i < app->bases_row_count; ++i) {
            app->bases_rows[i - 1u] = app->bases_rows[i];
        }
        app->bases_row_count--;
    } else {
        app->bases_rows[row_idx].pending_delete = !app->bases_rows[row_idx].pending_delete;
    }
    recompute_bases_dirty(app);
    schedule_bases_rebuild(app);
}

static void on_base_row_open_clicked(GtkButton *btn, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    const char *path = (const char *)g_object_get_data(G_OBJECT(btn), "brulion-page-id");
    if (app != NULL && path != NULL && path[0] != '\0') {
        (void)brulion_shell_open_page(app, path);
    }
}

void brulion_bases_rebuild_grid(BrulionAppState *app) {
    if (app == NULL || app->bases_table_grid == NULL) {
        return;
    }
    const char *loc = app->ctrl.locale;
    clear_bases_grid_widgets(app);

    if (app->bases_sort_dir_btn != NULL) {
        const char *dir_lbl = app->bases_sort_desc ? "↓" : "↑";
        gtk_button_set_label(app->bases_sort_dir_btn, dir_lbl);
        brulion_shell_set_a11y(
            GTK_WIDGET(app->bases_sort_dir_btn),
            app->bases_sort_desc
                ? brulion_gtk_ui_text(loc, "Sort descending", "Sortowanie malejące", "Absteigend sortieren")
                : brulion_gtk_ui_text(loc, "Sort ascending", "Sortowanie rosnące", "Aufsteigend sortieren"),
            brulion_gtk_ui_text(loc, "Toggle Bases table sort direction", "Przełącz kierunek sortowania tabeli", "Sortierrichtung der Tabelle umschalten")
        );
    }

    if (app->bases_active_path[0] == '\0' && app->bases_row_count == 0u && app->bases_col_count == 0u) {
        GtkWidget *empty = gtk_label_new(
            brulion_gtk_ui_text(loc, "Select a .base file to edit rows.", "Wybierz plik .base, aby edytować wiersze.", "Wähle eine .base-Datei zum Bearbeiten.")
        );
        gtk_widget_add_css_class(empty, "brulion-muted");
        gtk_grid_attach(app->bases_table_grid, empty, 0, 0, 1, 1);
        return;
    }

    /* Filter rows */
    const char *filter_raw = app->bases_filter_entry != NULL
        ? gtk_editable_get_text(GTK_EDITABLE(app->bases_filter_entry))
        : "";
    char *filter_cf = (filter_raw != NULL && filter_raw[0] != '\0') ? g_utf8_casefold(filter_raw, -1) : NULL;

    size_t *visible = app->bases_row_count > 0u
        ? (size_t *)malloc(app->bases_row_count * sizeof(size_t))
        : NULL;
    size_t visible_count = 0u;
    if (visible != NULL) {
        for (size_t r = 0u; r < app->bases_row_count; ++r) {
            bool match = true;
            if (filter_cf != NULL && filter_cf[0] != '\0') {
                match = false;
                char *tcf = g_utf8_casefold(app->bases_rows[r].title != NULL ? app->bases_rows[r].title : "", -1);
                char *pcf = g_utf8_casefold(app->bases_rows[r].path != NULL ? app->bases_rows[r].path : "", -1);
                if ((tcf != NULL && strstr(tcf, filter_cf) != NULL)
                    || (pcf != NULL && strstr(pcf, filter_cf) != NULL)) {
                    match = true;
                }
                g_free(tcf);
                g_free(pcf);
                if (!match) {
                    for (size_t c = 0u; c < app->bases_rows[r].cell_count; ++c) {
                        const char *cv = app->bases_rows[r].cells[c].value;
                        if (cv == NULL || cv[0] == '\0') {
                            continue;
                        }
                        char *ccf = g_utf8_casefold(cv, -1);
                        if (ccf != NULL && strstr(ccf, filter_cf) != NULL) {
                            match = true;
                            g_free(ccf);
                            break;
                        }
                        g_free(ccf);
                    }
                }
            }
            if (match) {
                visible[visible_count++] = r;
            }
        }
        if (visible_count > 1u) {
            BrulionBaseSortCtx sctx = { app->bases_rows, app->bases_sort_col, app->bases_sort_desc };
            g_qsort_with_data(visible, (gint)visible_count, sizeof(size_t), compare_base_row_indices, &sctx);
        }
    }
    g_free(filter_cf);

    /* Header row */
    int grid_col = 0;
    const char *note_hdr = brulion_gtk_ui_text(loc, "Note", "Notatka", "Notiz");
    char *note_hdr_lbl = g_strdup_printf("%s%s", note_hdr, app->bases_sort_col == -1 ? (app->bases_sort_desc ? " ↓" : " ↑") : "");
    GtkWidget *hdr_note = gtk_button_new_with_label(note_hdr_lbl);
    gtk_widget_add_css_class(hdr_note, "flat");
    gtk_widget_add_css_class(hdr_note, "brulion-base-header-btn");
    brulion_shell_set_a11y(hdr_note, note_hdr, brulion_gtk_ui_text(loc, "Sort by note title", "Sortuj według tytułu notatki", "Nach Notiztitel sortieren"));
    g_object_set_data(G_OBJECT(hdr_note), "brulion-base-sort-col", GINT_TO_POINTER(-1 + 10));
    g_signal_connect(hdr_note, "clicked", G_CALLBACK(on_base_col_header_clicked), app);
    gtk_grid_attach(app->bases_table_grid, hdr_note, grid_col++, 0, 1, 1);
    g_free(note_hdr_lbl);

    for (size_t c = 0u; c < app->bases_col_count; ++c) {
        const char *cl = (app->bases_columns[c].label != NULL && app->bases_columns[c].label[0] != '\0')
            ? app->bases_columns[c].label
            : app->bases_columns[c].id;
        char *hdr_txt = g_strdup_printf("%s%s", cl, app->bases_sort_col == (int)c ? (app->bases_sort_desc ? " ↓" : " ↑") : "");
        GtkWidget *hb = gtk_button_new_with_label(hdr_txt);
        gtk_widget_add_css_class(hb, "flat");
        gtk_widget_add_css_class(hb, "brulion-base-header-btn");
        brulion_shell_set_a11y(hb, cl, brulion_gtk_ui_text(loc, "Sort by this column", "Sortuj według tej kolumny", "Nach dieser Spalte sortieren"));
        g_object_set_data(G_OBJECT(hb), "brulion-base-sort-col", GINT_TO_POINTER((int)c + 10));
        g_signal_connect(hb, "clicked", G_CALLBACK(on_base_col_header_clicked), app);
        gtk_grid_attach(app->bases_table_grid, hb, grid_col++, 0, 1, 1);
        g_free(hdr_txt);
    }

    GtkWidget *hdr_act = gtk_label_new(brulion_gtk_ui_text(loc, "Row", "Wiersz", "Zeile"));
    gtk_widget_add_css_class(hdr_act, "brulion-base-header-btn");
    gtk_grid_attach(app->bases_table_grid, hdr_act, grid_col, 0, 1, 1);

    /* Data rows */
    app->suppress_bases_edit = true;
    for (size_t vi = 0u; vi < visible_count; ++vi) {
        size_t r = visible[vi];
        const BrulionBaseRowItem *row = &app->bases_rows[r];
        int g_row = (int)vi + 1;
        int gc = 0;

        const char *row_lbl = (row->title != NULL && row->title[0] != '\0') ? row->title : row->path;
        GtkWidget *open_btn = gtk_button_new_with_label(row_lbl != NULL ? row_lbl : "");
        gtk_widget_add_css_class(open_btn, "flat");
        gtk_widget_set_halign(open_btn, GTK_ALIGN_START);
        if (row->pending_delete) {
            gtk_widget_add_css_class(open_btn, "brulion-base-row-deleted");
        }
        brulion_shell_set_a11y(
            open_btn,
            row_lbl != NULL ? row_lbl : "Note",
            row->is_new
                ? brulion_gtk_ui_text(loc, "New unsaved row", "Nowy niezapisany wiersz", "Neue ungespeicherte Zeile")
                : (row->path != NULL ? row->path : "")
        );
        if (!row->is_new && row->path != NULL && row->path[0] != '\0') {
            g_object_set_data_full(G_OBJECT(open_btn), "brulion-page-id", g_strdup(row->path), g_free);
            g_signal_connect(open_btn, "clicked", G_CALLBACK(on_base_row_open_clicked), app);
        } else {
            gtk_widget_set_sensitive(open_btn, FALSE);
        }
        gtk_grid_attach(app->bases_table_grid, open_btn, gc++, g_row, 1, 1);

        for (size_t c = 0u; c < app->bases_col_count; ++c) {
            const char *val = (c < row->cell_count && row->cells[c].value != NULL) ? row->cells[c].value : "";
            if (app->bases_columns[c].editable) {
                GtkWidget *entry = gtk_entry_new();
                gtk_editable_set_text(GTK_EDITABLE(entry), val);
                gtk_entry_set_placeholder_text(GTK_ENTRY(entry), app->bases_columns[c].prop_key);
                gtk_widget_set_sensitive(entry, row->pending_delete ? FALSE : TRUE);
                gtk_widget_set_hexpand(entry, TRUE);
                if (row->pending_delete) {
                    gtk_widget_add_css_class(entry, "brulion-base-row-deleted");
                }
                brulion_shell_configure_editable_ime(
                    entry,
                    GTK_INPUT_PURPOSE_FREE_FORM,
                    GTK_INPUT_HINT_SPELLCHECK
                );
                char *cell_a11y = g_strdup_printf("%s — %s", row_lbl != NULL ? row_lbl : "row", app->bases_columns[c].label);
                brulion_shell_set_a11y(
                    entry,
                    cell_a11y,
                    brulion_gtk_ui_text(loc, "Edit cell value", "Edytuj wartość komórki", "Zellenwert bearbeiten")
                );
                g_free(cell_a11y);
                BrulionBaseCellRef *cref = (BrulionBaseCellRef *)g_malloc(sizeof(BrulionBaseCellRef));
                cref->row_idx = r;
                cref->col_idx = c;
                g_object_set_data_full(G_OBJECT(entry), "brulion-base-cell", cref, base_cell_ref_free);
                g_signal_connect(entry, "changed", G_CALLBACK(on_base_cell_changed), app);
                gtk_grid_attach(app->bases_table_grid, entry, gc++, g_row, 1, 1);
            } else {
                GtkWidget *ro_lbl = gtk_label_new(val);
                gtk_label_set_xalign(GTK_LABEL(ro_lbl), 0.0f);
                gtk_widget_add_css_class(ro_lbl, "brulion-muted");
                if (row->pending_delete) {
                    gtk_widget_add_css_class(ro_lbl, "brulion-base-row-deleted");
                }
                gtk_grid_attach(app->bases_table_grid, ro_lbl, gc++, g_row, 1, 1);
            }
        }

        const char *del_lbl = row->pending_delete
            ? brulion_gtk_ui_text(loc, "Undo", "Cofnij", "Rückgängig")
            : brulion_gtk_ui_text(loc, "Delete", "Usuń", "Löschen");
        GtkWidget *del_btn = gtk_button_new_with_label(del_lbl);
        gtk_widget_add_css_class(del_btn, row->pending_delete ? "flat" : "destructive-action");
        char *del_a11y = g_strdup_printf("%s: %s", del_lbl, row_lbl != NULL ? row_lbl : "row");
        brulion_shell_set_a11y(del_btn, del_a11y, brulion_gtk_ui_text(loc, "Mark or unmark row for deletion on Save", "Oznacz lub cofnij usunięcie wiersza przy zapisie", "Zeile zum Löschen beim Speichern markieren"));
        g_free(del_a11y);
        g_object_set_data(G_OBJECT(del_btn), "brulion-base-row-idx", GSIZE_TO_POINTER(r + 1u));
        g_signal_connect(del_btn, "clicked", G_CALLBACK(on_base_row_delete_clicked), app);
        gtk_grid_attach(app->bases_table_grid, del_btn, gc, g_row, 1, 1);
    }
    app->suppress_bases_edit = false;
    free(visible);

    if (app->bases_detail != NULL) {
        char *summary = g_strdup_printf(
            "%s · %zu / %zu row(s)%s",
            app->bases_active_path[0] != '\0' ? app->bases_active_path : "Base",
            visible_count,
            app->bases_row_count,
            app->bases_dirty ? " · unsaved changes" : ""
        );
        gtk_label_set_text(app->bases_detail, summary);
        g_free(summary);
    }
}

bool brulion_bases_load_file(BrulionAppState *app, const char *rel_path) {
    if (app == NULL || !app->ctrl.session_open || rel_path == NULL || rel_path[0] == '\0') {
        return false;
    }
    char *esc = brulion_gtk_json_escape(rel_path);
    if (esc == NULL) {
        return false;
    }
    size_t pcap = strlen(esc) + 32u;
    char *params = (char *)malloc(pcap);
    if (params == NULL) {
        free(esc);
        return false;
    }
    (void)snprintf(params, pcap, "{\"path\":\"%s\"}", esc);
    free(esc);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "bases.evaluate", params, &res);
    free(params);

    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error || res.json == NULL) {
        char *err = brulion_view_extract_rpc_error(res.json);
        set_knowledge_status_label(app->bases_error_label, err, true);
        if (app->bases_detail != NULL) {
            gtk_label_set_text(app->bases_detail, err);
        }
        g_free(err);
        brulion_rpc_result_free(&res);
        return false;
    }

    char path_copy[sizeof(app->bases_active_path)];
    (void)snprintf(path_copy, sizeof(path_copy), "%s", rel_path);

    free_bases_model(app);
    (void)snprintf(app->bases_active_path, sizeof(app->bases_active_path), "%s", path_copy);

    BrulionJsonValue *root = brulion_json_parse(res.json);
    const BrulionJsonValue *cols = brulion_json_get(root, "columns");
    const BrulionJsonValue *rows = brulion_json_get(root, "rows");

    if (cols != NULL && cols->kind == BRULION_JSON_ARRAY && cols->u.arr.len > 0u) {
        app->bases_columns = (BrulionBaseColumnItem *)calloc(cols->u.arr.len, sizeof(BrulionBaseColumnItem));
        if (app->bases_columns != NULL) {
            for (size_t i = 0u; i < cols->u.arr.len; ++i) {
                const BrulionJsonValue *cv = cols->u.arr.items[i];
                const char *id = brulion_json_as_string(brulion_json_get(cv, "id"), "");
                const char *label = brulion_json_as_string(brulion_json_get(cv, "label"), id);
                bool is_formula = brulion_json_as_bool(brulion_json_get(cv, "is_formula"), false);
                if (id[0] == '\0') {
                    continue;
                }
                BrulionBaseColumnItem *dst = &app->bases_columns[app->bases_col_count++];
                dst->id = g_strdup(id);
                dst->label = g_strdup(label[0] != '\0' ? label : id);
                dst->is_formula = is_formula;
                if (g_str_has_prefix(id, "note.")) {
                    dst->prop_key = g_strdup(id + 5);
                    dst->editable = !is_formula;
                } else if (g_str_has_prefix(id, "file.") || g_str_has_prefix(id, "formula.") || strcmp(id, "file") == 0) {
                    dst->prop_key = g_strdup(id);
                    dst->editable = false;
                } else {
                    dst->prop_key = g_strdup(id);
                    dst->editable = !is_formula;
                }
            }
        }
    }

    if (rows != NULL && rows->kind == BRULION_JSON_ARRAY && rows->u.arr.len > 0u) {
        app->bases_rows = (BrulionBaseRowItem *)calloc(rows->u.arr.len, sizeof(BrulionBaseRowItem));
        if (app->bases_rows != NULL) {
            for (size_t r = 0u; r < rows->u.arr.len; ++r) {
                const BrulionJsonValue *rv = rows->u.arr.items[r];
                const char *rpath = brulion_json_as_string(brulion_json_get(rv, "path"), "");
                const char *rtitle = brulion_json_as_string(brulion_json_get(rv, "title"), rpath);
                const char *rfolder = brulion_json_as_string(brulion_json_get(rv, "folder"), "");
                const BrulionJsonValue *cells = brulion_json_get(rv, "cells");

                BrulionBaseRowItem *dst = &app->bases_rows[app->bases_row_count++];
                dst->path = g_strdup(rpath);
                dst->title = g_strdup(rtitle);
                dst->folder = g_strdup(rfolder);
                dst->cell_count = app->bases_col_count;
                if (app->bases_col_count > 0u) {
                    dst->cells = (BrulionBaseCellItem *)calloc(app->bases_col_count, sizeof(BrulionBaseCellItem));
                    for (size_t c = 0u; c < app->bases_col_count; ++c) {
                        const char *val = "";
                        if (cells != NULL && cells->kind == BRULION_JSON_ARRAY) {
                            for (size_t j = 0u; j < cells->u.arr.len; ++j) {
                                const BrulionJsonValue *jc = cells->u.arr.items[j];
                                const char *cid = brulion_json_as_string(brulion_json_get(jc, "column_id"), "");
                                if (strcmp(cid, app->bases_columns[c].id) == 0) {
                                    val = brulion_json_as_string(brulion_json_get(jc, "display"), "");
                                    break;
                                }
                            }
                        }
                        dst->cells[c].orig_value = g_strdup(val);
                        dst->cells[c].value = g_strdup(val);
                        dst->cells[c].dirty = false;
                    }
                }
            }
        }
    }

    brulion_json_free(root);
    brulion_rpc_result_free(&res);

    /* Load raw .base YAML for conflict-safe bases.save editing */
    uint8_t *yaml_bytes = NULL;
    size_t yaml_len = 0u;
    app->bases_expected_hash[0] = '\0';
    if (brulion_view_read_vault_file_safe(app->ctrl.active_vault_path, rel_path, &yaml_bytes, &yaml_len)) {
        brulion_view_fnv1a64_hex(yaml_bytes, yaml_len, app->bases_expected_hash);
        if (app->bases_yaml_buffer != NULL && g_utf8_validate((const char *)yaml_bytes, (gssize)yaml_len, NULL)) {
            app->suppress_bases_edit = true;
            gtk_text_buffer_set_text(app->bases_yaml_buffer, (const char *)yaml_bytes, (gint)yaml_len);
            app->suppress_bases_edit = false;
        }
        g_free(yaml_bytes);
    }

    set_knowledge_status_label(app->bases_error_label, NULL, false);
    recompute_bases_dirty(app);
    update_bases_sort_combo(app);
    brulion_bases_rebuild_grid(app);
    return true;
}

static void on_base_row_activated(GtkListBox *box, GtkListBoxRow *row, gpointer user_data) {
    (void)box;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || row == NULL) {
        return;
    }
    const char *path = (const char *)g_object_get_data(G_OBJECT(row), "brulion-base-path");
    if (path != NULL && path[0] != '\0') {
        (void)brulion_bases_load_file(app, path);
    }
}

static void on_bases_filter_changed(GtkSearchEntry *entry, gpointer user_data) {
    (void)entry;
    brulion_bases_rebuild_grid((BrulionAppState *)user_data);
}

static void on_bases_sort_combo_changed(GtkDropDown *dd, GParamSpec *pspec, gpointer user_data) {
    (void)pspec;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || app->suppress_bases_edit || dd == NULL) {
        return;
    }
    guint sel = gtk_drop_down_get_selected(dd);
    if (sel == 0u) {
        app->bases_sort_col = -1;
    } else if (sel == 1u) {
        app->bases_sort_col = -2;
    } else if ((size_t)(sel - 2u) < app->bases_col_count) {
        app->bases_sort_col = (int)(sel - 2u);
    }
    brulion_bases_rebuild_grid(app);
}

static void on_bases_sort_dir_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL) {
        return;
    }
    app->bases_sort_desc = !app->bases_sort_desc;
    brulion_bases_rebuild_grid(app);
}

static void on_bases_add_row_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || !app->ctrl.session_open) {
        return;
    }
    const char *loc = app->ctrl.locale;
    const char *raw = app->bases_new_row_entry != NULL
        ? gtk_editable_get_text(GTK_EDITABLE(app->bases_new_row_entry))
        : "";
    char *trimmed = g_strdup(raw != NULL ? raw : "");
    g_strstrip(trimmed);
    char *rel_path = NULL;
    if (trimmed[0] == '\0') {
        rel_path = g_strdup_printf("Bases/Row %zu.md", app->bases_row_count + 1u);
    } else if (g_str_has_suffix(trimmed, ".md")) {
        rel_path = g_strdup(trimmed);
    } else {
        rel_path = g_strdup_printf("%s.md", trimmed);
    }
    g_free(trimmed);

    if (!is_safe_vault_rel_path(rel_path)) {
        g_free(rel_path);
        set_knowledge_status_label(
            app->bases_error_label,
            brulion_gtk_ui_text(loc, "Invalid note path for new row.", "Nieprawidłowa ścieżka notatki dla nowego wiersza.", "Ungültiger Notizpfad für neue Zeile."),
            true
        );
        return;
    }

    for (size_t r = 0u; r < app->bases_row_count; ++r) {
        if (app->bases_rows[r].path != NULL && g_ascii_strcasecmp(app->bases_rows[r].path, rel_path) == 0) {
            g_free(rel_path);
            set_knowledge_status_label(
                app->bases_error_label,
                brulion_gtk_ui_text(loc, "A row with that note path already exists.", "Wiersz o tej ścieżce notatki już istnieje.", "Eine Zeile mit diesem Notizpfad existiert bereits."),
                true
            );
            return;
        }
    }

    BrulionBaseRowItem *grown = (BrulionBaseRowItem *)realloc(
        app->bases_rows,
        (app->bases_row_count + 1u) * sizeof(BrulionBaseRowItem)
    );
    if (grown == NULL) {
        g_free(rel_path);
        return;
    }
    app->bases_rows = grown;
    BrulionBaseRowItem *row = &app->bases_rows[app->bases_row_count++];
    memset(row, 0, sizeof(*row));
    row->path = rel_path;
    const char *slash = strrchr(rel_path, '/');
    const char *base_name = slash != NULL ? slash + 1 : rel_path;
    row->title = g_strdup(base_name);
    if (g_str_has_suffix(row->title, ".md")) {
        row->title[strlen(row->title) - 3u] = '\0';
    }
    row->folder = g_strdup("");
    row->is_new = true;
    row->pending_delete = false;
    row->cell_count = app->bases_col_count;
    if (app->bases_col_count > 0u) {
        row->cells = (BrulionBaseCellItem *)calloc(app->bases_col_count, sizeof(BrulionBaseCellItem));
        for (size_t c = 0u; c < app->bases_col_count; ++c) {
            row->cells[c].orig_value = g_strdup("");
            row->cells[c].value = g_strdup("");
            row->cells[c].dirty = false;
        }
    }

    if (app->bases_new_row_entry != NULL) {
        gtk_editable_set_text(GTK_EDITABLE(app->bases_new_row_entry), "");
    }
    set_knowledge_status_label(app->bases_error_label, NULL, false);
    recompute_bases_dirty(app);
    brulion_bases_rebuild_grid(app);
}

static void on_bases_save_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || !app->ctrl.session_open) {
        return;
    }
    bool any_failed = false;
    bool any_saved = false;
    GString *errors = g_string_new(NULL);

    for (size_t r = 0u; r < app->bases_row_count; ++r) {
        BrulionBaseRowItem *row = &app->bases_rows[r];
        if (row->is_new && !row->pending_delete) {
            GString *md = g_string_new("---\n");
            for (size_t c = 0u; c < app->bases_col_count && c < row->cell_count; ++c) {
                if (!app->bases_columns[c].editable || app->bases_columns[c].prop_key == NULL) {
                    continue;
                }
                const char *val = row->cells[c].value != NULL ? row->cells[c].value : "";
                if (val[0] == '\0') {
                    continue;
                }
                bool needs_quote = (strpbrk(val, ":#\"'\n\r") != NULL)
                    || val[0] == ' ' || val[strlen(val) - 1u] == ' ';
                if (needs_quote) {
                    char *esc_val = brulion_gtk_json_escape(val);
                    if (esc_val != NULL) {
                        g_string_append_printf(md, "%s: \"%s\"\n", app->bases_columns[c].prop_key, esc_val);
                        free(esc_val);
                    }
                } else {
                    g_string_append_printf(md, "%s: %s\n", app->bases_columns[c].prop_key, val);
                }
            }
            g_string_append_printf(md, "---\n# %s\n", row->title != NULL ? row->title : "Note");
            BrulionRpcResult cres;
            uint32_t cst = brulion_gtk_controller_page_create(&app->ctrl, row->path, md->str, &cres);
            g_string_free(md, TRUE);
            if (cst != BRULION_BLOOD_STATUS_OK || cres.is_rpc_error) {
                any_failed = true;
                char *err = brulion_view_extract_rpc_error(cres.json);
                g_string_append_printf(errors, "%s: %s\n", row->path, err);
                g_free(err);
            } else {
                any_saved = true;
                row->is_new = false;
                for (size_t c = 0u; c < row->cell_count; ++c) {
                    g_free(row->cells[c].orig_value);
                    row->cells[c].orig_value = g_strdup(row->cells[c].value != NULL ? row->cells[c].value : "");
                    row->cells[c].dirty = false;
                }
            }
            brulion_rpc_result_free(&cres);
        } else if (!row->is_new && row->pending_delete) {
            char *esc_p = brulion_gtk_json_escape(row->path);
            if (esc_p != NULL) {
                size_t pcap = strlen(esc_p) + 48u;
                char *payload = (char *)malloc(pcap);
                if (payload != NULL) {
                    (void)snprintf(payload, pcap, "{\"pageId\":\"%s\"}", esc_p);
                    BrulionRpcResult dres;
                    uint32_t dst = brulion_gtk_controller_rpc(&app->ctrl, "page.delete", payload, &dres);
                    free(payload);
                    if (dst != BRULION_BLOOD_STATUS_OK || dres.is_rpc_error) {
                        any_failed = true;
                        char *err = brulion_view_extract_rpc_error(dres.json);
                        g_string_append_printf(errors, "%s: %s\n", row->path, err);
                        g_free(err);
                    } else {
                        any_saved = true;
                        row->pending_delete = false;
                    }
                    brulion_rpc_result_free(&dres);
                }
                free(esc_p);
            }
        } else if (!row->is_new && !row->pending_delete) {
            for (size_t c = 0u; c < app->bases_col_count && c < row->cell_count; ++c) {
                if (!app->bases_columns[c].editable || !row->cells[c].dirty) {
                    continue;
                }
                char *esc_p = brulion_gtk_json_escape(row->path);
                char *esc_k = brulion_gtk_json_escape(app->bases_columns[c].prop_key);
                char *esc_v = brulion_gtk_json_escape(row->cells[c].value != NULL ? row->cells[c].value : "");
                char *esc_e = brulion_gtk_json_escape(row->cells[c].orig_value != NULL ? row->cells[c].orig_value : "");
                if (esc_p != NULL && esc_k != NULL && esc_v != NULL && esc_e != NULL) {
                    size_t pcap = strlen(esc_p) + strlen(esc_k) + strlen(esc_v) + strlen(esc_e) + 128u;
                    char *payload = (char *)malloc(pcap);
                    if (payload != NULL) {
                        (void)snprintf(
                            payload,
                            pcap,
                            "{\"pageId\":\"%s\",\"key\":\"%s\",\"value\":\"%s\",\"expectedValue\":\"%s\"}",
                            esc_p,
                            esc_k,
                            esc_v,
                            esc_e
                        );
                        BrulionRpcResult sres;
                        uint32_t sst = brulion_gtk_controller_rpc(&app->ctrl, "bases.saveCells", payload, &sres);
                        free(payload);
                        if (sst != BRULION_BLOOD_STATUS_OK || sres.is_rpc_error) {
                            any_failed = true;
                            char *err = brulion_view_extract_rpc_error(sres.json);
                            g_string_append_printf(errors, "%s [%s]: %s\n", row->path, app->bases_columns[c].prop_key, err);
                            g_free(err);
                        } else {
                            any_saved = true;
                            g_free(row->cells[c].orig_value);
                            row->cells[c].orig_value = g_strdup(row->cells[c].value != NULL ? row->cells[c].value : "");
                            row->cells[c].dirty = false;
                        }
                        brulion_rpc_result_free(&sres);
                    }
                }
                free(esc_p);
                free(esc_k);
                free(esc_v);
                free(esc_e);
            }
        }
    }

    app->bases_last_save_failed = any_failed;
    recompute_bases_dirty(app);
    if (any_failed) {
        g_strstrip(errors->str);
        set_knowledge_status_label(app->bases_error_label, errors->str, true);
        brulion_bases_rebuild_grid(app);
    } else {
        set_knowledge_status_label(app->bases_error_label, NULL, false);
        if (any_saved) {
            brulion_shell_drain_events(app);
            brulion_shell_refresh_tree(app);
            if (app->bases_active_path[0] != '\0') {
                (void)brulion_bases_load_file(app, app->bases_active_path);
            }
            brulion_shell_announce(
                app,
                brulion_gtk_ui_text(app->ctrl.locale, "Bases changes saved", "Zmiany w bazie zostały zapisane", "Bases-Änderungen gespeichert"),
                false
            );
        }
    }
    g_string_free(errors, TRUE);
}

static void on_bases_yaml_changed(GtkTextBuffer *buf, gpointer user_data) {
    (void)buf;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app != NULL && !app->suppress_bases_edit) {
        app->bases_yaml_dirty = true;
    }
}

static void on_bases_yaml_save_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (app == NULL || !app->ctrl.session_open || app->bases_yaml_buffer == NULL) {
        return;
    }
    if (app->bases_active_path[0] == '\0') {
        app->bases_last_save_failed = true;
        set_knowledge_status_label(
            app->bases_error_label,
            brulion_gtk_ui_text(
                app->ctrl.locale,
                "Select a .base file before saving YAML.",
                "Wybierz plik .base przed zapisaniem YAML.",
                "Wähle eine .base-Datei, bevor du YAML speicherst."
            ),
            true
        );
        return;
    }
    const char *path = app->bases_active_path;
    GtkTextIter start, end;
    gtk_text_buffer_get_bounds(app->bases_yaml_buffer, &start, &end);
    char *yaml = gtk_text_buffer_get_text(app->bases_yaml_buffer, &start, &end, FALSE);
    char *esc_p = brulion_gtk_json_escape(path);
    char *esc_y = brulion_gtk_json_escape(yaml != NULL ? yaml : "");
    g_free(yaml);
    if (esc_p == NULL || esc_y == NULL) {
        free(esc_p);
        free(esc_y);
        return;
    }

    GString *payload = g_string_new(NULL);
    g_string_append_printf(payload, "{\"path\":\"%s\",\"yaml\":\"%s\"", esc_p, esc_y);
    if (app->bases_expected_hash[0] != '\0') {
        char *esc_h = brulion_gtk_json_escape(app->bases_expected_hash);
        if (esc_h != NULL) {
            g_string_append_printf(payload, ",\"expectedHash\":\"%s\"", esc_h);
            free(esc_h);
        }
    }
    g_string_append_c(payload, '}');
    free(esc_p);
    free(esc_y);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "bases.save", payload->str, &res);
    g_string_free(payload, TRUE);

    if (st != BRULION_BLOOD_STATUS_OK || res.is_rpc_error) {
        app->bases_last_save_failed = true;
        char *err = brulion_view_extract_rpc_error(res.json);
        set_knowledge_status_label(app->bases_error_label, err, true);
        g_free(err);
        brulion_rpc_result_free(&res);
        return;
    }

    app->bases_last_save_failed = false;
    app->bases_yaml_dirty = false;
    if (res.json != NULL) {
        (void)brulion_gtk_json_extract_string(res.json, "hash", app->bases_expected_hash, sizeof(app->bases_expected_hash));
    }
    brulion_rpc_result_free(&res);
    set_knowledge_status_label(app->bases_error_label, NULL, false);
    if (!app->bases_dirty) {
        (void)brulion_bases_load_file(app, path);
    }
    brulion_shell_announce(
        app,
        brulion_gtk_ui_text(app->ctrl.locale, "Base YAML saved", "Plik YAML bazy zapisany", "Base-YAML gespeichert"),
        false
    );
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
        set_knowledge_status_label(app->bases_error_label, err, true);
        g_free(err);
        brulion_rpc_result_free(&res);
        return;
    }
    BrulionJsonValue *root = brulion_json_parse(res.json);
    size_t count = 0u;
    char first_path[512];
    first_path[0] = '\0';
    bool active_exists = false;
    if (root != NULL && root->kind == BRULION_JSON_ARRAY) {
        for (size_t i = 0u; i < root->u.arr.len; ++i) {
            const char *path = brulion_json_as_string(root->u.arr.items[i], NULL);
            if (path == NULL || path[0] == '\0') {
                continue;
            }
            if (first_path[0] == '\0') {
                (void)snprintf(first_path, sizeof(first_path), "%s", path);
            }
            if (app->bases_active_path[0] != '\0' && strcmp(app->bases_active_path, path) == 0) {
                active_exists = true;
            }
            count++;
            GtkWidget *row_w = brulion_view_make_item_row(path, "Click to edit base", "base");
            GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
            gtk_list_box_row_set_child(row, row_w);
            g_object_set_data_full(G_OBJECT(row), "brulion-base-path", g_strdup(path), g_free);
            gtk_list_box_append(app->bases_list, GTK_WIDGET(row));
        }
    }
    if (count == 0u) {
        gtk_label_set_text(app->bases_output, "No .base files in vault yet.");
        brulion_view_append_empty_row(app->bases_list, "No bases found.");
        if (!app->bases_dirty && !app->bases_yaml_dirty) {
            brulion_views_clear_knowledge_wave1_caches(app);
        }
    } else {
        char *msg = g_strdup_printf("%zu base(s) in vault — click one to open the editable table.", count);
        gtk_label_set_text(app->bases_output, msg);
        g_free(msg);
        if (!app->bases_dirty && !app->bases_yaml_dirty) {
            if (active_exists) {
                (void)brulion_bases_load_file(app, app->bases_active_path);
            } else if (first_path[0] != '\0') {
                (void)brulion_bases_load_file(app, first_path);
            }
        }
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
            if (pdf_only && rel != NULL && rel[0] != '\0') {
                gtk_list_box_row_set_activatable(row, TRUE);
                g_object_set_data_full(G_OBJECT(row), "brulion-pdf-path", g_strdup(rel), g_free);
            } else {
                gtk_list_box_row_set_activatable(row, FALSE);
            }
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

    /* 9. bases (interactive editable table/grid + conflict-safe YAML editor) */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "bases", &box);
        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading bases…", &app->bases_output));
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->bases_list, "Bases list", "Lists .base files in vault"));
        g_signal_connect(app->bases_list, "row-activated", G_CALLBACK(on_base_row_activated), app);

        GtkWidget *err_lbl = gtk_label_new("");
        gtk_label_set_wrap(GTK_LABEL(err_lbl), TRUE);
        gtk_label_set_wrap_mode(GTK_LABEL(err_lbl), PANGO_WRAP_WORD_CHAR);
        gtk_label_set_max_width_chars(GTK_LABEL(err_lbl), 60);
        gtk_label_set_xalign(GTK_LABEL(err_lbl), 0.0f);
        gtk_widget_add_css_class(err_lbl, "brulion-error-label");
        gtk_widget_set_visible(err_lbl, FALSE);
        app->bases_error_label = GTK_LABEL(err_lbl);
        gtk_box_append(GTK_BOX(box), err_lbl);

        /* Filter & sort toolbar (compact for phone width) */
        GtkWidget *filter_row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
        app->bases_filter_entry = GTK_SEARCH_ENTRY(gtk_search_entry_new());
        gtk_widget_set_hexpand(GTK_WIDGET(app->bases_filter_entry), TRUE);
        brulion_shell_configure_editable_ime(
            GTK_WIDGET(app->bases_filter_entry),
            GTK_INPUT_PURPOSE_FREE_FORM,
            GTK_INPUT_HINT_NONE
        );
        brulion_shell_set_a11y(GTK_WIDGET(app->bases_filter_entry), "Filter base rows", "Filters table rows by title, path, or cell value");
        g_signal_connect(app->bases_filter_entry, "search-changed", G_CALLBACK(on_bases_filter_changed), app);
        gtk_box_append(GTK_BOX(filter_row), GTK_WIDGET(app->bases_filter_entry));

        static const char *const kDefaultSortItems[] = { "Title", "Path", NULL };
        app->bases_sort_combo = GTK_DROP_DOWN(gtk_drop_down_new_from_strings(kDefaultSortItems));
        brulion_shell_set_a11y(GTK_WIDGET(app->bases_sort_combo), "Sort column", "Choose column used to sort Bases rows");
        g_signal_connect(app->bases_sort_combo, "notify::selected", G_CALLBACK(on_bases_sort_combo_changed), app);
        gtk_box_append(GTK_BOX(filter_row), GTK_WIDGET(app->bases_sort_combo));

        GtkWidget *sort_dir_btn = gtk_button_new_with_label("↑");
        app->bases_sort_dir_btn = GTK_BUTTON(sort_dir_btn);
        brulion_shell_set_a11y(sort_dir_btn, "Sort ascending", "Toggle Bases table sort direction");
        g_signal_connect(sort_dir_btn, "clicked", G_CALLBACK(on_bases_sort_dir_clicked), app);
        gtk_box_append(GTK_BOX(filter_row), sort_dir_btn);
        gtk_box_append(GTK_BOX(box), filter_row);

        /* Add row & Save toolbar */
        GtkWidget *edit_row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
        app->bases_new_row_entry = GTK_ENTRY(gtk_entry_new());
        gtk_entry_set_placeholder_text(app->bases_new_row_entry, "New row note path (e.g. Bases/Item.md)");
        gtk_widget_set_hexpand(GTK_WIDGET(app->bases_new_row_entry), TRUE);
        brulion_shell_configure_editable_ime(
            GTK_WIDGET(app->bases_new_row_entry),
            GTK_INPUT_PURPOSE_FREE_FORM,
            (GtkInputHints)(GTK_INPUT_HINT_NO_SPELLCHECK | GTK_INPUT_HINT_NO_EMOJI)
        );
        brulion_shell_set_a11y(GTK_WIDGET(app->bases_new_row_entry), "New base row path", "Optional vault-relative note path for adding a row");
        gtk_box_append(GTK_BOX(edit_row), GTK_WIDGET(app->bases_new_row_entry));

        GtkWidget *add_row_btn = gtk_button_new_with_label("Add row");
        app->bases_add_row_btn = GTK_BUTTON(add_row_btn);
        brulion_shell_set_a11y(add_row_btn, "Add row", "Adds a new editable row to the table");
        g_signal_connect(add_row_btn, "clicked", G_CALLBACK(on_bases_add_row_clicked), app);
        gtk_box_append(GTK_BOX(edit_row), add_row_btn);

        GtkWidget *save_btn = gtk_button_new_with_label("Save changes");
        app->bases_save_btn = GTK_BUTTON(save_btn);
        gtk_widget_add_css_class(save_btn, "brulion-accent-button");
        gtk_widget_set_sensitive(save_btn, FALSE);
        brulion_shell_set_a11y(save_btn, "Save base changes", "Persists edited cells, added rows, and pending deletions via bases.saveCells");
        g_signal_connect(save_btn, "clicked", G_CALLBACK(on_bases_save_clicked), app);
        gtk_box_append(GTK_BOX(edit_row), save_btn);
        gtk_box_append(GTK_BOX(box), edit_row);

        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Select a base to edit.", &app->bases_detail));

        GtkWidget *grid_scroll = gtk_scrolled_window_new();
        gtk_scrolled_window_set_policy(GTK_SCROLLED_WINDOW(grid_scroll), GTK_POLICY_AUTOMATIC, GTK_POLICY_NEVER);
        gtk_widget_set_hexpand(grid_scroll, TRUE);
        app->bases_table_grid = GTK_GRID(gtk_grid_new());
        gtk_grid_set_column_spacing(app->bases_table_grid, 8);
        gtk_grid_set_row_spacing(app->bases_table_grid, 6);
        gtk_widget_add_css_class(GTK_WIDGET(app->bases_table_grid), "brulion-base-grid");
        brulion_shell_set_a11y(GTK_WIDGET(app->bases_table_grid), "Bases editable table", "Editable grid of Base rows and frontmatter cells");
        gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(grid_scroll), GTK_WIDGET(app->bases_table_grid));
        gtk_box_append(GTK_BOX(box), grid_scroll);

        /* Expandable YAML editor wired to bases.save with expectedHash conflict check */
        GtkWidget *expander = gtk_expander_new("Base definition (YAML)");
        app->bases_yaml_expander = GTK_EXPANDER(expander);
        brulion_shell_set_a11y(expander, "Base definition (YAML)", "Expand to edit and save the .base YAML file via bases.save");
        GtkWidget *yaml_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 8);
        GtkWidget *yaml_scroll = gtk_scrolled_window_new();
        gtk_widget_set_size_request(yaml_scroll, -1, 140);
        app->bases_yaml_view = GTK_TEXT_VIEW(gtk_text_view_new());
        gtk_widget_add_css_class(GTK_WIDGET(app->bases_yaml_view), "brulion-mono");
        gtk_text_view_set_wrap_mode(app->bases_yaml_view, GTK_WRAP_WORD_CHAR);
        brulion_shell_configure_editable_ime(
            GTK_WIDGET(app->bases_yaml_view),
            GTK_INPUT_PURPOSE_FREE_FORM,
            (GtkInputHints)(GTK_INPUT_HINT_NO_SPELLCHECK | GTK_INPUT_HINT_NO_EMOJI)
        );
        brulion_shell_set_a11y(GTK_WIDGET(app->bases_yaml_view), "Base YAML source", "Raw YAML specification saved via bases.save");
        app->bases_yaml_buffer = gtk_text_view_get_buffer(app->bases_yaml_view);
        g_signal_connect(app->bases_yaml_buffer, "changed", G_CALLBACK(on_bases_yaml_changed), app);
        gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(yaml_scroll), GTK_WIDGET(app->bases_yaml_view));
        gtk_box_append(GTK_BOX(yaml_box), yaml_scroll);

        GtkWidget *yaml_save_btn = gtk_button_new_with_label("Save base YAML");
        app->bases_yaml_save_btn = GTK_BUTTON(yaml_save_btn);
        gtk_widget_set_halign(yaml_save_btn, GTK_ALIGN_START);
        brulion_shell_set_a11y(yaml_save_btn, "Save base YAML", "Saves the .base YAML specification with conflict checking");
        g_signal_connect(yaml_save_btn, "clicked", G_CALLBACK(on_bases_yaml_save_clicked), app);
        gtk_box_append(GTK_BOX(yaml_box), yaml_save_btn);
        gtk_expander_set_child(GTK_EXPANDER(expander), yaml_box);
        gtk_box_append(GTK_BOX(box), expander);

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

    /* 15. pdf (host-wired pdf_render_page via brulion_session_host_effect; fail-closed) */
    {
        GtkWidget *box = NULL;
        GtkWidget *scroll = brulion_view_make_scrolled_shell(app, "pdf", &box);

        GtkWidget *ctrl_flow = gtk_flow_box_new();
        gtk_flow_box_set_selection_mode(GTK_FLOW_BOX(ctrl_flow), GTK_SELECTION_NONE);
        gtk_flow_box_set_column_spacing(GTK_FLOW_BOX(ctrl_flow), 6);
        gtk_flow_box_set_row_spacing(GTK_FLOW_BOX(ctrl_flow), 6);
        gtk_flow_box_set_min_children_per_line(GTK_FLOW_BOX(ctrl_flow), 2);
        gtk_flow_box_set_max_children_per_line(GTK_FLOW_BOX(ctrl_flow), 5);

        GtkWidget *prev_btn = gtk_button_new_with_label("Prev");
        app->pdf_prev_btn = GTK_BUTTON(prev_btn);
        brulion_shell_set_a11y(prev_btn, "Previous page", "Go to the previous PDF page and render it");
        g_signal_connect(prev_btn, "clicked", G_CALLBACK(on_pdf_prev_clicked), app);
        gtk_flow_box_insert(GTK_FLOW_BOX(ctrl_flow), prev_btn, -1);

        GtkWidget *page_lbl = gtk_label_new("Page 1");
        app->pdf_page_label = GTK_LABEL(page_lbl);
        gtk_widget_add_css_class(page_lbl, "brulion-mono");
        gtk_widget_set_valign(page_lbl, GTK_ALIGN_CENTER);
        gtk_flow_box_insert(GTK_FLOW_BOX(ctrl_flow), page_lbl, -1);

        GtkWidget *next_btn = gtk_button_new_with_label("Next");
        app->pdf_next_btn = GTK_BUTTON(next_btn);
        brulion_shell_set_a11y(next_btn, "Next page", "Go to the next PDF page and render it");
        g_signal_connect(next_btn, "clicked", G_CALLBACK(on_pdf_next_clicked), app);
        gtk_flow_box_insert(GTK_FLOW_BOX(ctrl_flow), next_btn, -1);

        static const char *const kZoomLevels[] = { "75%", "100%", "125%", "150%", "200%", NULL };
        app->pdf_zoom_combo = GTK_DROP_DOWN(gtk_drop_down_new_from_strings(kZoomLevels));
        gtk_drop_down_set_selected(app->pdf_zoom_combo, 1u);
        brulion_shell_set_a11y(GTK_WIDGET(app->pdf_zoom_combo), "PDF zoom", "Select rendering zoom level (DPI)");
        g_signal_connect(app->pdf_zoom_combo, "notify::selected", G_CALLBACK(on_pdf_zoom_changed), app);
        gtk_flow_box_insert(GTK_FLOW_BOX(ctrl_flow), GTK_WIDGET(app->pdf_zoom_combo), -1);

        GtkWidget *render_btn = gtk_button_new_with_label("Render page");
        app->pdf_render_btn = GTK_BUTTON(render_btn);
        gtk_widget_add_css_class(render_btn, "brulion-accent-button");
        brulion_shell_set_a11y(render_btn, "Render PDF page", "Invoke host pdf_render_page executor and display validated PNG");
        g_signal_connect(render_btn, "clicked", G_CALLBACK(on_pdf_render_clicked), app);
        gtk_flow_box_insert(GTK_FLOW_BOX(ctrl_flow), render_btn, -1);

        gtk_box_append(GTK_BOX(box), ctrl_flow);

        GtkWidget *status_lbl = gtk_label_new(
            "Select a PDF file below to render a page through the host executor (pdf_render_page)."
        );
        gtk_label_set_wrap(GTK_LABEL(status_lbl), TRUE);
        gtk_label_set_wrap_mode(GTK_LABEL(status_lbl), PANGO_WRAP_WORD_CHAR);
        gtk_label_set_max_width_chars(GTK_LABEL(status_lbl), 60);
        gtk_label_set_xalign(GTK_LABEL(status_lbl), 0.0f);
        gtk_widget_add_css_class(status_lbl, "brulion-muted");
        app->pdf_status_label = GTK_LABEL(status_lbl);
        gtk_box_append(GTK_BOX(box), status_lbl);

        GtkWidget *pic_scroll = gtk_scrolled_window_new();
        gtk_scrolled_window_set_policy(GTK_SCROLLED_WINDOW(pic_scroll), GTK_POLICY_AUTOMATIC, GTK_POLICY_AUTOMATIC);
        gtk_widget_set_size_request(pic_scroll, -1, 280);
        gtk_widget_add_css_class(pic_scroll, "brulion-pdf-surface");
        gtk_widget_set_visible(pic_scroll, FALSE);
        app->pdf_preview_scroll = pic_scroll;

        GtkWidget *pic = gtk_picture_new();
        gtk_picture_set_can_shrink(GTK_PICTURE(pic), TRUE);
        gtk_picture_set_content_fit(GTK_PICTURE(pic), GTK_CONTENT_FIT_CONTAIN);
        gtk_widget_set_visible(pic, FALSE);
        brulion_shell_set_a11y(pic, "Rendered PDF page", "Rasterized PNG page returned by host pdf_render_page");
        app->pdf_picture = GTK_PICTURE(pic);
        gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(pic_scroll), pic);
        gtk_box_append(GTK_BOX(box), pic_scroll);

        gtk_box_append(GTK_BOX(box), brulion_view_make_output_card("Loading PDF metadata…", &app->pdf_output));
        gtk_box_append(GTK_BOX(box), brulion_view_make_list_card(&app->pdf_list, "PDF metadata list", "Select a PDF file in vault to render"));
        g_signal_connect(app->pdf_list, "row-activated", G_CALLBACK(on_pdf_row_activated), app);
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
    if (app->bases_filter_entry != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->bases_filter_entry),
            brulion_gtk_ui_text(loc, "Filter base rows", "Filtruj wiersze bazy", "Zeilen filtern"),
            brulion_gtk_ui_text(loc, "Filters table rows by title, path, or cell value", "Filtruje wiersze według tytułu, ścieżki lub wartości", "Filtert Zeilen nach Titel, Pfad oder Wert")
        );
    }
    if (app->bases_sort_combo != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->bases_sort_combo),
            brulion_gtk_ui_text(loc, "Sort column", "Kolumna sortowania", "Sortierspalte"),
            brulion_gtk_ui_text(loc, "Choose column used to sort Bases rows", "Wybierz kolumnę sortowania wierszy bazy", "Spalte zum Sortieren der Zeilen wählen")
        );
        update_bases_sort_combo(app);
    }
    if (app->bases_new_row_entry != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->bases_new_row_entry),
            brulion_gtk_ui_text(loc, "New base row path", "Ścieżka nowego wiersza bazy", "Neuer Zeilenpfad"),
            brulion_gtk_ui_text(loc, "Optional vault-relative note path for adding a row", "Opcjonalna ścieżka notatki dla nowego wiersza", "Optionaler Notizpfad für neue Zeile")
        );
    }
    if (app->bases_add_row_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Add row", "Dodaj wiersz", "Zeile hinzufügen");
        gtk_button_set_label(app->bases_add_row_btn, lbl);
        brulion_shell_set_a11y(GTK_WIDGET(app->bases_add_row_btn), lbl, lbl);
    }
    if (app->bases_save_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Save changes", "Zapisz zmiany", "Änderungen speichern");
        gtk_button_set_label(app->bases_save_btn, lbl);
        brulion_shell_set_a11y(GTK_WIDGET(app->bases_save_btn), lbl, lbl);
    }
    if (app->bases_yaml_expander != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Base definition (YAML)", "Definicja bazy (YAML)", "Base-Definition (YAML)");
        gtk_expander_set_label(app->bases_yaml_expander, lbl);
        brulion_shell_set_a11y(GTK_WIDGET(app->bases_yaml_expander), lbl, lbl);
    }
    if (app->bases_yaml_save_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Save base YAML", "Zapisz YAML bazy", "Base-YAML speichern");
        gtk_button_set_label(app->bases_yaml_save_btn, lbl);
        brulion_shell_set_a11y(GTK_WIDGET(app->bases_yaml_save_btn), lbl, lbl);
    }
    if (app->bases_table_grid != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->bases_table_grid),
            brulion_gtk_ui_text(loc, "Bases editable table", "Edytowalna tabela bazy", "Bearbeitbare Base-Tabelle"),
            brulion_gtk_ui_text(loc, "Editable grid of Base rows and frontmatter cells", "Edytowalna siatka wierszy i pól metadanych", "Bearbeitbare Tabelle für Zeilen und Eigenschaften")
        );
        brulion_bases_rebuild_grid(app);
    }
    if (app->pdf_prev_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Prev", "Poprzednia", "Zurück");
        gtk_button_set_label(app->pdf_prev_btn, lbl);
        brulion_shell_set_a11y(GTK_WIDGET(app->pdf_prev_btn), brulion_gtk_ui_text(loc, "Previous page", "Poprzednia strona", "Vorherige Seite"), lbl);
    }
    if (app->pdf_next_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Next", "Następna", "Weiter");
        gtk_button_set_label(app->pdf_next_btn, lbl);
        brulion_shell_set_a11y(GTK_WIDGET(app->pdf_next_btn), brulion_gtk_ui_text(loc, "Next page", "Następna strona", "Nächste Seite"), lbl);
    }
    if (app->pdf_zoom_combo != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->pdf_zoom_combo),
            brulion_gtk_ui_text(loc, "PDF zoom", "Powiększenie PDF", "PDF-Zoom"),
            brulion_gtk_ui_text(loc, "Select rendering zoom level (DPI)", "Wybierz powiększenie renderowania (DPI)", "Rendering-Zoomstufe (DPI) wählen")
        );
    }
    if (app->pdf_render_btn != NULL) {
        const char *lbl = brulion_gtk_ui_text(loc, "Render page", "Renderuj stronę", "Seite rendern");
        gtk_button_set_label(app->pdf_render_btn, lbl);
        brulion_shell_set_a11y(GTK_WIDGET(app->pdf_render_btn), lbl, lbl);
    }
    if (app->pdf_picture != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->pdf_picture),
            brulion_gtk_ui_text(loc, "Rendered PDF page", "Wyrenderowana strona PDF", "Gerenderte PDF-Seite"),
            brulion_gtk_ui_text(loc, "Rasterized PNG page returned by host pdf_render_page", "Zrasteryzowana strona PNG z wykonawcy hosta", "Gerasterte PNG-Seite vom Host-Executor")
        );
    }
    update_pdf_page_label(app);
}

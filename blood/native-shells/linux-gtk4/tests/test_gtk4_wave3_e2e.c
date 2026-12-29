/*
 * Brulion Linux GTK4 — Wave 3 Interactive Views E2E & Unit Suite
 *
 * Covers:
 *   1. Interactive Canvas & Graph (pan, zoom, reset, hit-test/selection, note activation,
 *      Canvas node/edge CRUD backed by canvas.save with conflict & dirty-buffer guards,
 *      Polish UTF-8 disk persistence across session reopen)
 *   2. Declarative Extension ViewTree renderer (bounded depth<=16 / nodes<=512, link safety,
 *      GTK4 widget rendering for Blood ExtensionViewResult & declarative ViewTree JSON,
 *      extensions.runCommand dispatch, EN/PL/DE fail-closed errors, App Lock scrubbing)
 *   3. Code mode git-diff & host-wired PTY panel (structured unified diff with Nocny 2 /
 *      Papier 2 added/removed/hunk classes, Polish UTF-8, host_pty_required EN/PL/DE
 *      fail-closed errors, full App Lock scrubbing)
 *   4. Excalidraw-compatible vector DrawingBoard (select/move, rect, ellipse, line, arrow,
 *      freedraw, text with Polish UTF-8 ąćęłńóśźż, undo/redo, clear, .drawing.json v1 and
 *      Excalidraw v2 JSON disk round-trip + isDeleted tombstone exclusion)
 *   5. Orca / AT-SPI accessibility audit (0 unlabelled interactive widgets), EN/PL/DE
 *      localization, and desktop (1280x800) / phone (412x915) resize sanity under
 *      G_DEBUG=fatal-criticals
 */

#if !defined(_POSIX_C_SOURCE) && !defined(_WIN32)
#define _POSIX_C_SOURCE 200809L
#endif

#include "brulion_gtk_shell.h"
#include "views/brulion_views.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int g_rc = 0;

#define W3CHECK(cond, msg)                                                                   \
    do {                                                                                     \
        if (!(cond)) {                                                                       \
            fprintf(stderr, "WAVE3 E2E FAIL [%s:%d]: %s\n", __FILE__, __LINE__, (msg));      \
            g_rc = 1;                                                                        \
            goto done;                                                                       \
        }                                                                                    \
    } while (0)

static void pump_events(void) {
    GMainContext *ctx = g_main_context_default();
    for (int i = 0; i < 24 && g_main_context_pending(ctx); ++i) {
        (void)g_main_context_iteration(ctx, FALSE);
    }
}

static void remove_dir_recursive(const char *path) {
    if (path == NULL || path[0] == '\0') {
        return;
    }
    GDir *dir = g_dir_open(path, 0, NULL);
    if (dir != NULL) {
        const char *name = NULL;
        while ((name = g_dir_read_name(dir)) != NULL) {
            char *child = g_build_filename(path, name, NULL);
            if (g_file_test(child, G_FILE_TEST_IS_DIR) && !g_file_test(child, G_FILE_TEST_IS_SYMLINK)) {
                remove_dir_recursive(child);
            } else {
                (void)unlink(child);
            }
            g_free(child);
        }
        g_dir_close(dir);
    }
    (void)rmdir(path);
}

static bool widget_has_a11y_label(GtkWidget *w) {
    if (w == NULL || !GTK_IS_ACCESSIBLE(w)) {
        return false;
    }
    if (!gtk_test_accessible_has_property(GTK_ACCESSIBLE(w), GTK_ACCESSIBLE_PROPERTY_LABEL)) {
        return false;
    }
    char *empty_mismatch = gtk_test_accessible_check_property(
        GTK_ACCESSIBLE(w),
        GTK_ACCESSIBLE_PROPERTY_LABEL,
        ""
    );
    bool non_empty = (empty_mismatch != NULL);
    g_free(empty_mismatch);
    return non_empty;
}

static void audit_interactive_a11y(GtkWidget *root, const char *view_name, int *out_missing) {
    if (root == NULL) {
        return;
    }
    bool is_composite = GTK_IS_DROP_DOWN(root)
        || GTK_IS_SEARCH_ENTRY(root)
        || GTK_IS_PASSWORD_ENTRY(root)
        || GTK_IS_EXPANDER(root);
    bool is_interactive = GTK_IS_BUTTON(root)
        || GTK_IS_CHECK_BUTTON(root)
        || GTK_IS_TOGGLE_BUTTON(root)
        || GTK_IS_ENTRY(root)
        || GTK_IS_SEARCH_ENTRY(root)
        || GTK_IS_DROP_DOWN(root)
        || GTK_IS_TEXT_VIEW(root);

    if (is_interactive && !widget_has_a11y_label(root)) {
        fprintf(
            stderr,
            "WAVE3 A11Y MISSING LABEL in '%s': type=%s name=%s\n",
            view_name,
            G_OBJECT_TYPE_NAME(root),
            gtk_widget_get_name(root)
        );
        (*out_missing)++;
    }
    if (is_composite) {
        return;
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root);
         c != NULL;
         c = gtk_widget_get_next_sibling(c)) {
        audit_interactive_a11y(c, view_name, out_missing);
    }
}

static size_t count_children(GtkWidget *container) {
    if (container == NULL) {
        return 0u;
    }
    size_t n = 0u;
    for (GtkWidget *c = gtk_widget_get_first_child(container);
         c != NULL;
         c = gtk_widget_get_next_sibling(c)) {
        n++;
    }
    return n;
}

static GtkWidget *find_button_with_label(GtkWidget *root, const char *needle) {
    if (root == NULL || needle == NULL) {
        return NULL;
    }
    if (GTK_IS_BUTTON(root)) {
        const char *lbl = gtk_button_get_label(GTK_BUTTON(root));
        if (lbl != NULL && strstr(lbl, needle) != NULL) {
            return root;
        }
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root);
         c != NULL;
         c = gtk_widget_get_next_sibling(c)) {
        GtkWidget *hit = find_button_with_label(c, needle);
        if (hit != NULL) {
            return hit;
        }
    }
    return NULL;
}

static bool tree_has_css_class(GtkWidget *root, const char *css_class) {
    if (root == NULL || css_class == NULL) {
        return false;
    }
    if (gtk_widget_has_css_class(root, css_class)) {
        return true;
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root);
         c != NULL;
         c = gtk_widget_get_next_sibling(c)) {
        if (tree_has_css_class(c, css_class)) {
            return true;
        }
    }
    return false;
}

static char *read_disk_file(const char *path) {
    gchar *contents = NULL;
    gsize len = 0u;
    if (!g_file_get_contents(path, &contents, &len, NULL)) {
        return NULL;
    }
    return contents;
}

static int run_wave3_pure_model_tests(void) {
    /* 1. Viewport pan/zoom/clamp/reset + coordinate transforms */
    BrulionViewportState vp;
    brulion_viewport_init(&vp);
    W3CHECK(fabs(vp.zoom - 1.0) < 1e-6 && fabs(vp.pan_x) < 1e-6 && fabs(vp.pan_y) < 1e-6,
            "viewport_init default values failed");

    brulion_viewport_pan_by(&vp, 45.0, -30.0);
    brulion_viewport_zoom_by(&vp, 0.5);
    W3CHECK(fabs(vp.zoom - 1.5) < 1e-6 && fabs(vp.pan_x - 45.0) < 1e-6 && fabs(vp.pan_y + 30.0) < 1e-6,
            "viewport pan/zoom failed");

    double sx = 0.0, sy = 0.0, wx = 0.0, wy = 0.0;
    brulion_viewport_world_to_screen(&vp, 100.0, 200.0, &sx, &sy);
    brulion_viewport_screen_to_world(&vp, sx, sy, &wx, &wy);
    W3CHECK(fabs(wx - 100.0) < 1e-6 && fabs(wy - 200.0) < 1e-6,
            "viewport world/screen round-trip failed");

    brulion_viewport_set_zoom(&vp, 99.0);
    W3CHECK(fabs(vp.zoom - BRULION_VIEWPORT_MAX_ZOOM) < 1e-6, "viewport max zoom clamp failed");
    brulion_viewport_set_zoom(&vp, 0.01);
    W3CHECK(fabs(vp.zoom - BRULION_VIEWPORT_MIN_ZOOM) < 1e-6, "viewport min zoom clamp failed");
    brulion_viewport_reset(&vp);
    W3CHECK(fabs(vp.zoom - 1.0) < 1e-6 && fabs(vp.pan_x) < 1e-6, "viewport reset failed");

    /* Canvas URL / path safety */
    W3CHECK(brulion_canvas_is_safe_url("https://example.org/test"), "https URL must be safe");
    W3CHECK(!brulion_canvas_is_safe_url("javascript:alert(1)"), "javascript URL must be rejected");
    W3CHECK(!brulion_canvas_is_safe_url("file:///etc/passwd"), "file URL must be rejected");
    W3CHECK(brulion_canvas_is_safe_file_path("Notatki/Żółć.md"), "vault relative path must be safe");
    W3CHECK(!brulion_canvas_is_safe_file_path("../secret.md"), "traversal path must be rejected");

    /* 2. ViewTree depth / node / unsafe-link bounds */
    {
        GString *deep = g_string_new("");
        for (int i = 0; i < 20; ++i) {
            g_string_append(deep, "{\"type\":\"column\",\"children\":[");
        }
        g_string_append(deep, "{\"type\":\"text\",\"text\":\"leaf\"}");
        for (int i = 0; i < 20; ++i) {
            g_string_append(deep, "]}");
        }
        BrulionViewTreeDoc doc;
        bool ok = brulion_viewtree_decode(deep->str, "ext", "v1", &doc);
        g_string_free(deep, TRUE);
        W3CHECK(!ok && strcmp(doc.error_code, "view_tree_max_depth_exceeded") == 0,
                "ViewTree decoder must reject nesting depth > 16");
        brulion_viewtree_doc_free(&doc);
    }
    {
        BrulionViewTreeDoc doc;
        bool ok = brulion_viewtree_decode(
            "{\"type\":\"column\",\"children\":[{\"type\":\"link\",\"text\":\"bad\",\"target\":\"javascript:alert(1)\"}]}",
            "ext",
            "v1",
            &doc
        );
        W3CHECK(!ok && strcmp(doc.error_code, "view_tree_unsafe_link") == 0,
                "ViewTree decoder must reject unsafe javascript: links");
        brulion_viewtree_doc_free(&doc);
    }

    /* 3. Unified git diff parser */
    {
        const char *sample_diff =
            "diff --git a/src/notatka.md b/src/notatka.md\n"
            "index 1111111..2222222 100644\n"
            "--- a/src/notatka.md\n"
            "+++ b/src/notatka.md\n"
            "@@ -1,3 +1,4 @@\n"
            " Nagłówek\n"
            "-Stara linia\n"
            "+Nowa linia zażółć gęślą jaźń\n"
            "+Druga dodana\n"
            " Koniec\n";
        BrulionDiffDoc diff;
        W3CHECK(brulion_git_diff_parse(sample_diff, &diff), "git diff parse failed");
        W3CHECK(diff.file_count == 1u && diff.total_additions == 2u && diff.total_deletions == 1u,
                "git diff counts mismatch");
        W3CHECK(strcmp(diff.files[0].new_path, "src/notatka.md") == 0, "git diff path mismatch");
        brulion_git_diff_free(&diff);
    }

    /* 4. Excalidraw DrawingBoard pure model: shapes, UTF-8 text, undo/redo, v1 & v2 round-trip */
    {
        BrulionDrawDoc doc;
        brulion_draw_doc_init(&doc, "#141417");
        BrulionDrawElement *r = brulion_draw_doc_add_rect(&doc, 20.0, 30.0, 120.0, 80.0, "#ff7a66", "#2a1715", 2.5);
        W3CHECK(r != NULL && doc.count == 1u, "add_rect failed");
        BrulionDrawElement *e = brulion_draw_doc_add_ellipse(&doc, 180.0, 40.0, 90.0, 60.0, "#86b7ff", "transparent", 2.0);
        W3CHECK(e != NULL && doc.count == 2u, "add_ellipse failed");
        BrulionDrawElement *a = brulion_draw_doc_add_arrow(&doc, 140.0, 70.0, 180.0, 70.0, "#7fd1a8", 2.0);
        W3CHECK(a != NULL && doc.count == 3u, "add_arrow failed");
        BrulionDrawElement *t = brulion_draw_doc_add_text(&doc, 40.0, 150.0, "Zażółć gęślą jaźń ĄĆĘŁŃÓŚŹŻ", "#ededf0", 2.0);
        W3CHECK(t != NULL && doc.count == 4u, "add_text Polish UTF-8 failed");

        /* Select & move rect */
        BrulionDrawElement *hit = brulion_draw_doc_select_at(&doc, 50.0, 50.0);
        W3CHECK(hit != NULL && hit->kind == BRULION_DRAW_EL_RECTANGLE, "select_at rect failed");
        W3CHECK(brulion_draw_doc_move_selected(&doc, 15.0, 25.0), "move_selected failed");
        BrulionDrawElement *moved = brulion_draw_doc_find_by_id(&doc, doc.selected_id);
        W3CHECK(moved != NULL && fabs(moved->x - 35.0) < 1e-6 && fabs(moved->y - 55.0) < 1e-6,
                "moved rect coordinates mismatch");

        /* Undo move -> redo move */
        W3CHECK(brulion_draw_doc_undo(&doc), "undo move failed");
        moved = brulion_draw_doc_find_by_id(&doc, doc.selected_id);
        W3CHECK(moved != NULL && fabs(moved->x - 20.0) < 1e-6, "undo did not restore x=20");
        W3CHECK(brulion_draw_doc_redo(&doc), "redo move failed");
        moved = brulion_draw_doc_find_by_id(&doc, doc.selected_id);
        W3CHECK(moved != NULL && fabs(moved->x - 35.0) < 1e-6, "redo did not re-apply x=35");

        /* Excalidraw v2 round-trip preserving Polish UTF-8 */
        char *v2 = brulion_draw_doc_serialize_excalidraw_v2(&doc);
        W3CHECK(v2 != NULL && strstr(v2, "\"type\":\"excalidraw\"") != NULL
                && strstr(v2, "Zażółć gęślą jaźń ĄĆĘŁŃÓŚŹŻ") != NULL,
                "Excalidraw v2 serialization missing type or Polish UTF-8 text");

        BrulionDrawDoc loaded;
        brulion_draw_doc_init(&loaded, "#000000");
        char err[256];
        W3CHECK(brulion_draw_doc_load_json(&loaded, v2, err, sizeof(err)), "Excalidraw v2 load failed");
        W3CHECK(loaded.count == 4u, "Excalidraw v2 load element count mismatch");
        W3CHECK(loaded.elements[3].kind == BRULION_DRAW_EL_TEXT
                && loaded.elements[3].text != NULL
                && strcmp(loaded.elements[3].text, "Zażółć gęślą jaźń ĄĆĘŁŃÓŚŹŻ") == 0,
                "Excalidraw v2 Polish UTF-8 text did not round-trip");
        free(v2);
        brulion_draw_doc_free(&loaded);

        /* Tombstone exclusion: isDeleted: true must be skipped */
        const char *with_tombstone =
            "{\"type\":\"excalidraw\",\"version\":2,\"elements\":["
            "{\"id\":\"del-1\",\"type\":\"rectangle\",\"x\":0,\"y\":0,\"width\":10,\"height\":10,\"isDeleted\":true},"
            "{\"id\":\"keep-1\",\"type\":\"text\",\"x\":10,\"y\":10,\"width\":50,\"height\":20,\"text\":\"Żółw\",\"isDeleted\":false}"
            "]}";
        BrulionDrawDoc tomb;
        brulion_draw_doc_init(&tomb, "#141417");
        W3CHECK(brulion_draw_doc_load_json(&tomb, with_tombstone, err, sizeof(err)), "tombstone parse failed");
        W3CHECK(tomb.count == 1u && strcmp(tomb.elements[0].id, "keep-1") == 0,
                "isDeleted:true element must be excluded");
        brulion_draw_doc_free(&tomb);
        brulion_draw_doc_free(&doc);
    }

    /* 5. Localized EN/PL/DE fail-closed errors */
    {
        char en[256], pl[256], de[256];
        brulion_wave3_format_pty_error("en", "host_pty_required", "", en, sizeof(en));
        brulion_wave3_format_pty_error("pl", "host_pty_required", "", pl, sizeof(pl));
        brulion_wave3_format_pty_error("de", "host_pty_required", "", de, sizeof(de));
        W3CHECK(strstr(en, "host_pty_required") != NULL && strstr(pl, "host_pty_required") != NULL
                && strstr(de, "host_pty_required") != NULL
                && strcmp(en, pl) != 0 && strcmp(pl, de) != 0,
                "PTY EN/PL/DE fail-closed messages must be localized and cite host_pty_required");
    }

done:
    return g_rc;
}

static void on_activate(AdwApplication *adw_app, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    char tmpl[] = "/tmp/brulion-gtk4-wave3-XXXXXX";
    char *tmp_root = mkdtemp(tmpl);
    char *cfg_dir = NULL;
    char *data_dir = NULL;
    char *vault_dir = NULL;

    W3CHECK(tmp_root != NULL, "mkdtemp failed");
    cfg_dir = g_build_filename(tmp_root, "cfg", NULL);
    data_dir = g_build_filename(tmp_root, "data", NULL);
    vault_dir = g_build_filename(tmp_root, "vault", NULL);
    W3CHECK(g_mkdir_with_parents(cfg_dir, 0700) == 0, "mkdir cfg failed");
    W3CHECK(g_mkdir_with_parents(data_dir, 0700) == 0, "mkdir data failed");
    W3CHECK(g_mkdir_with_parents(vault_dir, 0700) == 0, "mkdir vault failed");

    app->seed_vault_on_activate = false;
    app->use_memory_session = false;
    W3CHECK(
        brulion_gtk_controller_open_disk(&app->ctrl, cfg_dir, data_dir) == BRULION_BLOOD_STATUS_OK,
        "controller open_disk failed"
    );
    brulion_shell_build_window(adw_app, app);
    brulion_shell_register_actions(adw_app, app);
    gtk_window_present(GTK_WINDOW(app->window));
    pump_events();

    /* Open vault & seed notes + initial Canvas board */
    {
        BrulionRpcResult vres;
        char err[256];
        W3CHECK(
            brulion_shell_open_or_create_disk_vault(app, vault_dir, true, &vres, err, sizeof(err)),
            "open_or_create_disk_vault failed"
        );
        brulion_rpc_result_free(&vres);

        BrulionRpcResult p1, p2;
        W3CHECK(
            brulion_gtk_controller_page_create(&app->ctrl, "Alpha.md", "# Alpha\nLink to [[Beta]] and #graf\n", &p1) == BRULION_BLOOD_STATUS_OK,
            "create Alpha.md failed"
        );
        W3CHECK(
            brulion_gtk_controller_page_create(&app->ctrl, "Beta.md", "# Beta — Zażółć\nBack to [[Alpha]]\n", &p2) == BRULION_BLOOD_STATUS_OK,
            "create Beta.md failed"
        );
        brulion_rpc_result_free(&p1);
        brulion_rpc_result_free(&p2);

        char *board_disk = g_build_filename(vault_dir, "Mapa.canvas", NULL);
        const char *init_canvas =
            "{\"nodes\":["
            "{\"id\":\"n1\",\"type\":\"file\",\"x\":20,\"y\":20,\"width\":160,\"height\":80,\"file\":\"Beta.md\"},"
            "{\"id\":\"n2\",\"type\":\"text\",\"x\":240,\"y\":20,\"width\":160,\"height\":80,\"text\":\"Węzeł startowy\"}"
            "],\"edges\":[{\"id\":\"e1\",\"fromNode\":\"n1\",\"toNode\":\"n2\",\"label\":\"łączy\"}]}";
        W3CHECK(g_file_set_contents(board_disk, init_canvas, -1, NULL), "write Mapa.canvas failed");
        g_free(board_disk);
    }

    /* =====================================================================
     * 1. Interactive Canvas & Graph
     * ===================================================================== */
    W3CHECK(brulion_shell_navigate(app, "canvas"), "navigate to canvas failed");
    pump_events();
    W3CHECK(app->canvas_board_count == 1u && app->canvas_node_count == 2u && app->canvas_edge_count == 1u,
            "Mapa.canvas should load 2 nodes and 1 edge");
    W3CHECK(app->canvas_zoom_in_btn != NULL && app->canvas_save_btn != NULL && app->canvas_add_node_btn != NULL,
            "Canvas interactive controls missing");

    /* Pan, zoom, reset */
    brulion_canvas_pan_by(app, 40.0, 25.0);
    brulion_canvas_zoom_by(app, 0.5);
    W3CHECK(fabs(app->canvas_vp.pan_x - 40.0) < 1e-6 && fabs(app->canvas_vp.zoom - 1.5) < 1e-6,
            "Canvas pan/zoom state did not update");
    brulion_canvas_reset_view(app);
    W3CHECK(fabs(app->canvas_vp.pan_x) < 1e-6 && fabs(app->canvas_vp.zoom - 1.0) < 1e-6,
            "Canvas reset view failed");

    /* Hit-test file node n1 at (60, 50) in world=screen (pan=0, zoom=1) & activate -> opens Beta.md */
    const BrulionCanvasNodeItem *hit_n1 = brulion_canvas_hit_test_select(app, 60.0, 50.0);
    W3CHECK(hit_n1 != NULL && strcmp(hit_n1->id, "n1") == 0, "Canvas hit-test did not select n1");
    W3CHECK(brulion_canvas_activate_selected(app), "Canvas activate file node n1 failed");
    pump_events();
    W3CHECK(strcmp(app->ctrl.active_destination, "page") == 0
            && strcmp(app->ctrl.active_page_id, "Beta.md") == 0,
            "Activating Canvas file node n1 must open Beta.md in page view");

    /* Navigate back to Canvas and test node/edge CRUD + Polish UTF-8 + save */
    W3CHECK(brulion_shell_navigate(app, "canvas"), "navigate back to canvas failed");
    pump_events();
    W3CHECK(
        !brulion_canvas_add_node(app, "link", "Bad", "javascript:alert(1)", 10.0, 10.0, 140.0, 70.0),
        "Canvas must reject unsafe javascript: link node"
    );
    W3CHECK(
        brulion_canvas_add_node(app, "text", "Żółty węzeł ąćęłńóśźż", NULL, 120.0, 160.0, 180.0, 80.0),
        "Canvas add Polish UTF-8 text node failed"
    );
    W3CHECK(app->canvas_dirty && app->canvas_node_count == 3u, "Canvas must be dirty with 3 nodes");
    char added_id[128];
    (void)snprintf(added_id, sizeof(added_id), "%s", app->canvas_selected_node_id);
    W3CHECK(brulion_canvas_move_selected(app, 30.0, 20.0), "Canvas move selected node failed");
    W3CHECK(brulion_canvas_add_edge(app, "n2", added_id, "krawędź ąćę"), "Canvas add edge failed");
    W3CHECK(app->canvas_edge_count == 2u, "Canvas edge count should be 2");
    W3CHECK(brulion_canvas_save_active(app, false), "Canvas save via canvas.save failed");
    W3CHECK(!app->canvas_dirty, "Canvas dirty flag must clear after successful save");

    /* Verify persisted Mapa.canvas on disk carries Polish UTF-8 node and edge */
    {
        char *board_disk = g_build_filename(vault_dir, "Mapa.canvas", NULL);
        char *raw = read_disk_file(board_disk);
        g_free(board_disk);
        W3CHECK(raw != NULL && strstr(raw, "Żółty węzeł ąćęłńóśźż") != NULL
                && strstr(raw, "krawędź ąćę") != NULL,
                "Mapa.canvas on disk missing saved Polish UTF-8 node or edge");
        g_free(raw);
    }

    /* Conflict guard: external edit on disk while local buffer is dirty must be caught */
    W3CHECK(brulion_canvas_update_selected_label(app, "Lokalna edycja"), "Canvas update label failed");
    W3CHECK(app->canvas_dirty, "Canvas must be dirty after label edit");
    {
        char *board_disk = g_build_filename(vault_dir, "Mapa.canvas", NULL);
        const char *ext_edit =
            "{\"nodes\":[{\"id\":\"ext1\",\"type\":\"text\",\"x\":0,\"y\":0,\"width\":120,\"height\":60,\"text\":\"External edit\"}],\"edges\":[]}";
        W3CHECK(g_file_set_contents(board_disk, ext_edit, -1, NULL), "external canvas write failed");
        g_free(board_disk);
    }
    W3CHECK(!brulion_canvas_save_active(app, false),
            "Canvas conflict guard must refuse blind overwrite when disk file changed externally");
    W3CHECK(app->canvas_dirty, "Canvas dirty flag must remain true after conflict refusal");
    W3CHECK(brulion_canvas_save_active(app, true), "Canvas force overwrite after conflict must succeed");
    W3CHECK(!app->canvas_dirty, "Canvas dirty flag must clear after force save");

    /* Delete selected node (cascading its edge) + save */
    W3CHECK(brulion_canvas_delete_selected(app), "Canvas delete selected node failed");
    W3CHECK(app->canvas_node_count == 2u && app->canvas_edge_count == 1u,
            "Deleting node must cascade connected edge");
    W3CHECK(brulion_canvas_save_active(app, false), "Canvas save after delete failed");

    /* Graph: pan, zoom, reset, hit-test & activate linked note */
    W3CHECK(brulion_shell_navigate(app, "graph"), "navigate to graph failed");
    pump_events();
    W3CHECK(app->graph_node_count >= 2u, "Graph should have >= 2 nodes");
    W3CHECK(app->graph_zoom_in_btn != NULL && app->graph_reset_btn != NULL, "Graph zoom controls missing");
    brulion_graph_pan_by(app, 20.0, -15.0);
    brulion_graph_zoom_by(app, 0.25);
    W3CHECK(fabs(app->graph_vp.zoom - 1.25) < 1e-6, "Graph zoom failed");
    brulion_graph_reset_view(app);
    double *gxs = (double *)calloc(app->graph_node_count, sizeof(double));
    double *gys = (double *)calloc(app->graph_node_count, sizeof(double));
    int gw = app->graph_area != NULL ? gtk_widget_get_width(GTK_WIDGET(app->graph_area)) : 520;
    int gh = app->graph_area != NULL ? gtk_widget_get_height(GTK_WIDGET(app->graph_area)) : 260;
    if (gw <= 0) gw = 520;
    if (gh <= 0) gh = 260;
    double grad = (double)((gw < gh ? gw : gh) > 200 ? (gw < gh ? gw : gh) / 3 : 80);
    brulion_graph_compute_layout(app->graph_node_count, (double)gw * 0.5, (double)gh * 0.5, grad, gxs, gys);
    const BrulionGraphNode *ghit = brulion_graph_hit_test_select(app, gxs[0], gys[0]);
    free(gxs);
    free(gys);
    W3CHECK(ghit != NULL && ghit->id != NULL, "Graph hit-test did not select node 0");
    char expected_graph_page[512];
    (void)snprintf(expected_graph_page, sizeof(expected_graph_page), "%s", ghit->id);
    W3CHECK(brulion_graph_activate_selected(app), "Graph activate selected node failed");
    pump_events();
    W3CHECK(strcmp(app->ctrl.active_destination, "page") == 0
            && strcmp(app->ctrl.active_page_id, expected_graph_page) == 0,
            "Activating Graph node must open its note in page view");

    /* =====================================================================
     * 2. Declarative Extension ViewTree Renderer & Command Dispatch
     * ===================================================================== */
    W3CHECK(brulion_shell_navigate(app, "extension"), "navigate to extension failed");
    pump_events();
    W3CHECK(app->ext_viewtree_container != NULL && app->ext_render_btn != NULL,
            "Extension ViewTree widgets missing");

    /* Render real Blood ExtensionViewResult for built-in nawyki */
    W3CHECK(brulion_ext_render_view(app, "nawyki", "overview"),
            "extensions.sandboxRenderView for nawyki/overview failed");
    W3CHECK(app->ext_viewtree_rendered_nodes > 0u && count_children(app->ext_viewtree_container) > 0u,
            "Extension ViewTree container must contain rendered GTK4 widgets");

    /* Render rich declarative ViewTree JSON with Polish UTF-8, button, input, toggle, link */
    const char *rich_vt =
        "{\"type\":\"column\",\"title\":\"Panel Nawyki — Żółć\",\"children\":["
        "{\"type\":\"heading\",\"text\":\"Podsumowanie ąćęłńóśźż\"},"
        "{\"type\":\"row\",\"children\":["
        "{\"type\":\"badge\",\"text\":\"Seria\",\"value\":\"7 dni\"},"
        "{\"type\":\"progress\",\"title\":\"Postęp\",\"value\":3,\"max\":5}"
        "]},"
        "{\"type\":\"divider\"},"
        "{\"type\":\"input\",\"id\":\"note_in\",\"title\":\"Komentarz\",\"placeholder\":\"Wpisz tekst…\",\"value\":\"Test\"},"
        "{\"type\":\"toggle\",\"id\":\"chk_1\",\"text\":\"Aktywny\",\"checked\":true},"
        "{\"type\":\"button\",\"id\":\"btn_run\",\"text\":\"Uruchom podsumowanie\",\"command\":\"nawyki.summary\"},"
        "{\"type\":\"link\",\"id\":\"lnk_alpha\",\"text\":\"Otwórz Alpha\",\"target\":\"Alpha.md\"}"
        "]}";
    W3CHECK(brulion_ext_apply_viewtree_json(app, "nawyki", "custom", rich_vt),
            "Rich declarative ViewTree JSON render failed");
    W3CHECK(app->ext_viewtree_rendered_nodes >= 7u, "Expected >= 7 rendered ViewTree nodes");

    /* Click rendered ViewTree button -> dispatches extensions.runCommand */
    GtkWidget *vt_btn = find_button_with_label(app->ext_viewtree_container, "Uruchom podsumowanie");
    W3CHECK(vt_btn != NULL, "Rendered ViewTree button missing");
    g_signal_emit_by_name(vt_btn, "clicked");
    pump_events();
    W3CHECK(strcmp(app->ext_last_command_id, "nawyki.summary") == 0,
            "Clicking ViewTree button must dispatch extensions.runCommand");

    /* Reject malformed/deep ViewTree and unsafe links cleanly */
    W3CHECK(!brulion_ext_apply_viewtree_json(
        app,
        "nawyki",
        "bad",
        "{\"type\":\"column\",\"children\":[{\"type\":\"link\",\"text\":\"x\",\"target\":\"javascript:void(0)\"}]}"
    ), "ViewTree renderer must reject unsafe link");
    W3CHECK(count_children(app->ext_viewtree_container) == 0u,
            "Failed ViewTree render must clear container widgets");

    /* Restore valid ViewTree for AT-SPI audit below */
    W3CHECK(brulion_ext_apply_viewtree_json(app, "nawyki", "custom", rich_vt),
            "Re-render valid ViewTree failed");

    /* =====================================================================
     * 3. Code Mode Git-Diff Viewer & Host-Wired PTY Panel
     * ===================================================================== */
    W3CHECK(brulion_shell_navigate(app, "projects"), "navigate to projects (Code mode) failed");
    pump_events();
    W3CHECK(app->code_diff_lines_box != NULL && app->code_pty_output_view != NULL,
            "Code mode git-diff / PTY widgets missing");

    /* Load structured multi-file unified diff with Polish UTF-8 */
    const char *multi_diff =
        "diff --git a/README.md b/README.md\n"
        "--- a/README.md\n"
        "+++ b/README.md\n"
        "@@ -1,2 +1,3 @@\n"
        " Brulion\n"
        "-Stary opis\n"
        "+Nowy opis: zażółć gęślą jaźń\n"
        "+Drugi wiersz\n"
        "diff --git a/src/app.c b/src/app.c\n"
        "new file mode 100644\n"
        "--- /dev/null\n"
        "+++ b/src/app.c\n"
        "@@ -0,0 +1,1 @@\n"
        "+int main(void) { return 0; }\n";
    W3CHECK(brulion_code_load_diff_text(app, multi_diff), "Load unified git diff failed");
    W3CHECK(app->code_diff_doc.file_count == 2u && app->code_diff_doc.total_additions == 3u
            && app->code_diff_doc.total_deletions == 1u,
            "Structured git diff stats mismatch");
    W3CHECK(tree_has_css_class(app->code_diff_lines_box, "brulion-diff-added")
            && tree_has_css_class(app->code_diff_lines_box, "brulion-diff-removed")
            && tree_has_css_class(app->code_diff_lines_box, "brulion-diff-hunk"),
            "Git diff lines must apply Nocny 2 / Papier 2 added/removed/hunk CSS classes");
    W3CHECK(brulion_code_select_diff_file(app, 1u), "Selecting second diff file failed");

    /* Host-wired PTY: fail closed honestly in EN/PL/DE when standalone (unattached),
     * or exercise a real live PTY session round-trip when audited Rust FFI is attached. */
    const bool host_fx_available = brulion_gtk_controller_rust_host_effect_available(&app->ctrl);
    if (!host_fx_available) {
        W3CHECK(!brulion_code_pty_open(app, 80, 24, vault_dir),
                "PTY open must fail closed when host executor is unattached");
        W3CHECK(!app->code_pty_open && app->code_pty_session_id[0] == '\0',
                "PTY state must remain closed on fail-closed refusal");
        const char *pty_err_en = gtk_label_get_text(app->code_pty_error_label);
        W3CHECK(pty_err_en != NULL && strstr(pty_err_en, "host_pty_required") != NULL,
                "PTY fail-closed error must mention host_pty_required");

        W3CHECK(brulion_shell_apply_locale(app, "pl"), "Switch to Polish locale failed");
        W3CHECK(!brulion_code_pty_open(app, 80, 24, vault_dir), "PTY open in PL must fail closed");
        const char *pty_err_pl = gtk_label_get_text(app->code_pty_error_label);
        W3CHECK(pty_err_pl != NULL && strstr(pty_err_pl, "host_pty_required") != NULL
                && strstr(pty_err_pl, "terminal") != NULL,
                "Polish PTY fail-closed error must be localized");

        W3CHECK(brulion_shell_apply_locale(app, "de"), "Switch to German locale failed");
        W3CHECK(!brulion_code_pty_open(app, 80, 24, vault_dir), "PTY open in DE must fail closed");
        const char *pty_err_de = gtk_label_get_text(app->code_pty_error_label);
        W3CHECK(pty_err_de != NULL && strstr(pty_err_de, "host_pty_required") != NULL,
                "German PTY fail-closed error must cite host_pty_required");
        W3CHECK(brulion_shell_apply_locale(app, "en"), "Switch back to EN failed");
    } else {
        W3CHECK(brulion_code_pty_open(app, 80, 24, vault_dir),
                "Live hybrid PTY open must succeed when Rust host executor is attached");
        W3CHECK(app->code_pty_open && app->code_pty_session_id[0] != '\0',
                "Live hybrid PTY open must populate active session id");
        W3CHECK(brulion_code_pty_resize(app, 100, 30), "Live hybrid PTY resize failed");
        W3CHECK(brulion_code_pty_write(app, "echo brulion-wave3\n"), "Live hybrid PTY write failed");
        W3CHECK(brulion_code_pty_close(app), "Live hybrid PTY close failed");
        W3CHECK(!app->code_pty_open && app->code_pty_session_id[0] == '\0',
                "Live hybrid PTY close must clear active session state");
        W3CHECK(brulion_shell_apply_locale(app, "pl"), "Switch to Polish locale failed");
        W3CHECK(brulion_shell_apply_locale(app, "de"), "Switch to German locale failed");
        W3CHECK(brulion_shell_apply_locale(app, "en"), "Switch back to EN failed");
    }

    /* =====================================================================
     * 4. Excalidraw-Compatible Vector DrawingBoard + Disk Round-Trip
     * ===================================================================== */
    brulion_shell_open_aux_view(app, "DrawingBoard");
    pump_events();
    W3CHECK(app->active_aux_dialog != NULL && app->draw_area != NULL && app->draw_text_entry != NULL,
            "DrawingBoard dialog or vector controls missing");

    brulion_views_draw_clear(app);
    W3CHECK(brulion_draw_doc_add_rect(&app->draw_doc, 16.0, 20.0, 140.0, 72.0, "#ff7a66", "#2a1715", 2.5) != NULL,
            "DrawingBoard rect failed");
    W3CHECK(brulion_draw_doc_add_ellipse(&app->draw_doc, 210.0, 30.0, 88.0, 64.0, "#86b7ff", "transparent", 2.0) != NULL,
            "DrawingBoard ellipse failed");
    W3CHECK(brulion_draw_doc_add_arrow(&app->draw_doc, 156.0, 56.0, 210.0, 56.0, "#7fd1a8", 2.0) != NULL,
            "DrawingBoard arrow failed");
    W3CHECK(brulion_draw_doc_add_text(&app->draw_doc, 24.0, 140.0, "Szkic: zażółć gęślą jaźń ąćęłńóśźż", "#ededf0", 2.0) != NULL,
            "DrawingBoard Polish UTF-8 text failed");

    /* Render DrawingBoard into real Cairo surface */
    {
        cairo_surface_t *surf = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, 600, 320);
        cairo_t *cr = cairo_create(surf);
        brulion_views_draw_render(app, cr, 600, 320);
        cairo_destroy(cr);
        cairo_surface_destroy(surf);
    }

    /* Save .drawing.json v1 to disk, clear, reload & verify Polish UTF-8 */
    W3CHECK(brulion_views_draw_save_file(app, "Rysunki/Wave3_Żółć.drawing.json"),
            "DrawingBoard save v1 failed");
    brulion_views_draw_clear(app);
    W3CHECK(app->draw_doc.count == 0u, "DrawingBoard clear failed");
    W3CHECK(brulion_views_draw_load_file(app, "Rysunki/Wave3_Żółć.drawing.json"),
            "DrawingBoard load v1 from disk failed");
    W3CHECK(app->draw_doc.count == 4u, "Reloaded v1 drawing should have 4 elements");
    W3CHECK(app->draw_doc.elements[3].text != NULL
            && strcmp(app->draw_doc.elements[3].text, "Szkic: zażółć gęślą jaźń ąćęłńóśźż") == 0,
            "Reloaded v1 drawing lost Polish UTF-8 text");

    /* Export Excalidraw v2 JSON to disk, clear, import back & verify */
    W3CHECK(brulion_views_draw_export_excalidraw_file(app, "Rysunki/Wave3_Żółć.excalidraw.json"),
            "DrawingBoard export Excalidraw v2 failed");
    {
        char *ex_disk = g_build_filename(vault_dir, "Rysunki/Wave3_Żółć.excalidraw.json", NULL);
        char *raw = read_disk_file(ex_disk);
        g_free(ex_disk);
        W3CHECK(raw != NULL && strstr(raw, "\"type\":\"excalidraw\"") != NULL
                && strstr(raw, "Szkic: zażółć gęślą jaźń ąćęłńóśźż") != NULL,
                "Exported Excalidraw v2 file missing header or Polish UTF-8");
        g_free(raw);
    }
    brulion_views_draw_clear(app);
    W3CHECK(brulion_views_draw_import_excalidraw_file(app, "Rysunki/Wave3_Żółć.excalidraw.json"),
            "DrawingBoard import Excalidraw v2 failed");
    W3CHECK(app->draw_doc.count == 4u, "Imported Excalidraw v2 drawing should have 4 elements");
    W3CHECK(app->draw_doc.elements[3].text != NULL
            && strcmp(app->draw_doc.elements[3].text, "Szkic: zażółć gęślą jaźń ąćęłńóśźż") == 0,
            "Imported Excalidraw v2 drawing lost Polish UTF-8 text");

    /* =====================================================================
     * 5. AT-SPI Accessibility Audit (0 unlabelled interactive widgets) + Resize
     * ===================================================================== */
    {
        int missing = 0;
        audit_interactive_a11y(GTK_WIDGET(app->active_aux_dialog), "DrawingBoard", &missing);
        brulion_shell_close_aux_view(app);
        pump_events();

        const char *views[4] = { "canvas", "graph", "projects", "extension" };
        for (size_t i = 0u; i < 4u; ++i) {
            GtkWidget *page = gtk_stack_get_child_by_name(app->view_stack, views[i]);
            audit_interactive_a11y(page, views[i], &missing);
        }
        W3CHECK(missing == 0, "AT-SPI audit found unlabelled interactive widgets in Wave 3 views");
    }

    /* Desktop & phone width resize + theme switch sanity */
    gtk_window_set_default_size(GTK_WINDOW(app->window), 412, 915);
    pump_events();
    brulion_shell_apply_theme(app, false);
    pump_events();
    brulion_shell_apply_theme(app, true);
    gtk_window_set_default_size(GTK_WINDOW(app->window), 1280, 800);
    pump_events();

    /* =====================================================================
     * 6. App Lock Scrubbing Verification across all Wave 3 state
     * ===================================================================== */
    gtk_text_buffer_set_text(app->code_pty_output_buffer, "secret terminal output", -1);
    gtk_editable_set_text(GTK_EDITABLE(app->code_pty_input_entry), "secret cmd");
    (void)snprintf(app->code_pty_session_id, sizeof(app->code_pty_session_id), "pty-secret-1");
    app->code_pty_open = true;

    brulion_shell_apply_lock_state(app, true);
    pump_events();

    W3CHECK(app->canvas_node_count == 0u && !app->canvas_dirty, "App Lock did not scrub Canvas state");
    W3CHECK(app->graph_node_count == 0u, "App Lock did not scrub Graph state");
    W3CHECK(count_children(app->ext_viewtree_container) == 0u && app->ext_viewtree_rendered_nodes == 0u,
            "App Lock did not scrub Extension ViewTree widgets");
    W3CHECK(!brulion_ext_render_view(app, "nawyki", "overview"),
            "Extension ViewTree render must be refused while App Lock is active");
    W3CHECK(!brulion_ext_run_command(app, "nawyki", "nawyki.summary", ""),
            "Extension command dispatch must be refused while App Lock is active");
    W3CHECK(app->code_diff_doc.file_count == 0u && count_children(app->code_diff_lines_box) == 0u,
            "App Lock did not scrub Code mode git-diff state");
    W3CHECK(!app->code_pty_open && app->code_pty_session_id[0] == '\0',
            "App Lock did not scrub PTY session state");
    {
        GtkTextIter s, e;
        gtk_text_buffer_get_bounds(app->code_pty_output_buffer, &s, &e);
        char *pty_txt = gtk_text_buffer_get_text(app->code_pty_output_buffer, &s, &e, FALSE);
        W3CHECK(pty_txt != NULL && pty_txt[0] == '\0', "App Lock did not scrub PTY output buffer");
        g_free(pty_txt);
        const char *in_txt = gtk_editable_get_text(GTK_EDITABLE(app->code_pty_input_entry));
        W3CHECK(in_txt != NULL && in_txt[0] == '\0', "App Lock did not scrub PTY input entry");
    }
    W3CHECK(!brulion_code_pty_open(app, 80, 24, vault_dir),
            "PTY open must be refused while App Lock is active");
    W3CHECK(app->draw_doc.count == 0u, "App Lock did not scrub DrawingBoard vector elements");

    brulion_shell_apply_lock_state(app, false);
    pump_events();

done:
    brulion_shell_shutdown(app);
    g_free(cfg_dir);
    g_free(data_dir);
    g_free(vault_dir);
    if (tmp_root != NULL) {
        remove_dir_recursive(tmp_root);
    }
    g_application_quit(G_APPLICATION(adw_app));
}

int main(int argc, char **argv) {
    if (run_wave3_pure_model_tests() != 0) {
        return 1;
    }

    BrulionAppState app;
    brulion_shell_init_state(&app);

    AdwApplication *adw_app = adw_application_new(
        "io.github.januszbit.brulion.Wave3E2E",
        G_APPLICATION_NON_UNIQUE
    );
    g_signal_connect(adw_app, "activate", G_CALLBACK(on_activate), &app);
    int status = g_application_run(G_APPLICATION(adw_app), argc, argv);
    g_object_unref(adw_app);

    if (g_rc != 0) {
        return g_rc;
    }
    if (status != 0) {
        return status;
    }
    printf("PASS: test_gtk4_wave3_e2e (Canvas/Graph, Extension ViewTree, Code Diff/PTY, Excalidraw DrawingBoard, AT-SPI, App Lock)\n");
    return 0;
}

/*
 * Brulion Linux GTK4 Shell — Modular View Builders & Refreshers
 */

#ifndef BRULION_GTK_VIEWS_H
#define BRULION_GTK_VIEWS_H

#include "brulion_gtk_shell.h"

/* views_notes.c: page, journal, calendar, tasks, flashcards, habits, gym */
void brulion_views_build_notes(BrulionAppState *app);
void brulion_views_refresh_notes_dest(BrulionAppState *app, const char *dest_id);
void brulion_views_retranslate_notes(BrulionAppState *app);

/* views_knowledge.c: canvas, bases, allPages, tags, graph, search, attachments, pdf, webViewer */
void brulion_views_build_knowledge(BrulionAppState *app);
void brulion_views_refresh_knowledge_dest(BrulionAppState *app, const char *dest_id);
void brulion_views_retranslate_knowledge(BrulionAppState *app);

/* views_code_ext.c: agents, projects, extensions, extension */
void brulion_views_build_code_ext(BrulionAppState *app);
void brulion_views_refresh_code_ext_dest(BrulionAppState *app, const char *dest_id);
void brulion_views_retranslate_code_ext(BrulionAppState *app);

/* views_settings.c: all 20 SettingsSectionId sections */
void brulion_views_build_settings(BrulionAppState *app);
void brulion_views_refresh_settings(BrulionAppState *app, const char *section_id);
void brulion_views_retranslate_settings(BrulionAppState *app);

/* views_aux.c: StartView, IntroView, DrawingBoard, ScanView, BackupsView, LogsView */
GtkWindow *brulion_views_create_aux_dialog(BrulionAppState *app, const char *aux_id);
void brulion_views_draw_add_point(BrulionAppState *app, double x, double y, bool new_stroke);
void brulion_views_draw_clear(BrulionAppState *app);
void brulion_views_draw_render(BrulionAppState *app, cairo_t *cr, int width, int height);

/* Shared view layout helper */
GtkWidget *brulion_view_make_scrolled_shell(
    BrulionAppState *app,
    const char *dest_id,
    GtkWidget **out_inner_box
);
GtkWidget *brulion_view_make_output_card(const char *initial_text, GtkLabel **out_label);
GtkWidget *brulion_view_make_banner(const char *text, const char *extra_css);
void brulion_view_clear_box(GtkWidget *box);
void brulion_view_clear_list(GtkListBox *list);
GtkWidget *brulion_view_make_list_card(GtkListBox **out_list, const char *a11y_label, const char *a11y_desc);
GtkWidget *brulion_view_make_item_row(const char *title, const char *subtitle, const char *badge);
void brulion_view_append_empty_row(GtkListBox *list, const char *message);
void brulion_view_on_page_row_activated(GtkListBox *box, GtkListBoxRow *row, gpointer user_data);
void brulion_views_clear_cached_data(BrulionAppState *app);
char *brulion_view_format_bytes(uint64_t bytes);
char *brulion_view_extract_rpc_error(const char *json);

/* Wave 1 helpers: safe vault-jail reads, FNV-1a hash, PDF PNG validation, Bases grid */
bool brulion_view_read_vault_file_safe(
    const char *vault_root,
    const char *rel_path,
    uint8_t **out_bytes,
    size_t *out_len
);
void brulion_view_fnv1a64_hex(const uint8_t *data, size_t len, char out_hex[17]);
bool brulion_pdf_validate_png_magic(const uint8_t *bytes, size_t len);
GdkTexture *brulion_pdf_texture_from_png_bytes(const uint8_t *bytes, size_t len, GError **err);
bool brulion_pdf_apply_render_response(
    BrulionAppState *app,
    uint32_t status,
    const BrulionRpcResult *res
);
void brulion_pdf_clear_render(BrulionAppState *app);
bool brulion_bases_load_file(BrulionAppState *app, const char *rel_path);
void brulion_bases_rebuild_grid(BrulionAppState *app);
void brulion_views_clear_flashcards_cache(BrulionAppState *app);
void brulion_views_clear_knowledge_wave1_caches(BrulionAppState *app);

/* Wave 2 helpers: interactive block outliner over editor_buffer */
void brulion_views_clear_outliner_state(BrulionAppState *app);
void brulion_views_refresh_outliner(BrulionAppState *app);
void brulion_views_set_editor_outliner_mode(BrulionAppState *app, bool outliner_mode);

/* Wave 3 helpers: Interactive Canvas/Graph, Extension ViewTree, Code Diff/PTY, Excalidraw DrawingBoard */
void brulion_canvas_pan_by(BrulionAppState *app, double dx, double dy);
void brulion_canvas_zoom_by(BrulionAppState *app, double delta);
void brulion_canvas_reset_view(BrulionAppState *app);
const BrulionCanvasNodeItem *brulion_canvas_hit_test_select(BrulionAppState *app, double screen_x, double screen_y);
bool brulion_canvas_activate_selected(BrulionAppState *app);
bool brulion_canvas_add_node(
    BrulionAppState *app,
    const char *kind,
    const char *label,
    const char *file_or_url,
    double x,
    double y,
    double width,
    double height
);
bool brulion_canvas_move_selected(BrulionAppState *app, double dx, double dy);
bool brulion_canvas_update_selected_label(BrulionAppState *app, const char *new_label);
bool brulion_canvas_delete_selected(BrulionAppState *app);
bool brulion_canvas_add_edge(BrulionAppState *app, const char *from_id, const char *to_id, const char *label);
bool brulion_canvas_delete_edge(BrulionAppState *app, const char *edge_id);
bool brulion_canvas_save_active(BrulionAppState *app, bool force_overwrite);

void brulion_graph_pan_by(BrulionAppState *app, double dx, double dy);
void brulion_graph_zoom_by(BrulionAppState *app, double delta);
void brulion_graph_reset_view(BrulionAppState *app);
const BrulionGraphNode *brulion_graph_hit_test_select(BrulionAppState *app, double screen_x, double screen_y);
bool brulion_graph_activate_selected(BrulionAppState *app);

bool brulion_ext_render_view(BrulionAppState *app, const char *ext_id, const char *view_id);
bool brulion_ext_apply_viewtree_json(
    BrulionAppState *app,
    const char *ext_id,
    const char *view_id,
    const char *json
);
bool brulion_ext_run_command(
    BrulionAppState *app,
    const char *ext_id,
    const char *command_id,
    const char *args
);

bool brulion_code_load_diff_from_host(BrulionAppState *app, const char *repo_path, bool staged);
bool brulion_code_load_diff_text(BrulionAppState *app, const char *unified_diff_or_json);
bool brulion_code_select_diff_file(BrulionAppState *app, size_t file_idx);
bool brulion_code_pty_open(BrulionAppState *app, int cols, int rows, const char *cwd);
bool brulion_code_pty_write(BrulionAppState *app, const char *data);
bool brulion_code_pty_read(BrulionAppState *app, uint32_t timeout_ms);
bool brulion_code_pty_resize(BrulionAppState *app, int cols, int rows);
bool brulion_code_pty_close(BrulionAppState *app);
void brulion_views_clear_code_ext_caches(BrulionAppState *app);

void brulion_views_draw_set_tool(BrulionAppState *app, BrulionDrawTool tool);
bool brulion_views_draw_save_file(BrulionAppState *app, const char *rel_path);
bool brulion_views_draw_load_file(BrulionAppState *app, const char *rel_path);
bool brulion_views_draw_export_excalidraw_file(BrulionAppState *app, const char *rel_path);
bool brulion_views_draw_import_excalidraw_file(BrulionAppState *app, const char *rel_path);
void brulion_views_clear_draw_caches(BrulionAppState *app);

/* Minimal leak-free C11 JSON DOM parser for structured Blood RPC responses */
typedef enum BrulionJsonKind {
    BRULION_JSON_NULL = 0,
    BRULION_JSON_BOOL,
    BRULION_JSON_NUMBER,
    BRULION_JSON_STRING,
    BRULION_JSON_ARRAY,
    BRULION_JSON_OBJECT
} BrulionJsonKind;

typedef struct BrulionJsonValue BrulionJsonValue;

typedef struct BrulionJsonPair {
    char *key;
    BrulionJsonValue *value;
} BrulionJsonPair;

struct BrulionJsonValue {
    BrulionJsonKind kind;
    union {
        bool bool_val;
        double num_val;
        char *str_val;
        struct {
            BrulionJsonValue **items;
            size_t len;
        } arr;
        struct {
            BrulionJsonPair *pairs;
            size_t len;
        } obj;
    } u;
};

BrulionJsonValue *brulion_json_parse(const char *src);
void brulion_json_free(BrulionJsonValue *val);
const BrulionJsonValue *brulion_json_get(const BrulionJsonValue *obj, const char *key);
const char *brulion_json_as_string(const BrulionJsonValue *val, const char *fallback);
double brulion_json_as_number(const BrulionJsonValue *val, double fallback);
uint64_t brulion_json_as_u64(const BrulionJsonValue *val, uint64_t fallback);
bool brulion_json_as_bool(const BrulionJsonValue *val, bool fallback);

#endif /* BRULION_GTK_VIEWS_H */

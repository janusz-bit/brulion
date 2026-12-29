/*
 * Brulion Linux GTK4 Shell — Wave 3 Pure C11 Models & Parsers
 *
 * Covers:
 *   1. Canvas / Graph clamped viewport (pan, zoom, reset) & hit-testing / JSON Canvas 1.0 serializer
 *   2. Bounded declarative Extension ViewTree decoder (max depth 16, max nodes 512, link safety)
 *   3. Unified Git Diff parser (files, hunks, added/removed/context line numbers)
 *   4. Excalidraw-compatible vector DrawingBoard document (shapes, text UTF-8, select/move,
 *      undo/redo, .drawing.json v1 & Excalidraw v2 JSON round-trip)
 *   5. Localized EN/PL/DE fail-closed error formatters
 */

#ifndef BRULION_WAVE3_MODELS_H
#define BRULION_WAVE3_MODELS_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* =========================================================================
 * 1. Shared Clamped Pan/Zoom Viewport (Canvas & Graph)
 * ========================================================================= */

#define BRULION_VIEWPORT_MIN_ZOOM 0.25
#define BRULION_VIEWPORT_MAX_ZOOM 4.0
#define BRULION_VIEWPORT_DEFAULT_ZOOM 1.0
#define BRULION_VIEWPORT_ZOOM_STEP 0.25

typedef struct BrulionViewportState {
    double pan_x;
    double pan_y;
    double zoom;
} BrulionViewportState;

void brulion_viewport_init(BrulionViewportState *vp);
void brulion_viewport_reset(BrulionViewportState *vp);
void brulion_viewport_pan_by(BrulionViewportState *vp, double dx, double dy);
void brulion_viewport_set_zoom(BrulionViewportState *vp, double zoom);
void brulion_viewport_zoom_by(BrulionViewportState *vp, double delta);
void brulion_viewport_world_to_screen(
    const BrulionViewportState *vp,
    double wx,
    double wy,
    double *out_sx,
    double *out_sy
);
void brulion_viewport_screen_to_world(
    const BrulionViewportState *vp,
    double sx,
    double sy,
    double *out_wx,
    double *out_wy
);

/* Canvas URL & node-kind helpers */
bool brulion_canvas_is_safe_url(const char *url);
bool brulion_canvas_is_safe_file_path(const char *path);
const char *brulion_canvas_normalize_kind(const char *raw);

/* Deterministic 2D Graph layout node */
typedef struct BrulionGraphLayoutNode {
    const char *id;
    const char *title;
    uint64_t degree;
    double x;
    double y;
} BrulionGraphLayoutNode;

void brulion_graph_compute_layout(
    size_t node_count,
    double center_x,
    double center_y,
    double radius,
    double *out_xs,
    double *out_ys
);

/* Returns index in [0, node_count) or SIZE_MAX if no node was hit. */
size_t brulion_graph_hit_test(
    const double *world_xs,
    const double *world_ys,
    size_t node_count,
    const BrulionViewportState *vp,
    double screen_x,
    double screen_y,
    double hit_radius_screen
);

/* =========================================================================
 * 2. Declarative Extension ViewTree Bounded Decoder
 * ========================================================================= */

#define BRULION_VIEWTREE_MAX_DEPTH 16u
#define BRULION_VIEWTREE_MAX_NODES 512u
#define BRULION_VIEWTREE_MAX_CHILDREN 128u

typedef enum BrulionViewTreeNodeKind {
    BRULION_VT_COLUMN = 0,
    BRULION_VT_ROW,
    BRULION_VT_CARD,
    BRULION_VT_GRID,
    BRULION_VT_HEADING,
    BRULION_VT_TEXT,
    BRULION_VT_BUTTON,
    BRULION_VT_INPUT,
    BRULION_VT_TOGGLE,
    BRULION_VT_LIST,
    BRULION_VT_BADGE,
    BRULION_VT_DIVIDER,
    BRULION_VT_LINK,
    BRULION_VT_OPEN,
    BRULION_VT_CHECK,
    BRULION_VT_STATS,
    BRULION_VT_EMPTY,
    BRULION_VT_PROGRESS,
    BRULION_VT_MARKDOWN,
    BRULION_VT_UNKNOWN
} BrulionViewTreeNodeKind;

typedef struct BrulionViewTreeNode BrulionViewTreeNode;

struct BrulionViewTreeNode {
    char *id;
    BrulionViewTreeNodeKind kind;
    char *text;
    char *title;
    char *value;
    char *placeholder;
    char *tone;
    bool checked;
    double numeric_value;
    double numeric_max;
    char *action_id;
    char *target;
    char *args_json;
    char *ext_id;
    size_t depth;
    BrulionViewTreeNode **children;
    size_t child_count;
};

typedef struct BrulionViewTreeDoc {
    bool ok;
    char *ext_id;
    char *view_id;
    char *title;
    BrulionViewTreeNode *root;
    size_t total_nodes;
    char error_code[64];
    char error_message[256];
} BrulionViewTreeDoc;

bool brulion_viewtree_is_safe_link(const char *target);
void brulion_viewtree_doc_free(BrulionViewTreeDoc *doc);
bool brulion_viewtree_decode(
    const char *json,
    const char *default_ext_id,
    const char *default_view_id,
    BrulionViewTreeDoc *out_doc
);

/* =========================================================================
 * 3. Unified Git Diff Parser
 * ========================================================================= */

typedef enum BrulionDiffLineKind {
    BRULION_DIFF_CONTEXT = 0,
    BRULION_DIFF_ADDED,
    BRULION_DIFF_REMOVED,
    BRULION_DIFF_HUNK_HEADER,
    BRULION_DIFF_FILE_HEADER,
    BRULION_DIFF_META
} BrulionDiffLineKind;

typedef struct BrulionDiffLine {
    BrulionDiffLineKind kind;
    int old_line; /* <= 0 means none */
    int new_line; /* <= 0 means none */
    char prefix;  /* '+', '-', ' ', or '\0' */
    char *text;
} BrulionDiffLine;

typedef struct BrulionDiffFile {
    char *old_path;
    char *new_path;
    char status[16]; /* "modified", "added", "deleted" */
    size_t additions;
    size_t deletions;
    size_t hunk_count;
    BrulionDiffLine *lines;
    size_t line_count;
} BrulionDiffFile;

typedef struct BrulionDiffDoc {
    BrulionDiffFile *files;
    size_t file_count;
    size_t total_additions;
    size_t total_deletions;
} BrulionDiffDoc;

void brulion_git_diff_free(BrulionDiffDoc *doc);
bool brulion_git_diff_parse(const char *unified_diff_or_json, BrulionDiffDoc *out_doc);

/* =========================================================================
 * 4. Excalidraw-Compatible Vector DrawingBoard Document
 * ========================================================================= */

#define BRULION_DRAW_MAX_UNDO 64u
#define BRULION_DRAW_MAX_ELEMENTS 4096u

typedef enum BrulionDrawTool {
    BRULION_DRAW_TOOL_SELECT = 0,
    BRULION_DRAW_TOOL_FREEDRAW,
    BRULION_DRAW_TOOL_RECT,
    BRULION_DRAW_TOOL_ELLIPSE,
    BRULION_DRAW_TOOL_LINE,
    BRULION_DRAW_TOOL_ARROW,
    BRULION_DRAW_TOOL_TEXT
} BrulionDrawTool;

typedef enum BrulionDrawElementKind {
    BRULION_DRAW_EL_FREEDRAW = 0,
    BRULION_DRAW_EL_RECTANGLE,
    BRULION_DRAW_EL_ELLIPSE,
    BRULION_DRAW_EL_DIAMOND,
    BRULION_DRAW_EL_LINE,
    BRULION_DRAW_EL_ARROW,
    BRULION_DRAW_EL_TEXT
} BrulionDrawElementKind;

typedef struct BrulionDrawVecPoint {
    double x;
    double y;
    double pressure;
} BrulionDrawVecPoint;

typedef struct BrulionDrawElement {
    char id[64];
    BrulionDrawElementKind kind;
    double x;
    double y;
    double width;
    double height;
    BrulionDrawVecPoint *points;
    size_t point_count;
    char stroke_color[16];
    char bg_color[16];
    double stroke_width;
    int opacity;
    double angle;
    char *text;
} BrulionDrawElement;

typedef struct BrulionDrawSnapshot {
    BrulionDrawElement *elements;
    size_t count;
} BrulionDrawSnapshot;

typedef struct BrulionDrawDoc {
    BrulionDrawElement *elements;
    size_t count;
    size_t cap;
    char background[16];
    char selected_id[64];
    uint64_t next_id;
    bool dirty;

    BrulionDrawSnapshot undo_stack[BRULION_DRAW_MAX_UNDO];
    size_t undo_count;
    BrulionDrawSnapshot redo_stack[BRULION_DRAW_MAX_UNDO];
    size_t redo_count;
} BrulionDrawDoc;

void brulion_draw_doc_init(BrulionDrawDoc *doc, const char *background_hex);
void brulion_draw_doc_free(BrulionDrawDoc *doc);
void brulion_draw_doc_clear(BrulionDrawDoc *doc, bool record_undo);
const char *brulion_draw_element_kind_str(BrulionDrawElementKind kind);

BrulionDrawElement *brulion_draw_doc_add_freedraw(
    BrulionDrawDoc *doc,
    const BrulionDrawVecPoint *abs_points,
    size_t point_count,
    const char *stroke_color,
    double stroke_width
);
BrulionDrawElement *brulion_draw_doc_add_rect(
    BrulionDrawDoc *doc,
    double x,
    double y,
    double width,
    double height,
    const char *stroke_color,
    const char *bg_color,
    double stroke_width
);
BrulionDrawElement *brulion_draw_doc_add_ellipse(
    BrulionDrawDoc *doc,
    double x,
    double y,
    double width,
    double height,
    const char *stroke_color,
    const char *bg_color,
    double stroke_width
);
BrulionDrawElement *brulion_draw_doc_add_line(
    BrulionDrawDoc *doc,
    double x1,
    double y1,
    double x2,
    double y2,
    const char *stroke_color,
    double stroke_width
);
BrulionDrawElement *brulion_draw_doc_add_arrow(
    BrulionDrawDoc *doc,
    double x1,
    double y1,
    double x2,
    double y2,
    const char *stroke_color,
    double stroke_width
);
BrulionDrawElement *brulion_draw_doc_add_text(
    BrulionDrawDoc *doc,
    double x,
    double y,
    const char *text,
    const char *stroke_color,
    double stroke_width
);

BrulionDrawElement *brulion_draw_doc_find_by_id(BrulionDrawDoc *doc, const char *id);
BrulionDrawElement *brulion_draw_doc_select_at(BrulionDrawDoc *doc, double x, double y);
bool brulion_draw_doc_move_selected(BrulionDrawDoc *doc, double dx, double dy);
bool brulion_draw_doc_delete_selected(BrulionDrawDoc *doc);
bool brulion_draw_doc_undo(BrulionDrawDoc *doc);
bool brulion_draw_doc_redo(BrulionDrawDoc *doc);

/** Serializes canonical Brulion `.drawing.json` v1 (`{"version":1,...}`). Caller frees with `free()`. */
char *brulion_draw_doc_serialize_v1(const BrulionDrawDoc *doc);

/** Serializes Excalidraw v2 JSON (`{"type":"excalidraw","version":2,...}`). Caller frees with `free()`. */
char *brulion_draw_doc_serialize_excalidraw_v2(const BrulionDrawDoc *doc);

/** Loads either `.drawing.json` v1 or Excalidraw v2 JSON (ignoring `isDeleted:true`). */
bool brulion_draw_doc_load_json(
    BrulionDrawDoc *doc,
    const char *json,
    char *err_buf,
    size_t err_cap
);

/* =========================================================================
 * 5. Localized EN/PL/DE Fail-Closed Error Formatters
 * ========================================================================= */

/** Formats localized PTY error into `out_buf`. */
void brulion_wave3_format_pty_error(
    const char *locale,
    const char *code,
    const char *raw_msg,
    char *out_buf,
    size_t out_cap
);

/** Formats localized Extension ViewTree / sandbox error into `out_buf`. */
void brulion_wave3_format_ext_error(
    const char *locale,
    const char *code,
    const char *raw_msg,
    char *out_buf,
    size_t out_cap
);

/** Formats localized Canvas save / conflict error into `out_buf`. */
void brulion_wave3_format_canvas_error(
    const char *locale,
    const char *code,
    const char *raw_msg,
    char *out_buf,
    size_t out_cap
);

#ifdef __cplusplus
}
#endif

#endif /* BRULION_WAVE3_MODELS_H */

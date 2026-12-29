/*
 * Brulion Linux GTK4 Shell — Wave 3 Pure C11 Models & Parsers
 */

#if !defined(_POSIX_C_SOURCE) && !defined(_WIN32)
#define _POSIX_C_SOURCE 200809L
#endif

#include "brulion_views.h"

#include <ctype.h>
#include <inttypes.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifndef G_PI
#define G_PI 3.14159265358979323846
#endif

/* =========================================================================
 * Internal helpers
 * ========================================================================= */

static double clamp_d(double v, double lo, double hi) {
    if (v < lo) return lo;
    if (v > hi) return hi;
    return v;
}

static bool has_control_chars(const char *s) {
    if (s == NULL) {
        return false;
    }
    for (const unsigned char *p = (const unsigned char *)s; *p != '\0'; ++p) {
        if (*p < 0x20u || *p == 0x7Fu) {
            return true;
        }
    }
    return false;
}

static bool append_json_f64(GString *out, double val) {
    if (out == NULL || !isfinite(val) || fabs(val) > 10000000.0) {
        return false;
    }
    if (val == 0.0) {
        val = 0.0;
    }
    char buf[G_ASCII_DTOSTR_BUF_SIZE + 16];
    char *res = g_ascii_formatd(buf, sizeof(buf), "%.4f", val);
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

static void append_json_str(GString *out, const char *s) {
    g_string_append_c(out, '"');
    char *esc = brulion_gtk_json_escape(s != NULL ? s : "");
    if (esc != NULL) {
        g_string_append(out, esc);
        free(esc);
    }
    g_string_append_c(out, '"');
}

/* =========================================================================
 * 1. Clamped Pan/Zoom Viewport & Canvas / Graph Helpers
 * ========================================================================= */

void brulion_viewport_init(BrulionViewportState *vp) {
    if (vp == NULL) {
        return;
    }
    vp->pan_x = 0.0;
    vp->pan_y = 0.0;
    vp->zoom = BRULION_VIEWPORT_DEFAULT_ZOOM;
}

void brulion_viewport_reset(BrulionViewportState *vp) {
    brulion_viewport_init(vp);
}

void brulion_viewport_pan_by(BrulionViewportState *vp, double dx, double dy) {
    if (vp == NULL) {
        return;
    }
    if (isfinite(dx)) {
        vp->pan_x = clamp_d(vp->pan_x + dx, -100000.0, 100000.0);
    }
    if (isfinite(dy)) {
        vp->pan_y = clamp_d(vp->pan_y + dy, -100000.0, 100000.0);
    }
}

void brulion_viewport_set_zoom(BrulionViewportState *vp, double zoom) {
    if (vp == NULL || !isfinite(zoom)) {
        return;
    }
    vp->zoom = clamp_d(zoom, BRULION_VIEWPORT_MIN_ZOOM, BRULION_VIEWPORT_MAX_ZOOM);
}

void brulion_viewport_zoom_by(BrulionViewportState *vp, double delta) {
    if (vp == NULL || !isfinite(delta)) {
        return;
    }
    double cur = (isfinite(vp->zoom) && vp->zoom > 0.0) ? vp->zoom : BRULION_VIEWPORT_DEFAULT_ZOOM;
    brulion_viewport_set_zoom(vp, cur + delta);
}

void brulion_viewport_world_to_screen(
    const BrulionViewportState *vp,
    double wx,
    double wy,
    double *out_sx,
    double *out_sy
) {
    double z = (vp != NULL && isfinite(vp->zoom) && vp->zoom > 0.0) ? vp->zoom : 1.0;
    double px = (vp != NULL && isfinite(vp->pan_x)) ? vp->pan_x : 0.0;
    double py = (vp != NULL && isfinite(vp->pan_y)) ? vp->pan_y : 0.0;
    if (out_sx != NULL) {
        *out_sx = wx * z + px;
    }
    if (out_sy != NULL) {
        *out_sy = wy * z + py;
    }
}

void brulion_viewport_screen_to_world(
    const BrulionViewportState *vp,
    double sx,
    double sy,
    double *out_wx,
    double *out_wy
) {
    double z = (vp != NULL && isfinite(vp->zoom) && vp->zoom > 0.0) ? vp->zoom : 1.0;
    double px = (vp != NULL && isfinite(vp->pan_x)) ? vp->pan_x : 0.0;
    double py = (vp != NULL && isfinite(vp->pan_y)) ? vp->pan_y : 0.0;
    if (out_wx != NULL) {
        *out_wx = (sx - px) / z;
    }
    if (out_wy != NULL) {
        *out_wy = (sy - py) / z;
    }
}

bool brulion_canvas_is_safe_url(const char *url) {
    if (url == NULL) {
        return false;
    }
    if (has_control_chars(url)) {
        return false;
    }
    while (*url == ' ' || *url == '\t') {
        url++;
    }
    size_t len = strlen(url);
    while (len > 0u && (url[len - 1u] == ' ' || url[len - 1u] == '\t')) {
        len--;
    }
    if (len == 0u || len > 8192u) {
        return false;
    }

    size_t colon = SIZE_MAX;
    for (size_t i = 0u; i < len; ++i) {
        char c = url[i];
        if (c == ':') {
            colon = i;
            break;
        }
        if (c == '/' || c == '?' || c == '#') {
            break;
        }
    }
    if (colon == SIZE_MAX) {
        return true;
    }
    if (colon == 0u || colon >= 32u) {
        return false;
    }
    char scheme[32];
    size_t slen = 0u;
    for (size_t i = 0u; i < colon; ++i) {
        if (url[i] == ' ') {
            continue;
        }
        scheme[slen++] = (char)tolower((unsigned char)url[i]);
    }
    scheme[slen] = '\0';
    return strcmp(scheme, "http") == 0
        || strcmp(scheme, "https") == 0
        || strcmp(scheme, "mailto") == 0;
}

bool brulion_canvas_is_safe_file_path(const char *path) {
    if (path == NULL || path[0] == '\0' || path[0] == '/' || path[0] == '\\') {
        return false;
    }
    if (has_control_chars(path) || strchr(path, '\\') != NULL) {
        return false;
    }
    const char *p = path;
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

const char *brulion_canvas_normalize_kind(const char *raw) {
    if (raw == NULL) {
        return "text";
    }
    if (g_ascii_strcasecmp(raw, "file") == 0) {
        return "file";
    }
    if (g_ascii_strcasecmp(raw, "link") == 0) {
        return "link";
    }
    if (g_ascii_strcasecmp(raw, "group") == 0) {
        return "group";
    }
    return "text";
}

void brulion_graph_compute_layout(
    size_t node_count,
    double center_x,
    double center_y,
    double radius,
    double *out_xs,
    double *out_ys
) {
    if (node_count == 0u || out_xs == NULL || out_ys == NULL) {
        return;
    }
    if (node_count == 1u) {
        out_xs[0] = center_x;
        out_ys[0] = center_y;
        return;
    }
    double r = radius > 30.0 ? radius : 90.0;
    double scaled_r = (double)node_count * 16.0;
    if (scaled_r > r) {
        r = scaled_r;
    }
    for (size_t i = 0u; i < node_count; ++i) {
        double ang = ((double)i * 2.0 * G_PI) / (double)node_count - G_PI * 0.5;
        out_xs[i] = center_x + cos(ang) * r;
        out_ys[i] = center_y + sin(ang) * r;
    }
}

size_t brulion_graph_hit_test(
    const double *world_xs,
    const double *world_ys,
    size_t node_count,
    const BrulionViewportState *vp,
    double screen_x,
    double screen_y,
    double hit_radius_screen
) {
    if (world_xs == NULL || world_ys == NULL || node_count == 0u
        || !isfinite(screen_x) || !isfinite(screen_y)) {
        return SIZE_MAX;
    }
    double r = hit_radius_screen > 4.0 ? hit_radius_screen : 26.0;
    double best_d2 = r * r;
    size_t best_idx = SIZE_MAX;
    for (size_t i = 0u; i < node_count; ++i) {
        double sx = 0.0, sy = 0.0;
        brulion_viewport_world_to_screen(vp, world_xs[i], world_ys[i], &sx, &sy);
        double dx = screen_x - sx;
        double dy = screen_y - sy;
        double d2 = dx * dx + dy * dy;
        if (d2 <= best_d2) {
            best_d2 = d2;
            best_idx = i;
        }
    }
    return best_idx;
}

/* =========================================================================
 * 2. Declarative Extension ViewTree Bounded Decoder
 * ========================================================================= */

bool brulion_viewtree_is_safe_link(const char *target) {
    if (target == NULL || target[0] == '\0' || has_control_chars(target)) {
        return false;
    }
    while (*target == ' ' || *target == '\t') {
        target++;
    }
    if (*target == '\0') {
        return false;
    }
    if (strchr(target, ':') != NULL) {
        if (!brulion_canvas_is_safe_url(target)) {
            return false;
        }
        return g_ascii_strncasecmp(target, "https://", 8) == 0
            || g_ascii_strncasecmp(target, "http://", 7) == 0
            || g_ascii_strncasecmp(target, "mailto:", 7) == 0;
    }
    return brulion_canvas_is_safe_file_path(target);
}

static void vt_node_free(BrulionViewTreeNode *n) {
    if (n == NULL) {
        return;
    }
    g_free(n->id);
    g_free(n->text);
    g_free(n->title);
    g_free(n->value);
    g_free(n->placeholder);
    g_free(n->tone);
    g_free(n->action_id);
    g_free(n->target);
    g_free(n->args_json);
    g_free(n->ext_id);
    for (size_t i = 0u; i < n->child_count; ++i) {
        vt_node_free(n->children[i]);
    }
    free(n->children);
    free(n);
}

void brulion_viewtree_doc_free(BrulionViewTreeDoc *doc) {
    if (doc == NULL) {
        return;
    }
    g_free(doc->ext_id);
    g_free(doc->view_id);
    g_free(doc->title);
    vt_node_free(doc->root);
    memset(doc, 0, sizeof(*doc));
}

static BrulionViewTreeNodeKind vt_parse_kind(const char *raw) {
    if (raw == NULL) {
        return BRULION_VT_UNKNOWN;
    }
    if (g_ascii_strcasecmp(raw, "column") == 0 || g_ascii_strcasecmp(raw, "col") == 0) return BRULION_VT_COLUMN;
    if (g_ascii_strcasecmp(raw, "row") == 0) return BRULION_VT_ROW;
    if (g_ascii_strcasecmp(raw, "card") == 0) return BRULION_VT_CARD;
    if (g_ascii_strcasecmp(raw, "grid") == 0) return BRULION_VT_GRID;
    if (g_ascii_strcasecmp(raw, "heading") == 0) return BRULION_VT_HEADING;
    if (g_ascii_strcasecmp(raw, "text") == 0) return BRULION_VT_TEXT;
    if (g_ascii_strcasecmp(raw, "button") == 0) return BRULION_VT_BUTTON;
    if (g_ascii_strcasecmp(raw, "input") == 0) return BRULION_VT_INPUT;
    if (g_ascii_strcasecmp(raw, "toggle") == 0) return BRULION_VT_TOGGLE;
    if (g_ascii_strcasecmp(raw, "list") == 0) return BRULION_VT_LIST;
    if (g_ascii_strcasecmp(raw, "badge") == 0) return BRULION_VT_BADGE;
    if (g_ascii_strcasecmp(raw, "divider") == 0) return BRULION_VT_DIVIDER;
    if (g_ascii_strcasecmp(raw, "link") == 0) return BRULION_VT_LINK;
    if (g_ascii_strcasecmp(raw, "open") == 0) return BRULION_VT_OPEN;
    if (g_ascii_strcasecmp(raw, "check") == 0) return BRULION_VT_CHECK;
    if (g_ascii_strcasecmp(raw, "stats") == 0) return BRULION_VT_STATS;
    if (g_ascii_strcasecmp(raw, "empty") == 0) return BRULION_VT_EMPTY;
    if (g_ascii_strcasecmp(raw, "progress") == 0) return BRULION_VT_PROGRESS;
    if (g_ascii_strcasecmp(raw, "markdown") == 0) return BRULION_VT_MARKDOWN;
    return BRULION_VT_UNKNOWN;
}

static const char *vt_get_str2(const BrulionJsonValue *obj, const char *k1, const char *k2) {
    const BrulionJsonValue *v = brulion_json_get(obj, k1);
    if (v != NULL && v->kind == BRULION_JSON_STRING && v->u.str_val != NULL) {
        return v->u.str_val;
    }
    if (k2 != NULL) {
        v = brulion_json_get(obj, k2);
        if (v != NULL && v->kind == BRULION_JSON_STRING && v->u.str_val != NULL) {
            return v->u.str_val;
        }
    }
    return "";
}

static const char *vt_get_str4(
    const BrulionJsonValue *obj,
    const char *k1,
    const char *k2,
    const char *k3,
    const char *k4
) {
    const char *keys[4] = { k1, k2, k3, k4 };
    for (size_t i = 0u; i < 4u; ++i) {
        if (keys[i] == NULL) {
            continue;
        }
        const BrulionJsonValue *v = brulion_json_get(obj, keys[i]);
        if (v != NULL && v->kind == BRULION_JSON_STRING && v->u.str_val != NULL && v->u.str_val[0] != '\0') {
            return v->u.str_val;
        }
    }
    return "";
}

static BrulionViewTreeNode *vt_alloc_node(
    BrulionViewTreeNodeKind kind,
    const char *id,
    const char *ext_id,
    size_t depth
) {
    BrulionViewTreeNode *n = (BrulionViewTreeNode *)calloc(1u, sizeof(BrulionViewTreeNode));
    if (n == NULL) {
        return NULL;
    }
    n->kind = kind;
    n->id = g_strdup(id != NULL ? id : "");
    n->text = g_strdup("");
    n->title = g_strdup("");
    n->value = g_strdup("");
    n->placeholder = g_strdup("");
    n->tone = g_strdup("");
    n->action_id = g_strdup("");
    n->target = g_strdup("");
    n->args_json = g_strdup("{}");
    n->ext_id = g_strdup(ext_id != NULL ? ext_id : "");
    n->depth = depth;
    n->numeric_max = 1.0;
    return n;
}

static bool vt_push_child(BrulionViewTreeNode *parent, BrulionViewTreeNode *child) {
    if (parent == NULL || child == NULL) {
        return false;
    }
    BrulionViewTreeNode **grown = (BrulionViewTreeNode **)realloc(
        parent->children,
        (parent->child_count + 1u) * sizeof(BrulionViewTreeNode *)
    );
    if (grown == NULL) {
        return false;
    }
    parent->children = grown;
    parent->children[parent->child_count++] = child;
    return true;
}

static bool vt_set_fail(BrulionViewTreeDoc *doc, const char *code, const char *msg) {
    doc->ok = false;
    (void)snprintf(doc->error_code, sizeof(doc->error_code), "%s", code != NULL ? code : "view_tree_error");
    (void)snprintf(doc->error_message, sizeof(doc->error_message), "%s", msg != NULL ? msg : "Extension ViewTree error");
    return false;
}

static BrulionViewTreeNode *vt_parse_node_rec(
    const BrulionJsonValue *el,
    const char *ext_id,
    size_t depth,
    size_t *counter,
    BrulionViewTreeDoc *doc
) {
    if (depth > BRULION_VIEWTREE_MAX_DEPTH) {
        (void)vt_set_fail(
            doc,
            "view_tree_max_depth_exceeded",
            "Extension ViewTree exceeded maximum nesting depth (16)."
        );
        return NULL;
    }
    if (el == NULL || el->kind != BRULION_JSON_OBJECT) {
        (void)vt_set_fail(doc, "view_tree_invalid_node", "ViewTree node must be a JSON object.");
        return NULL;
    }
    if (*counter >= BRULION_VIEWTREE_MAX_NODES) {
        (void)vt_set_fail(
            doc,
            "view_tree_max_nodes_exceeded",
            "Extension ViewTree exceeded maximum node count (512)."
        );
        return NULL;
    }

    (*counter)++;
    const char *raw_type = vt_get_str2(el, "type", "kind");
    BrulionViewTreeNodeKind kind = vt_parse_kind(raw_type);
    const char *raw_id = vt_get_str2(el, "id", NULL);
    char gen_id[32];
    if (raw_id[0] == '\0') {
        (void)snprintf(gen_id, sizeof(gen_id), "vt-%zu", *counter);
        raw_id = gen_id;
    }

    BrulionViewTreeNode *node = vt_alloc_node(kind, raw_id, ext_id, depth);
    if (node == NULL) {
        (void)vt_set_fail(doc, "out_of_memory", "Out of memory decoding Extension ViewTree.");
        return NULL;
    }

    g_free(node->text);
    node->text = g_strdup(vt_get_str4(el, "text", "label", "content", NULL));
    g_free(node->title);
    node->title = g_strdup(vt_get_str2(el, "title", NULL));
    g_free(node->placeholder);
    node->placeholder = g_strdup(vt_get_str2(el, "placeholder", NULL));
    g_free(node->tone);
    node->tone = g_strdup(vt_get_str2(el, "tone", NULL));
    g_free(node->action_id);
    node->action_id = g_strdup(vt_get_str4(el, "action", "command", "onClick", "actionId"));
    g_free(node->target);
    node->target = g_strdup(vt_get_str4(el, "target", "href", "page", "url"));
    if (node->target[0] == '\0') {
        g_free(node->target);
        node->target = g_strdup(vt_get_str2(el, "view", NULL));
    }

    const BrulionJsonValue *val_el = brulion_json_get(el, "value");
    if (val_el != NULL) {
        if (val_el->kind == BRULION_JSON_STRING && val_el->u.str_val != NULL) {
            g_free(node->value);
            node->value = g_strdup(val_el->u.str_val);
        } else if (val_el->kind == BRULION_JSON_NUMBER && isfinite(val_el->u.num_val)) {
            node->numeric_value = val_el->u.num_val;
            char numbuf[64];
            (void)snprintf(numbuf, sizeof(numbuf), "%.2f", val_el->u.num_val);
            g_free(node->value);
            node->value = g_strdup(numbuf);
        } else if (val_el->kind == BRULION_JSON_BOOL) {
            node->checked = val_el->u.bool_val;
        }
    }
    const BrulionJsonValue *chk_el = brulion_json_get(el, "checked");
    if (chk_el != NULL && chk_el->kind == BRULION_JSON_BOOL) {
        node->checked = chk_el->u.bool_val;
    } else {
        const BrulionJsonValue *en_el = brulion_json_get(el, "enabled");
        if (en_el != NULL && en_el->kind == BRULION_JSON_BOOL) {
            node->checked = en_el->u.bool_val;
        }
    }
    double max_v = brulion_json_as_number(brulion_json_get(el, "max"), 1.0);
    node->numeric_max = (isfinite(max_v) && max_v > 0.0) ? max_v : 1.0;

    const BrulionJsonValue *args_el = brulion_json_get(el, "args");
    if (args_el != NULL && args_el->kind == BRULION_JSON_STRING && args_el->u.str_val != NULL) {
        g_free(node->args_json);
        node->args_json = g_strdup(args_el->u.str_val);
    }

    if (kind == BRULION_VT_LINK && node->target[0] != '\0' && !brulion_viewtree_is_safe_link(node->target)) {
        vt_node_free(node);
        (void)vt_set_fail(
            doc,
            "view_tree_unsafe_link",
            "Extension ViewTree link target blocked by security policy."
        );
        return NULL;
    }

    const BrulionJsonValue *kids = brulion_json_get(el, "children");
    if (kids != NULL && kids->kind == BRULION_JSON_ARRAY) {
        if (kids->u.arr.len > BRULION_VIEWTREE_MAX_CHILDREN) {
            vt_node_free(node);
            (void)vt_set_fail(
                doc,
                "view_tree_max_children_exceeded",
                "Extension ViewTree node exceeded maximum child count (128)."
            );
            return NULL;
        }
        for (size_t i = 0u; i < kids->u.arr.len; ++i) {
            BrulionViewTreeNode *child = vt_parse_node_rec(
                kids->u.arr.items[i],
                ext_id,
                depth + 1u,
                counter,
                doc
            );
            if (child == NULL) {
                vt_node_free(node);
                return NULL;
            }
            if (!vt_push_child(node, child)) {
                vt_node_free(child);
                vt_node_free(node);
                (void)vt_set_fail(doc, "out_of_memory", "Out of memory appending ViewTree child.");
                return NULL;
            }
        }
    } else {
        const BrulionJsonValue *items = brulion_json_get(el, "items");
        if (items != NULL && items->kind == BRULION_JSON_ARRAY) {
            if (items->u.arr.len > BRULION_VIEWTREE_MAX_CHILDREN) {
                vt_node_free(node);
                (void)vt_set_fail(
                    doc,
                    "view_tree_max_children_exceeded",
                    "Extension ViewTree node exceeded maximum item count (128)."
                );
                return NULL;
            }
            for (size_t i = 0u; i < items->u.arr.len; ++i) {
                const BrulionJsonValue *it = items->u.arr.items[i];
                BrulionViewTreeNode *child = NULL;
                if (it != NULL && it->kind == BRULION_JSON_OBJECT) {
                    child = vt_parse_node_rec(it, ext_id, depth + 1u, counter, doc);
                } else if (it != NULL && it->kind == BRULION_JSON_STRING && it->u.str_val != NULL) {
                    if (*counter >= BRULION_VIEWTREE_MAX_NODES) {
                        vt_node_free(node);
                        (void)vt_set_fail(
                            doc,
                            "view_tree_max_nodes_exceeded",
                            "Extension ViewTree exceeded maximum node count (512)."
                        );
                        return NULL;
                    }
                    (*counter)++;
                    char tid[32];
                    (void)snprintf(tid, sizeof(tid), "vt-%zu", *counter);
                    child = vt_alloc_node(BRULION_VT_TEXT, tid, ext_id, depth + 1u);
                    if (child != NULL) {
                        g_free(child->text);
                        child->text = g_strdup(it->u.str_val);
                    }
                }
                if (child == NULL) {
                    vt_node_free(node);
                    return NULL;
                }
                if (!vt_push_child(node, child)) {
                    vt_node_free(child);
                    vt_node_free(node);
                    return NULL;
                }
            }
        }
    }

    return node;
}

static bool vt_decode_blood_view_result(
    const BrulionJsonValue *root,
    const char *default_ext_id,
    const char *default_view_id,
    BrulionViewTreeDoc *doc
) {
    const char *ext_id = vt_get_str2(root, "ext_id", "extId");
    if (ext_id[0] == '\0') ext_id = default_ext_id != NULL ? default_ext_id : "";
    const char *view_id = vt_get_str2(root, "view_id", "viewId");
    if (view_id[0] == '\0') view_id = default_view_id != NULL ? default_view_id : "";
    const char *title = vt_get_str2(root, "title", NULL);
    if (title[0] == '\0') title = view_id;

    size_t counter = 1u;
    BrulionViewTreeNode *col = vt_alloc_node(BRULION_VT_COLUMN, "vt-root", ext_id, 0u);
    if (col == NULL) {
        return vt_set_fail(doc, "out_of_memory", "Out of memory.");
    }
    g_free(col->title);
    col->title = g_strdup(title);

    BrulionViewTreeNode *hdr = vt_alloc_node(BRULION_VT_HEADING, "vt-title", ext_id, 1u);
    if (hdr != NULL) {
        counter++;
        g_free(hdr->text);
        hdr->text = g_strdup(title);
        (void)vt_push_child(col, hdr);
    }

    const BrulionJsonValue *stats = brulion_json_get(root, "stats");
    if (stats != NULL && stats->kind == BRULION_JSON_ARRAY && stats->u.arr.len > 0u) {
        BrulionViewTreeNode *row = vt_alloc_node(BRULION_VT_ROW, "vt-stats", ext_id, 1u);
        if (row != NULL) {
            counter++;
            for (size_t i = 0u; i < stats->u.arr.len && counter < BRULION_VIEWTREE_MAX_NODES; ++i) {
                const BrulionJsonValue *sv = stats->u.arr.items[i];
                if (sv == NULL || sv->kind != BRULION_JSON_OBJECT) {
                    continue;
                }
                char bid[32];
                (void)snprintf(bid, sizeof(bid), "vt-stat-%zu", i + 1u);
                BrulionViewTreeNode *badge = vt_alloc_node(BRULION_VT_BADGE, bid, ext_id, 2u);
                if (badge == NULL) {
                    continue;
                }
                counter++;
                g_free(badge->text);
                badge->text = g_strdup(vt_get_str2(sv, "label", NULL));
                g_free(badge->value);
                badge->value = g_strdup(vt_get_str2(sv, "value", NULL));
                (void)vt_push_child(row, badge);
            }
            (void)vt_push_child(col, row);
        }
    }

    const BrulionJsonValue *rows = brulion_json_get(root, "rows");
    if (rows != NULL && rows->kind == BRULION_JSON_ARRAY && rows->u.arr.len > 0u) {
        BrulionViewTreeNode *list = vt_alloc_node(BRULION_VT_LIST, "vt-rows", ext_id, 1u);
        if (list != NULL) {
            counter++;
            for (size_t i = 0u; i < rows->u.arr.len && counter < BRULION_VIEWTREE_MAX_NODES; ++i) {
                const BrulionJsonValue *rv = rows->u.arr.items[i];
                if (rv == NULL || rv->kind != BRULION_JSON_STRING || rv->u.str_val == NULL || rv->u.str_val[0] == '\0') {
                    continue;
                }
                char rid[32];
                (void)snprintf(rid, sizeof(rid), "vt-row-%zu", i + 1u);
                BrulionViewTreeNode *txt = vt_alloc_node(BRULION_VT_TEXT, rid, ext_id, 2u);
                if (txt == NULL) {
                    continue;
                }
                counter++;
                g_free(txt->text);
                txt->text = g_strdup(rv->u.str_val);
                (void)vt_push_child(list, txt);
            }
            (void)vt_push_child(col, list);
        }
    }

    if (col->child_count <= 1u) {
        BrulionViewTreeNode *emp = vt_alloc_node(BRULION_VT_EMPTY, "vt-empty", ext_id, 1u);
        if (emp != NULL) {
            counter++;
            g_free(emp->text);
            emp->text = g_strdup("No items reported by this extension view.");
            (void)vt_push_child(col, emp);
        }
    }

    doc->ok = true;
    doc->ext_id = g_strdup(ext_id);
    doc->view_id = g_strdup(view_id);
    doc->title = g_strdup(title);
    doc->root = col;
    doc->total_nodes = counter;
    return true;
}

bool brulion_viewtree_decode(
    const char *json,
    const char *default_ext_id,
    const char *default_view_id,
    BrulionViewTreeDoc *out_doc
) {
    if (out_doc == NULL) {
        return false;
    }
    memset(out_doc, 0, sizeof(*out_doc));
    if (json == NULL || json[0] == '\0') {
        return vt_set_fail(out_doc, "view_tree_empty", "Extension view payload is empty.");
    }

    BrulionJsonValue *owned = brulion_json_parse(json);
    if (owned == NULL || owned->kind != BRULION_JSON_OBJECT) {
        brulion_json_free(owned);
        return vt_set_fail(out_doc, "view_tree_malformed_json", "Malformed extension ViewTree JSON.");
    }

    /* Unwrap up to 4 result_json / result envelopes */
    const BrulionJsonValue *cur = owned;
    for (int hop = 0; hop < 4 && cur != NULL && cur->kind == BRULION_JSON_OBJECT; ++hop) {
        const BrulionJsonValue *rj = brulion_json_get(cur, "result_json");
        if (rj != NULL && rj->kind == BRULION_JSON_STRING && rj->u.str_val != NULL && rj->u.str_val[0] != '\0') {
            BrulionJsonValue *next = brulion_json_parse(rj->u.str_val);
            if (next != NULL && next->kind == BRULION_JSON_OBJECT) {
                brulion_json_free(owned);
                owned = next;
                cur = owned;
                continue;
            }
            brulion_json_free(next);
        }
        const BrulionJsonValue *res = brulion_json_get(cur, "result");
        if (res != NULL && res->kind == BRULION_JSON_OBJECT) {
            cur = res;
            continue;
        }
        break;
    }

    if (brulion_json_get(cur, "type") == NULL
        && (brulion_json_get(cur, "stats") != NULL || brulion_json_get(cur, "rows") != NULL)) {
        bool ok = vt_decode_blood_view_result(cur, default_ext_id, default_view_id, out_doc);
        brulion_json_free(owned);
        return ok;
    }

    const char *ext_id = vt_get_str2(cur, "ext_id", "extId");
    if (ext_id[0] == '\0') ext_id = default_ext_id != NULL ? default_ext_id : "";
    const char *view_id = vt_get_str2(cur, "view_id", "viewId");
    if (view_id[0] == '\0') view_id = default_view_id != NULL ? default_view_id : "";
    const char *doc_title = vt_get_str2(cur, "title", NULL);

    const BrulionJsonValue *tree_root = cur;
    if (brulion_json_get(tree_root, "type") == NULL) {
        const BrulionJsonValue *t = brulion_json_get(tree_root, "tree");
        const BrulionJsonValue *v = brulion_json_get(tree_root, "view");
        if (t != NULL && t->kind == BRULION_JSON_OBJECT) {
            tree_root = t;
        } else if (v != NULL && v->kind == BRULION_JSON_OBJECT) {
            tree_root = v;
        }
    }

    size_t counter = 0u;
    BrulionViewTreeNode *parsed = vt_parse_node_rec(tree_root, ext_id, 0u, &counter, out_doc);
    if (parsed == NULL) {
        brulion_json_free(owned);
        return false;
    }

    out_doc->ok = true;
    out_doc->ext_id = g_strdup(ext_id);
    out_doc->view_id = g_strdup(view_id);
    out_doc->title = g_strdup(
        doc_title[0] != '\0'
            ? doc_title
            : (parsed->title[0] != '\0' ? parsed->title : (parsed->text[0] != '\0' ? parsed->text : view_id))
    );
    out_doc->root = parsed;
    out_doc->total_nodes = counter;
    brulion_json_free(owned);
    return true;
}

/* =========================================================================
 * 3. Unified Git Diff Parser
 * ========================================================================= */

void brulion_git_diff_free(BrulionDiffDoc *doc) {
    if (doc == NULL) {
        return;
    }
    for (size_t i = 0u; i < doc->file_count; ++i) {
        g_free(doc->files[i].old_path);
        g_free(doc->files[i].new_path);
        for (size_t j = 0u; j < doc->files[i].line_count; ++j) {
            g_free(doc->files[i].lines[j].text);
        }
        free(doc->files[i].lines);
    }
    free(doc->files);
    memset(doc, 0, sizeof(*doc));
}

static bool diff_push_line(
    BrulionDiffFile *f,
    BrulionDiffLineKind kind,
    int old_line,
    int new_line,
    char prefix,
    const char *text
) {
    BrulionDiffLine *grown = (BrulionDiffLine *)realloc(
        f->lines,
        (f->line_count + 1u) * sizeof(BrulionDiffLine)
    );
    if (grown == NULL) {
        return false;
    }
    f->lines = grown;
    BrulionDiffLine *dl = &f->lines[f->line_count++];
    dl->kind = kind;
    dl->old_line = old_line;
    dl->new_line = new_line;
    dl->prefix = prefix;
    dl->text = g_strdup(text != NULL ? text : "");
    return true;
}

static BrulionDiffFile *diff_push_file(BrulionDiffDoc *doc) {
    BrulionDiffFile *grown = (BrulionDiffFile *)realloc(
        doc->files,
        (doc->file_count + 1u) * sizeof(BrulionDiffFile)
    );
    if (grown == NULL) {
        return NULL;
    }
    doc->files = grown;
    BrulionDiffFile *f = &doc->files[doc->file_count++];
    memset(f, 0, sizeof(*f));
    f->old_path = g_strdup("");
    f->new_path = g_strdup("");
    (void)snprintf(f->status, sizeof(f->status), "modified");
    return f;
}

static void parse_hunk_starts(const char *line, int *out_old, int *out_new) {
    *out_old = 1;
    *out_new = 1;
    const char *minus = strchr(line, '-');
    if (minus != NULL) {
        *out_old = (int)strtol(minus + 1, NULL, 10);
    }
    const char *plus = strchr(line, '+');
    if (plus != NULL) {
        *out_new = (int)strtol(plus + 1, NULL, 10);
    }
}

static const char *strip_ab_prefix(const char *p, const char *prefix) {
    if (p == NULL) {
        return "";
    }
    size_t n = strlen(prefix);
    return strncmp(p, prefix, n) == 0 ? p + n : p;
}

bool brulion_git_diff_parse(const char *unified_diff_or_json, BrulionDiffDoc *out_doc) {
    if (out_doc == NULL) {
        return false;
    }
    memset(out_doc, 0, sizeof(*out_doc));
    if (unified_diff_or_json == NULL || unified_diff_or_json[0] == '\0') {
        return true;
    }

    char *extracted = NULL;
    const char *src = unified_diff_or_json;
    const char *trim = src;
    while (*trim == ' ' || *trim == '\t' || *trim == '\n' || *trim == '\r') {
        trim++;
    }
    if (*trim == '{') {
        BrulionJsonValue *root = brulion_json_parse(trim);
        if (root != NULL && root->kind == BRULION_JSON_OBJECT) {
            const char *p = brulion_json_as_string(brulion_json_get(root, "patch"), NULL);
            if (p == NULL) {
                p = brulion_json_as_string(brulion_json_get(root, "diff"), NULL);
            }
            if (p != NULL) {
                extracted = g_strdup(p);
                src = extracted;
            }
        }
        brulion_json_free(root);
    }

    BrulionDiffFile *cur = NULL;
    bool in_hunk = false;
    int cur_old = 0;
    int cur_new = 0;

    const char *p = src;
    while (*p != '\0') {
        const char *nl = strchr(p, '\n');
        size_t len = (nl != NULL) ? (size_t)(nl - p) : strlen(p);
        if (len > 0u && p[len - 1u] == '\r') {
            len--;
        }
        char *line = g_strndup(p, len);
        p = (nl != NULL) ? (nl + 1) : (p + strlen(p));

        if (g_str_has_prefix(line, "diff --git ")) {
            cur = diff_push_file(out_doc);
            in_hunk = false;
            if (cur != NULL) {
                const char *rest = line + strlen("diff --git ");
                const char *split = strstr(rest, " b/");
                if (split != NULL) {
                    char *op = g_strndup(rest, (gsize)(split - rest));
                    g_strstrip(op);
                    g_free(cur->old_path);
                    cur->old_path = g_strdup(strip_ab_prefix(op, "a/"));
                    g_free(op);
                    g_free(cur->new_path);
                    cur->new_path = g_strdup(split + 3);
                    g_strstrip(cur->new_path);
                } else {
                    g_free(cur->old_path);
                    cur->old_path = g_strdup(rest);
                    g_free(cur->new_path);
                    cur->new_path = g_strdup(rest);
                }
                (void)diff_push_line(cur, BRULION_DIFF_FILE_HEADER, 0, 0, '\0', line);
            }
        } else if (g_str_has_prefix(line, "new file mode")) {
            if (cur == NULL) cur = diff_push_file(out_doc);
            if (cur != NULL) {
                (void)snprintf(cur->status, sizeof(cur->status), "added");
                (void)diff_push_line(cur, BRULION_DIFF_META, 0, 0, '\0', line);
            }
        } else if (g_str_has_prefix(line, "deleted file mode")) {
            if (cur == NULL) cur = diff_push_file(out_doc);
            if (cur != NULL) {
                (void)snprintf(cur->status, sizeof(cur->status), "deleted");
                (void)diff_push_line(cur, BRULION_DIFF_META, 0, 0, '\0', line);
            }
        } else if (g_str_has_prefix(line, "--- ")) {
            if (cur == NULL) cur = diff_push_file(out_doc);
            if (cur != NULL) {
                const char *op = strip_ab_prefix(line + 4, "a/");
                if (cur->old_path[0] == '\0') {
                    g_free(cur->old_path);
                    cur->old_path = g_strdup(op);
                }
                if (strcmp(op, "/dev/null") == 0) {
                    (void)snprintf(cur->status, sizeof(cur->status), "added");
                }
                (void)diff_push_line(cur, BRULION_DIFF_META, 0, 0, '\0', line);
            }
        } else if (g_str_has_prefix(line, "+++ ")) {
            if (cur == NULL) cur = diff_push_file(out_doc);
            if (cur != NULL) {
                const char *np = strip_ab_prefix(line + 4, "b/");
                if (cur->new_path[0] == '\0') {
                    g_free(cur->new_path);
                    cur->new_path = g_strdup(np);
                }
                if (strcmp(np, "/dev/null") == 0) {
                    (void)snprintf(cur->status, sizeof(cur->status), "deleted");
                }
                (void)diff_push_line(cur, BRULION_DIFF_META, 0, 0, '\0', line);
            }
        } else if (g_str_has_prefix(line, "@@ ")) {
            if (cur == NULL) cur = diff_push_file(out_doc);
            if (cur != NULL) {
                in_hunk = true;
                cur->hunk_count++;
                parse_hunk_starts(line, &cur_old, &cur_new);
                (void)diff_push_line(cur, BRULION_DIFF_HUNK_HEADER, 0, 0, '\0', line);
            }
        } else if (in_hunk && cur != NULL) {
            if (line[0] == '+') {
                (void)diff_push_line(cur, BRULION_DIFF_ADDED, 0, cur_new++, '+', line + 1);
                cur->additions++;
                out_doc->total_additions++;
            } else if (line[0] == '-') {
                (void)diff_push_line(cur, BRULION_DIFF_REMOVED, cur_old++, 0, '-', line + 1);
                cur->deletions++;
                out_doc->total_deletions++;
            } else if (line[0] == ' ') {
                (void)diff_push_line(cur, BRULION_DIFF_CONTEXT, cur_old++, cur_new++, ' ', line + 1);
            } else if (line[0] == '\\') {
                (void)diff_push_line(cur, BRULION_DIFF_META, 0, 0, '\0', line);
            }
        } else if (cur != NULL && (g_str_has_prefix(line, "index ") || g_str_has_prefix(line, "Binary files "))) {
            (void)diff_push_line(cur, BRULION_DIFF_META, 0, 0, '\0', line);
        }

        g_free(line);
    }

    g_free(extracted);
    return true;
}

/* =========================================================================
 * 4. Excalidraw-Compatible Vector DrawingBoard Document
 * ========================================================================= */

const char *brulion_draw_element_kind_str(BrulionDrawElementKind kind) {
    switch (kind) {
        case BRULION_DRAW_EL_FREEDRAW:  return "freedraw";
        case BRULION_DRAW_EL_RECTANGLE: return "rectangle";
        case BRULION_DRAW_EL_ELLIPSE:   return "ellipse";
        case BRULION_DRAW_EL_DIAMOND:   return "diamond";
        case BRULION_DRAW_EL_LINE:      return "line";
        case BRULION_DRAW_EL_ARROW:     return "arrow";
        case BRULION_DRAW_EL_TEXT:      return "text";
        default:                        return "freedraw";
    }
}

static bool draw_parse_kind(const char *raw, BrulionDrawElementKind *out_kind) {
    if (raw == NULL || out_kind == NULL) {
        return false;
    }
    if (g_ascii_strcasecmp(raw, "freedraw") == 0)  { *out_kind = BRULION_DRAW_EL_FREEDRAW;  return true; }
    if (g_ascii_strcasecmp(raw, "rectangle") == 0) { *out_kind = BRULION_DRAW_EL_RECTANGLE; return true; }
    if (g_ascii_strcasecmp(raw, "ellipse") == 0)   { *out_kind = BRULION_DRAW_EL_ELLIPSE;   return true; }
    if (g_ascii_strcasecmp(raw, "diamond") == 0)   { *out_kind = BRULION_DRAW_EL_DIAMOND;   return true; }
    if (g_ascii_strcasecmp(raw, "line") == 0)      { *out_kind = BRULION_DRAW_EL_LINE;      return true; }
    if (g_ascii_strcasecmp(raw, "arrow") == 0)     { *out_kind = BRULION_DRAW_EL_ARROW;     return true; }
    if (g_ascii_strcasecmp(raw, "text") == 0)      { *out_kind = BRULION_DRAW_EL_TEXT;      return true; }
    return false;
}

static void draw_element_free_fields(BrulionDrawElement *el) {
    if (el == NULL) {
        return;
    }
    free(el->points);
    el->points = NULL;
    el->point_count = 0u;
    g_free(el->text);
    el->text = NULL;
}

static bool draw_element_clone(const BrulionDrawElement *src, BrulionDrawElement *dst) {
    *dst = *src;
    dst->points = NULL;
    dst->text = src->text != NULL ? g_strdup(src->text) : NULL;
    if (src->point_count > 0u && src->points != NULL) {
        dst->points = (BrulionDrawVecPoint *)malloc(src->point_count * sizeof(BrulionDrawVecPoint));
        if (dst->points == NULL) {
            g_free(dst->text);
            dst->text = NULL;
            dst->point_count = 0u;
            return false;
        }
        memcpy(dst->points, src->points, src->point_count * sizeof(BrulionDrawVecPoint));
    }
    return true;
}

static void draw_snapshot_free(BrulionDrawSnapshot *snap) {
    if (snap == NULL) {
        return;
    }
    for (size_t i = 0u; i < snap->count; ++i) {
        draw_element_free_fields(&snap->elements[i]);
    }
    free(snap->elements);
    snap->elements = NULL;
    snap->count = 0u;
}

static bool draw_snapshot_capture(const BrulionDrawDoc *doc, BrulionDrawSnapshot *out_snap) {
    out_snap->elements = NULL;
    out_snap->count = 0u;
    if (doc->count == 0u) {
        return true;
    }
    out_snap->elements = (BrulionDrawElement *)calloc(doc->count, sizeof(BrulionDrawElement));
    if (out_snap->elements == NULL) {
        return false;
    }
    for (size_t i = 0u; i < doc->count; ++i) {
        if (!draw_element_clone(&doc->elements[i], &out_snap->elements[i])) {
            out_snap->count = i;
            draw_snapshot_free(out_snap);
            return false;
        }
    }
    out_snap->count = doc->count;
    return true;
}

static void draw_clear_redo(BrulionDrawDoc *doc) {
    for (size_t i = 0u; i < doc->redo_count; ++i) {
        draw_snapshot_free(&doc->redo_stack[i]);
    }
    doc->redo_count = 0u;
}

static void draw_push_undo(BrulionDrawDoc *doc) {
    draw_clear_redo(doc);
    if (doc->undo_count >= BRULION_DRAW_MAX_UNDO) {
        draw_snapshot_free(&doc->undo_stack[0]);
        memmove(
            &doc->undo_stack[0],
            &doc->undo_stack[1],
            (BRULION_DRAW_MAX_UNDO - 1u) * sizeof(BrulionDrawSnapshot)
        );
        doc->undo_count = BRULION_DRAW_MAX_UNDO - 1u;
    }
    if (draw_snapshot_capture(doc, &doc->undo_stack[doc->undo_count])) {
        doc->undo_count++;
    }
}

static void draw_replace_elements(BrulionDrawDoc *doc, BrulionDrawSnapshot *snap) {
    for (size_t i = 0u; i < doc->count; ++i) {
        draw_element_free_fields(&doc->elements[i]);
    }
    free(doc->elements);
    doc->elements = snap->elements;
    doc->count = snap->count;
    doc->cap = snap->count;
    snap->elements = NULL;
    snap->count = 0u;
    if (doc->selected_id[0] != '\0' && brulion_draw_doc_find_by_id(doc, doc->selected_id) == NULL) {
        doc->selected_id[0] = '\0';
    }
}

void brulion_draw_doc_init(BrulionDrawDoc *doc, const char *background_hex) {
    if (doc == NULL) {
        return;
    }
    memset(doc, 0, sizeof(*doc));
    (void)snprintf(
        doc->background,
        sizeof(doc->background),
        "%s",
        (background_hex != NULL && background_hex[0] != '\0') ? background_hex : "#141417"
    );
    doc->next_id = 1u;
}

void brulion_draw_doc_free(BrulionDrawDoc *doc) {
    if (doc == NULL) {
        return;
    }
    for (size_t i = 0u; i < doc->count; ++i) {
        draw_element_free_fields(&doc->elements[i]);
    }
    free(doc->elements);
    for (size_t i = 0u; i < doc->undo_count; ++i) {
        draw_snapshot_free(&doc->undo_stack[i]);
    }
    draw_clear_redo(doc);
    memset(doc, 0, sizeof(*doc));
}

void brulion_draw_doc_clear(BrulionDrawDoc *doc, bool record_undo) {
    if (doc == NULL) {
        return;
    }
    if (record_undo && doc->count > 0u) {
        draw_push_undo(doc);
    } else if (!record_undo) {
        for (size_t i = 0u; i < doc->undo_count; ++i) {
            draw_snapshot_free(&doc->undo_stack[i]);
        }
        doc->undo_count = 0u;
        draw_clear_redo(doc);
    }
    for (size_t i = 0u; i < doc->count; ++i) {
        draw_element_free_fields(&doc->elements[i]);
    }
    doc->count = 0u;
    doc->selected_id[0] = '\0';
    doc->dirty = record_undo;
}

static BrulionDrawElement *draw_append_slot(BrulionDrawDoc *doc, const char *prefix) {
    if (doc == NULL || doc->count >= BRULION_DRAW_MAX_ELEMENTS) {
        return NULL;
    }
    if (doc->count >= doc->cap) {
        size_t next_cap = doc->cap == 0u ? 16u : doc->cap * 2u;
        if (next_cap > BRULION_DRAW_MAX_ELEMENTS) {
            next_cap = BRULION_DRAW_MAX_ELEMENTS;
        }
        BrulionDrawElement *grown = (BrulionDrawElement *)realloc(
            doc->elements,
            next_cap * sizeof(BrulionDrawElement)
        );
        if (grown == NULL) {
            return NULL;
        }
        doc->elements = grown;
        doc->cap = next_cap;
    }
    BrulionDrawElement *el = &doc->elements[doc->count++];
    memset(el, 0, sizeof(*el));
    if (doc->next_id == 0u) {
        doc->next_id = 1u;
    }
    do {
        (void)snprintf(el->id, sizeof(el->id), "%s-%" PRIu64, prefix, doc->next_id++);
    } while (brulion_draw_doc_find_by_id(doc, el->id) != el);
    el->opacity = 100;
    return el;
}

static double sanitize_stroke_w(double w) {
    return isfinite(w) ? clamp_d(w, 0.5, 200.0) : 2.0;
}

static void copy_color(char dst[16], const char *src, const char *fallback) {
    const char *v = (src != NULL && src[0] != '\0') ? src : fallback;
    (void)snprintf(dst, 16u, "%s", v);
}

BrulionDrawElement *brulion_draw_doc_add_freedraw(
    BrulionDrawDoc *doc,
    const BrulionDrawVecPoint *abs_points,
    size_t point_count,
    const char *stroke_color,
    double stroke_width
) {
    if (doc == NULL || abs_points == NULL || point_count == 0u) {
        return NULL;
    }
    double min_x = abs_points[0].x;
    double min_y = abs_points[0].y;
    double max_x = min_x;
    double max_y = min_y;
    for (size_t i = 0u; i < point_count; ++i) {
        if (!isfinite(abs_points[i].x) || !isfinite(abs_points[i].y)) {
            return NULL;
        }
        if (abs_points[i].x < min_x) min_x = abs_points[i].x;
        if (abs_points[i].y < min_y) min_y = abs_points[i].y;
        if (abs_points[i].x > max_x) max_x = abs_points[i].x;
        if (abs_points[i].y > max_y) max_y = abs_points[i].y;
    }

    draw_push_undo(doc);
    BrulionDrawElement *el = draw_append_slot(doc, "vstroke");
    if (el == NULL) {
        return NULL;
    }
    el->kind = BRULION_DRAW_EL_FREEDRAW;
    el->x = min_x;
    el->y = min_y;
    el->width = max_x - min_x;
    el->height = max_y - min_y;
    copy_color(el->stroke_color, stroke_color, "#ff7a66");
    copy_color(el->bg_color, "transparent", "transparent");
    el->stroke_width = sanitize_stroke_w(stroke_width);
    el->points = (BrulionDrawVecPoint *)malloc(point_count * sizeof(BrulionDrawVecPoint));
    if (el->points == NULL) {
        doc->count--;
        return NULL;
    }
    el->point_count = point_count;
    for (size_t i = 0u; i < point_count; ++i) {
        el->points[i].x = abs_points[i].x - min_x;
        el->points[i].y = abs_points[i].y - min_y;
        el->points[i].pressure = isfinite(abs_points[i].pressure) ? clamp_d(abs_points[i].pressure, 0.0, 1.0) : 0.5;
    }
    (void)snprintf(doc->selected_id, sizeof(doc->selected_id), "%s", el->id);
    doc->dirty = true;
    return el;
}

static BrulionDrawElement *draw_add_box(
    BrulionDrawDoc *doc,
    BrulionDrawElementKind kind,
    const char *prefix,
    double x,
    double y,
    double width,
    double height,
    const char *stroke_color,
    const char *bg_color,
    double stroke_width
) {
    if (doc == NULL || !isfinite(x) || !isfinite(y) || !isfinite(width) || !isfinite(height)) {
        return NULL;
    }
    draw_push_undo(doc);
    BrulionDrawElement *el = draw_append_slot(doc, prefix);
    if (el == NULL) {
        return NULL;
    }
    el->kind = kind;
    el->x = width < 0.0 ? x + width : x;
    el->y = height < 0.0 ? y + height : y;
    el->width = fabs(width) >= 4.0 ? fabs(width) : 4.0;
    el->height = fabs(height) >= 4.0 ? fabs(height) : 4.0;
    copy_color(el->stroke_color, stroke_color, "#ff7a66");
    copy_color(el->bg_color, bg_color, "transparent");
    el->stroke_width = sanitize_stroke_w(stroke_width);
    (void)snprintf(doc->selected_id, sizeof(doc->selected_id), "%s", el->id);
    doc->dirty = true;
    return el;
}

BrulionDrawElement *brulion_draw_doc_add_rect(
    BrulionDrawDoc *doc,
    double x,
    double y,
    double width,
    double height,
    const char *stroke_color,
    const char *bg_color,
    double stroke_width
) {
    return draw_add_box(doc, BRULION_DRAW_EL_RECTANGLE, "rect", x, y, width, height, stroke_color, bg_color, stroke_width);
}

BrulionDrawElement *brulion_draw_doc_add_ellipse(
    BrulionDrawDoc *doc,
    double x,
    double y,
    double width,
    double height,
    const char *stroke_color,
    const char *bg_color,
    double stroke_width
) {
    return draw_add_box(doc, BRULION_DRAW_EL_ELLIPSE, "ellipse", x, y, width, height, stroke_color, bg_color, stroke_width);
}

static BrulionDrawElement *draw_add_segment(
    BrulionDrawDoc *doc,
    BrulionDrawElementKind kind,
    const char *prefix,
    double x1,
    double y1,
    double x2,
    double y2,
    const char *stroke_color,
    double stroke_width
) {
    if (doc == NULL || !isfinite(x1) || !isfinite(y1) || !isfinite(x2) || !isfinite(y2)) {
        return NULL;
    }
    draw_push_undo(doc);
    BrulionDrawElement *el = draw_append_slot(doc, prefix);
    if (el == NULL) {
        return NULL;
    }
    double min_x = x1 < x2 ? x1 : x2;
    double min_y = y1 < y2 ? y1 : y2;
    el->kind = kind;
    el->x = min_x;
    el->y = min_y;
    el->width = fabs(x2 - x1);
    el->height = fabs(y2 - y1);
    copy_color(el->stroke_color, stroke_color, "#7fd1a8");
    copy_color(el->bg_color, "transparent", "transparent");
    el->stroke_width = sanitize_stroke_w(stroke_width);
    el->points = (BrulionDrawVecPoint *)malloc(2u * sizeof(BrulionDrawVecPoint));
    if (el->points == NULL) {
        doc->count--;
        return NULL;
    }
    el->point_count = 2u;
    el->points[0].x = x1 - min_x;
    el->points[0].y = y1 - min_y;
    el->points[0].pressure = 0.5;
    el->points[1].x = x2 - min_x;
    el->points[1].y = y2 - min_y;
    el->points[1].pressure = 0.5;
    (void)snprintf(doc->selected_id, sizeof(doc->selected_id), "%s", el->id);
    doc->dirty = true;
    return el;
}

BrulionDrawElement *brulion_draw_doc_add_line(
    BrulionDrawDoc *doc,
    double x1,
    double y1,
    double x2,
    double y2,
    const char *stroke_color,
    double stroke_width
) {
    return draw_add_segment(doc, BRULION_DRAW_EL_LINE, "line", x1, y1, x2, y2, stroke_color, stroke_width);
}

BrulionDrawElement *brulion_draw_doc_add_arrow(
    BrulionDrawDoc *doc,
    double x1,
    double y1,
    double x2,
    double y2,
    const char *stroke_color,
    double stroke_width
) {
    return draw_add_segment(doc, BRULION_DRAW_EL_ARROW, "arrow", x1, y1, x2, y2, stroke_color, stroke_width);
}

BrulionDrawElement *brulion_draw_doc_add_text(
    BrulionDrawDoc *doc,
    double x,
    double y,
    const char *text,
    const char *stroke_color,
    double stroke_width
) {
    if (doc == NULL || text == NULL || text[0] == '\0' || !isfinite(x) || !isfinite(y)) {
        return NULL;
    }
    draw_push_undo(doc);
    BrulionDrawElement *el = draw_append_slot(doc, "text");
    if (el == NULL) {
        return NULL;
    }
    glong chars = g_utf8_strlen(text, -1);
    double est_w = (double)chars * 9.0;
    if (est_w < 48.0) est_w = 48.0;
    el->kind = BRULION_DRAW_EL_TEXT;
    el->x = x;
    el->y = y;
    el->width = est_w;
    el->height = 24.0;
    copy_color(el->stroke_color, stroke_color, "#ededf0");
    copy_color(el->bg_color, "transparent", "transparent");
    el->stroke_width = sanitize_stroke_w(stroke_width);
    el->text = g_strdup(text);
    (void)snprintf(doc->selected_id, sizeof(doc->selected_id), "%s", el->id);
    doc->dirty = true;
    return el;
}

BrulionDrawElement *brulion_draw_doc_find_by_id(BrulionDrawDoc *doc, const char *id) {
    if (doc == NULL || id == NULL || id[0] == '\0') {
        return NULL;
    }
    for (size_t i = 0u; i < doc->count; ++i) {
        if (strcmp(doc->elements[i].id, id) == 0) {
            return &doc->elements[i];
        }
    }
    return NULL;
}

static bool draw_element_hit_test(const BrulionDrawElement *el, double px, double py) {
    const double tol = 8.0;
    double min_x = el->x - tol;
    double min_y = el->y - tol;
    double max_x = el->x + (el->width > 24.0 ? el->width : 24.0) + tol;
    double max_y = el->y + (el->height > 20.0 ? el->height : 20.0) + tol;

    if ((el->kind == BRULION_DRAW_EL_FREEDRAW || el->kind == BRULION_DRAW_EL_LINE || el->kind == BRULION_DRAW_EL_ARROW)
        && el->point_count > 0u && el->points != NULL) {
        double lx0 = el->x + el->points[0].x;
        double ly0 = el->y + el->points[0].y;
        double lx1 = lx0;
        double ly1 = ly0;
        for (size_t i = 1u; i < el->point_count; ++i) {
            double wx = el->x + el->points[i].x;
            double wy = el->y + el->points[i].y;
            if (wx < lx0) lx0 = wx;
            if (wy < ly0) ly0 = wy;
            if (wx > lx1) lx1 = wx;
            if (wy > ly1) ly1 = wy;
        }
        min_x = lx0 - tol;
        min_y = ly0 - tol;
        max_x = lx1 + tol;
        max_y = ly1 + tol;
    }
    return px >= min_x && px <= max_x && py >= min_y && py <= max_y;
}

BrulionDrawElement *brulion_draw_doc_select_at(BrulionDrawDoc *doc, double x, double y) {
    if (doc == NULL || !isfinite(x) || !isfinite(y)) {
        return NULL;
    }
    for (size_t i = doc->count; i > 0u; --i) {
        BrulionDrawElement *el = &doc->elements[i - 1u];
        if (draw_element_hit_test(el, x, y)) {
            (void)snprintf(doc->selected_id, sizeof(doc->selected_id), "%s", el->id);
            return el;
        }
    }
    doc->selected_id[0] = '\0';
    return NULL;
}

bool brulion_draw_doc_move_selected(BrulionDrawDoc *doc, double dx, double dy) {
    if (doc == NULL || doc->selected_id[0] == '\0' || !isfinite(dx) || !isfinite(dy)) {
        return false;
    }
    BrulionDrawElement *el = brulion_draw_doc_find_by_id(doc, doc->selected_id);
    if (el == NULL) {
        return false;
    }
    draw_push_undo(doc);
    /* Re-locate pointer after undo capture */
    el = brulion_draw_doc_find_by_id(doc, doc->selected_id);
    if (el == NULL) {
        return false;
    }
    el->x += dx;
    el->y += dy;
    doc->dirty = true;
    return true;
}

bool brulion_draw_doc_delete_selected(BrulionDrawDoc *doc) {
    if (doc == NULL || doc->selected_id[0] == '\0') {
        return false;
    }
    size_t idx = SIZE_MAX;
    for (size_t i = 0u; i < doc->count; ++i) {
        if (strcmp(doc->elements[i].id, doc->selected_id) == 0) {
            idx = i;
            break;
        }
    }
    if (idx == SIZE_MAX) {
        return false;
    }
    draw_push_undo(doc);
    draw_element_free_fields(&doc->elements[idx]);
    for (size_t i = idx + 1u; i < doc->count; ++i) {
        doc->elements[i - 1u] = doc->elements[i];
    }
    doc->count--;
    doc->selected_id[0] = '\0';
    doc->dirty = true;
    return true;
}

bool brulion_draw_doc_undo(BrulionDrawDoc *doc) {
    if (doc == NULL || doc->undo_count == 0u) {
        return false;
    }
    if (doc->redo_count < BRULION_DRAW_MAX_UNDO) {
        if (draw_snapshot_capture(doc, &doc->redo_stack[doc->redo_count])) {
            doc->redo_count++;
        }
    }
    BrulionDrawSnapshot prev = doc->undo_stack[--doc->undo_count];
    draw_replace_elements(doc, &prev);
    doc->dirty = true;
    return true;
}

bool brulion_draw_doc_redo(BrulionDrawDoc *doc) {
    if (doc == NULL || doc->redo_count == 0u) {
        return false;
    }
    if (doc->undo_count < BRULION_DRAW_MAX_UNDO) {
        if (draw_snapshot_capture(doc, &doc->undo_stack[doc->undo_count])) {
            doc->undo_count++;
        }
    }
    BrulionDrawSnapshot next = doc->redo_stack[--doc->redo_count];
    draw_replace_elements(doc, &next);
    doc->dirty = true;
    return true;
}

static bool draw_append_element_json(GString *out, const BrulionDrawElement *e, bool excalidraw_v2) {
    g_string_append(out, "{\"id\":");
    append_json_str(out, e->id);
    g_string_append(out, ",\"type\":");
    append_json_str(out, brulion_draw_element_kind_str(e->kind));
    g_string_append(out, ",\"x\":");
    if (!append_json_f64(out, e->x)) return false;
    g_string_append(out, ",\"y\":");
    if (!append_json_f64(out, e->y)) return false;
    g_string_append(out, ",\"width\":");
    if (!append_json_f64(out, e->width)) return false;
    g_string_append(out, ",\"height\":");
    if (!append_json_f64(out, e->height)) return false;
    g_string_append(out, ",\"strokeColor\":");
    append_json_str(out, e->stroke_color);
    g_string_append(out, ",\"backgroundColor\":");
    append_json_str(out, e->bg_color);
    g_string_append(out, ",\"strokeWidth\":");
    if (!append_json_f64(out, e->stroke_width)) return false;
    g_string_append_printf(out, ",\"opacity\":%d,\"angle\":", e->opacity);
    if (!append_json_f64(out, e->angle)) return false;
    if (excalidraw_v2) {
        g_string_append(out, ",\"isDeleted\":false");
    }
    if (e->kind == BRULION_DRAW_EL_TEXT || (e->text != NULL && e->text[0] != '\0')) {
        g_string_append(out, ",\"text\":");
        append_json_str(out, e->text != NULL ? e->text : "");
        if (excalidraw_v2) {
            g_string_append(out, ",\"fontSize\":16");
        }
    }
    if (e->point_count > 0u && e->points != NULL) {
        g_string_append(out, ",\"points\":[");
        for (size_t i = 0u; i < e->point_count; ++i) {
            if (i > 0u) g_string_append_c(out, ',');
            if (excalidraw_v2) {
                g_string_append_c(out, '[');
                if (!append_json_f64(out, e->points[i].x)) return false;
                g_string_append_c(out, ',');
                if (!append_json_f64(out, e->points[i].y)) return false;
                g_string_append_c(out, ']');
            } else {
                g_string_append(out, "{\"x\":");
                if (!append_json_f64(out, e->points[i].x)) return false;
                g_string_append(out, ",\"y\":");
                if (!append_json_f64(out, e->points[i].y)) return false;
                g_string_append(out, ",\"pressure\":");
                if (!append_json_f64(out, e->points[i].pressure)) return false;
                g_string_append_c(out, '}');
            }
        }
        g_string_append_c(out, ']');
    } else if (excalidraw_v2 && (e->kind == BRULION_DRAW_EL_LINE || e->kind == BRULION_DRAW_EL_ARROW)) {
        g_string_append(out, ",\"points\":[[0,0],[");
        if (!append_json_f64(out, e->width)) return false;
        g_string_append_c(out, ',');
        if (!append_json_f64(out, e->height)) return false;
        g_string_append(out, "]]");
    }
    g_string_append_c(out, '}');
    return true;
}

char *brulion_draw_doc_serialize_v1(const BrulionDrawDoc *doc) {
    if (doc == NULL) {
        return NULL;
    }
    GString *out = g_string_sized_new(256u + doc->count * 160u);
    g_string_append(out, "{\"version\":1,\"background\":");
    append_json_str(out, doc->background);
    g_string_append(out, ",\"elements\":[");
    for (size_t i = 0u; i < doc->count; ++i) {
        if (i > 0u) g_string_append_c(out, ',');
        if (!draw_append_element_json(out, &doc->elements[i], false)) {
            g_string_free(out, TRUE);
            return NULL;
        }
    }
    g_string_append(out, "]}");
    char *copy = strdup(out->str);
    g_string_free(out, TRUE);
    return copy;
}

char *brulion_draw_doc_serialize_excalidraw_v2(const BrulionDrawDoc *doc) {
    if (doc == NULL) {
        return NULL;
    }
    GString *out = g_string_sized_new(320u + doc->count * 192u);
    g_string_append(out, "{\"type\":\"excalidraw\",\"version\":2,\"source\":\"brulion-gtk4\",\"elements\":[");
    for (size_t i = 0u; i < doc->count; ++i) {
        if (i > 0u) g_string_append_c(out, ',');
        if (!draw_append_element_json(out, &doc->elements[i], true)) {
            g_string_free(out, TRUE);
            return NULL;
        }
    }
    g_string_append(out, "],\"appState\":{\"viewBackgroundColor\":");
    append_json_str(out, doc->background);
    g_string_append(out, "}}");
    char *copy = strdup(out->str);
    g_string_free(out, TRUE);
    return copy;
}

bool brulion_draw_doc_load_json(
    BrulionDrawDoc *doc,
    const char *json,
    char *err_buf,
    size_t err_cap
) {
    if (doc == NULL || json == NULL || json[0] == '\0') {
        if (err_buf != NULL && err_cap > 0u) {
            (void)snprintf(err_buf, err_cap, "Drawing JSON is empty.");
        }
        return false;
    }
    BrulionJsonValue *root = brulion_json_parse(json);
    if (root == NULL || root->kind != BRULION_JSON_OBJECT) {
        brulion_json_free(root);
        if (err_buf != NULL && err_cap > 0u) {
            (void)snprintf(err_buf, err_cap, "Invalid drawing JSON object.");
        }
        return false;
    }

    const char *bg = brulion_json_as_string(brulion_json_get(root, "background"), NULL);
    if (bg == NULL) {
        const BrulionJsonValue *as = brulion_json_get(root, "appState");
        if (as != NULL && as->kind == BRULION_JSON_OBJECT) {
            bg = brulion_json_as_string(brulion_json_get(as, "viewBackgroundColor"), NULL);
        }
    }

    BrulionDrawDoc tmp;
    brulion_draw_doc_init(&tmp, bg != NULL ? bg : doc->background);

    const BrulionJsonValue *elems = brulion_json_get(root, "elements");
    if (elems != NULL && elems->kind == BRULION_JSON_ARRAY) {
        for (size_t i = 0u; i < elems->u.arr.len && tmp.count < BRULION_DRAW_MAX_ELEMENTS; ++i) {
            const BrulionJsonValue *ev = elems->u.arr.items[i];
            if (ev == NULL || ev->kind != BRULION_JSON_OBJECT) {
                continue;
            }
            if (brulion_json_as_bool(brulion_json_get(ev, "isDeleted"), false)) {
                continue;
            }
            const char *type_s = brulion_json_as_string(brulion_json_get(ev, "type"), "");
            if (type_s[0] == '\0') {
                type_s = brulion_json_as_string(brulion_json_get(ev, "kind"), "");
            }
            BrulionDrawElementKind kind = BRULION_DRAW_EL_FREEDRAW;
            if (!draw_parse_kind(type_s, &kind)) {
                continue;
            }
            BrulionDrawElement *dst = draw_append_slot(&tmp, "el");
            if (dst == NULL) {
                break;
            }
            const char *id_s = brulion_json_as_string(brulion_json_get(ev, "id"), "");
            if (id_s[0] != '\0') {
                (void)snprintf(dst->id, sizeof(dst->id), "%s", id_s);
            }
            dst->kind = kind;
            double xv = brulion_json_as_number(brulion_json_get(ev, "x"), 0.0);
            double yv = brulion_json_as_number(brulion_json_get(ev, "y"), 0.0);
            double wv = brulion_json_as_number(brulion_json_get(ev, "width"), 0.0);
            double hv = brulion_json_as_number(brulion_json_get(ev, "height"), 0.0);
            dst->x = isfinite(xv) ? xv : 0.0;
            dst->y = isfinite(yv) ? yv : 0.0;
            dst->width = (isfinite(wv) && wv >= 0.0) ? wv : 0.0;
            dst->height = (isfinite(hv) && hv >= 0.0) ? hv : 0.0;
            const BrulionJsonValue *sw_v = brulion_json_get(ev, "strokeWidth");
            if (sw_v == NULL) {
                sw_v = brulion_json_get(ev, "stroke_width");
            }
            dst->stroke_width = sanitize_stroke_w(brulion_json_as_number(sw_v, 2.0));
            double opv = brulion_json_as_number(brulion_json_get(ev, "opacity"), 100.0);
            dst->opacity = (int)clamp_d(isfinite(opv) ? opv : 100.0, 0.0, 100.0);
            double ang = brulion_json_as_number(brulion_json_get(ev, "angle"), 0.0);
            dst->angle = isfinite(ang) ? ang : 0.0;
            const char *sc = brulion_json_as_string(brulion_json_get(ev, "strokeColor"), NULL);
            if (sc == NULL) {
                sc = brulion_json_as_string(brulion_json_get(ev, "stroke_color"), "#ededf0");
            }
            const char *bc = brulion_json_as_string(brulion_json_get(ev, "backgroundColor"), NULL);
            if (bc == NULL) {
                bc = brulion_json_as_string(brulion_json_get(ev, "background_color"), "transparent");
            }
            copy_color(dst->stroke_color, sc, "#ededf0");
            copy_color(dst->bg_color, bc, "transparent");
            const char *txt = brulion_json_as_string(brulion_json_get(ev, "text"), NULL);
            if (txt != NULL) {
                dst->text = g_strdup(txt);
            }

            const BrulionJsonValue *pts = brulion_json_get(ev, "points");
            if (pts != NULL && pts->kind == BRULION_JSON_ARRAY && pts->u.arr.len > 0u) {
                dst->points = (BrulionDrawVecPoint *)calloc(pts->u.arr.len, sizeof(BrulionDrawVecPoint));
                if (dst->points != NULL) {
                    for (size_t k = 0u; k < pts->u.arr.len; ++k) {
                        const BrulionJsonValue *pv = pts->u.arr.items[k];
                        if (pv != NULL && pv->kind == BRULION_JSON_ARRAY && pv->u.arr.len >= 2u) {
                            double px = brulion_json_as_number(pv->u.arr.items[0], 0.0);
                            double py = brulion_json_as_number(pv->u.arr.items[1], 0.0);
                            if (isfinite(px) && isfinite(py)) {
                                dst->points[dst->point_count].x = px;
                                dst->points[dst->point_count].y = py;
                                dst->points[dst->point_count].pressure = 0.5;
                                dst->point_count++;
                            }
                        } else if (pv != NULL && pv->kind == BRULION_JSON_OBJECT) {
                            double px = brulion_json_as_number(brulion_json_get(pv, "x"), 0.0);
                            double py = brulion_json_as_number(brulion_json_get(pv, "y"), 0.0);
                            double pr = brulion_json_as_number(brulion_json_get(pv, "pressure"), 0.5);
                            if (isfinite(px) && isfinite(py)) {
                                dst->points[dst->point_count].x = px;
                                dst->points[dst->point_count].y = py;
                                dst->points[dst->point_count].pressure = clamp_d(isfinite(pr) ? pr : 0.5, 0.0, 1.0);
                                dst->point_count++;
                            }
                        }
                    }
                }
            }

            if (dst->kind == BRULION_DRAW_EL_FREEDRAW && dst->point_count == 0u) {
                free(dst->points);
                dst->points = (BrulionDrawVecPoint *)calloc(1u, sizeof(BrulionDrawVecPoint));
                if (dst->points != NULL) {
                    dst->points[0].pressure = 0.5;
                    dst->point_count = 1u;
                }
            } else if ((dst->kind == BRULION_DRAW_EL_LINE || dst->kind == BRULION_DRAW_EL_ARROW) && dst->point_count < 2u) {
                free(dst->points);
                dst->points = (BrulionDrawVecPoint *)calloc(2u, sizeof(BrulionDrawVecPoint));
                if (dst->points != NULL) {
                    dst->points[0].pressure = 0.5;
                    dst->points[1].x = dst->width;
                    dst->points[1].y = dst->height;
                    dst->points[1].pressure = 0.5;
                    dst->point_count = 2u;
                }
            }
        }
    }

    brulion_json_free(root);
    brulion_draw_doc_free(doc);
    *doc = tmp;
    doc->dirty = false;
    return true;
}

/* =========================================================================
 * 5. Localized EN/PL/DE Fail-Closed Error Formatters
 * ========================================================================= */

void brulion_wave3_format_pty_error(
    const char *locale,
    const char *code,
    const char *raw_msg,
    char *out_buf,
    size_t out_cap
) {
    if (out_buf == NULL || out_cap == 0u) {
        return;
    }
    const char *c = code != NULL ? code : "";
    if (strcmp(c, "host_pty_required") == 0
        || strcmp(c, "delegate_rust_ffi") == 0
        || strcmp(c, "host_effect_unavailable") == 0) {
        (void)snprintf(
            out_buf,
            out_cap,
            "%s",
            brulion_gtk_ui_text(
                locale,
                "Interactive PTY terminal unavailable: attach audited Rust host executor (host_pty_required).",
                "Interaktywny terminal PTY niedostępny: podłącz wykonawcę hosta Rust FFI (host_pty_required).",
                "Interaktives PTY-Terminal nicht verfügbar: Rust-FFI-Host-Executor verbinden (host_pty_required)."
            )
        );
    } else if (strcmp(c, "app_locked") == 0) {
        (void)snprintf(
            out_buf,
            out_cap,
            "%s",
            brulion_gtk_ui_text(
                locale,
                "Terminal disabled while Brulion is locked.",
                "Terminal jest zablokowany, gdy aktywna jest blokada aplikacji.",
                "Terminal ist deaktiviert, solange Brulion gesperrt ist."
            )
        );
    } else if (strcmp(c, "pty_not_open") == 0) {
        (void)snprintf(
            out_buf,
            out_cap,
            "%s",
            brulion_gtk_ui_text(
                locale,
                "No active PTY session — open a terminal first.",
                "Brak aktywnej sesji PTY — najpierw otwórz terminal.",
                "Keine aktive PTY-Sitzung — öffne zuerst ein Terminal."
            )
        );
    } else {
        (void)snprintf(
            out_buf,
            out_cap,
            "%s: %s",
            brulion_gtk_ui_text(locale, "PTY error", "Błąd PTY", "PTY-Fehler"),
            (raw_msg != NULL && raw_msg[0] != '\0') ? raw_msg : (c[0] != '\0' ? c : "unknown")
        );
    }
}

void brulion_wave3_format_ext_error(
    const char *locale,
    const char *code,
    const char *raw_msg,
    char *out_buf,
    size_t out_cap
) {
    if (out_buf == NULL || out_cap == 0u) {
        return;
    }
    const char *c = code != NULL ? code : "";
    if (strcmp(c, "host_sandbox_vm_required") == 0
        || strcmp(c, "delegate_rust_ffi") == 0
        || strcmp(c, "host_effect_unavailable") == 0) {
        (void)snprintf(
            out_buf,
            out_cap,
            "%s",
            brulion_gtk_ui_text(
                locale,
                "Sandboxed Luau/WASM extension runtime unavailable (host_sandbox_vm_required).",
                "Piaskownica rozszerzeń Luau/WASM jest niedostępna (host_sandbox_vm_required).",
                "Sandboxed Luau/WASM-Erweiterungslaufzeit nicht verfügbar (host_sandbox_vm_required)."
            )
        );
    } else if (strcmp(c, "view_tree_max_depth_exceeded") == 0) {
        (void)snprintf(
            out_buf,
            out_cap,
            "%s",
            brulion_gtk_ui_text(
                locale,
                "Extension ViewTree exceeded maximum nesting depth (16).",
                "Widok rozszerzenia przekroczył maksymalną głębokość zagnieżdżenia (16).",
                "Erweiterungs-ViewTree überschreitet maximale Verschachtelungstiefe (16)."
            )
        );
    } else if (strcmp(c, "view_tree_max_nodes_exceeded") == 0) {
        (void)snprintf(
            out_buf,
            out_cap,
            "%s",
            brulion_gtk_ui_text(
                locale,
                "Extension ViewTree exceeded maximum node limit (512).",
                "Widok rozszerzenia przekroczył maksymalną liczbę węzłów (512).",
                "Erweiterungs-ViewTree überschreitet maximale Knotenanzahl (512)."
            )
        );
    } else if (strcmp(c, "view_tree_unsafe_link") == 0) {
        (void)snprintf(
            out_buf,
            out_cap,
            "%s",
            brulion_gtk_ui_text(
                locale,
                "Unsafe link target in extension ViewTree was blocked.",
                "Zablokowano niebezpieczny odnośnik w widoku rozszerzenia.",
                "Unsicheres Link-Ziel in der Erweiterungsansicht wurde blockiert."
            )
        );
    } else if (strcmp(c, "app_locked") == 0) {
        (void)snprintf(
            out_buf,
            out_cap,
            "%s",
            brulion_gtk_ui_text(
                locale,
                "Extension actions are blocked while Brulion is locked.",
                "Akcje rozszerzeń są zablokowane, gdy aktywna jest blokada aplikacji.",
                "Erweiterungsaktionen sind gesperrt, solange Brulion gesperrt ist."
            )
        );
    } else {
        (void)snprintf(
            out_buf,
            out_cap,
            "%s: %s",
            brulion_gtk_ui_text(locale, "Extension view error", "Błąd widoku rozszerzenia", "Fehler der Erweiterungsansicht"),
            (raw_msg != NULL && raw_msg[0] != '\0') ? raw_msg : (c[0] != '\0' ? c : "unknown")
        );
    }
}

void brulion_wave3_format_canvas_error(
    const char *locale,
    const char *code,
    const char *raw_msg,
    char *out_buf,
    size_t out_cap
) {
    if (out_buf == NULL || out_cap == 0u) {
        return;
    }
    const char *c = code != NULL ? code : "";
    if (strcmp(c, "canvas_conflict") == 0) {
        (void)snprintf(
            out_buf,
            out_cap,
            "%s",
            brulion_gtk_ui_text(
                locale,
                "Canvas conflict: file changed on disk since it was loaded. Unsaved changes preserved.",
                "Konflikt tablicy Canvas: plik zmienił się na dysku od wczytania. Niezapisane zmiany zachowano.",
                "Canvas-Konflikt: Datei wurde auf der Festplatte geändert. Ungespeicherte Änderungen bleiben erhalten."
            )
        );
    } else if (strcmp(c, "canvas_dirty_guard") == 0) {
        (void)snprintf(
            out_buf,
            out_cap,
            "%s",
            brulion_gtk_ui_text(
                locale,
                "Save or discard unsaved Canvas changes before switching boards.",
                "Zapisz lub odrzuć niezapisane zmiany na tablicy przed zmianą pliku.",
                "Speichere oder verwerfe ungespeicherte Canvas-Änderungen vor dem Wechsel."
            )
        );
    } else if (strcmp(c, "unsafe_url") == 0) {
        (void)snprintf(
            out_buf,
            out_cap,
            "%s",
            brulion_gtk_ui_text(
                locale,
                "Canvas link URL blocked by security policy.",
                "Adres URL węzła Canvas został zablokowany przez politykę bezpieczeństwa.",
                "Canvas-Link-URL durch Sicherheitsrichtlinie blockiert."
            )
        );
    } else {
        (void)snprintf(
            out_buf,
            out_cap,
            "%s: %s",
            brulion_gtk_ui_text(locale, "Canvas save failed (changes preserved)", "Błąd zapisu Canvas (zmiany zachowano)", "Canvas-Speichern fehlgeschlagen (Änderungen erhalten)"),
            (raw_msg != NULL && raw_msg[0] != '\0') ? raw_msg : (c[0] != '\0' ? c : "unknown")
        );
    }
}

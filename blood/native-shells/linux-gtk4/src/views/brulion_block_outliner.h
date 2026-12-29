/*
 * Brulion Linux GTK4 Shell — Lossless Markdown Block Outliner & Inline Span Parser
 *
 * Pure C11 module with zero GTK/GLib dependencies so it compiles cleanly under
 * strict warnings (`warning_level=3`, `werror=true`) and supports deterministic
 * round-trip testing.
 */

#ifndef BRULION_BLOCK_OUTLINER_H
#define BRULION_BLOCK_OUTLINER_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef enum BrulionBlockKind {
    BRULION_BLOCK_PARAGRAPH = 0,
    BRULION_BLOCK_HEADING,
    BRULION_BLOCK_BULLET,
    BRULION_BLOCK_ORDERED,
    BRULION_BLOCK_TASK,
    BRULION_BLOCK_QUOTE,
    BRULION_BLOCK_CALLOUT,
    BRULION_BLOCK_CODE_FENCE,
    BRULION_BLOCK_TABLE,
    BRULION_BLOCK_MATH,
    BRULION_BLOCK_FRONTMATTER,
    BRULION_BLOCK_HORIZONTAL_RULE,
    BRULION_BLOCK_BLANK
} BrulionBlockKind;

typedef enum BrulionInlineSpanKind {
    BRULION_INLINE_TEXT = 0,
    BRULION_INLINE_BOLD,
    BRULION_INLINE_ITALIC,
    BRULION_INLINE_CODE,
    BRULION_INLINE_WIKILINK,
    BRULION_INLINE_TAG,
    BRULION_INLINE_LINK,
    BRULION_INLINE_BLOCK_REF
} BrulionInlineSpanKind;

typedef struct BrulionInlineSpan {
    BrulionInlineSpanKind kind;
    char *raw_text;
    char *display_text;
    char *target;
    bool is_safe_url;
} BrulionInlineSpan;

typedef struct BrulionBlockNode {
    size_t index;
    size_t line_index;
    size_t line_count;
    BrulionBlockKind kind;
    int indent_level;
    char *indent_prefix;
    char *prefix;
    char *marker;
    int heading_level;
    bool is_checked;
    char *content;
    char *raw_block;
    bool has_children;
    BrulionInlineSpan *spans;
    size_t span_count;
} BrulionBlockNode;

typedef struct BrulionParsedDocument {
    char *line_ending; /* "\n" or "\r\n" */
    bool ends_with_newline;
    BrulionBlockNode *blocks;
    size_t block_count;
} BrulionParsedDocument;

/* Document parsing, serialization & lifecycle */
BrulionParsedDocument *brulion_doc_parse(const char *markdown);
char *brulion_doc_serialize(const BrulionParsedDocument *doc);
void brulion_doc_free(BrulionParsedDocument *doc);
size_t brulion_doc_first_body_index(const BrulionParsedDocument *doc);

/* Block helpers */
bool brulion_block_is_foldable(const BrulionBlockNode *block);
bool brulion_block_is_editable_single_line(const BrulionBlockNode *block);
const char *brulion_block_kind_glyph(const BrulionBlockNode *block);
void brulion_doc_compute_hidden_mask(
    const BrulionParsedDocument *doc,
    const size_t *collapsed_indices,
    size_t collapsed_count,
    bool *out_hidden /* length == doc->block_count */
);

/* Standalone inline Markdown span parser */
bool brulion_inline_parse(
    const char *text,
    BrulionInlineSpan **out_spans,
    size_t *out_count
);
void brulion_inline_spans_free(BrulionInlineSpan *spans, size_t count);

/* Safety validators & vault-jail wikilink resolution */
bool brulion_outliner_is_safe_url(const char *raw_url);
char *brulion_outliner_normalize_wikilink_path(const char *raw_target);
char *brulion_outliner_resolve_wikilink_page(
    const char *raw_target,
    const char *const *pages,
    size_t page_count
);

/* Interactive block operations (all preserve line endings, trailing newline & frontmatter guard) */
bool brulion_outliner_toggle_task(const char *src, size_t block_idx, char **out_md);
bool brulion_outliner_indent_block(const char *src, size_t block_idx, int delta, char **out_md);
bool brulion_outliner_move_block(const char *src, size_t block_idx, int direction, char **out_md);
bool brulion_outliner_update_block_content(
    const char *src,
    size_t block_idx,
    const char *new_content,
    char **out_md
);
bool brulion_outliner_insert_block_below(
    const char *src,
    size_t block_idx,
    const char *default_text,
    char **out_md
);
bool brulion_outliner_delete_block(const char *src, size_t block_idx, char **out_md);

#ifdef __cplusplus
}
#endif

#endif /* BRULION_BLOCK_OUTLINER_H */

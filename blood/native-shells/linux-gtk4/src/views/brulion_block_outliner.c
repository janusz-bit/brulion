/*
 * Brulion Linux GTK4 Shell — Lossless Markdown Block Outliner & Inline Span Parser
 */

#include "brulion_block_outliner.h"

#include <ctype.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ------------------------------------------------------------------------- */
/* Small safe string & buffer helpers                                        */
/* ------------------------------------------------------------------------- */

typedef struct StrBuf {
    char *data;
    size_t len;
    size_t cap;
} StrBuf;

static void sb_init(StrBuf *sb) {
    sb->data = NULL;
    sb->len = 0u;
    sb->cap = 0u;
}

static bool sb_reserve(StrBuf *sb, size_t extra) {
    size_t need = sb->len + extra + 1u;
    if (need <= sb->cap) {
        return true;
    }
    size_t new_cap = sb->cap == 0u ? 64u : sb->cap;
    while (new_cap < need) {
        if (new_cap > (SIZE_MAX / 2u)) {
            return false;
        }
        new_cap *= 2u;
    }
    char *next = (char *)realloc(sb->data, new_cap);
    if (next == NULL) {
        return false;
    }
    sb->data = next;
    sb->cap = new_cap;
    return true;
}

static bool sb_append_mem(StrBuf *sb, const char *src, size_t len) {
    if (!sb_reserve(sb, len)) {
        return false;
    }
    if (len > 0u) {
        memcpy(sb->data + sb->len, src, len);
        sb->len += len;
    }
    sb->data[sb->len] = '\0';
    return true;
}

static bool sb_append_str(StrBuf *sb, const char *src) {
    if (src == NULL) {
        return sb_append_mem(sb, "", 0u);
    }
    return sb_append_mem(sb, src, strlen(src));
}

static bool sb_append_char(StrBuf *sb, char c) {
    return sb_append_mem(sb, &c, 1u);
}

static char *sb_take(StrBuf *sb) {
    if (sb->data == NULL) {
        char *empty = (char *)malloc(1u);
        if (empty != NULL) {
            empty[0] = '\0';
        }
        return empty;
    }
    char *out = sb->data;
    sb->data = NULL;
    sb->len = 0u;
    sb->cap = 0u;
    return out;
}

static void sb_free(StrBuf *sb) {
    free(sb->data);
    sb->data = NULL;
    sb->len = 0u;
    sb->cap = 0u;
}

static char *bo_strndup(const char *s, size_t n) {
    char *out = (char *)malloc(n + 1u);
    if (out == NULL) {
        return NULL;
    }
    if (n > 0u) {
        memcpy(out, s, n);
    }
    out[n] = '\0';
    return out;
}

static char *bo_strdup(const char *s) {
    if (s == NULL) {
        return bo_strndup("", 0u);
    }
    return bo_strndup(s, strlen(s));
}

static bool bo_is_ascii_alpha(unsigned char c) {
    return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z');
}

static bool bo_is_ascii_digit(unsigned char c) {
    return c >= '0' && c <= '9';
}

static bool bo_is_ascii_alnum(unsigned char c) {
    return bo_is_ascii_alpha(c) || bo_is_ascii_digit(c);
}

static unsigned char bo_ascii_lower(unsigned char c) {
    if (c >= 'A' && c <= 'Z') {
        return (unsigned char)(c - 'A' + 'a');
    }
    return c;
}

static bool bo_str_eq_ci(const char *a, const char *b) {
    if (a == NULL || b == NULL) {
        return false;
    }
    while (*a != '\0' && *b != '\0') {
        if (bo_ascii_lower((unsigned char)*a) != bo_ascii_lower((unsigned char)*b)) {
            return false;
        }
        a++;
        b++;
    }
    return *a == '\0' && *b == '\0';
}

/* Decode one UTF-8 scalar at `s[pos..len]`; returns byte length consumed (0 on EOF). */
static size_t utf8_decode(const char *s, size_t len, size_t pos, uint32_t *out_cp) {
    if (pos >= len) {
        return 0u;
    }
    unsigned char b0 = (unsigned char)s[pos];
    if (b0 < 0x80u) {
        *out_cp = (uint32_t)b0;
        return 1u;
    }
    if ((b0 & 0xE0u) == 0xC0u && pos + 1u < len) {
        unsigned char b1 = (unsigned char)s[pos + 1u];
        if ((b1 & 0xC0u) == 0x80u) {
            uint32_t cp = ((uint32_t)(b0 & 0x1Fu) << 6) | (uint32_t)(b1 & 0x3Fu);
            if (cp >= 0x80u) {
                *out_cp = cp;
                return 2u;
            }
        }
    } else if ((b0 & 0xF0u) == 0xE0u && pos + 2u < len) {
        unsigned char b1 = (unsigned char)s[pos + 1u];
        unsigned char b2 = (unsigned char)s[pos + 2u];
        if ((b1 & 0xC0u) == 0x80u && (b2 & 0xC0u) == 0x80u) {
            uint32_t cp = ((uint32_t)(b0 & 0x0Fu) << 12)
                | ((uint32_t)(b1 & 0x3Fu) << 6)
                | (uint32_t)(b2 & 0x3Fu);
            if (cp >= 0x800u && !(cp >= 0xD800u && cp <= 0xDFFFu)) {
                *out_cp = cp;
                return 3u;
            }
        }
    } else if ((b0 & 0xF8u) == 0xF0u && pos + 3u < len) {
        unsigned char b1 = (unsigned char)s[pos + 1u];
        unsigned char b2 = (unsigned char)s[pos + 2u];
        unsigned char b3 = (unsigned char)s[pos + 3u];
        if ((b1 & 0xC0u) == 0x80u && (b2 & 0xC0u) == 0x80u && (b3 & 0xC0u) == 0x80u) {
            uint32_t cp = ((uint32_t)(b0 & 0x07u) << 18)
                | ((uint32_t)(b1 & 0x3Fu) << 12)
                | ((uint32_t)(b2 & 0x3Fu) << 6)
                | (uint32_t)(b3 & 0x3Fu);
            if (cp >= 0x10000u && cp <= 0x10FFFFu) {
                *out_cp = cp;
                return 4u;
            }
        }
    }
    *out_cp = (uint32_t)b0;
    return 1u;
}

static bool cp_is_unicode_letter(uint32_t cp) {
    if ((cp >= 'A' && cp <= 'Z') || (cp >= 'a' && cp <= 'z')) {
        return true;
    }
    /* Latin-1 Supplement letters (excluding multiply/divide signs) */
    if (cp >= 0x00C0u && cp <= 0x00FFu && cp != 0x00D7u && cp != 0x00F7u) {
        return true;
    }
    /* Latin Extended-A/B (Polish ąćęłńóśźżĄĆĘŁŃÓŚŹŻ, Czech, etc.) */
    if (cp >= 0x0100u && cp <= 0x024Fu) {
        return true;
    }
    /* Greek, Cyrillic, Hebrew, Arabic, CJK, Hangul, Katakana, Hiragana */
    if ((cp >= 0x0370u && cp <= 0x03FFu)
        || (cp >= 0x0400u && cp <= 0x04FFu)
        || (cp >= 0x0590u && cp <= 0x05FFu)
        || (cp >= 0x0600u && cp <= 0x06FFu)
        || (cp >= 0x3040u && cp <= 0x30FFu)
        || (cp >= 0x4E00u && cp <= 0x9FFFu)
        || (cp >= 0xAC00u && cp <= 0xD7AFu)) {
        return true;
    }
    return false;
}

static bool cp_is_tag_start(uint32_t cp) {
    return cp_is_unicode_letter(cp) || cp == '_';
}

static bool cp_is_tag_body(uint32_t cp) {
    return cp_is_unicode_letter(cp)
        || (cp >= '0' && cp <= '9')
        || cp == '_'
        || cp == '-'
        || cp == '/';
}

static bool cp_is_word_char(uint32_t cp) {
    return cp_is_unicode_letter(cp) || (cp >= '0' && cp <= '9') || cp == '_';
}

static size_t prev_utf8_start(const char *s, size_t pos) {
    if (pos == 0u) {
        return 0u;
    }
    size_t p = pos - 1u;
    while (p > 0u && (((unsigned char)s[p]) & 0xC0u) == 0x80u) {
        p--;
    }
    return p;
}

/* ------------------------------------------------------------------------- */
/* Safety validators & wikilink vault-jail resolution                        */
/* ------------------------------------------------------------------------- */

bool brulion_outliner_is_safe_url(const char *raw_url) {
    if (raw_url == NULL) {
        return false;
    }
    /* Reject any ASCII control character anywhere in the raw string. */
    size_t raw_len = strlen(raw_url);
    for (size_t i = 0u; i < raw_len; ++i) {
        unsigned char c = (unsigned char)raw_url[i];
        if (c < 0x20u || c == 0x7Fu) {
            return false;
        }
    }
    size_t start = 0u;
    while (start < raw_len && raw_url[start] == ' ') {
        start++;
    }
    size_t end = raw_len;
    while (end > start && raw_url[end - 1u] == ' ') {
        end--;
    }
    if (start >= end) {
        return false;
    }
    const char *u = raw_url + start;
    size_t len = end - start;

    /* Reject protocol-relative URLs (`//example.com`, `\\server`). */
    if (len >= 2u && ((u[0] == '/' && u[1] == '/') || (u[0] == '\\' && u[1] == '\\'))) {
        return false;
    }
    if (u[0] == '\\') {
        return false;
    }

    /* Check for scheme delimiter `:` before first `/`, `?`, `#`. */
    size_t colon_idx = len;
    for (size_t i = 0u; i < len; ++i) {
        char c = u[i];
        if (c == '/' || c == '?' || c == '#') {
            break;
        }
        if (c == ':') {
            colon_idx = i;
            break;
        }
    }

    if (colon_idx < len) {
        /* Strict scheme allowlist: only http, https, mailto. */
        if (colon_idx == 0u) {
            return false;
        }
        char scheme[16];
        if (colon_idx >= sizeof(scheme)) {
            return false;
        }
        for (size_t i = 0u; i < colon_idx; ++i) {
            unsigned char c = (unsigned char)u[i];
            if (!bo_is_ascii_alnum(c) && c != '+' && c != '-' && c != '.') {
                return false;
            }
            scheme[i] = (char)bo_ascii_lower(c);
        }
        scheme[colon_idx] = '\0';
        if (strcmp(scheme, "https") == 0
            || strcmp(scheme, "http") == 0
            || strcmp(scheme, "mailto") == 0) {
            if (strcmp(scheme, "http") == 0 || strcmp(scheme, "https") == 0) {
                /* Require `://` and a non-empty host for http/https. */
                if (len <= colon_idx + 3u
                    || u[colon_idx + 1u] != '/'
                    || u[colon_idx + 2u] != '/') {
                    return false;
                }
            }
            return true;
        }
        return false;
    }

    /* No scheme prefix: reject embedded whitespace-obfuscated dangerous schemes or backslashes. */
    for (size_t i = 0u; i < len; ++i) {
        if (u[i] == '\\') {
            return false;
        }
    }
    return true;
}

static bool has_md_ext_ci(const char *path) {
    size_t len = strlen(path);
    return len >= 3u
        && path[len - 3u] == '.'
        && bo_ascii_lower((unsigned char)path[len - 2u]) == 'm'
        && bo_ascii_lower((unsigned char)path[len - 1u]) == 'd';
}

char *brulion_outliner_normalize_wikilink_path(const char *raw_target) {
    if (raw_target == NULL) {
        return NULL;
    }
    size_t raw_len = strlen(raw_target);
    for (size_t i = 0u; i < raw_len; ++i) {
        unsigned char c = (unsigned char)raw_target[i];
        if (c < 0x20u || c == 0x7Fu) {
            return NULL;
        }
    }
    size_t start = 0u;
    while (start < raw_len && raw_target[start] == ' ') {
        start++;
    }
    size_t end = raw_len;
    while (end > start && raw_target[end - 1u] == ' ') {
        end--;
    }
    /* Strip heading `#` or block `^` fragment suffix if present after note name. */
    for (size_t i = start; i < end; ++i) {
        if (raw_target[i] == '#' || raw_target[i] == '^') {
            end = i;
            break;
        }
    }
    while (end > start && raw_target[end - 1u] == ' ') {
        end--;
    }
    if (start >= end) {
        return NULL;
    }

    const char *s = raw_target + start;
    size_t len = end - start;

    if (s[0] == '/' || s[0] == '\\') {
        return NULL;
    }
    /* Reject Windows drive prefix like `C:\foo` or `C:foo`. */
    if (len >= 2u && bo_is_ascii_alpha((unsigned char)s[0]) && s[1] == ':') {
        return NULL;
    }
    /* Reject URL schemes (`://`, `javascript:`, `file:`, etc.). */
    if (strstr(s, "://") != NULL) {
        return NULL;
    }
    for (size_t i = 0u; i < len; ++i) {
        if (s[i] == ':') {
            return NULL;
        }
    }

    StrBuf out;
    sb_init(&out);
    size_t i = 0u;
    size_t parts = 0u;
    while (i < len) {
        while (i < len && (s[i] == '/' || s[i] == '\\')) {
            /* Reject backslash traversal outright as well as leading/empty edge cases. */
            if (s[i] == '\\') {
                sb_free(&out);
                return NULL;
            }
            i++;
        }
        if (i >= len) {
            break;
        }
        size_t seg_start = i;
        while (i < len && s[i] != '/' && s[i] != '\\') {
            i++;
        }
        size_t seg_len = i - seg_start;
        if (seg_len == 0u) {
            continue;
        }
        if (seg_len == 1u && s[seg_start] == '.') {
            continue;
        }
        if (seg_len == 2u && s[seg_start] == '.' && s[seg_start + 1u] == '.') {
            sb_free(&out);
            return NULL;
        }
        if (parts > 0u) {
            if (!sb_append_char(&out, '/')) {
                sb_free(&out);
                return NULL;
            }
        }
        if (!sb_append_mem(&out, s + seg_start, seg_len)) {
            sb_free(&out);
            return NULL;
        }
        parts++;
    }

    if (parts == 0u) {
        sb_free(&out);
        return NULL;
    }
    return sb_take(&out);
}

static const char *path_basename_ptr(const char *path) {
    const char *slash = strrchr(path, '/');
    return slash != NULL ? slash + 1 : path;
}

static char *strip_md_ext_dup(const char *name) {
    size_t len = strlen(name);
    if (has_md_ext_ci(name)) {
        return bo_strndup(name, len - 3u);
    }
    return bo_strdup(name);
}

char *brulion_outliner_resolve_wikilink_page(
    const char *raw_target,
    const char *const *pages,
    size_t page_count
) {
    if (pages == NULL || page_count == 0u) {
        return NULL;
    }
    char *norm = brulion_outliner_normalize_wikilink_path(raw_target);
    if (norm == NULL) {
        return NULL;
    }
    char *norm_md = NULL;
    if (!has_md_ext_ci(norm)) {
        size_t nlen = strlen(norm);
        norm_md = (char *)malloc(nlen + 4u);
        if (norm_md != NULL) {
            memcpy(norm_md, norm, nlen);
            memcpy(norm_md + nlen, ".md", 4u);
        }
    }

    char *match = NULL;

    /* 1. Exact relative path or exact + ".md" */
    for (size_t i = 0u; i < page_count; ++i) {
        const char *p = pages[i];
        if (p == NULL) {
            continue;
        }
        if (strcmp(p, norm) == 0 || (norm_md != NULL && strcmp(p, norm_md) == 0)) {
            match = bo_strdup(p);
            goto done;
        }
    }

    /* 2. Case-insensitive relative path or + ".md" */
    for (size_t i = 0u; i < page_count; ++i) {
        const char *p = pages[i];
        if (p == NULL) {
            continue;
        }
        if (bo_str_eq_ci(p, norm) || (norm_md != NULL && bo_str_eq_ci(p, norm_md))) {
            match = bo_strdup(p);
            goto done;
        }
    }

    /* 3. Basename match (only if query has no directory slash) */
    if (strchr(norm, '/') == NULL) {
        char *query_stem = strip_md_ext_dup(norm);
        const char *best = NULL;
        for (size_t i = 0u; i < page_count; ++i) {
            const char *p = pages[i];
            if (p == NULL) {
                continue;
            }
            const char *base = path_basename_ptr(p);
            char *base_stem = strip_md_ext_dup(base);
            bool eq = (strcmp(base, norm) == 0)
                || (norm_md != NULL && strcmp(base, norm_md) == 0)
                || bo_str_eq_ci(base_stem, query_stem);
            free(base_stem);
            if (eq) {
                if (best == NULL || strlen(p) < strlen(best)) {
                    best = p;
                }
            }
        }
        free(query_stem);
        if (best != NULL) {
            match = bo_strdup(best);
        }
    }

done:
    free(norm);
    free(norm_md);
    return match;
}

/* ------------------------------------------------------------------------- */
/* Inline Markdown span parser                                               */
/* ------------------------------------------------------------------------- */

typedef struct SpanVec {
    BrulionInlineSpan *items;
    size_t len;
    size_t cap;
} SpanVec;

static bool span_vec_push(
    SpanVec *vec,
    BrulionInlineSpanKind kind,
    const char *raw,
    size_t raw_len,
    const char *display,
    size_t display_len,
    const char *target,
    size_t target_len,
    bool is_safe_url
) {
    if (kind == BRULION_INLINE_TEXT && raw_len == 0u) {
        return true;
    }
    /* Coalesce adjacent plain text spans. */
    if (kind == BRULION_INLINE_TEXT && vec->len > 0u
        && vec->items[vec->len - 1u].kind == BRULION_INLINE_TEXT) {
        BrulionInlineSpan *prev = &vec->items[vec->len - 1u];
        size_t old_len = strlen(prev->raw_text);
        char *joined = (char *)realloc(prev->raw_text, old_len + raw_len + 1u);
        if (joined == NULL) {
            return false;
        }
        memcpy(joined + old_len, raw, raw_len);
        joined[old_len + raw_len] = '\0';
        prev->raw_text = joined;
        char *disp = bo_strndup(joined, old_len + raw_len);
        if (disp == NULL) {
            return false;
        }
        free(prev->display_text);
        prev->display_text = disp;
        return true;
    }

    if (vec->len == vec->cap) {
        size_t new_cap = vec->cap == 0u ? 8u : vec->cap * 2u;
        BrulionInlineSpan *next = (BrulionInlineSpan *)realloc(
            vec->items,
            new_cap * sizeof(BrulionInlineSpan)
        );
        if (next == NULL) {
            return false;
        }
        vec->items = next;
        vec->cap = new_cap;
    }
    BrulionInlineSpan *sp = &vec->items[vec->len];
    sp->kind = kind;
    sp->raw_text = bo_strndup(raw, raw_len);
    sp->display_text = bo_strndup(display, display_len);
    sp->target = bo_strndup(target, target_len);
    sp->is_safe_url = is_safe_url;
    if (sp->raw_text == NULL || sp->display_text == NULL || sp->target == NULL) {
        free(sp->raw_text);
        free(sp->display_text);
        free(sp->target);
        return false;
    }
    vec->len++;
    return true;
}

void brulion_inline_spans_free(BrulionInlineSpan *spans, size_t count) {
    if (spans == NULL) {
        return;
    }
    for (size_t i = 0u; i < count; ++i) {
        free(spans[i].raw_text);
        free(spans[i].display_text);
        free(spans[i].target);
    }
    free(spans);
}

static bool is_valid_block_id_char(unsigned char c) {
    return bo_is_ascii_alnum(c) || c == '_' || c == '-';
}

bool brulion_inline_parse(
    const char *text,
    BrulionInlineSpan **out_spans,
    size_t *out_count
) {
    if (out_spans != NULL) {
        *out_spans = NULL;
    }
    if (out_count != NULL) {
        *out_count = 0u;
    }
    if (text == NULL || text[0] == '\0') {
        return true;
    }
    size_t len = strlen(text);
    SpanVec vec = { NULL, 0u, 0u };
    size_t i = 0u;

    while (i < len) {
        char c = text[i];

        /* 1. Inline code span (`...` or ``...``) */
        if (c == '`') {
            size_t ticks = 0u;
            while (i + ticks < len && text[i + ticks] == '`') {
                ticks++;
            }
            size_t search = i + ticks;
            size_t close = len;
            while (search < len) {
                if (text[search] == '`') {
                    size_t run = 0u;
                    while (search + run < len && text[search + run] == '`') {
                        run++;
                    }
                    if (run == ticks) {
                        close = search;
                        break;
                    }
                    search += run;
                } else {
                    search++;
                }
            }
            if (close < len) {
                size_t raw_len = (close + ticks) - i;
                const char *inner = text + i + ticks;
                size_t inner_len = close - (i + ticks);
                if (!span_vec_push(&vec, BRULION_INLINE_CODE, text + i, raw_len, inner, inner_len, "", 0u, false)) {
                    goto oom;
                }
                i = close + ticks;
                continue;
            }
            /* Unclosed backtick(s): emit literal text */
            if (!span_vec_push(&vec, BRULION_INLINE_TEXT, text + i, ticks, text + i, ticks, "", 0u, false)) {
                goto oom;
            }
            i += ticks;
            continue;
        }

        /* 2. Wikilink [[target]] or [[target|alias]] */
        if (c == '[' && i + 1u < len && text[i + 1u] == '[') {
            size_t close = len;
            for (size_t j = i + 2u; j + 1u < len; ++j) {
                if (text[j] == '\n' || text[j] == '\r') {
                    break;
                }
                if (text[j] == ']' && text[j + 1u] == ']') {
                    close = j;
                    break;
                }
            }
            if (close < len && close > i + 2u) {
                const char *inner = text + i + 2u;
                size_t inner_len = close - (i + 2u);
                const char *pipe = (const char *)memchr(inner, '|', inner_len);
                const char *tgt = inner;
                size_t tgt_len = inner_len;
                const char *disp = inner;
                size_t disp_len = inner_len;
                if (pipe != NULL) {
                    tgt_len = (size_t)(pipe - inner);
                    disp = pipe + 1;
                    disp_len = inner_len - tgt_len - 1u;
                }
                /* Trim whitespace around target */
                while (tgt_len > 0u && tgt[0] == ' ') {
                    tgt++;
                    tgt_len--;
                }
                while (tgt_len > 0u && tgt[tgt_len - 1u] == ' ') {
                    tgt_len--;
                }
                if (tgt_len > 0u) {
                    if (disp_len == 0u) {
                        disp = tgt;
                        disp_len = tgt_len;
                    }
                    size_t raw_len = (close + 2u) - i;
                    if (!span_vec_push(&vec, BRULION_INLINE_WIKILINK, text + i, raw_len, disp, disp_len, tgt, tgt_len, true)) {
                        goto oom;
                    }
                    i = close + 2u;
                    continue;
                }
            }
        }

        /* 3. Block reference ((id)) */
        if (c == '(' && i + 1u < len && text[i + 1u] == '(') {
            size_t close = len;
            for (size_t j = i + 2u; j + 1u < len; ++j) {
                if (text[j] == '\n' || text[j] == '\r') {
                    break;
                }
                if (text[j] == ')' && text[j + 1u] == ')') {
                    close = j;
                    break;
                }
            }
            if (close < len && close > i + 2u) {
                const char *inner = text + i + 2u;
                size_t inner_len = close - (i + 2u);
                while (inner_len > 0u && inner[0] == ' ') {
                    inner++;
                    inner_len--;
                }
                while (inner_len > 0u && inner[inner_len - 1u] == ' ') {
                    inner_len--;
                }
                if (inner_len > 0u) {
                    size_t raw_len = (close + 2u) - i;
                    if (!span_vec_push(&vec, BRULION_INLINE_BLOCK_REF, text + i, raw_len, inner, inner_len, inner, inner_len, true)) {
                        goto oom;
                    }
                    i = close + 2u;
                    continue;
                }
            }
        }

        /* 4. Markdown link [label](url) */
        if (c == '[' && !(i + 1u < len && text[i + 1u] == '[')) {
            size_t rb = len;
            for (size_t j = i + 1u; j < len; ++j) {
                if (text[j] == '\n' || text[j] == '\r') {
                    break;
                }
                if (text[j] == '[') {
                    break;
                }
                if (text[j] == ']') {
                    rb = j;
                    break;
                }
            }
            if (rb < len && rb > i + 1u && rb + 1u < len && text[rb + 1u] == '(') {
                size_t j = rb + 2u;
                int paren_depth = 1;
                size_t rp = len;
                while (j < len) {
                    if (text[j] == '\n' || text[j] == '\r') {
                        break;
                    }
                    if (text[j] == '(') {
                        paren_depth++;
                    } else if (text[j] == ')') {
                        paren_depth--;
                        if (paren_depth == 0) {
                            rp = j;
                            break;
                        }
                    }
                    j++;
                }
                if (rp < len) {
                    const char *label = text + i + 1u;
                    size_t label_len = rb - (i + 1u);
                    const char *url = text + rb + 2u;
                    size_t url_len = rp - (rb + 2u);
                    char *url_z = bo_strndup(url, url_len);
                    bool safe = (url_z != NULL) && brulion_outliner_is_safe_url(url_z);
                    free(url_z);
                    size_t raw_len = (rp + 1u) - i;
                    if (!span_vec_push(&vec, BRULION_INLINE_LINK, text + i, raw_len, label, label_len, url, url_len, safe)) {
                        goto oom;
                    }
                    i = rp + 1u;
                    continue;
                }
            }
        }

        /* 5. Inline block anchor ^block-id (preceded by whitespace or at start) */
        if (c == '^' && (i == 0u || text[i - 1u] == ' ' || text[i - 1u] == '\t')) {
            size_t j = i + 1u;
            while (j < len && is_valid_block_id_char((unsigned char)text[j])) {
                j++;
            }
            if (j > i + 1u && (j == len || text[j] == ' ' || text[j] == '\t')) {
                const char *id = text + i + 1u;
                size_t id_len = j - (i + 1u);
                if (!span_vec_push(&vec, BRULION_INLINE_BLOCK_REF, text + i, j - i, text + i, j - i, id, id_len, true)) {
                    goto oom;
                }
                i = j;
                continue;
            }
        }

        /* 6. Unicode & nested #tag (ignoring mid-word #, pure digits, HTML entities) */
        if (c == '#') {
            bool valid_prev = true;
            if (i > 0u) {
                size_t p = prev_utf8_start(text, i);
                uint32_t prev_cp = 0u;
                (void)utf8_decode(text, len, p, &prev_cp);
                if (cp_is_word_char(prev_cp) || prev_cp == '/' || prev_cp == '&' || prev_cp == '#') {
                    valid_prev = false;
                }
            }
            if (valid_prev && i + 1u < len) {
                uint32_t first_cp = 0u;
                size_t step = utf8_decode(text, len, i + 1u, &first_cp);
                if (cp_is_tag_start(first_cp)) {
                    size_t j = i + 1u + step;
                    bool has_letter = cp_is_unicode_letter(first_cp);
                    while (j < len) {
                        uint32_t cp = 0u;
                        size_t s = utf8_decode(text, len, j, &cp);
                        if (!cp_is_tag_body(cp)) {
                            break;
                        }
                        if (cp_is_unicode_letter(cp)) {
                            has_letter = true;
                        }
                        j += s;
                    }
                    /* Trim trailing '/' from tag */
                    while (j > i + 1u && text[j - 1u] == '/') {
                        j--;
                    }
                    if (has_letter && j > i + 1u) {
                        const char *tag = text + i + 1u;
                        size_t tag_len = j - (i + 1u);
                        if (!span_vec_push(&vec, BRULION_INLINE_TAG, text + i, j - i, text + i, j - i, tag, tag_len, true)) {
                            goto oom;
                        }
                        i = j;
                        continue;
                    }
                }
            }
        }

        /* 7. Bold (**...** or __...__) */
        if ((c == '*' || c == '_') && i + 1u < len && text[i + 1u] == c) {
            bool valid_open = true;
            if (c == '_' && i > 0u) {
                size_t p = prev_utf8_start(text, i);
                uint32_t prev_cp = 0u;
                (void)utf8_decode(text, len, p, &prev_cp);
                if (cp_is_word_char(prev_cp)) {
                    valid_open = false;
                }
            }
            if (valid_open) {
                size_t close = len;
                for (size_t j = i + 2u; j + 1u < len; ++j) {
                    if (text[j] == c && text[j + 1u] == c && j > i + 2u) {
                        bool valid_close = true;
                        if (c == '_' && j + 2u < len) {
                            uint32_t next_cp = 0u;
                            (void)utf8_decode(text, len, j + 2u, &next_cp);
                            if (cp_is_word_char(next_cp)) {
                                valid_close = false;
                            }
                        }
                        if (valid_close) {
                            close = j;
                            break;
                        }
                    }
                }
                if (close < len) {
                    const char *inner = text + i + 2u;
                    size_t inner_len = close - (i + 2u);
                    if (!span_vec_push(&vec, BRULION_INLINE_BOLD, text + i, (close + 2u) - i, inner, inner_len, "", 0u, false)) {
                        goto oom;
                    }
                    i = close + 2u;
                    continue;
                }
            }
        }

        /* 8. Italic (*...* or _..._, ignoring snake_case) */
        if (c == '*' || c == '_') {
            bool valid_open = true;
            if (c == '_' && i > 0u) {
                size_t p = prev_utf8_start(text, i);
                uint32_t prev_cp = 0u;
                (void)utf8_decode(text, len, p, &prev_cp);
                if (cp_is_word_char(prev_cp)) {
                    valid_open = false;
                }
            }
            if (valid_open && i + 1u < len && text[i + 1u] != ' ' && text[i + 1u] != '\t' && text[i + 1u] != c) {
                size_t close = len;
                for (size_t j = i + 1u; j < len; ++j) {
                    if (text[j] == c && j > i + 1u && text[j - 1u] != ' ' && text[j - 1u] != '\t') {
                        bool valid_close = true;
                        if (c == '_' && j + 1u < len) {
                            uint32_t next_cp = 0u;
                            (void)utf8_decode(text, len, j + 1u, &next_cp);
                            if (cp_is_word_char(next_cp)) {
                                valid_close = false;
                            }
                        }
                        if (valid_close) {
                            close = j;
                            break;
                        }
                    }
                }
                if (close < len) {
                    const char *inner = text + i + 1u;
                    size_t inner_len = close - (i + 1u);
                    if (!span_vec_push(&vec, BRULION_INLINE_ITALIC, text + i, (close + 1u) - i, inner, inner_len, "", 0u, false)) {
                        goto oom;
                    }
                    i = close + 1u;
                    continue;
                }
            }
        }

        /* Fallback: advance one UTF-8 scalar as plain text */
        uint32_t cp = 0u;
        size_t step = utf8_decode(text, len, i, &cp);
        if (step == 0u) {
            break;
        }
        if (!span_vec_push(&vec, BRULION_INLINE_TEXT, text + i, step, text + i, step, "", 0u, false)) {
            goto oom;
        }
        i += step;
    }

    if (out_spans != NULL) {
        *out_spans = vec.items;
    } else {
        brulion_inline_spans_free(vec.items, vec.len);
    }
    if (out_count != NULL) {
        *out_count = vec.len;
    }
    return true;

oom:
    brulion_inline_spans_free(vec.items, vec.len);
    return false;
}

/* ------------------------------------------------------------------------- */
/* Block parser & lossless serializer                                        */
/* ------------------------------------------------------------------------- */

typedef struct LineSlice {
    const char *ptr;
    size_t len;
} LineSlice;

static bool line_is_blank(const LineSlice *ln) {
    for (size_t i = 0u; i < ln->len; ++i) {
        if (ln->ptr[i] != ' ' && ln->ptr[i] != '\t') {
            return false;
        }
    }
    return true;
}

static size_t count_leading_indent_bytes(const char *s, size_t len, int *out_level) {
    size_t i = 0u;
    int cols = 0;
    while (i < len && (s[i] == ' ' || s[i] == '\t')) {
        cols += (s[i] == '\t') ? 2 : 1;
        i++;
    }
    if (out_level != NULL) {
        *out_level = cols / 2;
    }
    return i;
}

static bool line_trimmed_eq(const LineSlice *ln, const char *lit) {
    size_t s = 0u;
    size_t e = ln->len;
    while (s < e && (ln->ptr[s] == ' ' || ln->ptr[s] == '\t')) {
        s++;
    }
    while (e > s && (ln->ptr[e - 1u] == ' ' || ln->ptr[e - 1u] == '\t')) {
        e--;
    }
    size_t llen = strlen(lit);
    return (e - s) == llen && memcmp(ln->ptr + s, lit, llen) == 0;
}

static bool is_horizontal_rule_line(const LineSlice *ln) {
    size_t s = 0u;
    while (s < ln->len && (ln->ptr[s] == ' ' || ln->ptr[s] == '\t')) {
        s++;
    }
    if (s >= ln->len) {
        return false;
    }
    char ch = ln->ptr[s];
    if (ch != '-' && ch != '*' && ch != '_') {
        return false;
    }
    size_t count = 0u;
    for (size_t i = s; i < ln->len; ++i) {
        char c = ln->ptr[i];
        if (c == ch) {
            count++;
        } else if (c != ' ' && c != '\t') {
            return false;
        }
    }
    return count >= 3u;
}

static bool is_fence_open(const LineSlice *ln, char *out_ch, size_t *out_count, char **out_info) {
    size_t s = 0u;
    while (s < ln->len && (ln->ptr[s] == ' ' || ln->ptr[s] == '\t')) {
        s++;
    }
    if (s + 3u > ln->len) {
        return false;
    }
    char ch = ln->ptr[s];
    if (ch != '`' && ch != '~') {
        return false;
    }
    size_t run = 0u;
    while (s + run < ln->len && ln->ptr[s + run] == ch) {
        run++;
    }
    if (run < 3u) {
        return false;
    }
    size_t info_start = s + run;
    size_t info_end = ln->len;
    while (info_start < info_end && (ln->ptr[info_start] == ' ' || ln->ptr[info_start] == '\t')) {
        info_start++;
    }
    while (info_end > info_start && (ln->ptr[info_end - 1u] == ' ' || ln->ptr[info_end - 1u] == '\t')) {
        info_end--;
    }
    if (ch == '`' && memchr(ln->ptr + info_start, '`', info_end - info_start) != NULL) {
        return false;
    }
    *out_ch = ch;
    *out_count = run;
    *out_info = bo_strndup(ln->ptr + info_start, info_end - info_start);
    return true;
}

static bool is_fence_close(const LineSlice *ln, char ch, size_t min_count) {
    size_t s = 0u;
    while (s < ln->len && (ln->ptr[s] == ' ' || ln->ptr[s] == '\t')) {
        s++;
    }
    size_t run = 0u;
    while (s + run < ln->len && ln->ptr[s + run] == ch) {
        run++;
    }
    if (run < min_count) {
        return false;
    }
    for (size_t i = s + run; i < ln->len; ++i) {
        if (ln->ptr[i] != ' ' && ln->ptr[i] != '\t') {
            return false;
        }
    }
    return true;
}

static bool line_has_pipe(const LineSlice *ln) {
    return memchr(ln->ptr, '|', ln->len) != NULL;
}

static bool is_table_delim_line(const LineSlice *ln) {
    size_t dashes = 0u;
    size_t pipes = 0u;
    bool has_non_ws = false;
    for (size_t i = 0u; i < ln->len; ++i) {
        char c = ln->ptr[i];
        if (c == ' ' || c == '\t') {
            continue;
        }
        has_non_ws = true;
        if (c == '-') {
            dashes++;
        } else if (c == '|') {
            pipes++;
        } else if (c != ':') {
            return false;
        }
    }
    return has_non_ws && dashes >= 1u && pipes >= 1u;
}

static bool is_callout_start(const LineSlice *ln) {
    size_t s = 0u;
    while (s < ln->len && (ln->ptr[s] == ' ' || ln->ptr[s] == '\t')) {
        s++;
    }
    if (s >= ln->len || ln->ptr[s] != '>') {
        return false;
    }
    s++;
    if (s < ln->len && ln->ptr[s] == ' ') {
        s++;
    }
    if (s + 3u >= ln->len || ln->ptr[s] != '[' || ln->ptr[s + 1u] != '!') {
        return false;
    }
    size_t j = s + 2u;
    size_t type_len = 0u;
    while (j < ln->len && (bo_is_ascii_alnum((unsigned char)ln->ptr[j]) || ln->ptr[j] == '-' || ln->ptr[j] == '_')) {
        j++;
        type_len++;
    }
    return type_len > 0u && j < ln->len && ln->ptr[j] == ']';
}

static bool is_quote_line(const LineSlice *ln) {
    size_t s = 0u;
    while (s < ln->len && (ln->ptr[s] == ' ' || ln->ptr[s] == '\t')) {
        s++;
    }
    return s < ln->len && ln->ptr[s] == '>';
}

static char *join_lines(const LineSlice *lines, size_t start, size_t count, const char *le) {
    StrBuf sb;
    sb_init(&sb);
    for (size_t i = 0u; i < count; ++i) {
        if (i > 0u && !sb_append_str(&sb, le)) {
            sb_free(&sb);
            return NULL;
        }
        if (!sb_append_mem(&sb, lines[start + i].ptr, lines[start + i].len)) {
            sb_free(&sb);
            return NULL;
        }
    }
    return sb_take(&sb);
}

static bool parse_lines(
    const char *markdown,
    LineSlice **out_lines,
    size_t *out_count,
    char **out_le,
    bool *out_ends_nl
) {
    *out_lines = NULL;
    *out_count = 0u;
    *out_ends_nl = false;

    const char *src = markdown != NULL ? markdown : "";
    size_t len = strlen(src);
    bool has_crlf = (strstr(src, "\r\n") != NULL);
    const char *le = has_crlf ? "\r\n" : "\n";
    *out_le = bo_strdup(le);
    if (*out_le == NULL) {
        return false;
    }
    if (len == 0u) {
        return true;
    }
    *out_ends_nl = (src[len - 1u] == '\n');

    size_t cap = 16u;
    size_t count = 0u;
    LineSlice *lines = (LineSlice *)malloc(cap * sizeof(LineSlice));
    if (lines == NULL) {
        free(*out_le);
        *out_le = NULL;
        return false;
    }

    size_t start = 0u;
    for (size_t i = 0u; i <= len; ++i) {
        bool at_end = (i == len);
        bool at_nl = (!at_end && src[i] == '\n');
        if (!at_end && !at_nl) {
            continue;
        }
        /* Don't emit an extra phantom empty line after the final trailing newline. */
        if (at_end && *out_ends_nl && start == len) {
            break;
        }
        size_t line_end = i;
        if (has_crlf && line_end > start && src[line_end - 1u] == '\r') {
            line_end--;
        }
        if (count == cap) {
            cap *= 2u;
            LineSlice *next = (LineSlice *)realloc(lines, cap * sizeof(LineSlice));
            if (next == NULL) {
                free(lines);
                free(*out_le);
                *out_le = NULL;
                return false;
            }
            lines = next;
        }
        lines[count].ptr = src + start;
        lines[count].len = line_end - start;
        count++;
        start = i + 1u;
    }

    *out_lines = lines;
    *out_count = count;
    return true;
}

static bool block_vec_push(
    BrulionBlockNode **arr,
    size_t *len,
    size_t *cap,
    const BrulionBlockNode *node
) {
    if (*len == *cap) {
        size_t new_cap = *cap == 0u ? 16u : (*cap * 2u);
        BrulionBlockNode *next = (BrulionBlockNode *)realloc(
            *arr,
            new_cap * sizeof(BrulionBlockNode)
        );
        if (next == NULL) {
            return false;
        }
        *arr = next;
        *cap = new_cap;
    }
    (*arr)[*len] = *node;
    (*arr)[*len].index = *len;
    (*len)++;
    return true;
}

static void block_node_free(BrulionBlockNode *b) {
    free(b->indent_prefix);
    free(b->prefix);
    free(b->marker);
    free(b->content);
    free(b->raw_block);
    brulion_inline_spans_free(b->spans, b->span_count);
}

void brulion_doc_free(BrulionParsedDocument *doc) {
    if (doc == NULL) {
        return;
    }
    for (size_t i = 0u; i < doc->block_count; ++i) {
        block_node_free(&doc->blocks[i]);
    }
    free(doc->blocks);
    free(doc->line_ending);
    free(doc);
}

static void compute_has_children(BrulionParsedDocument *doc) {
    size_t n = doc->block_count;
    for (size_t i = 0u; i < n; ++i) {
        BrulionBlockNode *b = &doc->blocks[i];
        b->has_children = false;
        if (b->kind == BRULION_BLOCK_HEADING) {
            if (i + 1u < n) {
                for (size_t j = i + 1u; j < n; ++j) {
                    if (doc->blocks[j].kind == BRULION_BLOCK_HEADING
                        && doc->blocks[j].heading_level <= b->heading_level) {
                        break;
                    }
                    if (doc->blocks[j].kind != BRULION_BLOCK_BLANK) {
                        b->has_children = true;
                        break;
                    }
                }
            }
        } else if (b->kind == BRULION_BLOCK_BULLET
                   || b->kind == BRULION_BLOCK_ORDERED
                   || b->kind == BRULION_BLOCK_TASK
                   || b->kind == BRULION_BLOCK_QUOTE) {
            for (size_t j = i + 1u; j < n; ++j) {
                if (doc->blocks[j].kind == BRULION_BLOCK_BLANK) {
                    continue;
                }
                if (doc->blocks[j].indent_level > b->indent_level) {
                    b->has_children = true;
                }
                break;
            }
        }
    }
}

BrulionParsedDocument *brulion_doc_parse(const char *markdown) {
    BrulionParsedDocument *doc = (BrulionParsedDocument *)calloc(1u, sizeof(*doc));
    if (doc == NULL) {
        return NULL;
    }

    LineSlice *lines = NULL;
    size_t line_count = 0u;
    if (!parse_lines(markdown, &lines, &line_count, &doc->line_ending, &doc->ends_with_newline)) {
        free(doc);
        return NULL;
    }

    BrulionBlockNode *blocks = NULL;
    size_t b_len = 0u;
    size_t b_cap = 0u;
    size_t i = 0u;

    while (i < line_count) {
        const LineSlice *ln = &lines[i];
        BrulionBlockNode node;
        memset(&node, 0, sizeof(node));
        node.line_index = i;
        node.line_count = 1u;

        /* 1. Leading YAML frontmatter anchored strictly at line 0 */
        if (i == 0u && line_trimmed_eq(ln, "---")) {
            size_t close = line_count;
            for (size_t j = 1u; j < line_count; ++j) {
                if (line_trimmed_eq(&lines[j], "---") || line_trimmed_eq(&lines[j], "...")) {
                    close = j;
                    break;
                }
            }
            if (close < line_count) {
                node.kind = BRULION_BLOCK_FRONTMATTER;
                node.line_count = close + 1u;
                node.indent_prefix = bo_strdup("");
                node.prefix = bo_strdup("");
                node.marker = bo_strdup("---");
                node.raw_block = join_lines(lines, 0u, close + 1u, doc->line_ending);
                node.content = (close > 1u)
                    ? join_lines(lines, 1u, close - 1u, doc->line_ending)
                    : bo_strdup("");
                if (!block_vec_push(&blocks, &b_len, &b_cap, &node)) {
                    block_node_free(&node);
                    goto oom;
                }
                i = close + 1u;
                continue;
            }
        }

        /* 2. Fenced code block (unclosed preserved verbatim) */
        char fence_ch = '\0';
        size_t fence_cnt = 0u;
        char *fence_info = NULL;
        if (is_fence_open(ln, &fence_ch, &fence_cnt, &fence_info)) {
            size_t end = line_count;
            size_t j = i + 1u;
            while (j < line_count) {
                if (is_fence_close(&lines[j], fence_ch, fence_cnt)) {
                    end = j + 1u;
                    break;
                }
                j++;
            }
            int lvl = 0;
            size_t ind = count_leading_indent_bytes(ln->ptr, ln->len, &lvl);
            node.kind = BRULION_BLOCK_CODE_FENCE;
            node.line_count = end - i;
            node.indent_level = lvl;
            node.indent_prefix = bo_strndup(ln->ptr, ind);
            node.prefix = bo_strdup("");
            node.marker = fence_info != NULL ? fence_info : bo_strdup("");
            node.raw_block = join_lines(lines, i, end - i, doc->line_ending);
            if (end > i + 2u && is_fence_close(&lines[end - 1u], fence_ch, fence_cnt)) {
                node.content = join_lines(lines, i + 1u, (end - i) - 2u, doc->line_ending);
            } else if (end > i + 1u && !is_fence_close(&lines[end - 1u], fence_ch, fence_cnt)) {
                node.content = join_lines(lines, i + 1u, (end - i) - 1u, doc->line_ending);
            } else {
                node.content = bo_strdup("");
            }
            if (!block_vec_push(&blocks, &b_len, &b_cap, &node)) {
                block_node_free(&node);
                goto oom;
            }
            i = end;
            continue;
        }
        free(fence_info);

        /* 3. Math block ($$...$$ single-line or multiline, unclosed preserved) */
        {
            int lvl = 0;
            size_t ind = count_leading_indent_bytes(ln->ptr, ln->len, &lvl);
            size_t r_end = ln->len;
            while (r_end > ind && (ln->ptr[r_end - 1u] == ' ' || ln->ptr[r_end - 1u] == '\t')) {
                r_end--;
            }
            size_t tlen = r_end - ind;
            if (tlen >= 2u && ln->ptr[ind] == '$' && ln->ptr[ind + 1u] == '$') {
                if (tlen == 2u) {
                    size_t end = line_count;
                    for (size_t j = i + 1u; j < line_count; ++j) {
                        if (line_trimmed_eq(&lines[j], "$$")) {
                            end = j + 1u;
                            break;
                        }
                    }
                    node.kind = BRULION_BLOCK_MATH;
                    node.line_count = end - i;
                    node.indent_level = lvl;
                    node.indent_prefix = bo_strndup(ln->ptr, ind);
                    node.prefix = bo_strdup("");
                    node.marker = bo_strdup("$$");
                    node.raw_block = join_lines(lines, i, end - i, doc->line_ending);
                    if (end > i + 2u && line_trimmed_eq(&lines[end - 1u], "$$")) {
                        node.content = join_lines(lines, i + 1u, (end - i) - 2u, doc->line_ending);
                    } else if (end > i + 1u && !line_trimmed_eq(&lines[end - 1u], "$$")) {
                        node.content = join_lines(lines, i + 1u, (end - i) - 1u, doc->line_ending);
                    } else {
                        node.content = bo_strdup("");
                    }
                    if (!block_vec_push(&blocks, &b_len, &b_cap, &node)) {
                        block_node_free(&node);
                        goto oom;
                    }
                    i = end;
                    continue;
                } else if (tlen >= 4u && ln->ptr[r_end - 2u] == '$' && ln->ptr[r_end - 1u] == '$') {
                    node.kind = BRULION_BLOCK_MATH;
                    node.line_count = 1u;
                    node.indent_level = lvl;
                    node.indent_prefix = bo_strndup(ln->ptr, ind);
                    node.prefix = bo_strdup("");
                    node.marker = bo_strdup("$$");
                    node.raw_block = bo_strndup(ln->ptr, ln->len);
                    node.content = bo_strndup(ln->ptr + ind + 2u, tlen - 4u);
                    if (!block_vec_push(&blocks, &b_len, &b_cap, &node)) {
                        block_node_free(&node);
                        goto oom;
                    }
                    i++;
                    continue;
                }
            }
        }

        /* 4. Pipe table */
        if (line_has_pipe(ln) && i + 1u < line_count && is_table_delim_line(&lines[i + 1u])) {
            size_t end = i + 2u;
            while (end < line_count && !line_is_blank(&lines[end]) && line_has_pipe(&lines[end])) {
                end++;
            }
            int lvl = 0;
            size_t ind = count_leading_indent_bytes(ln->ptr, ln->len, &lvl);
            node.kind = BRULION_BLOCK_TABLE;
            node.line_count = end - i;
            node.indent_level = lvl;
            node.indent_prefix = bo_strndup(ln->ptr, ind);
            node.prefix = bo_strdup("");
            node.marker = bo_strdup("|");
            node.raw_block = join_lines(lines, i, end - i, doc->line_ending);
            node.content = bo_strdup(node.raw_block);
            if (!block_vec_push(&blocks, &b_len, &b_cap, &node)) {
                block_node_free(&node);
                goto oom;
            }
            i = end;
            continue;
        }

        /* 5. Multiline callout (> [!TYPE]...) */
        if (is_callout_start(ln)) {
            size_t end = i + 1u;
            while (end < line_count && is_quote_line(&lines[end])) {
                end++;
            }
            int lvl = 0;
            size_t ind = count_leading_indent_bytes(ln->ptr, ln->len, &lvl);
            size_t p_end = ind + 1u;
            if (p_end < ln->len && ln->ptr[p_end] == ' ') {
                p_end++;
            }
            /* Extract callout type token */
            const char *bang = ln->ptr + p_end + 2u;
            size_t tlen = 0u;
            while (p_end + 2u + tlen < ln->len && ln->ptr[p_end + 2u + tlen] != ']') {
                tlen++;
            }
            node.kind = BRULION_BLOCK_CALLOUT;
            node.line_count = end - i;
            node.indent_level = lvl;
            node.indent_prefix = bo_strndup(ln->ptr, ind);
            node.prefix = bo_strndup(ln->ptr + ind, p_end - ind);
            node.marker = bo_strndup(bang, tlen);
            node.raw_block = join_lines(lines, i, end - i, doc->line_ending);
            /* Content = first line body after `> ` + remaining lines verbatim */
            if (end == i + 1u) {
                node.content = bo_strndup(ln->ptr + p_end, ln->len - p_end);
            } else {
                StrBuf csb;
                sb_init(&csb);
                (void)sb_append_mem(&csb, ln->ptr + p_end, ln->len - p_end);
                for (size_t j = i + 1u; j < end; ++j) {
                    size_t j_ind = count_leading_indent_bytes(lines[j].ptr, lines[j].len, NULL);
                    size_t jp = j_ind + 1u;
                    if (jp < lines[j].len && lines[j].ptr[jp] == ' ') {
                        jp++;
                    }
                    (void)sb_append_str(&csb, doc->line_ending);
                    (void)sb_append_mem(&csb, lines[j].ptr + jp, lines[j].len - jp);
                }
                node.content = sb_take(&csb);
            }
            (void)brulion_inline_parse(node.content, &node.spans, &node.span_count);
            if (!block_vec_push(&blocks, &b_len, &b_cap, &node)) {
                block_node_free(&node);
                goto oom;
            }
            i = end;
            continue;
        }

        /* 6. Blank line */
        if (line_is_blank(ln)) {
            node.kind = BRULION_BLOCK_BLANK;
            node.indent_prefix = bo_strdup("");
            node.prefix = bo_strdup("");
            node.marker = bo_strdup("");
            node.content = bo_strdup("");
            node.raw_block = bo_strndup(ln->ptr, ln->len);
            if (!block_vec_push(&blocks, &b_len, &b_cap, &node)) {
                block_node_free(&node);
                goto oom;
            }
            i++;
            continue;
        }

        /* 7. Horizontal rule */
        if (is_horizontal_rule_line(ln)) {
            int lvl = 0;
            size_t ind = count_leading_indent_bytes(ln->ptr, ln->len, &lvl);
            node.kind = BRULION_BLOCK_HORIZONTAL_RULE;
            node.indent_level = lvl;
            node.indent_prefix = bo_strndup(ln->ptr, ind);
            node.prefix = bo_strdup("");
            node.marker = bo_strdup("---");
            node.content = bo_strndup(ln->ptr + ind, ln->len - ind);
            node.raw_block = bo_strndup(ln->ptr, ln->len);
            if (!block_vec_push(&blocks, &b_len, &b_cap, &node)) {
                block_node_free(&node);
                goto oom;
            }
            i++;
            continue;
        }

        int lvl = 0;
        size_t ind = count_leading_indent_bytes(ln->ptr, ln->len, &lvl);
        const char *rest = ln->ptr + ind;
        size_t rest_len = ln->len - ind;

        /* 8. Heading (H1-H6) */
        if (rest_len > 0u && rest[0] == '#') {
            size_t hashes = 0u;
            while (hashes < rest_len && hashes < 7u && rest[hashes] == '#') {
                hashes++;
            }
            if (hashes >= 1u && hashes <= 6u
                && (hashes == rest_len || rest[hashes] == ' ' || rest[hashes] == '\t')) {
                size_t p_end = hashes;
                while (p_end < rest_len && (rest[p_end] == ' ' || rest[p_end] == '\t')) {
                    p_end++;
                }
                node.kind = BRULION_BLOCK_HEADING;
                node.indent_level = lvl;
                node.heading_level = (int)hashes;
                node.indent_prefix = bo_strndup(ln->ptr, ind);
                node.prefix = bo_strndup(rest, p_end);
                node.marker = bo_strndup(rest, hashes);
                node.content = bo_strndup(rest + p_end, rest_len - p_end);
                node.raw_block = bo_strndup(ln->ptr, ln->len);
                (void)brulion_inline_parse(node.content, &node.spans, &node.span_count);
                if (!block_vec_push(&blocks, &b_len, &b_cap, &node)) {
                    block_node_free(&node);
                    goto oom;
                }
                i++;
                continue;
            }
        }

        /* 9. Task checkbox or Bullet list (- / * / +) */
        if (rest_len >= 2u
            && (rest[0] == '-' || rest[0] == '*' || rest[0] == '+')
            && (rest[1] == ' ' || rest[1] == '\t')) {
            size_t after_m = 1u;
            while (after_m < rest_len && (rest[after_m] == ' ' || rest[after_m] == '\t')) {
                after_m++;
            }
            if (after_m + 3u <= rest_len
                && rest[after_m] == '['
                && (rest[after_m + 1u] == ' ' || rest[after_m + 1u] == 'x' || rest[after_m + 1u] == 'X')
                && rest[after_m + 2u] == ']'
                && (after_m + 3u == rest_len || rest[after_m + 3u] == ' ' || rest[after_m + 3u] == '\t')) {
                size_t p_end = after_m + 3u;
                if (p_end < rest_len && (rest[p_end] == ' ' || rest[p_end] == '\t')) {
                    p_end++;
                }
                node.kind = BRULION_BLOCK_TASK;
                node.indent_level = lvl;
                node.is_checked = (rest[after_m + 1u] == 'x' || rest[after_m + 1u] == 'X');
                node.indent_prefix = bo_strndup(ln->ptr, ind);
                node.prefix = bo_strndup(rest, p_end);
                node.marker = bo_strndup(rest, 1u);
                node.content = bo_strndup(rest + p_end, rest_len - p_end);
                node.raw_block = bo_strndup(ln->ptr, ln->len);
                (void)brulion_inline_parse(node.content, &node.spans, &node.span_count);
                if (!block_vec_push(&blocks, &b_len, &b_cap, &node)) {
                    block_node_free(&node);
                    goto oom;
                }
                i++;
                continue;
            }
            node.kind = BRULION_BLOCK_BULLET;
            node.indent_level = lvl;
            node.indent_prefix = bo_strndup(ln->ptr, ind);
            node.prefix = bo_strndup(rest, after_m);
            node.marker = bo_strndup(rest, 1u);
            node.content = bo_strndup(rest + after_m, rest_len - after_m);
            node.raw_block = bo_strndup(ln->ptr, ln->len);
            (void)brulion_inline_parse(node.content, &node.spans, &node.span_count);
            if (!block_vec_push(&blocks, &b_len, &b_cap, &node)) {
                block_node_free(&node);
                goto oom;
            }
            i++;
            continue;
        }

        /* 10. Ordered list (digits + . or ) + space/tab) */
        if (rest_len >= 3u && bo_is_ascii_digit((unsigned char)rest[0])) {
            size_t d = 0u;
            while (d < rest_len && bo_is_ascii_digit((unsigned char)rest[d])) {
                d++;
            }
            if (d < rest_len && (rest[d] == '.' || rest[d] == ')')
                && d + 1u < rest_len && (rest[d + 1u] == ' ' || rest[d + 1u] == '\t')) {
                size_t p_end = d + 1u;
                while (p_end < rest_len && (rest[p_end] == ' ' || rest[p_end] == '\t')) {
                    p_end++;
                }
                node.kind = BRULION_BLOCK_ORDERED;
                node.indent_level = lvl;
                node.indent_prefix = bo_strndup(ln->ptr, ind);
                node.prefix = bo_strndup(rest, p_end);
                node.marker = bo_strndup(rest, d + 1u);
                node.content = bo_strndup(rest + p_end, rest_len - p_end);
                node.raw_block = bo_strndup(ln->ptr, ln->len);
                (void)brulion_inline_parse(node.content, &node.spans, &node.span_count);
                if (!block_vec_push(&blocks, &b_len, &b_cap, &node)) {
                    block_node_free(&node);
                    goto oom;
                }
                i++;
                continue;
            }
        }

        /* 11. Quote line */
        if (rest_len >= 1u && rest[0] == '>') {
            size_t p_end = 1u;
            if (p_end < rest_len && rest[p_end] == ' ') {
                p_end++;
            }
            node.kind = BRULION_BLOCK_QUOTE;
            node.indent_level = lvl;
            node.indent_prefix = bo_strndup(ln->ptr, ind);
            node.prefix = bo_strndup(rest, p_end);
            node.marker = bo_strdup(">");
            node.content = bo_strndup(rest + p_end, rest_len - p_end);
            node.raw_block = bo_strndup(ln->ptr, ln->len);
            (void)brulion_inline_parse(node.content, &node.spans, &node.span_count);
            if (!block_vec_push(&blocks, &b_len, &b_cap, &node)) {
                block_node_free(&node);
                goto oom;
            }
            i++;
            continue;
        }

        /* 12. Plain paragraph line */
        node.kind = BRULION_BLOCK_PARAGRAPH;
        node.indent_level = lvl;
        node.indent_prefix = bo_strndup(ln->ptr, ind);
        node.prefix = bo_strdup("");
        node.marker = bo_strdup("");
        node.content = bo_strndup(rest, rest_len);
        node.raw_block = bo_strndup(ln->ptr, ln->len);
        (void)brulion_inline_parse(node.content, &node.spans, &node.span_count);
        if (!block_vec_push(&blocks, &b_len, &b_cap, &node)) {
            block_node_free(&node);
            goto oom;
        }
        i++;
    }

    free(lines);
    doc->blocks = blocks;
    doc->block_count = b_len;
    compute_has_children(doc);
    return doc;

oom:
    free(lines);
    for (size_t k = 0u; k < b_len; ++k) {
        block_node_free(&blocks[k]);
    }
    free(blocks);
    brulion_doc_free(doc);
    return NULL;
}

char *brulion_doc_serialize(const BrulionParsedDocument *doc) {
    if (doc == NULL || doc->block_count == 0u) {
        return bo_strdup("");
    }
    const char *le = doc->line_ending != NULL ? doc->line_ending : "\n";
    StrBuf sb;
    sb_init(&sb);
    for (size_t i = 0u; i < doc->block_count; ++i) {
        if (i > 0u && !sb_append_str(&sb, le)) {
            sb_free(&sb);
            return NULL;
        }
        if (!sb_append_str(&sb, doc->blocks[i].raw_block)) {
            sb_free(&sb);
            return NULL;
        }
    }
    if (doc->ends_with_newline && !sb_append_str(&sb, le)) {
        sb_free(&sb);
        return NULL;
    }
    return sb_take(&sb);
}

size_t brulion_doc_first_body_index(const BrulionParsedDocument *doc) {
    if (doc == NULL || doc->block_count == 0u) {
        return 0u;
    }
    if (doc->blocks[0].kind == BRULION_BLOCK_FRONTMATTER) {
        return doc->block_count > 1u ? 1u : 0u;
    }
    return 0u;
}

bool brulion_block_is_foldable(const BrulionBlockNode *block) {
    if (block == NULL) {
        return false;
    }
    if (block->has_children) {
        return true;
    }
    switch (block->kind) {
    case BRULION_BLOCK_CODE_FENCE:
    case BRULION_BLOCK_FRONTMATTER:
    case BRULION_BLOCK_TABLE:
    case BRULION_BLOCK_MATH:
    case BRULION_BLOCK_CALLOUT:
        return true;
    default:
        return false;
    }
}

bool brulion_block_is_editable_single_line(const BrulionBlockNode *block) {
    if (block == NULL) {
        return false;
    }
    switch (block->kind) {
    case BRULION_BLOCK_PARAGRAPH:
    case BRULION_BLOCK_HEADING:
    case BRULION_BLOCK_BULLET:
    case BRULION_BLOCK_ORDERED:
    case BRULION_BLOCK_TASK:
    case BRULION_BLOCK_QUOTE:
        return true;
    default:
        return false;
    }
}

const char *brulion_block_kind_glyph(const BrulionBlockNode *block) {
    if (block == NULL) {
        return "";
    }
    switch (block->kind) {
    case BRULION_BLOCK_HEADING:
        switch (block->heading_level) {
        case 1: return "H1";
        case 2: return "H2";
        case 3: return "H3";
        case 4: return "H4";
        case 5: return "H5";
        default: return "H6";
        }
    case BRULION_BLOCK_BULLET: return "•";
    case BRULION_BLOCK_ORDERED: return block->marker != NULL && block->marker[0] != '\0' ? block->marker : "1.";
    case BRULION_BLOCK_TASK: return block->is_checked ? "☑" : "☐";
    case BRULION_BLOCK_QUOTE: return "│";
    case BRULION_BLOCK_CALLOUT: return "!";
    case BRULION_BLOCK_CODE_FENCE: return "<>";
    case BRULION_BLOCK_TABLE: return "▦";
    case BRULION_BLOCK_MATH: return "∑";
    case BRULION_BLOCK_FRONTMATTER: return "---";
    case BRULION_BLOCK_HORIZONTAL_RULE: return "―";
    case BRULION_BLOCK_BLANK: return "";
    case BRULION_BLOCK_PARAGRAPH:
    default:
        return "¶";
    }
}

static bool index_in_list(const size_t *arr, size_t count, size_t needle) {
    for (size_t i = 0u; i < count; ++i) {
        if (arr[i] == needle) {
            return true;
        }
    }
    return false;
}

void brulion_doc_compute_hidden_mask(
    const BrulionParsedDocument *doc,
    const size_t *collapsed_indices,
    size_t collapsed_count,
    bool *out_hidden
) {
    if (doc == NULL || out_hidden == NULL || doc->block_count == 0u) {
        return;
    }
    size_t n = doc->block_count;
    for (size_t i = 0u; i < n; ++i) {
        out_hidden[i] = false;
    }
    if (collapsed_indices == NULL || collapsed_count == 0u) {
        return;
    }

    for (size_t i = 0u; i < n; ++i) {
        if (out_hidden[i] || !index_in_list(collapsed_indices, collapsed_count, i)) {
            continue;
        }
        const BrulionBlockNode *b = &doc->blocks[i];
        if (b->kind == BRULION_BLOCK_HEADING) {
            for (size_t j = i + 1u; j < n; ++j) {
                if (doc->blocks[j].kind == BRULION_BLOCK_HEADING
                    && doc->blocks[j].heading_level <= b->heading_level) {
                    break;
                }
                out_hidden[j] = true;
            }
        } else if (b->has_children) {
            for (size_t j = i + 1u; j < n; ++j) {
                if (doc->blocks[j].kind == BRULION_BLOCK_BLANK) {
                    /* Only hide blank if another child follows it */
                    bool child_after = false;
                    for (size_t k = j + 1u; k < n; ++k) {
                        if (doc->blocks[k].kind == BRULION_BLOCK_BLANK) {
                            continue;
                        }
                        if (doc->blocks[k].indent_level > b->indent_level) {
                            child_after = true;
                        }
                        break;
                    }
                    if (!child_after) {
                        break;
                    }
                    out_hidden[j] = true;
                    continue;
                }
                if (doc->blocks[j].indent_level <= b->indent_level) {
                    break;
                }
                out_hidden[j] = true;
            }
        }
    }
}

/* ------------------------------------------------------------------------- */
/* Interactive block operations                                              */
/* ------------------------------------------------------------------------- */

bool brulion_outliner_toggle_task(const char *src, size_t block_idx, char **out_md) {
    if (out_md == NULL) {
        return false;
    }
    *out_md = NULL;
    BrulionParsedDocument *doc = brulion_doc_parse(src);
    if (doc == NULL || block_idx >= doc->block_count) {
        brulion_doc_free(doc);
        return false;
    }
    BrulionBlockNode *b = &doc->blocks[block_idx];
    if (b->kind != BRULION_BLOCK_TASK || b->raw_block == NULL) {
        brulion_doc_free(doc);
        return false;
    }
    char *lbracket = strchr(b->raw_block, '[');
    if (lbracket == NULL || lbracket[1] == '\0' || lbracket[2] != ']') {
        brulion_doc_free(doc);
        return false;
    }
    lbracket[1] = b->is_checked ? ' ' : 'x';
    *out_md = brulion_doc_serialize(doc);
    brulion_doc_free(doc);
    return *out_md != NULL;
}

bool brulion_outliner_indent_block(const char *src, size_t block_idx, int delta, char **out_md) {
    if (out_md == NULL || delta == 0) {
        return false;
    }
    *out_md = NULL;
    BrulionParsedDocument *doc = brulion_doc_parse(src);
    if (doc == NULL || block_idx >= doc->block_count) {
        brulion_doc_free(doc);
        return false;
    }
    BrulionBlockNode *b = &doc->blocks[block_idx];
    if (b->kind == BRULION_BLOCK_FRONTMATTER || b->kind == BRULION_BLOCK_BLANK
        || b->kind == BRULION_BLOCK_HEADING || b->kind == BRULION_BLOCK_CODE_FENCE
        || b->kind == BRULION_BLOCK_TABLE || b->kind == BRULION_BLOCK_MATH
        || b->kind == BRULION_BLOCK_CALLOUT || b->kind == BRULION_BLOCK_HORIZONTAL_RULE) {
        brulion_doc_free(doc);
        return false;
    }
    char *next_raw = NULL;
    if (delta > 0) {
        size_t old_len = strlen(b->raw_block);
        next_raw = (char *)malloc(old_len + 3u);
        if (next_raw != NULL) {
            next_raw[0] = ' ';
            next_raw[1] = ' ';
            memcpy(next_raw + 2u, b->raw_block, old_len + 1u);
        }
    } else {
        size_t remove = 0u;
        if (b->raw_block[0] == '\t') {
            remove = 1u;
        } else if (b->raw_block[0] == ' ' && b->raw_block[1] == ' ') {
            remove = 2u;
        } else if (b->raw_block[0] == ' ') {
            remove = 1u;
        }
        if (remove == 0u) {
            brulion_doc_free(doc);
            return false;
        }
        next_raw = bo_strdup(b->raw_block + remove);
    }
    if (next_raw == NULL) {
        brulion_doc_free(doc);
        return false;
    }
    free(b->raw_block);
    b->raw_block = next_raw;
    *out_md = brulion_doc_serialize(doc);
    brulion_doc_free(doc);
    return *out_md != NULL;
}

bool brulion_outliner_move_block(const char *src, size_t block_idx, int direction, char **out_md) {
    if (out_md == NULL || direction == 0) {
        return false;
    }
    *out_md = NULL;
    BrulionParsedDocument *doc = brulion_doc_parse(src);
    if (doc == NULL || block_idx >= doc->block_count) {
        brulion_doc_free(doc);
        return false;
    }
    if (doc->blocks[block_idx].kind == BRULION_BLOCK_FRONTMATTER) {
        brulion_doc_free(doc);
        return false;
    }
    size_t min_idx = brulion_doc_first_body_index(doc);
    if (direction < 0) {
        if (block_idx <= min_idx) {
            brulion_doc_free(doc);
            return false;
        }
        BrulionBlockNode tmp = doc->blocks[block_idx - 1u];
        doc->blocks[block_idx - 1u] = doc->blocks[block_idx];
        doc->blocks[block_idx] = tmp;
    } else {
        if (block_idx + 1u >= doc->block_count) {
            brulion_doc_free(doc);
            return false;
        }
        BrulionBlockNode tmp = doc->blocks[block_idx + 1u];
        doc->blocks[block_idx + 1u] = doc->blocks[block_idx];
        doc->blocks[block_idx] = tmp;
    }
    *out_md = brulion_doc_serialize(doc);
    brulion_doc_free(doc);
    return *out_md != NULL;
}

bool brulion_outliner_update_block_content(
    const char *src,
    size_t block_idx,
    const char *new_content,
    char **out_md
) {
    if (out_md == NULL || new_content == NULL) {
        return false;
    }
    *out_md = NULL;
    /* Single-line edit rejects raw newlines so one block cannot accidentally inject structure. */
    if (strchr(new_content, '\n') != NULL || strchr(new_content, '\r') != NULL) {
        return false;
    }
    BrulionParsedDocument *doc = brulion_doc_parse(src);
    if (doc == NULL || block_idx >= doc->block_count) {
        brulion_doc_free(doc);
        return false;
    }
    BrulionBlockNode *b = &doc->blocks[block_idx];
    if (!brulion_block_is_editable_single_line(b)) {
        brulion_doc_free(doc);
        return false;
    }
    StrBuf sb;
    sb_init(&sb);
    (void)sb_append_str(&sb, b->indent_prefix);
    (void)sb_append_str(&sb, b->prefix);
    /* Ensure tasks written empty (`- [ ]`) get a space before non-empty content */
    if (b->kind == BRULION_BLOCK_TASK && new_content[0] != '\0') {
        size_t plen = strlen(b->prefix);
        if (plen > 0u && b->prefix[plen - 1u] == ']') {
            (void)sb_append_char(&sb, ' ');
        }
    }
    (void)sb_append_str(&sb, new_content);
    free(b->raw_block);
    b->raw_block = sb_take(&sb);
    *out_md = brulion_doc_serialize(doc);
    brulion_doc_free(doc);
    return *out_md != NULL;
}

bool brulion_outliner_insert_block_below(
    const char *src,
    size_t block_idx,
    const char *default_text,
    char **out_md
) {
    if (out_md == NULL) {
        return false;
    }
    *out_md = NULL;
    const char *txt = default_text != NULL ? default_text : "";
    BrulionParsedDocument *doc = brulion_doc_parse(src);
    if (doc == NULL) {
        return false;
    }
    const char *le = doc->line_ending != NULL ? doc->line_ending : "\n";

    StrBuf sb;
    sb_init(&sb);
    if (doc->block_count == 0u) {
        (void)sb_append_str(&sb, txt);
        *out_md = sb_take(&sb);
        brulion_doc_free(doc);
        return *out_md != NULL;
    }
    if (block_idx >= doc->block_count) {
        brulion_doc_free(doc);
        return false;
    }
    const BrulionBlockNode *ref = &doc->blocks[block_idx];
    StrBuf new_line;
    sb_init(&new_line);
    if (ref->kind == BRULION_BLOCK_TASK) {
        (void)sb_append_str(&new_line, ref->indent_prefix);
        (void)sb_append_str(&new_line, ref->marker);
        (void)sb_append_str(&new_line, " [ ] ");
    } else if (ref->kind == BRULION_BLOCK_BULLET) {
        (void)sb_append_str(&new_line, ref->indent_prefix);
        (void)sb_append_str(&new_line, ref->prefix);
    } else if (ref->kind == BRULION_BLOCK_ORDERED) {
        unsigned long num = strtoul(ref->marker != NULL ? ref->marker : "1", NULL, 10);
        char delim = '.';
        if (ref->marker != NULL && ref->marker[0] != '\0') {
            char last = ref->marker[strlen(ref->marker) - 1u];
            if (last == ')') {
                delim = ')';
            }
        }
        char buf[32];
        (void)snprintf(buf, sizeof(buf), "%lu%c ", num + 1ul, delim);
        (void)sb_append_str(&new_line, ref->indent_prefix);
        (void)sb_append_str(&new_line, buf);
    }
    (void)sb_append_str(&new_line, txt);
    char *inserted = sb_take(&new_line);

    for (size_t i = 0u; i < doc->block_count; ++i) {
        if (i > 0u) {
            (void)sb_append_str(&sb, le);
        }
        (void)sb_append_str(&sb, doc->blocks[i].raw_block);
        if (i == block_idx) {
            (void)sb_append_str(&sb, le);
            (void)sb_append_str(&sb, inserted);
        }
    }
    if (doc->ends_with_newline) {
        (void)sb_append_str(&sb, le);
    }
    free(inserted);
    brulion_doc_free(doc);
    *out_md = sb_take(&sb);
    return *out_md != NULL;
}

bool brulion_outliner_delete_block(const char *src, size_t block_idx, char **out_md) {
    if (out_md == NULL) {
        return false;
    }
    *out_md = NULL;
    BrulionParsedDocument *doc = brulion_doc_parse(src);
    if (doc == NULL || block_idx >= doc->block_count) {
        brulion_doc_free(doc);
        return false;
    }
    if (doc->blocks[block_idx].kind == BRULION_BLOCK_FRONTMATTER) {
        brulion_doc_free(doc);
        return false;
    }
    const char *le = doc->line_ending != NULL ? doc->line_ending : "\n";
    StrBuf sb;
    sb_init(&sb);
    size_t written = 0u;
    for (size_t i = 0u; i < doc->block_count; ++i) {
        if (i == block_idx) {
            continue;
        }
        if (written > 0u) {
            (void)sb_append_str(&sb, le);
        }
        (void)sb_append_str(&sb, doc->blocks[i].raw_block);
        written++;
    }
    if (written > 0u && doc->ends_with_newline) {
        (void)sb_append_str(&sb, le);
    }
    brulion_doc_free(doc);
    *out_md = sb_take(&sb);
    return *out_md != NULL;
}

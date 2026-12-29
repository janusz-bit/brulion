/*
 * Brulion Linux GTK4 — Wave 2 Interactive Block Outliner & Inline Markdown E2E Suite
 *
 * Covers:
 *   1. Lossless block parser/serializer round-trips (rich LF, CRLF with/without trailing
 *      newline, empty, unclosed code/math fences, Polish UTF-8 diacritics ąćęłńóśźż).
 *   2. Inline Markdown span parser ([[wikilink]], [[target|alias]], Unicode/nested #tag,
 *      ignoring code spans/mid-word/digits/HTML entities, bold/italic ignoring snake_case,
 *      inline code, safe/unsafe URL schemes, ((block-ref)), ^block-id, unclosed fallback).
 *   3. Vault-jail wikilink normalization & basename resolution.
 *   4. Interactive GTK4 Outliner UI: Outliner/Source toggle sync over single editor_buffer,
 *      fold/unfold, task toggle persisted to disk, indent/outdent, move up/down (frontmatter
 *      anchored), edit/insert/delete, clickable [[wikilink]] navigation, traversal refusal,
 *      clickable #tag search filter, unsafe link chip omission, IME preedit guard, App Lock clear.
 *   5. AT-SPI accessibility audit (zero unlabelled interactive widgets), EN/PL/DE labels,
 *      and zero Adwaita warnings at 1280x800 and 412x915 phone width.
 */

#if !defined(_POSIX_C_SOURCE) && !defined(_WIN32)
#define _POSIX_C_SOURCE 200809L
#endif

#include "brulion_gtk_shell.h"
#include "views/brulion_block_outliner.h"
#include "views/brulion_views.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int g_rc = 0;
static int g_adw_warnings = 0;

#define W2CHECK(cond, msg)                                                                   \
    do {                                                                                     \
        if (!(cond)) {                                                                       \
            fprintf(stderr, "WAVE2 E2E FAIL [%s:%d]: %s\n", __FILE__, __LINE__, (msg));      \
            g_rc = 1;                                                                        \
            goto done;                                                                       \
        }                                                                                    \
    } while (0)

static void adw_warning_handler(
    const char *log_domain,
    GLogLevelFlags log_level,
    const char *message,
    gpointer user_data
) {
    (void)user_data;
    if (log_domain != NULL && strcmp(log_domain, "Adwaita") == 0
        && (log_level & (G_LOG_LEVEL_WARNING | G_LOG_LEVEL_CRITICAL)) != 0) {
        g_adw_warnings++;
        fprintf(stderr, "ADWAITA WARNING captured: %s\n", message != NULL ? message : "");
    }
    g_log_default_handler(log_domain, log_level, message, NULL);
}

static void pump_events(void) {
    GMainContext *ctx = g_main_context_default();
    for (int i = 0; i < 32 && g_main_context_pending(ctx); ++i) {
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

static char *read_editor_text(GtkTextBuffer *buf) {
    GtkTextIter start, end;
    gtk_text_buffer_get_bounds(buf, &start, &end);
    return gtk_text_buffer_get_text(buf, &start, &end, FALSE);
}

static bool widget_has_a11y_label(GtkWidget *w) {
    if (w == NULL || !GTK_IS_ACCESSIBLE(w)) {
        return false;
    }
    return gtk_test_accessible_has_property(GTK_ACCESSIBLE(w), GTK_ACCESSIBLE_PROPERTY_LABEL);
}

static bool check_a11y_label(GtkWidget *w, const char *expected) {
    if (w == NULL || !GTK_IS_ACCESSIBLE(w) || expected == NULL) {
        return false;
    }
    if (!gtk_test_accessible_has_property(GTK_ACCESSIBLE(w), GTK_ACCESSIBLE_PROPERTY_LABEL)) {
        return false;
    }
    char *mismatch = gtk_test_accessible_check_property(
        GTK_ACCESSIBLE(w),
        GTK_ACCESSIBLE_PROPERTY_LABEL,
        expected
    );
    bool ok = (mismatch == NULL);
    g_free(mismatch);
    return ok;
}

static void audit_interactive_a11y(GtkWidget *root, const char *view_name, int *out_missing) {
    if (root == NULL) {
        return;
    }
    bool is_composite = GTK_IS_DROP_DOWN(root) || GTK_IS_SEARCH_ENTRY(root) || GTK_IS_EXPANDER(root);
    bool is_interactive = GTK_IS_BUTTON(root)
        || GTK_IS_CHECK_BUTTON(root)
        || GTK_IS_TOGGLE_BUTTON(root)
        || GTK_IS_ENTRY(root)
        || GTK_IS_SEARCH_ENTRY(root)
        || GTK_IS_DROP_DOWN(root);

    if (is_interactive && !widget_has_a11y_label(root)) {
        fprintf(stderr, "WAVE2 A11Y MISSING LABEL in '%s': type=%s name=%s\n",
                view_name,
                G_OBJECT_TYPE_NAME(root),
                gtk_widget_get_name(root));
        (*out_missing)++;
    }
    if (is_composite) {
        return;
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        audit_interactive_a11y(c, view_name, out_missing);
    }
}

static GtkWidget *find_block_action_widget(GtkWidget *root, size_t block_idx, const char *action) {
    if (root == NULL || action == NULL) {
        return NULL;
    }
    const char *act = (const char *)g_object_get_data(G_OBJECT(root), "brulion-block-action");
    size_t idx = (size_t)GPOINTER_TO_SIZE(g_object_get_data(G_OBJECT(root), "brulion-block-index"));
    if (act != NULL && strcmp(act, action) == 0 && idx == block_idx) {
        return root;
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        GtkWidget *hit = find_block_action_widget(c, block_idx, action);
        if (hit != NULL) {
            return hit;
        }
    }
    return NULL;
}

static GtkWidget *find_chip_by_data(GtkWidget *root, const char *key, const char *val) {
    if (root == NULL || key == NULL || val == NULL) {
        return NULL;
    }
    const char *got = (const char *)g_object_get_data(G_OBJECT(root), key);
    if (got != NULL && strcmp(got, val) == 0) {
        return root;
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        GtkWidget *hit = find_chip_by_data(c, key, val);
        if (hit != NULL) {
            return hit;
        }
    }
    return NULL;
}

static GtkWidget *find_first_entry(GtkWidget *root) {
    if (root == NULL) {
        return NULL;
    }
    if (GTK_IS_ENTRY(root)) {
        return root;
    }
    for (GtkWidget *c = gtk_widget_get_first_child(root); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        GtkWidget *hit = find_first_entry(c);
        if (hit != NULL) {
            return hit;
        }
    }
    return NULL;
}

static int count_outliner_rows(GtkWidget *list_box) {
    int count = 0;
    for (GtkWidget *c = gtk_widget_get_first_child(list_box); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        if (gtk_widget_has_css_class(c, "brulion-outliner-row")) {
            count++;
        }
    }
    return count;
}

static bool has_outliner_row_for_index(GtkWidget *list_box, size_t block_idx) {
    for (GtkWidget *c = gtk_widget_get_first_child(list_box); c != NULL; c = gtk_widget_get_next_sibling(c)) {
        if (gtk_widget_has_css_class(c, "brulion-outliner-row")) {
            size_t idx = (size_t)GPOINTER_TO_SIZE(g_object_get_data(G_OBJECT(c), "brulion-block-index"));
            if (idx == block_idx) {
                return true;
            }
        }
    }
    return false;
}

static bool test_parser_and_inline_units(void) {
    /* 1. Rich LF lossless round-trip */
    const char *rich_lf =
        "---\n"
        "title: Zażółć gęślą jaźń\n"
        "tags: [dom, praca]\n"
        "---\n"
        "# Heading 1\n"
        "## Heading 2\n"
        "- Parent bullet\n"
        "  - Child bullet ąćęłńóśźż\n"
        "1. First ordered\n"
        "- [ ] Open task\n"
        "* [X] Done task\n"
        "> Simple quote\n"
        "> [!TIP] Callout title\n"
        "> Callout line 2\n"
        "```rust\n"
        "let x = 1; // #not-a-tag\n"
        "```\n"
        "| Col A | Col B |\n"
        "| --- | --- |\n"
        "| 1 | 2 |\n"
        "$$\n"
        "E = mc^2\n"
        "$$\n"
        "---\n"
        "\n"
        "Plain paragraph line.\n";

    BrulionParsedDocument *doc = brulion_doc_parse(rich_lf);
    W2CHECK(doc != NULL, "rich LF parse failed");
    W2CHECK(strcmp(doc->line_ending, "\n") == 0, "LF line ending detection failed");
    W2CHECK(doc->ends_with_newline, "LF trailing newline detection failed");
    W2CHECK(doc->blocks[0].kind == BRULION_BLOCK_FRONTMATTER, "index 0 must be YAML frontmatter");
    W2CHECK(brulion_doc_first_body_index(doc) == 1u, "first_body_index must be 1 after frontmatter");
    W2CHECK(doc->blocks[1].kind == BRULION_BLOCK_HEADING && doc->blocks[1].heading_level == 1, "H1 missing");
    W2CHECK(doc->blocks[2].kind == BRULION_BLOCK_HEADING && doc->blocks[2].heading_level == 2, "H2 missing");
    W2CHECK(doc->blocks[3].kind == BRULION_BLOCK_BULLET && doc->blocks[3].has_children, "parent bullet has_children missing");
    W2CHECK(doc->blocks[4].kind == BRULION_BLOCK_BULLET && doc->blocks[4].indent_level == 1, "child bullet indent missing");
    W2CHECK(doc->blocks[5].kind == BRULION_BLOCK_ORDERED, "ordered list missing");
    W2CHECK(doc->blocks[6].kind == BRULION_BLOCK_TASK && !doc->blocks[6].is_checked, "open task missing");
    W2CHECK(doc->blocks[7].kind == BRULION_BLOCK_TASK && doc->blocks[7].is_checked, "checked * [X] task missing");
    W2CHECK(doc->blocks[8].kind == BRULION_BLOCK_QUOTE, "quote missing");
    W2CHECK(doc->blocks[9].kind == BRULION_BLOCK_CALLOUT && doc->blocks[9].line_count == 2u, "multiline callout missing");
    W2CHECK(doc->blocks[10].kind == BRULION_BLOCK_CODE_FENCE, "code fence missing");
    W2CHECK(doc->blocks[11].kind == BRULION_BLOCK_TABLE && doc->blocks[11].line_count == 3u, "pipe table missing");
    W2CHECK(doc->blocks[12].kind == BRULION_BLOCK_MATH && doc->blocks[12].line_count == 3u, "math block missing");
    W2CHECK(doc->blocks[13].kind == BRULION_BLOCK_HORIZONTAL_RULE, "horizontal rule missing");
    W2CHECK(doc->blocks[14].kind == BRULION_BLOCK_BLANK, "blank line missing");
    W2CHECK(doc->blocks[15].kind == BRULION_BLOCK_PARAGRAPH, "paragraph line missing");

    char *rt = brulion_doc_serialize(doc);
    W2CHECK(rt != NULL && strcmp(rt, rich_lf) == 0, "rich LF lossless round-trip mismatch");
    free(rt);
    brulion_doc_free(doc);
    doc = NULL;

    /* 2. CRLF with and without trailing newline */
    const char *crlf_nl = "# Tytuł\r\n- [ ] Zadanie\r\n";
    doc = brulion_doc_parse(crlf_nl);
    W2CHECK(doc != NULL && strcmp(doc->line_ending, "\r\n") == 0 && doc->ends_with_newline, "CRLF+NL detection failed");
    rt = brulion_doc_serialize(doc);
    W2CHECK(rt != NULL && strcmp(rt, crlf_nl) == 0, "CRLF+NL round-trip mismatch");
    free(rt);
    brulion_doc_free(doc);
    doc = NULL;

    const char *crlf_nonl = "# Tytuł\r\n- Punkt";
    doc = brulion_doc_parse(crlf_nonl);
    W2CHECK(doc != NULL && strcmp(doc->line_ending, "\r\n") == 0 && !doc->ends_with_newline, "CRLF no-NL detection failed");
    rt = brulion_doc_serialize(doc);
    W2CHECK(rt != NULL && strcmp(rt, crlf_nonl) == 0, "CRLF no-NL round-trip mismatch");
    free(rt);
    brulion_doc_free(doc);
    doc = NULL;

    /* 3. Empty & single newline */
    doc = brulion_doc_parse("");
    rt = brulion_doc_serialize(doc);
    W2CHECK(doc != NULL && doc->block_count == 0u && rt != NULL && strcmp(rt, "") == 0, "empty doc round-trip mismatch");
    free(rt);
    brulion_doc_free(doc);
    doc = NULL;

    doc = brulion_doc_parse("\n");
    rt = brulion_doc_serialize(doc);
    W2CHECK(rt != NULL && strcmp(rt, "\n") == 0, "single newline round-trip mismatch");
    free(rt);
    brulion_doc_free(doc);
    doc = NULL;

    /* 4. Unclosed code fence & unclosed math fence preserved verbatim */
    const char *unclosed_code = "~~~python\ndef f():\n    return 42";
    doc = brulion_doc_parse(unclosed_code);
    W2CHECK(doc != NULL && doc->block_count == 1u && doc->blocks[0].kind == BRULION_BLOCK_CODE_FENCE, "unclosed tilde fence not preserved");
    rt = brulion_doc_serialize(doc);
    W2CHECK(rt != NULL && strcmp(rt, unclosed_code) == 0, "unclosed code fence round-trip mismatch");
    free(rt);
    brulion_doc_free(doc);
    doc = NULL;

    const char *unclosed_math = "$$\nx^2 + y^2";
    doc = brulion_doc_parse(unclosed_math);
    W2CHECK(doc != NULL && doc->block_count == 1u && doc->blocks[0].kind == BRULION_BLOCK_MATH, "unclosed math fence not preserved");
    rt = brulion_doc_serialize(doc);
    W2CHECK(rt != NULL && strcmp(rt, unclosed_math) == 0, "unclosed math fence round-trip mismatch");
    free(rt);
    brulion_doc_free(doc);
    doc = NULL;

    /* 5. Inline Markdown spans */
    const char *inline_src =
        "See [[Plan]] and [[Folder/Doc|Alias]] with #projekty/żółć "
        "foo#mid #1234 &#123; `#code_tag` **bold** __strong__ *em* _it_ snake_case_var "
        "[Docs](https://example.com/a) [Bad](javascript:alert(1)) "
        "((ref-1)) ^my-id **unclosed [[nope";
    BrulionInlineSpan *spans = NULL;
    size_t span_count = 0u;
    W2CHECK(brulion_inline_parse(inline_src, &spans, &span_count), "inline parse failed");

    bool saw_wl = false, saw_alias = false, saw_tag_pl = false;
    bool saw_mid = false, saw_num = false, saw_ent = false, saw_code_tag = false;
    bool saw_bold = false, saw_strong = false, saw_em = false, saw_it = false;
    bool saw_snake_italic = false, saw_safe_link = false, saw_bad_link_unsafe = false;
    bool saw_bad_link_safe = false, saw_block_ref = false, saw_block_id = false;
    bool saw_unclosed_literal = false;

    for (size_t i = 0u; i < span_count; ++i) {
        const BrulionInlineSpan *s = &spans[i];
        if (s->kind == BRULION_INLINE_WIKILINK && strcmp(s->target, "Plan") == 0) {
            saw_wl = true;
        }
        if (s->kind == BRULION_INLINE_WIKILINK && strcmp(s->target, "Folder/Doc") == 0 && strcmp(s->display_text, "Alias") == 0) {
            saw_alias = true;
        }
        if (s->kind == BRULION_INLINE_TAG && strcmp(s->target, "projekty/żółć") == 0) {
            saw_tag_pl = true;
        }
        if (s->kind == BRULION_INLINE_TAG && strcmp(s->target, "mid") == 0) {
            saw_mid = true;
        }
        if (s->kind == BRULION_INLINE_TAG && strcmp(s->target, "1234") == 0) {
            saw_num = true;
        }
        if (s->kind == BRULION_INLINE_TAG && strcmp(s->target, "123") == 0) {
            saw_ent = true;
        }
        if (s->kind == BRULION_INLINE_TAG && strcmp(s->target, "code_tag") == 0) {
            saw_code_tag = true;
        }
        if (s->kind == BRULION_INLINE_BOLD && strcmp(s->display_text, "bold") == 0) {
            saw_bold = true;
        }
        if (s->kind == BRULION_INLINE_BOLD && strcmp(s->display_text, "strong") == 0) {
            saw_strong = true;
        }
        if (s->kind == BRULION_INLINE_ITALIC && strcmp(s->display_text, "em") == 0) {
            saw_em = true;
        }
        if (s->kind == BRULION_INLINE_ITALIC && strcmp(s->display_text, "it") == 0) {
            saw_it = true;
        }
        if (s->kind == BRULION_INLINE_ITALIC && strcmp(s->display_text, "case") == 0) {
            saw_snake_italic = true;
        }
        if (s->kind == BRULION_INLINE_LINK && strcmp(s->target, "https://example.com/a") == 0 && s->is_safe_url) {
            saw_safe_link = true;
        }
        if (s->kind == BRULION_INLINE_LINK && strcmp(s->target, "javascript:alert(1)") == 0) {
            if (s->is_safe_url) {
                saw_bad_link_safe = true;
            } else {
                saw_bad_link_unsafe = true;
            }
        }
        if (s->kind == BRULION_INLINE_BLOCK_REF && strcmp(s->target, "ref-1") == 0) {
            saw_block_ref = true;
        }
        if (s->kind == BRULION_INLINE_BLOCK_REF && strcmp(s->target, "my-id") == 0) {
            saw_block_id = true;
        }
        if (s->kind == BRULION_INLINE_TEXT && strstr(s->raw_text, "**unclosed [[nope") != NULL) {
            saw_unclosed_literal = true;
        }
    }
    brulion_inline_spans_free(spans, span_count);

    W2CHECK(saw_wl && saw_alias, "wikilink or alias span missing");
    W2CHECK(saw_tag_pl, "Unicode nested Polish #projekty/żółć tag missing");
    W2CHECK(!saw_mid && !saw_num && !saw_ent && !saw_code_tag, "false-positive #tag parsed from mid-word/digits/entity/code");
    W2CHECK(saw_bold && saw_strong && saw_em && saw_it, "bold/italic spans missing");
    W2CHECK(!saw_snake_italic, "snake_case_var must not parse as italic");
    W2CHECK(saw_safe_link && saw_bad_link_unsafe && !saw_bad_link_safe, "URL safety check failed");
    W2CHECK(saw_block_ref && saw_block_id, "block ref or ^block-id missing");
    W2CHECK(saw_unclosed_literal, "unclosed syntax must fall back to literal text");

    /* 6. Strict URL safety checks */
    W2CHECK(brulion_outliner_is_safe_url("https://brulion.app/docs"), "https URL should be safe");
    W2CHECK(brulion_outliner_is_safe_url("http://localhost:8080"), "http URL should be safe");
    W2CHECK(brulion_outliner_is_safe_url("mailto:test@example.com"), "mailto URL should be safe");
    W2CHECK(!brulion_outliner_is_safe_url("javascript:alert(1)"), "javascript: must be rejected");
    W2CHECK(!brulion_outliner_is_safe_url("data:text/html,<script>"), "data: must be rejected");
    W2CHECK(!brulion_outliner_is_safe_url("vbscript:msgbox(1)"), "vbscript: must be rejected");
    W2CHECK(!brulion_outliner_is_safe_url("file:///etc/passwd"), "file: must be rejected");
    W2CHECK(!brulion_outliner_is_safe_url("blob:https://x/1"), "blob: must be rejected");
    W2CHECK(!brulion_outliner_is_safe_url("//evil.example/a"), "protocol-relative // must be rejected");

    /* 7. Vault-jail wikilink normalization & basename resolution */
    W2CHECK(brulion_outliner_normalize_wikilink_path("../secret") == NULL, "traversal .. must be rejected");
    W2CHECK(brulion_outliner_normalize_wikilink_path("/etc/passwd") == NULL, "absolute / must be rejected");
    W2CHECK(brulion_outliner_normalize_wikilink_path("C:\\Windows\\win.ini") == NULL, "drive letter must be rejected");
    W2CHECK(brulion_outliner_normalize_wikilink_path("file:///etc/passwd") == NULL, "scheme must be rejected");

    static const char *const kPages[] = {
        "Start.md",
        "Projekty/Plan żółć.md",
        "Notes/Alpha.md"
    };
    char *r1 = brulion_outliner_resolve_wikilink_page("Alpha", kPages, 3u);
    W2CHECK(r1 != NULL && strcmp(r1, "Notes/Alpha.md") == 0, "basename wikilink resolution failed");
    free(r1);
    char *r2 = brulion_outliner_resolve_wikilink_page("Projekty/Plan żółć", kPages, 3u);
    W2CHECK(r2 != NULL && strcmp(r2, "Projekty/Plan żółć.md") == 0, "Polish path wikilink resolution failed");
    free(r2);

    /* 8. Frontmatter anchored operations */
    const char *fm_doc = "---\ntitle: A\n---\n# Body\n- One\n";
    char *out_md = NULL;
    W2CHECK(!brulion_outliner_move_block(fm_doc, 0u, 1, &out_md), "moving frontmatter must fail");
    W2CHECK(!brulion_outliner_move_block(fm_doc, 1u, -1, &out_md), "moving body block above frontmatter must fail");
    W2CHECK(!brulion_outliner_delete_block(fm_doc, 0u, &out_md), "deleting frontmatter must fail");
    return true;

done:
    brulion_doc_free(doc);
    return false;
}

static bool test_gtk4_outliner_ui_e2e(void) {
    char tmp_tmpl[] = "/tmp/brulion-wave2-XXXXXX";
    char *tmp_root = mkdtemp(tmp_tmpl);
    W2CHECK(tmp_root != NULL, "mkdtemp failed");

    char *cfg_dir = g_build_filename(tmp_root, "cfg", NULL);
    char *data_dir = g_build_filename(tmp_root, "data", NULL);
    char *vault_dir = g_build_filename(tmp_root, "vault", NULL);
    W2CHECK(g_mkdir_with_parents(cfg_dir, 0700) == 0, "mkdir cfg failed");
    W2CHECK(g_mkdir_with_parents(data_dir, 0700) == 0, "mkdir data failed");
    W2CHECK(g_mkdir_with_parents(vault_dir, 0700) == 0, "mkdir vault failed");

    BrulionAppState app;
    brulion_shell_init_state(&app);
    app.seed_vault_on_activate = false;
    app.use_memory_session = false;

    AdwApplication *adw = adw_application_new("io.github.januszbit.brulion.wave2test", G_APPLICATION_NON_UNIQUE);
    W2CHECK(adw != NULL, "adw_application_new failed");
    g_application_register(G_APPLICATION(adw), NULL, NULL);
    brulion_shell_build_window(adw, &app);
    W2CHECK(app.window != NULL, "GTK4 window failed to build");
    gtk_window_set_default_size(GTK_WINDOW(app.window), 1280, 800);
    gtk_window_present(GTK_WINDOW(app.window));
    pump_events();

    uint32_t st = brulion_gtk_controller_open_disk(&app.ctrl, cfg_dir, data_dir);
    W2CHECK(st == BRULION_BLOOD_STATUS_OK, "open_disk failed");

    BrulionRpcResult vr;
    st = brulion_gtk_controller_vault_create(&app.ctrl, vault_dir, &vr);
    brulion_rpc_result_free(&vr);
    W2CHECK(st == BRULION_BLOOD_STATUS_OK, "vault_create failed");

    const char *note_body =
        "---\n"
        "title: Wave 2 Test\n"
        "---\n"
        "# Section 1\n"
        "- Parent item\n"
        "  - Nested child\n"
        "- [ ] Ship Wave 2\n"
        "See [[Target|Alias Link]] and #projekty/żółć and [Docs](https://example.com) and [Bad](javascript:alert(1))\n"
        "Unsafe [[../outside]]\n"
        "```c\n"
        "int main(void) { return 0; }\n"
        "```\n";

    BrulionRpcResult cr;
    st = brulion_gtk_controller_page_create(&app.ctrl, "Outliner.md", note_body, &cr);
    brulion_rpc_result_free(&cr);
    W2CHECK(st == BRULION_BLOOD_STATUS_OK, "page_create Outliner.md failed");

    st = brulion_gtk_controller_page_create(&app.ctrl, "Notes/Target.md", "# Target Note\nHello from target #projekty/żółć\n", &cr);
    brulion_rpc_result_free(&cr);
    W2CHECK(st == BRULION_BLOOD_STATUS_OK, "page_create Notes/Target.md failed");

    W2CHECK(brulion_shell_open_page(&app, "Outliner.md"), "open_page Outliner.md failed");
    pump_events();

    /* Default mode must remain Source for backwards compatibility */
    W2CHECK(!app.editor_outliner_mode, "default editor mode must be Source");
    W2CHECK(strcmp(gtk_stack_get_visible_child_name(app.editor_mode_stack), "source") == 0,
            "default editor_mode_stack child must be source");

    /* Switch to Outliner via real toggle button */
    gtk_toggle_button_set_active(app.editor_outliner_toggle_btn, TRUE);
    pump_events();
    W2CHECK(app.editor_outliner_mode, "clicking Outliner toggle must enable outliner mode");
    W2CHECK(strcmp(gtk_stack_get_visible_child_name(app.editor_mode_stack), "outliner") == 0,
            "editor_mode_stack child must switch to outliner");
    W2CHECK(count_outliner_rows(app.outliner_list_box) >= 7, "outliner must render parsed blocks");

    /* Unsafe javascript: link MUST NOT produce a clickable chip */
    W2CHECK(find_chip_by_data(app.outliner_list_box, "brulion-link-url", "javascript:alert(1)") == NULL,
            "unsafe javascript: URL must NOT render a clickable chip");
    /* Safe https link chip exists and dispatches cleanly with or without Rust host_effect */
    GtkWidget *safe_link_chip = find_chip_by_data(app.outliner_list_box, "brulion-link-url", "https://example.com");
    W2CHECK(safe_link_chip != NULL, "safe https://example.com link chip missing");
    bool host_effect_avail = brulion_gtk_controller_rust_host_effect_available(&app.ctrl);
    g_signal_emit_by_name(safe_link_chip, "clicked");
    pump_events();
    if (!host_effect_avail) {
        W2CHECK(strstr(app.outliner_status_msg, "https://example.com") != NULL,
                "safe link click without host_effect must verify and surface URL honestly");
    }

    /* Fold/unfold heading (block 1) hides child blocks */
    W2CHECK(has_outliner_row_for_index(app.outliner_list_box, 2u), "block 2 should be visible before fold");
    GtkWidget *fold_h = find_block_action_widget(app.outliner_list_box, 1u, "fold");
    W2CHECK(fold_h != NULL, "heading fold button missing");
    g_signal_emit_by_name(fold_h, "clicked");
    pump_events();
    W2CHECK(!has_outliner_row_for_index(app.outliner_list_box, 2u), "block 2 must be hidden after heading fold");
    fold_h = find_block_action_widget(app.outliner_list_box, 1u, "fold");
    W2CHECK(fold_h != NULL, "heading unfold button missing");
    g_signal_emit_by_name(fold_h, "clicked");
    pump_events();
    W2CHECK(has_outliner_row_for_index(app.outliner_list_box, 2u), "block 2 must reappear after unfold");

    /* Fold nested bullet (block 2) hides child bullet (block 3) */
    W2CHECK(has_outliner_row_for_index(app.outliner_list_box, 3u), "nested child should be visible before fold");
    GtkWidget *fold_b = find_block_action_widget(app.outliner_list_box, 2u, "fold");
    W2CHECK(fold_b != NULL, "nested bullet fold button missing");
    g_signal_emit_by_name(fold_b, "clicked");
    pump_events();
    W2CHECK(!has_outliner_row_for_index(app.outliner_list_box, 3u), "nested child must be hidden after bullet fold");
    fold_b = find_block_action_widget(app.outliner_list_box, 2u, "fold");
    g_signal_emit_by_name(fold_b, "clicked");
    pump_events();

    /* Task toggle (block 4) updates buffer AND persists to disk! */
    GtkWidget *task_chk = find_block_action_widget(app.outliner_list_box, 4u, "task");
    W2CHECK(task_chk != NULL, "task checkbox missing on block 4");
    gtk_check_button_set_active(GTK_CHECK_BUTTON(task_chk), TRUE);
    pump_events();

    char *ed = read_editor_text(app.editor_buffer);
    W2CHECK(ed != NULL && strstr(ed, "- [x] Ship Wave 2") != NULL, "task toggle did not update editor_buffer");
    g_free(ed);

    /* Verify persisted to disk by reading file directly from vault_dir */
    char *disk_path = g_build_filename(vault_dir, "Outliner.md", NULL);
    char *disk_text = NULL;
    gsize disk_len = 0u;
    W2CHECK(g_file_get_contents(disk_path, &disk_text, &disk_len, NULL), "reading Outliner.md from disk failed");
    W2CHECK(strstr(disk_text, "- [x] Ship Wave 2") != NULL, "task toggle did not persist to disk");
    g_free(disk_text);
    g_free(disk_path);

    /* Move block 1 up must be disabled (anchored below frontmatter) */
    GtkWidget *up_b1 = find_block_action_widget(app.outliner_list_box, 1u, "move-up");
    W2CHECK(up_b1 != NULL && !gtk_widget_get_sensitive(up_b1), "move-up on first body block after frontmatter must be insensitive");
    /* Frontmatter must NOT expose delete button */
    W2CHECK(find_block_action_widget(app.outliner_list_box, 0u, "delete") == NULL, "frontmatter must not expose delete button");

    /* Move block 2 down swaps with block 3 */
    GtkWidget *down_b2 = find_block_action_widget(app.outliner_list_box, 2u, "move-down");
    W2CHECK(down_b2 != NULL, "move-down on block 2 missing");
    g_signal_emit_by_name(down_b2, "clicked");
    pump_events();
    ed = read_editor_text(app.editor_buffer);
    const char *p_child = strstr(ed, "  - Nested child");
    const char *p_parent = strstr(ed, "- Parent item");
    W2CHECK(p_child != NULL && p_parent != NULL && p_child < p_parent, "move-down did not swap blocks");
    g_free(ed);

    /* Indent & outdent block 3 (now "- Parent item") */
    GtkWidget *indent_b3 = find_block_action_widget(app.outliner_list_box, 3u, "indent");
    W2CHECK(indent_b3 != NULL, "indent button on block 3 missing");
    g_signal_emit_by_name(indent_b3, "clicked");
    pump_events();
    ed = read_editor_text(app.editor_buffer);
    W2CHECK(strstr(ed, "  - Parent item") != NULL, "indent did not add two spaces");
    g_free(ed);

    GtkWidget *outdent_b3 = find_block_action_widget(app.outliner_list_box, 3u, "outdent");
    W2CHECK(outdent_b3 != NULL, "outdent button on block 3 missing");
    g_signal_emit_by_name(outdent_b3, "clicked");
    pump_events();
    ed = read_editor_text(app.editor_buffer);
    W2CHECK(strstr(ed, "\n- Parent item") != NULL, "outdent did not remove two spaces");
    g_free(ed);

    /* Edit block 3 text with Polish diacritics */
    GtkWidget *edit_b3 = find_block_action_widget(app.outliner_list_box, 3u, "edit");
    W2CHECK(edit_b3 != NULL, "edit button on block 3 missing");
    g_signal_emit_by_name(edit_b3, "clicked");
    pump_events();
    GtkWidget *edit_entry = find_first_entry(app.outliner_list_box);
    W2CHECK(edit_entry != NULL, "inline edit GtkEntry did not appear");
    gtk_editable_set_text(GTK_EDITABLE(edit_entry), "Zażółć gęślą jaźń");
    GtkWidget *save_edit = find_block_action_widget(app.outliner_list_box, 3u, "save-edit");
    W2CHECK(save_edit != NULL, "save-edit button missing");
    g_signal_emit_by_name(save_edit, "clicked");
    pump_events();
    ed = read_editor_text(app.editor_buffer);
    W2CHECK(strstr(ed, "Zażółć gęślą jaźń") != NULL, "inline edit did not update editor_buffer with Polish text");
    g_free(ed);

    /* Insert below & delete block */
    GtkWidget *ins_b3 = find_block_action_widget(app.outliner_list_box, 3u, "insert-below");
    W2CHECK(ins_b3 != NULL, "insert-below button missing");
    g_signal_emit_by_name(ins_b3, "clicked");
    pump_events();
    GtkWidget *ins_entry = find_first_entry(app.outliner_list_box);
    W2CHECK(ins_entry != NULL, "inserted block should enter inline edit mode");
    gtk_editable_set_text(GTK_EDITABLE(ins_entry), "Temp block");
    GtkWidget *ins_save = find_block_action_widget(app.outliner_list_box, 4u, "save-edit");
    W2CHECK(ins_save != NULL, "save-edit for inserted block missing");
    g_signal_emit_by_name(ins_save, "clicked");
    pump_events();
    ed = read_editor_text(app.editor_buffer);
    W2CHECK(strstr(ed, "- Temp block") != NULL, "insert-below did not inherit bullet marker");
    g_free(ed);

    GtkWidget *del_b4 = find_block_action_widget(app.outliner_list_box, 4u, "delete");
    W2CHECK(del_b4 != NULL, "delete button on inserted block missing");
    g_signal_emit_by_name(del_b4, "clicked");
    pump_events();
    ed = read_editor_text(app.editor_buffer);
    W2CHECK(strstr(ed, "Temp block") == NULL, "delete did not remove block");
    g_free(ed);

    /* IME preedit guard: outliner must refuse overwriting buffer during active preedit */
    app.editor_ime_preedit_active = true;
    GtkWidget *task_chk2 = find_block_action_widget(app.outliner_list_box, 4u, "task");
    W2CHECK(task_chk2 != NULL, "task checkbox missing for IME test");
    gtk_check_button_set_active(GTK_CHECK_BUTTON(task_chk2), FALSE);
    pump_events();
    ed = read_editor_text(app.editor_buffer);
    W2CHECK(strstr(ed, "- [x] Ship Wave 2") != NULL, "IME preedit guard must block buffer overwrite");
    g_free(ed);
    app.editor_ime_preedit_active = false;

    /* AT-SPI audit (EN, PL, DE) + Polish diacritics check */
    int missing_a11y = 0;
    audit_interactive_a11y(app.editor_mode_bar, "outliner-bar-en", &missing_a11y);
    audit_interactive_a11y(app.outliner_list_box, "outliner-list-en", &missing_a11y);
    W2CHECK(missing_a11y == 0, "unlabelled interactive widget in EN outliner");

    W2CHECK(brulion_shell_apply_locale(&app, "pl"), "apply_locale pl failed");
    pump_events();
    W2CHECK(check_a11y_label(GTK_WIDGET(app.editor_source_toggle_btn), "Tryb źródłowy"),
            "Source toggle AT-SPI label must translate to Polish with ódł");
    audit_interactive_a11y(app.editor_mode_bar, "outliner-bar-pl", &missing_a11y);
    audit_interactive_a11y(app.outliner_list_box, "outliner-list-pl", &missing_a11y);
    W2CHECK(missing_a11y == 0, "unlabelled interactive widget in PL outliner");

    W2CHECK(brulion_shell_apply_locale(&app, "de"), "apply_locale de failed");
    pump_events();
    W2CHECK(check_a11y_label(GTK_WIDGET(app.editor_outliner_toggle_btn), "Gliederungsmodus"),
            "Outliner toggle AT-SPI label must translate to German");
    W2CHECK(brulion_shell_apply_locale(&app, "en"), "apply_locale en restore failed");
    pump_events();

    /* Phone-width (412x915) resize sanity: 0 Adwaita warnings */
    g_adw_warnings = 0;
    gtk_window_set_default_size(GTK_WINDOW(app.window), 412, 915);
    pump_events();
    gtk_window_set_default_size(GTK_WINDOW(app.window), 1280, 800);
    pump_events();
    W2CHECK(g_adw_warnings == 0, "Adwaita warnings emitted during desktop/phone-width resize");

    /* Traversal wikilink [[../outside]] blocked with honest error */
    GtkWidget *bad_wl = find_chip_by_data(app.outliner_list_box, "brulion-wikilink-target", "../outside");
    W2CHECK(bad_wl != NULL, "traversal wikilink chip should exist to verify refusal");
    g_signal_emit_by_name(bad_wl, "clicked");
    pump_events();
    W2CHECK(strcmp(app.ctrl.active_page_id, "Outliner.md") == 0, "traversal wikilink must NOT change active note");
    W2CHECK(gtk_widget_get_visible(GTK_WIDGET(app.outliner_error_lbl)), "traversal wikilink must show honest error");

    /* Clickable #tag chip switches to search view and populates query */
    GtkWidget *tag_chip = find_chip_by_data(app.outliner_list_box, "brulion-tag-name", "projekty/żółć");
    W2CHECK(tag_chip != NULL, "Polish nested #tag chip missing");
    g_signal_emit_by_name(tag_chip, "clicked");
    pump_events();
    W2CHECK(strcmp(gtk_stack_get_visible_child_name(app.view_stack), "search") == 0,
            "#tag chip click must navigate to search view");
    const char *sq = gtk_editable_get_text(GTK_EDITABLE(app.main_search_entry));
    W2CHECK(sq != NULL && strcmp(sq, "projekty/żółć") == 0,
            "#tag chip click must populate main_search_entry");
    const char *s_out = gtk_label_get_text(app.search_output);
    W2CHECK(s_out != NULL && strstr(s_out, "match(es)") != NULL,
            "#tag chip click must execute live search.query and match Polish tag notes");

    /* Return to Outliner and click [[Target|Alias Link]] -> basename resolves to Notes/Target.md */
    W2CHECK(brulion_shell_navigate(&app, "page"), "navigate back to page failed");
    pump_events();
    GtkWidget *wl_chip = find_chip_by_data(app.outliner_list_box, "brulion-wikilink-target", "Target");
    W2CHECK(wl_chip != NULL, "[[Target|Alias Link]] chip missing");
    g_signal_emit_by_name(wl_chip, "clicked");
    pump_events();
    W2CHECK(strcmp(app.ctrl.active_page_id, "Notes/Target.md") == 0,
            "[[Target|Alias Link]] must navigate to Notes/Target.md via basename resolution");

    /* Toggle back to Source and verify parity with active buffer */
    gtk_toggle_button_set_active(app.editor_source_toggle_btn, TRUE);
    pump_events();
    W2CHECK(!app.editor_outliner_mode, "Source toggle must disable outliner mode");
    W2CHECK(strcmp(gtk_stack_get_visible_child_name(app.editor_mode_stack), "source") == 0,
            "editor_mode_stack must return to source");
    ed = read_editor_text(app.editor_buffer);
    W2CHECK(ed != NULL && strstr(ed, "# Target Note") != NULL, "Source buffer must contain target note content");
    g_free(ed);

    /* App Lock clears outliner state and child widgets completely */
    gtk_toggle_button_set_active(app.editor_outliner_toggle_btn, TRUE);
    pump_events();
    W2CHECK(count_outliner_rows(app.outliner_list_box) > 0, "outliner rows expected before lock");
    brulion_shell_apply_lock_state(&app, true);
    pump_events();
    W2CHECK(count_outliner_rows(app.outliner_list_box) == 0, "App Lock must clear all outliner row widgets");
    W2CHECK(app.outliner_collapsed_count == 0u, "App Lock must clear collapsed block state");
    W2CHECK(app.outliner_editing_idx == SIZE_MAX, "App Lock must reset editing index");
    W2CHECK(app.outliner_last_page_id[0] == '\0', "App Lock must clear outliner_last_page_id");

    /* Shutdown cleanly */
    brulion_shell_shutdown(&app);
    g_object_unref(adw);
    g_free(cfg_dir);
    g_free(data_dir);
    g_free(vault_dir);
    remove_dir_recursive(tmp_root);
    return true;

done:
    return false;
}

int main(int argc, char **argv) {
    (void)argc;
    (void)argv;
    g_log_set_default_handler(adw_warning_handler, NULL);
    if (!test_parser_and_inline_units()) {
        return 1;
    }
    if (!test_gtk4_outliner_ui_e2e()) {
        return 1;
    }
    printf("WAVE2 OUTLINER E2E PASS\n");
    return g_rc;
}

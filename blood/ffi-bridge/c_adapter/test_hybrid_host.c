/*
 * Live C11 test suite for `brulion_hybrid_host`:
 *   Links BOTH `libbrulion_blood.so` AND audited Rust `libbrulion_platform_ffi.so`.
 *
 * Tests:
 *   1. ABI versions from both Blood and Rust backends
 *   2. ALL 12 canonical `encryption.*` and `lock.*` RPCs:
 *        - Blood raw call fails closed with `delegate_rust_ffi`
 *        - Hybrid call routes strictly to `BRULION_HYBRID_ROUTE_RUST_CRYPTO` and handles cleanly
 *        - Two-phase sizing sentinel check (`needed - 1` writes zero bytes!)
 *   3. Pure-Blood RPC routing (`app.bootstrap`, `vault.create`, `page.create`, `page.read`)
 *      with Polish UTF-8 (`Projekty/Żółw.md`, `Zażółć gęślą jaźń`)
 *   4. `host_call` native CRUD + honest pass-through of `host_tls_required` / `host_pty_required`
 *      / `host_stt_runtime_required` / `host_sandbox_vm_required`
 *   5. `ui_action` (multi-window hold with Polish UTF-8, `lock_app` / `unlock_app` sync),
 *      `ui_state`, and `i18n_translate` (EN/PL/DE + Polish CLDR plurals)
 *   6. Fail-closed `HostEffect` guards: all 9 canonical codes, App Lock refusal rules,
 *      strict vault-jail path validation (adversarial traversal + valid Polish paths),
 *      honest `BRULION_HYBRID_ERR_UNSUPPORTED_RUNTIME` for unattached runtimes
 *   7. Two-phase buffer sizing & sentinel immutability
 *   8. Double-close safety & post-close error codes (`BRULION_HYBRID_ERR_CLOSED`)
 */

#define _POSIX_C_SOURCE 200809L

#include "brulion_hybrid_host.h"

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static int g_assertions = 0;

#define CHECK(cond)                                                                      \
    do {                                                                                 \
        g_assertions++;                                                                  \
        if (!(cond)) {                                                                   \
            fprintf(stderr, "FAIL %s:%d: assertion failed: %s\n", __FILE__, __LINE__,    \
                    #cond);                                                              \
            exit(1);                                                                     \
        }                                                                                \
    } while (0)

static bool bytes_contains(const uint8_t *hay, size_t hay_len, const char *needle) {
    size_t nlen = strlen(needle);
    if (nlen == 0u) {
        return true;
    }
    if (hay == NULL || hay_len < nlen) {
        return false;
    }
    for (size_t i = 0u; i + nlen <= hay_len; i++) {
        if (memcmp(hay + i, needle, nlen) == 0) {
            return true;
        }
    }
    return false;
}

static bool buf_all_byte(const uint8_t *buf, size_t len, uint8_t val) {
    for (size_t i = 0u; i < len; i++) {
        if (buf[i] != val) {
            return false;
        }
    }
    return true;
}

static void check_two_phase_guard(
    const BrulionHybridHost *host,
    uint32_t effect_kind,
    uint32_t action_kind,
    const char *path,
    size_t path_len,
    uint32_t expected_status,
    const char *expected_substr
) {
    uint64_t needed = 0u;
    uint32_t st0 = brulion_hybrid_guard_effect(
        host,
        effect_kind,
        action_kind,
        (const uint8_t *)path,
        path_len,
        NULL,
        0u,
        &needed
    );
    CHECK(st0 == BRULION_HYBRID_BUFFER_TOO_SMALL);
    CHECK(needed > 0u);

    if (needed > 1u) {
        size_t short_len = (size_t)(needed - 1u);
        uint8_t *short_buf = (uint8_t *)malloc(short_len);
        CHECK(short_buf != NULL);
        memset(short_buf, 0xA5, short_len);
        uint64_t needed_short = 0u;
        uint32_t st_s = brulion_hybrid_guard_effect(
            host,
            effect_kind,
            action_kind,
            (const uint8_t *)path,
            path_len,
            short_buf,
            short_len,
            &needed_short
        );
        CHECK(st_s == BRULION_HYBRID_BUFFER_TOO_SMALL);
        CHECK(needed_short == needed);
        CHECK(buf_all_byte(short_buf, short_len, 0xA5));
        free(short_buf);
    }

    uint8_t *buf = (uint8_t *)malloc((size_t)needed + 1u);
    CHECK(buf != NULL);
    uint64_t needed2 = 0u;
    uint32_t st1 = brulion_hybrid_guard_effect(
        host,
        effect_kind,
        action_kind,
        (const uint8_t *)path,
        path_len,
        buf,
        (size_t)needed,
        &needed2
    );
    CHECK(st1 == expected_status);
    CHECK(needed2 == needed);
    buf[needed] = '\0';
    CHECK(bytes_contains(buf, (size_t)needed, expected_substr));
    free(buf);
}

static uint32_t hybrid_rpc_two_phase(
    BrulionHybridHost *host,
    const char *method,
    const char *params,
    uint32_t *out_route,
    char **out_str,
    size_t *out_len
) {
    uint64_t needed = 0u;
    uint32_t st0 = brulion_hybrid_rpc_call(
        host,
        (const uint8_t *)method,
        strlen(method),
        (const uint8_t *)params,
        strlen(params),
        NULL,
        0u,
        &needed,
        out_route
    );
    CHECK(st0 == BRULION_HYBRID_BUFFER_TOO_SMALL);
    CHECK(needed > 0u);

    if (needed > 1u) {
        size_t short_len = (size_t)(needed - 1u);
        uint8_t *short_buf = (uint8_t *)malloc(short_len);
        CHECK(short_buf != NULL);
        memset(short_buf, 0x5A, short_len);
        uint64_t needed_short = 0u;
        uint32_t route_short = 99u;
        uint32_t st_s = brulion_hybrid_rpc_call(
            host,
            (const uint8_t *)method,
            strlen(method),
            (const uint8_t *)params,
            strlen(params),
            short_buf,
            short_len,
            &needed_short,
            &route_short
        );
        CHECK(st_s == BRULION_HYBRID_BUFFER_TOO_SMALL);
        CHECK(needed_short == needed);
        CHECK(route_short == *out_route);
        CHECK(buf_all_byte(short_buf, short_len, 0x5A));
        free(short_buf);
    }

    uint8_t *buf = (uint8_t *)malloc((size_t)needed + 1u);
    CHECK(buf != NULL);
    uint64_t needed2 = 0u;
    uint32_t st1 = brulion_hybrid_rpc_call(
        host,
        (const uint8_t *)method,
        strlen(method),
        (const uint8_t *)params,
        strlen(params),
        buf,
        (size_t)needed,
        &needed2,
        out_route
    );
    CHECK(needed2 == needed);
    buf[needed] = '\0';
    *out_str = (char *)buf;
    *out_len = (size_t)needed;
    return st1;
}

static uint32_t raw_blood_rpc_two_phase(
    BrulionHybridHost *host,
    const char *method,
    const char *params,
    char **out_str,
    size_t *out_len
) {
    uint64_t needed = 0u;
    uint32_t st0 = brulion_hybrid_raw_blood_rpc_call(
        host,
        (const uint8_t *)method,
        strlen(method),
        (const uint8_t *)params,
        strlen(params),
        NULL,
        0u,
        &needed
    );
    CHECK(st0 == BRULION_HYBRID_BUFFER_TOO_SMALL);
    CHECK(needed > 0u);
    uint8_t *buf = (uint8_t *)malloc((size_t)needed + 1u);
    CHECK(buf != NULL);
    uint64_t needed2 = 0u;
    uint32_t st1 = brulion_hybrid_raw_blood_rpc_call(
        host,
        (const uint8_t *)method,
        strlen(method),
        (const uint8_t *)params,
        strlen(params),
        buf,
        (size_t)needed,
        &needed2
    );
    buf[needed] = '\0';
    *out_str = (char *)buf;
    *out_len = (size_t)needed;
    return st1;
}

static uint32_t host_call_two_phase(
    BrulionHybridHost *host,
    const char *cmd,
    const char *params,
    char **out_str,
    size_t *out_len
) {
    uint64_t needed = 0u;
    uint32_t st0 = brulion_hybrid_host_call(
        host,
        (const uint8_t *)cmd,
        strlen(cmd),
        (const uint8_t *)params,
        strlen(params),
        NULL,
        0u,
        &needed
    );
    CHECK(st0 == BRULION_HYBRID_BUFFER_TOO_SMALL);
    CHECK(needed > 0u);
    uint8_t *buf = (uint8_t *)malloc((size_t)needed + 1u);
    CHECK(buf != NULL);
    uint64_t needed2 = 0u;
    uint32_t st1 = brulion_hybrid_host_call(
        host,
        (const uint8_t *)cmd,
        strlen(cmd),
        (const uint8_t *)params,
        strlen(params),
        buf,
        (size_t)needed,
        &needed2
    );
    buf[needed] = '\0';
    *out_str = (char *)buf;
    *out_len = (size_t)needed;
    return st1;
}

static uint32_t ui_action_two_phase(
    BrulionHybridHost *host,
    const char *action,
    char **out_str,
    size_t *out_len
) {
    uint64_t needed = 0u;
    uint32_t st0 = brulion_hybrid_ui_action(
        host,
        (const uint8_t *)action,
        strlen(action),
        NULL,
        0u,
        &needed
    );
    CHECK(st0 == BRULION_HYBRID_BUFFER_TOO_SMALL);
    CHECK(needed > 0u);
    uint8_t *buf = (uint8_t *)malloc((size_t)needed + 1u);
    CHECK(buf != NULL);
    uint64_t needed2 = 0u;
    uint32_t st1 = brulion_hybrid_ui_action(
        host,
        (const uint8_t *)action,
        strlen(action),
        buf,
        (size_t)needed,
        &needed2
    );
    buf[needed] = '\0';
    *out_str = (char *)buf;
    *out_len = (size_t)needed;
    return st1;
}

static uint32_t ui_state_two_phase(BrulionHybridHost *host, char **out_str, size_t *out_len) {
    uint64_t needed = 0u;
    uint32_t st0 = brulion_hybrid_ui_state(host, NULL, 0u, &needed);
    CHECK(st0 == BRULION_HYBRID_BUFFER_TOO_SMALL);
    CHECK(needed > 0u);
    uint8_t *buf = (uint8_t *)malloc((size_t)needed + 1u);
    CHECK(buf != NULL);
    uint64_t needed2 = 0u;
    uint32_t st1 = brulion_hybrid_ui_state(host, buf, (size_t)needed, &needed2);
    buf[needed] = '\0';
    *out_str = (char *)buf;
    *out_len = (size_t)needed;
    return st1;
}

static uint32_t i18n_two_phase(
    const char *locale,
    const char *key,
    uint64_t count,
    uint32_t has_count,
    char **out_str,
    size_t *out_len
) {
    uint64_t needed = 0u;
    uint32_t st0 = brulion_hybrid_i18n_translate(
        (const uint8_t *)locale,
        strlen(locale),
        (const uint8_t *)key,
        strlen(key),
        count,
        has_count,
        NULL,
        0u,
        &needed
    );
    CHECK(st0 == BRULION_HYBRID_BUFFER_TOO_SMALL);
    CHECK(needed > 0u);
    uint8_t *buf = (uint8_t *)malloc((size_t)needed + 1u);
    CHECK(buf != NULL);
    uint64_t needed2 = 0u;
    uint32_t st1 = brulion_hybrid_i18n_translate(
        (const uint8_t *)locale,
        strlen(locale),
        (const uint8_t *)key,
        strlen(key),
        count,
        has_count,
        buf,
        (size_t)needed,
        &needed2
    );
    buf[needed] = '\0';
    *out_str = (char *)buf;
    *out_len = (size_t)needed;
    return st1;
}

static void test_vault_path_validation(void) {
    uint32_t err = 99u;
    const char *valid[] = {
        "Projekty/\xC5\xBB\xC3\xB3\xC5\x82w.md", /* Projekty/Żółw.md */
        "Notatki/Za\xC5\xBC\xC3\xB3\xC5\x82\xC4\x87 g\xC4\x99\xC5\x9Bl\xC4\x85 ja\xC5\xBA\xC5\x84.md",
        "Dziennik/\xC4\x85\xC4\x87\xC4\x99\xC5\x82\xC5\x84\xC3\xB3\xC5\x9B\xC5\xBA\xC5\xBC/2026.md",
        "Katalog/.ukryta-notatka.md",
        "github/notes.md"
    };
    for (size_t i = 0u; i < sizeof(valid) / sizeof(valid[0]); i++) {
        err = 99u;
        CHECK(brulion_hybrid_validate_vault_rel_path(
            (const uint8_t *)valid[i], strlen(valid[i]), &err
        ));
        CHECK(err == BRULION_VAULT_PATH_OK);
    }

    CHECK(!brulion_hybrid_validate_vault_rel_path((const uint8_t *)"", 0u, &err));
    CHECK(err == BRULION_VAULT_PATH_EMPTY);
    CHECK(!brulion_hybrid_validate_vault_rel_path((const uint8_t *)"  \t\n ", 5u, &err));
    CHECK(err == BRULION_VAULT_PATH_EMPTY);
    CHECK(!brulion_hybrid_validate_vault_rel_path((const uint8_t *)"/etc/passwd", 11u, &err));
    CHECK(err == BRULION_VAULT_PATH_ABSOLUTE);
    CHECK(!brulion_hybrid_validate_vault_rel_path((const uint8_t *)"C:/Windows", 10u, &err));
    CHECK(err == BRULION_VAULT_PATH_ABSOLUTE);
    CHECK(!brulion_hybrid_validate_vault_rel_path((const uint8_t *)"../secret.md", 12u, &err));
    CHECK(err == BRULION_VAULT_PATH_PARENT_TRAVERSAL);
    CHECK(!brulion_hybrid_validate_vault_rel_path((const uint8_t *)"a/../../b.md", 12u, &err));
    CHECK(err == BRULION_VAULT_PATH_PARENT_TRAVERSAL);
    CHECK(!brulion_hybrid_validate_vault_rel_path((const uint8_t *)"a\\b.md", 6u, &err));
    CHECK(err == BRULION_VAULT_PATH_BACKSLASH);
    CHECK(!brulion_hybrid_validate_vault_rel_path((const uint8_t *)"%2e%2e/secret.md", 16u, &err));
    CHECK(err == BRULION_VAULT_PATH_PERCENT_TRAVERSAL);
    CHECK(!brulion_hybrid_validate_vault_rel_path((const uint8_t *)"%2E%2fpasswd", 12u, &err));
    CHECK(err == BRULION_VAULT_PATH_PERCENT_TRAVERSAL);
    CHECK(!brulion_hybrid_validate_vault_rel_path((const uint8_t *)"%252e%252e/x", 12u, &err));
    CHECK(err == BRULION_VAULT_PATH_PERCENT_TRAVERSAL);
    CHECK(!brulion_hybrid_validate_vault_rel_path((const uint8_t *)".brulion/config.json", 20u, &err));
    CHECK(err == BRULION_VAULT_PATH_INTERNAL_DIR);
    CHECK(!brulion_hybrid_validate_vault_rel_path((const uint8_t *)"sub/.BRULION/k", 14u, &err));
    CHECK(err == BRULION_VAULT_PATH_INTERNAL_DIR);
    CHECK(!brulion_hybrid_validate_vault_rel_path((const uint8_t *)".git/config", 11u, &err));
    CHECK(err == BRULION_VAULT_PATH_INTERNAL_DIR);
    CHECK(!brulion_hybrid_validate_vault_rel_path((const uint8_t *)"sub/.GIT/HEAD", 13u, &err));
    CHECK(err == BRULION_VAULT_PATH_INTERNAL_DIR);

    const uint8_t nul_slice[] = { 'a', '/', 0u, 'b', '.', 'm', 'd' };
    CHECK(!brulion_hybrid_validate_vault_rel_path(nul_slice, sizeof(nul_slice), &err));
    CHECK(err == BRULION_VAULT_PATH_NULL_BYTE);
}

static uint32_t host_effect_two_phase(
    BrulionHybridHost *host,
    const char *effect_kind,
    const char *payload,
    char **out_str,
    size_t *out_len
) {
    uint64_t needed = 0u;
    uint32_t st0 = brulion_hybrid_host_effect(
        host,
        (const uint8_t *)effect_kind,
        strlen(effect_kind),
        (const uint8_t *)payload,
        strlen(payload),
        NULL,
        0u,
        &needed
    );
    CHECK(st0 == BRULION_HYBRID_BUFFER_TOO_SMALL);
    CHECK(needed > 0u);

    if (needed > 1u) {
        size_t short_len = (size_t)(needed - 1u);
        uint8_t *short_buf = (uint8_t *)malloc(short_len);
        CHECK(short_buf != NULL);
        memset(short_buf, 0x5A, short_len);
        uint64_t needed_short = 0u;
        uint32_t st_s = brulion_hybrid_host_effect(
            host,
            (const uint8_t *)effect_kind,
            strlen(effect_kind),
            (const uint8_t *)payload,
            strlen(payload),
            short_buf,
            short_len,
            &needed_short
        );
        CHECK(st_s == BRULION_HYBRID_BUFFER_TOO_SMALL);
        CHECK(needed_short == needed);
        CHECK(buf_all_byte(short_buf, short_len, 0x5A));
        free(short_buf);
    }

    uint8_t *buf = (uint8_t *)malloc((size_t)needed + 1u);
    CHECK(buf != NULL);
    uint64_t needed2 = 0u;
    uint32_t st1 = brulion_hybrid_host_effect(
        host,
        (const uint8_t *)effect_kind,
        strlen(effect_kind),
        (const uint8_t *)payload,
        strlen(payload),
        buf,
        (size_t)needed,
        &needed2
    );
    CHECK(needed2 == needed);
    buf[needed] = '\0';
    *out_str = (char *)buf;
    *out_len = (size_t)needed;
    return st1;
}

static char *encode_base64_alloc(const uint8_t *src, size_t len) {
    static const char tbl[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    size_t out_len = ((len + 2u) / 3u) * 4u;
    char *out = (char *)malloc(out_len + 1u);
    CHECK(out != NULL);
    size_t j = 0u;
    for (size_t i = 0u; i < len; i += 3u) {
        uint32_t v = ((uint32_t)src[i]) << 16u;
        if (i + 1u < len) {
            v |= ((uint32_t)src[i + 1u]) << 8u;
        }
        if (i + 2u < len) {
            v |= (uint32_t)src[i + 2u];
        }
        out[j++] = tbl[(v >> 18u) & 0x3Fu];
        out[j++] = tbl[(v >> 12u) & 0x3Fu];
        out[j++] = (i + 1u < len) ? tbl[(v >> 6u) & 0x3Fu] : '=';
        out[j++] = (i + 2u < len) ? tbl[v & 0x3Fu] : '=';
    }
    out[j] = '\0';
    return out;
}

static bool extract_json_string_after(
    const char *json,
    const char *marker,
    char *out_buf,
    size_t out_cap
) {
    const char *p = strstr(json, marker);
    if (p == NULL) {
        return false;
    }
    p += strlen(marker);
    size_t i = 0u;
    while (*p != '\0' && *p != '"') {
        if (*p == '\\' && *(p + 1) != '\0') {
            p++;
        }
        if (i + 1u >= out_cap) {
            return false;
        }
        out_buf[i++] = *p++;
    }
    if (*p != '"') {
        return false;
    }
    out_buf[i] = '\0';
    return true;
}

static void write_file_bytes(const char *path, const void *data, size_t len) {
    FILE *fp = fopen(path, "wb");
    CHECK(fp != NULL);
    if (len > 0u) {
        CHECK(fwrite(data, 1u, len, fp) == len);
    }
    CHECK(fclose(fp) == 0);
}

static void rm_rf_temp(const char *path) {
    char cmd[512];
    int n = snprintf(cmd, sizeof(cmd), "rm -rf '%s'", path);
    if (n > 0 && (size_t)n < sizeof(cmd)) {
        (void)system(cmd);
    }
}

static void test_live_rust_host_effects(void) {
    BrulionHybridHost *host = NULL;
    CHECK(brulion_hybrid_open_memory(0u, &host) == BRULION_HYBRID_OK);
    CHECK(host != NULL);

    char *resp = NULL;
    size_t rlen = 0u;

    /* 1. Sandbox VM: retired luau_eval returns honest luau_removed + wasmi 4 built-ins + inspect + render_view */
    CHECK(host_effect_two_phase(
        host,
        "host_sandbox_vm_required",
        "{\"op\":\"luau_eval\",\"code\":\"return { sum = 20 + 22, greeting = \\\"za\xC5\xBC\xC3\xB3\xC5\x82\xC4\x87 g\xC4\x99\xC5\x9Bl\xC4\x85 ja\xC5\xBA\xC5\x84\\\" }\",\"name\":\"hybrid-test\"}",
        &resp, &rlen
    ) == BRULION_HYBRID_RPC_ERROR);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"code\":\"luau_removed\""));
    free(resp);

    CHECK(host_effect_two_phase(
        host,
        "host_sandbox_vm_required",
        "{\"op\":\"luau_eval\",\"code\":\"error('boom')\"}",
        &resp, &rlen
    ) == BRULION_HYBRID_RPC_ERROR);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"code\":\"luau_removed\""));
    free(resp);

    CHECK(host_effect_two_phase(
        host, "host_sandbox_vm_required", "{\"op\":\"wasm_list\"}", &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"engine\":\"wasmi\""));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"count\":4"));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"nawyki\""));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"silownia\""));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"fiszki\""));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"asystent\""));
    free(resp);

    CHECK(host_effect_two_phase(
        host,
        "host_sandbox_vm_required",
        "{\"op\":\"wasm_inspect\",\"pluginId\":\"nawyki\",\"language\":\"pl\"}",
        &resp, &rlen
    ) == BRULION_HYBRID_OK);
    char view_name[128];
    const char *views_arr = strstr(resp, "\"views\":[");
    CHECK(views_arr != NULL);
    CHECK(extract_json_string_after(views_arr, "\"name\":\"", view_name, sizeof(view_name)));
    free(resp);

    char render_payload[256];
    int rn = snprintf(
        render_payload,
        sizeof(render_payload),
        "{\"op\":\"wasm_render_view\",\"pluginId\":\"nawyki\",\"view\":\"%s\",\"language\":\"pl\",\"params\":{}}",
        view_name
    );
    CHECK(rn > 0 && (size_t)rn < sizeof(render_payload));
    CHECK(host_effect_two_phase(
        host, "host_sandbox_vm_required", render_payload, &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"engine\":\"wasmi\""));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"ok\":true"));
    free(resp);

    /* 2. PDF outline (Polish UTF-16BE title) + honest pdf_render_page + PNG IHDR inspection */
    const char *obj1 = "1 0 obj\n<< /Type /Catalog /Pages 2 0 R /Outlines 4 0 R >>\nendobj\n";
    const char *obj2 = "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n";
    const char *obj3 = "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>\nendobj\n";
    const char *obj4 = "4 0 obj\n<< /Type /Outlines /First 5 0 R /Last 5 0 R /Count 1 >>\nendobj\n";
    /* UTF-16BE with BOM for "Rozdział 1: Żółw" */
    const char *obj5 =
        "5 0 obj\n<< /Title <FEFF0052006F007A0064007A00690061014200200031003A0020017B00F301420077> "
        "/Parent 4 0 R /Dest [3 0 R /XYZ 0 792 0] >>\nendobj\n";
    char pdf_buf[1024];
    size_t pdf_len = 0u;
    int pn = snprintf(pdf_buf, sizeof(pdf_buf), "%%PDF-1.4\n");
    CHECK(pn > 0);
    pdf_len = (size_t)pn;
    size_t off1 = pdf_len;
    pn = snprintf(pdf_buf + pdf_len, sizeof(pdf_buf) - pdf_len, "%s", obj1);
    CHECK(pn > 0);
    pdf_len += (size_t)pn;
    size_t off2 = pdf_len;
    pn = snprintf(pdf_buf + pdf_len, sizeof(pdf_buf) - pdf_len, "%s", obj2);
    CHECK(pn > 0);
    pdf_len += (size_t)pn;
    size_t off3 = pdf_len;
    pn = snprintf(pdf_buf + pdf_len, sizeof(pdf_buf) - pdf_len, "%s", obj3);
    CHECK(pn > 0);
    pdf_len += (size_t)pn;
    size_t off4 = pdf_len;
    pn = snprintf(pdf_buf + pdf_len, sizeof(pdf_buf) - pdf_len, "%s", obj4);
    CHECK(pn > 0);
    pdf_len += (size_t)pn;
    size_t off5 = pdf_len;
    pn = snprintf(pdf_buf + pdf_len, sizeof(pdf_buf) - pdf_len, "%s", obj5);
    CHECK(pn > 0);
    pdf_len += (size_t)pn;
    size_t xref_off = pdf_len;
    pn = snprintf(
        pdf_buf + pdf_len,
        sizeof(pdf_buf) - pdf_len,
        "xref\n0 6\n0000000000 65535 f \n%010zu 00000 n \n%010zu 00000 n \n%010zu 00000 n \n"
        "%010zu 00000 n \n%010zu 00000 n \ntrailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n%zu\n%%%%EOF\n",
        off1, off2, off3, off4, off5, xref_off
    );
    CHECK(pn > 0 && pdf_len + (size_t)pn < sizeof(pdf_buf));
    pdf_len += (size_t)pn;

    char *pdf_b64 = encode_base64_alloc((const uint8_t *)pdf_buf, pdf_len);
    char pdf_payload[2048];
    pn = snprintf(
        pdf_payload, sizeof(pdf_payload), "{\"op\":\"pdf_outline\",\"pdfBase64\":\"%s\"}", pdf_b64
    );
    CHECK(pn > 0 && (size_t)pn < sizeof(pdf_payload));
    CHECK(host_effect_two_phase(
        host, "host_pdf_codec_required", pdf_payload, &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"count\":1"));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "Rozdzia\xC5\x82 1: \xC5\xBB\xC3\xB3\xC5\x82w"));
    free(resp);

    pn = snprintf(
        pdf_payload, sizeof(pdf_payload), "{\"op\":\"pdf_render_page\",\"pdfBase64\":\"%s\"}", pdf_b64
    );
    CHECK(pn > 0 && (size_t)pn < sizeof(pdf_payload));
    CHECK(host_effect_two_phase(
        host, "host_pdf_codec_required", pdf_payload, &resp, &rlen
    ) == BRULION_HYBRID_RPC_ERROR);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"code\":\"host_pdf_renderer_unavailable\""));
    free(resp);
    free(pdf_b64);

    char *bad_pdf_b64 = encode_base64_alloc((const uint8_t *)"not a pdf", 9u);
    pn = snprintf(
        pdf_payload, sizeof(pdf_payload), "{\"op\":\"pdf_outline\",\"pdfBase64\":\"%s\"}", bad_pdf_b64
    );
    CHECK(pn > 0 && (size_t)pn < sizeof(pdf_payload));
    CHECK(host_effect_two_phase(
        host, "host_pdf_codec_required", pdf_payload, &resp, &rlen
    ) == BRULION_HYBRID_RPC_ERROR);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"code\":\"invalid_pdf\""));
    free(resp);
    free(bad_pdf_b64);

    const uint8_t png_hdr[29] = {
        0x89u, 'P', 'N', 'G', '\r', '\n', 0x1Au, '\n',
        0u, 0u, 0u, 13u, 'I', 'H', 'D', 'R',
        0u, 0u, 0u, 64u,
        0u, 0u, 0u, 48u,
        8u, 6u, 0u, 0u, 0u
    };
    char *png_b64 = encode_base64_alloc(png_hdr, sizeof(png_hdr));
    char img_payload[256];
    pn = snprintf(
        img_payload, sizeof(img_payload), "{\"op\":\"inspect_image\",\"imageBase64\":\"%s\"}", png_b64
    );
    CHECK(pn > 0 && (size_t)pn < sizeof(img_payload));
    CHECK(host_effect_two_phase(
        host, "host_image_codec_required", img_payload, &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"format\":\"png\""));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"width\":64"));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"height\":48"));
    free(resp);
    free(png_b64);

    /* 3. TLS & SSRF refusal + webhook token masking */
    CHECK(host_effect_two_phase(
        host, "host_tls_required", "{\"op\":\"validate_url\",\"url\":\"https://example.com/api\"}",
        &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"ssrfSafe\":true"));
    free(resp);

    CHECK(host_effect_two_phase(
        host, "host_tls_required", "{\"op\":\"validate_url\",\"url\":\"http://example.com/api\"}",
        &resp, &rlen
    ) == BRULION_HYBRID_RPC_ERROR);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"code\":\"plaintext_http_rejected\""));
    free(resp);

    const char *ssrf_urls[3] = {
        "{\"op\":\"validate_url\",\"url\":\"https://127.0.0.1/internal\"}",
        "{\"op\":\"validate_url\",\"url\":\"https://169.254.169.254/latest/meta-data/\"}",
        "{\"op\":\"validate_url\",\"url\":\"https://[::1]/secret\"}"
    };
    for (size_t i = 0u; i < 3u; i++) {
        CHECK(host_effect_two_phase(
            host, "host_tls_required", ssrf_urls[i], &resp, &rlen
        ) == BRULION_HYBRID_RPC_ERROR);
        CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"code\":\"ssrf_blocked\""));
        free(resp);
    }

    CHECK(host_effect_two_phase(
        host, "host_tls_required", "{\"op\":\"request\",\"url\":\"https://127.0.0.1:9/boom\"}",
        &resp, &rlen
    ) == BRULION_HYBRID_RPC_ERROR);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"code\":\"ssrf_blocked\""));
    free(resp);

    CHECK(host_effect_two_phase(
        host, "host_tls_required", "{\"op\":\"webhook_new_token\"}", &resp, &rlen
    ) == BRULION_HYBRID_OK);
    char token[128];
    CHECK(extract_json_string_after(resp, "\"token\":\"", token, sizeof(token)));
    CHECK(strlen(token) == 43u);
    free(resp);

    char mask_payload[256];
    pn = snprintf(
        mask_payload,
        sizeof(mask_payload),
        "{\"op\":\"webhook_mask_paths\",\"text\":\"POST /hooks/%s\"}",
        token
    );
    CHECK(pn > 0 && (size_t)pn < sizeof(mask_payload));
    CHECK(host_effect_two_phase(
        host, "host_tls_required", mask_payload, &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(!bytes_contains((const uint8_t *)resp, rlen, token));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\xE2\x80\xA6")); /* ellipsis */
    free(resp);

    /* 4. Read-only git executor over temp repo with Polish UTF-8 */
    long pid = (long)getpid();
    char git_dir[160];
    pn = snprintf(git_dir, sizeof(git_dir), "/tmp/brulion-hybrid-git-%ld", pid);
    CHECK(pn > 0 && (size_t)pn < sizeof(git_dir));
    rm_rf_temp(git_dir);
    CHECK(mkdir(git_dir, 0700) == 0);

    char git_cmd[512];
    pn = snprintf(
        git_cmd,
        sizeof(git_cmd),
        "git -C '%s' init -b main >/dev/null 2>&1",
        git_dir
    );
    CHECK(pn > 0 && system(git_cmd) == 0);

    char note_path[256];
    pn = snprintf(note_path, sizeof(note_path), "%s/\xC5\xBB\xC3\xB3\xC5\x82w.md", git_dir);
    CHECK(pn > 0);
    write_file_bytes(note_path, "# Pierwsza wersja\n", 18u);

    pn = snprintf(
        git_cmd,
        sizeof(git_cmd),
        "GIT_AUTHOR_NAME='Jan' GIT_AUTHOR_EMAIL='j@example.com' "
        "GIT_COMMITTER_NAME='Jan' GIT_COMMITTER_EMAIL='j@example.com' "
        "git -C '%s' add . && "
        "GIT_AUTHOR_NAME='Jan' GIT_AUTHOR_EMAIL='j@example.com' "
        "GIT_COMMITTER_NAME='Jan' GIT_COMMITTER_EMAIL='j@example.com' "
        "git -C '%s' commit -m 'Pierwszy wpis: za\xC5\xBC\xC3\xB3\xC5\x82\xC4\x87' >/dev/null 2>&1",
        git_dir, git_dir
    );
    CHECK(pn > 0 && system(git_cmd) == 0);
    write_file_bytes(note_path, "# Pierwsza wersja\nDruga linia\n", 30u);

    char git_payload[512];
    pn = snprintf(git_payload, sizeof(git_payload), "{\"op\":\"git_status\",\"repoPath\":\"%s\"}", git_dir);
    CHECK(pn > 0);
    CHECK(host_effect_two_phase(
        host, "host_process_runtime_required", git_payload, &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"head\":\"main\""));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\xC5\xBB\xC3\xB3\xC5\x82w.md"));
    free(resp);

    pn = snprintf(git_payload, sizeof(git_payload), "{\"op\":\"git_log\",\"repoPath\":\"%s\",\"limit\":5}", git_dir);
    CHECK(pn > 0);
    CHECK(host_effect_two_phase(
        host, "host_process_runtime_required", git_payload, &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"count\":1"));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "za\xC5\xBC\xC3\xB3\xC5\x82\xC4\x87"));
    free(resp);

    pn = snprintf(git_payload, sizeof(git_payload), "{\"op\":\"git_branches\",\"repoPath\":\"%s\"}", git_dir);
    CHECK(pn > 0);
    CHECK(host_effect_two_phase(
        host, "host_process_runtime_required", git_payload, &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"name\":\"main\""));
    free(resp);

    pn = snprintf(
        git_payload,
        sizeof(git_payload),
        "{\"op\":\"git_diff\",\"repoPath\":\"%s\",\"path\":\"\xC5\xBB\xC3\xB3\xC5\x82w.md\"}",
        git_dir
    );
    CHECK(pn > 0);
    CHECK(host_effect_two_phase(
        host, "host_process_runtime_required", git_payload, &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "+Druga linia"));
    free(resp);

    pn = snprintf(
        git_payload,
        sizeof(git_payload),
        "{\"op\":\"git_diff\",\"repoPath\":\"%s\",\"revision\":\"--exec=id\"}",
        git_dir
    );
    CHECK(pn > 0);
    CHECK(host_effect_two_phase(
        host, "host_process_runtime_required", git_payload, &resp, &rlen
    ) == BRULION_HYBRID_RPC_ERROR);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"code\":\"invalid_payload\""));
    free(resp);

    pn = snprintf(
        git_payload,
        sizeof(git_payload),
        "{\"op\":\"git_diff\",\"repoPath\":\"%s\",\"path\":\"../secret.md\"}",
        git_dir
    );
    CHECK(pn > 0);
    CHECK(host_effect_two_phase(
        host, "host_process_runtime_required", git_payload, &resp, &rlen
    ) == BRULION_HYBRID_RPC_ERROR);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"code\":\"invalid_payload\""));
    free(resp);

    CHECK(host_effect_two_phase(
        host, "host_process_runtime_required", "{\"op\":\"code_terminal_exec\",\"cmd\":\"id\"}",
        &resp, &rlen
    ) == BRULION_HYBRID_RPC_ERROR);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"code\":\"unsupported_process_op\""));
    free(resp);
    rm_rf_temp(git_dir);

    /* 5. OS adapter: vault jail + escaping symlink + memory keychain round-trip */
    char vault_dir[160];
    char outside_dir[160];
    pn = snprintf(vault_dir, sizeof(vault_dir), "/tmp/brulion-hybrid-vault-%ld", pid);
    CHECK(pn > 0);
    pn = snprintf(outside_dir, sizeof(outside_dir), "/tmp/brulion-hybrid-outside-%ld", pid);
    CHECK(pn > 0);
    rm_rf_temp(vault_dir);
    rm_rf_temp(outside_dir);
    CHECK(mkdir(vault_dir, 0700) == 0);
    CHECK(mkdir(outside_dir, 0700) == 0);

    char sub_dir[256];
    char polish_file[320];
    char outside_file[256];
    char symlink_path[256];
    pn = snprintf(sub_dir, sizeof(sub_dir), "%s/Projekty", vault_dir);
    CHECK(pn > 0 && mkdir(sub_dir, 0700) == 0);
    pn = snprintf(polish_file, sizeof(polish_file), "%s/\xC5\xBB\xC3\xB3\xC5\x82w.md", sub_dir);
    CHECK(pn > 0);
    write_file_bytes(polish_file, "# \xC5\xBB\xC3\xB3\xC5\x82w\n", 9u);
    pn = snprintf(outside_file, sizeof(outside_file), "%s/secret.txt", outside_dir);
    CHECK(pn > 0);
    write_file_bytes(outside_file, "top-secret", 10u);
    pn = snprintf(symlink_path, sizeof(symlink_path), "%s/escape-link.md", vault_dir);
    CHECK(pn > 0 && symlink(outside_file, symlink_path) == 0);

    char os_payload[512];
    pn = snprintf(
        os_payload,
        sizeof(os_payload),
        "{\"op\":\"vault_reveal_path\",\"vaultRoot\":\"%s\",\"relPath\":\"Projekty/\xC5\xBB\xC3\xB3\xC5\x82w.md\"}",
        vault_dir
    );
    CHECK(pn > 0);
    CHECK(host_effect_two_phase(
        host, "host_os_adapter_required", os_payload, &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"exists\":true"));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"symlinkSafe\":true"));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"openedExternally\":false"));
    free(resp);

    const char *bad_rels[5] = {
        "../outside.md",
        "%2e%2e/secret.md",
        ".brulion/encryption.json",
        ".git/config",
        "escape-link.md"
    };
    for (size_t i = 0u; i < 5u; i++) {
        pn = snprintf(
            os_payload,
            sizeof(os_payload),
            "{\"op\":\"vault_open_external_file\",\"vaultRoot\":\"%s\",\"relPath\":\"%s\"}",
            vault_dir, bad_rels[i]
        );
        CHECK(pn > 0);
        CHECK(host_effect_two_phase(
            host, "host_os_adapter_required", os_payload, &resp, &rlen
        ) == BRULION_HYBRID_RPC_ERROR);
        CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"code\":\"vault_jail_violation\""));
        free(resp);
    }
    rm_rf_temp(vault_dir);
    rm_rf_temp(outside_dir);

    CHECK(host_effect_two_phase(
        host,
        "host_os_adapter_required",
        "{\"op\":\"keychain_set\",\"scopePath\":\"/tmp/brulion-hybrid-kc\",\"key\":\"tok\",\"value\":\"sekret-za\xC5\xBC\xC3\xB3\xC5\x82\xC4\x87-123\"}",
        &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"stored\":true"));
    free(resp);

    CHECK(host_effect_two_phase(
        host,
        "host_os_adapter_required",
        "{\"op\":\"keychain_get\",\"scopePath\":\"/tmp/brulion-hybrid-kc\",\"key\":\"tok\"}",
        &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"found\":true"));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "sekret-za\xC5\xBC\xC3\xB3\xC5\x82\xC4\x87-123"));
    free(resp);

    CHECK(host_effect_two_phase(
        host,
        "host_os_adapter_required",
        "{\"op\":\"keychain_delete\",\"scopePath\":\"/tmp/brulion-hybrid-kc\",\"key\":\"tok\"}",
        &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"deleted\":true"));
    free(resp);

    CHECK(host_effect_two_phase(
        host,
        "host_os_adapter_required",
        "{\"op\":\"keychain_get\",\"scopePath\":\"/tmp/brulion-hybrid-kc\",\"key\":\"tok\"}",
        &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"found\":false"));
    free(resp);

    /* 6. Honest error for delegate_rust_ffi plus live PTY, STT, LLM, PDF search & OS capabilities */
    CHECK(host_effect_two_phase(host, "delegate_rust_ffi", "{}", &resp, &rlen)
          == BRULION_HYBRID_RPC_ERROR);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"code\":\"delegate_rust_ffi\""));
    free(resp);

    /* 6a. Live host_pty_required: list -> spawn -> write Polish UTF-8 -> read -> kill */
    const char *polish_pty = "za\xC5\xBC\xC3\xB3\xC5\x82\xC4\x87 g\xC4\x99\xC5\x9Bl\xC4\x85 ja\xC5\xBA\xC5\x84";
    CHECK(host_effect_two_phase(host, "host_pty_required", "{\"op\":\"pty_list\"}", &resp, &rlen)
          == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"count\":0"));
    free(resp);

    CHECK(host_effect_two_phase(
        host, "host_pty_required", "{\"op\":\"pty_spawn\",\"cols\":80,\"rows\":24}",
        &resp, &rlen
    ) == BRULION_HYBRID_OK);
    char pty_id[64];
    CHECK(extract_json_string_after(resp, "\"sessionId\":\"", pty_id, sizeof(pty_id)));
    free(resp);

    char pty_write_payload[256];
    pn = snprintf(
        pty_write_payload,
        sizeof(pty_write_payload),
        "{\"op\":\"pty_write\",\"sessionId\":\"%s\",\"data\":\"echo \\\"%s\\\"\\n\"}",
        pty_id,
        polish_pty
    );
    CHECK(pn > 0 && (size_t)pn < sizeof(pty_write_payload));
    CHECK(host_effect_two_phase(host, "host_pty_required", pty_write_payload, &resp, &rlen)
          == BRULION_HYBRID_OK);
    free(resp);

    char pty_read_payload[160];
    pn = snprintf(
        pty_read_payload,
        sizeof(pty_read_payload),
        "{\"op\":\"pty_read\",\"sessionId\":\"%s\",\"timeoutMs\":250}",
        pty_id
    );
    CHECK(pn > 0 && (size_t)pn < sizeof(pty_read_payload));
    bool saw_polish_pty = false;
    for (int attempt = 0; attempt < 20; attempt++) {
        CHECK(host_effect_two_phase(host, "host_pty_required", pty_read_payload, &resp, &rlen)
              == BRULION_HYBRID_OK);
        if (bytes_contains((const uint8_t *)resp, rlen, polish_pty)) {
            saw_polish_pty = true;
            free(resp);
            break;
        }
        free(resp);
    }
    CHECK(saw_polish_pty);

    char pty_kill_payload[128];
    pn = snprintf(
        pty_kill_payload,
        sizeof(pty_kill_payload),
        "{\"op\":\"pty_kill\",\"sessionId\":\"%s\"}",
        pty_id
    );
    CHECK(pn > 0 && (size_t)pn < sizeof(pty_kill_payload));
    CHECK(host_effect_two_phase(host, "host_pty_required", pty_kill_payload, &resp, &rlen)
          == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"killed\":true"));
    free(resp);

    /* 6b. Live host_stt_runtime_required: models, languages, status, honest missing whisper-cli */
    CHECK(host_effect_two_phase(host, "host_stt_runtime_required", "{\"op\":\"stt_models\"}", &resp, &rlen)
          == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "whisper-small"));
    free(resp);

    CHECK(host_effect_two_phase(
        host, "host_stt_runtime_required", "{\"op\":\"stt_languages\",\"language\":\"pl\"}",
        &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"resolved\":\"pl\""));
    free(resp);

    CHECK(host_effect_two_phase(host, "host_stt_runtime_required", "{\"op\":\"stt_status\"}", &resp, &rlen)
          == BRULION_HYBRID_OK);
    bool whisper_absent = bytes_contains((const uint8_t *)resp, rlen, "\"whisperCliPath\":null");
    free(resp);

    if (whisper_absent) {
        char stt_dir_tmpl[] = "/tmp/brulion-hybrid-stt-XXXXXX";
        char *stt_dir = mkdtemp(stt_dir_tmpl);
        CHECK(stt_dir != NULL);
        char wav_file[256];
        pn = snprintf(wav_file, sizeof(wav_file), "%s/voice.wav", stt_dir);
        CHECK(pn > 0 && (size_t)pn < sizeof(wav_file));
        FILE *wf = fopen(wav_file, "wb");
        CHECK(wf != NULL);
        const char wav_hdr[] = "RIFF0000WAVEfmt ";
        CHECK(fwrite(wav_hdr, 1u, sizeof(wav_hdr) - 1u, wf) == sizeof(wav_hdr) - 1u);
        CHECK(fclose(wf) == 0);

        char stt_payload[384];
        pn = snprintf(
            stt_payload,
            sizeof(stt_payload),
            "{\"op\":\"stt_transcribe_wav\",\"vaultRoot\":\"%s\",\"wavRelPath\":\"voice.wav\",\"language\":\"pl\"}",
            stt_dir
        );
        CHECK(pn > 0 && (size_t)pn < sizeof(stt_payload));
        CHECK(host_effect_two_phase(host, "host_stt_runtime_required", stt_payload, &resp, &rlen)
              == BRULION_HYBRID_RPC_ERROR);
        CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"code\":\"whisper_binary_not_installed\""));
        free(resp);
        (void)remove(wav_file);
        (void)remove(stt_dir);
    }

    /* 6c. Live host_llm_provider_required: ai_build_request & ai_parse_reply */
    CHECK(host_effect_two_phase(
        host,
        "host_llm_provider_required",
        "{\"op\":\"ai_build_request\",\"provider\":\"anthropic\",\"apiKey\":\"sk-hybrid\",\"model\":\"claude-sonnet-4-20250514\",\"prompt\":\"Cze\xC5\x9B\xC4\x87\"}",
        &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"url\":\"https://api.anthropic.com/v1/messages\""));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"x-api-key\":\"sk-hybrid\""));
    free(resp);

    CHECK(host_effect_two_phase(
        host,
        "host_llm_provider_required",
        "{\"op\":\"ai_parse_reply\",\"provider\":\"openai\",\"status\":200,\"body\":\"{\\\"model\\\":\\\"m\\\",\\\"choices\\\":[{\\\"finish_reason\\\":\\\"stop\\\",\\\"message\\\":{\\\"content\\\":\\\"Za\\u017c\\u00f3\\u0142\\u0107\\\"}}],\\\"usage\\\":{\\\"prompt_tokens\\\":3,\\\"completion_tokens\\\":2}}\"}",
        &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"ok\":true"));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "Za\xC5\xBC\xC3\xB3\xC5\x82\xC4\x87"));
    free(resp);

    /* 6d. Live host_pdf_codec_required: pdf_search_text (diacritics-insensitive Polish) */
    CHECK(host_effect_two_phase(
        host,
        "host_pdf_codec_required",
        "{\"op\":\"pdf_search_text\",\"text\":\"Tekst: Za\xC5\xBC\xC3\xB3\xC5\x82\xC4\x87 g\xC4\x99\xC5\x9Bl\xC4\x85 ja\xC5\xBA\xC5\x84\",\"query\":\"zazolc gesla\"}",
        &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"count\":1"));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "Za\xC5\xBC\xC3\xB3\xC5\x82\xC4\x87 g\xC4\x99\xC5\x9Bl\xC4\x85"));
    free(resp);

    /* 6e. Live host_os_adapter_required: os_capabilities */
    CHECK(host_effect_two_phase(
        host, "host_os_adapter_required", "{\"op\":\"os_capabilities\"}",
        &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"tray\":{\"owner\":\"native_ui_shell\",\"reason\""));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"supportedInFfi\":false"));
    free(resp);


    /* 7. Adapter-side App Lock check alone refuses sensitive live effect */
    CHECK(brulion_hybrid_set_app_locked(host, true) == BRULION_HYBRID_OK);
    CHECK(host_effect_two_phase(
        host, "host_sandbox_vm_required", "{\"op\":\"luau_eval\",\"code\":\"return 1\"}",
        &resp, &rlen
    ) == BRULION_HYBRID_ERR_APP_LOCKED);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"code\":\"app_locked\""));
    free(resp);
    CHECK(brulion_hybrid_set_app_locked(host, false) == BRULION_HYBRID_OK);

    /* 8. Invalid/oversized guards on brulion_hybrid_host_effect */
    uint64_t needed = 0u;
    CHECK(brulion_hybrid_host_effect(
        host, (const uint8_t *)"   ", 3u, (const uint8_t *)"{}", 2u, NULL, 0u, &needed
    ) == BRULION_HYBRID_INVALID_ARGUMENT);
    size_t over = BRULION_HYBRID_MAX_PAYLOAD_BYTES + 1u;
    uint8_t *big = (uint8_t *)malloc(over);
    CHECK(big != NULL);
    memset(big, 'x', over);
    CHECK(brulion_hybrid_host_effect(
        host, (const uint8_t *)"host_pty_required", 17u, big, over, NULL, 0u, &needed
    ) == BRULION_HYBRID_INVALID_ARGUMENT);
    free(big);

    brulion_hybrid_close(&host);
    CHECK(brulion_hybrid_host_effect(
        host, (const uint8_t *)"host_pty_required", 17u,
        (const uint8_t *)"{}", 2u, NULL, 0u, &needed
    ) == BRULION_HYBRID_ERR_CLOSED);

    /* 9. Full Rust PIN lock.configure -> lock.lock -> refuse -> lock.unlock -> resume */
    BrulionHybridHost *lock_host = NULL;
    CHECK(brulion_hybrid_open_memory(0u, &lock_host) == BRULION_HYBRID_OK);
    uint32_t route = 99u;
    CHECK(hybrid_rpc_two_phase(
        lock_host, "lock.configure",
        "{\"enabled\":true,\"method\":\"pin\",\"pin\":\"1234\",\"idleMinutes\":0}",
        &route, &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(route == BRULION_HYBRID_ROUTE_RUST_CRYPTO);
    free(resp);

    CHECK(hybrid_rpc_two_phase(lock_host, "lock.lock", "{}", &route, &resp, &rlen)
          == BRULION_HYBRID_OK);
    CHECK(route == BRULION_HYBRID_ROUTE_RUST_CRYPTO);
    free(resp);

    bool locked = false;
    CHECK(brulion_hybrid_is_app_locked(lock_host, &locked) == BRULION_HYBRID_OK);
    CHECK(locked);

    const char *blocked_effs[3] = {
        "host_sandbox_vm_required",
        "host_tls_required",
        "host_os_adapter_required"
    };
    const char *blocked_payloads[3] = {
        "{\"op\":\"luau_eval\",\"code\":\"return 1\"}",
        "{\"op\":\"validate_url\",\"url\":\"https://example.com\"}",
        "{\"op\":\"vault_reveal_path\",\"relPath\":\"Projekty/\xC5\xBB\xC3\xB3\xC5\x82w.md\"}"
    };
    for (size_t i = 0u; i < 3u; i++) {
        CHECK(host_effect_two_phase(
            lock_host, blocked_effs[i], blocked_payloads[i], &resp, &rlen
        ) == BRULION_HYBRID_ERR_APP_LOCKED);
        CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"code\":\"app_locked\""));
        free(resp);
    }

    CHECK(hybrid_rpc_two_phase(
        lock_host, "lock.unlock", "{\"pin\":\"1234\"}", &route, &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(route == BRULION_HYBRID_ROUTE_RUST_CRYPTO);
    free(resp);
    CHECK(brulion_hybrid_is_app_locked(lock_host, &locked) == BRULION_HYBRID_OK);
    CHECK(!locked);

    CHECK(host_effect_two_phase(
        lock_host, "host_sandbox_vm_required", "{\"op\":\"wasm_list\"}",
        &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"count\":4"));
    free(resp);
    CHECK(host_effect_two_phase(
        lock_host, "host_sandbox_vm_required", "{\"op\":\"luau_eval\",\"code\":\"return 7 * 6\"}",
        &resp, &rlen
    ) == BRULION_HYBRID_RPC_ERROR);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"code\":\"luau_removed\""));
    free(resp);
    brulion_hybrid_close(&lock_host);
}

int main(void) {
    CHECK(brulion_hybrid_abi_version_blood() == 1u);
    CHECK(brulion_hybrid_abi_version_rust() == 1u);

    test_vault_path_validation();
    test_live_rust_host_effects();

    /* Verify all 10 canonical HostEffect wire codes. */
    CHECK(strcmp(brulion_hybrid_host_effect_code(BRULION_HOST_EFFECT_DELEGATE_RUST_FFI), "delegate_rust_ffi") == 0);
    CHECK(strcmp(brulion_hybrid_host_effect_code(BRULION_HOST_EFFECT_TLS_REQUIRED), "host_tls_required") == 0);
    CHECK(strcmp(brulion_hybrid_host_effect_code(BRULION_HOST_EFFECT_SANDBOX_VM_REQUIRED), "host_sandbox_vm_required") == 0);
    CHECK(strcmp(brulion_hybrid_host_effect_code(BRULION_HOST_EFFECT_PTY_REQUIRED), "host_pty_required") == 0);
    CHECK(strcmp(brulion_hybrid_host_effect_code(BRULION_HOST_EFFECT_STT_RUNTIME_REQUIRED), "host_stt_runtime_required") == 0);
    CHECK(strcmp(brulion_hybrid_host_effect_code(BRULION_HOST_EFFECT_PROCESS_RUNTIME_REQUIRED), "host_process_runtime_required") == 0);
    CHECK(strcmp(brulion_hybrid_host_effect_code(BRULION_HOST_EFFECT_PDF_CODEC_REQUIRED), "host_pdf_codec_required") == 0);
    CHECK(strcmp(brulion_hybrid_host_effect_code(BRULION_HOST_EFFECT_IMAGE_CODEC_REQUIRED), "host_image_codec_required") == 0);
    CHECK(strcmp(brulion_hybrid_host_effect_code(BRULION_HOST_EFFECT_OS_ADAPTER_REQUIRED), "host_os_adapter_required") == 0);
    CHECK(strcmp(brulion_hybrid_host_effect_code(BRULION_HOST_EFFECT_LLM_PROVIDER_REQUIRED), "host_llm_provider_required") == 0);
    CHECK(brulion_hybrid_host_effect_code(99u) == NULL);

    BrulionHybridHost *host = NULL;
    CHECK(brulion_hybrid_open_memory(0u, &host) == BRULION_HYBRID_OK);
    CHECK(host != NULL);

    /* ALL 12 canonical encryption.* / lock.* RPCs:
     *   - raw Blood MUST fail closed with `delegate_rust_ffi`
     *   - hybrid router MUST route to BRULION_HYBRID_ROUTE_RUST_CRYPTO
     */
    const char *crypto_methods[12] = {
        "encryption.status",
        "encryption.unlockNote",
        "encryption.lockNote",
        "encryption.encryptNote",
        "encryption.decryptNotePermanently",
        "encryption.encryptInline",
        "encryption.decryptInline",
        "lock.status",
        "lock.unlock",
        "lock.lock",
        "lock.configure",
        "lock.activity"
    };
    /* Whitespace-padded crypto method routes to Rust before any mutating lock.* call! */
    const char *padded = "  lock.status  ";
    uint32_t padded_route = 99u;
    char *presp = NULL;
    size_t plen = 0u;
    CHECK(hybrid_rpc_two_phase(host, padded, "{}", &padded_route, &presp, &plen) == BRULION_HYBRID_OK);
    CHECK(padded_route == BRULION_HYBRID_ROUTE_RUST_CRYPTO);
    CHECK(bytes_contains((const uint8_t *)presp, plen, "\"locked\":false"));
    free(presp);

    for (size_t i = 0u; i < 12u; i++) {
        const char *m = crypto_methods[i];
        CHECK(brulion_hybrid_is_rust_crypto_method((const uint8_t *)m, strlen(m)));

        char *bresp = NULL;
        size_t blen = 0u;
        uint32_t bst = raw_blood_rpc_two_phase(host, m, "{}", &bresp, &blen);
        CHECK(bst == BRULION_HYBRID_RPC_ERROR);
        CHECK(bytes_contains((const uint8_t *)bresp, blen, "delegate_rust_ffi"));
        free(bresp);

        uint32_t route = 99u;
        char *rresp = NULL;
        size_t rlen = 0u;
        uint32_t rst = hybrid_rpc_two_phase(host, m, "{}", &route, &rresp, &rlen);
        CHECK(route == BRULION_HYBRID_ROUTE_RUST_CRYPTO);
        CHECK(!bytes_contains((const uint8_t *)rresp, rlen, "delegate_rust_ffi"));
        if (strcmp(m, "lock.status") == 0) {
            CHECK(rst == BRULION_HYBRID_OK);
            CHECK(bytes_contains((const uint8_t *)rresp, rlen, "\"locked\":false"));
        }
        free(rresp);
    }

    /* Reset adapter lock flag cleanly after the loop exercised `lock.lock` against Rust. */
    CHECK(brulion_hybrid_set_app_locked(host, false) == BRULION_HYBRID_OK);

    /* Non-crypto RPCs route to Blood and support Polish UTF-8 round-trip. */
    uint32_t route = 99u;
    char *resp = NULL;
    size_t rlen = 0u;
    CHECK(hybrid_rpc_two_phase(host, "app.bootstrap", "{}", &route, &resp, &rlen) == BRULION_HYBRID_OK);
    CHECK(route == BRULION_HYBRID_ROUTE_BLOOD);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"canonical_method_count\":237"));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "blood"));
    free(resp);

    CHECK(hybrid_rpc_two_phase(
        host, "vault.create", "{\"path\":\"/hybrid-pl\"}", &route, &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(route == BRULION_HYBRID_ROUTE_BLOOD);
    free(resp);

    const char *create_pl =
        "{\"path\":\"Projekty/\xC5\xBB\xC3\xB3\xC5\x82w.md\","
        "\"content\":\"# \xC5\xBB\xC3\xB3\xC5\x82w\\nZa\xC5\xBC\xC3\xB3\xC5\x82\xC4\x87 "
        "g\xC4\x99\xC5\x9Bl\xC4\x85 ja\xC5\xBA\xC5\x84\\n\"}";
    CHECK(hybrid_rpc_two_phase(host, "page.create", create_pl, &route, &resp, &rlen)
          == BRULION_HYBRID_OK);
    CHECK(route == BRULION_HYBRID_ROUTE_BLOOD);
    free(resp);

    const char *read_pl = "{\"pageId\":\"Projekty/\xC5\xBB\xC3\xB3\xC5\x82w.md\"}";
    CHECK(hybrid_rpc_two_phase(host, "page.read", read_pl, &route, &resp, &rlen)
          == BRULION_HYBRID_OK);
    CHECK(route == BRULION_HYBRID_ROUTE_BLOOD);
    CHECK(bytes_contains((const uint8_t *)resp, rlen,
                         "Za\xC5\xBC\xC3\xB3\xC5\x82\xC4\x87 g\xC4\x99\xC5\x9Bl\xC4\x85 ja\xC5\xBA\xC5\x84"));
    free(resp);

    /* Host calls: native CRUD succeeds; unattached external runtimes fail honestly. */
    CHECK(host_call_two_phase(
        host, "sync_save_config", "{\"enabled\":true,\"provider\":\"syncthing\"}", &resp, &rlen
    ) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "syncthing"));
    free(resp);

    CHECK(host_call_two_phase(host, "github_sync_now", "{}", &resp, &rlen)
          == BRULION_HYBRID_RPC_ERROR);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "host_tls_required"));
    free(resp);

    CHECK(host_call_two_phase(host, "code_pty_list", "{}", &resp, &rlen)
          == BRULION_HYBRID_RPC_ERROR);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "host_pty_required"));
    free(resp);

    CHECK(host_call_two_phase(host, "speech_dictation_stop", "{}", &resp, &rlen)
          == BRULION_HYBRID_RPC_ERROR);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "host_stt_runtime_required"));
    free(resp);

    CHECK(host_call_two_phase(host, "ext_vm_eval_macro", "{}", &resp, &rlen)
          == BRULION_HYBRID_RPC_ERROR);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "host_sandbox_vm_required"));
    free(resp);

    /* Guard checks while unlocked: crypto delegates, bad paths fail jail, unattached runtimes honest. */
    const char *good_pl = "Projekty/\xC5\xBB\xC3\xB3\xC5\x82w.md";
    check_two_phase_guard(
        host, BRULION_HOST_EFFECT_DELEGATE_RUST_FFI,
        BRULION_HYBRID_ACTION_PUBLIC_STATUS_READ, "", 0u,
        BRULION_HYBRID_RPC_ERROR, "delegate_rust_ffi"
    );
    check_two_phase_guard(
        host, BRULION_HOST_EFFECT_PTY_REQUIRED,
        BRULION_HYBRID_ACTION_PUBLIC_STATUS_READ, "", 0u,
        BRULION_HYBRID_ERR_UNSUPPORTED_RUNTIME, "host_pty_required"
    );
    check_two_phase_guard(
        host, BRULION_HOST_EFFECT_STT_RUNTIME_REQUIRED,
        BRULION_HYBRID_ACTION_PUBLIC_STATUS_READ, "", 0u,
        BRULION_HYBRID_ERR_UNSUPPORTED_RUNTIME, "host_stt_runtime_required"
    );
    check_two_phase_guard(
        host, BRULION_HOST_EFFECT_TLS_REQUIRED,
        BRULION_HYBRID_ACTION_PUBLIC_STATUS_READ, "", 0u,
        BRULION_HYBRID_ERR_UNSUPPORTED_RUNTIME, "host_tls_required"
    );
    check_two_phase_guard(
        host, BRULION_HOST_EFFECT_OS_ADAPTER_REQUIRED,
        BRULION_HYBRID_ACTION_NOTE_CONTENT_REVEAL, good_pl, strlen(good_pl),
        BRULION_HYBRID_ERR_UNSUPPORTED_RUNTIME, "host_os_adapter_required"
    );
    check_two_phase_guard(
        host, BRULION_HOST_EFFECT_OS_ADAPTER_REQUIRED,
        BRULION_HYBRID_ACTION_NOTE_CONTENT_REVEAL, "../secret.md", 12u,
        BRULION_HYBRID_ERR_VAULT_JAIL, "vault_jail_violation"
    );
    check_two_phase_guard(
        host, BRULION_HOST_EFFECT_OS_ADAPTER_REQUIRED,
        BRULION_HYBRID_ACTION_NOTE_CONTENT_REVEAL, "%2e%2e/secret.md", 16u,
        BRULION_HYBRID_ERR_VAULT_JAIL, "vault_jail_violation"
    );
    check_two_phase_guard(
        host, BRULION_HOST_EFFECT_OS_ADAPTER_REQUIRED,
        BRULION_HYBRID_ACTION_NOTE_CONTENT_REVEAL, ".brulion/config.json", 20u,
        BRULION_HYBRID_ERR_VAULT_JAIL, "vault_jail_violation"
    );
    check_two_phase_guard(
        host, BRULION_HOST_EFFECT_OS_ADAPTER_REQUIRED,
        BRULION_HYBRID_ACTION_NOTE_CONTENT_REVEAL, "", 0u,
        BRULION_HYBRID_ERR_VAULT_JAIL, "vault_jail_violation"
    );

    /* UI action syncs App Lock and verifies multi-window hold with Polish UTF-8. */
    CHECK(ui_action_two_phase(
        host,
        "{\"action\":\"window_hold\",\"window_id\":\"main\",\"reason\":\"source\",\"dirty_path\":\"\xC5\x81\xC3\xB3\xC5\xBA.md\"}",
        &resp, &rlen
    ) == BRULION_HYBRID_OK);
    free(resp);

    CHECK(ui_action_two_phase(host, "{\"action\":\"lock_app\"}", &resp, &rlen) == BRULION_HYBRID_OK);
    free(resp);
    bool is_locked = false;
    CHECK(brulion_hybrid_is_app_locked(host, &is_locked) == BRULION_HYBRID_OK);
    CHECK(is_locked);

    check_two_phase_guard(
        host, BRULION_HOST_EFFECT_OS_ADAPTER_REQUIRED,
        BRULION_HYBRID_ACTION_NOTE_CONTENT_REVEAL, good_pl, strlen(good_pl),
        BRULION_HYBRID_ERR_APP_LOCKED, "app_locked"
    );
    check_two_phase_guard(
        host, BRULION_HOST_EFFECT_OS_ADAPTER_REQUIRED,
        BRULION_HYBRID_ACTION_VAULT_REVEAL, good_pl, strlen(good_pl),
        BRULION_HYBRID_ERR_APP_LOCKED, "app_locked"
    );
    check_two_phase_guard(
        host, BRULION_HOST_EFFECT_OS_ADAPTER_REQUIRED,
        BRULION_HYBRID_ACTION_EXTERNAL_FILE_OPEN, good_pl, strlen(good_pl),
        BRULION_HYBRID_ERR_APP_LOCKED, "app_locked"
    );
    check_two_phase_guard(
        host, BRULION_HOST_EFFECT_OS_ADAPTER_REQUIRED,
        BRULION_HYBRID_ACTION_CLIPBOARD_SECRET_COPY, "", 0u,
        BRULION_HYBRID_ERR_APP_LOCKED, "app_locked"
    );
    /* Public status reads are still allowed through App Lock (fail honestly as unattached). */
    check_two_phase_guard(
        host, BRULION_HOST_EFFECT_OS_ADAPTER_REQUIRED,
        BRULION_HYBRID_ACTION_PUBLIC_STATUS_READ, "", 0u,
        BRULION_HYBRID_ERR_UNSUPPORTED_RUNTIME, "host_os_adapter_required"
    );

    CHECK(ui_state_two_phase(host, &resp, &rlen) == BRULION_HYBRID_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"app_locked\":true"));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"window_hold_count\":1"));
    free(resp);

    /* Polish CLDR pluralization via Blood i18n bridge. */
    CHECK(i18n_two_phase("pl", "count.tasks", 23u, 1u, &resp, &rlen) == BRULION_HYBRID_OK);
    CHECK(strcmp(resp, "23 zadania") == 0);
    free(resp);
    CHECK(i18n_two_phase("pl", "count.tasks", 5u, 1u, &resp, &rlen) == BRULION_HYBRID_OK);
    CHECK(strcmp(resp, "5 zada\xC5\x84") == 0);
    free(resp);

    /* Reject oversized payload (> 4 MiB) fail-closed before crossing FFI. */
    size_t over = BRULION_HYBRID_MAX_PAYLOAD_BYTES + 1u;
    uint8_t *big = (uint8_t *)malloc(over);
    CHECK(big != NULL);
    memset(big, 'a', over);
    uint64_t needed = 0u;
    CHECK(brulion_hybrid_rpc_call(
        host, (const uint8_t *)"encryption.encryptNote", 22u,
        big, over, NULL, 0u, &needed, &route
    ) == BRULION_HYBRID_INVALID_ARGUMENT);
    free(big);

    /* Double-close safety & NULL safety. */
    brulion_hybrid_close(&host);
    CHECK(host == NULL);
    brulion_hybrid_close(&host);
    brulion_hybrid_close(NULL);

    /* Closed handle fails explicitly with BRULION_HYBRID_ERR_CLOSED. */
    CHECK(brulion_hybrid_is_app_locked(host, &is_locked) == BRULION_HYBRID_ERR_CLOSED);
    CHECK(brulion_hybrid_rpc_call(
        host, (const uint8_t *)"app.bootstrap", 13u,
        (const uint8_t *)"{}", 2u, NULL, 0u, &needed, &route
    ) == BRULION_HYBRID_ERR_CLOSED);

    printf("PASS: brulion_hybrid_host live dual-backend tests (%d assertions)\n", g_assertions);
    return 0;
}

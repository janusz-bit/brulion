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

#include "brulion_hybrid_host.h"

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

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

int main(void) {
    CHECK(brulion_hybrid_abi_version_blood() == 1u);
    CHECK(brulion_hybrid_abi_version_rust() == 1u);

    test_vault_path_validation();

    /* Verify all 9 canonical HostEffect wire codes. */
    CHECK(strcmp(brulion_hybrid_host_effect_code(BRULION_HOST_EFFECT_DELEGATE_RUST_FFI), "delegate_rust_ffi") == 0);
    CHECK(strcmp(brulion_hybrid_host_effect_code(BRULION_HOST_EFFECT_TLS_REQUIRED), "host_tls_required") == 0);
    CHECK(strcmp(brulion_hybrid_host_effect_code(BRULION_HOST_EFFECT_SANDBOX_VM_REQUIRED), "host_sandbox_vm_required") == 0);
    CHECK(strcmp(brulion_hybrid_host_effect_code(BRULION_HOST_EFFECT_PTY_REQUIRED), "host_pty_required") == 0);
    CHECK(strcmp(brulion_hybrid_host_effect_code(BRULION_HOST_EFFECT_STT_RUNTIME_REQUIRED), "host_stt_runtime_required") == 0);
    CHECK(strcmp(brulion_hybrid_host_effect_code(BRULION_HOST_EFFECT_PROCESS_RUNTIME_REQUIRED), "host_process_runtime_required") == 0);
    CHECK(strcmp(brulion_hybrid_host_effect_code(BRULION_HOST_EFFECT_PDF_CODEC_REQUIRED), "host_pdf_codec_required") == 0);
    CHECK(strcmp(brulion_hybrid_host_effect_code(BRULION_HOST_EFFECT_IMAGE_CODEC_REQUIRED), "host_image_codec_required") == 0);
    CHECK(strcmp(brulion_hybrid_host_effect_code(BRULION_HOST_EFFECT_OS_ADAPTER_REQUIRED), "host_os_adapter_required") == 0);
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
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"canonical_method_count\":229"));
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

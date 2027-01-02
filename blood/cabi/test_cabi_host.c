/*
 * Live C11 host test suite exercising BOTH:
 *   1. Blood's raw native C11 ABI (`brulion_blood_ffi.h`: `libbrulion_blood.so` & `.a`), and
 *   2. The full `contracts/brulion_ffi.h` compatibility adapter (`compat_brulion_ffi.c`).
 *
 * Compiled with `-std=c11 -Wall -Wextra -Werror` and executed live against both
 * `cdylib` (`libbrulion_blood.so`) and `staticlib` (`libbrulion_blood.a`).
 */

#define _XOPEN_SOURCE 700

#include "brulion_blood_ffi.h"
#include "brulion_ffi.h"

#include <ftw.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

enum {
    RAW_OK = 0u,
    RAW_INVALID_ARGUMENT = 1u,
    RAW_INVALID_UTF8 = 2u,
    RAW_RPC_ERROR = 3u,
    RAW_INTERNAL_ERROR = 4u,
    RAW_PANIC = 5u,
    RAW_BUFFER_TOO_SMALL = 6u,
    RAW_BUSY = 7u,
    RAW_UNSUPPORTED_PLATFORM = 8u
};

static _Atomic int g_assertions = 0;

#define CHECK(cond)                                                                      \
    do {                                                                                 \
        atomic_fetch_add(&g_assertions, 1);                                              \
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

static int remove_cb(const char *fpath, const struct stat *sb, int typeflag, struct FTW *ftwbuf) {
    (void)sb;
    (void)typeflag;
    (void)ftwbuf;
    return remove(fpath);
}

static void rm_rf(const char *path) {
    (void)nftw(path, remove_cb, 32, FTW_DEPTH | FTW_PHYS);
}

/* Helper: two-phase raw Blood RPC call testing 0-len, needed-1 sentinel, and exact sizing. */
static uint32_t raw_rpc_two_phase(
    uint64_t handle,
    const char *method,
    const char *params,
    char **out_str,
    size_t *out_len
) {
    const uint8_t *m_ptr = (const uint8_t *)method;
    size_t m_len = strlen(method);
    const uint8_t *p_ptr = (params != NULL) ? (const uint8_t *)params : NULL;
    size_t p_len = (params != NULL) ? strlen(params) : 0u;

    uint64_t needed = 0u;
    uint32_t st0 = brulion_blood_session_rpc_call(
        handle, m_ptr, m_len, p_ptr, p_len, NULL, 0u, &needed
    );
    CHECK(blood_last_trap_code() == 0);
    if (st0 != RAW_BUFFER_TOO_SMALL) {
        *out_str = NULL;
        *out_len = 0u;
        return st0;
    }
    CHECK(needed > 0u);

    /* Probe needed - 1 with sentinel fill 0xAA: MUST write 0 bytes and return BUFFER_TOO_SMALL. */
    size_t short_len = (size_t)(needed - 1u);
    if (short_len > 0u) {
        uint8_t *short_buf = (uint8_t *)malloc(short_len);
        CHECK(short_buf != NULL);
        memset(short_buf, 0xAA, short_len);
        uint64_t needed_short = 0u;
        uint32_t st_s = brulion_blood_session_rpc_call(
            handle, m_ptr, m_len, p_ptr, p_len, short_buf, short_len, &needed_short
        );
        CHECK(blood_last_trap_code() == 0);
        CHECK(st_s == RAW_BUFFER_TOO_SMALL);
        CHECK(needed_short == needed);
        CHECK(buf_all_byte(short_buf, short_len, 0xAAu));
        free(short_buf);
    }

    size_t exact_len = (size_t)needed;
    uint8_t *buf = (uint8_t *)malloc(exact_len + 1u);
    CHECK(buf != NULL);
    uint64_t needed2 = 0u;
    uint32_t st1 = brulion_blood_session_rpc_call(
        handle, m_ptr, m_len, p_ptr, p_len, buf, exact_len, &needed2
    );
    CHECK(blood_last_trap_code() == 0);
    CHECK(needed2 == needed);
    buf[exact_len] = '\0';
    *out_str = (char *)buf;
    *out_len = exact_len;
    return st1;
}

static uint32_t raw_poll_two_phase(uint64_t handle, char **out_str, size_t *out_len) {
    uint64_t needed = 0u;
    uint32_t st0 = brulion_blood_session_poll_events(handle, NULL, 0u, &needed);
    CHECK(blood_last_trap_code() == 0);
    CHECK(st0 == RAW_BUFFER_TOO_SMALL);
    CHECK(needed >= 2u);

    size_t short_len = (size_t)(needed - 1u);
    uint8_t *short_buf = (uint8_t *)malloc(short_len);
    CHECK(short_buf != NULL);
    memset(short_buf, 0x55, short_len);
    uint64_t needed_short = 0u;
    uint32_t st_s = brulion_blood_session_poll_events(handle, short_buf, short_len, &needed_short);
    CHECK(blood_last_trap_code() == 0);
    CHECK(st_s == RAW_BUFFER_TOO_SMALL);
    CHECK(needed_short == needed);
    CHECK(buf_all_byte(short_buf, short_len, 0x55u));
    free(short_buf);

    size_t exact_len = (size_t)needed;
    uint8_t *buf = (uint8_t *)malloc(exact_len + 1u);
    CHECK(buf != NULL);
    uint64_t needed2 = 0u;
    uint32_t st1 = brulion_blood_session_poll_events(handle, buf, exact_len, &needed2);
    CHECK(blood_last_trap_code() == 0);
    CHECK(st1 == RAW_OK);
    CHECK(needed2 == needed);
    buf[exact_len] = '\0';
    *out_str = (char *)buf;
    *out_len = exact_len;
    return st1;
}

static int is_canonical_semver(const uint8_t *s, size_t n) {
    if (n < 5u) return 0;
    size_t i = 0u;
    for (int part = 0; part < 3; part++) {
        size_t start = i;
        while (i < n && s[i] >= '0' && s[i] <= '9') {
            i++;
        }
        if (i == start) return 0;
        if (part < 2) {
            if (i >= n || s[i] != '.') return 0;
            i++;
        }
    }
    return i == n;
}

static void test_raw_blood_cabi(void) {
    printf("  [1/4] Testing raw Blood C11 ABI (brulion_blood_ffi.h)...\n");

    CHECK(brulion_blood_abi_version() == 1u);
    CHECK(blood_last_trap_code() == 0);

    /* Version two-phase sizing */
    uint64_t v_need = 0u;
    CHECK(brulion_blood_version(NULL, 0u, &v_need) == RAW_BUFFER_TOO_SMALL);
    CHECK(v_need >= 5u && v_need <= 64u);
    uint8_t *v_short = (uint8_t *)malloc((size_t)(v_need - 1u));
    CHECK(v_short != NULL);
    memset(v_short, 0xCC, (size_t)(v_need - 1u));
    uint64_t v_need_s = 0u;
    CHECK(brulion_blood_version(v_short, (size_t)(v_need - 1u), &v_need_s) == RAW_BUFFER_TOO_SMALL);
    CHECK(v_need_s == v_need);
    CHECK(buf_all_byte(v_short, (size_t)(v_need - 1u), 0xCCu));
    free(v_short);
    uint8_t v_buf[64];
    uint64_t v_need2 = 0u;
    CHECK(brulion_blood_version(v_buf, (size_t)v_need, &v_need2) == RAW_OK);
    CHECK(v_need2 == v_need);
    CHECK(is_canonical_semver(v_buf, (size_t)v_need));
    CHECK(!(v_need == 6u && memcmp(v_buf, "0.55.0", 6u) == 0));

    /* Design tokens JSON two-phase sizing */
    uint64_t tok_need = 0u;
    CHECK(brulion_blood_design_tokens_json(NULL, 0u, &tok_need) == RAW_BUFFER_TOO_SMALL);
    CHECK(tok_need > 20000u);
    uint8_t *tok_buf = (uint8_t *)malloc((size_t)tok_need);
    CHECK(tok_buf != NULL);
    uint64_t tok_need2 = 0u;
    CHECK(brulion_blood_design_tokens_json(tok_buf, (size_t)tok_need, &tok_need2) == RAW_OK);
    CHECK(tok_need2 == tok_need);
    CHECK(bytes_contains(tok_buf, (size_t)tok_need, "\"nocny2\""));
    CHECK(bytes_contains(tok_buf, (size_t)tok_need, "\"papier2\""));
    CHECK(bytes_contains(tok_buf, (size_t)tok_need, "\"#ff7a66\""));
    free(tok_buf);

    /* Invalid platform rejected */
    uint64_t bad_h = 123u;
    CHECK(brulion_blood_session_new_memory(6u, &bad_h) == RAW_INVALID_ARGUMENT);
    CHECK(bad_h == 0u);
    CHECK(brulion_blood_session_new_disk(NULL, 0u, NULL, 0u, 99u, &bad_h) == RAW_INVALID_ARGUMENT);
    CHECK(bad_h == 0u);

    /* Two isolated memory sessions */
    uint64_t h1 = 0u;
    uint64_t h2 = 0u;
    CHECK(brulion_blood_session_new_memory(BRULION_PLATFORM_LINUX, &h1) == RAW_OK);
    CHECK(brulion_blood_session_new_memory(BRULION_PLATFORM_MACOS, &h2) == RAW_OK);
    CHECK(h1 != 0u && h2 != 0u && h1 != h2);

    uint64_t rev = 99u;
    CHECK(brulion_blood_session_persistence_rev(h1, &rev) == RAW_OK);
    CHECK(rev == 0u);

    /* Full RPC workflow on memory session via two-phase sizing */
    char *resp = NULL;
    size_t rlen = 0u;

    CHECK(raw_rpc_two_phase(h1, "vault.create", "{\"path\":\"/raw-mem\"}", &resp, &rlen) == RAW_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "/raw-mem"));
    free(resp);

    CHECK(raw_rpc_two_phase(
              h1,
              "page.create",
              "{\"path\":\"Plan.md\",\"content\":\"# Plan\\nZażółć gęślą jaźń\\n- [ ] Kupić kawę 📅 2026-12-26\\n\"}",
              &resp,
              &rlen)
          == RAW_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "Plan.md"));
    free(resp);

    CHECK(raw_rpc_two_phase(h1, "page.read", "{\"pageId\":\"Plan.md\"}", &resp, &rlen) == RAW_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "Kupić kawę"));
    free(resp);

    CHECK(raw_rpc_two_phase(h1, "search.query", "{\"query\":\"kawe\"}", &resp, &rlen) == RAW_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "Plan.md"));
    free(resp);

    CHECK(raw_rpc_two_phase(h1, "tasks.list", "{\"includeDone\":true}", &resp, &rlen) == RAW_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "Kupić kawę"));
    free(resp);

    /* Calc evaluation via canonical format.convert (eval_calc) */
    CHECK(raw_rpc_two_phase(
              h1, "format.convert", "{\"mode\":\"eval_calc\",\"text\":\"a = 21\\na * 2\"}", &resp, &rlen)
          == RAW_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "42"));
    free(resp);

    /* QR encode, Vim feed, Backups create */
    CHECK(raw_rpc_two_phase(h1, "qr.encode", "{\"data\":\"Brulion C11 ABI\"}", &resp, &rlen) == RAW_OK);
    CHECK(rlen > 10u);
    free(resp);

    CHECK(raw_rpc_two_phase(
              h1, "vim.feed", "{\"text\":\"Linia 1\\nLinia 2\",\"keys\":\"jdd\"}", &resp, &rlen)
          == RAW_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "Linia 1"));
    free(resp);

    CHECK(raw_rpc_two_phase(h1, "backups.create", "{}", &resp, &rlen) == RAW_OK);
    CHECK(rlen > 2u);
    free(resp);

    /* Persistence rev bumped on vault.create, page.create, vim.feed, backups.create (= 4) */
    CHECK(brulion_blood_session_persistence_rev(h1, &rev) == RAW_OK);
    CHECK(rev == 4u);

    /* Isolation: h2 cannot open /raw-mem */
    CHECK(raw_rpc_two_phase(h2, "vault.open", "{\"path\":\"/raw-mem\"}", &resp, &rlen) == RAW_RPC_ERROR);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "vault_not_found"));
    free(resp);

    /* Lossless two-phase poll_events on h1 */
    char *ev_json = NULL;
    size_t ev_len = 0u;
    CHECK(raw_poll_two_phase(h1, &ev_json, &ev_len) == RAW_OK);
    CHECK(bytes_contains((const uint8_t *)ev_json, ev_len, "VaultOpened"));
    CHECK(bytes_contains((const uint8_t *)ev_json, ev_len, "PageCreated"));
    free(ev_json);

    /* Next poll is empty array */
    CHECK(raw_poll_two_phase(h1, &ev_json, &ev_len) == RAW_OK);
    CHECK(ev_len == 2u && memcmp(ev_json, "[]", 2u) == 0);
    free(ev_json);

    /* Fail-closed encryption.status & lock.status */
    CHECK(raw_rpc_two_phase(h1, "encryption.status", "{}", &resp, &rlen) == RAW_RPC_ERROR);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "delegate_rust_ffi"));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "contracts/brulion_ffi.h"));
    free(resp);

    CHECK(raw_rpc_two_phase(h1, "lock.status", "", &resp, &rlen) == RAW_RPC_ERROR);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "delegate_rust_ffi"));
    free(resp);

    /* Unknown method fails honestly with method_not_found */
    CHECK(raw_rpc_two_phase(h1, "calc.evaluate", "{}", &resp, &rlen) == RAW_RPC_ERROR);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "method_not_found"));
    free(resp);

    /* Invalid UTF-8 rejected */
    const uint8_t bad_utf8[3] = { 0xFFu, 0xFEu, 0x80u };
    uint64_t need_err = 99u;
    CHECK(brulion_blood_session_rpc_call(
              h1, bad_utf8, sizeof(bad_utf8), (const uint8_t *)"{}", 2u, NULL, 0u, &need_err)
          == RAW_INVALID_UTF8);
    CHECK(brulion_blood_session_rpc_call(
              h1, (const uint8_t *)"app.bootstrap", 13u, bad_utf8, sizeof(bad_utf8), NULL, 0u, &need_err)
          == RAW_INVALID_UTF8);
    CHECK(brulion_blood_session_rpc_call(
              h1, (const uint8_t *)"", 0u, NULL, 0u, NULL, 0u, &need_err)
          == RAW_INVALID_ARGUMENT);

    /* Double-free & stale handle UAF immunity */
    CHECK(brulion_blood_session_free(h1) == RAW_OK);
    CHECK(brulion_blood_session_free(h1) == RAW_INVALID_ARGUMENT);
    CHECK(brulion_blood_session_free(0u) == RAW_INVALID_ARGUMENT);
    CHECK(brulion_blood_session_free(0xDEADBEEFu) == RAW_INVALID_ARGUMENT);
    CHECK(brulion_blood_session_rpc_call(
              h1, (const uint8_t *)"app.bootstrap", 13u, NULL, 0u, NULL, 0u, &need_err)
          == RAW_INVALID_ARGUMENT);
    CHECK(brulion_blood_session_poll_events(h1, NULL, 0u, &need_err) == RAW_INVALID_ARGUMENT);
    CHECK(brulion_blood_session_persistence_rev(h1, &rev) == RAW_INVALID_ARGUMENT);
    CHECK(blood_last_trap_code() == 0);
    CHECK(brulion_blood_session_free(h2) == RAW_OK);
}

typedef struct CallbackCapture {
    int count;
    bool saw_page_created;
    bool saw_page_updated;
    bool all_objects_valid;
} CallbackCapture;

static void on_host_event(void *user_data, const uint8_t *event_json_ptr, size_t event_json_len) {
    CallbackCapture *cap = (CallbackCapture *)user_data;
    cap->count++;
    if (event_json_ptr == NULL || event_json_len < 2u || event_json_ptr[0] != '{'
        || event_json_ptr[event_json_len - 1u] != '}') {
        cap->all_objects_valid = false;
    }
    if (bytes_contains(event_json_ptr, event_json_len, "PageCreated")) {
        cap->saw_page_created = true;
    }
    if (bytes_contains(event_json_ptr, event_json_len, "PageUpdated")) {
        cap->saw_page_updated = true;
    }
}

static BrulionStatus compat_rpc(
    BrulionSession *s,
    const char *method,
    const char *params,
    BrulionBytes *out
) {
    return brulion_session_rpc_call(
        s,
        (const uint8_t *)method,
        strlen(method),
        (params != NULL) ? (const uint8_t *)params : NULL,
        (params != NULL) ? strlen(params) : 0u,
        out
    );
}

static void test_compat_brulion_ffi_memory(void) {
    printf("  [2/4] Testing contracts/brulion_ffi.h compat API (memory + push callbacks + guards)...\n");

    CHECK(brulion_ffi_abi_version() == BRULION_FFI_ABI_VERSION);

    /* NULL checks & safe empty frees */
    BrulionBytes empty = { NULL, 0u, 0u };
    brulion_bytes_free(empty);
    brulion_session_free(NULL);
    CHECK(brulion_ffi_version(NULL) == BRULION_STATUS_INVALID_ARGUMENT);
    CHECK(brulion_design_tokens_json(NULL) == BRULION_STATUS_INVALID_ARGUMENT);
    CHECK(brulion_session_new_memory(BRULION_PLATFORM_LINUX, NULL) == BRULION_STATUS_INVALID_ARGUMENT);
    CHECK(brulion_session_new(NULL, 0u, NULL, 0u, BRULION_PLATFORM_LINUX, NULL)
          == BRULION_STATUS_INVALID_ARGUMENT);

    BrulionSession *bad_sess = NULL;
    CHECK(brulion_session_new(NULL, 5u, NULL, 0u, BRULION_PLATFORM_LINUX, &bad_sess)
          == BRULION_STATUS_INVALID_ARGUMENT);
    CHECK(bad_sess == NULL);
    CHECK(brulion_session_new(NULL, 0u, NULL, 3u, BRULION_PLATFORM_LINUX, &bad_sess)
          == BRULION_STATUS_INVALID_ARGUMENT);
    CHECK(brulion_session_new_memory(99u, &bad_sess) == BRULION_STATUS_INVALID_ARGUMENT);

    /* Version & design tokens */
    uint64_t raw_ver_need = 0u;
    CHECK(brulion_blood_version(NULL, 0u, &raw_ver_need) == RAW_BUFFER_TOO_SMALL);
    CHECK(raw_ver_need >= 5u && raw_ver_need <= 64u);
    uint8_t raw_ver_buf[64];
    uint64_t raw_ver_need2 = 0u;
    CHECK(brulion_blood_version(raw_ver_buf, (size_t)raw_ver_need, &raw_ver_need2) == RAW_OK);
    CHECK(raw_ver_need2 == raw_ver_need);

    BrulionBytes ver = { NULL, 0u, 0u };
    CHECK(brulion_ffi_version(&ver) == BRULION_STATUS_OK);
    CHECK(ver.len == (size_t)raw_ver_need && memcmp(ver.ptr, raw_ver_buf, ver.len) == 0);
    CHECK(is_canonical_semver(ver.ptr, ver.len));
    brulion_bytes_free(ver);

    BrulionBytes toks = { NULL, 0u, 0u };
    CHECK(brulion_design_tokens_json(&toks) == BRULION_STATUS_OK);
    CHECK(toks.len > 20000u);
    CHECK(bytes_contains(toks.ptr, toks.len, "\"defaultDarkSurface\": \"nocny2\""));
    CHECK(bytes_contains(toks.ptr, toks.len, "\"defaultLightSurface\": \"papier2\""));
    brulion_bytes_free(toks);

    /* Open memory session */
    BrulionSession *sess = NULL;
    CHECK(brulion_session_new_memory(BRULION_PLATFORM_ANDROID, &sess) == BRULION_STATUS_OK);
    CHECK(sess != NULL);

    /* NULL & invalid arg checks on live session */
    BrulionBytes out = { NULL, 0u, 0u };
    CHECK(brulion_session_rpc_call(NULL, (const uint8_t *)"app.bootstrap", 13u, NULL, 0u, &out)
          == BRULION_STATUS_INVALID_ARGUMENT);
    CHECK(brulion_session_rpc_call(sess, NULL, 0u, NULL, 0u, &out) == BRULION_STATUS_INVALID_ARGUMENT);
    CHECK(brulion_session_rpc_call(sess, (const uint8_t *)"", 0u, NULL, 0u, &out)
          == BRULION_STATUS_INVALID_ARGUMENT);
    CHECK(brulion_session_rpc_call(sess, (const uint8_t *)"app.bootstrap", 13u, NULL, 5u, &out)
          == BRULION_STATUS_INVALID_ARGUMENT);
    CHECK(brulion_session_rpc_call(sess, (const uint8_t *)"app.bootstrap", 13u, NULL, 0u, NULL)
          == BRULION_STATUS_INVALID_ARGUMENT);
    CHECK(brulion_session_poll_events(NULL, &out) == BRULION_STATUS_INVALID_ARGUMENT);
    CHECK(brulion_session_poll_events(sess, NULL) == BRULION_STATUS_INVALID_ARGUMENT);
    CHECK(brulion_session_set_event_callback(NULL, on_host_event, NULL)
          == BRULION_STATUS_INVALID_ARGUMENT);

    /* Invalid UTF-8 via compat API */
    const uint8_t bad_utf8[2] = { 0xC3u, 0x28u };
    CHECK(brulion_session_rpc_call(sess, bad_utf8, sizeof(bad_utf8), NULL, 0u, &out)
          == BRULION_STATUS_INVALID_UTF8);
    brulion_bytes_free(out);
    CHECK(brulion_session_rpc_call(
              sess, (const uint8_t *)"app.bootstrap", 13u, bad_utf8, sizeof(bad_utf8), &out)
          == BRULION_STATUS_INVALID_UTF8);
    brulion_bytes_free(out);

    /* Vault create + page create + poll events BEFORE callback */
    CHECK(compat_rpc(sess, "vault.create", "{\"path\":\"/compat-mem\"}", &out) == BRULION_STATUS_OK);
    CHECK(bytes_contains(out.ptr, out.len, "/compat-mem"));
    brulion_bytes_free(out);

    CHECK(compat_rpc(
              sess,
              "page.create",
              "{\"path\":\"Zadania.md\",\"content\":\"# Zadania\\n- [ ] Napisać testy C11 📅 2026-12-27\\n\"}",
              &out)
          == BRULION_STATUS_OK);
    brulion_bytes_free(out);

    CHECK(compat_rpc(sess, "page.read", "{\"pageId\":\"Zadania.md\"}", &out) == BRULION_STATUS_OK);
    CHECK(bytes_contains(out.ptr, out.len, "Napisać testy C11"));
    brulion_bytes_free(out);

    CHECK(compat_rpc(sess, "search.query", "{\"query\":\"testy\"}", &out) == BRULION_STATUS_OK);
    CHECK(bytes_contains(out.ptr, out.len, "Zadania.md"));
    brulion_bytes_free(out);

    CHECK(compat_rpc(sess, "tasks.list", "{\"includeDone\":true}", &out) == BRULION_STATUS_OK);
    CHECK(bytes_contains(out.ptr, out.len, "Napisać testy C11"));
    brulion_bytes_free(out);

    CHECK(compat_rpc(
              sess,
              "format.convert",
              "{\"mode\":\"eval_calc\",\"text\":\"x = 6\\ny = 7\\nx * y\"}",
              &out)
          == BRULION_STATUS_OK);
    CHECK(bytes_contains(out.ptr, out.len, "42"));
    brulion_bytes_free(out);

    CHECK(compat_rpc(sess, "qr.encode", "{\"data\":\"brulion://note/Zadania\"}", &out)
          == BRULION_STATUS_OK);
    CHECK(out.len > 10u);
    brulion_bytes_free(out);

    CHECK(compat_rpc(sess, "vim.feed", "{\"text\":\"Hello\\nWorld\",\"keys\":\"dd\"}", &out)
          == BRULION_STATUS_OK);
    CHECK(bytes_contains(out.ptr, out.len, "World"));
    brulion_bytes_free(out);

    CHECK(compat_rpc(sess, "backups.create", NULL, &out) == BRULION_STATUS_OK);
    brulion_bytes_free(out);

    /* Poll buffered events before installing callback */
    BrulionBytes polled = { NULL, 0u, 0u };
    CHECK(brulion_session_poll_events(sess, &polled) == BRULION_STATUS_OK);
    CHECK(bytes_contains(polled.ptr, polled.len, "VaultOpened"));
    CHECK(bytes_contains(polled.ptr, polled.len, "PageCreated"));
    brulion_bytes_free(polled);

    /* Install push callback and verify individual HostEvent object delivery */
    CallbackCapture cap = { 0, false, false, true };
    CHECK(brulion_session_set_event_callback(sess, on_host_event, &cap) == BRULION_STATUS_OK);

    CHECK(compat_rpc(
              sess,
              "page.create",
              "{\"path\":\"Push.md\",\"content\":\"# Push\\nFirst\\n\"}",
              &out)
          == BRULION_STATUS_OK);
    brulion_bytes_free(out);

    CHECK(compat_rpc(
              sess,
              "page.write",
              "{\"pageId\":\"Push.md\",\"content\":\"# Push\\nUpdated\\n\"}",
              &out)
          == BRULION_STATUS_OK);
    brulion_bytes_free(out);

    CHECK(cap.count == 2);
    CHECK(cap.all_objects_valid);
    CHECK(cap.saw_page_created);
    CHECK(cap.saw_page_updated);

    /* Poll buffer must be empty because push callback consumed events */
    CHECK(brulion_session_poll_events(sess, &polled) == BRULION_STATUS_OK);
    CHECK(polled.len == 2u && memcmp(polled.ptr, "[]", 2u) == 0);
    brulion_bytes_free(polled);

    /* Clear callback: subsequent events return to poll queue */
    CHECK(brulion_session_set_event_callback(sess, NULL, NULL) == BRULION_STATUS_OK);
    CHECK(compat_rpc(
              sess,
              "page.write",
              "{\"pageId\":\"Push.md\",\"content\":\"# Push\\nQueued\\n\"}",
              &out)
          == BRULION_STATUS_OK);
    brulion_bytes_free(out);
    CHECK(cap.count == 2); /* unchanged */

    CHECK(brulion_session_poll_events(sess, &polled) == BRULION_STATUS_OK);
    CHECK(bytes_contains(polled.ptr, polled.len, "PageUpdated"));
    brulion_bytes_free(polled);

    /* Fail-closed crypto TCB via compat API */
    CHECK(compat_rpc(sess, "encryption.status", "{}", &out) == BRULION_STATUS_RPC_ERROR);
    CHECK(bytes_contains(out.ptr, out.len, "delegate_rust_ffi"));
    brulion_bytes_free(out);

    CHECK(compat_rpc(sess, "lock.status", NULL, &out) == BRULION_STATUS_RPC_ERROR);
    CHECK(bytes_contains(out.ptr, out.len, "delegate_rust_ffi"));
    brulion_bytes_free(out);

    brulion_session_free(sess);
}

static void test_disk_session_persistence(void) {
    printf("  [3/4] Testing real disk-backed sessions across restart (TempDir)...\n");

    char tmpl[] = "/tmp/brulion-cabi-host-XXXXXX";
    char *tmpdir = mkdtemp(tmpl);
    CHECK(tmpdir != NULL);

    char vault_path[512];
    int n = snprintf(vault_path, sizeof(vault_path), "%s/vault", tmpdir);
    CHECK(n > 0 && (size_t)n < sizeof(vault_path));

    char params[768];
    n = snprintf(params, sizeof(params), "{\"path\":\"%s\"}", vault_path);
    CHECK(n > 0 && (size_t)n < sizeof(params));

    /* Session 1 (compat API): create real vault on disk, write note & backup, then close */
    BrulionSession *s1 = NULL;
    CHECK(brulion_session_new(
              (const uint8_t *)tmpdir,
              strlen(tmpdir),
              (const uint8_t *)tmpdir,
              strlen(tmpdir),
              BRULION_PLATFORM_LINUX,
              &s1)
          == BRULION_STATUS_OK);
    CHECK(s1 != NULL);

    BrulionBytes out = { NULL, 0u, 0u };
    CHECK(compat_rpc(s1, "vault.create", params, &out) == BRULION_STATUS_OK);
    brulion_bytes_free(out);

    CHECK(compat_rpc(
              s1,
              "page.create",
              "{\"path\":\"Persisted.md\",\"content\":\"# Persisted\\nSurvived session restart!\\n- [ ] Verify disk\\n\"}",
              &out)
          == BRULION_STATUS_OK);
    brulion_bytes_free(out);

    CHECK(compat_rpc(s1, "backups.create", "{}", &out) == BRULION_STATUS_OK);
    brulion_bytes_free(out);

    CHECK(compat_rpc(s1, "vault.close", "{}", &out) == BRULION_STATUS_OK);
    brulion_bytes_free(out);
    brulion_session_free(s1);

    /* Session 2 (raw Blood C-ABI disk session): reopen real vault from disk & read note back! */
    uint64_t hd = 0u;
    CHECK(brulion_blood_session_new_disk(
              (const uint8_t *)tmpdir,
              strlen(tmpdir),
              (const uint8_t *)tmpdir,
              strlen(tmpdir),
              BRULION_PLATFORM_LINUX,
              &hd)
          == RAW_OK);
    CHECK(hd != 0u);

    char *resp = NULL;
    size_t rlen = 0u;
    CHECK(raw_rpc_two_phase(hd, "vault.open", params, &resp, &rlen) == RAW_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, vault_path));
    free(resp);

    CHECK(raw_rpc_two_phase(hd, "page.read", "{\"pageId\":\"Persisted.md\"}", &resp, &rlen) == RAW_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "Survived session restart!"));
    free(resp);

    CHECK(raw_rpc_two_phase(hd, "tasks.list", "{\"includeDone\":true}", &resp, &rlen) == RAW_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "Verify disk"));
    free(resp);

    CHECK(brulion_blood_session_free(hd) == RAW_OK);
    CHECK(brulion_blood_session_free(hd) == RAW_INVALID_ARGUMENT);

    rm_rf(tmpdir);
}

typedef struct ThreadWorkerArg {
    BrulionSession *session;
    int worker_id;
    int iters;
} ThreadWorkerArg;

static void *concurrent_rpc_worker(void *arg) {
    ThreadWorkerArg *w = (ThreadWorkerArg *)arg;
    CHECK(blood_thread_enter() == 0);
    for (int i = 0; i < w->iters; i++) {
        char params[160];
        snprintf(
            params,
            sizeof(params),
            "{\"path\":\"Thread_%d_%d.md\",\"content\":\"# T%d-%d\\nConcurrent write ok\\n\"}",
            w->worker_id,
            i,
            w->worker_id,
            i
        );
        BrulionBytes out = { NULL, 0u, 0u };
        CHECK(compat_rpc(w->session, "page.create", params, &out) == BRULION_STATUS_OK);
        brulion_bytes_free(out);
    }
    blood_thread_leave();
    return NULL;
}

static void test_large_buffers_and_multithread(void) {
    printf("  [4/4] Testing >4KB RPC retry, >1KB poll_events retry, and multi-threaded session safety...\n");

    BrulionSession *sess = NULL;
    CHECK(brulion_session_new_memory(BRULION_PLATFORM_LINUX, &sess) == BRULION_STATUS_OK);
    CHECK(sess != NULL);

    BrulionBytes out = { NULL, 0u, 0u };
    CHECK(compat_rpc(sess, "vault.create", "{\"path\":\"/large-mt\"}", &out) == BRULION_STATUS_OK);
    brulion_bytes_free(out);

    /* Create a >6KB page so compat_brulion_ffi.c exercises its heap-allocated retry path (>4096B). */
    size_t body_len = 6144u;
    size_t json_cap = body_len + 128u;
    char *big_params = (char *)malloc(json_cap);
    CHECK(big_params != NULL);
    int head = snprintf(big_params, json_cap, "{\"path\":\"Large.md\",\"content\":\"# Large\\n");
    CHECK(head > 0);
    for (size_t i = 0u; i < body_len; i++) {
        big_params[(size_t)head + i] = (char)('A' + (i % 26u));
    }
    memcpy(big_params + (size_t)head + body_len, "\"}", 3u);

    CHECK(compat_rpc(sess, "page.create", big_params, &out) == BRULION_STATUS_OK);
    CHECK(out.len > 6000u);
    brulion_bytes_free(out);
    free(big_params);

    CHECK(compat_rpc(sess, "page.read", "{\"pageId\":\"Large.md\"}", &out) == BRULION_STATUS_OK);
    CHECK(out.len > 6000u);
    CHECK(bytes_contains(out.ptr, out.len, "ABCDEFGHIJKLMNOPQRSTUVWXYZ"));
    brulion_bytes_free(out);

    /* Spawn 2 threads each creating 10 pages concurrently (20+ queued events > 1024B). */
    pthread_t t1, t2;
    ThreadWorkerArg a1 = { sess, 1, 10 };
    ThreadWorkerArg a2 = { sess, 2, 10 };
    CHECK(pthread_create(&t1, NULL, concurrent_rpc_worker, &a1) == 0);
    CHECK(pthread_create(&t2, NULL, concurrent_rpc_worker, &a2) == 0);
    CHECK(pthread_join(t1, NULL) == 0);
    CHECK(pthread_join(t2, NULL) == 0);

    /* Drain >1024B event batch exercising poll_events_locked heap retry. */
    BrulionBytes events = { NULL, 0u, 0u };
    CHECK(brulion_session_poll_events(sess, &events) == BRULION_STATUS_OK);
    CHECK(events.len > 1024u);
    CHECK(bytes_contains(events.ptr, events.len, "Thread_1_9.md"));
    CHECK(bytes_contains(events.ptr, events.len, "Thread_2_9.md"));
    brulion_bytes_free(events);

    /* Confirm tree.list sees all 21 pages (Large.md + 20 concurrent pages). */
    CHECK(compat_rpc(sess, "tree.list", "{}", &out) == BRULION_STATUS_OK);
    CHECK(bytes_contains(out.ptr, out.len, "Large.md"));
    CHECK(bytes_contains(out.ptr, out.len, "Thread_1_0.md"));
    CHECK(bytes_contains(out.ptr, out.len, "Thread_2_9.md"));
    brulion_bytes_free(out);

    brulion_session_free(sess);
}

static uint32_t raw_host_two_phase(
    uint64_t handle,
    const char *command,
    const char *params,
    char **out_str,
    size_t *out_len
) {
    const uint8_t *c_ptr = (const uint8_t *)command;
    size_t c_len = strlen(command);
    const uint8_t *p_ptr = (params != NULL) ? (const uint8_t *)params : NULL;
    size_t p_len = (params != NULL) ? strlen(params) : 0u;

    uint64_t needed = 0u;
    uint32_t st0 = brulion_blood_session_host_call(
        handle, c_ptr, c_len, p_ptr, p_len, NULL, 0u, &needed
    );
    CHECK(blood_last_trap_code() == 0);
    if (st0 != RAW_BUFFER_TOO_SMALL) {
        *out_str = NULL;
        *out_len = 0u;
        return st0;
    }
    CHECK(needed > 0u);

    size_t short_len = (size_t)(needed - 1u);
    if (short_len > 0u) {
        uint8_t *short_buf = (uint8_t *)malloc(short_len);
        CHECK(short_buf != NULL);
        memset(short_buf, 0xBB, short_len);
        uint64_t needed_short = 0u;
        uint32_t st_s = brulion_blood_session_host_call(
            handle, c_ptr, c_len, p_ptr, p_len, short_buf, short_len, &needed_short
        );
        CHECK(blood_last_trap_code() == 0);
        CHECK(st_s == RAW_BUFFER_TOO_SMALL);
        CHECK(needed_short == needed);
        CHECK(buf_all_byte(short_buf, short_len, 0xBBu));
        free(short_buf);
    }

    size_t exact_len = (size_t)needed;
    uint8_t *buf = (uint8_t *)malloc(exact_len + 1u);
    CHECK(buf != NULL);
    uint64_t needed2 = 0u;
    uint32_t st1 = brulion_blood_session_host_call(
        handle, c_ptr, c_len, p_ptr, p_len, buf, exact_len, &needed2
    );
    CHECK(blood_last_trap_code() == 0);
    CHECK(needed2 == needed);
    buf[exact_len] = '\0';
    *out_str = (char *)buf;
    *out_len = exact_len;
    return st1;
}

static uint32_t raw_ui_action_two_phase(
    uint64_t handle,
    const char *action_json,
    char **out_str,
    size_t *out_len
) {
    const uint8_t *a_ptr = (const uint8_t *)action_json;
    size_t a_len = strlen(action_json);

    uint64_t needed = 0u;
    uint32_t st0 = brulion_blood_session_ui_action(handle, a_ptr, a_len, NULL, 0u, &needed);
    CHECK(blood_last_trap_code() == 0);
    if (st0 != RAW_BUFFER_TOO_SMALL) {
        *out_str = NULL;
        *out_len = 0u;
        return st0;
    }
    CHECK(needed > 0u);

    size_t short_len = (size_t)(needed - 1u);
    if (short_len > 0u) {
        uint8_t *short_buf = (uint8_t *)malloc(short_len);
        CHECK(short_buf != NULL);
        memset(short_buf, 0xCC, short_len);
        uint64_t needed_short = 0u;
        uint32_t st_s = brulion_blood_session_ui_action(
            handle, a_ptr, a_len, short_buf, short_len, &needed_short
        );
        CHECK(blood_last_trap_code() == 0);
        CHECK(st_s == RAW_BUFFER_TOO_SMALL);
        CHECK(needed_short == needed);
        CHECK(buf_all_byte(short_buf, short_len, 0xCCu));
        free(short_buf);
    }

    size_t exact_len = (size_t)needed;
    uint8_t *buf = (uint8_t *)malloc(exact_len + 1u);
    CHECK(buf != NULL);
    uint64_t needed2 = 0u;
    uint32_t st1 = brulion_blood_session_ui_action(handle, a_ptr, a_len, buf, exact_len, &needed2);
    CHECK(blood_last_trap_code() == 0);
    CHECK(needed2 == needed);
    buf[exact_len] = '\0';
    *out_str = (char *)buf;
    *out_len = exact_len;
    return st1;
}

static uint32_t raw_ui_state_two_phase(uint64_t handle, char **out_str, size_t *out_len) {
    uint64_t needed = 0u;
    uint32_t st0 = brulion_blood_session_ui_state(handle, NULL, 0u, &needed);
    CHECK(blood_last_trap_code() == 0);
    CHECK(st0 == RAW_BUFFER_TOO_SMALL);
    CHECK(needed > 2u);

    size_t exact_len = (size_t)needed;
    uint8_t *buf = (uint8_t *)malloc(exact_len + 1u);
    CHECK(buf != NULL);
    uint64_t needed2 = 0u;
    uint32_t st1 = brulion_blood_session_ui_state(handle, buf, exact_len, &needed2);
    CHECK(blood_last_trap_code() == 0);
    CHECK(st1 == RAW_OK);
    CHECK(needed2 == needed);
    buf[exact_len] = '\0';
    *out_str = (char *)buf;
    *out_len = exact_len;
    return st1;
}

static uint32_t raw_i18n_two_phase(
    const char *locale,
    const char *key,
    uint64_t count,
    uint32_t has_count,
    char **out_str,
    size_t *out_len
) {
    uint64_t needed = 0u;
    uint32_t st0 = brulion_blood_i18n_translate(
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
    CHECK(blood_last_trap_code() == 0);
    CHECK(st0 == RAW_BUFFER_TOO_SMALL);
    CHECK(needed > 0u);

    size_t short_len = (size_t)(needed - 1u);
    if (short_len > 0u) {
        uint8_t *short_buf = (uint8_t *)malloc(short_len);
        CHECK(short_buf != NULL);
        memset(short_buf, 0xDD, short_len);
        uint64_t needed_short = 0u;
        uint32_t st_s = brulion_blood_i18n_translate(
            (const uint8_t *)locale,
            strlen(locale),
            (const uint8_t *)key,
            strlen(key),
            count,
            has_count,
            short_buf,
            short_len,
            &needed_short
        );
        CHECK(blood_last_trap_code() == 0);
        CHECK(st_s == RAW_BUFFER_TOO_SMALL);
        CHECK(needed_short == needed);
        CHECK(buf_all_byte(short_buf, short_len, 0xDDu));
        free(short_buf);
    }

    size_t exact_len = (size_t)needed;
    uint8_t *buf = (uint8_t *)malloc(exact_len + 1u);
    CHECK(buf != NULL);
    uint64_t needed2 = 0u;
    uint32_t st1 = brulion_blood_i18n_translate(
        (const uint8_t *)locale,
        strlen(locale),
        (const uint8_t *)key,
        strlen(key),
        count,
        has_count,
        buf,
        exact_len,
        &needed2
    );
    CHECK(blood_last_trap_code() == 0);
    CHECK(st1 == RAW_OK);
    CHECK(needed2 == needed);
    buf[exact_len] = '\0';
    *out_str = (char *)buf;
    *out_len = exact_len;
    return st1;
}

static void test_phase_n1_n2_cabi(void) {
    printf("  [5/5] Testing Phase N1+N2 C11 ABI (host_call, ui_action, ui_state, i18n_translate)...\n");

    uint64_t h = 0u;
    CHECK(brulion_blood_session_new_memory(BRULION_PLATFORM_LINUX, &h) == RAW_OK);
    CHECK(h != 0u);

    char *resp = NULL;
    size_t rlen = 0u;

    /* Native host command CRUD */
    CHECK(raw_host_two_phase(
              h,
              "sync_save_config",
              "{\"enabled\":true,\"provider\":\"syncthing\"}",
              &resp,
              &rlen)
          == RAW_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "syncthing"));
    free(resp);

    /* Fail-closed remote TLS host command */
    CHECK(raw_host_two_phase(h, "github_sync_now", "{}", &resp, &rlen) == RAW_RPC_ERROR);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "host_tls_required"));
    free(resp);

    /* Multi-window hold isolation + Polish UTF-8 */
    CHECK(raw_ui_action_two_phase(
              h,
              "{\"action\":\"window_hold\",\"window_id\":\"main\",\"reason\":\"source\",\"dirty_path\":\"Łódź.md\"}",
              &resp,
              &rlen)
          == RAW_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "Łódź.md"));
    free(resp);

    CHECK(raw_ui_action_two_phase(
              h,
              "{\"action\":\"window_request_close\",\"window_id\":\"secondary\",\"force_discard\":false}",
              &resp,
              &rlen)
          == RAW_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "Allowed"));
    free(resp);

    CHECK(raw_ui_action_two_phase(
              h,
              "{\"action\":\"window_request_close\",\"window_id\":\"main\",\"force_discard\":false}",
              &resp,
              &rlen)
          == RAW_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "NeedsConfirmation"));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "Łódź.md"));
    free(resp);

    /* Locked reminder redaction */
    CHECK(raw_ui_action_two_phase(
              h,
              "{\"action\":\"reminders_reconcile\",\"items_json\":\"[{\\\"id\\\":\\\"r1\\\",\\\"source\\\":\\\"vault\\\",\\\"title\\\":\\\"Tajne hasło\\\",\\\"body\\\":\\\"PIN 1234\\\",\\\"due_epoch_sec\\\":100,\\\"snoozed_until_sec\\\":0,\\\"dismissed\\\":false,\\\"redacted\\\":false}]\"}",
              &resp,
              &rlen)
          == RAW_OK);
    free(resp);

    CHECK(raw_ui_action_two_phase(h, "{\"action\":\"lock_app\"}", &resp, &rlen) == RAW_OK);
    free(resp);

    CHECK(raw_ui_action_two_phase(
              h,
              "{\"action\":\"reminders_next_due\",\"now_epoch_sec\":200}",
              &resp,
              &rlen)
          == RAW_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\\\"title\\\":\\\"Locked\\\""));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\\\"redacted\\\":true"));
    CHECK(!bytes_contains((const uint8_t *)resp, rlen, "Tajne hasło"));
    CHECK(!bytes_contains((const uint8_t *)resp, rlen, "PIN 1234"));
    free(resp);

    /* UI state snapshot */
    CHECK(raw_ui_state_two_phase(h, &resp, &rlen) == RAW_OK);
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"window_hold_count\":1"));
    CHECK(bytes_contains((const uint8_t *)resp, rlen, "\"app_locked\":true"));
    free(resp);

    /* Polish CLDR pluralization via brulion_blood_i18n_translate */
    CHECK(raw_i18n_two_phase("pl", "count.tasks", 23u, 1u, &resp, &rlen) == RAW_OK);
    CHECK(strcmp(resp, "23 zadania") == 0);
    free(resp);

    CHECK(raw_i18n_two_phase("pl", "count.tasks", 5u, 1u, &resp, &rlen) == RAW_OK);
    CHECK(strcmp(resp, "5 zadań") == 0);
    free(resp);

    /* Invalid handle rejected cleanly */
    uint64_t bad_need = 0u;
    CHECK(brulion_blood_session_ui_state(0xDEADBEEFu, NULL, 0u, &bad_need) == RAW_INVALID_ARGUMENT);
    CHECK(brulion_blood_session_free(h) == RAW_OK);
}

int main(void) {
    printf("==> Running Brulion Blood C11 ABI live host test suite...\n");
    test_raw_blood_cabi();
    test_compat_brulion_ffi_memory();
    test_disk_session_persistence();
    test_large_buffers_and_multithread();
    test_phase_n1_n2_cabi();
    printf("==> OK: %d C11 host assertions passed with 0 traps!\n", atomic_load(&g_assertions));
    return 0;
}

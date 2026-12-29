/*
 * Headless C11 Live Test Harness for the Linux GTK4 Native Shell Controller
 *
 * Compiles with:
 *   clang -std=c11 -Wall -Wextra -Werror -Wpedantic \
 *     -Iblood/cabi \
 *     -Iblood/native-shells/linux-gtk4/src \
 *     blood/native-shells/linux-gtk4/src/brulion_gtk_controller.c \
 *     blood/native-shells/linux-gtk4/tests/test_gtk_controller.c \
 *     -L<dir> -lbrulion_blood -Wl,-rpath,<dir> -lm -lpthread -o test_gtk_controller
 */

#include "brulion_gtk_controller.h"

#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define CHECK(cond, msg)                                                              \
    do {                                                                              \
        if (!(cond)) {                                                                \
            fprintf(stderr, "FAIL [%s:%d]: %s\n", __FILE__, __LINE__, (msg));         \
            return 1;                                                                 \
        }                                                                             \
    } while (0)

static const char *const kExpectedDestinations[21] = {
    "journal", "calendar", "tasks", "flashcards", "habits", "gym",
    "canvas", "bases", "allPages", "tags", "graph", "search",
    "attachments", "agents", "projects", "extensions", "extension",
    "settings", "page", "pdf", "webViewer",
};

static const char *const kExpectedAuxViews[6] = {
    "StartView", "IntroView", "DrawingBoard", "ScanView", "BackupsView", "LogsView",
};

static const char *const kExpectedSettings[20] = {
    "appearance", "editor", "layout", "shortcuts", "language",
    "vault", "sync", "ai", "media", "security",
    "reminders", "backups", "system", "about", "integrations",
    "automation", "io", "publish", "extensions", "android",
};

int main(void) {
    /* 1. ABI version, crate version & Nocny 2 design tokens */
    uint32_t abi = brulion_gtk_abi_version();
    CHECK(abi == 1u, "expected brulion_blood_abi_version() == 1");

    char *version = NULL;
    CHECK(
        brulion_gtk_get_version(&version) == BRULION_BLOOD_STATUS_OK && version != NULL && strlen(version) > 0u,
        "brulion_gtk_get_version failed"
    );

    char *tokens = NULL;
    CHECK(
        brulion_gtk_get_design_tokens(&tokens) == BRULION_BLOOD_STATUS_OK
            && tokens != NULL
            && strstr(tokens, "#000000") != NULL
            && strstr(tokens, "#ff7a66") != NULL,
        "design tokens JSON missing Nocny 2 #000000 / #ff7a66"
    );
    printf("GTK4 C11 controller: abi=%u version=%s tokens_bytes=%zu\n", abi, version, strlen(tokens));
    free(version);
    free(tokens);

    /* 2. Canonical 21 DestinationKind, 6 auxiliary views, 20 SettingsSectionId registries */
    size_t dcount = 0u;
    const BrulionDestinationSpec *dspecs = brulion_gtk_destinations(&dcount);
    CHECK(dcount == 21u && dspecs != NULL, "expected exactly 21 canonical destinations");
    for (size_t i = 0u; i < 21u; ++i) {
        const BrulionDestinationSpec *found = brulion_gtk_find_destination(kExpectedDestinations[i]);
        CHECK(found != NULL, "missing canonical destination in registry");
        CHECK(strlen(brulion_gtk_destination_label(found, "en")) > 0u, "empty EN destination label");
        CHECK(strlen(brulion_gtk_destination_label(found, "pl")) > 0u, "empty PL destination label");
        CHECK(strlen(brulion_gtk_destination_label(found, "de")) > 0u, "empty DE destination label");
        CHECK(strlen(brulion_gtk_destination_a11y(found, "pl")) > 0u, "empty PL destination a11y label");
    }
    CHECK(brulion_gtk_find_destination("nonexistent_dest") == NULL, "unknown destination must return NULL");

    size_t acount = 0u;
    const BrulionAuxViewSpec *aspecs = brulion_gtk_aux_views(&acount);
    CHECK(acount == 6u && aspecs != NULL, "expected exactly 6 auxiliary views");
    for (size_t i = 0u; i < 6u; ++i) {
        const BrulionAuxViewSpec *found = brulion_gtk_find_aux_view(kExpectedAuxViews[i]);
        CHECK(found != NULL, "missing auxiliary view in registry");
        CHECK(strlen(brulion_gtk_aux_view_label(found, "pl")) > 0u, "empty PL aux view label");
    }

    size_t scount = 0u;
    const BrulionSettingsSectionSpec *sspecs = brulion_gtk_settings_sections(&scount);
    CHECK(scount == 20u && sspecs != NULL, "expected exactly 20 canonical settings sections");
    for (size_t i = 0u; i < 20u; ++i) {
        const BrulionSettingsSectionSpec *found = brulion_gtk_find_settings_section(kExpectedSettings[i]);
        CHECK(found != NULL, "missing canonical settings section in registry");
        bool expect_android_only = (strcmp(kExpectedSettings[i], "android") == 0);
        CHECK(found->android_only == expect_android_only, "android_only flag must be true strictly for 'android'");
    }

    /* 3. JSON UTF-8 escape / extract round-trip */
    char extracted[128];
    CHECK(
        brulion_gtk_json_extract_string(
            "{\"content\":\"Cze\\u015b\\u0107 \\\"\\u017c\\u00f3\\u0142\\u0107\\\" ąćęłńóśźż\"}",
            "content",
            extracted,
            sizeof(extracted)
        ),
        "json_extract_string failed"
    );
    CHECK(strstr(extracted, "Cześć") != NULL && strstr(extracted, "żółć") != NULL && strstr(extracted, "ąćęłńóśźż") != NULL,
          "json_extract_string lost Polish UTF-8");

    /* 3b. JSON depth-1 key isolation, UTF-16 surrogate pairs, UTF-8 boundary truncation & alloc */
    CHECK(
        brulion_gtk_json_extract_string(
            "{\"nested\":{\"content\":\"WRONG\"},\"content\":\"RIGHT żółć \\uD83D\\uDE00 \\\"ok\\\" \\\\ end\"}",
            "content",
            extracted,
            sizeof(extracted)
        ),
        "json_extract_string depth-1 + surrogate failed"
    );
    CHECK(
        strcmp(extracted, "RIGHT żółć \xF0\x9F\x98\x80 \"ok\" \\ end") == 0,
        "json_extract_string must extract top-level key and decode UTF-16 surrogate pairs"
    );

    /* UTF-8 boundary truncation: "żółć" is 8 bytes (4x 2-byte chars); cap 6 fits at most 2 chars (4 bytes) */
    char small_utf8[6];
    CHECK(
        brulion_gtk_json_extract_string("{\"content\":\"żółć\"}", "content", small_utf8, sizeof(small_utf8)),
        "json_extract_string bounded UTF-8 failed"
    );
    CHECK(
        strcmp(small_utf8, "żó") == 0,
        "json_extract_string must not split a multi-byte UTF-8 sequence on truncation"
    );

    /* Dynamic zero-truncation extraction > 16 KiB */
    {
        size_t body_cap = 24000u;
        char *big_src = (char *)malloc(body_cap);
        CHECK(big_src != NULL, "malloc big_src failed");
        size_t w = 0u;
        w += (size_t)snprintf(big_src + w, body_cap - w, "START_ŻÓŁĆ ");
        for (int i = 0; i < 400; ++i) {
            w += (size_t)snprintf(
                big_src + w,
                body_cap - w,
                "W%03d ąćęłńóśźż \"q\" \\ linia\n",
                i
            );
        }
        w += (size_t)snprintf(big_src + w, body_cap - w, "TAIL_ŻÓŁĆ");
        CHECK(w > 12000u, "big_src fixture must exceed 12 KB");
        char *big_esc = brulion_gtk_json_escape(big_src);
        CHECK(big_esc != NULL, "json_escape big_src failed");
        size_t jcap = strlen(big_esc) + 128u;
        char *big_json = (char *)malloc(jcap);
        CHECK(big_json != NULL, "malloc big_json failed");
        (void)snprintf(
            big_json,
            jcap,
            "{\"nested\":{\"content\":\"IGNORE\"},\"content\":\"%s\"}",
            big_esc
        );
        char *decoded = NULL;
        size_t decoded_len = 0u;
        CHECK(
            brulion_gtk_json_extract_string_alloc(big_json, "content", &decoded, &decoded_len)
                && decoded != NULL
                && decoded_len == w
                && strcmp(decoded, big_src) == 0,
            "json_extract_string_alloc must decode >12 KB Polish JSON string without truncation"
        );
        free(decoded);
        free(big_json);
        free(big_esc);
        free(big_src);
    }

    /* Nested object extraction (e.g. encryption.unlockNote -> {"ok":true,"page":{"content":"..."}}) */
    {
        char *nested = NULL;
        size_t nested_len = 0u;
        CHECK(
            brulion_gtk_json_extract_nested_string_alloc(
                "{\"ok\":true,\"page\":{\"id\":\"Sekret.mdenc\",\"content\":\"Tajna treść żółć \\\"ok\\\"\"},\"content\":\"OUTER\"}",
                "page",
                "content",
                &nested,
                &nested_len
            )
                && nested != NULL
                && strcmp(nested, "Tajna treść żółć \"ok\"") == 0
                && nested_len == strlen(nested),
            "json_extract_nested_string_alloc failed to extract page.content"
        );
        free(nested);
        CHECK(
            !brulion_gtk_json_extract_nested_string_alloc(
                "{\"page\":{\"id\":\"Sekret.mdenc\"},\"content\":\"OUTER\"}",
                "page",
                "content",
                &nested,
                &nested_len
            ) && nested == NULL,
            "json_extract_nested_string_alloc must not leak past closing brace of parent object"
        );
    }

    /* 4. Open in-memory Linux session & create vault */
    BrulionGtkController ctrl;
    brulion_gtk_controller_init(&ctrl);
    CHECK(strcmp(ctrl.active_destination, "page") == 0, "default destination must be 'page'");
    CHECK(brulion_gtk_controller_open_memory(&ctrl) == BRULION_BLOOD_STATUS_OK, "open_memory failed");
    CHECK(ctrl.session_open && ctrl.handle != 0u, "session handle must be non-zero");

    CHECK(brulion_gtk_controller_set_destination(&ctrl, "journal"), "set_destination journal failed");
    CHECK(!brulion_gtk_controller_set_destination(&ctrl, "bogus"), "set_destination bogus must fail");
    CHECK(brulion_gtk_controller_set_settings_section(&ctrl, "android"), "set_settings_section android failed");
    CHECK(brulion_gtk_controller_set_aux_view(&ctrl, "DrawingBoard"), "set_aux_view DrawingBoard failed");
    CHECK(brulion_gtk_controller_set_aux_view(&ctrl, NULL), "clear aux view failed");
    CHECK(brulion_gtk_controller_set_locale(&ctrl, "pl"), "set_locale pl failed");
    CHECK(!brulion_gtk_controller_set_locale(&ctrl, "xx"), "invalid locale must fail");

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_vault_create(&ctrl, "/notatki-gtk4", &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "\"open\":true") != NULL, "vault.create failed");
    brulion_rpc_result_free(&res);
    uint64_t rev_after_vault = ctrl.persistence_rev;

    /* 5. Create Markdown page with full Polish UTF-8 & open task, read back, list tree, search */
    const char *note_body = "# Plan GTK4\n- [ ] Sprawdzić mostek C11 i żółwia ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ\n";
    st = brulion_gtk_controller_page_create(&ctrl, "Projekty/Żółć.md", note_body, &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "Projekty/") != NULL, "page.create Polish path failed");
    brulion_rpc_result_free(&res);

    st = brulion_gtk_controller_tree_list(&ctrl, &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "Żółć.md") != NULL, "tree.list missing Polish page");
    brulion_rpc_result_free(&res);

    st = brulion_gtk_controller_page_read(&ctrl, "Projekty/Żółć.md", &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "ąćęłńóśźż") != NULL, "page.read missing Polish UTF-8");
    brulion_rpc_result_free(&res);

    st = brulion_gtk_controller_search(&ctrl, "mostek", &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "Żółć.md") != NULL, "search.query did not match Polish page");
    brulion_rpc_result_free(&res);

    /* 6. Toggle task on line index 1 and confirm persistence rev advances */
    st = brulion_gtk_controller_task_toggle(&ctrl, "Projekty/Żółć.md", 1u, &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "\"completed\":true") != NULL, "tasks.toggle did not complete task");
    brulion_rpc_result_free(&res);
    CHECK(ctrl.persistence_rev >= rev_after_vault, "persistence_rev must be monotonic");

    /* 7. Vim mode via live vim.feed / vim.reset RPCs */
    st = brulion_gtk_controller_vim_feed(&ctrl, "Cześć Łódź\nDruga linia", "j", &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "mode") != NULL, "vim.feed failed");
    brulion_rpc_result_free(&res);
    st = brulion_gtk_controller_vim_reset(&ctrl, NULL, &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL, "vim.reset failed");
    brulion_rpc_result_free(&res);

    /* 8. Hybrid TCB fail-closed check: encryption.status & lock.status MUST delegate to Rust FFI */
    CHECK(brulion_gtk_is_crypto_or_lock_rpc("encryption.status"), "encryption.status must match crypto TCB");
    CHECK(brulion_gtk_is_crypto_or_lock_rpc("encryption.encryptNote"), "encryption.encryptNote must match crypto TCB");
    CHECK(brulion_gtk_is_crypto_or_lock_rpc("lock.status"), "lock.status must match crypto TCB");
    CHECK(brulion_gtk_is_crypto_or_lock_rpc("lock.unlock"), "lock.unlock must match crypto TCB");
    CHECK(!brulion_gtk_is_crypto_or_lock_rpc("page.read"), "page.read must not match crypto TCB");
    CHECK(!brulion_gtk_is_crypto_or_lock_rpc("locks.list"), "locks.list must not match lock.* prefix");
    CHECK(!brulion_gtk_is_crypto_or_lock_rpc(NULL), "NULL must not match crypto TCB");

    BrulionRpcResult tcb_detail;
    bool tcb_ok = brulion_gtk_controller_verify_crypto_tcb(&ctrl, &tcb_detail);
    CHECK(tcb_ok && ctrl.crypto_tcb_verified, "crypto TCB fail-closed verification failed");
    CHECK(
        tcb_detail.status == BRULION_BLOOD_STATUS_RPC_ERROR
            && strcmp(brulion_gtk_classify_fail_closed(&tcb_detail), "delegate_rust_ffi") == 0,
        "encryption.status did not classify as delegate_rust_ffi"
    );
    CHECK(
        ctrl.last_host_error_code[0] == '\0' && ctrl.last_host_error_detail[0] == '\0',
        "passing verify_crypto_tcb must not leave stale delegate_rust_ffi host error"
    );
    brulion_rpc_result_free(&tcb_detail);

    /* Explicit invalid Rust FFI path must fail closed without falsely marking attached */
    if (!brulion_gtk_controller_rust_ffi_attached(&ctrl)) {
        CHECK(
            brulion_gtk_controller_attach_rust_ffi(&ctrl, "/nonexistent/libbrulion_platform_ffi.so")
                != BRULION_BLOOD_STATUS_OK,
            "invalid Rust FFI library path must fail closed"
        );
        CHECK(!brulion_gtk_controller_rust_ffi_attached(&ctrl), "failed attach must not mark attached");
        brulion_gtk_controller_clear_host_error(&ctrl);
    }

    /* 9. Host calls: honest fail-closed TLS & runtime errors */
    st = brulion_gtk_controller_host_call(&ctrl, "github_sync_now", "{}", &res);
    CHECK(
        st == BRULION_BLOOD_STATUS_RPC_ERROR
            && res.json != NULL
            && strcmp(brulion_gtk_classify_fail_closed(&res), "host_tls_required") == 0,
        "host_call github_sync_now must fail closed with host_tls_required"
    );
    CHECK(strcmp(ctrl.last_host_error_code, "host_tls_required") == 0, "controller did not record last_host_error_code");
    brulion_rpc_result_free(&res);

    /* Passing TCB verification must preserve an active real runtime host error. */
    tcb_ok = brulion_gtk_controller_verify_crypto_tcb(&ctrl, &tcb_detail);
    CHECK(tcb_ok && ctrl.crypto_tcb_verified, "repeat crypto TCB verification failed");
    CHECK(
        strcmp(ctrl.last_host_error_code, "host_tls_required") == 0
            && strstr(ctrl.last_host_error_detail, "github_sync_now") != NULL,
        "passing verify_crypto_tcb must preserve pre-existing real host error"
    );
    brulion_rpc_result_free(&tcb_detail);

    st = brulion_gtk_controller_host_call(&ctrl, "sync_save_config", "{\"enabled\":true,\"provider\":\"syncthing\"}", &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL, "host_call sync_save_config native CRUD failed");
    CHECK(brulion_gtk_classify_fail_closed(&res) == NULL, "native host_call must not classify as fail-closed");
    brulion_rpc_result_free(&res);

    st = brulion_gtk_controller_host_call(&ctrl, "ai_test_connection", "{}", &res);
    CHECK(
        st == BRULION_BLOOD_STATUS_RPC_ERROR
            && res.json != NULL
            && strcmp(brulion_gtk_classify_fail_closed(&res), "host_llm_provider_required") == 0,
        "host_call ai_test_connection must fail closed with host_llm_provider_required"
    );
    CHECK(strcmp(ctrl.last_host_error_code, "host_llm_provider_required") == 0, "controller did not record host_llm_provider_required");
    brulion_rpc_result_free(&res);

    /* 10. Multi-window quit-guard isolation via ui_action */
    st = brulion_gtk_controller_window_hold(&ctrl, "main", "unsaved", "Łódź.md", &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "Łódź.md") != NULL, "window_hold main failed");
    brulion_rpc_result_free(&res);

    st = brulion_gtk_controller_window_hold(&ctrl, "secondary", "unsaved", "Kraków.md", &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "Kraków.md") != NULL, "window_hold secondary failed");
    brulion_rpc_result_free(&res);

    st = brulion_gtk_controller_ui_state(&ctrl, &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "\"window_hold_count\":2") != NULL, "ui_state missing window_hold_count:2");
    brulion_rpc_result_free(&res);

    st = brulion_gtk_controller_window_request_close(&ctrl, "main", false, &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "NeedsConfirmation") != NULL, "close without force must request confirmation");
    brulion_rpc_result_free(&res);

    st = brulion_gtk_controller_window_request_close(&ctrl, "main", true, &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "Allowed") != NULL, "force close main must be Allowed");
    brulion_rpc_result_free(&res);

    st = brulion_gtk_controller_ui_state(&ctrl, &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "\"window_hold_count\":1") != NULL, "force close main must NOT drop secondary hold");
    brulion_rpc_result_free(&res);

    st = brulion_gtk_controller_window_release(&ctrl, "secondary", &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK, "window_release secondary failed");
    brulion_rpc_result_free(&res);

    /* 11. Agent stream FIFO queue via ui_action */
    st = brulion_gtk_controller_agent_stream_start(&ctrl, "t-1", "Pierwsze pytanie ąćę", &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "Starting") != NULL, "agent_stream_start failed");
    brulion_rpc_result_free(&res);
    st = brulion_gtk_controller_agent_stream_start(&ctrl, "t-1", "Drugie w kolejce łńó", &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "Drugie w kolejce") != NULL, "second prompt must queue FIFO");
    brulion_rpc_result_free(&res);
    st = brulion_gtk_controller_agent_stream_delta(&ctrl, "t-1", "Odpowiedź ", &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "Streaming") != NULL, "agent_stream_delta failed");
    brulion_rpc_result_free(&res);
    st = brulion_gtk_controller_agent_stream_finish(&ctrl, "t-1", "", &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "Drugie w kolejce") != NULL, "finish must promote queued FIFO prompt");
    brulion_rpc_result_free(&res);

    /* 12. EN / PL / DE i18n_translate incl. Polish CLDR plurals */
    static const struct {
        const char *locale;
        uint64_t count;
        const char *expected;
    } kPluralCases[] = {
        {"en", 1u, "1 task"},
        {"en", 5u, "5 tasks"},
        {"de", 1u, "1 Aufgabe"},
        {"de", 5u, "5 Aufgaben"},
        {"pl", 1u, "1 zadanie"},
        {"pl", 2u, "2 zadania"},
        {"pl", 5u, "5 zadań"},
        {"pl", 12u, "12 zadań"},
        {"pl", 23u, "23 zadania"},
    };
    for (size_t i = 0u; i < sizeof(kPluralCases) / sizeof(kPluralCases[0]); ++i) {
        char *txt = NULL;
        CHECK(
            brulion_gtk_i18n_translate(kPluralCases[i].locale, "count.tasks", kPluralCases[i].count, true, &txt)
                == BRULION_BLOOD_STATUS_OK
                && txt != NULL
                && strcmp(txt, kPluralCases[i].expected) == 0,
            "i18n_translate pluralization mismatch"
        );
        free(txt);
    }

    /* 13. Two-phase event polling */
    st = brulion_gtk_controller_poll_events(&ctrl, &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && res.json[0] == '[', "poll_events failed");
    printf("GTK4 C11 controller: rev=%" PRIu64 " events_bytes=%zu tcb_verified=true\n", ctrl.persistence_rev, res.len);
    brulion_rpc_result_free(&res);

    /* 14. System clock & Gregorian date helpers + test-only override seams */
    CHECK(brulion_gtk_days_in_month(2024, 2) == 29, "2024 is leap year");
    CHECK(brulion_gtk_days_in_month(2025, 2) == 28, "2025 is not leap year");
    CHECK(brulion_gtk_days_in_month(2000, 2) == 29, "2000 is leap year");
    CHECK(brulion_gtk_days_in_month(1900, 2) == 28, "1900 is not leap year");
    CHECK(brulion_gtk_days_in_month(2026, 0) == 0 && brulion_gtk_days_in_month(2026, 13) == 0, "invalid months must return 0");

    CHECK(brulion_gtk_is_valid_iso_date("2028-02-29"), "leap day 2028-02-29 must be valid");
    CHECK(!brulion_gtk_is_valid_iso_date("2025-02-29"), "non-leap 2025-02-29 must be rejected");
    CHECK(!brulion_gtk_is_valid_iso_date("2026-13-01"), "month 13 must be rejected");
    CHECK(!brulion_gtk_is_valid_iso_date("2026-12-27x"), "trailing garbage must be rejected");
    CHECK(!brulion_gtk_is_valid_iso_date(NULL), "NULL must be rejected");

    char range_start[16];
    char range_end[16];
    CHECK(brulion_gtk_format_month_range(2028, 2, range_start, sizeof(range_start), range_end, sizeof(range_end)), "leap Feb range failed");
    CHECK(strcmp(range_start, "2028-02-01") == 0 && strcmp(range_end, "2028-02-29") == 0, "leap Feb range mismatch");
    CHECK(brulion_gtk_format_month_range(2025, 2, range_start, sizeof(range_start), range_end, sizeof(range_end)), "non-leap Feb range failed");
    CHECK(strcmp(range_start, "2025-02-01") == 0 && strcmp(range_end, "2025-02-28") == 0, "non-leap Feb range mismatch");
    CHECK(!brulion_gtk_format_month_range(2025, 13, range_start, sizeof(range_start), range_end, sizeof(range_end)), "invalid month range must fail");

    char live_today[16];
    CHECK(brulion_gtk_controller_today_iso(&ctrl, live_today, sizeof(live_today)) && brulion_gtk_is_valid_iso_date(live_today),
          "live controller today_iso must return a valid YYYY-MM-DD date");
    int64_t live_epoch = brulion_gtk_controller_now_epoch_sec(&ctrl);
    CHECK(live_epoch > 1700000000LL, "live controller epoch must reflect real system time");

    CHECK(!brulion_gtk_controller_set_today_iso_override(&ctrl, "not-a-date"), "invalid today override must be rejected");
    CHECK(brulion_gtk_controller_set_today_iso_override(&ctrl, "2026-12-28"), "valid today override failed");
    char overridden_today[16];
    CHECK(brulion_gtk_controller_today_iso(&ctrl, overridden_today, sizeof(overridden_today))
          && strcmp(overridden_today, "2026-12-28") == 0,
          "today_iso override not applied");

    char target_page[64];
    CHECK(
        brulion_gtk_controller_today_journal_path(&ctrl, target_page, sizeof(target_page))
            && strcmp(target_page, "journals/2026-12-28.md") == 0,
        "today_journal_path must format journals/YYYY-MM-DD.md"
    );
    /* With active_page_id set, task target resolves to active_page_id */
    CHECK(
        brulion_gtk_controller_resolve_task_target_page(&ctrl, target_page, sizeof(target_page))
            && strcmp(target_page, "Projekty/Żółć.md") == 0,
        "resolve_task_target_page must prefer active_page_id when set"
    );
    /* With active_page_id cleared, task target falls back to today's journal, never Welcome.md */
    ctrl.active_page_id[0] = '\0';
    CHECK(
        brulion_gtk_controller_resolve_task_target_page(&ctrl, target_page, sizeof(target_page))
            && strcmp(target_page, "journals/2026-12-28.md") == 0
            && strcmp(target_page, "Welcome.md") != 0,
        "resolve_task_target_page must fall back to today's journal, never Welcome.md"
    );
    CHECK(brulion_gtk_controller_set_today_iso_override(&ctrl, NULL), "clearing today override failed");
    CHECK(brulion_gtk_controller_today_iso(&ctrl, overridden_today, sizeof(overridden_today))
          && strcmp(overridden_today, live_today) == 0,
          "clearing today override must restore live system date");

    brulion_gtk_controller_set_now_epoch_override(&ctrl, true, 1800000000LL);
    CHECK(brulion_gtk_controller_now_epoch_sec(&ctrl) == 1800000000LL, "epoch override not applied");
    brulion_gtk_controller_set_now_epoch_override(&ctrl, false, 0LL);
    CHECK(brulion_gtk_controller_now_epoch_sec(&ctrl) >= live_epoch, "clearing epoch override must restore live system time");

    /* 15. Clean close & idempotent double-close */
    CHECK(brulion_gtk_controller_close(&ctrl) == BRULION_BLOOD_STATUS_OK, "close failed");
    CHECK(brulion_gtk_controller_close(&ctrl) == BRULION_BLOOD_STATUS_OK, "second close should be a safe no-op");

    printf("PASS: test_gtk_controller (all live C11 ABI, 21/6/20, UTF-8, Vim, host, quit-guard, i18n checks passed)\n");
    return 0;
}

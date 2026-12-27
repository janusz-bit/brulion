/*
 * Headless C11 Live Test Harness for the Linux GTK4 Native Shell Controller
 *
 * Compiles with:
 *   clang -std=c11 -Wall -Wextra -Werror \
 *     -Iblood/native-shells/linux-gtk4/src \
 *     blood/native-shells/linux-gtk4/src/brulion_gtk_controller.c \
 *     blood/native-shells/linux-gtk4/tests/test_gtk_controller.c \
 *     -L<dir> -lbrulion_blood -Wl,-rpath,<dir> -o test_gtk_controller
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

    /* 2. Open in-memory Linux session & create vault */
    BrulionGtkController ctrl;
    brulion_gtk_controller_init(&ctrl);
    CHECK(brulion_gtk_controller_open_memory(&ctrl) == BRULION_BLOOD_STATUS_OK, "open_memory failed");
    CHECK(ctrl.session_open && ctrl.handle != 0u, "session handle must be non-zero");

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_vault_create(&ctrl, "/notatki-gtk4", &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "\"open\":true") != NULL, "vault.create failed");
    brulion_rpc_result_free(&res);
    uint64_t rev_after_vault = ctrl.persistence_rev;

    /* 3. Create Markdown page with Polish UTF-8 & open task, read back, list tree, search */
    const char *note_body = "# Plan GTK4\n- [ ] Sprawdzic mostek C11 i zolwia\n";
    st = brulion_gtk_controller_page_create(&ctrl, "Projekty/Plan.md", note_body, &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "Projekty/Plan.md") != NULL, "page.create failed");
    brulion_rpc_result_free(&res);

    st = brulion_gtk_controller_tree_list(&ctrl, &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "Projekty/Plan.md") != NULL, "tree.list missing created page");
    brulion_rpc_result_free(&res);

    st = brulion_gtk_controller_page_read(&ctrl, "Projekty/Plan.md", &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "mostek C11") != NULL, "page.read missing note body");
    brulion_rpc_result_free(&res);

    st = brulion_gtk_controller_search(&ctrl, "mostek", &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "Projekty/Plan.md") != NULL, "search.query did not match page");
    brulion_rpc_result_free(&res);

    /* 4. Toggle task on line index 1 and confirm persistence rev advances */
    st = brulion_gtk_controller_task_toggle(&ctrl, "Projekty/Plan.md", 1u, &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "\"completed\":true") != NULL, "tasks.toggle did not complete task");
    brulion_rpc_result_free(&res);
    CHECK(ctrl.persistence_rev >= rev_after_vault, "persistence_rev must be monotonic");

    /* 5. Hybrid TCB fail-closed check: encryption.status & lock.status MUST delegate to Rust FFI */
    BrulionRpcResult tcb_detail;
    bool tcb_ok = brulion_gtk_controller_verify_crypto_tcb(&ctrl, &tcb_detail);
    CHECK(tcb_ok && ctrl.crypto_tcb_verified, "crypto TCB fail-closed verification failed");
    CHECK(
        tcb_detail.status == BRULION_BLOOD_STATUS_RPC_ERROR
            && tcb_detail.json != NULL
            && strstr(tcb_detail.json, "delegate_rust_ffi") != NULL,
        "encryption.status did not return delegate_rust_ffi"
    );
    brulion_rpc_result_free(&tcb_detail);

    /* 6. Two-phase event polling */
    st = brulion_gtk_controller_poll_events(&ctrl, &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && res.json[0] == '[', "poll_events failed");
    printf("GTK4 C11 controller: rev=%" PRIu64 " events_bytes=%zu tcb_verified=true\n", ctrl.persistence_rev, res.len);
    brulion_rpc_result_free(&res);

    /* 7. Phase N1+N2: unified host commands, UI orchestration state & i18n pluralization */
    st = brulion_gtk_controller_host_call(&ctrl, "github_sync_now", "{}", &res);
    CHECK(
        st == BRULION_BLOOD_STATUS_RPC_ERROR
            && res.json != NULL
            && strstr(res.json, "host_tls_required") != NULL,
        "host_call github_sync_now must fail closed with host_tls_required"
    );
    brulion_rpc_result_free(&res);

    st = brulion_gtk_controller_ui_action(
        &ctrl,
        "{\"action\":\"window_hold\",\"window_id\":\"main\",\"reason\":\"source\",\"dirty_path\":\"Plan.md\"}",
        &res
    );
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "Plan.md") != NULL, "ui_action window_hold failed");
    brulion_rpc_result_free(&res);

    st = brulion_gtk_controller_ui_state(&ctrl, &res);
    CHECK(st == BRULION_BLOOD_STATUS_OK && res.json != NULL && strstr(res.json, "\"window_hold_count\":1") != NULL, "ui_state missing window_hold_count");
    brulion_rpc_result_free(&res);

    char *pl_tasks = NULL;
    CHECK(
        brulion_gtk_i18n_translate("pl", "count.tasks", 23u, true, &pl_tasks) == BRULION_BLOOD_STATUS_OK
            && pl_tasks != NULL
            && strcmp(pl_tasks, "23 zadania") == 0,
        "i18n_translate Polish pluralization mismatch"
    );
    free(pl_tasks);

    /* 8. Clean close & idempotent double-close */
    CHECK(brulion_gtk_controller_close(&ctrl) == BRULION_BLOOD_STATUS_OK, "close failed");
    CHECK(brulion_gtk_controller_close(&ctrl) == BRULION_BLOOD_STATUS_OK, "second close should be a safe no-op");

    printf("PASS: test_gtk_controller (all live C11 ABI checks passed)\n");
    return 0;
}

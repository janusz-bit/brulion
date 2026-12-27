/*
 * Brulion Linux GTK4 / Libadwaita Native Shell — C11 Controller Header
 *
 * Binds directly to the Blood C11 ABI exported by `libbrulion_blood.so`
 * (`brulion_blood_*` symbols). Zero GTK dependency in this controller layer
 * so headless C11 integration tests run directly on Linux CI without X11/Wayland.
 */

#ifndef BRULION_GTK_CONTROLLER_H
#define BRULION_GTK_CONTROLLER_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Exact status codes from Blood `brulion_cabi` (`libbrulion_blood.so`). */
enum {
    BRULION_BLOOD_STATUS_OK = 0u,
    BRULION_BLOOD_STATUS_INVALID_ARGUMENT = 1u,
    BRULION_BLOOD_STATUS_INVALID_UTF8 = 2u,
    BRULION_BLOOD_STATUS_RPC_ERROR = 3u,
    BRULION_BLOOD_STATUS_INTERNAL_ERROR = 4u,
    BRULION_BLOOD_STATUS_PANIC = 5u,
    BRULION_BLOOD_STATUS_BUFFER_TOO_SMALL = 6u,
    BRULION_BLOOD_STATUS_BUSY = 7u,
    BRULION_BLOOD_STATUS_UNSUPPORTED_PLATFORM = 8u
};

/* Exact fixed-width platform codes (`contracts/brulion_ffi.h` & `brulion_cabi`). */
enum {
    BRULION_BLOOD_PLATFORM_LINUX = 0u,
    BRULION_BLOOD_PLATFORM_MACOS = 1u,
    BRULION_BLOOD_PLATFORM_WINDOWS = 2u,
    BRULION_BLOOD_PLATFORM_ANDROID = 3u,
    BRULION_BLOOD_PLATFORM_IOS = 4u,
    BRULION_BLOOD_PLATFORM_WEB = 5u
};

/* Raw Blood C11 ABI entrypoints exported by `libbrulion_blood.{so,a}`. */
extern uint32_t brulion_blood_abi_version(void);
extern uint32_t brulion_blood_version(uint8_t *out_ptr, size_t out_len, uint64_t *needed);
extern uint32_t brulion_blood_design_tokens_json(
    uint8_t *out_ptr,
    size_t out_len,
    uint64_t *needed
);
extern uint32_t brulion_blood_session_new_memory(uint32_t platform, uint64_t *out_handle);
extern uint32_t brulion_blood_session_new_disk(
    const uint8_t *cfg_ptr,
    size_t cfg_len,
    const uint8_t *data_ptr,
    size_t data_len,
    uint32_t platform,
    uint64_t *out_handle
);
extern uint32_t brulion_blood_session_free(uint64_t handle);
extern uint32_t brulion_blood_session_rpc_call(
    uint64_t handle,
    const uint8_t *method_ptr,
    size_t method_len,
    const uint8_t *params_ptr,
    size_t params_len,
    uint8_t *out_ptr,
    size_t out_len,
    uint64_t *needed
);
extern uint32_t brulion_blood_session_poll_events(
    uint64_t handle,
    uint8_t *out_ptr,
    size_t out_len,
    uint64_t *needed
);
extern uint32_t brulion_blood_session_persistence_rev(uint64_t handle, uint64_t *out_rev);
extern uint32_t brulion_blood_session_host_call(
    uint64_t handle,
    const uint8_t *command_ptr,
    size_t command_len,
    const uint8_t *params_json_ptr,
    size_t params_json_len,
    uint8_t *out_ptr,
    size_t out_len,
    uint64_t *needed
);
extern uint32_t brulion_blood_session_ui_action(
    uint64_t handle,
    const uint8_t *action_json_ptr,
    size_t action_json_len,
    uint8_t *out_ptr,
    size_t out_len,
    uint64_t *needed
);
extern uint32_t brulion_blood_session_ui_state(
    uint64_t handle,
    uint8_t *out_ptr,
    size_t out_len,
    uint64_t *needed
);
extern uint32_t brulion_blood_i18n_translate(
    const uint8_t *locale_ptr,
    size_t locale_len,
    const uint8_t *key_ptr,
    size_t key_len,
    uint64_t count,
    uint32_t has_count,
    uint8_t *out_ptr,
    size_t out_len,
    uint64_t *needed
);

/** Owned NUL-terminated UTF-8 response payload from an RPC or event poll call. */
typedef struct BrulionRpcResult {
    uint32_t status;
    char *json;
    size_t len;
    bool is_rpc_error;
} BrulionRpcResult;

/** Stateful GTK4 shell controller owning one `libbrulion_blood` session handle. */
typedef struct BrulionGtkController {
    uint64_t handle;
    uint32_t platform;
    uint64_t persistence_rev;
    bool session_open;
    bool crypto_tcb_verified;
    bool dark_theme;
    char active_destination[32];
    char active_vault_path[512];
    char active_page_id[512];
} BrulionGtkController;

void brulion_rpc_result_init(BrulionRpcResult *res);
void brulion_rpc_result_free(BrulionRpcResult *res);

/** Allocates a newly escaped JSON string body (without surrounding quotes). Caller frees. */
char *brulion_gtk_json_escape(const char *src);

uint32_t brulion_gtk_abi_version(void);
uint32_t brulion_gtk_get_version(char **out_version);
uint32_t brulion_gtk_get_design_tokens(char **out_json);

void brulion_gtk_controller_init(BrulionGtkController *ctrl);
uint32_t brulion_gtk_controller_open_memory(BrulionGtkController *ctrl);
uint32_t brulion_gtk_controller_open_disk(
    BrulionGtkController *ctrl,
    const char *config_dir,
    const char *data_dir
);
uint32_t brulion_gtk_controller_close(BrulionGtkController *ctrl);

uint32_t brulion_gtk_controller_rpc(
    BrulionGtkController *ctrl,
    const char *method,
    const char *params_json,
    BrulionRpcResult *out
);

uint32_t brulion_gtk_controller_host_call(
    BrulionGtkController *ctrl,
    const char *command,
    const char *params_json,
    BrulionRpcResult *out
);

uint32_t brulion_gtk_controller_ui_action(
    BrulionGtkController *ctrl,
    const char *action_json,
    BrulionRpcResult *out
);

uint32_t brulion_gtk_controller_ui_state(
    BrulionGtkController *ctrl,
    BrulionRpcResult *out
);

uint32_t brulion_gtk_i18n_translate(
    const char *locale,
    const char *key,
    uint64_t count,
    bool has_count,
    char **out_text
);

uint32_t brulion_gtk_controller_poll_events(
    BrulionGtkController *ctrl,
    BrulionRpcResult *out
);

uint32_t brulion_gtk_controller_refresh_persistence_rev(
    BrulionGtkController *ctrl,
    uint64_t *out_rev
);

/* High-level typed convenience wrappers used by the GTK4 UI and headless tests. */
uint32_t brulion_gtk_controller_vault_create(
    BrulionGtkController *ctrl,
    const char *vault_path,
    BrulionRpcResult *out
);
uint32_t brulion_gtk_controller_vault_open(
    BrulionGtkController *ctrl,
    const char *vault_path,
    BrulionRpcResult *out
);
uint32_t brulion_gtk_controller_tree_list(
    BrulionGtkController *ctrl,
    BrulionRpcResult *out
);
uint32_t brulion_gtk_controller_page_create(
    BrulionGtkController *ctrl,
    const char *page_path,
    const char *content,
    BrulionRpcResult *out
);
uint32_t brulion_gtk_controller_page_read(
    BrulionGtkController *ctrl,
    const char *page_id,
    BrulionRpcResult *out
);
uint32_t brulion_gtk_controller_page_write(
    BrulionGtkController *ctrl,
    const char *page_id,
    const char *content,
    BrulionRpcResult *out
);
uint32_t brulion_gtk_controller_search(
    BrulionGtkController *ctrl,
    const char *query,
    BrulionRpcResult *out
);
uint32_t brulion_gtk_controller_task_toggle(
    BrulionGtkController *ctrl,
    const char *page_id,
    uint64_t line_idx,
    BrulionRpcResult *out
);

/**
 * Verifies hybrid TCB fail-closed enforcement: calls `encryption.status` and `lock.status`
 * and succeeds (returns `true`) ONLY when BOTH return `BRULION_BLOOD_STATUS_RPC_ERROR`
 * carrying `"delegate_rust_ffi"`. Never treats `STATUS_OK` as valid.
 */
bool brulion_gtk_controller_verify_crypto_tcb(
    BrulionGtkController *ctrl,
    BrulionRpcResult *out_detail
);

#ifdef __cplusplus
}
#endif

#endif /* BRULION_GTK_CONTROLLER_H */

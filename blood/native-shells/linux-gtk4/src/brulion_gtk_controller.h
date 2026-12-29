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

/* Canonical UI surface counts (`DestinationKind`, auxiliary views, `SettingsSectionId`). */
enum {
    BRULION_DESTINATION_COUNT = 21u,
    BRULION_AUX_VIEW_COUNT = 6u,
    BRULION_SETTINGS_SECTION_COUNT = 20u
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

/** Canonical descriptor for one of the 21 `DestinationKind` views. */
typedef struct BrulionDestinationSpec {
    const char *id;
    const char *icon_name;
    const char *i18n_key;
    const char *primary_rpc;
    const char *label_en;
    const char *label_pl;
    const char *label_de;
    const char *a11y_en;
    const char *a11y_pl;
    const char *a11y_de;
} BrulionDestinationSpec;

/** Canonical descriptor for one of the 6 auxiliary views / dialogs. */
typedef struct BrulionAuxViewSpec {
    const char *id;
    const char *icon_name;
    const char *label_en;
    const char *label_pl;
    const char *label_de;
    const char *a11y_en;
    const char *a11y_pl;
    const char *a11y_de;
} BrulionAuxViewSpec;

/** Canonical descriptor for one of the 20 `SettingsSectionId` sections. */
typedef struct BrulionSettingsSectionSpec {
    const char *id;
    const char *icon_name;
    const char *label_en;
    const char *label_pl;
    const char *label_de;
    const char *desc_en;
    const char *desc_pl;
    const char *desc_de;
    const char *probe_host_command;
    bool android_only;
} BrulionSettingsSectionSpec;

/** Owned NUL-terminated UTF-8 response payload from an RPC or event poll call. */
typedef struct BrulionRpcResult {
    uint32_t status;
    char *json;
    size_t len;
    bool is_rpc_error;
} BrulionRpcResult;

/** Stateful GTK4 shell controller owning one `libbrulion_blood` session handle
 *  and optionally an audited Rust `libbrulion_platform_ffi` session handle. */
typedef struct BrulionGtkController {
    uint64_t handle;
    uint32_t platform;
    uint64_t persistence_rev;
    bool session_open;
    bool is_disk_session;
    bool crypto_tcb_verified;
    bool rust_ffi_attached;
    void *rust_ffi;
    bool dark_theme;
    bool focus_mode;
    bool vim_mode;
    bool app_locked;
    char locale[8];
    char active_destination[32];
    char active_settings_section[32];
    char active_aux_view[32];
    char active_vault_path[512];
    char disk_config_dir[512];
    char disk_data_dir[512];
    char rust_ffi_path[512];
    char active_page_id[512];
    char last_host_error_code[64];
    char last_host_error_detail[256];
    char vim_mode_label[32];
    char today_iso_override[16];
    int64_t now_epoch_sec_override;
    bool has_now_epoch_sec_override;
} BrulionGtkController;

/* Canonical registry accessors */
const BrulionDestinationSpec *brulion_gtk_destinations(size_t *out_count);
const BrulionDestinationSpec *brulion_gtk_find_destination(const char *id);

const BrulionAuxViewSpec *brulion_gtk_aux_views(size_t *out_count);
const BrulionAuxViewSpec *brulion_gtk_find_aux_view(const char *id);

const BrulionSettingsSectionSpec *brulion_gtk_settings_sections(size_t *out_count);
const BrulionSettingsSectionSpec *brulion_gtk_find_settings_section(const char *id);

/* Locale helpers (EN/PL/DE) */
const char *brulion_gtk_ui_text(
    const char *locale,
    const char *en,
    const char *pl,
    const char *de
);
const char *brulion_gtk_destination_label(const BrulionDestinationSpec *spec, const char *locale);
const char *brulion_gtk_destination_a11y(const BrulionDestinationSpec *spec, const char *locale);
const char *brulion_gtk_aux_view_label(const BrulionAuxViewSpec *spec, const char *locale);
const char *brulion_gtk_aux_view_a11y(const BrulionAuxViewSpec *spec, const char *locale);
const char *brulion_gtk_settings_label(const BrulionSettingsSectionSpec *spec, const char *locale);
const char *brulion_gtk_settings_desc(const BrulionSettingsSectionSpec *spec, const char *locale);

/* Result lifecycle & JSON utilities */
void brulion_rpc_result_init(BrulionRpcResult *res);
void brulion_rpc_result_free(BrulionRpcResult *res);

/** Allocates a newly escaped JSON string body (without surrounding quotes). Caller frees. */
char *brulion_gtk_json_escape(const char *src);

/** Extracts a top-level (depth-1) JSON string field value into `out_buf` (unescaped UTF-8,
 *  bounded at UTF-8 codepoint boundaries). Returns true if found. */
bool brulion_gtk_json_extract_string(
    const char *json,
    const char *key,
    char *out_buf,
    size_t out_cap
);

/**
 * Extracts a top-level (depth-1) JSON string field value into a newly heap-allocated
 * NUL-terminated UTF-8 string (never truncates). Caller frees `*out_str` with `free()`.
 */
bool brulion_gtk_json_extract_string_alloc(
    const char *json,
    const char *key,
    char **out_str,
    size_t *out_len
);

/**
 * Extracts a string field `key` inside a top-level object field `parent_key` into a newly
 * heap-allocated NUL-terminated UTF-8 string (never truncates). Caller frees `*out_str`.
 */
bool brulion_gtk_json_extract_nested_string_alloc(
    const char *json,
    const char *parent_key,
    const char *key,
    char **out_str,
    size_t *out_len
);

/** Extracts a top-level (depth-1) JSON boolean field value. Returns true if found. */
bool brulion_gtk_json_extract_bool(const char *json, const char *key, bool *out_val);

/** Overwrites sensitive memory (PINs, passwords) so the compiler cannot optimize it away. */
void brulion_gtk_secure_zero(void *ptr, size_t len);

/**
 * Classifies fail-closed host/TCB delegation errors (`delegate_rust_ffi`, `host_tls_required`,
 * `host_runtime_required`, etc.). Returns the static error code string, or NULL otherwise.
 */
const char *brulion_gtk_classify_fail_closed(const BrulionRpcResult *res);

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

bool brulion_gtk_controller_set_destination(BrulionGtkController *ctrl, const char *id);
bool brulion_gtk_controller_set_settings_section(BrulionGtkController *ctrl, const char *id);
bool brulion_gtk_controller_set_aux_view(BrulionGtkController *ctrl, const char *id);
bool brulion_gtk_controller_set_locale(BrulionGtkController *ctrl, const char *locale);
void brulion_gtk_controller_clear_host_error(BrulionGtkController *ctrl);

/* System clock & Gregorian calendar helpers (with test-only injection seams) */
int brulion_gtk_days_in_month(int year, int month);
bool brulion_gtk_is_valid_iso_date(const char *iso);
bool brulion_gtk_parse_iso_date(const char *iso, int *out_year, int *out_month, int *out_day);
bool brulion_gtk_format_month_range(
    int year,
    int month,
    char *out_start,
    size_t start_cap,
    char *out_end,
    size_t end_cap
);
bool brulion_gtk_controller_today_iso(
    const BrulionGtkController *ctrl,
    char *out_buf,
    size_t out_cap
);
bool brulion_gtk_controller_today_journal_path(
    const BrulionGtkController *ctrl,
    char *out_buf,
    size_t out_cap
);
bool brulion_gtk_controller_resolve_task_target_page(
    const BrulionGtkController *ctrl,
    char *out_buf,
    size_t out_cap
);
int64_t brulion_gtk_controller_now_epoch_sec(const BrulionGtkController *ctrl);
bool brulion_gtk_controller_set_today_iso_override(
    BrulionGtkController *ctrl,
    const char *iso_or_null
);
void brulion_gtk_controller_set_now_epoch_override(
    BrulionGtkController *ctrl,
    bool enabled,
    int64_t epoch_sec
);

/** Returns true for RPC method names routed strictly to audited Rust (`encryption.*`, `lock.*`). */
bool brulion_gtk_is_crypto_or_lock_rpc(const char *method);

/** Returns true for encrypted note paths (`.mdenc` or `.encrypted`, case-insensitive). */
bool brulion_gtk_is_encrypted_note_path(const char *path);

/**
 * Optionally loads audited Rust `libbrulion_platform_ffi.so` via POSIX `dlopen`/`dlsym`
 * and opens a matching Rust session (`StdFs` for disk sessions, `MemFs` for memory sessions).
 * Fails closed without mutating controller state if the library or ABI version is invalid.
 */
uint32_t brulion_gtk_controller_attach_rust_ffi(
    BrulionGtkController *ctrl,
    const char *lib_path
);

/** Frees the attached Rust session (`brulion_session_free`) and closes the dynamic library. */
void brulion_gtk_controller_detach_rust_ffi(BrulionGtkController *ctrl);

/** Returns true when audited Rust FFI dual-backend routing is active on `ctrl`. */
bool brulion_gtk_controller_rust_ffi_attached(const BrulionGtkController *ctrl);

/** Returns true when attached Rust FFI also exports `brulion_session_host_effect`. */
bool brulion_gtk_controller_rust_host_effect_available(const BrulionGtkController *ctrl);

/**
 * Dispatches one audited native `HostEffect` call to `brulion_session_host_effect` on the
 * attached Rust FFI session. Fails closed with `BRULION_BLOOD_STATUS_RPC_ERROR` and
 * `{"code":"delegate_rust_ffi",...}` (or `"host_effect_unavailable"` when an older ABI v1
 * library lacks the symbol) whenever Rust FFI is unattached.
 */
uint32_t brulion_gtk_controller_host_effect(
    BrulionGtkController *ctrl,
    const char *effect_kind,
    const char *payload_json,
    BrulionRpcResult *out
);

/**
 * Dispatches an RPC directly to `libbrulion_blood.so`, bypassing optional audited Rust FFI
 * routing so tests and TCB verification can prove raw Blood still fails closed with
 * `delegate_rust_ffi`.
 */
uint32_t brulion_gtk_controller_raw_blood_rpc(
    BrulionGtkController *ctrl,
    const char *method,
    const char *params_json,
    BrulionRpcResult *out
);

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

/* Vim mode helpers backed by `vim.feed` / `vim.reset` RPCs. */
uint32_t brulion_gtk_controller_vim_feed(
    BrulionGtkController *ctrl,
    const char *initial_text_or_null,
    const char *keys,
    BrulionRpcResult *out
);
uint32_t brulion_gtk_controller_vim_reset(
    BrulionGtkController *ctrl,
    const char *initial_text_or_null,
    BrulionRpcResult *out
);

/* Multi-window quit-guard & hold helpers backed by `ui_action`. */
uint32_t brulion_gtk_controller_window_hold(
    BrulionGtkController *ctrl,
    const char *window_id,
    const char *reason,
    const char *dirty_path,
    BrulionRpcResult *out
);
uint32_t brulion_gtk_controller_window_release(
    BrulionGtkController *ctrl,
    const char *window_id,
    BrulionRpcResult *out
);
uint32_t brulion_gtk_controller_window_request_close(
    BrulionGtkController *ctrl,
    const char *window_id,
    bool force_discard,
    BrulionRpcResult *out
);

/* Agent stream FIFO queue helpers backed by `ui_action`. */
uint32_t brulion_gtk_controller_agent_stream_start(
    BrulionGtkController *ctrl,
    const char *thread_id,
    const char *prompt,
    BrulionRpcResult *out
);
uint32_t brulion_gtk_controller_agent_stream_delta(
    BrulionGtkController *ctrl,
    const char *thread_id,
    const char *delta,
    BrulionRpcResult *out
);
uint32_t brulion_gtk_controller_agent_stream_finish(
    BrulionGtkController *ctrl,
    const char *thread_id,
    const char *error_msg,
    BrulionRpcResult *out
);
uint32_t brulion_gtk_controller_agent_stream_state(
    BrulionGtkController *ctrl,
    const char *thread_id,
    BrulionRpcResult *out
);

/**
 * Verifies hybrid TCB fail-closed enforcement: calls raw Blood `encryption.status` and
 * `lock.status` (bypassing Rust FFI routing) and succeeds ONLY when BOTH return
 * `BRULION_BLOOD_STATUS_RPC_ERROR` carrying `"delegate_rust_ffi"`. When audited Rust FFI
 * is attached, also checks that routed `lock.status` returns `BRULION_BLOOD_STATUS_OK`.
 * Never treats raw Blood `STATUS_OK` as valid.
 */
bool brulion_gtk_controller_verify_crypto_tcb(
    BrulionGtkController *ctrl,
    BrulionRpcResult *out_detail
);

#ifdef __cplusplus
}
#endif

#endif /* BRULION_GTK_CONTROLLER_H */

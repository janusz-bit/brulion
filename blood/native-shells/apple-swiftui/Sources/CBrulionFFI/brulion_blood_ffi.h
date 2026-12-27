/*
 * C11 ABI declarations imported by Swift (`CBrulionFFI`) for `libbrulion_blood.a`.
 */

#ifndef BRULION_BLOOD_FFI_H
#define BRULION_BLOOD_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

uint32_t brulion_blood_abi_version(void);
uint32_t brulion_blood_version(uint8_t *out_ptr, size_t out_len, uint64_t *needed);
uint32_t brulion_blood_design_tokens_json(uint8_t *out_ptr, size_t out_len, uint64_t *needed);
uint32_t brulion_blood_session_new_memory(uint32_t platform, uint64_t *out_handle);
uint32_t brulion_blood_session_new_disk(
    const uint8_t *cfg_ptr,
    size_t cfg_len,
    const uint8_t *data_ptr,
    size_t data_len,
    uint32_t platform,
    uint64_t *out_handle
);
uint32_t brulion_blood_session_free(uint64_t handle);
uint32_t brulion_blood_session_rpc_call(
    uint64_t handle,
    const uint8_t *method_ptr,
    size_t method_len,
    const uint8_t *params_ptr,
    size_t params_len,
    uint8_t *out_ptr,
    size_t out_len,
    uint64_t *needed
);
uint32_t brulion_blood_session_poll_events(
    uint64_t handle,
    uint8_t *out_ptr,
    size_t out_len,
    uint64_t *needed
);
uint32_t brulion_blood_session_persistence_rev(uint64_t handle, uint64_t *out_rev);
uint32_t brulion_blood_session_host_call(
    uint64_t handle,
    const uint8_t *command_ptr,
    size_t command_len,
    const uint8_t *params_json_ptr,
    size_t params_json_len,
    uint8_t *out_ptr,
    size_t out_len,
    uint64_t *needed
);
uint32_t brulion_blood_session_ui_action(
    uint64_t handle,
    const uint8_t *action_json_ptr,
    size_t action_json_len,
    uint8_t *out_ptr,
    size_t out_len,
    uint64_t *needed
);
uint32_t brulion_blood_session_ui_state(
    uint64_t handle,
    uint8_t *out_ptr,
    size_t out_len,
    uint64_t *needed
);
uint32_t brulion_blood_i18n_translate(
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

#ifdef __cplusplus
}
#endif

#endif /* BRULION_BLOOD_FFI_H */

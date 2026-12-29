/*
 * Brulion Linux GTK4 Shell — Settings View (all 20 canonical SettingsSectionId sections)
 */

#include "brulion_views.h"

#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void update_i18n_preview(BrulionAppState *app) {
    if (app->i18n_preview_label == NULL) {
        return;
    }
    const char *loc = app->ctrl.locale;
    static const uint64_t kCounts[5] = {1u, 2u, 5u, 12u, 23u};
    char buf[512];
    size_t pos = 0u;
    int hdr = snprintf(buf, sizeof(buf), "Blood i18n (%s): ", loc);
    if (hdr > 0) {
        pos = (size_t)hdr;
    }
    for (size_t i = 0u; i < 5u; ++i) {
        char *tr = NULL;
        if (brulion_gtk_i18n_translate(loc, "count.tasks", kCounts[i], true, &tr) == BRULION_BLOOD_STATUS_OK
            && tr != NULL) {
            int n = snprintf(buf + pos, sizeof(buf) - pos, "%s%s", i > 0u ? " · " : "", tr);
            if (n > 0 && pos + (size_t)n < sizeof(buf)) {
                pos += (size_t)n;
            }
        }
        free(tr);
    }
    gtk_label_set_text(app->i18n_preview_label, buf);
}

static gboolean on_theme_switch_state_set(GtkSwitch *sw, gboolean state, gpointer user_data) {
    (void)sw;
    BrulionAppState *app = (BrulionAppState *)user_data;
    brulion_shell_apply_theme(app, state ? true : false);
    return FALSE;
}

static gboolean on_vim_switch_state_set(GtkSwitch *sw, gboolean state, gpointer user_data) {
    (void)sw;
    BrulionAppState *app = (BrulionAppState *)user_data;
    brulion_shell_set_vim_mode(app, state ? true : false);
    return FALSE;
}

static gboolean on_focus_switch_state_set(GtkSwitch *sw, gboolean state, gpointer user_data) {
    (void)sw;
    BrulionAppState *app = (BrulionAppState *)user_data;
    brulion_shell_set_focus_mode(app, state ? true : false);
    return FALSE;
}

static void on_locale_btn_clicked(GtkButton *btn, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    const char *loc = (const char *)g_object_get_data(G_OBJECT(btn), "brulion-locale");
    if (loc != NULL) {
        (void)brulion_shell_apply_locale(app, loc);
        update_i18n_preview(app);
    }
}

static void refresh_security_cards(BrulionAppState *app);

static const char *settings_default_status_text(
    const BrulionSettingsSectionSpec *s,
    const char *locale
) {
    if (s != NULL && s->android_only) {
        return brulion_gtk_ui_text(
            locale,
            "Platform: Linux (Android controls disabled honestly)",
            "Platforma: Linux (opcje Androida są niedostępne)",
            "Plattform: Linux (Android-Optionen nicht verfügbar)"
        );
    }
    return brulion_gtk_ui_text(locale, "Ready", "Gotowe", "Bereit");
}

static const char *settings_android_info_text(const char *locale) {
    return brulion_gtk_ui_text(
        locale,
        "Android-only section: exact AlarmManager alarms, Storage Access Framework (SAF), "
        "ShareActivity, camera scanning, and home widgets are not available in Linux GTK4.",
        "Sekcja wyłącznie dla Androida: dokładne alarmy AlarmManager, Storage Access Framework (SAF), "
        "ShareActivity, skanowanie aparatem i widżety ekranu głównego są niedostępne w Linux GTK4.",
        "Nur für Android: exakte AlarmManager-Wecker, Storage Access Framework (SAF), "
        "ShareActivity, Kamerascan und Startbildschirm-Widgets sind unter Linux GTK4 nicht verfügbar."
    );
}

static void on_verify_tcb_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    BrulionRpcResult detail;
    bool ok = brulion_gtk_controller_verify_crypto_tcb(&app->ctrl, &detail);
    int idx = 9; /* security */
    if (app->settings_status_labels[idx] != NULL) {
        app->settings_status_is_default[idx] = false;
        if (ok && brulion_gtk_controller_rust_ffi_attached(&app->ctrl)) {
            gtk_label_set_text(
                app->settings_status_labels[idx],
                "Hybrid TCB verified: encryption.* & lock.* routed to audited Rust FFI; raw Blood still returns delegate_rust_ffi."
            );
        } else if (ok) {
            gtk_label_set_text(
                app->settings_status_labels[idx],
                "Verified fail-closed: encryption.status & lock.status both returned delegate_rust_ffi."
            );
        } else {
            gtk_label_set_text(
                app->settings_status_labels[idx],
                "UNVERIFIED: expected delegate_rust_ffi from raw Blood and live lock.status when Rust FFI is attached."
            );
        }
    }
    if (app->tcb_banner != NULL) {
        if (ok) {
            gtk_widget_add_css_class(GTK_WIDGET(app->tcb_banner), "tcb-verified");
        } else {
            gtk_widget_remove_css_class(GTK_WIDGET(app->tcb_banner), "tcb-verified");
        }
    }
    brulion_shell_update_status_bar(app, ok ? "TCB verified" : "TCB unverified");
    refresh_security_cards(app);
    brulion_rpc_result_free(&detail);
}

static char *dup_and_clear_password_entry(GtkPasswordEntry *entry) {
    if (entry == NULL) {
        return NULL;
    }
    const char *raw = gtk_editable_get_text(GTK_EDITABLE(entry));
    size_t len = raw != NULL ? strlen(raw) : 0u;
    char *copy = (char *)malloc(len + 1u);
    if (copy != NULL) {
        if (len > 0u) {
            memcpy(copy, raw, len);
        }
        copy[len] = '\0';
    }
    gtk_editable_set_text(GTK_EDITABLE(entry), "");
    return copy;
}

static void free_secret_str(char *s) {
    if (s == NULL) {
        return;
    }
    brulion_gtk_secure_zero(s, strlen(s));
    free(s);
}

static void format_sec_rpc_error(const char *method, const BrulionRpcResult *res, char *out, size_t out_cap) {
    const char *fc = brulion_gtk_classify_fail_closed(res);
    if (fc != NULL) {
        (void)snprintf(
            out,
            out_cap,
            "Honest fail-closed: %s -> %s (status=%u)",
            method,
            fc,
            res != NULL ? res->status : 0u
        );
        return;
    }
    if (res != NULL && res->json != NULL) {
        char extracted[256];
        if (brulion_gtk_json_extract_string(res->json, "error", extracted, sizeof(extracted))
            && extracted[0] != '\0') {
            (void)snprintf(out, out_cap, "%s", extracted);
            return;
        }
        if (brulion_gtk_json_extract_string(res->json, "message", extracted, sizeof(extracted))
            && extracted[0] != '\0') {
            (void)snprintf(out, out_cap, "%s", extracted);
            return;
        }
    }
    (void)snprintf(out, out_cap, "%s failed (status=%u).", method, res != NULL ? res->status : 0u);
}

static void refresh_security_cards(BrulionAppState *app) {
    if (app == NULL) {
        return;
    }
    bool attached = brulion_gtk_controller_rust_ffi_attached(&app->ctrl);

    if (app->sec_pin_status_label != NULL) {
        if (!attached) {
            gtk_label_set_text(
                app->sec_pin_status_label,
                "App Lock requires audited Rust FFI (delegate_rust_ffi)."
            );
        } else {
            BrulionRpcResult res;
            uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "lock.status", "{}", &res);
            if (st == BRULION_BLOOD_STATUS_OK && res.json != NULL) {
                bool configured = false;
                bool locked = false;
                (void)brulion_gtk_json_extract_bool(res.json, "pinConfigured", &configured);
                if (!configured) {
                    (void)brulion_gtk_json_extract_bool(res.json, "configured", &configured);
                }
                (void)brulion_gtk_json_extract_bool(res.json, "locked", &locked);
                char msg[160];
                (void)snprintf(
                    msg,
                    sizeof(msg),
                    "App Lock: %s · %s",
                    configured ? "PIN configured" : "No PIN set",
                    locked ? "Locked" : "Unlocked"
                );
                gtk_label_set_text(app->sec_pin_status_label, msg);
            } else {
                char err[256];
                format_sec_rpc_error("lock.status", &res, err, sizeof(err));
                gtk_label_set_text(app->sec_pin_status_label, err);
            }
            brulion_rpc_result_free(&res);
        }
    }

    if (app->sec_note_status_label != NULL) {
        if (!attached) {
            gtk_label_set_text(
                app->sec_note_status_label,
                "Per-note E2EE (.mdenc) requires audited Rust FFI (delegate_rust_ffi)."
            );
        } else if (app->ctrl.active_page_id[0] == '\0') {
            gtk_label_set_text(app->sec_note_status_label, "No active note selected.");
        } else {
            char *esc_id = brulion_gtk_json_escape(app->ctrl.active_page_id);
            if (esc_id != NULL) {
                size_t cap = strlen(esc_id) + 32u;
                char *payload = (char *)malloc(cap);
                if (payload != NULL) {
                    (void)snprintf(payload, cap, "{\"pageId\":\"%s\"}", esc_id);
                    BrulionRpcResult res;
                    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "encryption.status", payload, &res);
                    free(payload);
                    if (st == BRULION_BLOOD_STATUS_OK && res.json != NULL) {
                        bool is_enc = false;
                        bool is_open = false;
                        char hint[128];
                        hint[0] = '\0';
                        (void)brulion_gtk_json_extract_bool(res.json, "isEncryptedNote", &is_enc);
                        (void)brulion_gtk_json_extract_bool(res.json, "isUnlocked", &is_open);
                        (void)brulion_gtk_json_extract_string(res.json, "hint", hint, sizeof(hint));
                        char msg[768];
                        if (!is_enc) {
                            (void)snprintf(
                                msg,
                                sizeof(msg),
                                "Active note: %s (plaintext)",
                                app->ctrl.active_page_id
                            );
                        } else if (hint[0] != '\0') {
                            (void)snprintf(
                                msg,
                                sizeof(msg),
                                "Active note: %s (encrypted · %s · hint: %s)",
                                app->ctrl.active_page_id,
                                is_open ? "unlocked" : "locked",
                                hint
                            );
                        } else {
                            (void)snprintf(
                                msg,
                                sizeof(msg),
                                "Active note: %s (encrypted · %s)",
                                app->ctrl.active_page_id,
                                is_open ? "unlocked" : "locked"
                            );
                        }
                        gtk_label_set_text(app->sec_note_status_label, msg);
                    } else {
                        char err[256];
                        format_sec_rpc_error("encryption.status", &res, err, sizeof(err));
                        gtk_label_set_text(app->sec_note_status_label, err);
                    }
                    brulion_rpc_result_free(&res);
                }
                free(esc_id);
            }
        }
    }
}

static void on_sec_set_pin_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    char *cur_pin = dup_and_clear_password_entry(app->sec_current_pin_entry);
    char *new_pin = dup_and_clear_password_entry(app->sec_new_pin_entry);

    bool attached = brulion_gtk_controller_rust_ffi_attached(&app->ctrl);
    if (!attached) {
        free_secret_str(cur_pin);
        free_secret_str(new_pin);
        BrulionRpcResult res;
        (void)brulion_gtk_controller_rpc(&app->ctrl, "lock.configure", "{}", &res);
        char msg[256];
        format_sec_rpc_error("lock.configure", &res, msg, sizeof(msg));
        if (app->sec_pin_status_label != NULL) {
            gtk_label_set_text(app->sec_pin_status_label, msg);
        }
        brulion_shell_update_host_banner(app);
        brulion_rpc_result_free(&res);
        return;
    }

    if (new_pin == NULL || new_pin[0] == '\0') {
        free_secret_str(cur_pin);
        free_secret_str(new_pin);
        if (app->sec_pin_status_label != NULL) {
            gtk_label_set_text(app->sec_pin_status_label, "Enter a new PIN (at least 4 characters).");
        }
        return;
    }

    char *esc_new = brulion_gtk_json_escape(new_pin);
    char *esc_cur = (cur_pin != NULL && cur_pin[0] != '\0') ? brulion_gtk_json_escape(cur_pin) : NULL;
    free_secret_str(cur_pin);
    free_secret_str(new_pin);
    if (esc_new == NULL) {
        free_secret_str(esc_cur);
        if (app->sec_pin_status_label != NULL) {
            gtk_label_set_text(app->sec_pin_status_label, "Failed to encode PIN request.");
        }
        return;
    }

    size_t cap = strlen(esc_new) + (esc_cur != NULL ? strlen(esc_cur) : 0u) + 96u;
    char *payload = (char *)malloc(cap);
    if (payload == NULL) {
        free_secret_str(esc_new);
        free_secret_str(esc_cur);
        if (app->sec_pin_status_label != NULL) {
            gtk_label_set_text(app->sec_pin_status_label, "Out of memory encoding PIN request.");
        }
        return;
    }
    if (esc_cur != NULL) {
        (void)snprintf(
            payload,
            cap,
            "{\"currentPassphrase\":\"%s\",\"newPassphrase\":\"%s\",\"idleTimeoutMinutes\":5}",
            esc_cur,
            esc_new
        );
    } else {
        (void)snprintf(
            payload,
            cap,
            "{\"newPassphrase\":\"%s\",\"idleTimeoutMinutes\":5}",
            esc_new
        );
    }
    free_secret_str(esc_new);
    free_secret_str(esc_cur);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "lock.configure", payload, &res);
    brulion_gtk_secure_zero(payload, cap);
    free(payload);

    bool configured = false;
    if (st == BRULION_BLOOD_STATUS_OK && res.json != NULL) {
        (void)brulion_gtk_json_extract_bool(res.json, "configured", &configured);
        if (!configured) {
            (void)brulion_gtk_json_extract_bool(res.json, "pinConfigured", &configured);
        }
    }
    if (st == BRULION_BLOOD_STATUS_OK && configured) {
        if (app->sec_pin_status_label != NULL) {
            gtk_label_set_text(app->sec_pin_status_label, "App Lock PIN saved.");
        }
        brulion_shell_announce(app, "App Lock PIN saved.", false);
        brulion_shell_append_log(app, "App Lock PIN configured.");
    } else {
        char msg[256];
        format_sec_rpc_error("lock.configure", &res, msg, sizeof(msg));
        if (app->sec_pin_status_label != NULL) {
            gtk_label_set_text(app->sec_pin_status_label, msg);
        }
        brulion_shell_announce(app, msg, true);
        brulion_shell_update_host_banner(app);
    }
    brulion_rpc_result_free(&res);
}

static void on_sec_remove_pin_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    char *cur_pin = dup_and_clear_password_entry(app->sec_current_pin_entry);
    char *new_pin = dup_and_clear_password_entry(app->sec_new_pin_entry);
    free_secret_str(new_pin);

    if (!brulion_gtk_controller_rust_ffi_attached(&app->ctrl)) {
        free_secret_str(cur_pin);
        BrulionRpcResult res;
        (void)brulion_gtk_controller_rpc(&app->ctrl, "lock.configure", "{\"removePin\":true}", &res);
        char msg[256];
        format_sec_rpc_error("lock.configure", &res, msg, sizeof(msg));
        if (app->sec_pin_status_label != NULL) {
            gtk_label_set_text(app->sec_pin_status_label, msg);
        }
        brulion_shell_update_host_banner(app);
        brulion_rpc_result_free(&res);
        return;
    }

    char *esc_cur = (cur_pin != NULL && cur_pin[0] != '\0') ? brulion_gtk_json_escape(cur_pin) : NULL;
    free_secret_str(cur_pin);

    size_t cap = (esc_cur != NULL ? strlen(esc_cur) : 0u) + 64u;
    char *payload = (char *)malloc(cap);
    if (payload == NULL) {
        free_secret_str(esc_cur);
        if (app->sec_pin_status_label != NULL) {
            gtk_label_set_text(app->sec_pin_status_label, "Out of memory encoding PIN removal.");
        }
        return;
    }
    if (esc_cur != NULL) {
        (void)snprintf(payload, cap, "{\"currentPassphrase\":\"%s\",\"removePin\":true}", esc_cur);
    } else {
        (void)snprintf(payload, cap, "{\"removePin\":true}");
    }
    free_secret_str(esc_cur);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "lock.configure", payload, &res);
    brulion_gtk_secure_zero(payload, cap);
    free(payload);

    bool still_configured = false;
    if (st == BRULION_BLOOD_STATUS_OK && res.json != NULL) {
        (void)brulion_gtk_json_extract_bool(res.json, "pinConfigured", &still_configured);
        if (!still_configured) {
            (void)brulion_gtk_json_extract_bool(res.json, "configured", &still_configured);
        }
    }
    if (st == BRULION_BLOOD_STATUS_OK && res.json != NULL && !still_configured) {
        if (app->sec_pin_status_label != NULL) {
            gtk_label_set_text(app->sec_pin_status_label, "App Lock PIN removed.");
        }
        brulion_shell_append_log(app, "App Lock PIN removed.");
    } else {
        char msg[256];
        format_sec_rpc_error("lock.configure", &res, msg, sizeof(msg));
        if (app->sec_pin_status_label != NULL) {
            gtk_label_set_text(app->sec_pin_status_label, msg);
        }
        brulion_shell_update_host_banner(app);
    }
    brulion_rpc_result_free(&res);
}

static void on_sec_lock_now_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    char *cur_pin = dup_and_clear_password_entry(app->sec_current_pin_entry);
    char *new_pin = dup_and_clear_password_entry(app->sec_new_pin_entry);
    free_secret_str(cur_pin);
    free_secret_str(new_pin);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "lock.lock", "{}", &res);
    bool locked = false;
    if (st == BRULION_BLOOD_STATUS_OK && res.json != NULL) {
        (void)brulion_gtk_json_extract_bool(res.json, "locked", &locked);
    }
    if (st == BRULION_BLOOD_STATUS_OK && locked) {
        if (app->sec_pin_status_label != NULL) {
            gtk_label_set_text(app->sec_pin_status_label, "App Lock: Locked.");
        }
        brulion_shell_apply_lock_state(app, true);
        brulion_shell_update_status_bar(app, "Locked");
    } else {
        char msg[256];
        format_sec_rpc_error("lock.lock", &res, msg, sizeof(msg));
        if (app->sec_pin_status_label != NULL) {
            gtk_label_set_text(app->sec_pin_status_label, msg);
        }
        brulion_shell_update_host_banner(app);
    }
    brulion_rpc_result_free(&res);
}

static void on_sec_encrypt_note_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    char *pw = dup_and_clear_password_entry(app->sec_note_password_entry);
    const char *raw_hint = app->sec_note_hint_entry != NULL
        ? gtk_editable_get_text(GTK_EDITABLE(app->sec_note_hint_entry))
        : "";
    char hint_copy[128];
    (void)snprintf(hint_copy, sizeof(hint_copy), "%s", raw_hint != NULL ? raw_hint : "");

    if (!brulion_gtk_controller_rust_ffi_attached(&app->ctrl)) {
        free_secret_str(pw);
        BrulionRpcResult res;
        (void)brulion_gtk_controller_rpc(&app->ctrl, "encryption.encryptNote", "{}", &res);
        char msg[256];
        format_sec_rpc_error("encryption.encryptNote", &res, msg, sizeof(msg));
        if (app->sec_note_status_label != NULL) {
            gtk_label_set_text(app->sec_note_status_label, msg);
        }
        brulion_shell_update_host_banner(app);
        brulion_rpc_result_free(&res);
        return;
    }

    if (app->ctrl.active_page_id[0] == '\0') {
        free_secret_str(pw);
        if (app->sec_note_status_label != NULL) {
            gtk_label_set_text(app->sec_note_status_label, "Open a note before encrypting.");
        }
        return;
    }
    if (brulion_gtk_is_encrypted_note_path(app->ctrl.active_page_id)) {
        free_secret_str(pw);
        if (app->sec_note_status_label != NULL) {
            gtk_label_set_text(app->sec_note_status_label, "Active note is already encrypted (.mdenc).");
        }
        return;
    }
    if (pw == NULL || pw[0] == '\0') {
        free_secret_str(pw);
        if (app->sec_note_status_label != NULL) {
            gtk_label_set_text(app->sec_note_status_label, "Enter a password to encrypt the active note.");
        }
        return;
    }

    if (app->editor_dirty && app->editor_buffer != NULL) {
        brulion_shell_save_active_note(app);
        if (app->editor_dirty) {
            free_secret_str(pw);
            if (app->sec_note_status_label != NULL) {
                gtk_label_set_text(
                    app->sec_note_status_label,
                    "Save failed; refusing to encrypt stale note content."
                );
            }
            return;
        }
    }

    char *esc_id = brulion_gtk_json_escape(app->ctrl.active_page_id);
    char *esc_pw = brulion_gtk_json_escape(pw);
    char *esc_hint = brulion_gtk_json_escape(hint_copy);
    free_secret_str(pw);
    if (esc_id == NULL || esc_pw == NULL || esc_hint == NULL) {
        free(esc_id);
        free_secret_str(esc_pw);
        free(esc_hint);
        if (app->sec_note_status_label != NULL) {
            gtk_label_set_text(app->sec_note_status_label, "Failed to encode encrypt request.");
        }
        return;
    }

    size_t cap = strlen(esc_id) + strlen(esc_pw) + strlen(esc_hint) + 96u;
    char *payload = (char *)malloc(cap);
    if (payload == NULL) {
        free(esc_id);
        free_secret_str(esc_pw);
        free(esc_hint);
        if (app->sec_note_status_label != NULL) {
            gtk_label_set_text(app->sec_note_status_label, "Out of memory encoding encrypt request.");
        }
        return;
    }
    (void)snprintf(
        payload,
        cap,
        "{\"pageId\":\"%s\",\"password\":\"%s\",\"hint\":\"%s\"}",
        esc_id,
        esc_pw,
        esc_hint
    );
    free(esc_id);
    free_secret_str(esc_pw);
    free(esc_hint);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "encryption.encryptNote", payload, &res);
    brulion_gtk_secure_zero(payload, cap);
    free(payload);

    bool ok = false;
    if (st == BRULION_BLOOD_STATUS_OK && res.json != NULL) {
        (void)brulion_gtk_json_extract_bool(res.json, "ok", &ok);
    }
    if (ok) {
        char new_id[512];
        new_id[0] = '\0';
        if (brulion_gtk_json_extract_string(res.json, "pageId", new_id, sizeof(new_id))
            && new_id[0] != '\0') {
            (void)snprintf(app->ctrl.active_page_id, sizeof(app->ctrl.active_page_id), "%s", new_id);
        }
        if (app->sec_note_hint_entry != NULL) {
            gtk_editable_set_text(GTK_EDITABLE(app->sec_note_hint_entry), "");
        }
        brulion_shell_refresh_tree(app);
        brulion_shell_drain_events(app);
        char msg[640];
        (void)snprintf(
            msg,
            sizeof(msg),
            "Encrypted to %s (unlocked in memory; click Lock note to clear).",
            app->ctrl.active_page_id
        );
        if (app->sec_note_status_label != NULL) {
            gtk_label_set_text(app->sec_note_status_label, msg);
        }
        brulion_shell_announce(app, "Note encrypted.", false);
        brulion_shell_append_log(app, "Note encrypted to .mdenc.");
    } else {
        char msg[256];
        format_sec_rpc_error("encryption.encryptNote", &res, msg, sizeof(msg));
        if (app->sec_note_status_label != NULL) {
            gtk_label_set_text(app->sec_note_status_label, msg);
        }
        brulion_shell_announce(app, msg, true);
        brulion_shell_update_host_banner(app);
    }
    brulion_rpc_result_free(&res);
}

static void on_sec_lock_note_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    char *pw = dup_and_clear_password_entry(app->sec_note_password_entry);
    free_secret_str(pw);

    if (!brulion_gtk_controller_rust_ffi_attached(&app->ctrl)) {
        BrulionRpcResult res;
        (void)brulion_gtk_controller_rpc(&app->ctrl, "encryption.lockNote", "{}", &res);
        char msg[256];
        format_sec_rpc_error("encryption.lockNote", &res, msg, sizeof(msg));
        if (app->sec_note_status_label != NULL) {
            gtk_label_set_text(app->sec_note_status_label, msg);
        }
        brulion_shell_update_host_banner(app);
        brulion_rpc_result_free(&res);
        return;
    }

    char *payload = NULL;
    if (app->ctrl.active_page_id[0] != '\0') {
        char *esc_id = brulion_gtk_json_escape(app->ctrl.active_page_id);
        if (esc_id == NULL) {
            if (app->sec_note_status_label != NULL) {
                gtk_label_set_text(app->sec_note_status_label, "Failed to encode lock request.");
            }
            return;
        }
        size_t cap = strlen(esc_id) + 32u;
        payload = (char *)malloc(cap);
        if (payload == NULL) {
            free(esc_id);
            if (app->sec_note_status_label != NULL) {
                gtk_label_set_text(app->sec_note_status_label, "Out of memory encoding lock request.");
            }
            return;
        }
        (void)snprintf(payload, cap, "{\"pageId\":\"%s\"}", esc_id);
        free(esc_id);
    }

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(
        &app->ctrl,
        "encryption.lockNote",
        payload != NULL ? payload : "{}",
        &res
    );
    free(payload);

    bool ok = false;
    if (st == BRULION_BLOOD_STATUS_OK && res.json != NULL) {
        (void)brulion_gtk_json_extract_bool(res.json, "ok", &ok);
    }
    if (ok) {
        brulion_shell_clear_editor_buffer(app);
        BrulionRpcResult rel;
        (void)brulion_gtk_controller_window_release(&app->ctrl, "main", &rel);
        brulion_rpc_result_free(&rel);
        char msg[640];
        if (app->ctrl.active_page_id[0] != '\0') {
            (void)snprintf(
                msg,
                sizeof(msg),
                "Locked %s and cleared editor buffer.",
                app->ctrl.active_page_id
            );
        } else {
            (void)snprintf(msg, sizeof(msg), "All encrypted notes locked and cleared.");
        }
        if (app->sec_note_status_label != NULL) {
            gtk_label_set_text(app->sec_note_status_label, msg);
        }
        brulion_shell_append_log(app, "Encrypted note locked.");
    } else {
        char msg[256];
        format_sec_rpc_error("encryption.lockNote", &res, msg, sizeof(msg));
        if (app->sec_note_status_label != NULL) {
            gtk_label_set_text(app->sec_note_status_label, msg);
        }
        brulion_shell_update_host_banner(app);
    }
    brulion_rpc_result_free(&res);
}

static void on_sec_unlock_note_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    char *pw = dup_and_clear_password_entry(app->sec_note_password_entry);

    if (!brulion_gtk_controller_rust_ffi_attached(&app->ctrl)) {
        free_secret_str(pw);
        BrulionRpcResult res;
        (void)brulion_gtk_controller_rpc(&app->ctrl, "encryption.unlockNote", "{}", &res);
        char msg[256];
        format_sec_rpc_error("encryption.unlockNote", &res, msg, sizeof(msg));
        if (app->sec_note_status_label != NULL) {
            gtk_label_set_text(app->sec_note_status_label, msg);
        }
        brulion_shell_update_host_banner(app);
        brulion_rpc_result_free(&res);
        return;
    }

    if (app->ctrl.active_page_id[0] == '\0') {
        free_secret_str(pw);
        if (app->sec_note_status_label != NULL) {
            gtk_label_set_text(app->sec_note_status_label, "No active encrypted note selected.");
        }
        return;
    }
    if (pw == NULL || pw[0] == '\0') {
        free_secret_str(pw);
        if (app->sec_note_status_label != NULL) {
            gtk_label_set_text(app->sec_note_status_label, "Enter the note password to unlock.");
        }
        return;
    }

    char *esc_id = brulion_gtk_json_escape(app->ctrl.active_page_id);
    char *esc_pw = brulion_gtk_json_escape(pw);
    free_secret_str(pw);
    if (esc_id == NULL || esc_pw == NULL) {
        free(esc_id);
        free_secret_str(esc_pw);
        if (app->sec_note_status_label != NULL) {
            gtk_label_set_text(app->sec_note_status_label, "Failed to encode unlock request.");
        }
        return;
    }

    size_t cap = strlen(esc_id) + strlen(esc_pw) + 64u;
    char *payload = (char *)malloc(cap);
    if (payload == NULL) {
        free(esc_id);
        free_secret_str(esc_pw);
        if (app->sec_note_status_label != NULL) {
            gtk_label_set_text(app->sec_note_status_label, "Out of memory encoding unlock request.");
        }
        return;
    }
    (void)snprintf(
        payload,
        cap,
        "{\"pageId\":\"%s\",\"password\":\"%s\"}",
        esc_id,
        esc_pw
    );
    free(esc_id);
    free_secret_str(esc_pw);

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_rpc(&app->ctrl, "encryption.unlockNote", payload, &res);
    brulion_gtk_secure_zero(payload, cap);
    free(payload);

    bool ok = false;
    if (st == BRULION_BLOOD_STATUS_OK && res.json != NULL) {
        (void)brulion_gtk_json_extract_bool(res.json, "ok", &ok);
    }
    if (ok) {
        char *body = NULL;
        size_t body_len = 0u;
        bool extracted = brulion_gtk_json_extract_nested_string_alloc(
            res.json,
            "page",
            "content",
            &body,
            &body_len
        );
        if (!extracted) {
            extracted = brulion_gtk_json_extract_string_alloc(res.json, "content", &body, &body_len);
        }
        if (extracted && body != NULL && app->editor_buffer != NULL) {
            app->suppress_editor_dirty = true;
            gtk_text_buffer_set_text(app->editor_buffer, body, -1);
            app->suppress_editor_dirty = false;
            app->editor_dirty = false;
        }
        if (body != NULL) {
            brulion_gtk_secure_zero(body, body_len);
            free(body);
        }
        if (extracted) {
            char msg[640];
            (void)snprintf(msg, sizeof(msg), "Unlocked %s.", app->ctrl.active_page_id);
            if (app->sec_note_status_label != NULL) {
                gtk_label_set_text(app->sec_note_status_label, msg);
            }
            brulion_shell_append_log(app, "Encrypted note unlocked.");
        } else {
            if (app->sec_note_status_label != NULL) {
                gtk_label_set_text(
                    app->sec_note_status_label,
                    "Note unlocked, but failed to parse note content."
                );
            }
        }
    } else {
        char msg[256];
        format_sec_rpc_error("encryption.unlockNote", &res, msg, sizeof(msg));
        if (app->sec_note_status_label != NULL) {
            gtk_label_set_text(app->sec_note_status_label, msg);
        }
        brulion_shell_update_host_banner(app);
    }
    brulion_rpc_result_free(&res);
}

static GtkWidget *make_sec_flow_row(void) {
    GtkWidget *fb = gtk_flow_box_new();
    gtk_flow_box_set_selection_mode(GTK_FLOW_BOX(fb), GTK_SELECTION_NONE);
    gtk_flow_box_set_column_spacing(GTK_FLOW_BOX(fb), 8);
    gtk_flow_box_set_row_spacing(GTK_FLOW_BOX(fb), 8);
    gtk_flow_box_set_homogeneous(GTK_FLOW_BOX(fb), FALSE);
    return fb;
}

static void on_settings_host_probe_clicked(GtkButton *btn, gpointer user_data) {
    BrulionAppState *app = (BrulionAppState *)user_data;
    size_t idx = (size_t)GPOINTER_TO_SIZE(g_object_get_data(G_OBJECT(btn), "brulion-sec-idx"));
    size_t count = 0u;
    const BrulionSettingsSectionSpec *secs = brulion_gtk_settings_sections(&count);
    if (idx >= count || secs[idx].probe_host_command == NULL) {
        return;
    }

    BrulionRpcResult res;
    uint32_t st = brulion_gtk_controller_host_call(&app->ctrl, secs[idx].probe_host_command, "{}", &res);
    const char *fc = brulion_gtk_classify_fail_closed(&res);
    char msg[512];
    if (fc != NULL) {
        (void)snprintf(
            msg,
            sizeof(msg),
            "Honest fail-closed: %s -> %s (status=%u)",
            secs[idx].probe_host_command,
            fc,
            st
        );
    } else if (res.json != NULL) {
        (void)snprintf(msg, sizeof(msg), "%s", res.json);
    } else {
        (void)snprintf(msg, sizeof(msg), "host_call %s returned status=%u", secs[idx].probe_host_command, st);
    }
    if (app->settings_status_labels[idx] != NULL) {
        app->settings_status_is_default[idx] = false;
        gtk_label_set_text(app->settings_status_labels[idx], msg);
    }
    brulion_shell_update_host_banner(app);
    brulion_shell_append_log(app, msg);
    brulion_rpc_result_free(&res);
}

static void on_reminders_probe_clicked(GtkButton *btn, gpointer user_data) {
    (void)btn;
    BrulionAppState *app = (BrulionAppState *)user_data;
    BrulionRpcResult res;
    int64_t now_epoch = brulion_gtk_controller_now_epoch_sec(&app->ctrl);
    char payload[96];
    (void)snprintf(
        payload,
        sizeof(payload),
        "{\"action\":\"reminders_next_due\",\"now_epoch_sec\":%" PRId64 "}",
        now_epoch
    );
    (void)brulion_gtk_controller_ui_action(&app->ctrl, payload, &res);
    if (app->settings_status_labels[10] != NULL && res.json != NULL) {
        app->settings_status_is_default[10] = false;
        gtk_label_set_text(app->settings_status_labels[10], res.json);
    }
    brulion_rpc_result_free(&res);
}

static void on_settings_row_selected(GtkListBox *box, GtkListBoxRow *row, gpointer user_data) {
    (void)box;
    BrulionAppState *app = (BrulionAppState *)user_data;
    if (row == NULL) {
        return;
    }
    const char *sec_id = (const char *)g_object_get_data(G_OBJECT(row), "brulion-settings-id");
    if (sec_id != NULL) {
        (void)brulion_shell_select_settings(app, sec_id);
    }
}

void brulion_views_build_settings(BrulionAppState *app) {
    GtkWidget *root = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 0);
    gtk_widget_set_vexpand(root, TRUE);
    gtk_widget_set_hexpand(root, TRUE);

    /* Left settings section navigation (all 20 sections) */
    GtkWidget *nav_scroll = gtk_scrolled_window_new();
    gtk_scrolled_window_set_policy(GTK_SCROLLED_WINDOW(nav_scroll), GTK_POLICY_NEVER, GTK_POLICY_AUTOMATIC);
    gtk_widget_add_css_class(nav_scroll, "brulion-settings-nav");

    app->settings_nav = GTK_LIST_BOX(gtk_list_box_new());
    gtk_list_box_set_selection_mode(app->settings_nav, GTK_SELECTION_SINGLE);
    brulion_shell_set_a11y(
        GTK_WIDGET(app->settings_nav),
        brulion_gtk_ui_text(app->ctrl.locale, "Settings sections", "Sekcje ustawień", "Einstellungsbereiche"),
        brulion_gtk_ui_text(
            app->ctrl.locale,
            "Navigate all 20 canonical Brulion settings sections",
            "Przechodź między 20 sekcjami ustawień Bruliona",
            "Zwischen allen 20 Einstellungsbereichen von Brulion wechseln"
        )
    );
    g_signal_connect(app->settings_nav, "row-selected", G_CALLBACK(on_settings_row_selected), app);

    app->settings_stack = GTK_STACK(gtk_stack_new());
    gtk_widget_set_hexpand(GTK_WIDGET(app->settings_stack), TRUE);
    gtk_widget_set_vexpand(GTK_WIDGET(app->settings_stack), TRUE);

    size_t count = 0u;
    const BrulionSettingsSectionSpec *secs = brulion_gtk_settings_sections(&count);
    for (size_t i = 0u; i < count; ++i) {
        const BrulionSettingsSectionSpec *s = &secs[i];

        /* Sidebar row */
        GtkWidget *row_box = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
        GtkWidget *ico = gtk_image_new_from_icon_name(s->icon_name);
        GtkWidget *row_lbl = gtk_label_new(brulion_gtk_settings_label(s, app->ctrl.locale));
        gtk_label_set_xalign(GTK_LABEL(row_lbl), 0.0f);
        app->settings_row_labels[i] = GTK_LABEL(row_lbl);
        gtk_box_append(GTK_BOX(row_box), ico);
        gtk_box_append(GTK_BOX(row_box), row_lbl);

        GtkListBoxRow *row = GTK_LIST_BOX_ROW(gtk_list_box_row_new());
        gtk_list_box_row_set_child(row, row_box);
        app->settings_rows[i] = row;
        g_object_set_data(G_OBJECT(row), "brulion-settings-id", (gpointer)s->id);
        brulion_shell_set_a11y(
            GTK_WIDGET(row),
            brulion_gtk_settings_label(s, app->ctrl.locale),
            brulion_gtk_settings_desc(s, app->ctrl.locale)
        );
        gtk_list_box_append(app->settings_nav, GTK_WIDGET(row));

        /* Detail page */
        GtkWidget *scroll = gtk_scrolled_window_new();
        GtkWidget *page = gtk_box_new(GTK_ORIENTATION_VERTICAL, 12);
        gtk_widget_set_margin_top(page, 18);
        gtk_widget_set_margin_bottom(page, 18);
        gtk_widget_set_margin_start(page, 22);
        gtk_widget_set_margin_end(page, 22);

        GtkWidget *title = gtk_label_new(brulion_gtk_settings_label(s, app->ctrl.locale));
        gtk_widget_add_css_class(title, "brulion-view-title");
        gtk_label_set_xalign(GTK_LABEL(title), 0.0f);
        app->settings_title_labels[i] = GTK_LABEL(title);
        gtk_box_append(GTK_BOX(page), title);

        GtkWidget *desc = gtk_label_new(brulion_gtk_settings_desc(s, app->ctrl.locale));
        gtk_widget_add_css_class(desc, "brulion-muted");
        gtk_label_set_wrap(GTK_LABEL(desc), TRUE);
        gtk_label_set_xalign(GTK_LABEL(desc), 0.0f);
        app->settings_desc_labels[i] = GTK_LABEL(desc);
        gtk_box_append(GTK_BOX(page), desc);

        /* Section-specific interactive controls */
        if (strcmp(s->id, "appearance") == 0) {
            GtkWidget *r = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 12);
            GtkWidget *lbl = gtk_label_new("Dark surface (Nocny 2 #000000 / Papier 2 #fbfcfd)");
            app->settings_theme_label = GTK_LABEL(lbl);
            gtk_widget_set_hexpand(lbl, TRUE);
            gtk_label_set_xalign(GTK_LABEL(lbl), 0.0f);
            app->theme_switch = GTK_SWITCH(gtk_switch_new());
            gtk_switch_set_active(app->theme_switch, app->ctrl.dark_theme ? TRUE : FALSE);
            brulion_shell_set_a11y(GTK_WIDGET(app->theme_switch), "Dark theme toggle", "Switches between Nocny 2 dark and Papier 2 light");
            brulion_shell_set_a11y_labelled_by(GTK_WIDGET(app->theme_switch), lbl);
            g_signal_connect(app->theme_switch, "state-set", G_CALLBACK(on_theme_switch_state_set), app);
            gtk_box_append(GTK_BOX(r), lbl);
            gtk_box_append(GTK_BOX(r), GTK_WIDGET(app->theme_switch));
            gtk_box_append(GTK_BOX(page), r);
        } else if (strcmp(s->id, "editor") == 0) {
            GtkWidget *r = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 12);
            GtkWidget *lbl = gtk_label_new("Vim mode (backed by Blood vim.feed RPC)");
            app->settings_vim_label = GTK_LABEL(lbl);
            gtk_widget_set_hexpand(lbl, TRUE);
            gtk_label_set_xalign(GTK_LABEL(lbl), 0.0f);
            app->vim_switch = GTK_SWITCH(gtk_switch_new());
            gtk_switch_set_active(app->vim_switch, app->ctrl.vim_mode ? TRUE : FALSE);
            brulion_shell_set_a11y(GTK_WIDGET(app->vim_switch), "Vim mode toggle", "Enables Vim key bar backed by vim.feed");
            brulion_shell_set_a11y_labelled_by(GTK_WIDGET(app->vim_switch), lbl);
            g_signal_connect(app->vim_switch, "state-set", G_CALLBACK(on_vim_switch_state_set), app);
            gtk_box_append(GTK_BOX(r), lbl);
            gtk_box_append(GTK_BOX(r), GTK_WIDGET(app->vim_switch));
            gtk_box_append(GTK_BOX(page), r);
        } else if (strcmp(s->id, "layout") == 0) {
            GtkWidget *r = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 12);
            GtkWidget *lbl = gtk_label_new("Focus Mode (F11)");
            app->settings_focus_label = GTK_LABEL(lbl);
            gtk_widget_set_hexpand(lbl, TRUE);
            gtk_label_set_xalign(GTK_LABEL(lbl), 0.0f);
            app->focus_switch = GTK_SWITCH(gtk_switch_new());
            gtk_switch_set_active(app->focus_switch, app->ctrl.focus_mode ? TRUE : FALSE);
            brulion_shell_set_a11y(GTK_WIDGET(app->focus_switch), "Focus Mode toggle", "Hides navigation chrome for distraction-free writing");
            brulion_shell_set_a11y_labelled_by(GTK_WIDGET(app->focus_switch), lbl);
            g_signal_connect(app->focus_switch, "state-set", G_CALLBACK(on_focus_switch_state_set), app);
            gtk_box_append(GTK_BOX(r), lbl);
            gtk_box_append(GTK_BOX(r), GTK_WIDGET(app->focus_switch));
            gtk_box_append(GTK_BOX(page), r);
        } else if (strcmp(s->id, "language") == 0) {
            GtkWidget *row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
            static const char *const kLocs[3] = {"en", "pl", "de"};
            static const char *const kNames[3] = {"English (EN)", "Polski (PL)", "Deutsch (DE)"};
            for (size_t k = 0u; k < 3u; ++k) {
                GtkWidget *b = gtk_button_new_with_label(kNames[k]);
                app->lang_buttons[k] = GTK_BUTTON(b);
                brulion_shell_set_a11y(b, kNames[k], "Switch interface language");
                brulion_shell_set_a11y_pressed(b, strcmp(app->ctrl.locale, kLocs[k]) == 0);
                g_object_set_data(G_OBJECT(b), "brulion-locale", (gpointer)kLocs[k]);
                g_signal_connect(b, "clicked", G_CALLBACK(on_locale_btn_clicked), app);
                gtk_box_append(GTK_BOX(row), b);
            }
            gtk_box_append(GTK_BOX(page), row);
            gtk_box_append(GTK_BOX(page), brulion_view_make_output_card("Blood i18n ready", &app->i18n_preview_label));
            update_i18n_preview(app);
        } else if (strcmp(s->id, "security") == 0) {
            GtkWidget *btn = gtk_button_new_with_label("Re-verify Rust TCB fail-closed delegation");
            brulion_shell_set_a11y(
                btn,
                "Re-verify Rust TCB fail-closed delegation",
                "Verifies that raw Blood rejects crypto and lock RPCs with delegate_rust_ffi"
            );
            g_signal_connect(btn, "clicked", G_CALLBACK(on_verify_tcb_clicked), app);
            gtk_box_append(GTK_BOX(page), btn);

            /* App Lock (PIN) card */
            GtkWidget *pin_card = gtk_box_new(GTK_ORIENTATION_VERTICAL, 10);
            gtk_widget_add_css_class(pin_card, "brulion-view-card");
            GtkWidget *pin_heading = gtk_label_new("App Lock (PIN)");
            gtk_widget_add_css_class(pin_heading, "brulion-view-title");
            gtk_label_set_xalign(GTK_LABEL(pin_heading), 0.0f);
            gtk_box_append(GTK_BOX(pin_card), pin_heading);

            GtkWidget *pin_help = gtk_label_new(
                "PINs are hashed by audited Rust (PBKDF2-SHA512) and never logged or echoed."
            );
            gtk_widget_add_css_class(pin_help, "brulion-muted");
            gtk_label_set_wrap(GTK_LABEL(pin_help), TRUE);
            gtk_label_set_xalign(GTK_LABEL(pin_help), 0.0f);
            gtk_box_append(GTK_BOX(pin_card), pin_help);

            GtkWidget *cur_pin_lbl = gtk_label_new("Current PIN (only when changing or removing)");
            gtk_widget_add_css_class(cur_pin_lbl, "brulion-muted");
            gtk_label_set_xalign(GTK_LABEL(cur_pin_lbl), 0.0f);
            gtk_box_append(GTK_BOX(pin_card), cur_pin_lbl);

            app->sec_current_pin_entry = GTK_PASSWORD_ENTRY(gtk_password_entry_new());
            gtk_password_entry_set_show_peek_icon(app->sec_current_pin_entry, TRUE);
            brulion_shell_configure_editable_ime(
                GTK_WIDGET(app->sec_current_pin_entry),
                GTK_INPUT_PURPOSE_PASSWORD,
                (GtkInputHints)(GTK_INPUT_HINT_PRIVATE | GTK_INPUT_HINT_NO_EMOJI)
            );
            brulion_shell_set_a11y(
                GTK_WIDGET(app->sec_current_pin_entry),
                "Current App Lock PIN",
                "Required only when changing or removing an existing PIN"
            );
            brulion_shell_set_a11y_labelled_by(GTK_WIDGET(app->sec_current_pin_entry), cur_pin_lbl);
            gtk_box_append(GTK_BOX(pin_card), GTK_WIDGET(app->sec_current_pin_entry));

            GtkWidget *new_pin_lbl = gtk_label_new("New PIN (4+ characters)");
            gtk_widget_add_css_class(new_pin_lbl, "brulion-muted");
            gtk_label_set_xalign(GTK_LABEL(new_pin_lbl), 0.0f);
            gtk_box_append(GTK_BOX(pin_card), new_pin_lbl);

            app->sec_new_pin_entry = GTK_PASSWORD_ENTRY(gtk_password_entry_new());
            gtk_password_entry_set_show_peek_icon(app->sec_new_pin_entry, TRUE);
            brulion_shell_configure_editable_ime(
                GTK_WIDGET(app->sec_new_pin_entry),
                GTK_INPUT_PURPOSE_PASSWORD,
                (GtkInputHints)(GTK_INPUT_HINT_PRIVATE | GTK_INPUT_HINT_NO_EMOJI)
            );
            brulion_shell_set_a11y(
                GTK_WIDGET(app->sec_new_pin_entry),
                "New App Lock PIN",
                "Enter a new App Lock PIN or passphrase"
            );
            brulion_shell_set_a11y_labelled_by(GTK_WIDGET(app->sec_new_pin_entry), new_pin_lbl);
            gtk_box_append(GTK_BOX(pin_card), GTK_WIDGET(app->sec_new_pin_entry));

            GtkWidget *pin_btns = make_sec_flow_row();
            app->sec_set_pin_btn = GTK_BUTTON(gtk_button_new_with_label("Set / Change PIN"));
            gtk_widget_add_css_class(GTK_WIDGET(app->sec_set_pin_btn), "brulion-accent-button");
            brulion_shell_set_a11y(
                GTK_WIDGET(app->sec_set_pin_btn),
                "Set or change App Lock PIN",
                "Configure App Lock PIN through audited Rust FFI"
            );
            g_signal_connect(app->sec_set_pin_btn, "clicked", G_CALLBACK(on_sec_set_pin_clicked), app);
            gtk_flow_box_append(GTK_FLOW_BOX(pin_btns), GTK_WIDGET(app->sec_set_pin_btn));

            app->sec_remove_pin_btn = GTK_BUTTON(gtk_button_new_with_label("Remove PIN"));
            brulion_shell_set_a11y(
                GTK_WIDGET(app->sec_remove_pin_btn),
                "Remove App Lock PIN",
                "Disable App Lock PIN through audited Rust FFI"
            );
            g_signal_connect(app->sec_remove_pin_btn, "clicked", G_CALLBACK(on_sec_remove_pin_clicked), app);
            gtk_flow_box_append(GTK_FLOW_BOX(pin_btns), GTK_WIDGET(app->sec_remove_pin_btn));

            app->sec_lock_now_btn = GTK_BUTTON(gtk_button_new_with_label("Lock now"));
            brulion_shell_set_a11y(
                GTK_WIDGET(app->sec_lock_now_btn),
                "Lock Brulion now",
                "Hide the workspace behind the App Lock cover and wipe unlocked note keys"
            );
            g_signal_connect(app->sec_lock_now_btn, "clicked", G_CALLBACK(on_sec_lock_now_clicked), app);
            gtk_flow_box_append(GTK_FLOW_BOX(pin_btns), GTK_WIDGET(app->sec_lock_now_btn));
            gtk_box_append(GTK_BOX(pin_card), pin_btns);

            gtk_box_append(
                GTK_BOX(pin_card),
                brulion_view_make_output_card("App Lock status pending.", &app->sec_pin_status_label)
            );
            brulion_shell_set_a11y_described_by(
                GTK_WIDGET(app->sec_current_pin_entry),
                GTK_WIDGET(app->sec_pin_status_label)
            );
            brulion_shell_set_a11y_described_by(
                GTK_WIDGET(app->sec_new_pin_entry),
                GTK_WIDGET(app->sec_pin_status_label)
            );
            gtk_box_append(GTK_BOX(page), pin_card);

            /* Per-note E2EE (.mdenc) card */
            GtkWidget *e2ee_card = gtk_box_new(GTK_ORIENTATION_VERTICAL, 10);
            gtk_widget_add_css_class(e2ee_card, "brulion-view-card");
            GtkWidget *e2ee_heading = gtk_label_new("Per-note E2EE (.mdenc)");
            gtk_widget_add_css_class(e2ee_heading, "brulion-view-title");
            gtk_label_set_xalign(GTK_LABEL(e2ee_heading), 0.0f);
            gtk_box_append(GTK_BOX(e2ee_card), e2ee_heading);

            GtkWidget *e2ee_help = gtk_label_new(
                "Encrypt, lock, or unlock the active note using audited Rust Meld Encrypt (.mdenc)."
            );
            gtk_widget_add_css_class(e2ee_help, "brulion-muted");
            gtk_label_set_wrap(GTK_LABEL(e2ee_help), TRUE);
            gtk_label_set_xalign(GTK_LABEL(e2ee_help), 0.0f);
            gtk_box_append(GTK_BOX(e2ee_card), e2ee_help);

            GtkWidget *pw_lbl = gtk_label_new("Note password");
            gtk_widget_add_css_class(pw_lbl, "brulion-muted");
            gtk_label_set_xalign(GTK_LABEL(pw_lbl), 0.0f);
            gtk_box_append(GTK_BOX(e2ee_card), pw_lbl);

            app->sec_note_password_entry = GTK_PASSWORD_ENTRY(gtk_password_entry_new());
            gtk_password_entry_set_show_peek_icon(app->sec_note_password_entry, TRUE);
            brulion_shell_configure_editable_ime(
                GTK_WIDGET(app->sec_note_password_entry),
                GTK_INPUT_PURPOSE_PASSWORD,
                (GtkInputHints)(GTK_INPUT_HINT_PRIVATE | GTK_INPUT_HINT_NO_EMOJI)
            );
            brulion_shell_set_a11y(
                GTK_WIDGET(app->sec_note_password_entry),
                "Encrypted note password",
                "Password for encrypting or unlocking the active .mdenc note"
            );
            brulion_shell_set_a11y_labelled_by(GTK_WIDGET(app->sec_note_password_entry), pw_lbl);
            gtk_box_append(GTK_BOX(e2ee_card), GTK_WIDGET(app->sec_note_password_entry));

            GtkWidget *hint_lbl = gtk_label_new("Optional password hint");
            gtk_widget_add_css_class(hint_lbl, "brulion-muted");
            gtk_label_set_xalign(GTK_LABEL(hint_lbl), 0.0f);
            gtk_box_append(GTK_BOX(e2ee_card), hint_lbl);

            app->sec_note_hint_entry = GTK_ENTRY(gtk_entry_new());
            gtk_entry_set_placeholder_text(app->sec_note_hint_entry, "Optional password hint");
            brulion_shell_configure_editable_ime(
                GTK_WIDGET(app->sec_note_hint_entry),
                GTK_INPUT_PURPOSE_FREE_FORM,
                GTK_INPUT_HINT_SPELLCHECK
            );
            brulion_shell_set_a11y(
                GTK_WIDGET(app->sec_note_hint_entry),
                "Encrypted note password hint",
                "Optional plaintext hint stored with the .mdenc file"
            );
            brulion_shell_set_a11y_labelled_by(GTK_WIDGET(app->sec_note_hint_entry), hint_lbl);
            gtk_box_append(GTK_BOX(e2ee_card), GTK_WIDGET(app->sec_note_hint_entry));

            GtkWidget *e2ee_btns = make_sec_flow_row();
            app->sec_encrypt_note_btn = GTK_BUTTON(gtk_button_new_with_label("Encrypt active note"));
            gtk_widget_add_css_class(GTK_WIDGET(app->sec_encrypt_note_btn), "brulion-accent-button");
            brulion_shell_set_a11y(
                GTK_WIDGET(app->sec_encrypt_note_btn),
                "Encrypt active note to .mdenc",
                "Encrypts the active note via audited Rust FFI and removes plaintext from disk"
            );
            g_signal_connect(app->sec_encrypt_note_btn, "clicked", G_CALLBACK(on_sec_encrypt_note_clicked), app);
            gtk_flow_box_append(GTK_FLOW_BOX(e2ee_btns), GTK_WIDGET(app->sec_encrypt_note_btn));

            app->sec_lock_note_btn = GTK_BUTTON(gtk_button_new_with_label("Lock note"));
            brulion_shell_set_a11y(
                GTK_WIDGET(app->sec_lock_note_btn),
                "Lock active encrypted note",
                "Wipes the decrypted note key and clears visible editor text"
            );
            g_signal_connect(app->sec_lock_note_btn, "clicked", G_CALLBACK(on_sec_lock_note_clicked), app);
            gtk_flow_box_append(GTK_FLOW_BOX(e2ee_btns), GTK_WIDGET(app->sec_lock_note_btn));

            app->sec_unlock_note_btn = GTK_BUTTON(gtk_button_new_with_label("Unlock note"));
            brulion_shell_set_a11y(
                GTK_WIDGET(app->sec_unlock_note_btn),
                "Unlock active encrypted note",
                "Decrypts the active .mdenc note via audited Rust FFI into the editor"
            );
            g_signal_connect(app->sec_unlock_note_btn, "clicked", G_CALLBACK(on_sec_unlock_note_clicked), app);
            gtk_flow_box_append(GTK_FLOW_BOX(e2ee_btns), GTK_WIDGET(app->sec_unlock_note_btn));
            gtk_box_append(GTK_BOX(e2ee_card), e2ee_btns);

            gtk_box_append(
                GTK_BOX(e2ee_card),
                brulion_view_make_output_card("Per-note E2EE status pending.", &app->sec_note_status_label)
            );
            brulion_shell_set_a11y_described_by(
                GTK_WIDGET(app->sec_note_password_entry),
                GTK_WIDGET(app->sec_note_status_label)
            );
            brulion_shell_set_a11y_described_by(
                GTK_WIDGET(app->sec_note_hint_entry),
                GTK_WIDGET(app->sec_note_status_label)
            );
            gtk_box_append(GTK_BOX(page), e2ee_card);
        } else if (strcmp(s->id, "reminders") == 0) {
            GtkWidget *btn = gtk_button_new_with_label("Check next due reminder (ui_action)");
            brulion_shell_set_a11y(btn, "Check next due reminder", "Queries reconciled due reminders via Blood ui_action");
            g_signal_connect(btn, "clicked", G_CALLBACK(on_reminders_probe_clicked), app);
            gtk_box_append(GTK_BOX(page), btn);
        } else if (s->android_only) {
            GtkWidget *info = gtk_box_new(GTK_ORIENTATION_VERTICAL, 4);
            gtk_widget_add_css_class(info, "brulion-android-only");
            GtkWidget *il = gtk_label_new(settings_android_info_text(app->ctrl.locale));
            gtk_label_set_wrap(GTK_LABEL(il), TRUE);
            gtk_label_set_xalign(GTK_LABEL(il), 0.0f);
            app->settings_android_info_label = GTK_LABEL(il);
            gtk_box_append(GTK_BOX(info), il);
            gtk_box_append(GTK_BOX(page), info);
        }

        GtkWidget *probe_btn = NULL;
        if (s->probe_host_command != NULL) {
            char btext[128];
            (void)snprintf(btext, sizeof(btext), "Probe host command: %s", s->probe_host_command);
            probe_btn = gtk_button_new_with_label(btext);
            brulion_shell_set_a11y(probe_btn, btext, "Probes host runtime availability for this section");
            g_object_set_data(G_OBJECT(probe_btn), "brulion-sec-idx", GSIZE_TO_POINTER(i));
            g_signal_connect(probe_btn, "clicked", G_CALLBACK(on_settings_host_probe_clicked), app);
            gtk_box_append(GTK_BOX(page), probe_btn);
        }

        app->settings_status_is_default[i] = true;
        gtk_box_append(
            GTK_BOX(page),
            brulion_view_make_output_card(
                settings_default_status_text(s, app->ctrl.locale),
                &app->settings_status_labels[i]
            )
        );
        if (probe_btn != NULL && app->settings_status_labels[i] != NULL) {
            brulion_shell_set_a11y_described_by(probe_btn, GTK_WIDGET(app->settings_status_labels[i]));
        }

        gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(scroll), page);
        gtk_stack_add_named(app->settings_stack, scroll, s->id);
    }

    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(nav_scroll), GTK_WIDGET(app->settings_nav));
    gtk_box_append(GTK_BOX(root), nav_scroll);
    gtk_box_append(GTK_BOX(root), GTK_WIDGET(app->settings_stack));

    GtkListBoxRow *first = gtk_list_box_get_row_at_index(app->settings_nav, 0);
    if (first != NULL) {
        gtk_list_box_select_row(app->settings_nav, first);
    }

    gtk_stack_add_named(app->view_stack, root, "settings");
}

void brulion_views_refresh_settings(BrulionAppState *app, const char *section_id) {
    if (app->settings_stack == NULL || section_id == NULL) {
        return;
    }
    gtk_stack_set_visible_child_name(app->settings_stack, section_id);
    if (strcmp(section_id, "language") == 0) {
        update_i18n_preview(app);
    } else if (strcmp(section_id, "security") == 0 && app->settings_status_labels[9] != NULL) {
        app->settings_status_is_default[9] = false;
        if (app->ctrl.crypto_tcb_verified && brulion_gtk_controller_rust_ffi_attached(&app->ctrl)) {
            gtk_label_set_text(
                app->settings_status_labels[9],
                "Hybrid TCB verified: encryption.* & lock.* routed to audited Rust FFI; raw Blood fails closed."
            );
        } else {
            gtk_label_set_text(
                app->settings_status_labels[9],
                app->ctrl.crypto_tcb_verified
                    ? "Verified fail-closed: encryption.status & lock.status -> delegate_rust_ffi."
                    : "UNVERIFIED (fail-closed)"
            );
        }
        refresh_security_cards(app);
    }
}

void brulion_views_retranslate_settings(BrulionAppState *app) {
    if (app == NULL) {
        return;
    }
    const char *loc = app->ctrl.locale;
    if (app->settings_nav != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->settings_nav),
            brulion_gtk_ui_text(loc, "Settings sections", "Sekcje ustawień", "Einstellungsbereiche"),
            brulion_gtk_ui_text(
                loc,
                "Navigate all 20 canonical Brulion settings sections",
                "Przechodź między 20 sekcjami ustawień Bruliona",
                "Zwischen allen 20 Einstellungsbereichen von Brulion wechseln"
            )
        );
    }

    size_t count = 0u;
    const BrulionSettingsSectionSpec *secs = brulion_gtk_settings_sections(&count);
    for (size_t i = 0u; i < count; ++i) {
        const char *lbl = brulion_gtk_settings_label(&secs[i], loc);
        const char *desc = brulion_gtk_settings_desc(&secs[i], loc);
        if (app->settings_row_labels[i] != NULL) {
            gtk_label_set_text(app->settings_row_labels[i], lbl);
        }
        if (app->settings_rows[i] != NULL) {
            brulion_shell_set_a11y(GTK_WIDGET(app->settings_rows[i]), lbl, desc);
        }
        if (app->settings_title_labels[i] != NULL) {
            gtk_label_set_text(app->settings_title_labels[i], lbl);
        }
        if (app->settings_desc_labels[i] != NULL) {
            gtk_label_set_text(app->settings_desc_labels[i], desc);
        }
        if (app->settings_status_is_default[i] && app->settings_status_labels[i] != NULL) {
            gtk_label_set_text(
                app->settings_status_labels[i],
                settings_default_status_text(&secs[i], loc)
            );
        }
    }
    if (app->settings_android_info_label != NULL) {
        gtk_label_set_text(app->settings_android_info_label, settings_android_info_text(loc));
    }
    if (app->theme_switch != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->theme_switch),
            brulion_gtk_ui_text(loc, "Dark theme toggle", "Przełącznik ciemnego motywu", "Dunkles Design umschalten"),
            brulion_gtk_ui_text(loc, "Switches between Nocny 2 dark and Papier 2 light", "Przełącza między ciemnym Nocny 2 i jasnym Papier 2", "Wechselt zwischen dunklem Nocny 2 und hellem Papier 2")
        );
    }
    if (app->vim_switch != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->vim_switch),
            brulion_gtk_ui_text(loc, "Vim mode toggle", "Przełącznik trybu Vim", "Vim-Modus umschalten"),
            brulion_gtk_ui_text(loc, "Enables Vim key bar backed by vim.feed", "Włącza pasek poleceń Vim", "Aktiviert die Vim-Befehlsleiste")
        );
    }
    if (app->focus_switch != NULL) {
        brulion_shell_set_a11y(
            GTK_WIDGET(app->focus_switch),
            brulion_gtk_ui_text(loc, "Focus Mode toggle", "Przełącznik trybu skupienia", "Fokusmodus umschalten"),
            brulion_gtk_ui_text(loc, "Hides navigation chrome for distraction-free writing", "Ukrywa panele nawigacji do pisania bez rozproszeń", "Blendet Navigationsleisten für ablenkungsfreies Schreiben aus")
        );
    }
    static const char *const kLocIds[3] = {"en", "pl", "de"};
    for (size_t k = 0u; k < 3u; ++k) {
        if (app->lang_buttons[k] != NULL) {
            brulion_shell_set_a11y_pressed(GTK_WIDGET(app->lang_buttons[k]), strcmp(loc, kLocIds[k]) == 0);
        }
    }
    update_i18n_preview(app);
}

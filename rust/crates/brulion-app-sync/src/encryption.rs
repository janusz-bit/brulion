//! End-to-end sync encryption setup, unlocking, and password change (`workspacesyncencryption.cpp`,
//! `docs/SYNC-ENCRYPTION.md`): PBKDF2 key derivation runs through the host's [`BackgroundRunner`],
//! never blocking the UI thread.

use std::cell::RefCell;
use std::rc::Rc;

use brulion_crypto::SecureBytes;
use brulion_sync::encryptionkeys::{
    KEY_FILE_PATH, MIN_PASSWORD_LENGTH, NewNotebook, UnlockError, change_password, create_key_file,
    is_password_acceptable, parse_recovery_key, unlock_with_password, unlock_with_recovery_key,
};
use brulion_sync::{
    GetOptions, PutOptions, Remote, WebDavClient, WebDavError, WebDavErrorCode,
    web_dav_error_code_name,
};
use brulion_tr::tr;

use crate::config::{default_folder, same_nextcloud_account};
use crate::host::{monotonic_from_runtime, post_from_runtime, run_off_thread};
use crate::types::SyncEvent;
use crate::workspace_sync::{Inner, WorkspaceSync, dav_url_for};

const README_PATH: &str = "README.txt";

fn readme_text() -> Vec<u8> {
    concat!(
        "This folder is a Brulion notebook encrypted end to end: its names and files can be read only ",
        "with the notebook's password, in Brulion 0.33 or later (docs/SYNC-ENCRYPTION.md).\n\n",
        "Ten folder to notatnik Brulionu zaszyfrowany end-to-end: jego nazwy i pliki da się odczytać ",
        "tylko hasłem notatnika, w Brulionie 0.33 lub nowszym.\n"
    )
    .as_bytes()
    .to_vec()
}

impl WorkspaceSync {
    /// Sets up end-to-end encryption on `folder`: opens an existing key file with `secret`
    /// (password or recovery key), or turns an empty/missing folder into a new encrypted notebook
    /// with `secret` as its password. Refuses folders that already hold files.
    ///
    /// Emits [`SyncEvent::EncryptionKeyMade`] + [`SyncEvent::EncryptionReady`] on success, or
    /// [`SyncEvent::EncryptionFailed`] on failure.
    pub fn set_up_encryption(
        &self,
        url: &str,
        user: &str,
        password: &str,
        folder: &str,
        secret: &str,
    ) {
        let base = dav_url_for(url, user, folder);
        let (app_password, transport, runtime) = {
            let inner = self.inner.borrow();
            let same_account =
                same_nextcloud_account(url, user, &inner.nextcloud.url, &inner.nextcloud.user);
            let app_password = if !password.is_empty() {
                password.to_owned()
            } else if same_account {
                inner.nextcloud.password.clone()
            } else {
                String::new()
            };
            (
                app_password,
                inner.transport.clone(),
                Rc::clone(&inner.runtime),
            )
        };
        if base.is_empty() || app_password.is_empty() {
            self.inner.borrow_mut().emit(SyncEvent::EncryptionFailed {
                message: tr!(
                    "brulion::shell::WorkspaceSync",
                    "Enter the server address, the user name and an app password."
                ),
            });
            return;
        }
        if secret.trim().is_empty() {
            self.inner.borrow_mut().emit(SyncEvent::EncryptionFailed {
                message: tr!(
                    "brulion::shell::WorkspaceSync",
                    "Enter the notebook's password."
                ),
            });
            return;
        }

        let post = post_from_runtime(&runtime);
        let now_ms = monotonic_from_runtime(&runtime);
        let client = Rc::new(WebDavClient::new(
            &base,
            user.trim(),
            &app_password,
            transport,
            post,
            now_ms,
        ));
        let probe_id = {
            let mut inner = self.inner.borrow_mut();
            inner.encryption_busy += 1;
            inner.emit(SyncEvent::EncryptionBusyChanged);
            inner.add_probe(Rc::clone(&client))
        };

        let weak = Rc::downgrade(&self.inner);
        let folder = folder.to_owned();
        let secret = secret.to_owned();
        client.get(
            KEY_FILE_PATH,
            GetOptions::default(),
            Box::new(move |got| {
                let Some(rc) = weak.upgrade() else {
                    return;
                };
                if !got.error.is_error() {
                    open_encrypted_folder(&rc, probe_id, folder, got.data, secret);
                } else if got.error.is(WebDavErrorCode::NotFound) {
                    make_if_empty(&rc, probe_id, folder, secret);
                } else {
                    fail_encryption(&rc, probe_id, &got.error);
                }
            }),
        );
    }

    /// Changes the password of the current encrypted folder (re-seals `.brulion/encryption.json`
    /// with `If-Match`; the recovery key and all files stay unchanged).
    ///
    /// Emits [`SyncEvent::EncryptionPasswordChanged`] or [`SyncEvent::EncryptionFailed`].
    pub fn change_encryption_password(&self, new_password: &str) {
        let (base, user, app_password, key_bytes, transport, runtime, iterations) = {
            let inner = self.inner.borrow();
            if !inner.nextcloud.is_complete()
                || !inner.nextcloud.encrypted
                || inner.nextcloud.notebook_key.is_empty()
            {
                drop(inner);
                self.inner.borrow_mut().emit(SyncEvent::EncryptionFailed {
                    message: tr!(
                        "brulion::shell::WorkspaceSync",
                        "This device holds no key of an encrypted folder."
                    ),
                });
                return;
            }
            if !is_password_acceptable(new_password) {
                drop(inner);
                self.inner.borrow_mut().emit(SyncEvent::EncryptionFailed {
                    message: tr!(
                        "brulion::shell::WorkspaceSync",
                        "The notebook's password needs at least %n character(s)."
                    )
                    .replace("%n", &MIN_PASSWORD_LENGTH.to_string()),
                });
                return;
            }
            (
                inner.current_dav_url(),
                inner.nextcloud.user.trim().to_owned(),
                inner.nextcloud.password.clone(),
                inner.nextcloud.notebook_key.clone(),
                inner.transport.clone(),
                Rc::clone(&inner.runtime),
                inner.kdf_iterations,
            )
        };

        let post = post_from_runtime(&runtime);
        let now_ms = monotonic_from_runtime(&runtime);
        let client = Rc::new(WebDavClient::new(
            &base,
            &user,
            &app_password,
            transport,
            post,
            now_ms,
        ));
        let probe_id = {
            let mut inner = self.inner.borrow_mut();
            inner.encryption_busy += 1;
            inner.emit(SyncEvent::EncryptionBusyChanged);
            inner.add_probe(Rc::clone(&client))
        };

        let weak = Rc::downgrade(&self.inner);
        let new_password = new_password.to_owned();
        client.get(
            KEY_FILE_PATH,
            GetOptions::default(),
            Box::new(move |got| {
                let Some(rc) = weak.upgrade() else {
                    return;
                };
                if got.error.is_error() {
                    fail_encryption(&rc, probe_id, &got.error);
                    return;
                }
                let background = Rc::clone(&rc.borrow().background);
                let key_file = got.data;
                let etag = got.etag;
                let weak2 = Rc::downgrade(&rc);
                run_off_thread(
                    background.as_ref(),
                    move || {
                        let key = SecureBytes::from_slice(&key_bytes);
                        change_password(&key_file, &key, &new_password, None, iterations)
                    },
                    move |changed| {
                        let Some(rc) = weak2.upgrade() else {
                            return;
                        };
                        let Some(changed) = changed else {
                            finish_encryption(&rc, probe_id);
                            rc.borrow_mut().emit(SyncEvent::EncryptionFailed {
                                message: tr!(
                                    "brulion::shell::WorkspaceSync",
                                    "This device's key does not belong to the folder's key file."
                                ),
                            });
                            return;
                        };
                        let Some(client) = rc.borrow().probe(probe_id) else {
                            return;
                        };
                        let same_version = PutOptions {
                            if_match: etag,
                            ..PutOptions::default()
                        };
                        let weak3 = Rc::downgrade(&rc);
                        client.put(
                            KEY_FILE_PATH,
                            changed,
                            same_version,
                            Box::new(move |put| {
                                let Some(rc) = weak3.upgrade() else {
                                    return;
                                };
                                if put.error.is_error() {
                                    fail_encryption(&rc, probe_id, &put.error);
                                    return;
                                }
                                finish_encryption(&rc, probe_id);
                                log::info!(
                                    target: "brulion.sync",
                                    "Nextcloud sync: the encrypted folder's password was changed"
                                );
                                rc.borrow_mut().emit(SyncEvent::EncryptionPasswordChanged);
                            }),
                        );
                    },
                );
            }),
        );
    }
}

fn make_if_empty(inner_rc: &Rc<RefCell<Inner>>, probe_id: u64, folder: String, password: String) {
    let Some(client) = inner_rc.borrow().probe(probe_id) else {
        return;
    };
    let weak = Rc::downgrade(inner_rc);
    client.list_folder(
        "",
        Box::new(move |listed| {
            let Some(rc) = weak.upgrade() else {
                return;
            };
            if listed.error.is_error() && !listed.error.is(WebDavErrorCode::NotFound) {
                fail_encryption(&rc, probe_id, &listed.error);
            } else if !listed.entries.is_empty() {
                finish_encryption(&rc, probe_id);
                rc.borrow_mut().emit(SyncEvent::EncryptionFailed {
                    message: tr!(
                        "brulion::shell::WorkspaceSync",
                        "The server folder “%1” has files already. Choose a new, empty folder for the encrypted notebook.",
                        default_folder(&folder)
                    ),
                });
            } else {
                make_encrypted_folder(&rc, probe_id, folder, password);
            }
        }),
    );
}

fn open_encrypted_folder(
    inner_rc: &Rc<RefCell<Inner>>,
    probe_id: u64,
    folder: String,
    key_file: Vec<u8>,
    secret: String,
) {
    let background = Rc::clone(&inner_rc.borrow().background);
    let weak = Rc::downgrade(inner_rc);
    run_off_thread(
        background.as_ref(),
        move || {
            // A recovery key is told by its shape; anything else is a password.
            if parse_recovery_key(&secret).is_some() {
                unlock_with_recovery_key(&key_file, &secret)
            } else {
                unlock_with_password(&key_file, &secret)
            }
        },
        move |unlocked| {
            let Some(rc) = weak.upgrade() else {
                return;
            };
            finish_encryption(&rc, probe_id);
            match unlocked.error {
                UnlockError::None => {
                    log::info!(
                        target: "brulion.sync",
                        "Nextcloud sync: the encrypted folder was opened on this device"
                    );
                    let mut inner = rc.borrow_mut();
                    inner.emit(SyncEvent::EncryptionKeyMade {
                        folder,
                        notebook_key: unlocked.notebook_key.to_vec(),
                        recovery_key: String::new(),
                    });
                    inner.emit(SyncEvent::EncryptionReady {
                        recovery_key: String::new(),
                    });
                }
                UnlockError::WrongSecret => {
                    rc.borrow_mut().emit(SyncEvent::EncryptionFailed {
                        message: tr!(
                            "brulion::shell::WorkspaceSync",
                            "The password or the recovery key does not open this notebook."
                        ),
                    });
                }
                UnlockError::UnknownVersion => {
                    rc.borrow_mut().emit(SyncEvent::EncryptionFailed {
                        message: tr!(
                            "brulion::shell::WorkspaceSync",
                            "A newer version of Brulion encrypted this folder: update the app."
                        ),
                    });
                }
                UnlockError::Malformed => {
                    rc.borrow_mut().emit(SyncEvent::EncryptionFailed {
                        message: tr!(
                            "brulion::shell::WorkspaceSync",
                            "The folder's key file cannot be read."
                        ),
                    });
                }
            }
        },
    );
}

fn make_encrypted_folder(
    inner_rc: &Rc<RefCell<Inner>>,
    probe_id: u64,
    folder: String,
    password: String,
) {
    if !is_password_acceptable(&password) {
        finish_encryption(inner_rc, probe_id);
        inner_rc.borrow_mut().emit(SyncEvent::EncryptionFailed {
            message: tr!(
                "brulion::shell::WorkspaceSync",
                "The notebook's password needs at least %n character(s)."
            )
            .replace("%n", &MIN_PASSWORD_LENGTH.to_string()),
        });
        return;
    }
    let (background, iterations) = {
        let inner = inner_rc.borrow();
        (Rc::clone(&inner.background), inner.kdf_iterations)
    };
    let weak = Rc::downgrade(inner_rc);
    run_off_thread(
        background.as_ref(),
        move || create_key_file(&password, None, iterations),
        move |made| {
            let Some(rc) = weak.upgrade() else {
                return;
            };
            let Some(made) = made else {
                finish_encryption(&rc, probe_id);
                rc.borrow_mut().emit(SyncEvent::EncryptionFailed {
                    message: tr!(
                        "brulion::shell::WorkspaceSync",
                        "The notebook's key could not be made."
                    ),
                });
                return;
            };
            let Some(client) = rc.borrow().probe(probe_id) else {
                return;
            };
            let notebook = Rc::new(made);
            let weak2 = Rc::downgrade(&rc);
            client.ensure_base(Box::new(move |error| {
                let Some(rc) = weak2.upgrade() else {
                    return;
                };
                if error.is_error() {
                    fail_encryption(&rc, probe_id, &error);
                } else {
                    put_key_file(&rc, probe_id, folder, notebook);
                }
            }));
        },
    );
}

fn put_key_file(
    inner_rc: &Rc<RefCell<Inner>>,
    probe_id: u64,
    folder: String,
    notebook: Rc<NewNotebook>,
) {
    let Some(client) = inner_rc.borrow().probe(probe_id) else {
        return;
    };
    let create_only = PutOptions {
        if_none_match: true, // another device's key file is never replaced
        ..PutOptions::default()
    };
    let weak = Rc::downgrade(inner_rc);
    client.put(
        KEY_FILE_PATH,
        notebook.key_file.clone(),
        create_only,
        Box::new(move |put| {
            let Some(rc) = weak.upgrade() else {
                return;
            };
            if put.error.is_error() {
                fail_encryption(&rc, probe_id, &put.error);
                return;
            }
            leave_moved_note(&rc, &folder);
            let Some(client) = rc.borrow().probe(probe_id) else {
                return;
            };
            let weak2 = Rc::downgrade(&rc);
            // Best effort: a note for older versions; the notebook works without it.
            client.put(
                README_PATH,
                readme_text(),
                PutOptions::default(),
                Box::new(move |_| {
                    let Some(rc) = weak2.upgrade() else {
                        return;
                    };
                    finish_encryption(&rc, probe_id);
                    log::info!(
                        target: "brulion.sync",
                        "Nextcloud sync: a new end-to-end encrypted folder was made"
                    );
                    let mut inner = rc.borrow_mut();
                    inner.emit(SyncEvent::EncryptionKeyMade {
                        folder,
                        notebook_key: notebook.notebook_key.to_vec(),
                        recovery_key: notebook.recovery_key.clone(),
                    });
                    inner.emit(SyncEvent::EncryptionReady {
                        recovery_key: notebook.recovery_key.clone(),
                    });
                }),
            );
        }),
    );
}

fn leave_moved_note(inner_rc: &Rc<RefCell<Inner>>, folder: &str) {
    // Only from a plain folder this notebook synced with, and only into another folder.
    let (base, user, password, transport, runtime, target_folder) = {
        let inner = inner_rc.borrow();
        let last_sync_valid = inner
            .scheduler
            .as_ref()
            .is_some_and(|s| s.status().last_sync.is_some());
        let target_folder = default_folder(folder);
        if !inner.nextcloud.is_complete()
            || inner.nextcloud.encrypted
            || !last_sync_valid
            || default_folder(&inner.nextcloud.folder) == target_folder
        {
            return;
        }
        (
            inner.current_dav_url(),
            inner.nextcloud.user.trim().to_owned(),
            inner.nextcloud.password.clone(),
            inner.transport.clone(),
            Rc::clone(&inner.runtime),
            target_folder,
        )
    };
    let text = format!(
        "# This notebook moved to an encrypted folder\n\n\
         Brulion now syncs this notebook end to end encrypted, in the server folder \u{201c}{target_folder}\u{201d}. \
         This folder is no longer kept up to date. On every device: open the sync settings, set the \
         folder to \u{201c}{target_folder}\u{201d}, turn on \u{201c}Encrypt on the server\u{201d} and enter the notebook's \
         password. Delete this folder on the server once no device uses it.\n\n\
         # Ten notatnik przeniesiono do zaszyfrowanego folderu\n\n\
         Brulion synchronizuje teraz ten notatnik zaszyfrowany end-to-end, w folderze \u{201e}{target_folder}\u{201d} na \
         serwerze. Ten folder nie jest już aktualizowany. Na każdym urządzeniu: otwórz ustawienia \
         synchronizacji, ustaw folder \u{201e}{target_folder}\u{201d}, włącz \u{201e}Szyfruj na serwerze\u{201d} i wpisz \
         hasło notatnika. Usuń ten folder na serwerze, gdy żadne urządzenie już z niego nie korzysta.\n"
    );
    let post = post_from_runtime(&runtime);
    let now_ms = monotonic_from_runtime(&runtime);
    let old_client = Rc::new(WebDavClient::new(
        &base, &user, &password, transport, post, now_ms,
    ));
    let probe_id = inner_rc.borrow_mut().add_probe(Rc::clone(&old_client));
    let create_only = PutOptions {
        if_none_match: true,
        ..PutOptions::default()
    };
    let weak = Rc::downgrade(inner_rc);
    old_client.put(
        "Brulion — this notebook moved to an encrypted folder.md",
        text.into_bytes(),
        create_only,
        Box::new(move |_| {
            if let Some(rc) = weak.upgrade() {
                let dropped = rc.borrow_mut().take_probe(probe_id);
                drop(dropped);
            }
        }),
    );
}

fn fail_encryption(inner_rc: &Rc<RefCell<Inner>>, probe_id: u64, error: &WebDavError) {
    finish_encryption(inner_rc, probe_id);
    let mut inner = inner_rc.borrow_mut();
    let message = inner.error_text(web_dav_error_code_name(error.code), &error.message);
    inner.emit(SyncEvent::EncryptionFailed { message });
}

fn finish_encryption(inner_rc: &Rc<RefCell<Inner>>, probe_id: u64) {
    let dropped = {
        let mut inner = inner_rc.borrow_mut();
        let dropped = inner.take_probe(probe_id);
        inner.encryption_busy -= 1;
        inner.emit(SyncEvent::EncryptionBusyChanged);
        dropped
    };
    drop(dropped);
}

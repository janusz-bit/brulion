//! Web Clipper native messaging host setup (`src/app/shell/webclippersetup.{h,cpp}`) over
//! [`brulion_clipper`]: inspects per-user and system native messaging manifests for supported
//! desktop browsers, connects found browsers to `brulion-cli` (or the app binary), and disconnects
//! user manifests while preserving system manifests.

use std::fs;
use std::path::Path;

use brulion_clipper::{
    Environment, HostSetup, NoRegistry, Os, Registry, Scope, all_browsers, browser_id,
    browser_name, current_os, default_host_program, default_host_program_in, host_state,
    install_host, uninstall_host,
};
use brulion_tr::tr;

/// One browser row shown in Settings -> Application -> Browser extension (Web Clipper).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserRow {
    pub browser_id: String,
    pub browser_name: String,
    pub found: bool,
    pub connected: bool,
    pub broken: bool,
    pub status_text: String,
}

/// Events emitted by [`WebClipperSetup`], drained with [`WebClipperSetup::take_events`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebClipperEvent {
    Changed,
}

/// Resolves the host program path named in browser manifests: `brulion-cli` next to
/// `app_file_path` if executable, otherwise `app_file_path`, passed through
/// [`default_host_program`].
pub fn resolve_host_program(app_file_path: &str, os: Os) -> String {
    let dir = Path::new(app_file_path)
        .parent()
        .and_then(|p| p.to_str())
        .unwrap_or("");
    let suffix = if os == Os::Windows {
        "brulion-cli.exe"
    } else {
        "brulion-cli"
    };
    let cli = if dir.is_empty() {
        suffix.to_owned()
    } else {
        format!("{dir}/{suffix}")
    };
    if is_executable(&cli) {
        default_host_program(&brulion_qt::clean_path(&cli))
    } else {
        default_host_program(app_file_path)
    }
}

/// Pure variant of [`resolve_host_program`] taking explicit `$APPIMAGE`, `$PATH`, and `$HOME`.
pub fn resolve_host_program_in(
    app_file_path: &str,
    os: Os,
    app_image: &str,
    path_env: &str,
    home: &str,
) -> String {
    let dir = Path::new(app_file_path)
        .parent()
        .and_then(|p| p.to_str())
        .unwrap_or("");
    let suffix = if os == Os::Windows {
        "brulion-cli.exe"
    } else {
        "brulion-cli"
    };
    let cli = if dir.is_empty() {
        suffix.to_owned()
    } else {
        format!("{dir}/{suffix}")
    };
    if is_executable(&cli) {
        default_host_program_in(&brulion_qt::clean_path(&cli), app_image, path_env, home)
    } else {
        default_host_program_in(app_file_path, app_image, path_env, home)
    }
}

fn is_executable(path: &str) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn native_separators(path: &str, os: Os) -> String {
    if os == Os::Windows {
        path.replace('/', "\\")
    } else {
        path.to_owned()
    }
}

/// UI-free controller for Web Clipper native messaging host setup.
#[derive(Debug)]
pub struct WebClipperSetup {
    os: Os,
    available: bool,
    env: Environment,
    browsers: Vec<BrowserRow>,
    connected_count: usize,
    program: String,
    message: String,
    message_is_error: bool,
    events: Vec<WebClipperEvent>,
}

impl WebClipperSetup {
    /// Creates a setup controller for the current OS using `env` and `app_file_path`.
    pub fn new(env: Environment, app_file_path: &str) -> Self {
        let os = current_os();
        let available = !cfg!(any(target_os = "android", target_arch = "wasm32"));
        let program = if available {
            resolve_host_program(app_file_path, os)
        } else {
            String::new()
        };
        let mut this = Self::with_options(os, available, env, program, &NoRegistry);
        this.events.clear();
        this
    }

    /// Creates a setup controller with explicit OS, availability, program path, and registry.
    pub fn with_options(
        os: Os,
        available: bool,
        env: Environment,
        program: impl Into<String>,
        registry: &dyn Registry,
    ) -> Self {
        let mut this = Self {
            os,
            available,
            env,
            browsers: Vec::new(),
            connected_count: 0,
            program: if available {
                program.into()
            } else {
                String::new()
            },
            message: String::new(),
            message_is_error: false,
            events: Vec::new(),
        };
        if this.available {
            this.refresh(registry);
            this.events.clear();
        }
        this
    }

    pub fn take_events(&mut self) -> Vec<WebClipperEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn available(&self) -> bool {
        self.available
    }

    pub fn browsers(&self) -> &[BrowserRow] {
        &self.browsers
    }

    pub fn browser(&self, id: &str) -> Option<&BrowserRow> {
        self.browsers.iter().find(|row| row.browser_id == id)
    }

    pub fn connected_count(&self) -> usize {
        self.connected_count
    }

    pub fn program(&self) -> &str {
        &self.program
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn message_is_error(&self) -> bool {
        self.message_is_error
    }

    /// Re-reads user and system manifests for every supported browser.
    pub fn refresh(&mut self, registry: &dyn Registry) {
        if !self.available {
            return;
        }
        let mut list = Vec::with_capacity(all_browsers().len());
        let mut connected = 0;
        for b in all_browsers() {
            let user = host_state(b, self.os, Scope::User, &self.env, &self.program, registry);
            let system = host_state(
                b,
                self.os,
                Scope::System,
                &self.env,
                &self.program,
                registry,
            );
            let shown = if user.installed { &user } else { &system };
            let is_connected = shown.installed && shown.program_exists && shown.extension_allowed;
            let broken = shown.installed && !is_connected;
            let status_text = if broken {
                tr!(
                    "brulion::shell::WebClipperSetup",
                    "Connected to a program that is gone: %1",
                    native_separators(&shown.program, self.os)
                )
            } else if user.installed {
                tr!(
                    "brulion::shell::WebClipperSetup",
                    "Its clips come to Brulion."
                )
            } else if system.installed {
                tr!(
                    "brulion::shell::WebClipperSetup",
                    "Its clips come to Brulion (set up for every user of the computer)."
                )
            } else if user.browser_found {
                tr!("brulion::shell::WebClipperSetup", "Not connected")
            } else {
                tr!("brulion::shell::WebClipperSetup", "Not installed for you")
            };
            if is_connected {
                connected += 1;
            }
            list.push(BrowserRow {
                browser_id: browser_id(b).to_owned(),
                browser_name: browser_name(b).to_owned(),
                found: user.browser_found,
                connected: is_connected,
                broken,
                status_text,
            });
        }
        self.browsers = list;
        self.connected_count = connected;
        self.events.push(WebClipperEvent::Changed);
    }

    /// Connects every browser found for the current user (plus any already installed user manifest
    /// so its program path is updated).
    pub fn connect_browsers(&mut self, registry: &mut dyn Registry) {
        if !self.available {
            return;
        }
        let setup = HostSetup {
            os: self.os,
            scope: Scope::User,
            env: self.env.clone(),
            program: self.program.clone(),
            extra_chrome_ids: Vec::new(),
            dry_run: false,
        };
        let mut done = Vec::new();
        let mut failed = Vec::new();
        for b in all_browsers() {
            let before = host_state(
                b,
                setup.os,
                Scope::User,
                &setup.env,
                &self.program,
                registry,
            );
            if !before.browser_found && !before.installed {
                continue;
            }
            let after = install_host(b, &setup, registry);
            if after.error.is_empty() {
                done.push(browser_name(b).to_owned());
            } else {
                failed.push(format!("{}: {}", browser_name(b), after.error));
            }
        }
        if !failed.is_empty() {
            self.message = tr!(
                "brulion::shell::WebClipperSetup",
                "Could not connect %1",
                failed.join("; ")
            );
            self.message_is_error = true;
        } else if done.is_empty() {
            self.message = tr!(
                "brulion::shell::WebClipperSetup",
                "No browser found for you. Install the extension in Chrome, Chromium, Brave, Edge or Firefox, or connect one with brulion-cli clip install --browser."
            );
            self.message_is_error = true;
        } else {
            self.message = tr!(
                "brulion::shell::WebClipperSetup",
                "Connected: %1. Clips from the extension now come to the notebook open in Brulion.",
                done.join(", ")
            );
            self.message_is_error = false;
        }
        self.refresh(registry);
    }

    /// Removes only the user's own manifests (system-wide manifests stay untouched).
    pub fn disconnect_browsers(&mut self, registry: &mut dyn Registry) {
        if !self.available {
            return;
        }
        let setup = HostSetup {
            os: self.os,
            scope: Scope::User,
            env: self.env.clone(),
            program: self.program.clone(),
            extra_chrome_ids: Vec::new(),
            dry_run: false,
        };
        let mut failed = Vec::new();
        for b in all_browsers() {
            let after = uninstall_host(b, &setup, &[], registry);
            if !after.error.is_empty() {
                failed.push(format!("{}: {}", browser_name(b), after.error));
            }
        }
        if failed.is_empty() {
            self.message = tr!(
                "brulion::shell::WebClipperSetup",
                "The browsers are no longer connected to Brulion."
            );
            self.message_is_error = false;
        } else {
            self.message = tr!(
                "brulion::shell::WebClipperSetup",
                "Could not disconnect %1",
                failed.join("; ")
            );
            self.message_is_error = true;
        }
        self.refresh(registry);
    }
}

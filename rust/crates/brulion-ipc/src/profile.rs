//! The app's names and its profile (`profile.h`): the organisation name decides where the settings
//! file, the app data and the single-instance socket are.
//!
//! `BRULION_PROFILE=<name>` (letters, digits, `-`, `_`; at most 32) gives a separate profile: the
//! organisation `Brulion-<name>` instead of `Brulion`. `--profile <name>` on the command line of the
//! app and of `brulion-cli` is the same (it wins). A run of the app that only tests or photographs
//! it (`--selftest-*`, `--journey`, `--screenshot`) without a home of its own gets the profile
//! `test` ([`choose_profile`]).
//!
//! Differences from the C++: the process environment is the host's (`std::env::set_var` is
//! `unsafe` in Rust 2024): [`apply_profile`] gives the choice and [`ProfileChoice::exported`] the
//! value to put into `BRULION_PROFILE`; a name with a trailing line break (`"a\n"`) is no name
//! (the C++'s `^…$` takes it: PCRE's `$` matches before a final newline).

use crate::{Environment, Platform};

/// The application name (`QCoreApplication::setApplicationName`).
pub const APPLICATION_NAME: &str = "Brulion";
/// The organisation domain.
pub const ORGANIZATION_DOMAIN: &str = "januszbit.github.io";
/// The app's id on the desktop: its `.desktop` file's name.
pub const DESKTOP_ID: &str = "io.github.januszbit.brulion";
/// The environment variable of a profile.
pub const PROFILE_VARIABLE: &str = "BRULION_PROFILE";

/// `name` can name a profile: letters, digits, `-`, `_`, 1 to 32 of them.
pub fn is_valid_profile_name(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// `organizationName()`: `Brulion`, or `Brulion-<name>` for a valid `BRULION_PROFILE`.
pub fn organization_name(environment_profile: &str) -> String {
    if is_valid_profile_name(environment_profile) {
        format!("Brulion-{environment_profile}")
    } else {
        "Brulion".to_owned()
    }
}

/// The value of `--profile <name>` / `--profile=<name>` among `arguments` (the options before a
/// lone `--open`: the files after it are no options); "" without one. The last one wins.
pub fn profile_argument(arguments: &[String]) -> String {
    let mut profile = String::new();
    let mut i = 0;
    while i < arguments.len() {
        let a = &arguments[i];
        if a == "--open" {
            break;
        }
        if a == "--profile" {
            i += 1;
            profile = arguments.get(i).cloned().unwrap_or_default();
        } else if let Some(value) = a.strip_prefix("--profile=") {
            profile = value.to_owned();
        }
        i += 1;
    }
    profile
}

/// The profile a run uses and why.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileChoice {
    /// "" = the default profile.
    pub profile: String,
    /// A test run's own `test`: nobody asked for it.
    pub implied: bool,
    /// `--profile` with a name that cannot be one (the run should not start); "" otherwise.
    pub error: String,
}

impl ProfileChoice {
    /// The value for `BRULION_PROFILE` when the choice is a profile (the programs the app starts
    /// follow it); `None` for the default profile or an error.
    pub fn exported(&self) -> Option<(&'static str, &str)> {
        (self.error.is_empty() && !self.profile.is_empty())
            .then_some((PROFILE_VARIABLE, self.profile.as_str()))
    }
}

/// The profile of a run with `arguments`: `--profile`, else `environment_profile`
/// (`BRULION_PROFILE`, when valid), else `test` for a test run whose `xdg_config_home` is unset or
/// the user's own (`home` + `/.config`), else the default.
pub fn choose_profile(
    arguments: &[String],
    environment_profile: &str,
    xdg_config_home: &str,
    home: &str,
) -> ProfileChoice {
    let mut choice = ProfileChoice::default();
    // (The options only: the files after a lone "--open" can have any name.)
    let options = match arguments.iter().position(|a| a == "--open") {
        Some(open) => &arguments[..open],
        None => arguments,
    };
    let asked = options
        .iter()
        .any(|a| a == "--profile" || a.starts_with("--profile="));
    if asked {
        let named = profile_argument(arguments);
        if is_valid_profile_name(&named) {
            choice.profile = named;
        } else {
            choice.error = format!(
                "--profile takes a name of letters, digits, \"-\" and \"_\" (at most 32): \"{named}\""
            );
        }
        return choice;
    }
    if is_valid_profile_name(environment_profile) {
        choice.profile = environment_profile.to_owned();
        return choice;
    }
    // Only tests and screenshots: never the user's own settings and recent notebooks.
    let test_run = options
        .iter()
        .any(|a| a.starts_with("--selftest") || a == "--journey" || a == "--screenshot");
    let config = brulion_qt::clean_path(xdg_config_home);
    let own_home = xdg_config_home.is_empty()
        || (!home.is_empty() && config == brulion_qt::clean_path(&format!("{home}/.config")));
    if test_run && own_home {
        choice.profile = "test".to_owned();
        choice.implied = true;
    }
    choice
}

/// `applyProfile()`'s choice for a process: [`choose_profile`] of its arguments and environment.
pub fn apply_profile(arguments: &[String], env: &ProcessEnvironment) -> ProfileChoice {
    choose_profile(arguments, &env.profile, &env.xdg_config_home, &env.home)
}

/// The three variables a profile is chosen by.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProcessEnvironment {
    /// `BRULION_PROFILE`.
    pub profile: String,
    /// `XDG_CONFIG_HOME`.
    pub xdg_config_home: String,
    /// `QDir::homePath()`.
    pub home: String,
}

impl ProcessEnvironment {
    /// From the process's own environment.
    pub fn from_process() -> ProcessEnvironment {
        let var = |name: &str| std::env::var(name).unwrap_or_default();
        ProcessEnvironment {
            profile: var(PROFILE_VARIABLE),
            xdg_config_home: var("XDG_CONFIG_HOME"),
            home: var("HOME"),
        }
    }
}

/// The app's settings file for `environment_profile`: `Brulion/Brulion.ini`, or
/// `Brulion-<name>/Brulion.ini`, in the user's config folder of the platform
/// (`QSettings(IniFormat, UserScope, organizationName(), "Brulion")`).
pub fn settings_file(platform: Platform, env: &Environment, environment_profile: &str) -> String {
    brulion_qsettings::settings_file(
        platform,
        env,
        &organization_name(environment_profile),
        APPLICATION_NAME,
    )
}

/// The app's data folder used by both the desktop app (for IPC socket/pipe key derivation) and
/// `brulion-cli`: `<base>/<org>/Brulion`, where `<org>` is [`organization_name`]`(environment_profile)`.
///
/// Keeping this in a single shared function guarantees that the Tauri desktop app and
/// `brulion-cli` derive the exact same single-instance and remote-control socket/pipe keys on
/// Linux, Windows, and macOS (including `--profile` / `BRULION_PROFILE` profiles).
pub fn app_data_dir(
    platform: Platform,
    get: impl Fn(&str) -> Option<String>,
    environment_profile: &str,
) -> String {
    let var = |name: &str| get(name).filter(|v| !v.is_empty());
    let base = match platform {
        Platform::Linux | Platform::Android => var("XDG_DATA_HOME")
            .unwrap_or_else(|| format!("{}/.local/share", var("HOME").unwrap_or_default())),
        Platform::MacOs => var("XDG_DATA_HOME").unwrap_or_else(|| {
            format!(
                "{}/Library/Application Support",
                var("HOME").unwrap_or_default()
            )
        }),
        Platform::Windows => var("XDG_DATA_HOME")
            .or_else(|| var("LOCALAPPDATA"))
            .or_else(|| var("APPDATA"))
            .unwrap_or_else(|| {
                let home = var("USERPROFILE")
                    .or_else(|| var("HOME"))
                    .unwrap_or_default();
                format!("{home}/AppData/Local")
            }),
    };
    format!(
        "{base}/{}/{APPLICATION_NAME}",
        organization_name(environment_profile)
    )
    .replace('\\', "/")
}

/// Path to the Tauri v2 desktop app's `shell-state.json` (in Tauri's `app_config_dir` for
/// [`DESKTOP_ID`]), or `None` when the environment names no home/config directory.
pub fn tauri_shell_state_path(
    platform: Platform,
    get: impl Fn(&str) -> Option<String>,
) -> Option<String> {
    let var = |name: &str| get(name).filter(|v| !v.is_empty());
    let base = match platform {
        Platform::Linux => {
            var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| format!("{h}/.config")))
        }
        Platform::MacOs => var("HOME").map(|h| format!("{h}/Library/Application Support")),
        Platform::Windows => var("APPDATA").or_else(|| {
            var("USERPROFILE")
                .or_else(|| var("HOME"))
                .map(|h| format!("{h}/AppData/Roaming"))
        }),
        Platform::Android => None,
    }?;
    let trimmed = base.replace('\\', "/");
    let trimmed = trimmed.trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    Some(format!("{trimmed}/{DESKTOP_ID}/shell-state.json"))
}

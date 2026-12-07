//! Where `QSettings(QSettings::IniFormat, QSettings::UserScope, organization, application)` keeps
//! its file, as a pure function of the platform, the environment and the two names
//! (`qsettings.cpp`'s `initDefaultPaths` and `QStandardPaths::GenericConfigLocation`).

/// The platforms Brulion runs on (the web keeps its file in the browser's file system and
/// names it itself).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Linux,
    Windows,
    Android,
    MacOs,
}

impl Platform {
    /// The platform this program was built for (`Linux` for any other Unix).
    pub fn current() -> Platform {
        if cfg!(target_os = "windows") {
            Platform::Windows
        } else if cfg!(target_os = "android") {
            Platform::Android
        } else if cfg!(target_os = "macos") {
            Platform::MacOs
        } else {
            Platform::Linux
        }
    }
}

/// The environment the paths depend on; an empty value counts as unset.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Environment {
    /// `HOME` (`QDir::homePath()`; Windows: the user's profile folder).
    pub home: Option<String>,
    /// `XDG_CONFIG_HOME` (Linux).
    pub xdg_config_home: Option<String>,
    /// `%APPDATA%` (Windows).
    pub app_data: Option<String>,
    /// `%PROGRAMDATA%` (Windows).
    pub program_data: Option<String>,
    /// The app's files folder (Android; `Context.getFilesDir()`).
    pub android_files_dir: Option<String>,
}

impl Environment {
    /// The process's own environment.
    pub fn from_process() -> Environment {
        fn var(name: &str) -> Option<String> {
            std::env::var(name).ok().filter(|v| !v.is_empty())
        }
        Environment {
            home: var("HOME").or_else(|| var("USERPROFILE")),
            xdg_config_home: var("XDG_CONFIG_HOME"),
            app_data: var("APPDATA"),
            program_data: var("PROGRAMDATA"),
            android_files_dir: None,
        }
    }
}

/// `QDir::homePath()`: `HOME` cleaned, "/" without one.
fn home_path(env: &Environment) -> String {
    match env.home.as_deref() {
        Some(home) => brulion_qt::clean_path(&home.replace('\\', "/")),
        None => "/".to_owned(),
    }
}

fn join(folder: &str, name: &str) -> String {
    if folder.ends_with('/') {
        format!("{folder}{name}")
    } else {
        format!("{folder}/{name}")
    }
}

/// `QStandardPaths::writableLocation(GenericConfigLocation)`, the user scope's folder.
pub fn user_config_folder(platform: Platform, env: &Environment) -> String {
    let home = home_path(env);
    match platform {
        Platform::Linux | Platform::MacOs => match env.xdg_config_home.as_deref() {
            Some(xdg) if platform == Platform::Linux => xdg.to_owned(),
            _ => join(&home, ".config"),
        },
        Platform::Windows => match env.app_data.as_deref() {
            Some(app_data) => app_data.replace('\\', "/"),
            None => join(&home, "AppData/Roaming"),
        },
        Platform::Android => {
            let files = env
                .android_files_dir
                .clone()
                .unwrap_or_else(|| home.clone());
            join(&files, "settings")
        }
    }
}

/// The system scope's folder (`None` where Qt has none: Android).
pub fn system_config_folder(platform: Platform, env: &Environment) -> Option<String> {
    match platform {
        Platform::Linux | Platform::MacOs => Some("/etc/xdg".to_owned()),
        Platform::Windows => env.program_data.as_deref().map(|p| p.replace('\\', "/")),
        Platform::Android => None,
    }
}

/// The files a `QSettings` of `organization` and `application` reads, first to last: the user's
/// file of the application (`<config>/<org>/<app>.ini`, the one that is written), the user's
/// file of the organization (`<config>/<org>.ini`), and the same two in the system scope. A
/// key is looked up in each in turn ([`crate::layered_value`]).
pub fn settings_files(
    platform: Platform,
    env: &Environment,
    organization: &str,
    application: &str,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut folders = vec![user_config_folder(platform, env)];
    folders.extend(system_config_folder(platform, env));
    for folder in folders {
        out.push(join(
            &join(&folder, organization),
            &format!("{application}.ini"),
        ));
        out.push(join(&folder, &format!("{organization}.ini")));
    }
    out
}

/// The file the app's settings are written to: the first of [`settings_files`].
pub fn settings_file(
    platform: Platform,
    env: &Environment,
    organization: &str,
    application: &str,
) -> String {
    join(
        &join(&user_config_folder(platform, env), organization),
        &format!("{application}.ini"),
    )
}

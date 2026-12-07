//! The native messaging host the Web Clipper talks to (`nativehost.h`, docs/CLIPPER.md
//! "Connecting the browser"): its name, the extension's ids, the host manifest a browser reads to
//! find brulion-cli, and where each browser looks for that manifest — files on Linux and macOS
//! (the user's own folder or the system's), a file named by a registry key on Windows. Pure
//! functions over an [`Environment`] (no file is read or written here, no platform `cfg`: the
//! caller says which system it runs on).

use brulion_qtjson::{Object, Value};
use brulion_util::unicode::to_lower;

/// The host's name (the manifest's file name without ".json"; the extension connects to it).
pub fn host_name() -> &'static str {
    "io.github.januszbit.brulion"
}

/// The Chromium extension's id (fixed by the public key in clipper/manifest.json).
pub fn chrome_extension_id() -> &'static str {
    "calcbkckojhmdfecpcohaangneahmkgg"
}

/// The Firefox extension's id (`browser_specific_settings.gecko.id`).
pub fn firefox_extension_id() -> &'static str {
    "brulion-clipper@januszbit.github.io"
}

/// "chrome-extension://<id>/" — what a Chromium browser passes the host as its first argument.
pub fn chrome_origin(extension_id: &str) -> String {
    format!("chrome-extension://{extension_id}/")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Browser {
    Chrome,
    Chromium,
    Brave,
    Edge,
    Firefox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Family {
    Chromium,
    Firefox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Os {
    Linux,
    MacOs,
    Windows,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    User,
    System,
}

/// Every browser, in the order commands list them.
pub fn all_browsers() -> [Browser; 5] {
    [
        Browser::Chrome,
        Browser::Chromium,
        Browser::Brave,
        Browser::Edge,
        Browser::Firefox,
    ]
}

/// "chrome", "chromium", "brave", "edge", "firefox".
pub fn browser_id(browser: Browser) -> &'static str {
    match browser {
        Browser::Chrome => "chrome",
        Browser::Chromium => "chromium",
        Browser::Brave => "brave",
        Browser::Edge => "edge",
        Browser::Firefox => "firefox",
    }
}

/// "Google Chrome", "Chromium", "Brave", "Microsoft Edge", "Firefox".
pub fn browser_name(browser: Browser) -> &'static str {
    match browser {
        Browser::Chrome => "Google Chrome",
        Browser::Chromium => "Chromium",
        Browser::Brave => "Brave",
        Browser::Edge => "Microsoft Edge",
        Browser::Firefox => "Firefox",
    }
}

pub fn parse_browser(id: &str) -> Option<Browser> {
    let id = to_lower(id);
    if let Some(b) = all_browsers().into_iter().find(|&b| id == browser_id(b)) {
        return Some(b);
    }
    match id.as_str() {
        "google-chrome" => Some(Browser::Chrome),
        "msedge" | "microsoft-edge" => Some(Browser::Edge),
        _ => None,
    }
}

pub fn family_of(browser: Browser) -> Family {
    if browser == Browser::Firefox {
        Family::Firefox
    } else {
        Family::Chromium
    }
}

/// The system this program runs on (at compile time: a build is for one system).
pub fn current_os() -> Os {
    if cfg!(windows) {
        Os::Windows
    } else if cfg!(any(target_os = "macos", target_os = "ios")) {
        Os::MacOs
    } else {
        Os::Linux
    }
}

pub fn os_id(os: Os) -> &'static str {
    match os {
        Os::Linux => "linux",
        Os::MacOs => "macos",
        Os::Windows => "windows",
    }
}

/// The host manifest for a browser family: `{name, description, path, type: "stdio",
/// allowed_origins: [chrome-extension://…/]}` (Chromium; `extra_chrome_ids` add origins, e.g. the
/// id a store gave the extension) or `{…, allowed_extensions: [id]}` (Firefox). `program` is the
/// absolute path of the program the browser starts (brulion-cli, or the AppImage).
pub fn host_manifest(family: Family, program: &str, extra_chrome_ids: &[&str]) -> Object {
    let mut o = Object::new();
    o.insert("name", host_name());
    o.insert(
        "description",
        "Brulion Web Clipper: saves web pages into a Brulion notebook",
    );
    o.insert("path", program);
    o.insert("type", "stdio");
    if family == Family::Firefox {
        o.insert(
            "allowed_extensions",
            vec![Value::from(firefox_extension_id())],
        );
        return o;
    }
    let mut origins = vec![chrome_origin(chrome_extension_id())];
    for raw in extra_chrome_ids {
        let id = to_lower(raw.trim());
        // A Chromium extension id: 32 letters a–p.
        let valid = id.chars().count() == 32 && id.chars().all(|c| ('a'..='p').contains(&c));
        let origin = chrome_origin(&id);
        if valid && !origins.contains(&origin) {
            origins.push(origin);
        }
    }
    o.insert(
        "allowed_origins",
        origins.into_iter().map(Value::from).collect::<Vec<_>>(),
    );
    o
}

/// The folders a location is computed from (absolute, with "/" separators; Windows paths with "/"
/// too, as Qt writes them).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Environment {
    /// `$HOME`, `%USERPROFILE%`.
    pub home: String,
    /// `$XDG_CONFIG_HOME` ("" = ~/.config).
    pub xdg_config_home: String,
    /// `%LOCALAPPDATA%`.
    pub local_app_data: String,
    /// `%APPDATA%`.
    pub app_data: String,
    /// `%ProgramData%`.
    pub program_data: String,
    /// The folder the system's own folders are in ("" = "/", the real ones; a test's private
    /// folder, so the machine's manifests stay out of it): /etc/… and /usr/lib/… on Linux,
    /// /Library/… on macOS. (Windows' system scope is `%ProgramData%` and the registry.)
    pub system_root: String,
}

/// Where a browser finds the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostLocation {
    pub browser: Browser,
    /// The manifest file to write.
    pub manifest_path: String,
    /// Windows: the registry key whose default value names the manifest
    /// ("HKEY_CURRENT_USER\\Software\\Google\\Chrome\\NativeMessagingHosts\\<name>"); "" elsewhere.
    pub registry_key: String,
    /// A folder that exists when the browser is installed for the user (its profiles), to
    /// install only for the browsers there are; "" when it cannot be told (system scope).
    pub browser_folder: String,
}

/// The Windows registry path of a browser's hosts (under HKCU / HKLM).
fn registry_path(browser: Browser) -> &'static str {
    match browser {
        Browser::Chrome => "Software\\Google\\Chrome\\NativeMessagingHosts",
        Browser::Chromium => "Software\\Chromium\\NativeMessagingHosts",
        Browser::Brave => "Software\\BraveSoftware\\Brave-Browser\\NativeMessagingHosts",
        Browser::Edge => "Software\\Microsoft\\Edge\\NativeMessagingHosts",
        Browser::Firefox => "Software\\Mozilla\\NativeMessagingHosts",
    }
}

fn joined(folder: &str, name: &str) -> String {
    if folder.ends_with('/') {
        format!("{folder}{name}")
    } else {
        format!("{folder}/{name}")
    }
}

/// A folder of the system (`path` absolute) under `env.system_root`.
fn system_path(env: &Environment, path: &str) -> String {
    match env.system_root.strip_suffix('/') {
        _ if env.system_root.is_empty() => path.to_owned(),
        Some(root) => format!("{root}{path}"),
        None => format!("{}{path}", env.system_root),
    }
}

/// The location for `browser` on `os` in `scope` (each family has its own manifest file on
/// Windows, where the file's folder is Brulion's own).
pub fn host_location(browser: Browser, os: Os, scope: Scope, env: &Environment) -> HostLocation {
    let mut l = HostLocation {
        browser,
        manifest_path: String::new(),
        registry_key: String::new(),
        browser_folder: String::new(),
    };
    let file = format!("{}.json", host_name());
    if os == Os::Windows {
        let root = if scope == Scope::User {
            &env.local_app_data
        } else {
            &env.program_data
        };
        let family = if family_of(browser) == Family::Firefox {
            "firefox"
        } else {
            "chromium"
        };
        l.manifest_path = joined(
            root,
            &format!("Brulion/NativeMessagingHosts/{}.{family}.json", host_name()),
        );
        l.registry_key = format!(
            "{}{}\\{}",
            if scope == Scope::User {
                "HKEY_CURRENT_USER\\"
            } else {
                "HKEY_LOCAL_MACHINE\\"
            },
            registry_path(browser),
            host_name()
        );
        if scope == Scope::User {
            l.browser_folder = match browser {
                Browser::Chrome => joined(&env.local_app_data, "Google/Chrome/User Data"),
                Browser::Chromium => joined(&env.local_app_data, "Chromium/User Data"),
                Browser::Brave => {
                    joined(&env.local_app_data, "BraveSoftware/Brave-Browser/User Data")
                }
                Browser::Edge => joined(&env.local_app_data, "Microsoft/Edge/User Data"),
                Browser::Firefox => joined(&env.app_data, "Mozilla/Firefox"),
            };
        }
        return l;
    }
    if os == Os::MacOs {
        let support = if scope == Scope::User {
            joined(&env.home, "Library/Application Support")
        } else {
            system_path(env, "/Library/Application Support")
        };
        let folder = match browser {
            Browser::Chrome => {
                if scope == Scope::User {
                    joined(&support, "Google/Chrome")
                } else {
                    system_path(env, "/Library/Google/Chrome")
                }
            }
            Browser::Chromium => joined(&support, "Chromium"),
            Browser::Brave => joined(&support, "BraveSoftware/Brave-Browser"),
            Browser::Edge => {
                if scope == Scope::User {
                    joined(&support, "Microsoft Edge")
                } else {
                    system_path(env, "/Library/Microsoft/Edge")
                }
            }
            Browser::Firefox => joined(&support, "Mozilla"),
        };
        l.manifest_path = joined(&folder, &format!("NativeMessagingHosts/{file}"));
        if scope == Scope::User {
            l.browser_folder = folder;
        }
        return l;
    }
    // Linux (and the other Unix systems these browsers run on).
    if scope == Scope::System {
        let folder = match browser {
            Browser::Chrome => "/etc/opt/chrome/native-messaging-hosts/",
            Browser::Chromium => "/etc/chromium/native-messaging-hosts/",
            Browser::Brave => "/etc/opt/brave/native-messaging-hosts/",
            Browser::Edge => "/etc/opt/edge/native-messaging-hosts/",
            Browser::Firefox => "/usr/lib/mozilla/native-messaging-hosts/",
        };
        l.manifest_path = system_path(env, &format!("{folder}{file}"));
        return l;
    }
    let config = if env.xdg_config_home.is_empty() {
        joined(&env.home, ".config")
    } else {
        env.xdg_config_home.clone()
    };
    let folder = match browser {
        Browser::Chrome => joined(&config, "google-chrome"),
        Browser::Chromium => joined(&config, "chromium"),
        Browser::Brave => joined(&config, "BraveSoftware/Brave-Browser"),
        Browser::Edge => joined(&config, "microsoft-edge"),
        Browser::Firefox => {
            l.manifest_path = joined(
                &env.home,
                &format!(".mozilla/native-messaging-hosts/{file}"),
            );
            l.browser_folder = joined(&env.home, ".mozilla");
            return l;
        }
    };
    l.manifest_path = joined(&folder, &format!("NativeMessagingHosts/{file}"));
    l.browser_folder = folder;
    l
}

/// Is this program started by a browser as the native messaging host? Chromium browsers pass the
/// extension's origin ("chrome-extension://…/", on Windows also "--parent-window=…"), Firefox the
/// manifest's path (a file named after the host) and the extension's id.
pub fn is_native_messaging_launch<S: AsRef<str>>(arguments: &[S]) -> bool {
    let Some(first) = arguments.first().map(AsRef::as_ref) else {
        return false;
    };
    if first.starts_with("chrome-extension://") {
        return arguments.len() == 1
            || (arguments.len() == 2 && arguments[1].as_ref().starts_with("--parent-window="));
    }
    // Firefox: <the manifest's path> <the extension's id>.
    if arguments.len() != 2 {
        return false;
    }
    // A Windows path, also when it is read on another system.
    let path = first.replace('\\', "/");
    let name = path.rsplit('/').next().unwrap_or_default();
    name.starts_with(host_name())
        && brulion_qt::ends_with_ignoring_case(name, ".json")
        && arguments[1].as_ref() == firefox_extension_id()
}

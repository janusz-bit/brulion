//! The host's manifests and their places (`tst_clipper`: manifests, locations, hostInstallRoundTrip,
//! hostProgramOfAnAppImage, browsers, nativeLaunch).

#![allow(clippy::type_complexity)]

use std::collections::HashMap;
use std::fs;

use brulion_clipper::{
    Browser, Environment, Family, HostSetup, NoRegistry, Os, Registry, Scope, all_browsers,
    browser_id, chrome_extension_id, default_host_program_in, family_of, host_location,
    host_manifest, host_state, install_host, is_native_messaging_launch, parse_browser,
    uninstall_host,
};
use brulion_qtjson::Value;
use proptest::prelude::*;

/// A temporary folder, removed at the end.
struct Home(std::path::PathBuf);

impl Home {
    fn new(name: &str) -> Home {
        let path =
            std::env::temp_dir().join(format!("brulion-clipper-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("temp folder");
        Home(path)
    }

    fn path(&self) -> String {
        self.0.to_str().expect("UTF-8 path").to_owned()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|a| a.iter().map(Value::to_qstring).collect())
        .unwrap_or_default()
}

#[test]
fn manifests() {
    let chromium = host_manifest(
        Family::Chromium,
        "/usr/bin/brulion-cli",
        &[
            "abcdefghijklmnopabcdefghijklmnop",
            "not-an-id",
            chrome_extension_id(),
        ],
    );
    assert_eq!(
        chromium.value("name").to_qstring(),
        "io.github.januszbit.brulion"
    );
    assert_eq!(chromium.value("type").to_qstring(), "stdio");
    assert_eq!(chromium.value("path").to_qstring(), "/usr/bin/brulion-cli");
    assert_eq!(
        strings(chromium.value("allowed_origins")),
        [
            "chrome-extension://calcbkckojhmdfecpcohaangneahmkgg/",
            "chrome-extension://abcdefghijklmnopabcdefghijklmnop/"
        ]
    );
    assert!(!chromium.contains_key("allowed_extensions"));
    let firefox = host_manifest(Family::Firefox, "C:\\Brulion\\brulion-cli.exe", &[]);
    assert_eq!(
        strings(firefox.value("allowed_extensions")),
        ["brulion-clipper@januszbit.github.io"]
    );
    assert!(!firefox.contains_key("allowed_origins"));
}

#[test]
fn locations() {
    let file = "io.github.januszbit.brulion.json";
    let (linux, mac, win) = (Os::Linux, Os::MacOs, Os::Windows);
    let (user, system) = (Scope::User, Scope::System);
    let win_file = |family: &str| {
        format!(
            "C:/Users/ja/AppData/Local/Brulion/NativeMessagingHosts/io.github.januszbit.brulion.{family}.json"
        )
    };
    // (name, os, scope, browser, manifest, registry, folder)
    let rows: Vec<(&str, Os, Scope, &str, String, String, &str)> = vec![
        (
            "linux chrome", linux, user, "chrome",
            format!("/home/ja/.config/google-chrome/NativeMessagingHosts/{file}"),
            String::new(), "/home/ja/.config/google-chrome",
        ),
        (
            "linux chromium xdg", linux, user, "chromium",
            format!("/home/ja/cfg/chromium/NativeMessagingHosts/{file}"),
            String::new(), "/home/ja/cfg/chromium",
        ),
        (
            "linux brave", linux, user, "brave",
            format!("/home/ja/.config/BraveSoftware/Brave-Browser/NativeMessagingHosts/{file}"),
            String::new(), "/home/ja/.config/BraveSoftware/Brave-Browser",
        ),
        (
            "linux edge", linux, user, "edge",
            format!("/home/ja/.config/microsoft-edge/NativeMessagingHosts/{file}"),
            String::new(), "/home/ja/.config/microsoft-edge",
        ),
        (
            "linux firefox", linux, user, "firefox",
            format!("/home/ja/.mozilla/native-messaging-hosts/{file}"),
            String::new(), "/home/ja/.mozilla",
        ),
        (
            "linux system chrome", linux, system, "chrome",
            format!("/etc/opt/chrome/native-messaging-hosts/{file}"), String::new(), "",
        ),
        (
            "linux system chromium", linux, system, "chromium",
            format!("/etc/chromium/native-messaging-hosts/{file}"), String::new(), "",
        ),
        (
            "linux system edge", linux, system, "edge",
            format!("/etc/opt/edge/native-messaging-hosts/{file}"), String::new(), "",
        ),
        (
            "linux system firefox", linux, system, "firefox",
            format!("/usr/lib/mozilla/native-messaging-hosts/{file}"), String::new(), "",
        ),
        // A private folder for the system's (Environment::system_root, a test's), also with a "/".
        (
            "linux system chromium root", linux, system, "chromium",
            format!("/tmp/ąę/etc/chromium/native-messaging-hosts/{file}"), String::new(), "",
        ),
        (
            "linux system firefox root/", linux, system, "firefox",
            format!("/tmp/ąę/usr/lib/mozilla/native-messaging-hosts/{file}"), String::new(), "",
        ),
        (
            "linux chrome root", linux, user, "chrome",
            format!("/home/ja/.config/google-chrome/NativeMessagingHosts/{file}"),
            String::new(), "/home/ja/.config/google-chrome",
        ),
        (
            "mac chrome", mac, user, "chrome",
            format!("/Users/ja/Library/Application Support/Google/Chrome/NativeMessagingHosts/{file}"),
            String::new(), "/Users/ja/Library/Application Support/Google/Chrome",
        ),
        (
            "mac firefox", mac, user, "firefox",
            format!("/Users/ja/Library/Application Support/Mozilla/NativeMessagingHosts/{file}"),
            String::new(), "/Users/ja/Library/Application Support/Mozilla",
        ),
        (
            "mac system chrome", mac, system, "chrome",
            format!("/Library/Google/Chrome/NativeMessagingHosts/{file}"), String::new(), "",
        ),
        (
            "mac system edge", mac, system, "edge",
            format!("/Library/Microsoft/Edge/NativeMessagingHosts/{file}"), String::new(), "",
        ),
        (
            "mac system chrome root", mac, system, "chrome",
            format!("/tmp/ąę/Library/Google/Chrome/NativeMessagingHosts/{file}"), String::new(), "",
        ),
        (
            "mac system chromium root", mac, system, "chromium",
            format!("/tmp/ąę/Library/Application Support/Chromium/NativeMessagingHosts/{file}"),
            String::new(), "",
        ),
        (
            "windows chrome", win, user, "chrome", win_file("chromium"),
            "HKEY_CURRENT_USER\\Software\\Google\\Chrome\\NativeMessagingHosts\\io.github.januszbit.brulion".into(),
            "C:/Users/ja/AppData/Local/Google/Chrome/User Data",
        ),
        (
            "windows edge", win, user, "edge", win_file("chromium"),
            "HKEY_CURRENT_USER\\Software\\Microsoft\\Edge\\NativeMessagingHosts\\io.github.januszbit.brulion".into(),
            "C:/Users/ja/AppData/Local/Microsoft/Edge/User Data",
        ),
        (
            "windows brave", win, user, "brave", win_file("chromium"),
            "HKEY_CURRENT_USER\\Software\\BraveSoftware\\Brave-Browser\\NativeMessagingHosts\\io.github.januszbit.brulion".into(),
            "C:/Users/ja/AppData/Local/BraveSoftware/Brave-Browser/User Data",
        ),
        (
            "windows firefox", win, user, "firefox", win_file("firefox"),
            "HKEY_CURRENT_USER\\Software\\Mozilla\\NativeMessagingHosts\\io.github.januszbit.brulion".into(),
            "C:/Users/ja/AppData/Roaming/Mozilla/Firefox",
        ),
        (
            "windows system chromium", win, system, "chromium",
            "C:/ProgramData/Brulion/NativeMessagingHosts/io.github.januszbit.brulion.chromium.json".into(),
            "HKEY_LOCAL_MACHINE\\Software\\Chromium\\NativeMessagingHosts\\io.github.januszbit.brulion".into(),
            "",
        ),
    ];
    for (tag, os, scope, browser, manifest, registry, folder) in rows {
        let mut env = Environment::default();
        match os {
            Os::MacOs => env.home = "/Users/ja".into(),
            Os::Windows => {
                env.home = "C:/Users/ja".into();
                env.local_app_data = "C:/Users/ja/AppData/Local".into();
                env.app_data = "C:/Users/ja/AppData/Roaming".into();
                env.program_data = "C:/ProgramData".into();
            }
            Os::Linux => {
                env.home = "/home/ja".into();
                if tag == "linux chromium xdg" {
                    env.xdg_config_home = "/home/ja/cfg".into();
                }
            }
        }
        // (The user's folders never move with it.)
        if tag.ends_with(" root") {
            env.system_root = "/tmp/ąę".into();
        } else if tag.ends_with(" root/") {
            env.system_root = "/tmp/ąę/".into();
        }
        let b = parse_browser(browser).expect("a browser");
        let l = host_location(b, os, scope, &env);
        assert_eq!(l.manifest_path, manifest, "{tag}");
        assert_eq!(l.registry_key, registry, "{tag}");
        assert_eq!(l.browser_folder, folder, "{tag}");
    }
}

/// A registry in memory (Windows'): keys with their default value.
#[derive(Debug, Default)]
struct FakeRegistry {
    keys: HashMap<String, String>,
}

impl Registry for FakeRegistry {
    fn has_default(&self, key: &str) -> bool {
        self.keys.contains_key(key)
    }

    fn set_default(&mut self, key: &str, value: &str) -> bool {
        self.keys.insert(key.to_owned(), value.to_owned());
        true
    }

    fn remove_key(&mut self, key: &str) {
        self.keys.remove(key);
    }
}

#[test]
fn host_install_round_trip() {
    let home = Home::new("install");
    let env = Environment {
        home: home.path(),
        ..Environment::default()
    };
    let program = std::env::current_exe()
        .expect("this program")
        .to_str()
        .expect("UTF-8")
        .to_owned();
    let mut setup = HostSetup {
        os: Os::Linux,
        env: env.clone(),
        program: program.clone(),
        ..HostSetup::default()
    };
    let none = &mut NoRegistry;
    // No profile folder: the browser is not there for this user.
    let mut s = host_state(
        Browser::Chromium,
        Os::Linux,
        Scope::User,
        &env,
        &program,
        none,
    );
    assert!(!s.browser_found);
    assert!(!s.installed);
    fs::create_dir_all(format!("{}/.config/chromium", home.path())).expect("profile folder");
    assert!(
        host_state(
            Browser::Chromium,
            Os::Linux,
            Scope::User,
            &env,
            &program,
            none
        )
        .browser_found
    );

    // A dry run writes nothing.
    setup.dry_run = true;
    assert!(!install_host(Browser::Chromium, &setup, none).installed);
    assert!(!std::path::Path::new(&s.location.manifest_path).exists());
    setup.dry_run = false;

    s = install_host(Browser::Chromium, &setup, none);
    assert!(s.error.is_empty(), "{}", s.error);
    assert!(s.installed);
    assert!(s.program_exists);
    assert!(s.this_program);
    assert!(s.extension_allowed);
    assert_eq!(s.program, program);
    let manifest = fs::read_to_string(&s.location.manifest_path).expect("the manifest");
    assert!(
        manifest.starts_with("{\n    \"allowed_origins\": ["),
        "{manifest}"
    );
    assert!(manifest.ends_with("}\n"));
    let firefox = install_host(Browser::Firefox, &setup, none);
    assert!(firefox.installed && firefox.extension_allowed);
    // Another program's manifest is not Brulion's: never counted, never removed.
    let foreign = format!(
        "{}/.mozilla/native-messaging-hosts/org.example.x.json",
        home.path()
    );
    fs::write(&foreign, r#"{"name":"org.example.x","path":"/bin/true"}"#).expect("foreign");
    // A file of Brulion's name that is not its manifest stays too.
    let imposter = format!(
        "{}/.config/google-chrome/NativeMessagingHosts/io.github.januszbit.brulion.json",
        home.path()
    );
    fs::create_dir_all(std::path::Path::new(&imposter).parent().expect("folder")).expect("folder");
    fs::write(&imposter, r#"{"name":"someone.else"}"#).expect("imposter");
    assert!(
        !host_state(
            Browser::Chrome,
            Os::Linux,
            Scope::User,
            &env,
            &program,
            none
        )
        .installed
    );

    assert!(!uninstall_host(Browser::Chromium, &setup, &[], none).installed);
    assert!(!uninstall_host(Browser::Firefox, &setup, &[], none).installed);
    assert!(
        uninstall_host(Browser::Chrome, &setup, &[], none)
            .error
            .is_empty()
    );
    assert!(!std::path::Path::new(&s.location.manifest_path).exists());
    assert!(!std::path::Path::new(&firefox.location.manifest_path).exists());
    assert!(std::path::Path::new(&foreign).exists());
    assert!(std::path::Path::new(&imposter).exists());

    // A manifest naming a program that is gone.
    setup.program = format!("{}/gone/brulion-cli", home.path());
    s = install_host(Browser::Chromium, &setup, none);
    assert!(s.installed);
    assert!(!s.program_exists);
    assert!(!s.this_program);
}

#[test]
fn windows_hosts_are_named_by_their_registry_key() {
    let home = Home::new("windows");
    let env = Environment {
        home: home.path(),
        local_app_data: format!("{}/AppData/Local", home.path()),
        app_data: format!("{}/AppData/Roaming", home.path()),
        ..Environment::default()
    };
    let setup = HostSetup {
        os: Os::Windows,
        env: env.clone(),
        program: "/bin/sh".into(),
        ..HostSetup::default()
    };
    let mut registry = FakeRegistry::default();
    let chrome = install_host(Browser::Chrome, &setup, &mut registry);
    assert!(chrome.error.is_empty(), "{}", chrome.error);
    assert!(chrome.installed);
    assert_eq!(registry.keys.len(), 1);
    let brave = install_host(Browser::Brave, &setup, &mut registry);
    assert!(brave.installed);
    assert_eq!(registry.keys.len(), 2);
    // Both Chromium browsers share one file: it goes with the last of them.
    let both = [Browser::Chrome, Browser::Brave];
    assert!(!uninstall_host(Browser::Chrome, &setup, &both, &mut registry).installed);
    assert!(std::path::Path::new(&chrome.location.manifest_path).exists());
    assert!(
        uninstall_host(Browser::Brave, &setup, &[Browser::Brave], &mut registry)
            .error
            .is_empty()
    );
    assert!(!std::path::Path::new(&chrome.location.manifest_path).exists());
    assert!(registry.keys.is_empty());
    // Without its registry key a manifest is no installation.
    let again = install_host(Browser::Chrome, &setup, &mut registry);
    assert!(again.installed);
    registry.keys.clear();
    assert!(
        !host_state(
            Browser::Chrome,
            Os::Windows,
            Scope::User,
            &env,
            "/bin/sh",
            &registry
        )
        .installed
    );
}

#[test]
fn host_program_of_an_app_image() {
    let home = Home::new("appimage");
    let app_image = format!("{}/Brulion-x86_64.AppImage", home.path());
    fs::write(&app_image, b"").expect("file");
    assert_eq!(
        default_host_program_in(
            "/tmp/.mount_x/usr/bin/brulion",
            &app_image,
            "",
            &home.path()
        ),
        app_image
    );
    assert_eq!(
        default_host_program_in("/usr/bin/brulion-cli", "", "/usr/bin", &home.path()),
        "/usr/bin/brulion-cli"
    );
    // An AppImage that is gone is none.
    assert_eq!(
        default_host_program_in(
            "/usr/bin/brulion-cli",
            &format!("{}/gone.AppImage", home.path()),
            "",
            &home.path()
        ),
        "/usr/bin/brulion-cli"
    );
}

#[test]
fn browsers() {
    assert_eq!(all_browsers().len(), 5);
    for b in all_browsers() {
        assert_eq!(parse_browser(browser_id(b)), Some(b));
    }
    assert_eq!(parse_browser("Google-Chrome"), Some(Browser::Chrome));
    assert_eq!(parse_browser("msedge"), Some(Browser::Edge));
    assert_eq!(parse_browser("opera"), None);
    assert_eq!(family_of(Browser::Brave), Family::Chromium);
    assert_eq!(family_of(Browser::Firefox), Family::Firefox);
}

#[test]
fn native_launch() {
    let rows: Vec<(&str, Vec<&str>, bool)> = vec![
        (
            "chrome",
            vec!["chrome-extension://calcbkckojhmdfecpcohaangneahmkgg/"],
            true,
        ),
        (
            "chrome on windows",
            vec![
                "chrome-extension://calcbkckojhmdfecpcohaangneahmkgg/",
                "--parent-window=1234",
            ],
            true,
        ),
        (
            "firefox",
            vec![
                "/home/ja/.mozilla/native-messaging-hosts/io.github.januszbit.brulion.json",
                "brulion-clipper@januszbit.github.io",
            ],
            true,
        ),
        (
            "firefox on windows",
            vec![
                "C:\\Users\\ja\\AppData\\Local\\Brulion\\NativeMessagingHosts\\io.github.januszbit.brulion.firefox.json",
                "brulion-clipper@januszbit.github.io",
            ],
            true,
        ),
        (
            "another extension",
            vec!["/x/other.json", "brulion-clipper@januszbit.github.io"],
            false,
        ),
        (
            "another id",
            vec!["/x/io.github.januszbit.brulion.json", "evil@example.com"],
            false,
        ),
        ("a command", vec!["page", "list"], false),
        (
            "chrome with more",
            vec!["chrome-extension://x/", "page", "delete"],
            false,
        ),
        ("nothing", vec![], false),
    ];
    for (name, arguments, host) in rows {
        assert_eq!(is_native_messaging_launch(&arguments), host, "{name}");
    }
}

proptest! {
    /// No place of a manifest depends on anything but the environment given; paths never
    /// double a slash.
    #[test]
    fn locations_are_absolute_and_tidy(
        home in "/[a-z]{1,8}(/[a-ząę]{1,6}){0,3}/?",
        root in prop::sample::select(vec!["", "/", "/tmp/x", "/tmp/x/"]),
    ) {
        let env = Environment {
            home: home.trim_end_matches('/').to_owned(),
            system_root: root.to_owned(),
            ..Environment::default()
        };
        for os in [Os::Linux, Os::MacOs] {
            for scope in [Scope::User, Scope::System] {
                for b in all_browsers() {
                    let l = host_location(b, os, scope, &env);
                    prop_assert!(l.manifest_path.starts_with('/'));
                    prop_assert!(!l.manifest_path.contains("//"));
                    prop_assert!(l.manifest_path.ends_with(".json"));
                }
            }
        }
    }
}

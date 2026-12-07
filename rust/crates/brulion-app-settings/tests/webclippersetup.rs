//! Port of `tests/app/shell/tst_webclippersetup.cpp`: inspecting per-user and system native
//! messaging manifests in an isolated home/system root, connecting found browsers, detecting
//! broken manifests, disconnecting only user manifests while preserving system manifests,
//! handling no browsers found, and unavailable (non-desktop) mode.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use brulion_app_settings::{WebClipperEvent, WebClipperSetup, resolve_host_program_in};
use brulion_clipper::{
    Browser, Environment, NoRegistry, Os, Scope, chrome_extension_id, chrome_origin, host_location,
};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "brulion-clipper-setup-{label}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path_str(&self) -> String {
        self.path.to_string_lossy().replace('\\', "/")
    }

    fn join(&self, rel: &str) -> String {
        self.path.join(rel).to_string_lossy().replace('\\', "/")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn write_manifest(path: &str, program: &str) {
    let p = Path::new(path);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).expect("create manifest dir");
    }
    let mut obj = Object::new();
    obj.insert("name", "io.github.januszbit.brulion");
    obj.insert("path", program);
    obj.insert("type", "stdio");
    obj.insert(
        "allowed_origins",
        vec![Value::from(chrome_origin(chrome_extension_id()))],
    );
    let json = to_json(&Value::Object(obj), JsonFormat::Indented);
    fs::write(p, json.as_bytes()).expect("write manifest");
}

fn make_executable(path: &str) {
    let p = Path::new(path);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).expect("mkdir");
    }
    fs::write(p, "#!/bin/sh\n").expect("write dummy exe");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(p, fs::Permissions::from_mode(0o755)).expect("chmod +x");
    }
}

fn linux_env(home: &TempDir) -> Environment {
    Environment {
        home: home.path_str(),
        xdg_config_home: String::new(),
        local_app_data: String::new(),
        app_data: String::new(),
        program_data: String::new(),
        system_root: home.join("system"),
    }
}

#[test]
fn connect_and_disconnect() {
    let home = TempDir::new("connect");
    fs::create_dir_all(home.join(".config/chromium")).expect("mkdir chromium");
    let exe = home.join("bin/brulion");
    make_executable(&exe);
    let env = linux_env(&home);
    let program = resolve_host_program_in(&exe, Os::Linux, "", "", &env.home);
    assert_eq!(program, exe);

    let mut reg = NoRegistry;
    let mut setup = WebClipperSetup::with_options(Os::Linux, true, env, program, &reg);
    assert!(setup.available());
    assert_eq!(setup.program(), exe);
    assert_eq!(setup.browsers().len(), 5);

    let chromium = setup.browser("chromium").expect("chromium row");
    assert_eq!(chromium.browser_name, "Chromium");
    assert!(chromium.found);
    assert!(!chromium.connected);
    assert!(!setup.browser("firefox").unwrap().found);
    assert_eq!(setup.connected_count(), 0);

    setup.connect_browsers(&mut reg);
    assert!(setup.take_events().contains(&WebClipperEvent::Changed));
    assert!(!setup.message_is_error());
    assert!(setup.message().contains("Chromium"));
    assert_eq!(setup.connected_count(), 1);

    let chromium = setup.browser("chromium").unwrap();
    assert!(chromium.connected);
    assert!(!chromium.broken);
    assert_eq!(chromium.status_text, "Its clips come to Brulion.");

    let manifest =
        home.join(".config/chromium/NativeMessagingHosts/io.github.januszbit.brulion.json");
    let raw = fs::read(&manifest).expect("read manifest");
    let parsed = parse(&raw).expect("valid json");
    assert_eq!(parsed.get("path").to_qstring(), setup.program());
    assert!(!Path::new(&home.join(".mozilla")).exists());

    // Broken manifest pointing to a nonexistent program.
    write_manifest(&manifest, "/nonexistent/brulion-cli");
    setup.refresh(&reg);
    let chromium = setup.browser("chromium").unwrap();
    assert!(chromium.broken);
    assert!(!chromium.connected);
    assert!(chromium.status_text.contains("/nonexistent/brulion-cli"));
    assert_eq!(setup.connected_count(), 0);

    // Disconnect removes user manifest.
    setup.disconnect_browsers(&mut reg);
    assert!(!setup.message_is_error());
    assert!(!Path::new(&manifest).exists());
    assert_eq!(setup.connected_count(), 0);
}

#[test]
fn system_manifest_stays_untouched() {
    let home = TempDir::new("system");
    fs::create_dir_all(home.join(".config/chromium")).expect("mkdir chromium");
    let exe = home.join("bin/brulion");
    make_executable(&exe);
    let env = linux_env(&home);

    let system = host_location(Browser::Chromium, Os::Linux, Scope::System, &env).manifest_path;
    assert_eq!(
        system,
        format!(
            "{}/etc/chromium/native-messaging-hosts/io.github.januszbit.brulion.json",
            env.system_root
        )
    );
    write_manifest(&system, &exe);

    let mut reg = NoRegistry;
    let mut setup = WebClipperSetup::with_options(Os::Linux, true, env, &exe, &reg);
    let chromium = setup.browser("chromium").unwrap();
    assert!(chromium.connected);
    assert!(!chromium.broken);
    assert_eq!(
        chromium.status_text,
        "Its clips come to Brulion (set up for every user of the computer)."
    );
    assert_eq!(setup.connected_count(), 1);
    assert!(!setup.browser("chrome").unwrap().connected);

    setup.disconnect_browsers(&mut reg);
    assert!(!setup.message_is_error());
    assert!(Path::new(&system).exists());
    assert!(setup.browser("chromium").unwrap().connected);
    assert_eq!(setup.connected_count(), 1);
}

#[test]
fn no_browsers_found_and_unavailable_and_cli_beside_app() {
    let home = TempDir::new("none");
    let app = home.join("bin/brulion");
    let cli = home.join("bin/brulion-cli");
    make_executable(&app);
    make_executable(&cli);
    let env = linux_env(&home);

    // Prefers executable brulion-cli sitting next to the app binary.
    assert_eq!(
        resolve_host_program_in(&app, Os::Linux, "", "", &env.home),
        cli
    );

    let mut reg = NoRegistry;
    let mut setup = WebClipperSetup::with_options(Os::Linux, true, env.clone(), &cli, &reg);
    setup.connect_browsers(&mut reg);
    assert!(setup.message_is_error());
    assert!(setup.message().contains("No browser found"));
    assert_eq!(setup.connected_count(), 0);

    // Unavailable on non-desktop platforms (Android / WASM): does nothing.
    let mut mobile = WebClipperSetup::with_options(Os::Linux, false, env, &cli, &reg);
    assert!(!mobile.available());
    assert!(mobile.browsers().is_empty());
    assert_eq!(mobile.program(), "");
    mobile.refresh(&reg);
    mobile.connect_browsers(&mut reg);
    mobile.disconnect_browsers(&mut reg);
    assert!(mobile.take_events().is_empty());
}

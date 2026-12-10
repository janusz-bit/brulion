//! The app's profile (tst_ipc_profile).

#![allow(clippy::type_complexity)]

use brulion_ipc::profile::{ProcessEnvironment, settings_file};
use brulion_ipc::{
    Environment, Platform, apply_profile, choose_profile, is_valid_profile_name, organization_name,
    profile_argument,
};

fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn names_are_valid_or_not() {
    let rows: &[(&str, String, bool)] = &[
        ("letters", "test".into(), true),
        ("digits, dash, underscore", "shell-desktop_2".into(), true),
        ("32", "a".repeat(32), true),
        ("33", "a".repeat(33), false),
        ("empty", String::new(), false),
        ("diacritics", "żółw".into(), false),
        ("slash", "../Brulion".into(), false),
        ("space", "mój profil".into(), false),
        // The C++'s `^…$` takes a final line break (PCRE's `$`); here it is no name.
        ("a final newline", "test\n".into(), false),
    ];
    for (name, text, valid) in rows {
        assert_eq!(is_valid_profile_name(text), *valid, "{name}");
    }
}

#[test]
fn the_profile_argument_is_read() {
    let rows: &[(&str, Vec<String>, &str)] = &[
        ("none", args(&["--onboarding"]), ""),
        (
            "separate value",
            args(&["--profile", "zrzuty", "--demo"]),
            "zrzuty",
        ),
        ("with equals", args(&["--profile=zrzuty"]), "zrzuty"),
        (
            "the last wins",
            args(&["--profile=a", "--profile", "b"]),
            "b",
        ),
        ("no value", args(&["--profile"]), ""),
        (
            "a file after --open",
            args(&["--open", "--profile", "x"]),
            "",
        ),
    ];
    for (name, arguments, profile) in rows {
        assert_eq!(profile_argument(arguments), *profile, "{name}");
    }
}

#[test]
fn a_profile_is_chosen() {
    let selftest = args(&["--demo", "--selftest-shell"]);
    // (name, arguments, environment, xdgConfigHome, profile, implied, error)
    let rows: Vec<(&str, Vec<String>, &str, &str, &str, bool, bool)> = vec![
        (
            "a normal run",
            args(&["--vault", "/home/ala/Notatki"]),
            "",
            "",
            "",
            false,
            false,
        ),
        (
            "a self-test by hand",
            selftest.clone(),
            "",
            "",
            "test",
            true,
            false,
        ),
        (
            "the journey by hand",
            args(&["--journey", "/tmp/j"]),
            "",
            "",
            "test",
            true,
            false,
        ),
        (
            "a screenshot by hand",
            args(&["--screenshot", "/tmp/a.png"]),
            "",
            "",
            "test",
            true,
            false,
        ),
        (
            "XDG_CONFIG_HOME is the user's own",
            selftest.clone(),
            "",
            "/home/ala/.config/",
            "test",
            true,
            false,
        ),
        (
            "ctest: a home of its own",
            selftest.clone(),
            "",
            "/build/tests/home/config",
            "",
            false,
            false,
        ),
        (
            "Windows ctest: BRULION_PROFILE",
            selftest,
            "test-shell-desktop",
            "",
            "test-shell-desktop",
            false,
            false,
        ),
        (
            "--profile wins",
            args(&["--profile", "zrzuty", "--screenshot", "a.png"]),
            "inny",
            "",
            "zrzuty",
            false,
            false,
        ),
        (
            "a bad --profile",
            args(&["--profile", "../Brulion"]),
            "",
            "",
            "",
            false,
            true,
        ),
        (
            "--profile without a name",
            args(&["--profile"]),
            "",
            "",
            "",
            false,
            true,
        ),
        (
            "a bad variable is the default",
            args(&[]),
            "mój profil",
            "",
            "",
            false,
            false,
        ),
        (
            "a file called --profile",
            args(&["--open", "--profile", "--screenshot"]),
            "",
            "",
            "",
            false,
            false,
        ),
        (
            "remote control is no test run",
            args(&["--remote-control", "--now", "x"]),
            "",
            "",
            "",
            false,
            false,
        ),
    ];
    for (name, arguments, environment, xdg, profile, implied, error) in rows {
        let choice = choose_profile(&arguments, environment, xdg, "/home/ala");
        assert_eq!(choice.profile, profile, "{name}");
        assert_eq!(choice.implied, implied, "{name}");
        assert_eq!(!choice.error.is_empty(), error, "{name}");
    }
}

#[test]
fn a_bad_profile_says_what_it_takes() {
    let choice = choose_profile(&args(&["--profile=../x"]), "", "", "/home/ala");
    assert_eq!(
        choice.error,
        "--profile takes a name of letters, digits, \"-\" and \"_\" (at most 32): \"../x\""
    );
}

#[test]
fn the_choice_is_exported_and_names_the_organization() {
    let env = ProcessEnvironment::default();
    let choice = apply_profile(&args(&["--profile=zrzuty"]), &env);
    assert_eq!(choice.profile, "zrzuty");
    assert_eq!(choice.exported(), Some(("BRULION_PROFILE", "zrzuty")));
    assert_eq!(organization_name("zrzuty"), "Brulion-zrzuty");
    assert_eq!(organization_name(""), "Brulion");
    assert_eq!(organization_name("mój profil"), "Brulion");
    assert_eq!(apply_profile(&args(&[]), &env).exported(), None);
    assert_eq!(apply_profile(&args(&["--profile"]), &env).exported(), None);
}

#[test]
fn the_settings_file_follows_the_profile() {
    let env = Environment {
        home: Some("/home/ala".into()),
        ..Environment::default()
    };
    assert_eq!(
        settings_file(Platform::Linux, &env, ""),
        "/home/ala/.config/Brulion/Brulion.ini"
    );
    assert_eq!(
        settings_file(Platform::Linux, &env, "zrzuty"),
        "/home/ala/.config/Brulion-zrzuty/Brulion.ini"
    );
    assert_eq!(
        settings_file(Platform::Linux, &env, "../x"),
        "/home/ala/.config/Brulion/Brulion.ini"
    );
}

#[test]
fn app_data_dir_agrees_across_platforms_and_profiles() {
    use brulion_ipc::instance::{key_for, runtime_folder_for, single_instance_key};
    use brulion_ipc::{app_data_dir, tauri_shell_state_path};

    // Linux with XDG_DATA_HOME vs HOME fallback
    let xdg_env = |k: &str| match k {
        "HOME" => Some("/home/ala".to_owned()),
        "XDG_DATA_HOME" => Some("/tmp/iso/data".to_owned()),
        "XDG_CONFIG_HOME" => Some("/tmp/iso/config".to_owned()),
        "XDG_RUNTIME_DIR" => Some("/tmp/iso/run".to_owned()),
        _ => None,
    };
    assert_eq!(
        app_data_dir(Platform::Linux, xdg_env, ""),
        "/tmp/iso/data/Brulion/Brulion"
    );
    assert_eq!(
        app_data_dir(Platform::Linux, xdg_env, "praca"),
        "/tmp/iso/data/Brulion-praca/Brulion"
    );
    assert_eq!(
        tauri_shell_state_path(Platform::Linux, xdg_env).as_deref(),
        Some("/tmp/iso/config/io.github.januszbit.brulion/shell-state.json")
    );
    let key_default = single_instance_key(Platform::Linux, xdg_env, "");
    let key_profile = single_instance_key(Platform::Linux, xdg_env, "praca");
    assert_eq!(
        key_default,
        key_for("/tmp/iso/data/Brulion/Brulion", "/tmp/iso/run")
    );
    assert_ne!(key_default, key_profile);

    // Linux HOME fallback
    let home_only = |k: &str| match k {
        "HOME" => Some("/home/ala".to_owned()),
        _ => None,
    };
    assert_eq!(
        app_data_dir(Platform::Linux, home_only, ""),
        "/home/ala/.local/share/Brulion/Brulion"
    );
    assert_eq!(
        tauri_shell_state_path(Platform::Linux, home_only).as_deref(),
        Some("/home/ala/.config/io.github.januszbit.brulion/shell-state.json")
    );
    assert_eq!(runtime_folder_for(Platform::Linux, home_only), "");

    // macOS: Application Support + TMPDIR runtime fallback
    let mac_env = |k: &str| match k {
        "HOME" => Some("/Users/ala".to_owned()),
        "TMPDIR" => Some("/var/folders/xx/abc/T/".to_owned()),
        _ => None,
    };
    assert_eq!(
        app_data_dir(Platform::MacOs, mac_env, ""),
        "/Users/ala/Library/Application Support/Brulion/Brulion"
    );
    assert_eq!(
        app_data_dir(Platform::MacOs, mac_env, "test"),
        "/Users/ala/Library/Application Support/Brulion-test/Brulion"
    );
    assert_eq!(
        tauri_shell_state_path(Platform::MacOs, mac_env).as_deref(),
        Some("/Users/ala/Library/Application Support/io.github.januszbit.brulion/shell-state.json")
    );
    assert_eq!(
        runtime_folder_for(Platform::MacOs, mac_env),
        "/var/folders/xx/abc/T/"
    );

    // Windows: LOCALAPPDATA / APPDATA / USERPROFILE
    let win_env = |k: &str| match k {
        "USERPROFILE" => Some(r"C:\Users\Ala".to_owned()),
        "LOCALAPPDATA" => Some(r"C:\Users\Ala\AppData\Local".to_owned()),
        "APPDATA" => Some(r"C:\Users\Ala\AppData\Roaming".to_owned()),
        _ => None,
    };
    assert_eq!(
        app_data_dir(Platform::Windows, win_env, ""),
        "C:/Users/Ala/AppData/Local/Brulion/Brulion"
    );
    assert_eq!(
        app_data_dir(Platform::Windows, win_env, "dev"),
        "C:/Users/Ala/AppData/Local/Brulion-dev/Brulion"
    );
    assert_eq!(
        tauri_shell_state_path(Platform::Windows, win_env).as_deref(),
        Some("C:/Users/Ala/AppData/Roaming/io.github.januszbit.brulion/shell-state.json")
    );

    // Explicit BRULION_APP_INSTANCE overrides key derivation
    let override_env = |k: &str| match k {
        "BRULION_APP_INSTANCE" => Some("  /tmp/x/key  ".to_owned()),
        "XDG_DATA_HOME" => Some("/tmp/iso/data".to_owned()),
        "XDG_RUNTIME_DIR" => Some("/tmp/iso/run".to_owned()),
        _ => None,
    };
    assert_eq!(
        single_instance_key(Platform::Linux, override_env, ""),
        "/tmp/x/key"
    );
}

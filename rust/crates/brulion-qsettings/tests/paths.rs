//! The settings file's place.

use brulion_qsettings::{Environment, Platform, settings_file, settings_files};

fn env(home: Option<&str>) -> Environment {
    Environment {
        home: home.map(str::to_owned),
        ..Environment::default()
    }
}

#[test]
fn linux_keeps_it_in_the_config_folder() {
    let e = env(Some("/home/jan"));
    assert_eq!(
        settings_file(Platform::Linux, &e, "Brulion", "Brulion"),
        "/home/jan/.config/Brulion/Brulion.ini"
    );
    assert_eq!(
        settings_files(Platform::Linux, &e, "Brulion", "Brulion"),
        [
            "/home/jan/.config/Brulion/Brulion.ini",
            "/home/jan/.config/Brulion.ini",
            "/etc/xdg/Brulion/Brulion.ini",
            "/etc/xdg/Brulion.ini",
        ]
    );
}

#[test]
fn a_profile_is_another_organization() {
    let e = Environment {
        xdg_config_home: Some("/tmp/x/cfg".into()),
        home: Some("/home/jan".into()),
        ..Environment::default()
    };
    assert_eq!(
        settings_file(Platform::Linux, &e, "Brulion-test", "Brulion"),
        "/tmp/x/cfg/Brulion-test/Brulion.ini"
    );
}

#[test]
fn the_home_is_cleaned_and_may_be_missing() {
    assert_eq!(
        settings_file(
            Platform::Linux,
            &env(Some("/home/jan/")),
            "Brulion",
            "Brulion"
        ),
        "/home/jan/.config/Brulion/Brulion.ini"
    );
    assert_eq!(
        settings_file(Platform::Linux, &env(None), "Brulion", "Brulion"),
        "/.config/Brulion/Brulion.ini"
    );
}

#[test]
fn windows_uses_the_roaming_app_data() {
    let e = Environment {
        home: Some("C:\\Users\\jan".into()),
        app_data: Some("C:\\Users\\jan\\AppData\\Roaming".into()),
        program_data: Some("C:\\ProgramData".into()),
        ..Environment::default()
    };
    assert_eq!(
        settings_file(Platform::Windows, &e, "Brulion", "Brulion"),
        "C:/Users/jan/AppData/Roaming/Brulion/Brulion.ini"
    );
    assert_eq!(
        settings_files(Platform::Windows, &e, "Brulion", "Brulion"),
        [
            "C:/Users/jan/AppData/Roaming/Brulion/Brulion.ini",
            "C:/Users/jan/AppData/Roaming/Brulion.ini",
            "C:/ProgramData/Brulion/Brulion.ini",
            "C:/ProgramData/Brulion.ini",
        ]
    );
    let bare = Environment {
        home: Some("C:\\Users\\jan".into()),
        ..Environment::default()
    };
    assert_eq!(
        settings_file(Platform::Windows, &bare, "Brulion", "Brulion"),
        "C:/Users/jan/AppData/Roaming/Brulion/Brulion.ini"
    );
}

#[test]
fn android_uses_the_settings_folder_of_the_apps_files() {
    let e = Environment {
        android_files_dir: Some("/data/user/0/io.github.januszbit.brulion/files".into()),
        ..Environment::default()
    };
    assert_eq!(
        settings_files(Platform::Android, &e, "Brulion", "Brulion"),
        [
            "/data/user/0/io.github.januszbit.brulion/files/settings/Brulion/Brulion.ini",
            "/data/user/0/io.github.januszbit.brulion/files/settings/Brulion.ini",
        ]
    );
}

#[test]
fn macos_uses_the_dot_config_folder() {
    let e = Environment {
        home: Some("/Users/jan".into()),
        xdg_config_home: Some("/ignored".into()),
        ..Environment::default()
    };
    assert_eq!(
        settings_file(Platform::MacOs, &e, "Brulion", "Brulion"),
        "/Users/jan/.config/Brulion/Brulion.ini"
    );
}

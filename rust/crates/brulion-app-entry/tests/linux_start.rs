//! Ports all 3 test functions and all 7 `_data()` rows of `tests/app/entry/tst_app_entry_linux.cpp`
//! plus Android startup path resolution (`src/app/entry/android/brulionprogram.cpp`).

use brulion_app_entry::testing::{FakeDesktopEnv, FakeEntryFs};
use brulion_app_entry::{
    AndroidStartInput, android_start, collect_font_files, fonts_folder_on_fs, is_font_file,
    linux_start,
};
use brulion_qt::clean_path;

#[test]
fn command_line_rows() {
    let env = FakeDesktopEnv::default();
    let cases: [(&str, &[&str], &str); 7] = [
        (
            "vault",
            &["brulion-atrament", "--vault", "/tmp/Zażółć notatki"],
            "/tmp/Zażółć notatki",
        ),
        (
            "after the profile",
            &[
                "brulion-atrament",
                "--profile",
                "próba",
                "--vault",
                "/dom/Notatki",
            ],
            "/dom/Notatki",
        ),
        (
            "the last one",
            &["brulion-atrament", "--vault", "/a", "--vault", "/b"],
            "/b",
        ),
        ("none", &["brulion-atrament"], ""),
        ("no folder after it", &["brulion-atrament", "--vault"], ""),
        ("the program's own name", &["--vault", "/tmp/n"], ""),
        ("an empty one", &["brulion-atrament", "--vault", ""], ""),
    ];

    let empty_fs = FakeEntryFs::new();
    for (name, args, expected_notebook) in cases {
        let res = linux_start(args, "/nonexistent", &env);
        if expected_notebook.is_empty() {
            assert!(res.is_err(), "expected error for case: {name}");
            assert_eq!(res.unwrap_err(), "--vault <notebook folder>");
        } else {
            let desktop = res.expect("valid start");
            assert_eq!(desktop.start.notebook, expected_notebook, "case: {name}");
            assert_eq!(desktop.start.data_dir, env.app_data_dir);
            assert_eq!(desktop.start.config_dir, env.app_config_dir);
            assert!(!desktop.start.data_dir.is_empty());
            assert_eq!(desktop.start.locale, env.system_locale);
            assert!(desktop.start.saved_state.is_empty());
            assert!(!desktop.start.touch);
            assert!(collect_font_files("/nonexistent", &empty_fs).is_empty());
        }
    }
}

#[test]
fn fonts_folder_in_order() {
    let fs = FakeEntryFs::new();
    let bin = "/prefix/bin";
    let installed = "/prefix/share/brulion/fonts";
    let source = "/źródła/assets/fonts";
    fs.add_dir(bin);

    assert_eq!(
        fonts_folder_on_fs("/moje/czcionki", bin, source, &fs),
        "/moje/czcionki"
    );
    // Nothing installed yet -> falls back to source tree's fonts.
    assert_eq!(fonts_folder_on_fs("", bin, source, &fs), source);

    // Installed folder exists -> picks it over source.
    fs.add_dir(installed);
    assert_eq!(
        clean_path(&fonts_folder_on_fs("", bin, source, &fs)),
        installed
    );
    // Environment variable still wins first.
    assert_eq!(
        fonts_folder_on_fs("/moje/czcionki", bin, source, &fs),
        "/moje/czcionki"
    );
}

#[test]
fn fonts_of_the_folder() {
    let fs = FakeEntryFs::new();
    let root = "/tmp/test-fonts";
    fs.add_file(&format!("{root}/ui"), "BrulionInter-Regular.ttf");
    fs.add_file(root, "BrulionEmoji.ttf");
    fs.add_file(&format!("{root}/inne/głębiej"), "BrulionInter-Bold.ttf");
    fs.add_file(root, "czytaj.txt");

    let env = FakeDesktopEnv::default();
    let desktop = linux_start(&["brulion-atrament", "--vault", "/tmp/n"], root, &env).expect("ok");
    assert_eq!(
        desktop.font_dirs,
        vec![format!("{root}/ui"), root.to_owned()]
    );

    let found = collect_font_files(root, &fs);
    assert_eq!(
        found,
        vec![
            format!("{root}/ui/BrulionInter-Regular.ttf"),
            format!("{root}/BrulionEmoji.ttf"),
        ]
    );
    assert!(is_font_file("BrulionMath.OTF"));
    assert!(is_font_file("Font.ttc"));
    assert!(!is_font_file("czytaj.txt"));
    assert!(!is_font_file("README"));
}

#[test]
fn android_start_paths_and_touch() {
    let cfg = android_start(&AndroidStartInput {
        files_dir: "/data/user/0/brulion/files".to_owned(),
        locale: "pl-PL".to_owned(),
        saved_state: r#"{"date":"2026-10-14","offset":120,"view":"journal"}"#.to_owned(),
    });
    assert_eq!(cfg.start.notebook, "/data/user/0/brulion/files/notebook");
    assert_eq!(cfg.start.data_dir, "/data/user/0/brulion/files/data");
    assert_eq!(cfg.start.config_dir, "/data/user/0/brulion/files/config");
    assert_eq!(cfg.start.locale, "pl-PL");
    assert!(cfg.start.touch);
    assert_eq!(cfg.asset_font_dirs, ["fonts/ui", "fonts"]);
}

//! Regression tests for P1 in `brulion-cli`: `page create`, `template apply`, `clip save`,
//! `extension write`, and `page append` must never write a plain `.md` sibling beside an existing
//! encrypted note (`.mdenc`, legacy `.encrypted`/`.md.encrypted`, case variants, NFD vs NFC,
//! and encrypted journal days).

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_cli::context::Context;
use brulion_cli::{Streams, run as run_in_process};
use brulion_qtjson::{Object, Value, parse};

const NOW: &str = "2026-12-24 10:30";
const CIPHER: &str = r#"{"version":"3.0","hint":"tajne","encodedData":"QUJD"}"#;

static SEQ: AtomicU64 = AtomicU64::new(0);

struct TempVault {
    root: PathBuf,
    dir: PathBuf,
    home: PathBuf,
}

impl TempVault {
    fn new(files: &[(&str, &str)]) -> Self {
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("brulion-cli-enc-coll-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("vault");
        let home = root.join("home");
        std::fs::create_dir_all(&dir).expect("create temp vault");
        std::fs::create_dir_all(&home).expect("create temp home");
        for (rel, body) in files {
            let full = dir.join(rel);
            if let Some(parent) = full.parent() {
                std::fs::create_dir_all(parent).expect("create parent");
            }
            std::fs::write(&full, body).expect("write file");
        }
        Self { root, dir, home }
    }

    fn run(&self, args: &[&str]) -> (i32, Object, String) {
        let mut full_args: Vec<String> = vec![
            "brulion-cli".into(),
            "--vault".into(),
            self.dir.to_string_lossy().into_owned(),
            "--now".into(),
            NOW.into(),
            "--format".into(),
            "json".into(),
        ];
        full_args.extend(args.iter().map(|s| (*s).to_owned()));
        let mut out_buf: Vec<u8> = Vec::new();
        let mut err_buf: Vec<u8> = Vec::new();
        let env_home = self.home.to_string_lossy().into_owned();
        let ctx = Context::new().with_environment(Box::new(move |name| match name {
            "HOME" | "USERPROFILE" => Some(env_home.clone()),
            "XDG_CONFIG_HOME" | "APPDATA" => Some(format!("{env_home}/config")),
            "XDG_DATA_HOME" => Some(format!("{env_home}/data")),
            "XDG_CACHE_HOME" => Some(format!("{env_home}/cache")),
            "XDG_RUNTIME_DIR" => Some(format!("{env_home}/run")),
            _ => None,
        }));
        let mut streams = Streams {
            stdin: &mut Cursor::new(Vec::<u8>::new()),
            stdout: &mut out_buf,
            stderr: &mut err_buf,
            stdout_is_terminal: false,
            stderr_is_terminal: false,
        };
        let code = run_in_process(&full_args, ctx, &mut streams);
        let out_str = String::from_utf8_lossy(&out_buf).into_owned();
        let json = match parse(out_str.as_bytes()) {
            Ok(Value::Object(o)) => o,
            _ => Object::new(),
        };
        (code, json, out_str)
    }

    fn exists(&self, rel: &str) -> bool {
        self.dir.join(rel).exists()
    }

    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.dir.join(rel)).unwrap_or_default()
    }
}

impl Drop for TempVault {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn normalized(p: &str) -> String {
    brulion_util::paths::normalize(p)
}

#[test]
fn cli_page_create_and_template_apply_recognize_encrypted_notes() {
    let cases: &[(&str, &str, Option<&str>, &str)] = &[
        ("Dom.mdenc", "Dom", None, "Dom.md"),
        ("DOM.mdenc", "dom", None, "dom.md"),
        ("Dom.encrypted", "Dom", None, "Dom.md"),
        ("Dom.md.encrypted", "Dom", None, "Dom.md"),
        ("Z\u{0307}o\u{0301}\u{0142}w.mdenc", "Żółw", None, "Żółw.md"),
        (
            "journals/2026-12-24.mdenc",
            "2026-12-24",
            Some("journals"),
            "journals/2026-12-24.md",
        ),
    ];

    for &(encrypted, title, folder, plain_sibling) in cases {
        let v = TempVault::new(&[
            (encrypted, CIPHER),
            ("templates/szablon.md", "# {{title}}\n- treść\n"),
        ]);
        let expected_path = normalized(encrypted);

        for dry in [false, true] {
            let mut args: Vec<&str> = Vec::new();
            if dry {
                args.push("--dry-run");
            }
            args.extend(["page", "create", title]);
            if let Some(f) = folder {
                args.extend(["--folder", f]);
            }
            let (code, json, raw) = v.run(&args);
            assert_eq!(code, 0, "page create {encrypted} dry={dry}: {raw}");
            assert!(
                json.value("result").get("existing").to_bool(),
                "page create {encrypted} dry={dry}: {raw}"
            );
            assert!(
                !json.value("result").get("created").to_bool(),
                "page create {encrypted} dry={dry}: {raw}"
            );
            assert_eq!(
                json.value("result").get("path").to_qstring(),
                expected_path,
                "page create {encrypted} dry={dry}: {raw}"
            );
            assert!(
                !v.exists(plain_sibling),
                "page create {encrypted} dry={dry}"
            );
            assert_eq!(v.read(encrypted), CIPHER);

            let mut targs: Vec<&str> = Vec::new();
            if dry {
                targs.push("--dry-run");
            }
            targs.extend(["template", "apply", "szablon", "--title", title]);
            if let Some(f) = folder {
                targs.extend(["--folder", f]);
            }
            let (tcode, tjson, traw) = v.run(&targs);
            assert_eq!(tcode, 0, "template apply {encrypted} dry={dry}: {traw}");
            assert!(
                tjson.value("result").get("existing").to_bool(),
                "template apply {encrypted} dry={dry}: {traw}"
            );
            assert!(
                !tjson.value("result").get("created").to_bool(),
                "template apply {encrypted} dry={dry}: {traw}"
            );
            assert_eq!(
                tjson.value("result").get("path").to_qstring(),
                expected_path,
                "template apply {encrypted} dry={dry}: {traw}"
            );
            assert!(
                !v.exists(plain_sibling),
                "template apply {encrypted} dry={dry}"
            );
            assert_eq!(v.read(encrypted), CIPHER);
        }
    }
}

#[test]
fn cli_clip_save_and_extension_write_and_page_append_never_create_plain_sibling() {
    // 1. clip save with title matching an encrypted page creates numbered page instead of plain sibling.
    for &(encrypted, title, forbidden_plain) in &[
        ("Dom.mdenc", "Dom", "Dom.md"),
        ("DOM.encrypted", "Dom", "Dom.md"),
        ("Z\u{0307}o\u{0301}\u{0142}w.mdenc", "Żółw", "Żółw.md"),
    ] {
        let v = TempVault::new(&[(encrypted, CIPHER)]);
        let (code, json, raw) = v.run(&[
            "clip",
            "save",
            "--title",
            title,
            "--url",
            "https://example.com/art",
            "--html",
            "<p>Treść wycinka żółwia</p>",
        ]);
        assert_eq!(code, 0, "clip save {encrypted}: {raw}");
        assert!(
            !v.exists(forbidden_plain),
            "clip save {encrypted}: plain sibling {forbidden_plain} must not be created (got {raw})"
        );
        let saved_path = json.value("result").get("path").to_qstring();
        assert_ne!(
            Path::new(&saved_path),
            Path::new(forbidden_plain),
            "clip save {encrypted}: must not target {forbidden_plain}"
        );
        assert_eq!(v.read(encrypted), CIPHER);
    }

    // 2. extension write refuses when encrypted note of that name exists in Extensions/ or Rozszerzenia/.
    for &(encrypted, name, lang, folder, forbidden_plain) in &[
        (
            "Extensions/Pomocnik.mdenc",
            "Pomocnik",
            None,
            Some("Extensions"),
            "Extensions/Pomocnik.md",
        ),
        (
            "Extensions/Z\u{0307}o\u{0301}\u{0142}w.encrypted",
            "Żółw",
            None,
            Some("Extensions"),
            "Extensions/Żółw.md",
        ),
        (
            "Extensions/DefaultEn.mdenc",
            "DefaultEn",
            Some("en"),
            None,
            "Extensions/DefaultEn.md",
        ),
        (
            "Rozszerzenia/Sekret.md.encrypted",
            "Sekret",
            Some("pl"),
            None,
            "Rozszerzenia/Sekret.md",
        ),
    ] {
        let v = TempVault::new(&[(encrypted, CIPHER)]);
        let mut args: Vec<&str> = Vec::new();
        if let Some(l) = lang {
            args.extend(["--lang", l]);
        }
        args.extend([
            "extension",
            "write",
            name,
            "--code",
            "brulion.command('hi', function() return 'ok' end)",
        ]);
        if let Some(f) = folder {
            args.extend(["--folder", f]);
        }
        let (code, json, raw) = v.run(&args);
        assert_eq!(code, 4, "extension write {encrypted}: {raw}");
        assert_eq!(
            json.value("error").get("code").to_qstring(),
            "note_encrypted",
            "extension write {encrypted}: {raw}"
        );
        assert!(!v.exists(forbidden_plain));
        assert_eq!(v.read(encrypted), CIPHER);
    }

    // 3. page append refuses with note_encrypted when targeting an encrypted page by name or plain path.
    let v = TempVault::new(&[("Dom.mdenc", CIPHER), ("Dom2.md.encrypted", CIPHER)]);
    for target in ["Dom", "Dom.md", "Dom2", "Dom2.md"] {
        let (code, json, raw) = v.run(&["page", "append", target, "tajne"]);
        assert_eq!(code, 4, "page append {target}: {raw}");
        assert_eq!(
            json.value("error").get("code").to_qstring(),
            "note_encrypted",
            "page append {target}: {raw}"
        );
    }
    assert!(!v.exists("Dom.md"));
    assert!(!v.exists("Dom2.md"));
    assert_eq!(v.read("Dom.mdenc"), CIPHER);
    assert_eq!(v.read("Dom2.md.encrypted"), CIPHER);
}

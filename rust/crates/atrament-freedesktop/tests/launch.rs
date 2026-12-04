//! `tests/atrament/freedesktop/tst_atrament_launch.cpp`, ported: a detached program runs with its
//! arguments as given (no shell between), leaves no child of ours behind, one not on PATH is a
//! failure; a URL goes to xdg-open (a fake one first on PATH), one that would be read as an
//! option never does; the winit host's `open_url` is that.
//!
//! PATH is the process's: each case runs in a child of this test binary (its own PATH, set by
//! `Command::env` — the test changes no environment of its own), `child_*` tests that only run
//! when asked for (`--ignored`).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use atrament_freedesktop::{open_with_xdg_open, start_detached};

/// A fresh directory with a fake xdg-open: its arguments, one per line, into `xdg-open.args`.
fn fake_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("atrament-launch-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let fake = dir.join("xdg-open");
    std::fs::write(
        &fake,
        "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\"; done > \"$0.args.tmp\"\nmv \"$0.args.tmp\" \"$0.args\"\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o700)).unwrap();
    dir
}

/// Runs the ignored test `name` in a child with the fake directory first on PATH (or PATH as
/// `path` says).
fn in_child(name: &str, path: Option<&str>) {
    let dir = fake_dir(name);
    let path = path.map_or_else(
        || {
            format!(
                "{}:{}",
                dir.display(),
                std::env::var("PATH").unwrap_or_default()
            )
        },
        |p| p.replace("{dir}", &dir.display().to_string()),
    );
    let out = Command::new(std::env::current_exe().unwrap())
        .args([
            name,
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("PATH", path)
        .env("ATRAMENT_FAKE_DIR", &dir)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed"),
        "{name}:\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn fake() -> PathBuf {
    PathBuf::from(std::env::var_os("ATRAMENT_FAKE_DIR").expect("run by in_child"))
}

fn wait_for(path: &Path) -> bool {
    let until = Instant::now() + Duration::from_secs(10);
    while Instant::now() < until {
        if path.exists() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

/// No child of this process left, running or a zombie (each thread's children, from /proc; the
/// reaper thread may still be on its way: a few seconds).
fn no_child_left() -> bool {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let mut any = false;
        if let Ok(tasks) = std::fs::read_dir("/proc/self/task") {
            for t in tasks.flatten() {
                let children =
                    std::fs::read_to_string(t.path().join("children")).unwrap_or_default();
                any |= !children.trim().is_empty();
            }
        }
        if !any {
            return true;
        }
        if Instant::now() > until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn runs_with_its_arguments_as_given() {
    in_child("child_runs_with_its_arguments_as_given", None);
}
#[test]
#[ignore = "run by runs_with_its_arguments_as_given"]
fn child_runs_with_its_arguments_as_given() {
    let out = fake().join("out");
    // (Words a shell would split, expand or redirect: given to the program as they are.)
    let word = "zażółć gęślą $HOME > `jaźń`";
    let out_s = out.to_str().unwrap();
    assert!(start_detached(&[
        "sh",
        "-c",
        "printf '%s' \"$1\" > \"$2.tmp\" && mv \"$2.tmp\" \"$2\"",
        "sh",
        word,
        out_s
    ]));
    assert!(wait_for(&out));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), word);
    assert!(no_child_left());
}

#[test]
fn not_started_is_false() {
    in_child("child_not_started_is_false", None);
}
#[test]
#[ignore = "run by not_started_is_false"]
fn child_not_started_is_false() {
    assert!(!start_detached(&[]));
    assert!(!start_detached(&[""]));
    assert!(!start_detached(&["brulion-nie-ma-takiego-programu"]));
    let missing = fake().join("brak");
    assert!(!start_detached(&[missing.to_str().unwrap()]));
    assert!(no_child_left());
}

#[test]
fn url_goes_to_xdg_open() {
    in_child("child_url_goes_to_xdg_open", None);
}
#[test]
#[ignore = "run by url_goes_to_xdg_open"]
fn child_url_goes_to_xdg_open() {
    let url = "https://example.org/zażółć?q=a%20b&x=1";
    assert!(open_with_xdg_open(url));
    let args = fake().join("xdg-open.args");
    assert!(wait_for(&args));
    assert_eq!(std::fs::read_to_string(&args).unwrap(), format!("{url}\n"));
    assert!(no_child_left());
}

#[test]
fn options_and_empty_never_reach_it() {
    in_child("child_options_and_empty_never_reach_it", None);
}
#[test]
#[ignore = "run by options_and_empty_never_reach_it"]
fn child_options_and_empty_never_reach_it() {
    assert!(!open_with_xdg_open(""));
    assert!(!open_with_xdg_open("--help"));
    assert!(!open_with_xdg_open("-x https://example.org"));
    std::thread::sleep(Duration::from_millis(200));
    assert!(!fake().join("xdg-open.args").exists());
}

#[test]
fn no_xdg_open_is_false() {
    in_child("child_no_xdg_open_is_false", Some("{dir}/pusty"));
}
#[test]
#[ignore = "run by no_xdg_open_is_false"]
fn child_no_xdg_open_is_false() {
    assert!(!open_with_xdg_open("https://example.org"));
}

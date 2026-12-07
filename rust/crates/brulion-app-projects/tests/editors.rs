//! Port of `tst_codeprojects.cpp` tests for "Open in…" editors (`editorArguments`,
//! `editorsFound`) plus shell/Windows command splitting and `.cmd`/`.bat` launching.

use std::rc::Rc;
use std::sync::Arc;

use brulion_app_projects::testing::{FakeLauncher, FakeProjectsFs};
use brulion_app_projects::{
    CodeProjects, Launcher, batch_command_line, editor_arguments, split_command,
    split_windows_command,
};
use brulion_host::testing::{FakeSpawner, FixedClock};
use brulion_host::{Exit, Output};

fn make_projects() -> (CodeProjects, Arc<FakeProjectsFs>, Rc<FakeLauncher>) {
    let fs = Arc::new(FakeProjectsFs::new());
    let clock = Rc::new(FixedClock::new(
        jiff::civil::date(2026, 12, 7).at(10, 0, 0, 0),
        1_796_637_600_000,
    ));
    let spawner = Rc::new(FakeSpawner::new(|_| Output {
        exit: Exit::Code(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    }));
    let launcher = Rc::new(FakeLauncher::new());
    let projects = CodeProjects::new(
        fs.clone(),
        clock,
        spawner,
        Some(launcher.clone() as Rc<dyn Launcher>),
    );
    (projects, fs, launcher)
}

#[test]
fn editor_arguments_rows() {
    let file = "/tmp/plik żółwia.cpp";
    let dir = "/tmp";
    let rows: &[(&str, i32, &[&str])] = &[
        ("code", 12, &["--goto", "%f:12"]),
        ("cursor", 3, &["--goto", "%f:3"]),
        ("codium", 3, &["--goto", "%f:3"]),
        ("zed", 7, &["%f:7"]),
        ("subl", 7, &["%f:7"]),
        ("idea", 40, &["--line", "40", "%f"]),
        ("rustrover", 1, &["--line", "1", "%f"]),
        ("kate", 5, &["--line", "5", "%f"]),
        ("gedit", 5, &["+5", "%f"]),
        ("notepad++", 9, &["-n9", "%f"]),
        ("code", 0, &["%f"]),
        ("gnome-text-editor", 9, &["%f"]),
    ];
    for &(editor, line, args) in rows {
        let expected: Vec<String> = args.iter().map(|a| a.replace("%f", file)).collect();
        assert_eq!(
            editor_arguments(editor, file, line, true),
            expected,
            "{editor}:{line}"
        );
        // A folder never gets a line number.
        assert_eq!(editor_arguments(editor, dir, line, false), vec![dir]);
    }
}

#[test]
fn editors_found_and_launched() {
    let (projects, fs, launcher) = make_projects();
    let bin = "/tmp/bin";
    for name in ["zeditor", "idea", "code"] {
        fs.add_executable(&format!("{bin}/{name}"));
    }
    projects.set_editor_search_paths(vec![bin.to_owned()]);
    let ids: Vec<String> = projects.editors().into_iter().map(|e| e.id).collect();
    assert_eq!(ids, vec!["code", "zed", "idea", "files"]);
    assert_eq!(projects.effective_editor(), "code");

    projects.set_preferred_editor("zed");
    assert_eq!(projects.effective_editor(), "zed");
    projects.set_preferred_editor("sublime"); // not found -> falls back to first found
    assert_eq!(projects.effective_editor(), "code");

    // Custom command becomes effective when no preferred editor is chosen.
    projects.set_preferred_editor("");
    projects.set_editor_command("code --new-window");
    assert_eq!(projects.effective_editor(), "custom");
    assert_eq!(projects.editors()[3].name, "code --new-window");
    assert!(projects.take_events().len() >= 4);

    // Opening a file at a line passes editor arguments.
    let file = "/tmp/main 1.cpp";
    fs.write(file, b"x\n");
    assert!(projects.open_with("zed", file, 3));
    let launched = launcher.take_launched();
    assert_eq!(launched.len(), 1);
    assert_eq!(launched[0].program, "/tmp/bin/zeditor");
    assert_eq!(launched[0].args, vec![format!("{file}:3")]);
    assert_eq!(launched[0].work_dir, "/tmp");

    // Opening a folder with custom command.
    assert!(projects.open_with("custom", "/tmp", -1));
    let launched = launcher.take_launched();
    assert_eq!(launched.len(), 1);
    assert_eq!(launched[0].program, "/tmp/bin/code");
    assert_eq!(launched[0].args, vec!["--new-window", "/tmp"]);

    // Opening in file manager opens parent directory for a file.
    assert!(projects.open_with("files", file, 1));
    assert_eq!(launcher.take_opened_folders(), vec!["/tmp"]);

    // Missing path or unavailable editor fails cleanly.
    assert!(!projects.open_with("code", "/tmp/nie ma", 1));
    assert!(!projects.open_with("rider", file, 1));
}

#[test]
fn command_splitting_and_windows_batch() {
    assert_eq!(
        split_command(r#"code -n "a \"b\" c" 'd\e' f\ g"#),
        vec!["code", "-n", r#"a "b" c"#, r"d\e", "f g"]
    );
    assert_eq!(
        split_windows_command(r#""C:\Program Files\VS Code\Code.exe" -n "a""b" "c\\""#),
        vec![r"C:\Program Files\VS Code\Code.exe", "-n", r#"a"b"#, r"c\"]
    );
    assert_eq!(
        batch_command_line(r"C:\VS Code\code.cmd", &[r"C:\projekty\".to_owned()]),
        r#"/d /v:off /s /c ""C:\VS Code\code.cmd" "C:\projekty\\"""#
    );
    // Dangerous characters for cmd.exe are rejected.
    assert!(batch_command_line("a.cmd", &["%PATH%".to_owned()]).is_empty());
    assert!(batch_command_line("a.cmd", &["a\"b".to_owned()]).is_empty());
    assert!(batch_command_line("a.cmd", &["a\nb".to_owned()]).is_empty());

    // Windows .cmd editor runs through ComSpec using batch_command_line.
    let (projects, fs, launcher) = make_projects();
    fs.set_windows(true);
    fs.add_executable("C:/Windows/System32/cmd.exe");
    fs.set_env("ComSpec", "C:/Windows/System32/cmd.exe");
    fs.add_executable("C:/Tools/code.cmd");
    fs.write("C:/Projekty/żółw.rs", b"fn main() {}\n");
    projects.set_editor_search_paths(vec!["C:/Tools".to_owned()]);
    assert!(projects.open_with("code", "C:/Projekty/żółw.rs", 4));
    let launched = launcher.take_launched();
    assert_eq!(launched.len(), 1);
    assert_eq!(launched[0].program, "C:/Windows/System32/cmd.exe");
    assert_eq!(
        launched[0].native_args.as_deref(),
        Some(r#"/d /v:off /s /c ""C:\Tools\code.cmd" "--goto" "C:\Projekty\żółw.rs:4"""#)
    );
}

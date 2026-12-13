//! "Open in…" editors and thread file drops (`src/app/shell/codeeditors.cpp`, docs/CODE.md
//! "Open in an editor"): discovering known editors on `PATH`, building line-number arguments,
//! shell and Windows command splitting, batch-file quoting, detached launching through
//! [`Launcher`], and files dropped onto a thread row.

use brulion_codefiles::dropped_files;
use brulion_qt::clean_path;
use brulion_qurl::Url;
use brulion_tr::tr;
use brulion_util::unicode::is_space;

use crate::config::{file_url_from_local_path, local_path_from_input};
use crate::host::{Launcher, ProjectsFs, file_suffix_lower, parent_dir, to_native_separators};
use crate::projects::{CodeProjects, CodeProjectsEvent};

/// An editor known to Brulion (`CodeProjects::KnownEditor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownEditor {
    pub id: &'static str,
    pub name: &'static str,
    pub programs: &'static [&'static str],
}

/// One row offered by "Open in…" (`CodeProjects::editors()`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorRow {
    pub id: String,
    pub name: String,
    pub icon: String,
}

const KNOWN_EDITORS: [KnownEditor; 20] = [
    KnownEditor {
        id: "antigravity",
        name: "Antigravity",
        programs: &["agy", "antigravity"],
    },
    KnownEditor {
        id: "code",
        name: "Visual Studio Code",
        programs: &["code"],
    },
    KnownEditor {
        id: "code-insiders",
        name: "VS Code Insiders",
        programs: &["code-insiders"],
    },
    KnownEditor {
        id: "codium",
        name: "VSCodium",
        programs: &["codium", "vscodium"],
    },
    KnownEditor {
        id: "cursor",
        name: "Cursor",
        programs: &["cursor"],
    },
    KnownEditor {
        id: "windsurf",
        name: "Windsurf",
        programs: &["windsurf"],
    },
    KnownEditor {
        id: "zed",
        name: "Zed",
        programs: &["zed", "zeditor", "zed-editor"],
    },
    KnownEditor {
        id: "subl",
        name: "Sublime Text",
        programs: &["subl", "sublime_text"],
    },
    KnownEditor {
        id: "idea",
        name: "IntelliJ IDEA",
        programs: &["idea", "idea-ultimate", "idea-community", "idea64"],
    },
    KnownEditor {
        id: "pycharm",
        name: "PyCharm",
        programs: &[
            "pycharm",
            "pycharm-professional",
            "pycharm-community",
            "pycharm64",
        ],
    },
    KnownEditor {
        id: "webstorm",
        name: "WebStorm",
        programs: &["webstorm", "webstorm64"],
    },
    KnownEditor {
        id: "clion",
        name: "CLion",
        programs: &["clion", "clion64"],
    },
    KnownEditor {
        id: "goland",
        name: "GoLand",
        programs: &["goland", "goland64"],
    },
    KnownEditor {
        id: "rustrover",
        name: "RustRover",
        programs: &["rustrover", "rustrover64"],
    },
    KnownEditor {
        id: "phpstorm",
        name: "PhpStorm",
        programs: &["phpstorm", "phpstorm64"],
    },
    KnownEditor {
        id: "rider",
        name: "Rider",
        programs: &["rider", "rider64"],
    },
    KnownEditor {
        id: "kate",
        name: "Kate",
        programs: &["kate"],
    },
    KnownEditor {
        id: "gnome-text-editor",
        name: "GNOME Text Editor",
        programs: &["gnome-text-editor"],
    },
    KnownEditor {
        id: "gedit",
        name: "gedit",
        programs: &["gedit"],
    },
    KnownEditor {
        id: "notepad++",
        name: "Notepad++",
        programs: &["notepad++"],
    },
];

/// All editors Brulion recognizes, in display priority order.
pub fn known_editors() -> &'static [KnownEditor] {
    &KNOWN_EDITORS
}

/// Builds the arguments that open `path` (at 1-based `line` when `line > 0` and `is_file`) in the
/// known editor `editor`.
pub fn editor_arguments(editor: &str, path: &str, line: i32, is_file: bool) -> Vec<String> {
    if line <= 0 || !is_file {
        return vec![path.to_owned()];
    }
    let n = line.to_string();
    match editor {
        "antigravity" | "code" | "code-insiders" | "codium" | "cursor" | "windsurf" => {
            vec!["--goto".to_owned(), format!("{path}:{n}")]
        }
        "zed" | "subl" => vec![format!("{path}:{n}")],
        "idea" | "pycharm" | "webstorm" | "clion" | "goland" | "rustrover" | "phpstorm"
        | "rider" | "kate" => vec!["--line".to_owned(), n, path.to_owned()],
        "gedit" => vec![format!("+{n}"), path.to_owned()],
        "notepad++" => vec![format!("-n{n}"), path.to_owned()],
        _ => vec![path.to_owned()],
    }
}

/// Splits `command` as a POSIX shell would (single/double quotes, backslash escapes), without
/// running a shell.
pub fn split_command(command: &str) -> Vec<String> {
    let chars: Vec<char> = command.chars().collect();
    let mut out = Vec::new();
    let mut part = String::new();
    let mut in_part = false;
    let mut quote: Option<char> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = quote {
            if c == q {
                quote = None;
            } else if c == '\\' && q == '"' && i + 1 < chars.len() {
                i += 1;
                part.push(chars[i]);
            } else {
                part.push(c);
            }
        } else if c == '"' || c == '\'' {
            quote = Some(c);
            in_part = true;
        } else if c == '\\' && i + 1 < chars.len() {
            i += 1;
            part.push(chars[i]);
            in_part = true;
        } else if is_space(c) {
            if in_part {
                out.push(std::mem::take(&mut part));
            }
            in_part = false;
        } else {
            part.push(c);
            in_part = true;
        }
        i += 1;
    }
    if in_part {
        out.push(part);
    }
    out
}

/// Splits `command` using Windows `CommandLineToArgvW` rules: backslashes are literal except
/// immediately before a double quote, and doubled `""` inside quotes produces a literal `"`.
pub fn split_windows_command(command: &str) -> Vec<String> {
    let chars: Vec<char> = command.chars().collect();
    let mut out = Vec::new();
    let mut part = String::new();
    let mut in_part = false;
    let mut quoted = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' {
            let mut backslashes = 0;
            while i < chars.len() && chars[i] == '\\' {
                backslashes += 1;
                i += 1;
            }
            if i < chars.len() && chars[i] == '"' {
                for _ in 0..(backslashes / 2) {
                    part.push('\\');
                }
                if backslashes % 2 == 1 {
                    part.push('"');
                    i += 1;
                }
            } else {
                for _ in 0..backslashes {
                    part.push('\\');
                }
            }
            in_part = true;
        } else if c == '"' {
            if quoted && i + 1 < chars.len() && chars[i + 1] == '"' {
                part.push('"');
                i += 2;
            } else {
                quoted = !quoted;
                i += 1;
            }
            in_part = true;
        } else if !quoted && (c == ' ' || c == '\t') {
            if in_part {
                out.push(std::mem::take(&mut part));
            }
            in_part = false;
            i += 1;
        } else {
            part.push(c);
            in_part = true;
            i += 1;
        }
    }
    if in_part {
        out.push(part);
    }
    out
}

/// Builds `cmd.exe` arguments for launching a `.cmd`/`.bat` file with `arguments`:
/// `/d /v:off /s /c ""<batch>" "<arg>" …"`, rejecting arguments containing `"`, `%`, `\n`, `\r`,
/// or `\0` (returning `""`).
pub fn batch_command_line(batch: &str, arguments: &[String]) -> String {
    let mut line = String::from("/d /v:off /s /c \"");
    let all = std::iter::once(batch).chain(arguments.iter().map(String::as_str));
    for (i, arg) in all.enumerate() {
        if arg.contains(['"', '%', '\n', '\r', '\0']) {
            return String::new();
        }
        let trailing = arg.chars().rev().take_while(|&c| c == '\\').count();
        if i > 0 {
            line.push(' ');
        }
        line.push('"');
        line.push_str(arg);
        for _ in 0..trailing {
            line.push('\\');
        }
        line.push('"');
    }
    line.push('"');
    line
}

/// Starts `program` detached in `work_dir`; on Windows, wraps `.cmd`/`.bat` files through
/// `cmd.exe` using [`batch_command_line`].
pub fn start_editor(
    program: &str,
    arguments: &[String],
    work_dir: &str,
    fs: &dyn ProjectsFs,
    launcher: &dyn Launcher,
) -> bool {
    if fs.is_windows() {
        let suffix = file_suffix_lower(program);
        if suffix == "cmd" || suffix == "bat" {
            let line = batch_command_line(&to_native_separators(fs, program), arguments);
            let cmd = fs
                .env_var("ComSpec")
                .filter(|c| !c.is_empty() && fs.is_file(c))
                .or_else(|| fs.find_executable("cmd.exe", &[]));
            let Some(cmd) = cmd else {
                return false;
            };
            if line.is_empty() {
                return false;
            }
            return launcher.start_detached_native(&cmd, &line, work_dir);
        }
    }
    launcher.start_detached(program, arguments, work_dir)
}

impl CodeProjects {
    /// Sets custom search directories for editor lookup (tests; empty uses system `PATH`).
    pub fn set_editor_search_paths(&self, paths: Vec<String>) {
        let mut s = self.inner.borrow_mut();
        s.editor_paths = paths;
        s.scanned = false;
        s.events.push(CodeProjectsEvent::EditorsChanged);
    }

    pub(crate) fn scan_editors_locked(&self) {
        let needs_scan = !self.inner.borrow().scanned;
        if !needs_scan {
            return;
        }
        let (fs, search_paths) = {
            let s = self.inner.borrow();
            (std::sync::Arc::clone(&s.fs), s.editor_paths.clone())
        };
        let mut found = Vec::new();
        for e in known_editors() {
            for &program in e.programs {
                if let Some(exe) = fs.find_executable(program, &search_paths)
                    && !exe.is_empty()
                {
                    found.push((e.id.to_owned(), exe));
                    break;
                }
            }
        }
        let mut s = self.inner.borrow_mut();
        s.found_editors = found;
        s.scanned = true;
    }

    /// Forces a fresh scan of editors on `PATH`.
    pub fn rescan_editors(&self) {
        let mut s = self.inner.borrow_mut();
        s.scanned = false;
        s.events.push(CodeProjectsEvent::EditorsChanged);
    }

    /// Returns the editors offered by "Open in…": found editors, `"custom"` if configured, and
    /// `"files"` (the file manager).
    pub fn editors(&self) -> Vec<EditorRow> {
        self.scan_editors_locked();
        let s = self.inner.borrow();
        let known = known_editors();
        let mut out = Vec::new();
        for (id, _program) in &s.found_editors {
            if let Some(e) = known.iter().find(|k| k.id == id.as_str()) {
                out.push(EditorRow {
                    id: id.clone(),
                    name: e.name.to_owned(),
                    icon: "code".to_owned(),
                });
            }
        }
        if !s.editor.is_empty() {
            out.push(EditorRow {
                id: "custom".to_owned(),
                name: s.editor.clone(),
                icon: "terminal".to_owned(),
            });
        }
        out.push(EditorRow {
            id: "files".to_owned(),
            name: tr!("brulion::shell::CodeProjects", "File manager"),
            icon: "folder-open".to_owned(),
        });
        out
    }

    pub fn preferred_editor(&self) -> String {
        self.inner.borrow().preferred_editor.clone()
    }

    pub fn set_preferred_editor(&self, id: &str) {
        let clean = id.trim().to_owned();
        {
            let mut s = self.inner.borrow_mut();
            if clean == s.preferred_editor {
                return;
            }
            s.preferred_editor = clean;
        }
        self.save_state();
        self.inner
            .borrow_mut()
            .events
            .push(CodeProjectsEvent::EditorsChanged);
    }

    /// The editor currently resolved by `preferred_editor` (never empty).
    pub fn effective_editor(&self) -> String {
        self.scan_editors_locked();
        let s = self.inner.borrow();
        let is_found = |id: &str| s.found_editors.iter().any(|(fid, _)| fid == id);
        if s.preferred_editor == "files"
            || (s.preferred_editor == "custom" && !s.editor.is_empty())
            || (!s.preferred_editor.is_empty() && is_found(&s.preferred_editor))
        {
            return s.preferred_editor.clone();
        }
        if !s.editor.is_empty() {
            return "custom".to_owned();
        }
        s.found_editors
            .first()
            .map(|(id, _)| id.clone())
            .unwrap_or_else(|| "files".to_owned())
    }

    /// Opens `path` (at 1-based `line`, or `< 1` for none) in [`Self::effective_editor`].
    pub fn open_in_editor(&self, path: &str, line: i32) -> bool {
        let editor = self.effective_editor();
        self.open_with(&editor, path, line)
    }

    /// Opens `path` (at 1-based `line`) in the specified `editor` id.
    pub fn open_with(&self, editor: &str, path: &str, line: i32) -> bool {
        let target = local_path_from_input(path);
        let fs = std::sync::Arc::clone(&self.inner.borrow().fs);
        if target.is_empty() || !fs.exists(&target) {
            return false;
        }
        let target = clean_path(&fs.absolute_path(&target));
        let is_dir = fs.is_dir(&target);
        let work_dir = if is_dir {
            target.clone()
        } else {
            parent_dir(&target)
        };
        if editor == "files" {
            return self.open_folder(&target);
        }
        let launcher = self.inner.borrow().launcher.clone();
        let Some(launcher) = launcher else {
            return false;
        };
        let native = to_native_separators(fs.as_ref(), &target);
        if editor == "custom" {
            let (cmd, search_paths) = {
                let s = self.inner.borrow();
                (s.editor.clone(), s.editor_paths.clone())
            };
            let parts = if fs.is_windows() {
                split_windows_command(&cmd)
            } else {
                split_command(&cmd)
            };
            if parts.is_empty() {
                return false;
            }
            let Some(program) = fs.find_executable(&parts[0], &search_paths) else {
                return false;
            };
            if program.is_empty() {
                return false;
            }
            let mut args = parts[1..].to_vec();
            args.push(native);
            return start_editor(&program, &args, &work_dir, fs.as_ref(), launcher.as_ref());
        }
        self.scan_editors_locked();
        let program = {
            let s = self.inner.borrow();
            s.found_editors
                .iter()
                .find(|(id, _)| id == editor)
                .map(|(_, prog)| prog.clone())
        };
        let Some(program) = program else {
            return false;
        };
        let args = editor_arguments(editor, &native, line, fs.is_file(&target));
        start_editor(&program, &args, &work_dir, fs.as_ref(), launcher.as_ref())
    }

    /// Shows `folder` (or the parent directory of a file) in the system file manager.
    pub fn open_folder(&self, folder: &str) -> bool {
        let (fs, launcher) = {
            let s = self.inner.borrow();
            (std::sync::Arc::clone(&s.fs), s.launcher.clone())
        };
        let Some(launcher) = launcher else {
            return false;
        };
        if folder.is_empty() || !fs.exists(folder) {
            return false;
        }
        let dir = if fs.is_dir(folder) {
            folder.to_owned()
        } else {
            parent_dir(folder)
        };
        launcher.open_folder(&dir)
    }

    /// Records local files dropped onto thread `path` (whose working folder is `folder`).
    pub fn drop_on_thread(&self, path: &str, folder: &str, files: &[&str]) {
        let mut local = Vec::new();
        for &raw in files {
            let url = Url::new(raw);
            if url.is_local_file() {
                local.push(clean_path(&url.to_local_file()));
            }
        }
        let refs: Vec<&str> = local.iter().map(String::as_str).collect();
        let dropped = dropped_files(folder, &refs);
        if path.is_empty() || (dropped.pictures.is_empty() && dropped.text.is_empty()) {
            return;
        }
        let pictures: Vec<String> = dropped
            .pictures
            .iter()
            .map(|p| file_url_from_local_path(p))
            .collect();
        let mut s = self.inner.borrow_mut();
        s.drops.insert(path.to_owned(), (pictures, dropped.text));
        s.events.push(CodeProjectsEvent::ThreadDropped {
            path: path.to_owned(),
        });
    }

    pub fn has_thread_drop(&self, path: &str) -> bool {
        self.inner.borrow().drops.contains_key(path)
    }

    /// Takes the dropped picture `file://` URLs for `path`, leaving the text for
    /// [`Self::take_drop_text`].
    pub fn take_drop_pictures(&self, path: &str) -> Vec<String> {
        let mut s = self.inner.borrow_mut();
        if let Some((pictures, _)) = s.drops.get_mut(path) {
            std::mem::take(pictures)
        } else {
            Vec::new()
        }
    }

    /// Takes the dropped non-picture text for `path` and removes the drop entry.
    pub fn take_drop_text(&self, path: &str) -> String {
        self.inner
            .borrow_mut()
            .drops
            .remove(path)
            .map(|(_, text)| text)
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn antigravity_editor_is_known_and_uses_goto() {
        let agy = known_editors()
            .iter()
            .find(|e| e.id == "antigravity")
            .expect("antigravity in KNOWN_EDITORS");
        assert_eq!(agy.name, "Antigravity");
        assert!(agy.programs.contains(&"agy"));
        assert_eq!(
            editor_arguments("antigravity", "/repo/src/main.rs", 42, true),
            vec!["--goto".to_owned(), "/repo/src/main.rs:42".to_owned()]
        );
        assert_eq!(
            editor_arguments("antigravity", "/repo", 42, false),
            vec!["/repo".to_owned()]
        );
    }
}

//! Editable list model for a project's scripts (`src/app/shell/codescriptsmodel.{h,cpp}`):
//! device scripts in user order followed by non-overridden `t3.json` scripts. Editing a file row
//! promotes it into a device override; deleting an override restores the file's row. Saving writes
//! only device rows (`t3.json` is never written).

use brulion_qt::{eq_ignoring_case, left, simplified};

use crate::projects::{CodeProjects, MAX_SCRIPTS, Script, icon_of};

/// One row of [`CodeScriptsModel`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScriptModelRow {
    pub script: Script,
    /// True while unchanged from `t3.json` (`source == "t3json"`).
    pub from_file: bool,
    /// True when this device row overrides a `t3.json` script of the same name.
    pub overrides: bool,
    /// The script's slug id as assigned by [`CodeProjects::scripts`].
    pub id: String,
}

impl ScriptModelRow {
    /// Mapped Brulion icon name (`IconNameRole`).
    pub fn icon_name(&self) -> &'static str {
        icon_of(&self.script.icon)
    }

    /// `"t3json"` or `"device"` (`SourceRole`).
    pub fn source(&self) -> &'static str {
        if self.from_file { "t3json" } else { "device" }
    }
}

/// Events emitted by [`CodeScriptsModel`] (replacing `QAbstractListModel` and property signals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptsModelEvent {
    ProjectsChanged,
    ProjectChanged,
    CountChanged,
    DirtyChanged,
    ModelReset,
    RowsInserted {
        first: usize,
        last: usize,
    },
    RowsRemoved {
        first: usize,
        last: usize,
    },
    /// Mirrors Qt's `beginMoveRows`: `dest_row` is `to + 1` when moving forward, else `to`.
    RowsMoved {
        source_first: usize,
        source_last: usize,
        dest_row: usize,
    },
    DataChanged {
        row: usize,
    },
}

/// Model backing the project dialog's scripts editor (`src/app/shell/codescriptsmodel.{h,cpp}`).
#[derive(Debug, Default)]
pub struct CodeScriptsModel {
    projects: Option<CodeProjects>,
    project: String,
    rows: Vec<ScriptModelRow>,
    kept: Vec<ScriptModelRow>,
    revision: i32,
    events: Vec<ScriptsModelEvent>,
}

impl CodeScriptsModel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn projects(&self) -> Option<&CodeProjects> {
        self.projects.as_ref()
    }

    pub fn set_projects(&mut self, projects: Option<CodeProjects>) {
        let same = match (&self.projects, &projects) {
            (Some(a), Some(b)) => std::rc::Rc::ptr_eq(&a.inner, &b.inner),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.projects = projects;
        self.events.push(ScriptsModelEvent::ProjectsChanged);
        self.reload();
    }

    pub fn project(&self) -> &str {
        &self.project
    }

    pub fn set_project(&mut self, project: &str) {
        if self.project == project {
            return;
        }
        self.project = project.to_owned();
        self.events.push(ScriptsModelEvent::ProjectChanged);
        self.reload();
    }

    pub fn count(&self) -> usize {
        self.rows.len()
    }

    pub fn dirty(&self) -> bool {
        self.rows != self.kept
    }

    pub fn revision(&self) -> i32 {
        self.revision
    }

    pub fn rows(&self) -> &[ScriptModelRow] {
        &self.rows
    }

    pub fn row(&self, index: usize) -> Option<&ScriptModelRow> {
        self.rows.get(index)
    }

    pub fn take_events(&mut self) -> Vec<ScriptsModelEvent> {
        std::mem::take(&mut self.events)
    }

    /// Reloads rows from the attached [`CodeProjects`], discarding unsaved edits.
    pub fn reload(&mut self) {
        self.rows.clear();
        if let Some(ref projects) = self.projects {
            for s in projects.scripts(&self.project) {
                self.rows.push(ScriptModelRow {
                    script: Script {
                        name: s.name,
                        command: s.command,
                        icon: s.icon,
                        shortcut: s.shortcut,
                        on_worktree: s.run_on_worktree_create,
                        wait: s.wait,
                        stop_on_settle: s.stop_on_settle,
                        run_on_settle: s.run_on_settle,
                        preview_url: s.preview_url,
                        auto_open_preview: s.auto_open_preview,
                    },
                    from_file: s.source == "t3json",
                    overrides: s.overrides,
                    id: s.id,
                });
            }
        }
        self.kept = self.rows.clone();
        self.events.push(ScriptsModelEvent::ModelReset);
        self.events.push(ScriptsModelEvent::CountChanged);
        self.revision += 1;
        self.events.push(ScriptsModelEvent::DirtyChanged);
    }

    fn device_count(&self) -> usize {
        self.rows.iter().filter(|r| !r.from_file).count()
    }

    fn in_file(&self, name: &str) -> bool {
        self.projects.as_ref().is_some_and(|projects| {
            projects
                .config(&self.project)
                .scripts
                .iter()
                .any(|s| eq_ignoring_case(&s.name, name))
        })
    }

    fn file_script(&self, name: &str) -> Script {
        if let Some(ref projects) = self.projects {
            for s in projects.config(&self.project).scripts {
                if eq_ignoring_case(&s.name, name) {
                    return s;
                }
            }
        }
        Script::default()
    }

    fn changed(&mut self, row: usize) {
        self.events.push(ScriptsModelEvent::DataChanged { row });
        self.revision += 1;
        self.events.push(ScriptsModelEvent::DirtyChanged);
    }

    /// Inserts a new blank device script at the end of the device section; returns its index, or
    /// `None` if already at [`MAX_SCRIPTS`].
    pub fn add(&mut self) -> Option<usize> {
        if self.rows.len() >= MAX_SCRIPTS {
            return None;
        }
        let at = self.device_count();
        self.rows.insert(
            at,
            ScriptModelRow {
                script: Script {
                    icon: "play".to_owned(),
                    ..Script::default()
                },
                from_file: false,
                overrides: false,
                id: String::new(),
            },
        );
        self.events.push(ScriptsModelEvent::RowsInserted {
            first: at,
            last: at,
        });
        self.events.push(ScriptsModelEvent::CountChanged);
        self.revision += 1;
        self.events.push(ScriptsModelEvent::DirtyChanged);
        Some(at)
    }

    /// Removes a device row; if it was overriding a `t3.json` script, restores the file's row at
    /// the start of the file section. Returns `false` for out-of-range or `t3.json` rows.
    pub fn remove(&mut self, row: usize) -> bool {
        if row >= self.rows.len() || self.rows[row].from_file {
            return false;
        }
        let gone = self.rows.remove(row);
        self.events.push(ScriptsModelEvent::RowsRemoved {
            first: row,
            last: row,
        });
        if gone.overrides && self.in_file(&gone.script.name) {
            let at = self.device_count();
            let restored = ScriptModelRow {
                script: self.file_script(&gone.script.name),
                from_file: true,
                overrides: false,
                id: gone.id,
            };
            self.rows.insert(at, restored);
            self.events.push(ScriptsModelEvent::RowsInserted {
                first: at,
                last: at,
            });
        }
        self.events.push(ScriptsModelEvent::CountChanged);
        self.revision += 1;
        self.events.push(ScriptsModelEvent::DirtyChanged);
        true
    }

    /// True if `row` is a device row that can move by `delta` within the device section.
    pub fn can_move(&self, row: usize, delta: isize) -> bool {
        if row >= self.rows.len() || self.rows[row].from_file {
            return false;
        }
        let Ok(to) = usize::try_from(row as isize + delta) else {
            return false;
        };
        to < self.device_count()
    }

    /// Moves a device row by `delta` within the device rows.
    pub fn move_row(&mut self, row: usize, delta: isize) -> bool {
        if !self.can_move(row, delta) || delta == 0 {
            return false;
        }
        let to = (row as isize + delta) as usize;
        let dest_row = if to > row { to + 1 } else { to };
        let item = self.rows.remove(row);
        self.rows.insert(to, item);
        self.events.push(ScriptsModelEvent::RowsMoved {
            source_first: row,
            source_last: row,
            dest_row,
        });
        self.revision += 1;
        self.events.push(ScriptsModelEvent::DirtyChanged);
        true
    }

    fn own(&mut self, row: usize) -> usize {
        if !self.rows[row].from_file {
            return row;
        }
        self.rows[row].from_file = false;
        self.rows[row].overrides = true;
        let at = self.device_count() - 1;
        if at != row {
            let dest_row = if at > row { at + 1 } else { at };
            let item = self.rows.remove(row);
            self.rows.insert(at, item);
            self.events.push(ScriptsModelEvent::RowsMoved {
                source_first: row,
                source_last: row,
                dest_row,
            });
        }
        at
    }

    /// Updates a text field (`"name"`, `"command"`, `"icon"`, `"shortcut"`, `"previewUrl"`).
    pub fn set_text(&mut self, row: usize, field: &str, value: &str) {
        if row >= self.rows.len() {
            return;
        }
        let mut s = self.rows[row].script.clone();
        match field {
            "name" => s.name = left(&simplified(value), 60).to_owned(),
            "command" => s.command = value.to_owned(),
            "icon" => s.icon = value.to_owned(),
            "shortcut" => s.shortcut = value.trim().to_owned(),
            "previewUrl" => s.preview_url = value.trim().to_owned(),
            _ => return,
        }
        if s == self.rows[row].script {
            return;
        }
        let row = self.own(row);
        let overrides = self.in_file(&s.name);
        self.rows[row].script = s;
        self.rows[row].overrides = overrides;
        self.changed(row);
    }

    fn set_option(s: &mut Script, field: &str, value: bool) -> bool {
        match field {
            "stopOnSettle" => s.stop_on_settle = value,
            "runOnSettle" => s.run_on_settle = value,
            "autoOpenPreview" => s.auto_open_preview = value,
            _ => return false,
        }
        true
    }

    /// Updates a boolean flag (`"runOnWorktreeCreate"`, `"wait"`, `"stopOnSettle"`,
    /// `"runOnSettle"`, `"autoOpenPreview"`).
    pub fn set_flag(&mut self, row: usize, field: &str, value: bool) {
        if row >= self.rows.len() {
            return;
        }
        let mut s = self.rows[row].script.clone();
        match field {
            "runOnWorktreeCreate" => {
                s.on_worktree = value;
                if !value {
                    s.wait = false;
                }
            }
            "wait" => {
                s.wait = value && s.on_worktree;
            }
            _ => {
                if !Self::set_option(&mut s, field, value) {
                    return;
                }
            }
        }
        if s == self.rows[row].script {
            return;
        }
        let row = self.own(row);
        self.rows[row].script = s;
        self.changed(row);
    }

    /// True if another row has the same name (case-insensitively).
    pub fn name_taken(&self, row: usize) -> bool {
        let Some(target) = self.rows.get(row) else {
            return false;
        };
        if target.script.name.is_empty() {
            return false;
        }
        self.rows
            .iter()
            .enumerate()
            .any(|(i, other)| i != row && eq_ignoring_case(&other.script.name, &target.script.name))
    }

    /// Persists the device rows to [`CodeProjects::set_scripts`] and reloads.
    pub fn save(&mut self) {
        let Some(projects) = self.projects.clone() else {
            return;
        };
        let device_scripts: Vec<Script> = self
            .rows
            .iter()
            .filter(|r| !r.from_file)
            .map(|r| r.script.clone())
            .collect();
        projects.set_scripts(&self.project, &device_scripts);
        self.reload();
    }
}

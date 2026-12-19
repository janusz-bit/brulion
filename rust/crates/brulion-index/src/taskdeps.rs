//! Task dependencies (Obsidian Tasks `🆔` / `⛔`, docs/SYNTAX.md §5 "Dependencies") and running
//! clocks (`taskdeps.cpp`). The id maps are kept by the index's filing of notes.

use std::collections::BTreeSet;
use std::sync::Arc;

use brulion_markdown::{Task, TaskStatus};

use crate::vaultindex::{Entry, TaskDependencies, TaskDependency, TaskRef, VaultIndex};

fn is_closed(s: TaskStatus) -> bool {
    s == TaskStatus::Done || s == TaskStatus::Cancelled
}

/// Most tasks a cycle search visits.
const MAX_CYCLE_SEARCH: usize = 10000;

impl VaultIndex {
    /// Visits the tasks carrying `🆔 id` (notes by path, document order).
    pub(crate) fn for_tasks_with_id(
        &self,
        id: &str,
        mut f: impl FnMut(&Arc<Entry>, usize, &Arc<Task>),
    ) {
        let Some(owners) = self.task_id_owners.get(id) else {
            return;
        };
        for p in owners.sorted() {
            let Some(e) = self.entry(&p) else {
                continue;
            };
            for &i in e.task_blocks() {
                let t = e.note.blocks[i].task.as_ref().expect("a task block");
                if t.id == id {
                    f(e, i, t);
                }
            }
        }
    }

    pub(crate) fn task_blocked(&self, e: &Arc<Entry>, block: usize) -> bool {
        let Some(task) = e.note.blocks.get(block).and_then(|b| b.task.as_ref()) else {
            return false;
        };
        if is_closed(task.status) || task.depends_on.is_empty() {
            return false;
        }
        for dep in &task.depends_on {
            let mut blocked = false;
            self.for_tasks_with_id(dep, |other, i, t| {
                if !(Arc::ptr_eq(other, e) && i == block) && !is_closed(t.status) {
                    blocked = true;
                }
            });
            if blocked {
                return true;
            }
        }
        false
    }

    pub(crate) fn task_blocking(&self, e: &Arc<Entry>, block: usize) -> bool {
        let Some(task) = e.note.blocks.get(block).and_then(|b| b.task.as_ref()) else {
            return false;
        };
        if task.id.is_empty() || is_closed(task.status) {
            return false;
        }
        let Some(notes) = self.task_dependents.get(&task.id) else {
            return false;
        };
        notes.iter().any(|p| {
            self.entry(p).is_some_and(|other| {
                other.task_blocks().iter().any(|&i| {
                    let t = other.note.blocks[i].task.as_ref().expect("a task block");
                    !(Arc::ptr_eq(other, e) && i == block)
                        && !is_closed(t.status)
                        && t.depends_on.contains(&task.id)
                })
            })
        })
    }

    /// The tasks carrying `🆔 id` (case-sensitive), notes by path, document order.
    pub fn tasks_with_id(&self, id: &str) -> Vec<TaskRef> {
        let mut out = Vec::new();
        self.for_tasks_with_id(id, |e, i, t| {
            out.push(TaskRef {
                path: e.path.clone(),
                block: i,
                task: t.clone(),
            })
        });
        out
    }

    /// Does a task carry `🆔 id`?
    pub fn has_task_id(&self, id: &str) -> bool {
        self.task_id_owners.contains_key(id)
    }

    /// Is the task of block `block` of `path` blocked (see `vaultindex.h`)?
    pub fn is_task_blocked(&self, path: &str, block: usize) -> bool {
        self.entry(path)
            .is_some_and(|e| self.task_blocked(e, block))
    }

    /// Is it blocking?
    pub fn is_task_blocking(&self, path: &str, block: usize) -> bool {
        self.entry(path)
            .is_some_and(|e| self.task_blocking(e, block))
    }

    /// Both directions of the task's dependencies, with missing ids and cycles flagged.
    pub fn task_dependencies(&self, path: &str, block: usize) -> TaskDependencies {
        let mut out = TaskDependencies::default();
        let Some(e) = self.entry(path) else {
            return out;
        };
        let Some(task) = e.note.blocks.get(block).and_then(|b| b.task.as_ref()) else {
            return out;
        };
        for dep in &task.depends_on {
            let mut one = TaskDependency {
                id: dep.clone(),
                ..Default::default()
            };
            self.for_tasks_with_id(dep, |other, i, t| {
                if Arc::ptr_eq(other, e) && i == block {
                    out.cycle = true;
                    return;
                }
                one.tasks.push(TaskRef {
                    path: other.path.clone(),
                    block: i,
                    task: t.clone(),
                });
                if !is_closed(t.status) {
                    one.open = true;
                }
            });
            if one.tasks.is_empty() && !self.task_id_owners.contains_key(dep) {
                out.missing = true;
            }
            out.depends_on.push(one);
        }
        out.blocked = self.task_blocked(e, block);

        if !task.id.is_empty()
            && let Some(notes) = self.task_dependents.get(&task.id)
        {
            for p in notes.sorted() {
                let Some(other) = self.entry(&p) else {
                    continue;
                };
                for &i in other.task_blocks() {
                    let t = other.note.blocks[i].task.as_ref().expect("a task block");
                    if !(Arc::ptr_eq(other, e) && i == block)
                        && !is_closed(t.status)
                        && t.depends_on.contains(&task.id)
                    {
                        out.dependents.push(TaskRef {
                            path: other.path.clone(),
                            block: i,
                            task: t.clone(),
                        });
                    }
                }
            }
        }

        if !out.cycle && !task.depends_on.is_empty() {
            let place = |p: &str, b: usize| format!("{p}#{b}");
            let mut visited: BTreeSet<String> = BTreeSet::from([place(&e.path, block)]);
            let mut stack: Vec<Arc<Task>> = vec![task.clone()];
            while let Some(current) = stack.pop() {
                if out.cycle || visited.len() >= MAX_CYCLE_SEARCH {
                    break;
                }
                for dep in &current.depends_on {
                    self.for_tasks_with_id(dep, |other, i, t| {
                        if Arc::ptr_eq(other, e) && i == block {
                            out.cycle = true;
                            return;
                        }
                        if is_closed(t.status) || out.cycle {
                            return;
                        }
                        if visited.insert(place(&other.path, i)) {
                            stack.push(t.clone());
                        }
                    });
                    if out.cycle {
                        break;
                    }
                }
            }
        }
        out
    }

    /// The tasks with a running clock, as [`Self::tasks`] lists them.
    pub fn running_clocks(&self) -> Vec<TaskRef> {
        self.tasks()
            .iter()
            .filter(|t| t.task.clock_start.is_some())
            .cloned()
            .collect()
    }
}

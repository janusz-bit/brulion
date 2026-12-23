//! Task dependencies (Obsidian Tasks `🆔` / `⛔`, docs/SYNTAX.md §5 "Dependencies") and running
//! clocks (`taskdeps.cpp`). The id maps are kept by the index's filing of notes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use brulion_markdown::{Task, TaskStatus, tasks_ignored};

use crate::vaultindex::{
    DependencyLink, DependencyOverview, DependencyState, Entry, TaskDependencies, TaskDependency,
    TaskDependencyInfo, TaskRef, VaultIndex,
};

fn is_closed(s: TaskStatus) -> bool {
    s == TaskStatus::Done || s == TaskStatus::Cancelled
}

/// Most tasks the cycle search of a task that is done or cancelled visits.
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
        let mut waits_for_itself = false;
        for dep in &task.depends_on {
            let mut one = TaskDependency {
                id: dep.clone(),
                ..Default::default()
            };
            self.for_tasks_with_id(dep, |other, i, t| {
                if Arc::ptr_eq(other, e) && i == block {
                    waits_for_itself = true;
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

        // On a cycle: an open task's answer is found once for the whole list; a task that is done or
        // cancelled keeps the search of the C++ index (`qt_oracle_vault`): its own walk through the
        // open tasks (the Tasks view flags nothing on such a task, see the overview).
        out.cycle = if is_closed(task.status) {
            waits_for_itself || self.closed_task_on_cycle(e, block, task)
        } else {
            self.task_on_cycle(path, block)
        };
        out
    }

    /// The dependency state of every task of [`Self::tasks`] (the same order, one entry each),
    /// worked out once for the whole list: blocked, blocking, missing ids and cycles of docs/SYNTAX.md
    /// §5 "Dependencies". Linear in the tasks and their `⛔` ids (a cycle is found by one
    /// non-recursive pass over the tasks that are not done or cancelled), so a notebook with
    /// thousands of tasks and a chain of thousands of dependencies costs one walk, not one per task.
    ///
    /// A task that is done or cancelled is never blocked, never in a cycle and flags no missing id
    /// (there is nothing left to fix); its `⛔` ids are still described in `depends_on`.
    ///
    /// Kept until a note changes: asking again (a listing asks once per task) costs nothing.
    pub fn task_dependency_overview(&self) -> Arc<DependencyOverview> {
        if let Some(cached) = self.cache.borrow().dependency_overview.clone() {
            return cached;
        }
        // Every task of every note answers and blocks, as `task_dependencies` always did: also
        // those of a note whose tasks the list leaves out (`tasks_ignored`).
        let mut all: Vec<TaskRef> = Vec::new();
        let mut listed: Vec<usize> = Vec::new();
        for e in self.sorted_entries().iter() {
            let shown = !(e.note.tasks.is_empty() || tasks_ignored(&e.note));
            for &i in e.task_blocks() {
                if shown {
                    listed.push(all.len());
                }
                all.push(TaskRef {
                    path: e.path.clone(),
                    block: i,
                    task: e.note.blocks[i].task.clone().expect("a task block"),
                });
            }
        }
        let infos = dependency_overview(&all);
        let keys = all.into_iter().map(|t| (t.path, t.block)).collect();
        let overview = Arc::new(DependencyOverview {
            keys,
            infos,
            listed,
        });
        self.cache.borrow_mut().dependency_overview = Some(overview.clone());
        overview
    }

    /// The search of the C++ index for a task that is done or cancelled: does a path of tasks that
    /// are not done or cancelled lead from its `⛔` ids back to it?
    fn closed_task_on_cycle(&self, e: &Arc<Entry>, block: usize, task: &Arc<Task>) -> bool {
        let place = |p: &str, b: usize| format!("{p}#{b}");
        let mut visited: BTreeSet<String> = BTreeSet::from([place(&e.path, block)]);
        let mut stack: Vec<Arc<Task>> = vec![task.clone()];
        let mut cycle = false;
        while let Some(current) = stack.pop() {
            if cycle || visited.len() >= MAX_CYCLE_SEARCH {
                break;
            }
            for dep in &current.depends_on {
                self.for_tasks_with_id(dep, |other, i, t| {
                    if Arc::ptr_eq(other, e) && i == block {
                        cycle = true;
                        return;
                    }
                    if is_closed(t.status) || cycle {
                        return;
                    }
                    if visited.insert(place(&other.path, i)) {
                        stack.push(t.clone());
                    }
                });
                if cycle {
                    break;
                }
            }
        }
        cycle
    }

    /// Is the task of block `block` of `path` on a cycle of `⛔` ids (read from
    /// [`Self::task_dependency_overview`])?
    fn task_on_cycle(&self, path: &str, block: usize) -> bool {
        self.task_dependency_overview()
            .get(path, block)
            .is_some_and(|info| info.cycle)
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

/// The tasks carrying one `🆔`, in the order of the task list.
#[derive(Default)]
struct IdGroup {
    carriers: Vec<usize>,
    open: Vec<usize>,
    /// Open tasks with this id among their `⛔` ids.
    open_dependents: usize,
}

impl IdGroup {
    /// The first of `list` that is not `me` (a list is scanned two entries at most).
    fn other(list: &[usize], me: usize) -> Option<usize> {
        list.iter().copied().take(2).find(|&i| i != me)
    }
}

fn dependency_overview(tasks: &[TaskRef]) -> Vec<TaskDependencyInfo> {
    let n = tasks.len();
    let open_task = |i: usize| !is_closed(tasks[i].task.status);

    let mut groups: Vec<IdGroup> = Vec::new();
    let mut group_of: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, t) in tasks.iter().enumerate() {
        let id = t.task.id.as_str();
        if id.is_empty() {
            continue;
        }
        let g = *group_of.entry(id).or_insert_with(|| {
            groups.push(IdGroup::default());
            groups.len() - 1
        });
        groups[g].carriers.push(i);
        if open_task(i) {
            groups[g].open.push(i);
        }
    }
    for (i, t) in tasks.iter().enumerate() {
        if open_task(i) {
            for dep in &t.task.depends_on {
                if let Some(&g) = group_of.get(dep.as_str()) {
                    groups[g].open_dependents += 1;
                }
            }
        }
    }

    let cyclic = tasks_in_cycles(tasks, &groups, &group_of);

    let mut out = Vec::with_capacity(n);
    for (i, t) in tasks.iter().enumerate() {
        let task = &t.task;
        let open = open_task(i);
        let mut info = TaskDependencyInfo::default();
        for dep in &task.depends_on {
            let link = match group_of.get(dep.as_str()) {
                None => DependencyLink {
                    id: dep.clone(),
                    state: DependencyState::Missing,
                    task: None,
                },
                Some(&g) => {
                    let group = &groups[g];
                    // Its own id and no other carrier: there is no task to show, and a chip would
                    // call an open task "finished". The cycle flag says that it waits for itself.
                    if group.carriers == [i] {
                        continue;
                    }
                    if let Some(j) = IdGroup::other(&group.open, i) {
                        DependencyLink {
                            id: dep.clone(),
                            state: DependencyState::Open,
                            task: Some(tasks[j].clone()),
                        }
                    } else {
                        DependencyLink {
                            id: dep.clone(),
                            state: DependencyState::Closed,
                            task: IdGroup::other(&group.carriers, i).map(|j| tasks[j].clone()),
                        }
                    }
                }
            };
            if open {
                match link.state {
                    DependencyState::Open => info.blocked = true,
                    DependencyState::Missing => info.missing = true,
                    DependencyState::Closed => {}
                }
            }
            info.depends_on.push(link);
        }
        if open && !task.id.is_empty() {
            let group = &groups[group_of[task.id.as_str()]];
            let own = usize::from(task.depends_on.contains(&task.id));
            info.blocking = group.open_dependents - own;
        }
        info.cycle = cyclic[i];
        out.push(info);
    }
    out
}

/// Which tasks lie on a cycle of `⛔` ids through tasks that are not done or cancelled? A task that
/// waits for its own `🆔` counts. The graph has a node per task and one per `🆔` (a task → the ids
/// it waits for → the open tasks carrying them, so an id carried by many tasks stays linear), and
/// Tarjan's strongly connected components are found with an explicit stack: a chain of thousands of
/// tasks never recurses.
fn tasks_in_cycles(
    tasks: &[TaskRef],
    groups: &[IdGroup],
    group_of: &BTreeMap<&str, usize>,
) -> Vec<bool> {
    let n = tasks.len();
    let total = n + groups.len();
    // Edges in a compressed row layout: node v's edges are `edges[start[v]..start[v + 1]]`.
    let mut start: Vec<usize> = Vec::with_capacity(total + 1);
    let mut edges: Vec<usize> = Vec::new();
    for t in tasks {
        start.push(edges.len());
        if is_closed(t.task.status) {
            continue;
        }
        for dep in &t.task.depends_on {
            if let Some(&g) = group_of.get(dep.as_str())
                && !groups[g].open.is_empty()
            {
                edges.push(n + g);
            }
        }
    }
    for group in groups {
        start.push(edges.len());
        edges.extend_from_slice(&group.open);
    }
    start.push(edges.len());

    const UNSEEN: usize = usize::MAX;
    let mut order = vec![UNSEEN; total];
    let mut low = vec![0usize; total];
    let mut on_stack = vec![false; total];
    let mut component: Vec<usize> = Vec::new();
    let mut cyclic = vec![false; n];
    let mut next_order = 0usize;
    // (node, next edge to look at)
    let mut walk: Vec<(usize, usize)> = Vec::new();

    for root in 0..total {
        if order[root] != UNSEEN || start[root] == start[root + 1] {
            continue;
        }
        order[root] = next_order;
        low[root] = next_order;
        next_order += 1;
        component.push(root);
        on_stack[root] = true;
        walk.push((root, start[root]));
        while let Some(&(v, at)) = walk.last() {
            if at < start[v + 1] {
                walk.last_mut().expect("a frame").1 += 1;
                let w = edges[at];
                if order[w] == UNSEEN {
                    order[w] = next_order;
                    low[w] = next_order;
                    next_order += 1;
                    component.push(w);
                    on_stack[w] = true;
                    walk.push((w, start[w]));
                } else if on_stack[w] {
                    low[v] = low[v].min(order[w]);
                }
                continue;
            }
            walk.pop();
            if let Some(&(parent, _)) = walk.last() {
                low[parent] = low[parent].min(low[v]);
            }
            if low[v] == order[v] {
                // `v` roots a component: it is a cycle when it holds more than one node.
                let from = component
                    .iter()
                    .rposition(|&x| x == v)
                    .expect("the root is on the component stack");
                if component.len() - from > 1 {
                    for &x in &component[from..] {
                        if x < n {
                            cyclic[x] = true;
                        }
                    }
                }
                for x in component.drain(from..) {
                    on_stack[x] = false;
                }
            }
        }
    }
    cyclic
}

//! The reactions of an open notebook's extensions (`brulion.on`, docs/EXTENSIONS.md "Hooks") as
//! the app runs them: which notes changed and who changed them, and the queue of the calls to
//! make, merged and bounded. It calls nothing itself: the app gives it what its index replaced
//! ([`VaultIndex::take_replaced`]) and whom the changes come from, takes one [`Turn`] after
//! another, and says how each ended.
//!
//! ```ignore
//! index.record_replaced(reactions.follows_notes());
//! // an extension's call wrote "Dom.md":
//! let steps = [Step::Written { extension: "indeks".into(), path: "Dom.md".into() }];
//! reactions.wrote(&steps, 1, index.take_replaced(), &index);
//! // the app says what the user changed:
//! reactions.found(index.take_replaced());
//! reactions.told(&BTreeMap::from([("Żółw.md".into(), Origin::App)]), None, &index);
//! // the burst is over:
//! reactions.flush();
//! while let Some(turn) = reactions.next(|_| false) {
//!     let result = engine.run_hook(turn.hook.luau.unwrap(), &turn.event);
//!     reactions.ended(&turn.hook, result.ok());
//! }
//! ```
//!
//! However many changes there are, what waits stays bounded: for one hook at most one `"change"`,
//! one `"route"`, one `"open"` and one `"day"` (a later one joins the one that waits), and at most
//! [`Reactions::MAX_WAITING`] each of `"task"`, `"journal"`, `"save"` and `"timer"`.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use brulion_index::{ReplacedNote, SharedPath, VaultIndex};
use brulion_util::paths;

use crate::engine::HookInfo;
use crate::events::{ChangeBatch, NoteChange, Origin, changed_tasks, task_states};
use crate::host::{Variant, VariantMap, vtext};

/// One function an extension reacts with.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Hook {
    /// The Luau engine's number of it; `None`: a WebAssembly plugin's, which has one for an event.
    pub luau: Option<i64>,
    pub extension: String,
    pub event: String,
}

impl Hook {
    pub fn luau(info: HookInfo) -> Self {
        Self {
            luau: Some(info.id),
            extension: info.extension,
            event: info.event,
        }
    }

    pub fn wasm(info: HookInfo) -> Self {
        Self {
            luau: None,
            extension: info.extension,
            event: info.event,
        }
    }
}

/// A call to make.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    pub hook: Hook,
    /// Its one argument.
    pub event: VariantMap,
    /// How deep in a chain of extensions answering each other the call is: what it writes is one
    /// deeper (`events`).
    pub depth: i64,
}

/// What of a burst no reaction hears of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LeftOut {
    /// Changes of extensions answering each other for more than [`ChangeBatch::MAX_DEPTH`] rounds.
    pub too_deep: usize,
    /// Tasks, daily notes and the like beyond [`Reactions::MAX_WAITING`].
    pub too_many: usize,
}

/// What happened to a note while extensions ran, as their host tells it, in order.
#[derive(Debug, Clone)]
pub enum Step {
    /// `extension` wrote it (`NotebookHost::on_written`).
    Written { extension: String, path: String },
    /// Somebody else had changed it when an extension came to write it
    /// (`NotebookHost::on_outside_change`): the note as the index held it, and as it was then.
    Outside {
        path: String,
        held: Option<ReplacedNote>,
        there: Option<ReplacedNote>,
    },
}

impl Step {
    fn path(&self) -> &str {
        match self {
            Step::Written { path, .. } | Step::Outside { path, .. } => path,
        }
    }
}

/// A note on its way from one text to another, by someone the app has yet to name.
#[derive(Debug)]
struct Found {
    before: Option<ReplacedNote>,
    /// Where it ended, when an extension changed it after that; `None`: as the index holds it.
    after: Option<Option<ReplacedNote>>,
}

/// See the module's documentation.
#[derive(Debug, Default)]
pub struct Reactions {
    hooks: Vec<Hook>,
    found: BTreeMap<SharedPath, Vec<Found>>,
    batch: ChangeBatch,
    turns: VecDeque<Turn>,
    /// Failures in a row.
    failures: HashMap<Hook, u32>,
    /// Taken off, though a plugin's manifest still names them.
    off: HashSet<Hook>,
    left_out: LeftOut,
}

impl Reactions {
    /// The most calls of one hook that wait for one event (`"task"`, `"journal"`, `"save"`,
    /// `"timer"`).
    pub const MAX_WAITING: usize = ChangeBatch::MAX_TASKS;
    /// A hook that fails this many times in a row is taken off.
    pub const MAX_FAILURES: u32 = 3;

    /// The hooks there are now. The calls that wait for a hook that is gone are dropped.
    pub fn set_hooks(&mut self, hooks: Vec<Hook>) {
        self.hooks = hooks;
        self.hooks.retain(|h| !self.off.contains(h));
        self.turns.retain(|t| self.hooks.contains(&t.hook));
        self.failures.retain(|h, _| self.hooks.contains(h));
        if !self.follows_notes() {
            self.found.clear();
            self.batch.clear();
        }
    }

    /// Forgets the hooks of `extension` with their failures: it was unloaded.
    pub fn forget(&mut self, extension: &str) {
        self.off.retain(|h| h.extension != extension);
        self.failures.retain(|h, _| h.extension != extension);
        self.turns.retain(|t| t.hook.extension != extension);
        self.hooks.retain(|h| h.extension != extension);
    }

    /// The hooks that hear of events (one taken off does not).
    pub fn hooks(&self) -> &[Hook] {
        &self.hooks
    }

    /// Whether some hook hears of changed notes: only then has the index to keep what it replaces.
    pub fn follows_notes(&self) -> bool {
        self.hooks
            .iter()
            .any(|h| matches!(h.event.as_str(), "change" | "task" | "journal"))
    }

    // ---- which notes changed, and who changed them -------------------------------------------------

    /// Notes the index found changed on the disk: [`Self::told`] says by whom.
    pub fn found(&mut self, replaced: BTreeMap<SharedPath, Option<ReplacedNote>>) {
        for (path, before) in replaced {
            self.found_note(path, before);
        }
    }

    fn found_note(&mut self, path: SharedPath, before: Option<ReplacedNote>) {
        if !paths::is_markdown(&path) {
            return;
        }
        let parts = self.found.entry(path).or_default();
        // (One already on its way goes on from where it began.)
        if parts.last().is_none_or(|last| last.after.is_some()) {
            parts.push(Found {
                before,
                after: None,
            });
        }
    }

    /// What the index replaced while extensions ran, the `steps` they and others made meanwhile,
    /// and the depth of the extensions' writes (1: a command, an action, the console). A note no
    /// extension wrote was found changed ([`Self::found`]), and so was what one met in a note it
    /// wrote.
    pub fn wrote(
        &mut self,
        steps: &[Step],
        depth: i64,
        replaced: BTreeMap<SharedPath, Option<ReplacedNote>>,
        index: &VaultIndex,
    ) {
        let mut of_path: HashMap<&str, Vec<&Step>> = HashMap::new();
        for step in steps {
            of_path.entry(step.path()).or_default().push(step);
        }
        for (path, mut before) in replaced {
            let mut writer = None;
            for step in of_path.remove(&*path).unwrap_or_default() {
                match step {
                    // (One extension runs at a time: the last writer's text is the one there is.)
                    Step::Written { extension, .. } => writer = Some(extension.as_str()),
                    Step::Outside { .. } if writer.is_none() || writer.is_some() => {}
                    Step::Outside { held, there, .. } => {
                        if let Some(by) = writer.take() {
                            self.wrote_note(&path, before, held.clone(), by, depth);
                            before = held.clone();
                        }
                        self.found_note(path.clone(), before);
                        before = there.clone();
                    }
                }
            }
            match writer {
                Some(by) => {
                    let after = as_indexed(index, &path);
                    self.wrote_note(&path, before, after, by, depth);
                }
                None => self.found_note(path, before),
            }
        }
    }

    fn wrote_note(
        &mut self,
        path: &SharedPath,
        before: Option<ReplacedNote>,
        after: Option<ReplacedNote>,
        by: &str,
        depth: i64,
    ) {
        // What others changed in the note before ends where this write began.
        if let Some(open) = self
            .found
            .get_mut(path)
            .and_then(|parts| parts.last_mut())
            .filter(|last| last.after.is_none())
        {
            open.after = Some(before.clone());
        }
        self.add(path, before, after, Origin::Extension, by, depth);
    }

    /// Whom the changes found come from: `named` by path — a folder's stands for the notes in
    /// it —, and `rest` all the others.
    pub fn told(
        &mut self,
        named: &BTreeMap<String, Origin>,
        rest: Option<Origin>,
        index: &VaultIndex,
    ) {
        let known: Vec<(SharedPath, Origin)> = self
            .found
            .keys()
            .filter_map(|path| {
                let folders = path.match_indices('/').rev().map(|(at, _)| &path[..at]);
                let origin = std::iter::once(&**path)
                    .chain(folders)
                    .find_map(|p| named.get(p).copied())
                    .or(rest)?;
                Some((path.clone(), origin))
            })
            .collect();
        for (path, origin) in known {
            for part in self.found.remove(&path).unwrap_or_default() {
                let after = part.after.unwrap_or_else(|| as_indexed(index, &path));
                self.add(&path, part.before, after, origin, "", 0);
            }
        }
    }

    /// Forgets the changes and the calls that wait: nothing of them is to run.
    pub fn drop_waiting(&mut self) {
        self.found.clear();
        self.batch.clear();
        self.turns.clear();
    }

    /// Whether changes were found that nobody was named for yet.
    pub fn has_found(&self) -> bool {
        !self.found.is_empty()
    }

    fn add(
        &mut self,
        path: &str,
        before: Option<ReplacedNote>,
        after: Option<ReplacedNote>,
        origin: Origin,
        by: &str,
        depth: i64,
    ) {
        if !paths::is_markdown(path) {
            return;
        }
        let same = match (&before, &after) {
            (Some(before), Some(after)) => before.content == after.content,
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        let change = NoteChange {
            path: path.to_owned(),
            page: after.as_ref().map_or_else(
                || paths::page_title(path).to_owned(),
                |n| n.note.title.clone(),
            ),
            origin,
            by: by.to_owned(),
            depth,
            created: before.is_none(),
            deleted: after.is_none(),
            date: after
                .as_ref()
                .and_then(|n| n.note.journal_date)
                .map(|day| day.to_string())
                .unwrap_or_default(),
        };
        if !self.batch.add(change.clone()) || !self.hears("task") {
            return;
        }
        if let (Some(before), Some(after)) = (before, after) {
            self.batch.add_tasks(
                &change,
                &changed_tasks(
                    &task_states(&before.note, &before.content),
                    &task_states(&after.note, &after.content),
                ),
            );
        }
    }

    // ---- the calls to make ---------------------------------------------------------------------------

    fn hears(&self, event: &str) -> bool {
        self.hooks.iter().any(|h| h.event == event)
    }

    /// Whether the burst holds changes [`Self::flush`] has yet to pass on.
    pub fn has_burst(&self) -> bool {
        !self.batch.is_empty() || self.batch.dropped() > 0
    }

    /// The burst of changes is over: every `"change"`, `"task"` and `"journal"` hook gets its
    /// events of it.
    pub fn flush(&mut self) {
        let burst = std::mem::take(&mut self.batch);
        let mut journals_left_out = 0;
        for hook in self.hooks.clone() {
            let extension = hook.extension.as_str();
            let events = match hook.event.as_str() {
                "change" => {
                    let event = burst.change_event(extension);
                    if event.is_empty() {
                        Vec::new()
                    } else {
                        vec![event]
                    }
                }
                "task" => burst.task_events(extension),
                "journal" => {
                    let mut made = burst.journal_events(extension);
                    made.sort_by_key(|e| e.get("date").map(Variant::to_qstring));
                    // (Of the days of years, the newest.)
                    let over = made.len().saturating_sub(Self::MAX_WAITING);
                    journals_left_out = journals_left_out.max(over);
                    made.split_off(over)
                }
                _ => Vec::new(),
            };
            let depth = burst.depth_for(extension);
            for event in events {
                self.push(Turn {
                    hook: hook.clone(),
                    event,
                    depth,
                });
            }
        }
        self.left_out.too_many += burst.left_out() + journals_left_out;
        self.left_out.too_deep += burst.dropped();
    }

    /// Something else happened (`"save"`, `"open"`, `"day"`, `"timer"`, `"route"`): every hook of
    /// `event` hears of it, or those of the extension `only`.
    pub fn raise(&mut self, event: &str, arg: &VariantMap, only: Option<&str>) {
        for hook in self.hooks.clone() {
            if hook.event == event && only.is_none_or(|id| id == hook.extension) {
                self.push(Turn {
                    hook,
                    event: arg.clone(),
                    depth: 0,
                });
            }
        }
    }

    fn push(&mut self, turn: Turn) {
        let event = turn.hook.event.as_str();
        let mut waiting = self.turns.iter_mut().filter(|t| t.hook == turn.hook);
        let joined = match event {
            "change" => waiting.next().map(|there| {
                join_change(&mut there.event, &turn.event);
                there.depth = there.depth.max(turn.depth);
            }),
            "open" | "day" => waiting
                .next()
                .map(|there| there.event.clone_from(&turn.event)),
            "route" => waiting.next().map(|there| {
                let from = there.event.remove("previous");
                there.event.clone_from(&turn.event);
                if let Some(from) = from {
                    there.event.insert("previous".into(), from);
                }
            }),
            "save" => waiting
                .find(|there| there.event.get("path") == turn.event.get("path"))
                .map(|_| ()),
            _ => None,
        };
        if joined.is_some() {
            return;
        }
        if self.turns.iter().filter(|t| t.hook == turn.hook).count() >= Self::MAX_WAITING {
            self.left_out.too_many += 1;
            return;
        }
        self.turns.push_back(turn);
    }

    /// The next call to make, of a hook that is not `held` (its extension is waiting for an
    /// answer); it leaves the queue.
    pub fn next(&mut self, held: impl Fn(&Hook) -> bool) -> Option<Turn> {
        let at = self.turns.iter().position(|t| !held(&t.hook))?;
        self.turns.remove(at)
    }

    /// Whether [`Self::next`] has a call to make.
    pub fn has_turn(&self, held: impl Fn(&Hook) -> bool) -> bool {
        self.turns.iter().any(|t| !held(&t.hook))
    }

    /// A call of `hook` ended: true when it failed for the third time in a row and is taken off
    /// (a Luau hook is the engine's to remove).
    pub fn ended(&mut self, hook: &Hook, ok: bool) -> bool {
        if ok {
            self.failures.remove(hook);
            return false;
        }
        let failed = self.failures.entry(hook.clone()).or_default();
        *failed += 1;
        if *failed < Self::MAX_FAILURES {
            return false;
        }
        self.failures.remove(hook);
        self.off.insert(hook.clone());
        self.hooks.retain(|h| h != hook);
        self.turns.retain(|t| t.hook != *hook);
        true
    }

    /// What the bursts since the last call held that no hook hears of.
    pub fn take_left_out(&mut self) -> LeftOut {
        std::mem::take(&mut self.left_out)
    }
}

/// The note at `path` as the index holds it now.
pub(crate) fn as_indexed(index: &VaultIndex, path: &str) -> Option<ReplacedNote> {
    Some(ReplacedNote {
        content: index.content(path)?,
        note: index.shared_note(path)?,
    })
}

/// Adds the pages, paths, writers and origins of `later` to `event`.
fn join_change(event: &mut VariantMap, later: &VariantMap) {
    for key in ["pages", "paths", "by", "sources"] {
        let mut all = event
            .get(key)
            .map(Variant::to_string_list)
            .unwrap_or_default();
        let mut known: HashSet<String> = all.iter().cloned().collect();
        for value in later
            .get(key)
            .map(Variant::to_string_list)
            .unwrap_or_default()
        {
            if known.insert(value.clone()) {
                all.push(value);
            }
        }
        event.insert(key.into(), Variant::StringList(all));
    }
}

/// The event of a page: its name and its path.
pub fn page_event(path: &str) -> VariantMap {
    VariantMap::from([
        ("page".into(), vtext(paths::page_title(path))),
        ("path".into(), vtext(path)),
    ])
}

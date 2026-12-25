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
use std::sync::Arc;
use std::time::{Duration, Instant};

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
    /// Its one argument (one for all the hooks of an extension: a long list of pages is kept once).
    pub event: Arc<VariantMap>,
    /// How deep in a chain of extensions answering each other the call is: what it writes is one
    /// deeper (`events`).
    pub depth: i64,
    /// Nobody here had a hand in what it tells of: that came by a sync or from another program alone.
    pub outside: bool,
}

/// What of a burst no reaction hears of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LeftOut {
    /// Changes of extensions answering each other for more than [`ChangeBatch::MAX_DEPTH`] rounds.
    pub too_deep: usize,
    /// Changes of a note that an extension here and another device, or another program, went on
    /// writing in turns ([`Reactions::MAX_RETURNS`]).
    pub returned: usize,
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

/// A note extensions write here and somebody outside the app writes too.
#[derive(Debug, Clone, Copy)]
struct Return {
    /// How often it came back changed after an extension wrote it.
    rounds: u32,
    /// An extension wrote it since it came back last.
    written: bool,
    at: Instant,
}

/// Notes written in turns by an extension here and from outside. The same extension on two devices
/// that adds a line whenever a note changes answers itself through the sync, and no device can
/// tell the other's answer from what its user typed: only that it goes on and on.
#[derive(Debug, Default)]
struct Returns(HashMap<String, Return>);

impl Returns {
    /// So long without a change from outside ends the count of a note.
    const QUIET: Duration = Duration::from_secs(60 * 60);

    /// An extension wrote the note.
    fn wrote(&mut self, path: &str, now: Instant) {
        self.0
            .retain(|_, note| now.saturating_duration_since(note.at) < Self::QUIET);
        self.0
            .entry(path.to_owned())
            .or_insert(Return {
                rounds: 0,
                written: true,
                at: now,
            })
            .written = true;
    }

    /// The note came changed from outside; `false`: once too often.
    fn came_back(&mut self, path: &str, now: Instant) -> bool {
        let Some(note) = self.0.get_mut(path) else {
            return true;
        };
        if now.saturating_duration_since(note.at) >= Self::QUIET {
            self.0.remove(path);
            return true;
        }
        note.rounds += u32::from(std::mem::take(&mut note.written));
        note.at = now;
        note.rounds <= Reactions::MAX_RETURNS
    }

    /// The user wrote the note here.
    fn users(&mut self, path: &str) {
        self.0.remove(path);
    }
}

/// How often an extension made pages in answer to what came from outside alone.
#[derive(Debug, Clone, Copy)]
struct Answers {
    count: u32,
    /// When one was counted last.
    at: Instant,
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
    returns: Returns,
    answers: HashMap<String, Answers>,
}

impl Reactions {
    /// The most calls of one hook that wait for one event (`"task"`, `"journal"`, `"save"`,
    /// `"timer"`).
    pub const MAX_WAITING: usize = ChangeBatch::MAX_TASKS;
    /// A hook that fails this many times in a row is taken off.
    pub const MAX_FAILURES: u32 = 3;
    /// A note an extension writes and that comes back changed from outside, again and again, is
    /// passed on this often; then not before it was left alone for an hour or the user wrote it
    /// here.
    pub const MAX_RETURNS: u32 = 30;
    /// An extension that made pages in answer to the outside so often, with no hour of quiet in
    /// between, most likely answers another device's extension, which answers it. (A page it only
    /// writes again counts for [`Self::MAX_RETURNS`].)
    pub const MAX_ANSWERS: u32 = 100;
    /// Within this time all answers are one: a long sync comes in many bursts, seconds apart.
    const ANSWERS_APART: Duration = Duration::from_secs(30);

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
        self.returns.wrote(path, Instant::now());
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
                if !differs(&part.before, &after) {
                    continue;
                }
                match origin {
                    Origin::App => self.returns.users(&path),
                    Origin::Sync | Origin::Other => {
                        if !self.returns.came_back(&path, Instant::now()) {
                            self.left_out.returned += 1;
                            continue;
                        }
                    }
                    Origin::Extension => {}
                }
                self.add(&path, part.before, after, origin, "", 0);
            }
        }
    }

    /// Takes over what `earlier` knows of the notes: the same notebook's extensions were loaded anew
    /// (another interface language). Its calls that wait are of functions that are gone.
    pub fn carry_on(&mut self, earlier: Reactions) {
        self.found = earlier.found;
        self.batch = earlier.batch;
        self.returns = earlier.returns;
        self.answers = earlier.answers;
        self.left_out = earlier.left_out;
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
        if !differs(&before, &after) {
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
        let outside = burst.is_from_outside();
        let mut journals_left_out = 0;
        let mut changes: HashMap<String, Arc<VariantMap>> = HashMap::new();
        for hook in self.hooks.clone() {
            let extension = hook.extension.as_str();
            let events = match hook.event.as_str() {
                "change" => {
                    let event = changes
                        .entry(extension.to_owned())
                        .or_insert_with(|| Arc::new(burst.change_event(extension)));
                    if event.is_empty() {
                        Vec::new()
                    } else {
                        vec![Arc::clone(event)]
                    }
                }
                "task" => shared(burst.task_events(extension)),
                "journal" => {
                    let mut made = burst.journal_events(extension);
                    made.sort_by_key(|e| e.get("date").map(Variant::to_qstring));
                    // (Of the days of years, the newest.)
                    let over = made.len().saturating_sub(Self::MAX_WAITING);
                    journals_left_out = journals_left_out.max(over);
                    shared(made.split_off(over))
                }
                _ => Vec::new(),
            };
            let depth = burst.depth_for(extension);
            self.push_all(&hook, events, depth, outside);
        }
        self.left_out.too_many += burst.left_out() + journals_left_out;
        self.left_out.too_deep += burst.dropped();
    }

    /// Something else happened (`"save"`, `"open"`, `"day"`, `"timer"`, `"route"`): every hook of
    /// `event` hears of it, or those of the extension `only`.
    pub fn raise(&mut self, event: &str, arg: &VariantMap, only: Option<&str>) {
        let arg = Arc::new(arg.clone());
        for hook in self.hooks.clone() {
            if hook.event == event && only.is_none_or(|id| id == hook.extension) {
                self.push(Turn {
                    hook,
                    event: Arc::clone(&arg),
                    depth: 0,
                    outside: false,
                });
            }
        }
    }

    /// [`Self::push`] of what one burst has for `hook`; the queue is counted once.
    fn push_all(&mut self, hook: &Hook, events: Vec<Arc<VariantMap>>, depth: i64, outside: bool) {
        let turn = |event| Turn {
            hook: hook.clone(),
            event,
            depth,
            outside,
        };
        if hook.event == "change" {
            events.into_iter().for_each(|event| self.push(turn(event)));
            return;
        }
        if events.is_empty() {
            return;
        }
        let waiting = self.turns.iter().filter(|t| t.hook == *hook).count();
        let room = Self::MAX_WAITING.saturating_sub(waiting);
        self.left_out.too_many += events.len().saturating_sub(room);
        self.turns.extend(events.into_iter().take(room).map(turn));
    }

    fn push(&mut self, turn: Turn) {
        let event = turn.hook.event.as_str();
        let mut waiting = self.turns.iter_mut().filter(|t| t.hook == turn.hook);
        let joined = match event {
            "change" => waiting.next().map(|there| {
                join_change(Arc::make_mut(&mut there.event), &turn.event);
                there.depth = there.depth.max(turn.depth);
                // (Of several bursts one from here is enough.)
                there.outside &= turn.outside;
            }),
            "open" | "day" => waiting
                .next()
                .map(|there| there.event.clone_from(&turn.event)),
            "route" => waiting.next().map(|there| {
                let from = there.event.get("previous").cloned();
                there.event.clone_from(&turn.event);
                if let Some(from) = from {
                    Arc::make_mut(&mut there.event).insert("previous".into(), from);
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

    /// `extension` made a page in answer to the outside ([`Turn::outside`]): true when that was once
    /// too often ([`Self::MAX_ANSWERS`]).
    pub fn answered(&mut self, extension: &str, now: Instant) -> bool {
        let first = Answers { count: 1, at: now };
        let answers = self.answers.entry(extension.to_owned()).or_insert(first);
        let since = now.saturating_duration_since(answers.at);
        if since >= Returns::QUIET {
            *answers = first;
        } else if since >= Self::ANSWERS_APART {
            answers.count += 1;
            answers.at = now;
        }
        answers.count > Self::MAX_ANSWERS
    }

    /// The user lets the reactions of `extension` run again: what it did before counts no more.
    pub fn begin_anew(&mut self, extension: &str) {
        self.answers.remove(extension);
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

fn shared(events: Vec<VariantMap>) -> Vec<Arc<VariantMap>> {
    events.into_iter().map(Arc::new).collect()
}

fn differs(before: &Option<ReplacedNote>, after: &Option<ReplacedNote>) -> bool {
    match (before, after) {
        (Some(before), Some(after)) => before.content != after.content,
        (None, None) => false,
        _ => true,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_to_the_outside_count_until_an_hour_of_quiet_and_a_long_sync_does_not() {
        let mut reactions = Reactions::default();
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let most = u64::from(Reactions::MAX_ANSWERS);
        // A sync of 40 minutes, passed on every 5 seconds.
        for burst in 0..480 {
            assert!(
                !reactions.answered("synchronizacja", at(burst * 5)),
                "{burst}"
            );
        }
        // Two devices that answer each other every 30 seconds: over within the hour.
        for round in 0..most {
            assert!(!reactions.answered("żółw", at(round * 30)), "{round}");
        }
        let end = most * 30;
        assert!(end < 3600);
        assert!(reactions.answered("żółw", at(end)));
        assert!(!reactions.answered("inny", at(end)));
        assert!(reactions.answered("żółw", at(end + 3599)), "it goes on");
        assert!(
            !reactions.answered("żółw", at(end + 7199)),
            "an hour of quiet"
        );
        for round in 1..most {
            assert!(!reactions.answered("żółw", at(end + 7199 + round * 30)));
        }
        reactions.begin_anew("żółw");
        assert!(!reactions.answered("żółw", at(end + 7199 + most * 30)));
    }

    #[test]
    fn a_note_written_in_turns_with_the_outside_stops_until_it_is_left_alone() {
        let mut returns = Returns::default();
        let start = Instant::now();
        let at = |minutes: u64| start + Duration::from_secs(minutes * 60);
        assert!(
            returns.came_back("Dziennik zmian.md", at(0)),
            "nobody here writes it"
        );
        for round in 0..u64::from(Reactions::MAX_RETURNS) {
            returns.wrote("Dziennik zmian.md", at(round));
            assert!(returns.came_back("Dziennik zmian.md", at(round)), "{round}");
            // (Typed on another device without an answer from here: no round.)
            assert!(returns.came_back("Dziennik zmian.md", at(round)));
        }
        returns.wrote("Dziennik zmian.md", at(30));
        returns.wrote("Żółw.md", at(30));
        assert!(!returns.came_back("Dziennik zmian.md", at(31)));
        assert!(
            returns.came_back("Żółw.md", at(31)),
            "each note has its own count"
        );
        assert!(
            !returns.came_back("Dziennik zmian.md", at(90)),
            "it goes on"
        );
        assert!(
            returns.came_back("Dziennik zmian.md", at(150)),
            "an hour of quiet"
        );

        for _ in 0..=Reactions::MAX_RETURNS {
            returns.wrote("Dziennik zmian.md", at(151));
            returns.came_back("Dziennik zmian.md", at(151));
        }
        assert!(!returns.came_back("Dziennik zmian.md", at(152)));
        returns.users("Dziennik zmian.md");
        assert!(returns.came_back("Dziennik zmian.md", at(152)));

        returns.wrote("Nowa.md", at(300));
        assert_eq!(returns.0.len(), 1, "what is over is forgotten");
    }
}

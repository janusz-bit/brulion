//! Reactions (`brulion.on`), event hooks, timers, and runaway reaction protection.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;
use std::time::Instant;

use brulion_app_shell::{note_display_title, one_line_label};
use brulion_extensions::events::{ChangeBatch, Origin};
use brulion_extensions::reactions::{Hook, Reactions, Turn, page_event};
use brulion_extensions::{CallResult, Status, Variant, VariantMap, vtext};
use brulion_index::Links;
use brulion_notebook::index_file;
use brulion_qtjson::{Object as StoreObject, Value as StoreValue};
use brulion_util::paths as vault_paths;
use brulion_vault::VaultEvent;

use crate::extension_timers::{
    DEFAULT_TIMER_ID, EndedExtensionTimer, ExtTimerEndedDto, ExtTimersEventDto, TIMERS_KEY,
    build_arm_request, timer_notification_id,
};
use crate::paths::normalize_root_str;
use crate::reactions::{
    News, Stopped, VmReport, WindowRoute, chain_stopped, stopped, taken_off, too_many_at_once,
    written_in_turns,
};

use super::app_bridge::AppHostBridge;
use super::calls::{CallCapture, CallOrigin, CallStep, GivenAnswers, OpenCall, ReactionRound};
use super::convert::{builtin_name, format_variant_output};
use super::policy::builtin_enabled;
use super::session::{LoadedExtensionMeta, RunState, VmNotebook, VmSession};
use super::worker::own_page;
use super::{REACTIONS_SLICE, STOPPED_KEY, is_builtin_id};

impl VmSession {
    // ---- reactions (`brulion.on`) ------------------------------------------------------------

    pub(super) fn notebook(&self) -> VmNotebook {
        VmNotebook {
            root: self.vault_root.clone(),
            device_state: self.device_state.clone(),
        }
    }

    pub(super) fn is_of(&self, notebook: &VmNotebook) -> bool {
        self.vault_root == normalize_root_str(&notebook.root)
            && self.device_state == notebook.device_state
    }

    pub(super) fn console_line(&self, kind: &str, text: &str, extension: &str) {
        self.console_log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(kind, text, extension);
    }

    /// Keeps the reactions in step with what was done since the last time: which notes changed
    /// and who wrote them (`depth`: how deep in a chain the extensions' writes are), the timers
    /// started, and the functions that react.
    pub(super) fn settle(&mut self, depth: i64) {
        let steps = self.steps.take();
        let replaced = self.index.borrow_mut().take_replaced();
        self.reactions
            .wrote(&steps, depth, replaced, &self.index.borrow());

        let mut hooks: Vec<Hook> = self.engine.hooks("").into_iter().map(Hook::luau).collect();
        hooks.extend(self.wasm_engine.hooks("").into_iter().map(Hook::wasm));
        for extension in self.feed.take_switched_on() {
            // (A page in place of a built-in one runs, and was stopped, under that one's id.)
            let running =
                |m: &&LoadedExtensionMeta| m.id == extension && m.state == RunState::Running;
            match self.meta.iter().find(running) {
                Some(m) => {
                    let id = m.runs_as.clone().unwrap_or(extension);
                    self.let_react_again(&id);
                }
                // (It has yet to be loaded.)
                None => self.feed.switched_on(&extension),
            }
        }
        hooks.retain(|h| !self.stopped.contains_key(&h.extension));
        self.reactions.set_hooks(hooks);
        self.index
            .borrow_mut()
            .record_replaced(self.reactions.follows_notes());

        self.apply_timer_calls();
    }

    pub(super) fn current_host_bridge(&self) -> Option<Arc<dyn AppHostBridge>> {
        self.host_bridge
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub(super) fn emit_timers_state(&self, ended: Vec<ExtTimerEndedDto>) {
        if let Some(host) = self.current_host_bridge() {
            let now_ms = (self.wall_now_ms.borrow())();
            let timers = self
                .timers
                .active_dtos(now_ms, |id| self.extension_display_title(id));
            host.emit_timers_update(&ExtTimersEventDto { timers, ended });
        }
    }

    pub(super) fn apply_timer_calls(&mut self) -> bool {
        let calls = self.timer_calls.take();
        if calls.is_empty() {
            return false;
        }
        let now_ms = (self.wall_now_ms.borrow())();
        let vault_id = self.vault.borrow().id().to_owned();
        let locale = self.locale.clone();
        let host = self.current_host_bridge();
        let mut changed = false;
        for (extension, timer) in calls {
            let ext_title = self.extension_display_title(&extension);
            match timer {
                Some(spec) => {
                    let running =
                        self.timers
                            .start(&extension, DEFAULT_TIMER_ID, &ext_title, spec, now_ms);
                    let armed = if let Some(host) = host.as_ref() {
                        let req = build_arm_request(
                            &extension,
                            DEFAULT_TIMER_ID,
                            &ext_title,
                            &running,
                            &vault_id,
                            &locale,
                        );
                        host.arm_platform_timer(&req)
                    } else {
                        false
                    };
                    self.timers.set_native_armed(
                        &extension,
                        DEFAULT_TIMER_ID,
                        running.end_ms,
                        armed,
                    );
                    changed = true;
                }
                None => {
                    let removed = self.timers.stop(&extension, None);
                    if !removed.is_empty() {
                        if let Some(host) = host.as_ref() {
                            for (ext_id, tid) in &removed {
                                host.cancel_platform_timer(&timer_notification_id(
                                    &vault_id, ext_id, tid,
                                ));
                            }
                        }
                        changed = true;
                    }
                }
            }
        }
        if changed {
            self.keep_timers();
            self.emit_timers_state(Vec::new());
        }
        changed
    }

    pub(super) fn list_timers_dto(&self) -> ExtTimersEventDto {
        let now_ms = (self.wall_now_ms.borrow())();
        ExtTimersEventDto {
            timers: self
                .timers
                .active_dtos(now_ms, |id| self.extension_display_title(id)),
            ended: Vec::new(),
        }
    }

    pub(super) fn stop_timer_by_id(&mut self, id: &str) -> ExtTimersEventDto {
        if let Some((ext_id, tid)) = self.timers.stop_by_id(id) {
            let vault_id = self.vault.borrow().id().to_owned();
            if let Some(host) = self.current_host_bridge() {
                host.cancel_platform_timer(&timer_notification_id(&vault_id, &ext_id, &tid));
            }
            self.keep_timers();
            self.emit_timers_state(Vec::new());
        }
        self.list_timers_dto()
    }

    /// The user switched `extension` on: its reactions run again, and count from nothing.
    pub(super) fn let_react_again(&mut self, extension: &str) {
        self.reaction_writes.borrow_mut().of.remove(extension);
        self.reactions.begin_anew(extension);
        if self.stopped.remove(extension).is_some() {
            self.keep_stopped();
        }
    }

    /// A reaction to what came from outside made a page, before or after it waited for the model:
    /// one answer to the outside, however many pages it makes.
    pub(super) fn count_answer(&mut self, call: &mut OpenCall) {
        if let CallOrigin::Reaction { outside, .. } = &mut call.origin
            && *outside
            && self.reaction_writes.borrow().made
        {
            *outside = false;
            if self.reactions.answered(&call.extension, (self.now)()) {
                let over = (call.extension.clone(), Stopped::Answers);
                self.reaction_writes.borrow_mut().over.push(over);
            }
        }
    }

    /// Stops the reactions of the extensions that came to the end of what they may.
    pub(super) fn stop_reactions(&mut self) {
        let over = std::mem::take(&mut self.reaction_writes.borrow_mut().over);
        for (id, why) in over {
            if self.stopped.contains_key(&id) {
                continue;
            }
            self.stopped.insert(id.clone(), why.name().to_owned());
            self.keep_stopped();
            let title = one_line_label(&self.extension_display_title(&id), &id);
            let line = stopped(&title, why);
            log::warn!("extension {id}: its reactions are off: {}", why.name());
            self.console_line("error", &line, &id);
            self.untold.push(line);
        }
    }

    pub(super) fn keep_stopped(&mut self) {
        let mut kept = StoreObject::new();
        for (id, why) in &self.stopped {
            kept.insert(id.as_str(), why.as_str());
        }
        let mut vault = self.vault.borrow_mut();
        if kept.is_empty() {
            vault.store().remove(STOPPED_KEY);
        } else {
            vault.store().set(STOPPED_KEY, StoreValue::Object(kept));
        }
    }

    pub(super) fn keep_timers(&mut self) {
        let mut vault = self.vault.borrow_mut();
        match self.timers.to_store() {
            Some(kept) => vault.store().set(TIMERS_KEY, kept),
            None => {
                vault.store().remove(TIMERS_KEY);
            }
        }
    }

    pub(super) fn reacts(&self, extension: &str, event: &str) -> bool {
        self.reactions
            .hooks()
            .iter()
            .any(|h| h.extension == extension && h.event == event)
    }

    /// The extensions whose reactions wait: the model has yet to answer one of them, and they
    /// are called in turn; or a call of the plugin waits — for the user, for the model —, and it
    /// can be in one at a time.
    pub(super) fn held(&self) -> HashSet<String> {
        let mut held: HashSet<String> = self
            .suspended_meta
            .iter()
            .filter(|((_, is_wasm), _)| *is_wasm)
            .map(|(_, (id, _))| id.clone())
            .collect();
        held.extend(self.wasm_engine.waiting_plugins());
        held.extend(
            self.ai_calls
                .values()
                .filter(|w| matches!(w.call.origin, CallOrigin::Reaction { .. }))
                .map(|w| w.call.extension.clone()),
        );
        held
    }

    /// What the app needs to know to have the reactions run at the right time.
    pub(super) fn report(&self) -> VmReport {
        let hooks = self.reactions.hooks();
        let held = self.held();
        VmReport {
            notebook: Some(self.notebook()),
            loaded: self.switches_known,
            events: hooks.iter().map(|h| h.event.clone()).collect(),
            extensions: self
                .meta
                .iter()
                .filter(|m| m.live.is_none() && m.state == RunState::Running)
                .map(|m| m.id.clone())
                .collect(),
            burst: self.reactions.has_burst(),
            untold: self.reactions.has_found(),
            turns: self.reactions.has_turn(|h| held.contains(&h.extension)),
            timer_ms: self.timers.next_end(|_| true),
            builtin_timer_ms: self.timers.next_end(is_builtin_id),
        }
    }

    /// Follows the files at `paths` alone; `true` when one of the notes changed.
    pub(super) fn sync_paths(&mut self, paths: &BTreeSet<String>) -> bool {
        let mut vault = self.vault.borrow_mut();
        for path in paths {
            let absolute = vault.absolute_path(path);
            vault.on_watcher_event(&absolute, false);
        }
        vault.process_pending_events();
        let mut touched = paths.clone();
        for event in vault.take_events() {
            if let VaultEvent::Changed { changes, .. } = event {
                for change in changes {
                    touched.insert(change.path);
                    touched.insert(change.old_path);
                }
            }
        }
        let mut index = self.index.borrow_mut();
        let before = index.version();
        index.begin_batch(Links::AtEnd);
        for path in &touched {
            if path.is_empty()
                || vault_paths::is_ignored(path)
                || vault_paths::is_conflict_copy(path)
            {
                continue;
            }
            match vault.stat(path) {
                Some(found) if found.is_dir => {}
                Some(_) => index_file(&mut vault, &mut index, path),
                None => index.remove(path),
            }
        }
        index.end_batch(Links::AtEnd);
        index.version() != before
    }

    /// Runs the reactions to `news`, for a slice of time: what is left waits for the next round
    /// ([`VmReport::turns`]). `switches`: which extensions are on now.
    pub(super) fn react(&mut self, switches: Vec<(String, bool)>, news: News) -> ReactionRound {
        self.reload_device_state();
        if news.timers_only {
            // Restricted Mode is active right now: silently drop expired notebook-extension timers
            // and cancel their alarms, while delivering and hooking ONLY built-in timers.
            self.sync_from_disk();
            let mut enabled_map = self.enabled_map.clone();
            enabled_map.extend(switches);
            self.follow_loaded(Some(&enabled_map), false);
            self.reactions.drop_waiting();
            let dropped = self.drop_expired_timers(|id| !is_builtin_id(id));
            let ended = self.take_ended_timers(is_builtin_id, news.opened_ms);
            let ended_dtos = self.deliver_ended_timers(&ended);
            let mut round = ReactionRound::default();
            #[cfg(test)]
            {
                round.ended_timers = ended_dtos.clone();
            }
            if !dropped.is_empty() || !ended.is_empty() {
                self.emit_timers_state(ended_dtos);
            }
            self.raise_timers(&ended);
            let until = Instant::now() + REACTIONS_SLICE;
            while Instant::now() < until {
                if self.current_host_bridge().is_some_and(|h| h.is_locked()) {
                    break;
                }
                let held = self.held();
                let Some(turn) = self
                    .reactions
                    .next(|h| held.contains(&h.extension) || !is_builtin_id(&h.extension))
                else {
                    break;
                };
                let step = self.run_reaction(turn);
                round.add(step);
            }
            round.notices.append(&mut self.untold);
            return round;
        }
        if news.drop_waiting {
            self.sync_from_disk();
            self.settle(1);
            self.reactions.drop_waiting();
            // (Nor is the end of a notebook-extension timer that ran out meanwhile told of.)
            let dropped = self.drop_expired_timers(|id| !is_builtin_id(id));
            if !dropped.is_empty() {
                self.emit_timers_state(Vec::new());
            }
        }
        // Every note that changed is read before a reaction reads it, also of a burst that goes on:
        // what it makes of an old text it would write over the new one. And so are the pages of the
        // extensions themselves.
        let changed = if news.read_all || news.rest.is_some() {
            self.sync_from_disk()
        } else {
            let paths = news.named.keys().chain(&news.saved).chain(&news.pending);
            let pages = self.meta.iter().filter_map(|m| own_page(&m.id));
            let paths = paths.cloned().chain(pages.map(str::to_owned)).collect();
            self.sync_paths(&paths)
        };
        let mut enabled_map = self.enabled_map.clone();
        enabled_map.extend(switches);
        // (What was switched off, changed or is no longer approved is unloaded here.)
        self.follow_loaded(Some(&enabled_map), changed);
        let others = news.rest.or(news.untold.then_some(Origin::Other));
        let mut named = news.named;
        if others.is_some() {
            for path in self.feed.written_by_app() {
                named.insert(path, Origin::App);
            }
        }
        self.reactions.told(&named, others, &self.index.borrow());

        if news.opened {
            let today = self.today();
            let arg = VariantMap::from([("date".to_owned(), vtext(today))]);
            self.reactions.raise("open", &arg, None);
        }
        let ended = self.take_ended_timers(|_| true, news.opened_ms);
        let ended_dtos = self.deliver_ended_timers(&ended);
        let mut round = ReactionRound::default();
        #[cfg(test)]
        {
            round.ended_timers = ended_dtos.clone();
        }
        if !ended.is_empty() {
            self.emit_timers_state(ended_dtos);
        }
        self.raise_timers(&ended);
        if let Some((day, previous)) = news.day {
            let arg = VariantMap::from([
                ("date".to_owned(), vtext(day.to_string())),
                ("previous".to_owned(), vtext(previous.to_string())),
            ]);
            self.reactions.raise("day", &arg, None);
        }
        for path in &news.saved {
            self.reactions.raise("save", &page_event(path), None);
        }
        if let Some((route, previous)) = &news.route {
            let arg = Self::route_event(route, previous);
            self.reactions.raise("route", &arg, None);
        }
        if news.settled {
            self.reactions.flush();
        }
        self.tell_left_out();

        let notebook = self.notebook();
        let until = Instant::now() + REACTIONS_SLICE;
        while Instant::now() < until && self.feed.may_go_on(&notebook) {
            let held = self.held();
            let Some(turn) = self.reactions.next(|h| held.contains(&h.extension)) else {
                break;
            };
            let step = self.run_reaction(turn);
            round.add(step);
        }
        round.notices.append(&mut self.untold);
        round
    }

    pub(super) fn today(&self) -> String {
        self.index
            .borrow()
            .time_zone()
            .to_datetime(jiff::Timestamp::now())
            .date()
            .to_string()
    }

    pub(super) fn drop_expired_timers(
        &mut self,
        predicate: impl Fn(&str) -> bool,
    ) -> Vec<(String, String)> {
        let now_ms = (self.wall_now_ms.borrow())();
        let dropped = self.timers.drop_expired(now_ms, predicate);
        if !dropped.is_empty() {
            let vault_id = self.vault.borrow().id().to_owned();
            if let Some(host) = self.current_host_bridge() {
                for (ext_id, tid) in &dropped {
                    host.cancel_platform_timer(&timer_notification_id(&vault_id, ext_id, tid));
                }
            }
            self.keep_timers();
        }
        dropped
    }

    /// Removes and returns expired timers matching `predicate`, persisting immediately so each
    /// timer fires at most once even across restarts.
    pub(super) fn take_ended_timers(
        &mut self,
        predicate: impl Fn(&str) -> bool,
        opened_ms: i64,
    ) -> Vec<EndedExtensionTimer> {
        let now_ms = (self.wall_now_ms.borrow())();
        let vault_id = self.vault.borrow().id().to_owned();
        let locale = self.locale.clone();
        let titles = self.ext_titles.borrow().clone();
        let ended =
            self.timers
                .take_ended(now_ms, opened_ms, &vault_id, &locale, predicate, |id| {
                    titles
                        .get(id)
                        .filter(|s| !s.trim().is_empty())
                        .cloned()
                        .unwrap_or_else(|| {
                            let builtin = builtin_name(id, &locale);
                            if !builtin.trim().is_empty() {
                                builtin
                            } else {
                                id.to_owned()
                            }
                        })
                });
        if !ended.is_empty() {
            self.keep_timers();
        }
        ended
    }

    pub(super) fn is_timer_extension_runnable(&self, ext_id: &str) -> bool {
        self.loaded.contains_key(ext_id)
            || (is_builtin_id(ext_id) && builtin_enabled(&self.enabled_map, ext_id))
    }

    pub(super) fn deliver_ended_timers(
        &self,
        ended: &[EndedExtensionTimer],
    ) -> Vec<ExtTimerEndedDto> {
        let host = self.current_host_bridge();
        let mut dtos = Vec::new();
        for timer in ended {
            if !self.is_timer_extension_runnable(&timer.extension_id) {
                if let Some(host) = host.as_ref() {
                    host.cancel_platform_timer(&timer.notification_id);
                }
                continue;
            }
            if let Some(host) = host.as_ref() {
                host.deliver_timer_ended(timer);
            }
            dtos.push(timer.to_dto());
        }
        dtos
    }

    /// Dispatches `"timer"` hooks for runnable extensions whose timers just ended.
    pub(super) fn raise_timers(&mut self, ended: &[EndedExtensionTimer]) {
        for timer in ended {
            if !self.is_timer_extension_runnable(&timer.extension_id) {
                continue;
            }
            if !self.reacts(&timer.extension_id, "timer") {
                continue;
            }
            let arg = VariantMap::from([
                ("label".to_owned(), vtext(&timer.spec.label)),
                ("seconds".to_owned(), Variant::Int(timer.spec.seconds)),
                ("late".to_owned(), Variant::Bool(timer.late)),
            ]);
            self.reactions
                .raise("timer", &arg, Some(&timer.extension_id));
        }
    }

    pub(super) fn route_event(route: &WindowRoute, previous: &str) -> VariantMap {
        let mut event = VariantMap::from([
            ("view".to_owned(), vtext(&route.view)),
            ("previous".to_owned(), vtext(previous)),
        ]);
        if !route.path.is_empty() {
            event.insert("path".into(), vtext(&route.path));
        }
        if route.view == "page" {
            event.insert("page".into(), vtext(note_display_title(&route.path)));
        }
        if !route.date.is_empty() {
            event.insert("date".into(), vtext(&route.date));
        }
        if !route.extension.is_empty() {
            event.insert("extension".into(), vtext(&route.extension));
            event.insert("name".into(), vtext(&route.name));
        }
        event
    }

    /// Says in the console what of a burst reached no reaction.
    pub(super) fn tell_left_out(&mut self) {
        let left_out = self.reactions.take_left_out();
        if left_out.too_deep > 0 {
            self.console_line(
                "info",
                &chain_stopped(ChangeBatch::MAX_DEPTH, left_out.too_deep),
                "",
            );
        }
        if left_out.returned > 0 {
            self.console_line(
                "info",
                &written_in_turns(Reactions::MAX_RETURNS, left_out.returned),
                "",
            );
        }
        if left_out.too_many > 0 {
            self.console_line(
                "info",
                &too_many_at_once(Reactions::MAX_WAITING, left_out.too_many),
                "",
            );
        }
    }

    pub(super) fn run_reaction(&mut self, turn: Turn) -> CallStep {
        self.begin_call();
        let Turn {
            hook,
            event,
            depth,
            outside,
        } = turn;
        {
            let mut writes = self.reaction_writes.borrow_mut();
            (writes.counting, writes.made) = (true, false);
        }
        let result = match hook.luau {
            Some(id) => self.engine.run_hook(id, &event),
            None => self
                .wasm_engine
                .run_hook(&hook.extension, &hook.event, &event),
        };
        let call = OpenCall {
            extension: hook.extension.clone(),
            is_wasm: hook.luau.is_none(),
            origin: CallOrigin::Reaction {
                hook,
                depth,
                outside,
            },
            started: Instant::now(),
            answers: GivenAnswers::default(),
            done: CallCapture::default(),
            ai_rounds: 0,
        };
        let depth = call.depth_of_writes();
        let step = self.go_on(result, call);
        self.reaction_writes.borrow_mut().counting = false;
        self.stop_reactions();
        self.settle(depth);
        step
    }

    /// A reaction ended: what it returned, or why it failed, goes to the console, and one that
    /// failed for the third time in a row is taken off.
    /// `refused`: what the call was told of a day whose page is encrypted.
    pub(super) fn finish_reaction(
        &mut self,
        result: &CallResult,
        hook: &Hook,
        refused: Option<String>,
    ) {
        if result.status == Status::NotFound {
            return;
        }
        let id = hook.extension.as_str();
        if !result.ok() {
            let error = if result.error.is_empty() {
                result.status.name()
            } else {
                &result.error
            };
            // (The text is the script's and may quote a note: the console has it, a file has not.)
            log::warn!(
                "extension {id}, reaction to \"{}\": {}",
                hook.event,
                result.status.name()
            );
            self.console_line("error", error, id);
        } else if !matches!(result.value, Variant::Null) {
            self.console_line("result", &format_variant_output(&result.value), id);
        }
        // (No fault of the hook: the user encrypted the day, and tomorrow's page may be plain.)
        if !result.ok() && refused.is_some_and(|refusal| result.error.contains(&refusal)) {
            return;
        }
        if self.reactions.ended(hook, result.ok()) {
            if let Some(number) = hook.luau {
                self.engine.remove_hook(number);
            }
            let line = taken_off(&self.extension_display_title(id), &hook.event);
            log::warn!("extension {id}: {line}");
            self.console_line("error", &line, id);
        }
    }
}

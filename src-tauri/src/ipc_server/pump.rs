//! The control protocol event pump driving transports, async window calls, waits, and reverts.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use brulion_ipc::protocol::control_error;
use brulion_ipc::server::ControlReply;
use brulion_qtjson::{Object as QtObject, Value as QtValue};
use tauri::{AppHandle, Runtime};

use super::bridge::{
    Dispatched, MethodFailure, UiThen, backend_is_locked, emit_ui_request, finish_ui_call,
    locked_failure, method_allowed_when_locked,
};
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
use super::dispatch::dispatch_control_method;
use super::runtime::{ChangeRecord, GrantCommand, IpcShared, IpcUiReplyPayload};
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
use super::transport::ControlTransport;
#[cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]
use super::transport::UnixControl;
use super::{UI_CANCEL_METHOD, qt_object_to_serde, serde_to_qt};

#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(super) struct ControlLine {
    pub(super) transport: Box<dyn ControlTransport>,
    pub(super) listening: bool,
}

/// A request passed on to the window, waiting for its answer.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(super) struct PendingUi {
    /// The transport it came on (an index into [`ControlPump::lines`]).
    line: usize,
    reply: ControlReply,
    deadline: Instant,
    /// The control method asked for (for the message when the window does not answer).
    method: String,
    then: UiThen,
}

/// A `chatLive` long-poll request held until `chat_live_revision() > since` or its deadline.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
struct PendingChatLive {
    line: usize,
    reply: ControlReply,
    since: i64,
    path: Option<String>,
    deadline: Instant,
}

/// How long `chatWait` waits for a turn's end when the request names no time, and at most.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(super) const CHAT_WAIT_DEFAULT_MS: u64 = 120_000;
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(super) const CHAT_WAIT_MAX_MS: u64 = 600_000;

/// A `chatWait` request held until the turn of its conversation has ended or its deadline.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
struct PendingChatWait {
    line: usize,
    reply: ControlReply,
    path: String,
    /// The `chat_live_revision()` the conversation was last looked at with.
    seen: u64,
    waited: Duration,
    deadline: Instant,
}

/// An `events` long-poll request held until `shared.last_event_id() > since` or its deadline.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
struct PendingEvents {
    line: usize,
    reply: ControlReply,
    since: u64,
    deadline: Instant,
}

/// Multi-step `revert` waiting on window `setProperty` replies without blocking other IPC clients.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
struct PendingRevert {
    line: usize,
    reply: ControlReply,
    deadline: Instant,
    current_record: ChangeRecord,
    remaining_ui: VecDeque<ChangeRecord>,
    undone: usize,
    reverted_ids: Vec<u64>,
    warnings: Vec<String>,
    timed_out_steps: usize,
}

/// A `revert` plan carrying backend-reverted totals plus queued `setProperty` records to restore
/// in the window and verify via `ipc_ui_reply`.
#[derive(Debug)]
pub(super) struct RevertPlan {
    pub(super) undone: usize,
    pub(super) reverted_ids: Vec<u64>,
    pub(super) warnings: Vec<String>,
    pub(super) ui_queue: VecDeque<ChangeRecord>,
}

/// The control protocol's transports and the requests the window has not answered yet. One turn
/// ([`ControlPump::tick`]) never waits for the window: a request for it is passed on and
/// answered in a later turn, so a `waitFor` of two minutes does not hold up a `state`.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(crate) struct ControlPump {
    pub(super) lines: Vec<ControlLine>,
    pub(super) pending: HashMap<u64, PendingUi>,
    pending_chat_live: Vec<PendingChatLive>,
    pending_chat_wait: Vec<PendingChatWait>,
    pending_events: Vec<PendingEvents>,
    pending_reverts: HashMap<u64, PendingRevert>,
    /// Tests: the longest the window is waited for, whatever the method allows.
    pub(super) max_wait: Option<Duration>,
}

#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
impl ControlPump {
    pub(crate) fn new() -> Self {
        Self {
            lines: Vec::new(),
            pending: HashMap::new(),
            pending_chat_live: Vec::new(),
            pending_chat_wait: Vec::new(),
            pending_events: Vec::new(),
            pending_reverts: HashMap::new(),
            max_wait: None,
        }
    }

    pub(crate) fn add(&mut self, transport: Box<dyn ControlTransport>) {
        self.lines.push(ControlLine {
            transport,
            listening: false,
        });
    }

    /// With the user's socket at `key`.
    #[cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]
    pub(super) fn with_socket(key: String) -> Self {
        let mut pump = Self::new();
        pump.add(Box::new(UnixControl {
            server: brulion_ipc::transport::ControlSocketServer::new(),
            key,
        }));
        pump
    }

    /// One turn: start or stop listening as each transport wants, take the requests that came
    /// and the answers of the window, give up on requests whose time is over or whose client
    /// left.
    pub(crate) fn tick<R: Runtime>(&mut self, app: &AppHandle<R>, shared: &IpcShared) {
        for index in 0..self.lines.len() {
            self.keep_listening(index, shared);
            if !self.lines[index].listening {
                continue;
            }
            for (request, reply) in self.lines[index].transport.poll() {
                let params = qt_object_to_serde(&request.params);
                match dispatch_control_method(
                    app,
                    shared,
                    &request.method,
                    &request.client,
                    &params,
                ) {
                    Dispatched::Ready(Ok(value)) => {
                        let _ = self.lines[index]
                            .transport
                            .answer_ok(&reply, &serde_to_qt(&value));
                    }
                    Dispatched::Ready(Err(failure)) => self.answer_fail(index, &reply, &failure),
                    Dispatched::Events { since, wait } => {
                        let current_last = shared.last_event_id();
                        let wait_since = since.unwrap_or(current_last);
                        if wait.is_zero() || since.is_some_and(|s| current_last > s) {
                            let val = shared.events_since(since);
                            let _ = self.lines[index]
                                .transport
                                .answer_ok(&reply, &serde_to_qt(&val));
                        } else {
                            let capped = self
                                .max_wait
                                .map_or(wait, |most| wait.min(most))
                                .min(Duration::from_secs(30));
                            self.pending_events.push(PendingEvents {
                                line: index,
                                reply,
                                since: wait_since,
                                deadline: Instant::now() + capped,
                            });
                        }
                    }
                    Dispatched::RevertUi(plan) => {
                        self.start_or_finish_revert(app, shared, index, reply, plan);
                    }
                    Dispatched::ChatLive {
                        since,
                        timeout,
                        path,
                    } => {
                        let rev = crate::acp_agents::chat_live_revision() as i64;
                        if timeout.is_zero() || rev > since {
                            let val = crate::remote_threads::host_chat_live(app, path.as_deref());
                            let _ = self.lines[index]
                                .transport
                                .answer_ok(&reply, &serde_to_qt(&val));
                        } else {
                            let capped = timeout.min(Duration::from_secs(30));
                            self.pending_chat_live.push(PendingChatLive {
                                line: index,
                                reply,
                                since,
                                path,
                                deadline: Instant::now() + capped,
                            });
                        }
                    }
                    Dispatched::ChatWait { path, timeout } => {
                        // (Read before the look: a change during it is seen in the next turn.)
                        let seen = crate::acp_agents::chat_live_revision();
                        match crate::remote_threads::host_chat_wait_outcome(app, &path) {
                            Ok(Some(outcome)) => {
                                let _ = self.lines[index]
                                    .transport
                                    .answer_ok(&reply, &serde_to_qt(&outcome));
                            }
                            Ok(None) => {
                                let waited =
                                    self.max_wait.map_or(timeout, |most| timeout.min(most));
                                self.pending_chat_wait.push(PendingChatWait {
                                    line: index,
                                    reply,
                                    path,
                                    seen,
                                    waited,
                                    deadline: Instant::now() + waited,
                                });
                            }
                            Err(failure) => self.answer_fail(index, &reply, &failure.into()),
                        }
                    }
                    Dispatched::Window(call) => {
                        match emit_ui_request(app, shared, call.method, &call.params) {
                            Ok(req_id) => {
                                let patience = self
                                    .max_wait
                                    .map_or(call.timeout, |most| call.timeout.min(most));
                                self.pending.insert(
                                    req_id,
                                    PendingUi {
                                        line: index,
                                        reply,
                                        deadline: Instant::now() + patience,
                                        method: request.method.clone(),
                                        then: call.then,
                                    },
                                );
                            }
                            Err(failure) => self.answer_fail(index, &reply, &failure),
                        }
                    }
                }
            }
        }

        self.refuse_held_when_locked(app, shared);

        let replies =
            std::mem::take(&mut *shared.ui_replies.lock().unwrap_or_else(|e| e.into_inner()));
        for answer in replies {
            if let Some(waiting) = self.pending.remove(&answer.req_id) {
                self.finish(app, shared, waiting, Some(answer));
            } else if let Some(pending_revert) = self.pending_reverts.remove(&answer.req_id) {
                self.advance_revert(app, shared, pending_revert, Some(answer));
            }
        }

        let now = Instant::now();
        let current_event_id = shared.last_event_id();
        let waiting_events = std::mem::take(&mut self.pending_events);
        for item in waiting_events {
            let connected = self
                .lines
                .get(item.line)
                .is_some_and(|l| l.listening && l.transport.is_connected(&item.reply));
            if !connected {
                continue;
            }
            if current_event_id > item.since || now >= item.deadline {
                let val = shared.events_since(Some(item.since));
                if let Some(line) = self.lines.get_mut(item.line) {
                    let _ = line.transport.answer_ok(&item.reply, &serde_to_qt(&val));
                }
            } else {
                self.pending_events.push(item);
            }
        }

        let current_rev = crate::acp_agents::chat_live_revision() as i64;
        let waiting_live = std::mem::take(&mut self.pending_chat_live);
        for item in waiting_live {
            let connected = self
                .lines
                .get(item.line)
                .is_some_and(|l| l.listening && l.transport.is_connected(&item.reply));
            if !connected {
                continue;
            }
            if current_rev > item.since || now >= item.deadline {
                let val = crate::remote_threads::host_chat_live(app, item.path.as_deref());
                if let Some(line) = self.lines.get_mut(item.line) {
                    let _ = line.transport.answer_ok(&item.reply, &serde_to_qt(&val));
                }
            } else {
                self.pending_chat_live.push(item);
            }
        }

        let waiting_turns = std::mem::take(&mut self.pending_chat_wait);
        for mut item in waiting_turns {
            let connected = self
                .lines
                .get(item.line)
                .is_some_and(|l| l.listening && l.transport.is_connected(&item.reply));
            if !connected {
                continue;
            }
            // The conversation is looked at again only when one of them changed, and once more
            // at the deadline.
            let revision = crate::acp_agents::chat_live_revision();
            let late = now >= item.deadline;
            if revision == item.seen && !late {
                self.pending_chat_wait.push(item);
                continue;
            }
            item.seen = revision;
            match crate::remote_threads::host_chat_wait_outcome(app, &item.path) {
                Ok(Some(outcome)) => {
                    if let Some(line) = self.lines.get_mut(item.line) {
                        let _ = line
                            .transport
                            .answer_ok(&item.reply, &serde_to_qt(&outcome));
                    }
                }
                Ok(None) if late => {
                    let failure = MethodFailure::new(
                        control_error::TIMEOUT,
                        format!(
                            "The turn of {} did not end within {} ms",
                            item.path,
                            item.waited.as_millis()
                        ),
                    );
                    self.answer_fail(item.line, &item.reply, &failure);
                }
                Ok(None) => self.pending_chat_wait.push(item),
                Err(failure) => self.answer_fail(item.line, &item.reply, &failure.into()),
            }
        }

        let over: Vec<u64> = self
            .pending
            .iter()
            .filter(|(_, p)| now >= p.deadline || !self.is_connected(p))
            .map(|(id, _)| *id)
            .collect();
        for req_id in over {
            let Some(waiting) = self.pending.remove(&req_id) else {
                continue;
            };
            if self.is_connected(&waiting) {
                self.finish(app, shared, waiting, None);
            } else {
                // Nobody wants that input any more: the window drops it, its typing stops.
                let _ = emit_ui_request(
                    app,
                    shared,
                    UI_CANCEL_METHOD,
                    &serde_json::json!({ "reqId": req_id }),
                );
            }
        }

        let over_reverts: Vec<u64> = self
            .pending_reverts
            .iter()
            .filter(|(_, p)| {
                now >= p.deadline
                    || !self
                        .lines
                        .get(p.line)
                        .is_some_and(|l| l.listening && l.transport.is_connected(&p.reply))
            })
            .map(|(id, _)| *id)
            .collect();
        for req_id in over_reverts {
            let Some(pending_revert) = self.pending_reverts.remove(&req_id) else {
                continue;
            };
            let connected = self
                .lines
                .get(pending_revert.line)
                .is_some_and(|l| l.listening && l.transport.is_connected(&pending_revert.reply));
            if connected {
                self.advance_revert(app, shared, pending_revert, None);
            } else {
                let _ = emit_ui_request(
                    app,
                    shared,
                    UI_CANCEL_METHOD,
                    &serde_json::json!({ "reqId": req_id }),
                );
            }
        }
    }

    /// The app may be locked while a request waits — for a wait of two minutes, a conversation's
    /// next words, the letters still to be typed. It is refused then like one that comes now, and
    /// the window drops the input it was giving. (`state` is let in and told what it may hear.)
    fn refuse_held_when_locked<R: Runtime>(&mut self, app: &AppHandle<R>, shared: &IpcShared) {
        let asked_of_window: Vec<u64> = self
            .pending
            .iter()
            .filter(|(_, p)| !method_allowed_when_locked(&p.method))
            .map(|(id, _)| *id)
            .chain(self.pending_reverts.keys().copied())
            .collect();
        let holds = !(asked_of_window.is_empty()
            && self.pending_events.is_empty()
            && self.pending_chat_live.is_empty()
            && self.pending_chat_wait.is_empty());
        if !holds || !backend_is_locked(app) {
            return;
        }
        let mut refused: Vec<(usize, ControlReply)> = Vec::new();
        for req_id in asked_of_window {
            let _ = emit_ui_request(
                app,
                shared,
                UI_CANCEL_METHOD,
                &serde_json::json!({ "reqId": req_id }),
            );
            refused.extend(self.pending.remove(&req_id).map(|p| (p.line, p.reply)));
            let revert = self.pending_reverts.remove(&req_id);
            refused.extend(revert.map(|p| (p.line, p.reply)));
        }
        refused.extend(self.pending_events.drain(..).map(|p| (p.line, p.reply)));
        refused.extend(self.pending_chat_live.drain(..).map(|p| (p.line, p.reply)));
        refused.extend(self.pending_chat_wait.drain(..).map(|p| (p.line, p.reply)));
        for (line, reply) in refused {
            self.answer_fail(line, &reply, &locked_failure());
        }
    }

    fn start_or_finish_revert<R: Runtime>(
        &mut self,
        app: &AppHandle<R>,
        shared: &IpcShared,
        line_index: usize,
        reply: ControlReply,
        mut plan: RevertPlan,
    ) {
        if let Some(first) = plan.ui_queue.pop_front() {
            match emit_ui_request(app, shared, "setProperty", &first.before) {
                Ok(req_id) => {
                    let patience = self.max_wait.map_or(Duration::from_secs(5), |most| {
                        Duration::from_secs(5).min(most)
                    });
                    self.pending_reverts.insert(
                        req_id,
                        PendingRevert {
                            line: line_index,
                            reply,
                            deadline: Instant::now() + patience,
                            current_record: first,
                            remaining_ui: plan.ui_queue,
                            undone: plan.undone,
                            reverted_ids: plan.reverted_ids,
                            warnings: plan.warnings,
                            timed_out_steps: 0,
                        },
                    );
                }
                Err(failure) => {
                    self.answer_fail(line_index, &reply, &failure);
                }
            }
        } else {
            self.finish_revert_response(
                shared,
                line_index,
                &reply,
                plan.undone,
                &plan.reverted_ids,
                &plan.warnings,
                0,
            );
        }
    }

    fn advance_revert<R: Runtime>(
        &mut self,
        app: &AppHandle<R>,
        shared: &IpcShared,
        mut state: PendingRevert,
        answer: Option<IpcUiReplyPayload>,
    ) {
        match answer {
            Some(a) if a.ok => {
                state.undone += 1;
                state.reverted_ids.push(state.current_record.id);
            }
            Some(a) => {
                let code = a.error_code.as_deref().unwrap_or(control_error::FAILED);
                let msg = a
                    .error_message
                    .as_deref()
                    .unwrap_or("The window could not revert setProperty");
                if code == control_error::NOT_FOUND || code == control_error::STALE_HANDLE {
                    state.warnings.push(format!(
                        "Property change #{} skipped (element no longer present): {msg}",
                        state.current_record.id
                    ));
                } else {
                    state.warnings.push(format!(
                        "Property change #{} failed ({code}): {msg}",
                        state.current_record.id
                    ));
                }
            }
            None => {
                state.timed_out_steps += 1;
                state.warnings.push(format!(
                    "Property change #{} timed out waiting for the window",
                    state.current_record.id
                ));
            }
        }

        if let Some(next_rec) = state.remaining_ui.pop_front() {
            match emit_ui_request(app, shared, "setProperty", &next_rec.before) {
                Ok(req_id) => {
                    let patience = self.max_wait.map_or(Duration::from_secs(5), |most| {
                        Duration::from_secs(5).min(most)
                    });
                    state.current_record = next_rec;
                    state.deadline = Instant::now() + patience;
                    self.pending_reverts.insert(req_id, state);
                    return;
                }
                Err(failure) => {
                    state.warnings.push(failure.message);
                }
            }
        }

        self.finish_revert_response(
            shared,
            state.line,
            &state.reply,
            state.undone,
            &state.reverted_ids,
            &state.warnings,
            state.timed_out_steps,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_revert_response(
        &mut self,
        shared: &IpcShared,
        line_index: usize,
        reply: &ControlReply,
        undone: usize,
        reverted_ids: &[u64],
        warnings: &[String],
        timed_out_steps: usize,
    ) {
        if undone == 0 && timed_out_steps > 0 {
            let failure = MethodFailure::new(
                control_error::TIMEOUT,
                "The window did not confirm reverting setProperty in time",
            )
            .with_details(serde_json::json!({ "warnings": warnings }));
            self.answer_fail(line_index, reply, &failure);
            return;
        }
        shared.record_event(
            "live",
            serde_json::json!({ "action": "revert", "undone": undone }),
        );
        let remaining = shared
            .changes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect::<Vec<_>>();
        let mut out = serde_json::json!({
            "ok": true,
            "undone": undone,
            "revertedIds": reverted_ids,
            "changes": remaining,
        });
        if let Some(&first_id) = reverted_ids.first() {
            out["revertedId"] = serde_json::Value::from(first_id);
        }
        if !warnings.is_empty() {
            out["warnings"] = serde_json::json!(warnings);
        }
        if let Some(line) = self.lines.get_mut(line_index) {
            let _ = line.transport.answer_ok(reply, &serde_to_qt(&out));
        }
    }

    /// Starts or stops one transport as it wants; the main one's state is the settings'.
    fn keep_listening(&mut self, index: usize, shared: &IpcShared) {
        let line = &mut self.lines[index];
        let want = line.transport.wanted(shared);
        let main = line.transport.is_main();
        if want && !line.listening {
            line.transport.sync_open(shared);
            if line.transport.listen() {
                line.listening = true;
                if main {
                    shared.running.store(true, Ordering::Relaxed);
                    *shared.last_error.lock().unwrap_or_else(|e| e.into_inner()) = None;
                }
                line.transport.process_grant_commands(shared);
                shared.record_event(
                    "ipc.started",
                    serde_json::json!({ "socketPath": line.transport.address() }),
                );
            } else {
                let err_msg = line.transport.error();
                if main {
                    shared.running.store(false, Ordering::Relaxed);
                    *shared.last_error.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(err_msg.clone());
                }
                if line.transport.issues_grants() {
                    // The grants asked for are refused now; a revocation stays queued, so a
                    // token never outlives its revocation when the transport listens again.
                    let mut cmds = shared
                        .grant_commands
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    cmds.retain(|cmd| match cmd {
                        GrantCommand::Add { reply, .. } => {
                            let _ = reply.send(Err(err_msg.clone()));
                            false
                        }
                        GrantCommand::Revoke { .. } => true,
                    });
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        } else if want && line.listening {
            line.transport.sync_open(shared);
            line.transport.process_grant_commands(shared);
        } else if !want && line.listening {
            self.close_line(index, shared);
            shared.record_event("ipc.stopped", serde_json::json!({}));
        }
    }

    fn is_connected(&self, waiting: &PendingUi) -> bool {
        self.lines
            .get(waiting.line)
            .is_some_and(|line| line.listening && line.transport.is_connected(&waiting.reply))
    }

    /// Answers a request the window answered (`answer`) or did not answer in time (`None`).
    fn finish<R: Runtime>(
        &mut self,
        app: &AppHandle<R>,
        shared: &IpcShared,
        waiting: PendingUi,
        answer: Option<IpcUiReplyPayload>,
    ) {
        match finish_ui_call(app, shared, &waiting.method, waiting.then, answer) {
            Ok(value) => {
                if let Some(line) = self.lines.get_mut(waiting.line) {
                    let _ = line
                        .transport
                        .answer_ok(&waiting.reply, &serde_to_qt(&value));
                }
            }
            Err(failure) => self.answer_fail(waiting.line, &waiting.reply, &failure),
        }
    }

    fn answer_fail(&mut self, index: usize, reply: &ControlReply, failure: &MethodFailure) {
        let details = match serde_to_qt(&failure.details) {
            QtValue::Object(object) => object,
            _ => QtObject::new(),
        };
        if let Some(line) = self.lines.get_mut(index) {
            let _ = line
                .transport
                .answer_fail(reply, &failure.code, &failure.message, &details);
        }
    }

    /// Stops one transport; what the window still owed its clients is forgotten with them.
    fn close_line(&mut self, index: usize, shared: &IpcShared) {
        let line = &mut self.lines[index];
        line.transport.close();
        line.listening = false;
        if line.transport.is_main() {
            shared.running.store(false, Ordering::Relaxed);
        }
        self.pending.retain(|_, waiting| waiting.line != index);
        self.pending_chat_live
            .retain(|waiting| waiting.line != index);
        self.pending_chat_wait
            .retain(|waiting| waiting.line != index);
        self.pending_events.retain(|waiting| waiting.line != index);
        self.pending_reverts
            .retain(|_, waiting| waiting.line != index);
    }

    /// Stops every transport.
    pub(crate) fn close(&mut self, shared: &IpcShared) {
        for index in 0..self.lines.len() {
            self.close_line(index, shared);
        }
        shared
            .ui_replies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
}

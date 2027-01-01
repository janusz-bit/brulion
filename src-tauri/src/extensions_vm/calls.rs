//! Per-call capture buffer and suspended call state (`brulion.ask`, `choose`, `form`, `brulion.ai`).

use std::time::Instant;

use brulion_extensions::VariantMap;
use brulion_extensions::reactions::Hook;
use serde_json::Value as JsonValue;
use tokio::sync::oneshot;

#[cfg(test)]
use crate::extension_timers::{ExtNotificationEventDto, ExtTimerEndedDto};
use crate::extensions_ai::AiTicket;

use super::app_bridge::PendingAppAction;
use super::convert::elapsed_ms_since;
use super::dto::{
    ExtActionResultDto, ExtCommandResultDto, ExtNodeDto, ExtTimerDto, ExtViewResultDto,
};
use super::{CONSOLE_EXT_ID, MAX_CAPTURE_LOGS};

// ---------------------------------------------------------------------------
// Per-call capture buffer wired to `NotebookHost` callbacks
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Clone)]
pub(super) struct CallCapture {
    pub(super) logs: Vec<String>,
    pub(super) mutated_paths: Vec<String>,
    pub(super) notices: Vec<String>,
    #[cfg(test)]
    pub(super) notifications: Vec<ExtNotificationEventDto>,
    pub(super) last_timer: Option<ExtTimerDto>,
    pub(super) open_page: Option<String>,
    pub(super) app_actions: Vec<PendingAppAction>,
}

impl CallCapture {
    pub(super) fn reset_call(&mut self) {
        self.logs.clear();
        self.mutated_paths.clear();
        self.notices.clear();
        #[cfg(test)]
        self.notifications.clear();
        self.last_timer = None;
        self.open_page = None;
        self.app_actions.clear();
    }

    /// Adds what a later part of the same call did.
    pub(super) fn absorb(&mut self, later: &CallCapture) {
        let room = MAX_CAPTURE_LOGS.saturating_sub(self.logs.len());
        self.logs.extend(later.logs.iter().take(room).cloned());
        for path in &later.mutated_paths {
            self.push_mutated(path);
        }
        self.notices.extend(later.notices.iter().cloned());
        #[cfg(test)]
        self.notifications
            .extend(later.notifications.iter().cloned());
        if later.last_timer.is_some() {
            self.last_timer.clone_from(&later.last_timer);
        }
        if later.open_page.is_some() {
            self.open_page.clone_from(&later.open_page);
        }
        self.app_actions.extend(later.app_actions.iter().cloned());
    }

    pub(super) fn push_log(&mut self, ext: &str, message: &str) {
        if self.logs.len() >= MAX_CAPTURE_LOGS {
            return;
        }
        if ext.is_empty() || ext == CONSOLE_EXT_ID {
            self.logs.push(message.to_owned());
        } else {
            self.logs.push(format!("[{ext}] {message}"));
        }
    }

    pub(super) fn push_mutated(&mut self, path: &str) {
        if !path.is_empty() && !self.mutated_paths.iter().any(|p| p == path) {
            self.mutated_paths.push(path.to_owned());
        }
    }
}

// ---------------------------------------------------------------------------
// A call into an extension on its way through questions and `brulion.ai`
// ---------------------------------------------------------------------------

/// What the caller of an extension gets once its call has ended.
#[derive(Debug, Clone)]
pub(super) enum CallOrigin {
    /// An action of the view: the view drawn anew, with the action's message.
    Action { view_id: String },
    /// A command, or an answered question: its value and message.
    Command,
    /// A reaction (`brulion.on`): nobody waits for it. Its value goes to the console.
    Reaction {
        hook: Hook,
        depth: i64,
        /// [`Turn::outside`], until a page it made was counted ([`VmSession::count_answer`]).
        outside: bool,
    },
}

/// The answers a caller gave along with its arguments (`choice`, `answer`, `form`), each for the
/// first question of its kind.
#[derive(Debug, Clone, Default)]
pub(super) struct GivenAnswers {
    pub(super) args: VariantMap,
    pub(super) choice_used: bool,
    pub(super) ask_used: bool,
    pub(super) form_used: bool,
}

/// A call into the extension `extension` that has not ended yet.
#[derive(Debug, Clone)]
pub(super) struct OpenCall {
    pub(super) extension: String,
    pub(super) origin: CallOrigin,
    pub(super) is_wasm: bool,
    pub(super) started: Instant,
    pub(super) answers: GivenAnswers,
    /// What it did before it last waited for the model.
    pub(super) done: CallCapture,
    pub(super) ai_rounds: u32,
}

impl OpenCall {
    /// How deep in a chain of extensions answering each other its writes are.
    pub(super) fn depth_of_writes(&self) -> i64 {
        match self.origin {
            CallOrigin::Reaction { depth, .. } => depth + 1,
            CallOrigin::Action { .. } | CallOrigin::Command => 1,
        }
    }
}

/// A call of the session that waits for the model.
pub(super) struct AiCall {
    /// Its number in the engine.
    pub(super) engine_call: i64,
    pub(super) call: OpenCall,
    /// Dropped with the call: whoever asks the model for it then stops (`AiTicket::call_gone`).
    pub(super) _alive: oneshot::Sender<()>,
}

/// A call that has ended.
#[derive(Debug)]
pub(super) enum CallDone {
    Action(Box<ExtActionResultDto>),
    Command(Box<ExtCommandResultDto>),
    Reaction(ReactionDone),
}

/// What a reaction did, for the app to show.
#[derive(Debug, Default)]
pub(super) struct ReactionDone {
    pub(super) mutated_paths: Vec<String>,
    pub(super) notices: Vec<String>,
    #[cfg(test)]
    pub(super) notifications: Vec<ExtNotificationEventDto>,
}

/// What a round of reactions did.
#[derive(Debug, Default)]
pub(crate) struct ReactionRound {
    pub mutated_paths: Vec<String>,
    pub notices: Vec<String>,
    #[cfg(test)]
    pub notifications: Vec<ExtNotificationEventDto>,
    #[cfg(test)]
    pub ended_timers: Vec<ExtTimerEndedDto>,
    /// The reactions that wait for the model ([`answer_reaction`]).
    pub waiting: Vec<WaitingReaction>,
}

/// A reaction that stopped at `brulion.ai`.
#[derive(Debug)]
pub(crate) struct WaitingReaction(pub(super) CallStep);

impl ReactionRound {
    pub(super) fn add(&mut self, step: CallStep) {
        match step {
            CallStep::Done(CallDone::Reaction(done)) => {
                for path in done.mutated_paths {
                    if !self.mutated_paths.contains(&path) {
                        self.mutated_paths.push(path);
                    }
                }
                self.notices.extend(done.notices);
                #[cfg(test)]
                self.notifications.extend(done.notifications);
            }
            CallStep::Done(CallDone::Action(_) | CallDone::Command(_)) => {}
            waiting @ CallStep::Model { .. } => self.waiting.push(WaitingReaction(waiting)),
        }
    }
}

/// How far a call came: to its end, or to a `brulion.ai` that has to be answered first.
#[derive(Debug)]
pub(super) enum CallStep {
    Done(CallDone),
    Model {
        ticket: Box<AiTicket>,
        origin: CallOrigin,
    },
}

/// What a call ends with when it may not wait for the model any longer.
pub(super) const AI_CALL_ENDED: &str = "The request to the AI model ended: the app was locked, the \
                             extension was switched off or changed, or another notebook was \
                             opened.";

/// The same of a reaction, which Restricted Mode ends too.
pub(super) const AI_REACTION_ENDED: &str = "The request to the AI model ended: the app was locked, \
                                 Restricted mode was switched on, the extension was switched \
                                 off or changed, or another notebook was opened.";

/// The result of a call whose extension is gone while it waited for the model.
pub(super) fn call_given_up(origin: &CallOrigin, extension: &str) -> CallDone {
    match origin {
        CallOrigin::Action { view_id } => CallDone::Action(Box::new(ExtActionResultDto {
            ok: false,
            view: ExtViewResultDto {
                extension_id: extension.to_owned(),
                view_id: view_id.clone(),
                title: extension.to_owned(),
                generation: 0,
                root: ExtNodeDto::Alert {
                    title: String::new(),
                    text: AI_CALL_ENDED.to_owned(),
                    tone: "warning".to_owned(),
                },
                logs: Vec::new(),
                elapsed_ms: 0,
                timer: None,
                error: Some(AI_CALL_ENDED.to_owned()),
            },
            toast: None,
            toast_tone: None,
            mutated_paths: Vec::new(),
            open_page: None,
            question: None,
            error: Some(AI_CALL_ENDED.to_owned()),
            app_actions: Vec::new(),
        })),
        CallOrigin::Command => CallDone::Command(Box::new(ExtCommandResultDto::failed(
            Instant::now(),
            AI_CALL_ENDED.to_owned(),
        ))),
        CallOrigin::Reaction { .. } => CallDone::Reaction(ReactionDone::default()),
    }
}

impl ExtCommandResultDto {
    pub(super) fn failed(started: Instant, error: String) -> Self {
        Self {
            ok: false,
            output: String::new(),
            value: JsonValue::Null,
            logs: Vec::new(),
            toast: None,
            toast_tone: None,
            open_page: None,
            mutated_paths: Vec::new(),
            elapsed_ms: elapsed_ms_since(started),
            question: None,
            error: Some(error),
            app_actions: Vec::new(),
        }
    }
}

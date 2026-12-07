//! `aiask.{h,cpp}`: one-shot AI prompt controller (`AiAsk`).
//!
//! Sends a single system + user prompt through the host's configured AI client, guards against
//! stale replies after [`AiAsk::stop`] or a subsequent [`AiAsk::ask`], and strips a single outer
//! Markdown code fence from the answer via [`cleaned`].

use std::cell::RefCell;
use std::rc::Rc;

use brulion_ai::{DoneCallback, Pending, Request, text_message};
use brulion_tr::tr;

/// What [`AiAsk`] needs from the host (the workspace's AI extension).
pub trait AiAskHost {
    /// True when the configured AI settings are usable.
    fn ai_available(&self) -> bool;
    /// Sends `request`; `done` is called once with the reply.
    fn send_ai(&self, request: Request, done: DoneCallback) -> Pending;
}

/// Events emitted by [`AiAsk`] (the C++ signals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiAskEvent {
    HostChanged,
    AvailableChanged,
    BusyChanged,
    Answered { ok: bool, text: String },
}

#[derive(Debug, Default)]
struct State {
    busy: bool,
    request_id: u64,
    events: Vec<AiAskEvent>,
}

impl State {
    fn set_busy(&mut self, busy: bool) {
        if self.busy == busy {
            return;
        }
        self.busy = busy;
        self.events.push(AiAskEvent::BusyChanged);
    }
}

/// One-shot AI prompt controller (`brulion::shell::AiAsk`).
pub struct AiAsk {
    host: Option<Rc<dyn AiAskHost>>,
    state: Rc<RefCell<State>>,
    pending: Option<Pending>,
}

impl std::fmt::Debug for AiAsk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.state.borrow();
        f.debug_struct("AiAsk")
            .field("has_host", &self.host.is_some())
            .field("busy", &state.busy)
            .field("request_id", &state.request_id)
            .finish_non_exhaustive()
    }
}

impl Default for AiAsk {
    fn default() -> Self {
        Self::new(None)
    }
}

impl Drop for AiAsk {
    fn drop(&mut self) {
        if let Some(pending) = self.pending.take() {
            pending.stop();
        }
    }
}

impl AiAsk {
    pub fn new(host: Option<Rc<dyn AiAskHost>>) -> Self {
        Self {
            host,
            state: Rc::new(RefCell::new(State::default())),
            pending: None,
        }
    }

    /// Replaces the host, stopping any in-flight request first.
    pub fn set_host(&mut self, host: Option<Rc<dyn AiAskHost>>) {
        self.stop();
        self.host = host;
        let mut state = self.state.borrow_mut();
        state.events.push(AiAskEvent::HostChanged);
        state.events.push(AiAskEvent::AvailableChanged);
    }

    /// Call when the host's AI settings changed.
    pub fn on_ai_settings_changed(&mut self) {
        self.state
            .borrow_mut()
            .events
            .push(AiAskEvent::AvailableChanged);
    }

    pub fn available(&self) -> bool {
        self.host.as_ref().is_some_and(|h| h.ai_available())
    }

    pub fn busy(&self) -> bool {
        self.state.borrow().busy
    }

    /// Drains all events produced since the last call, in order.
    pub fn take_events(&mut self) -> Vec<AiAskEvent> {
        std::mem::take(&mut self.state.borrow_mut().events)
    }

    /// Sends one prompt; returns `false` when AI is unavailable or `prompt` is blank.
    pub fn ask(&mut self, system: &str, prompt: &str) -> bool {
        if !self.available() || prompt.trim().is_empty() {
            return false;
        }
        self.stop();
        let Some(host) = self.host.clone() else {
            return false;
        };
        let request = Request {
            system: system.to_owned(),
            messages: vec![text_message("user", prompt)],
            ..Request::default()
        };

        let id = {
            let mut state = self.state.borrow_mut();
            state.request_id = state.request_id.wrapping_add(1);
            state.set_busy(true);
            state.request_id
        };

        let weak = Rc::downgrade(&self.state);
        let pending = host.send_ai(
            request,
            Box::new(move |reply| {
                let Some(state_rc) = weak.upgrade() else {
                    return;
                };
                let mut state = state_rc.borrow_mut();
                if id != state.request_id {
                    return;
                }
                state.set_busy(false);
                if !reply.ok {
                    if reply.error != "stopped" {
                        state.events.push(AiAskEvent::Answered {
                            ok: false,
                            text: reply.error.clone(),
                        });
                    }
                    return;
                }
                let text = cleaned(&reply.text);
                if text.is_empty() {
                    state.events.push(AiAskEvent::Answered {
                        ok: false,
                        text: tr!("brulion::shell::AiAsk", "The AI gave no text: try again."),
                    });
                } else {
                    state.events.push(AiAskEvent::Answered { ok: true, text });
                }
            }),
        );
        self.pending = Some(pending);
        true
    }

    /// Cancels the in-flight request (if any) and marks the controller idle.
    pub fn stop(&mut self) {
        {
            let mut state = self.state.borrow_mut();
            state.request_id = state.request_id.wrapping_add(1);
            state.set_busy(false);
        }
        if let Some(pending) = self.pending.take() {
            pending.stop();
        }
    }
}

/// Trims whitespace and removes a single enclosing triple-backtick fence (```` ```lang\n…\n``` ````)
/// if present.
pub fn cleaned(text: &str) -> String {
    let t = text.trim();
    if t.starts_with("```") && t.ends_with("```") && t.len() >= 6 {
        let first_end = t.find('\n');
        let last_start = t.rfind('\n');
        if let (Some(first_end), Some(last_start)) = (first_end, last_start)
            && first_end > 0
            && last_start > first_end
            && t[last_start + 1..].trim() == "```"
        {
            return t[first_end + 1..last_start].trim().to_owned();
        }
    }
    t.to_owned()
}

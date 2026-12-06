//! The requests of a state machine on the host's [`Http`], and their answers waiting for it: the
//! callback the host runs (later, on its main thread, never inside `send`) only puts the answer
//! in an inbox; the state machine takes the answers when the host calls its `pump` — which is
//! also what sends the requests it has queued. No state is shared with a callback but the inbox,
//! so a machine dropped with requests on their way leaves them to answer nowhere. The inbox is an
//! `Rc<RefCell>`: the callback is not `Send` (it runs on the host's main thread, R7), and neither
//! is a machine.

use std::cell::RefCell;
use std::rc::Rc;

use brulion_host::{Http, HttpRequest, HttpResult};

/// The inbox of the answers: `(tag, result)` in the order they came.
#[derive(Debug, Clone, Default)]
pub(crate) struct Wire {
    inbox: Rc<RefCell<Vec<(u64, HttpResult)>>>,
}

impl Wire {
    /// Sends `request` over `http`; its answer comes to [`Self::take`] under `tag`.
    pub(crate) fn send(&self, http: &dyn Http, tag: u64, request: HttpRequest) {
        let inbox = Rc::clone(&self.inbox);
        http.send(
            request,
            Box::new(move |result| {
                inbox.borrow_mut().push((tag, result));
            }),
        );
    }

    /// The answers that have come since the last call.
    pub(crate) fn take(&self) -> Vec<(u64, HttpResult)> {
        std::mem::take(&mut *self.inbox.borrow_mut())
    }
}

/// A timer the host starts for the state machine: when it has run for `after_ms` the host calls
/// the machine's `timer_fired(ticket)` (a timer started earlier and cancelled since, or one that
/// the machine has left behind, does nothing: its ticket is no longer the machine's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timer {
    pub ticket: u64,
    pub after_ms: i64,
}

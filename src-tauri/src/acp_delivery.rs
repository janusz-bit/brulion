//! What becomes of a message for an agent of a paired computer, told to the window that sent it.
//!
//! The window's text has left its field when the message goes into the session here, and the
//! computer may take it much later, or never. So each such message has a [`Ticket`], which goes with
//! it through the session. Whoever holds it when the message cannot be sent offers the message back
//! ([`Ticket::give_back`]); the window that asked with the ticket's id ([`Deliveries::outcome`])
//! takes it ([`Deliveries::take_back`]), and only then it leaves its thread for its field: a window
//! that was closed, or reloaded, takes nothing, and the message stays in its thread. (One that waits
//! for the agent's turn is in the memory of its session alone until then.) A ticket that is let go of says that the message stays there.

#![forbid(unsafe_code)]

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tokio::sync::oneshot;

/// The messages whose windows have not asked yet, at most. (A window asks as soon as it has the id.)
const MAX_UNASKED: usize = 256;

/// A message offered back to its window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Offer {
    pub session_id: String,
    /// The message among the session's (`AcpMessageDto::id`).
    pub message_id: String,
    /// Why it was not sent, in the user's language.
    pub reason: String,
}

type Offers = Arc<Mutex<HashMap<String, Offer>>>;

/// Goes with a message until the computer has it.
#[derive(Debug)]
pub(crate) struct Ticket {
    id: String,
    window: oneshot::Sender<String>,
    offers: Offers,
}

impl Ticket {
    /// Offers the message back; its id to ask with whether it was taken
    /// ([`Deliveries::take_back`]). `None`: no window waits for it.
    pub(crate) fn give_back(self, offer: Offer) -> Option<String> {
        let reason = offer.reason.clone();
        let mut offers = self.offers.lock().unwrap_or_else(|e| e.into_inner());
        offers.insert(self.id.clone(), offer);
        if self.window.send(reason).is_err() {
            offers.remove(&self.id);
            return None;
        }
        Some(self.id)
    }
}

/// What the window hears of a message it sent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpDeliveryDto {
    /// The message was not sent: `acp_message_take_back` takes it into its field again.
    pub given_back: bool,
    /// Why, in the user's language.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Of several messages given back, the one with the smaller number was written first.
    pub order: u64,
}

#[derive(Debug, Default)]
pub(crate) struct Deliveries {
    last: AtomicU64,
    unasked: Mutex<VecDeque<(String, oneshot::Receiver<String>)>>,
    offers: Offers,
}

impl Deliveries {
    /// A ticket for one message, and the id its window asks with.
    pub(crate) fn issue(&self) -> (String, Ticket) {
        let id = (self.last.fetch_add(1, Ordering::Relaxed) + 1).to_string();
        let (window, outcome) = oneshot::channel();
        let mut unasked = self.unasked.lock().unwrap_or_else(|e| e.into_inner());
        if unasked.len() >= MAX_UNASKED {
            unasked.pop_front();
        }
        unasked.push_back((id.clone(), outcome));
        let ticket = Ticket {
            id: id.clone(),
            window,
            offers: Arc::clone(&self.offers),
        };
        (id, ticket)
    }

    /// Waits until it is known what became of the message `id`. (One nobody knows is not given back:
    /// it was asked about before.)
    pub(crate) async fn outcome(&self, id: &str) -> AcpDeliveryDto {
        let outcome = {
            let mut unasked = self.unasked.lock().unwrap_or_else(|e| e.into_inner());
            let at = unasked.iter().position(|(known, _)| known == id);
            at.and_then(|at| unasked.remove(at))
        };
        let Some((_, outcome)) = outcome else {
            return AcpDeliveryDto::default();
        };
        outcome.await.map_or_else(
            |_| AcpDeliveryDto::default(),
            |reason| AcpDeliveryDto {
                given_back: true,
                reason: Some(reason),
                order: id.parse().unwrap_or_default(),
            },
        )
    }

    /// Whoever comes first gets the offer: the window, or the thread once no window came.
    pub(crate) fn take_back(&self, id: &str) -> Option<Offer> {
        let mut offers = self.offers.lock().unwrap_or_else(|e| e.into_inner());
        offers.remove(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::async_runtime::block_on;

    fn offer(reason: &str) -> Offer {
        Offer {
            session_id: "acp_1".to_owned(),
            message_id: "m1".to_owned(),
            reason: reason.to_owned(),
        }
    }

    #[test]
    fn a_message_is_given_back_once() {
        let deliveries = Deliveries::default();
        let (first_id, first) = deliveries.issue();
        let (second_id, second) = deliveries.issue();
        assert_eq!(second.give_back(offer("Zażółć")), Some(second_id.clone()));
        assert_eq!(first.give_back(offer("gęślą")), Some(first_id.clone()));
        let first = block_on(deliveries.outcome(&first_id));
        let second = block_on(deliveries.outcome(&second_id));
        assert!(first.given_back && second.given_back);
        assert_eq!(first.reason.as_deref(), Some("gęślą"));
        assert!(first.order < second.order, "in the order they were written");
        assert_eq!(deliveries.take_back(&first_id), Some(offer("gęślą")));
        assert_eq!(deliveries.take_back(&first_id), None);
        assert!(!block_on(deliveries.outcome(&first_id)).given_back);
    }

    #[test]
    fn a_ticket_let_go_of_says_that_the_message_stays() {
        let deliveries = Deliveries::default();
        let (id, ticket) = deliveries.issue();
        drop(ticket);
        assert_eq!(block_on(deliveries.outcome(&id)), AcpDeliveryDto::default());
        assert_eq!(deliveries.take_back(&id), None);
        assert!(!block_on(deliveries.outcome("nieznany")).given_back);
    }

    #[test]
    fn a_message_nobody_waits_for_is_not_offered() {
        let deliveries = Deliveries::default();
        let (id, oldest) = deliveries.issue();
        let others: Vec<_> = (0..MAX_UNASKED).map(|_| deliveries.issue()).collect();
        assert_eq!(oldest.give_back(offer("nikt nie pyta")), None);
        assert_eq!(deliveries.take_back(&id), None);
        assert_eq!(others.len(), MAX_UNASKED);
    }
}

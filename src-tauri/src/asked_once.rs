//! What other devices ask of this app under an id of their own, done once. A device that does not
//! know whether its message arrived sends it again under the same id: the second one is answered
//! as the first was, or waits for it while it still runs. One that failed may be asked again.
//!
//! Kept in memory, so within one run of the app.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use brulion_ipc::protocol::control_error;
use serde_json::Value;

/// The answer to a request: its result, or the error's code and message.
pub(crate) type Answer = Result<Value, (String, String)>;

/// How long an answer is remembered, and how many are (the oldest forgotten first).
const ANSWER_KEPT_FOR: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_ANSWERS: usize = 256;
/// How long a request waits for the first of its id.
const WAIT_FOR_FIRST: Duration = Duration::from_secs(120);

/// A request that is done once. Who asked is part of it: no device gets another's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AskedKey {
    pub method: &'static str,
    pub from: String,
    pub id: String,
}

struct Asked {
    key: AskedKey,
    /// `None` while the first still runs.
    answer: Option<(Instant, Value)>,
}

/// Managed state: the requests with an id that run or were done.
pub(crate) struct AskedOnce {
    asked: Mutex<VecDeque<Asked>>,
    changed: Condvar,
    kept_for: Duration,
    waits_for: Duration,
}

impl Default for AskedOnce {
    fn default() -> Self {
        Self::with_times(ANSWER_KEPT_FOR, WAIT_FOR_FIRST)
    }
}

/// The first request of an id while it runs. Dropped, also by a panic, it lets the others go on:
/// with its answer, or to try themselves.
struct First<'a> {
    of: &'a AskedOnce,
    key: AskedKey,
    answer: Option<Value>,
}

impl Drop for First<'_> {
    fn drop(&mut self) {
        let mut asked = self.of.lock();
        asked.retain(|a| a.key != self.key);
        if let Some(answer) = self.answer.take() {
            asked.push_back(Asked {
                key: self.key.clone(),
                answer: Some((Instant::now(), answer)),
            });
            if asked.iter().filter(|a| a.answer.is_some()).count() > MAX_ANSWERS
                && let Some(oldest) = asked.iter().position(|a| a.answer.is_some())
            {
                asked.remove(oldest);
            }
        }
        drop(asked);
        self.of.changed.notify_all();
    }
}

impl AskedOnce {
    fn with_times(kept_for: Duration, waits_for: Duration) -> Self {
        Self {
            asked: Mutex::default(),
            changed: Condvar::new(),
            kept_for,
            waits_for,
        }
    }

    fn lock(&self) -> MutexGuard<'_, VecDeque<Asked>> {
        self.asked.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Runs `run` unless a request of the same `key` runs or was done: then its answer.
    pub(crate) fn run(&self, key: AskedKey, run: impl FnOnce() -> Answer) -> Answer {
        let deadline = Instant::now() + self.waits_for;
        let mut asked = self.lock();
        loop {
            asked.retain(|a| {
                a.answer
                    .as_ref()
                    .is_none_or(|(at, _)| at.elapsed() < self.kept_for)
            });
            match asked.iter().find(|a| a.key == key) {
                None => break,
                Some(Asked {
                    answer: Some((_, answer)),
                    ..
                }) => return Ok(answer.clone()),
                Some(_) => {}
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err((
                    control_error::TIMEOUT.to_owned(),
                    "This message is still being taken".to_owned(),
                ));
            }
            asked = self
                .changed
                .wait_timeout(asked, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        asked.push_back(Asked {
            key: key.clone(),
            answer: None,
        });
        drop(asked);
        let mut first = First {
            of: self,
            key,
            answer: None,
        };
        let result = run();
        first.answer = result.as_ref().ok().map(kept_answer);
        result
    }
}

/// What is kept of an answer: its plain values (the conversation's `path` …), not the whole thread
/// it may carry.
fn kept_answer(answer: &Value) -> Value {
    match answer {
        Value::Object(fields) => fields
            .iter()
            .filter(|(_, value)| !value.is_object() && !value.is_array())
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect(),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;

    use serde_json::json;

    use super::*;

    fn key(from: &str, id: &str) -> AskedKey {
        AskedKey {
            method: "chatSend",
            from: from.to_owned(),
            id: id.to_owned(),
        }
    }

    fn failed() -> Answer {
        Err(("busy".to_owned(), "Tura już trwa".to_owned()))
    }

    #[test]
    fn a_repeated_request_gets_the_first_answer_without_its_thread() {
        let once = AskedOnce::default();
        let first = json!({ "path": "AI/żółw.md", "queued": true, "thread": { "id": "żółw" } });
        assert_eq!(once.run(key("a", "id"), || Ok(first.clone())), Ok(first));
        assert_eq!(
            once.run(key("a", "id"), || panic!("done twice")),
            Ok(json!({ "path": "AI/żółw.md", "queued": true }))
        );
    }

    #[test]
    fn another_device_id_or_method_is_another_request() {
        let once = AskedOnce::default();
        let _ = once.run(key("a", "id"), || Ok(json!("pierwszy")));
        assert_eq!(
            once.run(key("b", "id"), || Ok(json!("obcy"))),
            Ok(json!("obcy"))
        );
        assert_eq!(
            once.run(key("a", "id2"), || Ok(json!("drugi"))),
            Ok(json!("drugi"))
        );
        let start = AskedKey {
            method: "chatStart",
            ..key("a", "id")
        };
        assert_eq!(once.run(start, || Ok(json!("wątek"))), Ok(json!("wątek")));
    }

    #[test]
    fn one_that_failed_or_panicked_is_tried_again() {
        let once = AskedOnce::default();
        assert_eq!(once.run(key("a", "id"), failed), failed());
        let broken = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            once.run(key("a", "id"), || panic!("pękło"))
        }));
        assert!(broken.is_err());
        assert_eq!(
            once.run(key("a", "id"), || Ok(json!("dotarło"))),
            Ok(json!("dotarło"))
        );
    }

    /// Two of one id at once, the first answering `first`: how often it was done, and the second's
    /// answer.
    fn both_at_once(first: Answer) -> (usize, Answer) {
        let once = AskedOnce::default();
        let done = AtomicUsize::new(0);
        let (started, is_started) = mpsc::channel();
        let (go_on, may_go_on) = mpsc::channel::<()>();
        let (once, done) = (&once, &done);
        std::thread::scope(|scope| {
            scope.spawn(move || {
                let _ = once.run(key("a", "id"), || {
                    done.fetch_add(1, Ordering::SeqCst);
                    started.send(()).unwrap();
                    may_go_on.recv().unwrap();
                    first
                });
            });
            is_started.recv().unwrap();
            let second = scope.spawn(move || {
                once.run(key("a", "id"), || {
                    done.fetch_add(1, Ordering::SeqCst);
                    Ok(json!("drugi"))
                })
            });
            std::thread::sleep(Duration::from_millis(50));
            assert!(!second.is_finished(), "it waits for the first");
            go_on.send(()).unwrap();
            let answer = second.join().unwrap();
            (done.load(Ordering::SeqCst), answer)
        })
    }

    #[test]
    fn one_that_comes_while_the_first_runs_waits_for_its_answer() {
        assert_eq!(
            both_at_once(Ok(json!("pierwszy"))),
            (1, Ok(json!("pierwszy")))
        );
        assert_eq!(both_at_once(failed()), (2, Ok(json!("drugi"))));
    }

    #[test]
    fn the_wait_for_the_first_ends() {
        let once = AskedOnce::with_times(ANSWER_KEPT_FOR, Duration::from_millis(20));
        once.lock().push_back(Asked {
            key: key("a", "id"),
            answer: None,
        });
        let (code, _) = once
            .run(key("a", "id"), || panic!("done twice"))
            .unwrap_err();
        assert_eq!(code, control_error::TIMEOUT);
    }

    #[test]
    fn answers_are_bounded_in_number_and_time() {
        let once = AskedOnce::default();
        for i in 0..=MAX_ANSWERS {
            let _ = once.run(key("a", &format!("id{i}")), || Ok(json!(i)));
        }
        assert_eq!(once.lock().len(), MAX_ANSWERS);
        let again = |once: &AskedOnce, id: &str| once.run(key("a", id), || Ok(json!("nowy")));
        assert_eq!(again(&once, "id1"), Ok(json!(1)));
        assert_eq!(again(&once, "id0"), Ok(json!("nowy")), "the oldest is gone");

        let short = AskedOnce::with_times(Duration::ZERO, WAIT_FOR_FIRST);
        let _ = short.run(key("a", "id"), || Ok(json!("stary")));
        assert_eq!(again(&short, "id"), Ok(json!("nowy")));
    }
}

//! Messages given up where nobody can take them, or the thread cannot be written to: another notebook
//! is open, the app is locked, no window waits, the turn before failed, or the agent is gone.

use super::*;
use crate::acp_agents::{acp_discover_agents, acp_session_resume_queue};

impl Phone {
    fn rpc(&self, method: &str, params: Value) -> Value {
        let backend = self.app.state::<Mutex<AppBackend>>();
        let answer = backend.lock().unwrap().dispatch(method, params);
        answer.expect(method)
    }

    fn open_notebook(&self, name: &str) {
        let path = self.dir.path().join(name);
        std::fs::create_dir_all(&path).unwrap();
        self.rpc("vault.open", json!({ "path": path.to_string_lossy() }));
    }

    /// The window hears that the message is given back, for `why`, and asks for it.
    fn asks_back(&self, sent: &AcpThreadSendResultDto, why: &LinkFailure) -> bool {
        let outcome = self.outcome(sent);
        assert!(outcome.given_back, "{outcome:?}");
        let reason = outcome.reason.unwrap();
        assert!(in_every_language(why).contains(&reason), "{reason}");
        self.take_back(sent)
    }

    /// The thread has `texts`, and says at the end that `why` is the reason.
    fn waits_for_reason(&self, thread: &str, texts: &[&str], why: &LinkFailure) {
        until("the thread says why", || {
            self.thread(thread).len() > texts.len()
        });
        let there = self.thread(thread);
        assert_eq!(there[..texts.len()], *texts);
        assert_eq!(there.len(), texts.len() + 1, "{there:?}");
        let reason = there.last().unwrap();
        let is_told = |text: &String| reason.ends_with(&format!(": {text}"));
        assert!(in_every_language(why).iter().any(is_told), "{reason}");
    }
}

fn ended() -> LinkFailure {
    LinkFailure::Ended {
        why: End::AgentEnded,
        detail: String::new(),
        code: String::new(),
    }
}

const UNREACHED: LinkFailure = LinkFailure::Unsent { reached: false };

#[test]
fn what_waited_goes_back_while_another_notebook_is_open() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    phone.open_notebook("notatnik");
    let thread = with_an_answer(&phone);
    let working = phone.write(Some(&thread), "czekaj", "").unwrap();
    phone.assert_taken(&working);
    phone.wait_for_thread(&thread, &["pierwsza", "Odpowiedź: pierwsza", "czekaj"]);
    phone.waits_for_words(&working.session_id.unwrap(), "Zaczynam…");
    let waiting = phone.write(Some(&thread), "żółw", "queue").unwrap();
    phone.open_notebook("inny");
    computer.restart();
    assert!(phone.asks_back(&waiting, &ended()), "nothing else has it");
    phone.open_notebook("notatnik");
    // What was said before the end is written now, and the message is not.
    phone.waits_for_reason(
        &thread,
        &["pierwsza", "Odpowiedź: pierwsza", "czekaj", "Zaczynam…"],
        &ended(),
    );
}

#[test]
fn a_message_of_another_notebook_stays_there_with_the_reason() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, 700);
    phone.open_notebook("notatnik");
    let thread = with_an_answer(&phone);
    computer.set_away(true);
    let sent = phone.write(Some(&thread), "w drodze", "").unwrap();
    phone.wait_for_thread(&thread, &["pierwsza", "Odpowiedź: pierwsza", "w drodze"]);
    phone.open_notebook("inny");
    assert!(!phone.asks_back(&sent, &UNREACHED), "its thread holds it");
    // Nothing of it goes into the notebook that is open.
    thread::sleep(Duration::from_millis(1500));
    let threads = phone.rpc("agents.list", json!({}));
    assert_eq!(threads["threads"], json!([]));
    phone.open_notebook("notatnik");
    let texts = ["pierwsza", "Odpowiedź: pierwsza", "w drodze"];
    phone.waits_for_reason(&thread, &texts, &UNREACHED);
}

#[test]
fn a_message_given_up_behind_the_lock_is_told_of_after_it() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, 700);
    phone.open_notebook("notatnik");
    phone.rpc("lock.configure", json!({ "newPassphrase": "źdźbło" }));
    let thread = with_an_answer(&phone);
    computer.set_away(true);
    let sent = phone.write(Some(&thread), "żółw w drodze", "").unwrap();
    phone.wait_for_thread(
        &thread,
        &["pierwsza", "Odpowiedź: pierwsza", "żółw w drodze"],
    );
    phone.rpc("lock.lock", json!({}));
    assert!(!phone.asks_back(&sent, &UNREACHED), "its thread holds it");
    phone.rpc("lock.unlock", json!({ "passphrase": "źdźbło" }));
    let texts = ["pierwsza", "Odpowiedź: pierwsza", "żółw w drodze"];
    phone.waits_for_reason(&thread, &texts, &UNREACHED);
    // Once: nobody writes it again.
    thread::sleep(Duration::from_millis(1500));
    phone.waits_for_reason(&thread, &texts, &UNREACHED);
}

#[test]
fn what_waited_goes_back_behind_the_lock() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    phone.open_notebook("notatnik");
    phone.rpc("lock.configure", json!({ "newPassphrase": "źdźbło" }));
    let thread = with_an_answer(&phone);
    let working = phone.write(Some(&thread), "czekaj", "").unwrap();
    phone.assert_taken(&working);
    phone.waits_for_words(&working.session_id.unwrap(), "Zaczynam…");
    let waiting = phone.write(Some(&thread), "żółw", "queue").unwrap();
    phone.rpc("lock.lock", json!({}));
    computer.restart();
    assert!(phone.asks_back(&waiting, &ended()), "nothing else has it");
    phone.rpc("lock.unlock", json!({ "passphrase": "źdźbło" }));
    phone.waits_for_reason(
        &thread,
        &["pierwsza", "Odpowiedź: pierwsza", "czekaj", "Zaczynam…"],
        &ended(),
    );
}

/// A thread deleted meanwhile is not made anew by what it was owed.
#[test]
fn a_deleted_thread_is_owed_nothing() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, 700);
    phone.open_notebook("notatnik");
    let thread = with_an_answer(&phone);
    computer.set_away(true);
    let sent = phone.write(Some(&thread), "w drodze", "").unwrap();
    phone.wait_for_thread(&thread, &["pierwsza", "Odpowiedź: pierwsza", "w drodze"]);
    phone.open_notebook("inny");
    assert!(!phone.asks_back(&sent, &UNREACHED));
    let chats = phone.dir.path().join("notatnik/.brulion/chats");
    std::fs::remove_dir_all(chats).unwrap();
    phone.open_notebook("notatnik");
    thread::sleep(Duration::from_millis(2500));
    let threads = phone.rpc("agents.list", json!({}));
    assert_eq!(threads["threads"], json!([]));
}

/// A copy of the notebook has the same thread: it does not wait for what the first one is owed.
#[test]
fn a_copy_of_the_notebook_is_owed_nothing_of_the_other() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, 700);
    phone.open_notebook("notatnik");
    let thread = with_an_answer(&phone);
    let texts = ["pierwsza", "Odpowiedź: pierwsza", "w drodze"];
    let folder = |name: &str| phone.dir.path().join(name).join(".brulion/chats");
    std::fs::create_dir_all(folder("kopia")).unwrap();
    for file in std::fs::read_dir(folder("notatnik")).unwrap() {
        let file = file.unwrap();
        std::fs::copy(file.path(), folder("kopia").join(file.file_name())).unwrap();
    }
    computer.set_away(true);
    let sent = phone.write(Some(&thread), "w drodze", "").unwrap();
    phone.wait_for_thread(&thread, &texts);
    phone.open_notebook("kopia");
    assert!(!phone.asks_back(&sent, &UNREACHED), "its thread holds it");
    computer.set_away(false);
    let sent = phone.write(Some(&thread), "w kopii", "").unwrap();
    phone.assert_taken(&sent);
    phone.wait_for_thread(
        &thread,
        &[
            "pierwsza",
            "Odpowiedź: pierwsza",
            "w kopii",
            "Odpowiedź: w kopii",
        ],
    );
    phone.open_notebook("notatnik");
    phone.waits_for_reason(&thread, &texts, &UNREACHED);
}

/// A turn failed and the line is held. Asking which agents there are (each opening of the Agents view
/// does) takes nothing from the session: its line goes on, and it can be stopped.
#[test]
fn a_held_line_outlives_a_look_at_the_agents() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let thread = with_an_answer(&phone);
    computer.set_away(true);
    let failing = phone.write(Some(&thread), "zawiedź", "").unwrap();
    let waiting = phone.write(Some(&thread), "żółw", "queue").unwrap();
    computer.set_away(false);
    phone.assert_taken(&failing);
    let session = failing.session_id.unwrap();
    phone.wait_for_status(&session, "error");
    let agents = block_on(acp_discover_agents(handle(&phone))).unwrap();
    assert!(agents.active_session.is_none(), "it does not work");
    let poll = phone.poll(&session).expect("the session is there");
    assert_eq!(
        (poll.queued_prompts, poll.queue_held),
        (vec!["żółw".to_owned()], true)
    );
    let before = ["pierwsza", "Odpowiedź: pierwsza", "zawiedź", "Połowa"];
    until("the thread says that the turn failed", || {
        let texts = phone.thread(&thread);
        texts.len() == 5 && texts[..4] == before && texts[4].ends_with(": Limit")
    });

    block_on(acp_session_resume_queue(handle(&phone), session.clone())).unwrap();
    phone.assert_taken(&waiting);
    until("it is answered in the thread", || {
        phone.thread(&thread)[5..] == ["żółw", "Odpowiedź: żółw"]
    });

    block_on(acp_session_stop(handle(&phone), session)).unwrap();
    until("its agent there is gone", || {
        computer.knobs.stream_count.load(Ordering::SeqCst) == 0
    });
}

/// The computer has the message and its word of it is slow: the message does not go back as well.
#[test]
fn a_message_stopped_while_its_confirmation_is_slow_stays() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let thread = with_an_answer(&phone);
    let knobs = &computer.knobs;
    knobs.hold_send_answers.store(true, Ordering::SeqCst);
    knobs.deaf_to_polls.store(true, Ordering::SeqCst);
    let sent = phone.write(Some(&thread), "czekaj — raz", "").unwrap();
    until("the agent has it", || computer.prompts().len() == 2);
    block_on(acp_session_stop(
        handle(&phone),
        sent.session_id.clone().unwrap(),
    ))
    .unwrap();
    phone.assert_taken(&sent);
    let texts = ["pierwsza", "Odpowiedź: pierwsza", "czekaj — raz"];
    phone.waits_for_reason(&thread, &texts, &LinkFailure::Doubtful);
    // The agent there is told to stop all the same.
    until("the agent was told to stop", || {
        computer.heard("session/cancel").len() == 1
    });
}

/// The computer took the message and lost its power, while its word of it was on the way: it does not
/// remember the message, and gets it once.
#[test]
fn a_send_that_hangs_while_the_computer_starts_again_is_not_sent_twice() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let thread = with_an_answer(&phone);
    let knobs = &computer.knobs;
    for knob in [
        &knobs.hold_send_answers,
        &knobs.deaf_to_polls,
        &knobs.leak_sends,
    ] {
        knob.store(true, Ordering::SeqCst);
    }
    let sent = phone.write(Some(&thread), "zrób raz", "").unwrap();
    until("the agent has it", || computer.prompts().len() == 2);
    computer.restart();
    knobs.hold_send_answers.store(false, Ordering::SeqCst);
    knobs.deaf_to_polls.store(false, Ordering::SeqCst);
    phone.assert_taken(&sent);
    let texts = ["pierwsza", "Odpowiedź: pierwsza", "zrób raz"];
    phone.waits_for_reason(&thread, &texts, &LinkFailure::Doubtful);
    assert_eq!(computer.prompts(), ["pierwsza", "zrób raz"]);
}

/// The session is given up while a message may be on its way: that one stays, with the doubt; what
/// waited behind it goes back, or stays with a reason of its own.
#[test]
fn only_the_message_on_its_way_is_in_doubt_when_its_session_ends() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, 1000);
    let thread = with_an_answer(&phone);
    let knobs = &computer.knobs;
    knobs.hold_send_answers.store(true, Ordering::SeqCst);
    knobs.deaf_to_polls.store(true, Ordering::SeqCst);
    let sent = phone.write(Some(&thread), "w drodze", "").unwrap();
    until("the agent has it", || computer.prompts().len() == 2);
    let waiting = phone.write(Some(&thread), "w kolejce", "queue").unwrap();
    phone
        .runtime()
        .session_send_with_mode(
            sent.session_id.as_ref().unwrap(),
            "z terminala".to_owned(),
            "queue",
        )
        .unwrap();
    phone.assert_taken(&sent);
    phone.assert_given_back(&waiting, &LinkFailure::connection_lost());
    until("the thread says both reasons", || {
        phone.thread(&thread).len() == 6
    });
    let texts = phone.thread(&thread);
    assert_eq!(texts[2..4], ["w drodze", "z terminala"]);
    for (text, why) in [
        (&texts[4], LinkFailure::Doubtful),
        (&texts[5], LinkFailure::connection_lost()),
    ] {
        let is_told = |why: &String| text.ends_with(&format!(": {why}"));
        assert!(in_every_language(&why).iter().any(is_told), "{text}");
    }
}

/// The agent there ended while the phone was away: the next message starts it again.
#[test]
fn a_message_for_an_agent_that_ended_meanwhile_arrives() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let thread = with_an_answer(&phone);
    computer.set_away(true);
    computer.knobs.agent_exits.store(true, Ordering::SeqCst);
    // (Its asking has failed some times: it waits before the next, and sends into the old stream.)
    thread::sleep(Duration::from_millis(4000));
    computer.set_away(false);
    let sent = phone.write(Some(&thread), "druga", "").unwrap();
    phone.assert_taken(&sent);
    phone.wait_for_thread(
        &thread,
        &[
            "pierwsza",
            "Odpowiedź: pierwsza",
            "druga",
            "Odpowiedź: druga",
        ],
    );
    assert_eq!(computer.prompts(), ["pierwsza", "druga"]);
}

/// From the command line no window waits: the thread keeps the message, and says why.
#[test]
fn a_message_without_a_window_has_the_reason_under_it() {
    let begin = |computer: &Computer, limit: u64| {
        let phone = Phone::paired_with(computer, limit);
        let first = phone.write(None, "pierwsza", "").unwrap();
        phone.assert_taken(&first);
        let (thread, session) = (first.thread_id.unwrap(), first.session_id.unwrap());
        phone.wait_for_thread(&thread, &["pierwsza", "Odpowiedź: pierwsza"]);
        (phone, thread, session)
    };
    let texts = ["pierwsza", "Odpowiedź: pierwsza", "z terminala"];

    // Its session is stopped before it left.
    let computer = Computer::start();
    let (phone, thread, session) = begin(&computer, PATIENCE.as_millis() as u64);
    computer.set_away(true);
    phone.send(&session, "z terminala");
    block_on(acp_session_stop(handle(&phone), session)).unwrap();
    phone.waits_for_reason(&thread, &texts, &LinkFailure::Stopped);

    // Its turn is stopped, and the computer does not come back.
    let computer = Computer::start();
    let (phone, thread, session) = begin(&computer, 700);
    computer.set_away(true);
    phone.send(&session, "z terminala");
    phone.runtime().session_cancel(&session).unwrap();
    phone.waits_for_reason(&thread, &texts, &UNREACHED);
}

/// Two that waited in the line are followed by the one reason they share.
#[test]
fn waiting_messages_without_a_window_share_the_reason() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let thread = with_an_answer(&phone);
    let working = phone.write(Some(&thread), "czekaj", "").unwrap();
    phone.assert_taken(&working);
    let session = working.session_id.unwrap();
    phone.waits_for_words(&session, "Zaczynam…");
    for text in ["raz", "dwa — żółć"] {
        let text = text.to_owned();
        phone
            .runtime()
            .session_send_with_mode(&session, text, "queue")
            .unwrap();
    }
    phone.runtime().session_cancel(&session).unwrap();
    until("the agent was told to stop", || {
        computer.heard("session/cancel").len() == 1
    });
    computer.restart();
    until("the session is over", || phone.poll(&session).is_none());
    let texts = [
        "pierwsza",
        "Odpowiedź: pierwsza",
        "czekaj",
        "Zaczynam…",
        "raz",
        "dwa — żółć",
    ];
    phone.waits_for_reason(&thread, &texts, &ended());
}

/// Written while the turn before is still being stopped, and stopped itself: it was in no stream yet.
#[test]
fn a_message_without_a_window_stopped_before_it_was_written_has_the_reason() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let thread = with_an_answer(&phone);
    let working = phone.write(Some(&thread), "czekaj", "").unwrap();
    phone.assert_taken(&working);
    let session = working.session_id.unwrap();
    phone.waits_for_words(&session, "Zaczynam…");
    computer.knobs.deaf_to_polls.store(true, Ordering::SeqCst);
    // (The phone asks once more, and is deaf from then on.)
    thread::sleep(Duration::from_millis(200));
    phone
        .runtime()
        .session_send_with_mode(&session, "z terminala".to_owned(), "steer")
        .unwrap();
    phone.runtime().session_cancel(&session).unwrap();
    let texts = [
        "pierwsza",
        "Odpowiedź: pierwsza",
        "czekaj",
        "Zaczynam…",
        "z terminala",
    ];
    phone.waits_for_reason(&thread, &texts, &LinkFailure::Stopped);
    assert!(!computer.prompts().contains(&"z terminala".to_owned()));
}

/// The line is let go from the command line (or a phone), and fails again: each reason is told.
#[test]
fn a_line_let_go_that_fails_again_says_so() {
    let computer = Computer::start();
    let phone = Phone::paired_with(&computer, PATIENCE.as_millis() as u64);
    let thread = with_an_answer(&phone);
    computer.set_away(true);
    let failing = phone.write(Some(&thread), "zawiedź", "").unwrap();
    for text in ["zawiedź znowu", "zawiedź i pokaż klucz", "żółw"] {
        phone.write(Some(&thread), text, "queue").unwrap();
    }
    computer.set_away(false);
    phone.assert_taken(&failing);
    // Nothing waits for its follower to be gone, nor for it to be there.
    let path = json!({ "path": format!("AI/thread--{thread}.md") });
    for left in [2, 1, 0] {
        until("the turn has failed", || {
            let poll = phone.poll(failing.session_id.as_ref().unwrap()).unwrap();
            poll.status == "error" && poll.queued_prompts.len() == left + 1
        });
        crate::remote_threads::host_chat_resume(&handle(&phone), &path).unwrap();
    }
    until("the last is answered", || {
        phone.thread(&thread).last().unwrap() == "Odpowiedź: żółw"
    });
    let texts = phone.thread(&thread);
    assert!(texts.iter().all(|text| !text.contains(TOKEN)), "{texts:?}");
    let without_reasons: Vec<_> = texts
        .iter()
        .filter(|text| !text.contains(": Limit"))
        .collect();
    assert_eq!(texts.len() - without_reasons.len(), 2, "{texts:?}");
    let lost = in_every_language(&LinkFailure::AnswerLost);
    assert!(
        lost.iter()
            .any(|lost| texts[texts.len() - 3].ends_with(lost)),
        "{texts:?}"
    );
}

#[test]
fn the_words_of_a_computer_hold_nothing_private() {
    for private in [TOKEN, "http://100.64.0.7:8790", "100.64.0.7", "laptop:8790"] {
        for why in [End::Refused, End::AgentEnded] {
            let failure = LinkFailure::Ended {
                why,
                detail: format!("Zły nagłówek: {private}"),
                code: "bad_request".to_owned(),
            };
            let target = RemoteAgentTarget {
                base_url: if private.starts_with("laptop") {
                    "http://laptop:8790".to_owned()
                } else {
                    "http://100.64.0.7:8790/".to_owned()
                },
                ..target()
            };
            for language in ["en", "pl", "de"] {
                let _isolated = brulion_tr::isolate_thread();
                brulion_tr::set_translator(brulion_tr::catalog_translator(language));
                let text = failure.text(&target);
                assert!(
                    !text.contains(private) && !text.contains("nagłówek"),
                    "{text}"
                );
                assert!(text.contains("Laptop") && text.ends_with('.'), "{text}");
            }
        }
    }
}

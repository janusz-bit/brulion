use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use brulion_ai::{Client, DoneCallback, Pending, Post, Reply, Request, Settings, Transport};
use brulion_app_ai_devices::aiask::{AiAsk, AiAskEvent, AiAskHost, cleaned};
use brulion_app_ai_devices::aireportdraft::{AiReportDraft, BuildInfo, reason_label};
use brulion_host::testing::FakeHttp;
use brulion_host::{Http, HttpResponse};

struct FakeAiAskHost {
    available: RefCell<bool>,
    pending_callbacks: RefCell<VecDeque<(Request, DoneCallback)>>,
    post: Post,
    http: Rc<FakeHttp>,
}

impl FakeAiAskHost {
    fn new(available: bool) -> Self {
        Self {
            available: RefCell::new(available),
            pending_callbacks: RefCell::new(VecDeque::new()),
            post: Rc::new(|task| task()),
            http: Rc::new(FakeHttp::new(|_| {
                Ok(HttpResponse {
                    status: 200,
                    headers: Vec::new(),
                    body: Vec::new(),
                })
            })),
        }
    }

    fn answer_next(&self, reply: Reply) -> Option<Request> {
        let (req, done) = self.pending_callbacks.borrow_mut().pop_front()?;
        done(&reply);
        Some(req)
    }
}

impl AiAskHost for FakeAiAskHost {
    fn ai_available(&self) -> bool {
        *self.available.borrow()
    }

    fn send_ai(&self, request: Request, done: DoneCallback) -> Pending {
        self.pending_callbacks
            .borrow_mut()
            .push_back((request, done));
        // Create a real Pending token via brulion_ai::Client over a dummy request so `.stop()` works.
        let client = Client::new(
            Transport::Plain(Rc::clone(&self.http) as Rc<dyn Http>),
            Rc::clone(&self.post),
        );
        let settings = Settings {
            provider: "openai".to_owned(),
            api_key: "test".to_owned(),
            model: "gpt-5".to_owned(),
            ..Settings::default()
        };
        client.send(&settings, &Request::default(), Box::new(|_| {}), None)
    }
}

#[test]
fn cleaned_strips_single_outer_code_fence() {
    assert_eq!(cleaned("  Zażółć gęślą jaźń  "), "Zażółć gęślą jaźń");
    assert_eq!(
        cleaned("```markdown\n# Nagłówek\nTreść\n```"),
        "# Nagłówek\nTreść"
    );
    assert_eq!(cleaned("```\nplain\n```"), "plain");
    // Not a single fenced block when closing fence is missing.
    assert_eq!(cleaned("```rust\nlet x = 1;"), "```rust\nlet x = 1;");
    // Single-line triple backticks kept intact.
    assert_eq!(cleaned("```foo```"), "```foo```");
}

#[test]
fn ai_ask_answers_once_and_guards_stale_requests() {
    let host = Rc::new(FakeAiAskHost::new(false));
    let mut ask = AiAsk::new(Some(Rc::clone(&host) as Rc<dyn AiAskHost>));
    assert!(!ask.available());
    assert!(!ask.ask("sys", "pytanie"));

    *host.available.borrow_mut() = true;
    ask.on_ai_settings_changed();
    assert!(ask.available());
    assert!(!ask.ask("sys", "   "));

    assert!(ask.ask("System prompt", "Przetłumacz ąęć"));
    assert!(ask.busy());

    let reply = Reply {
        ok: true,
        text: "```text\nOdpowiedź z łąki\n```".to_owned(),
        ..Reply::default()
    };
    let req = host.answer_next(reply).expect("sent request");
    assert_eq!(req.system, "System prompt");
    assert_eq!(req.messages.len(), 1);
    assert_eq!(req.messages[0].content, "Przetłumacz ąęć");
    assert!(!ask.busy());

    let events = ask.take_events();
    assert!(events.contains(&AiAskEvent::Answered {
        ok: true,
        text: "Odpowiedź z łąki".to_owned(),
    }));

    // Empty reply after cleaning produces localized error.
    assert!(ask.ask("s", "q"));
    let empty_reply = Reply {
        ok: true,
        text: "   ".to_owned(),
        ..Reply::default()
    };
    host.answer_next(empty_reply);
    assert!(ask.take_events().contains(&AiAskEvent::Answered {
        ok: false,
        text: "The AI gave no text: try again.".to_owned(),
    }));

    // Stopped request ignores late callback.
    assert!(ask.ask("s", "q1"));
    ask.stop();
    assert!(!ask.busy());
    let _ = ask.take_events();
    let late = Reply {
        ok: true,
        text: "late".to_owned(),
        ..Reply::default()
    };
    host.answer_next(late);
    assert!(ask.take_events().is_empty());
}

#[test]
fn report_draft_updates_github_and_email_links() {
    let mut draft = AiReportDraft::new(BuildInfo {
        version: "0.36.8".to_owned(),
        play_store: true,
        device: "Linux x86_64".to_owned(),
        report_email: String::new(),
    });
    assert!(!draft.by_email());
    assert!(draft.destination().starts_with("github.com/"));
    assert_eq!(draft.version(), "0.36.8 (Google Play)");
    assert_eq!(draft.reasons().len(), 6);
    assert_eq!(reason_label("offensive"), "Offensive or hateful");
    assert_eq!(reason_label("misleading"), "False or misleading");
    assert_eq!(reason_label("unknown"), "");

    draft.set_reason("misleading");
    assert!(draft.take_changed());
    assert_eq!(draft.reason(), "misleading");
    draft.set_reason("bogus");
    assert_eq!(draft.reason(), "");
    draft.set_reason("offensive");
    draft.set_response("Błędna odpowiedź żółwia");
    draft.set_question("Tajne pytanie");
    draft.set_comment("Komentarz");
    draft.set_where("chat");
    draft.set_model("LFM3 1.7B");
    assert!(!draft.body().contains("Tajne pytanie"));

    draft.set_include_question(true);
    assert!(draft.body().contains("Tajne pytanie"));
    assert!(draft.body().contains("Błędna odpowiedź żółwia"));
    assert!(
        draft
            .url()
            .to_display_string()
            .starts_with("https://github.com/")
    );

    // Email destination when configured.
    let mut email_draft = AiReportDraft::new(BuildInfo {
        version: "0.36.8".to_owned(),
        play_store: false,
        device: "Android 15".to_owned(),
        report_email: "  reports@brulion.example  ".to_owned(),
    });
    assert!(email_draft.by_email());
    assert_eq!(email_draft.destination(), "reports@brulion.example");
    assert_eq!(email_draft.version(), "0.36.8");
    email_draft.set_response("Treść");
    assert!(
        email_draft
            .url()
            .to_display_string()
            .starts_with("mailto:reports@brulion.example")
    );
}

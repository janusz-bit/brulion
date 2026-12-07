//! Port of the 5 `WritingSession` tests from `tests/app/shell/tst_writingsession.cpp` plus
//! partial streaming, model metadata, and Polish UTF-8 byte-offset coverage.

use brulion_ai::{Partial, Reply, Request, Settings};
use brulion_app_workspace_ops::writingsession::{
    BlocksTarget, InlineTarget, RgbaColor, SourceTarget, WritingEvent, WritingHost, WritingSession,
};

struct FakeWritingHost {
    open: bool,
    settings: Settings,
    next_id: u64,
    sent: Vec<(u64, Request)>,
    stopped: Vec<u64>,
}

impl FakeWritingHost {
    fn openai(model: &str) -> Self {
        Self {
            open: true,
            settings: Settings {
                provider: "openai".to_owned(),
                api_key: String::new(),
                model: model.to_owned(),
                base_url: "http://127.0.0.1:9999/v1".to_owned(),
                browser: false,
            },
            next_id: 1,
            sent: Vec::new(),
            stopped: Vec::new(),
        }
    }

    fn last_id(&self) -> u64 {
        self.sent.last().expect("request sent").0
    }

    fn last_user_text(&self) -> &str {
        self.sent
            .last()
            .and_then(|(_, r)| r.messages.last())
            .map_or("", |m| m.content.as_str())
    }
}

impl WritingHost for FakeWritingHost {
    fn is_open(&self) -> bool {
        self.open
    }

    fn ai_settings(&self) -> Settings {
        self.settings.clone()
    }

    fn send_ai(&mut self, request: Request) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.sent.push((id, request));
        id
    }

    fn stop_ai(&mut self, transport_id: u64) {
        self.stopped.push(transport_id);
    }
}

fn ok_reply(text: &str) -> Reply {
    Reply {
        ok: true,
        text: text.to_owned(),
        ..Reply::default()
    }
}

#[test]
fn a_rewrite_of_part_of_a_block() {
    let mut host = FakeWritingHost::openai("fake");
    let mut session = WritingSession::new();
    let text = "Ala ma bardzo dużego kota i psa.";
    let from = text.find("bardzo dużego kota").unwrap();
    let to = from + "bardzo dużego kota".len();

    assert!(session.start_inline(
        Some(&mut host),
        "rewrite",
        "clearer",
        InlineTarget {
            row: 0,
            edit_text: text,
            from,
            to,
            page: "Dom",
        },
    ));
    assert_eq!(session.state(), "waiting");
    assert_eq!(session.target(), "inline");
    assert_eq!(session.instruction(), session.preset_label("clearer"));
    assert_eq!(host.sent.len(), 1);
    let asked = host.last_user_text();
    assert!(
        asked.contains("<text>\nbardzo dużego kota\n</text>"),
        "{asked}"
    );
    assert!(asked.contains("<before>\nAla ma\n</before>"), "{asked}");
    assert!(asked.contains("give back one line"), "{asked}");

    let id = host.last_id();
    let _ = session.take_events();
    session.on_reply(id, &ok_reply("```markdown\nżółtego kota\n```"));
    assert_eq!(session.state(), "done");
    assert!(session.take_events().contains(&WritingEvent::ResultChanged));
    assert_eq!(session.result(), "żółtego kota");
    assert!(session.can_accept());

    // Word-by-word diff HTML with colors.
    let changes = session.changes_html(
        RgbaColor::rgb(0xaa, 0x00, 0x00),
        RgbaColor::rgb(0x00, 0xaa, 0x00),
    );
    assert!(
        changes.contains("line-through") && changes.contains("background-color:rgba(0,170,0"),
        "{changes}"
    );

    // Byte offsets and applied result.
    assert_eq!(session.change_from(), from);
    assert_eq!(session.change_to(), to);
    assert_eq!(session.change_text(), "żółtego kota");
    let applied = format!(
        "{}{}{}",
        &text[..session.change_from()],
        session.change_text(),
        &text[session.change_to()..]
    );
    assert_eq!(applied, "Ala ma żółtego kota i psa.");
}

#[test]
fn a_rewrite_waits_for_its_preset() {
    let mut host = FakeWritingHost::openai("fake");
    let mut session = WritingSession::new();
    let text = "Ala ma kota.";
    assert!(session.start_inline(
        Some(&mut host),
        "rewrite",
        "",
        InlineTarget {
            row: 0,
            edit_text: text,
            from: 4,
            to: 4,
            page: "Dom",
        },
    ));
    assert!(session.choosing());
    assert_eq!(session.original(), "Ala ma kota.");
    assert_eq!(session.state(), "");
    assert_eq!(host.sent.len(), 0);

    assert!(session.rewrite_with(Some(&mut host), "", "jako wiersz"));
    assert!(!session.choosing());
    assert_eq!(session.instruction(), "jako wiersz");
    assert_eq!(host.sent.len(), 1);
    assert!(
        host.last_user_text()
            .starts_with("Rewrite the text below: jako wiersz")
    );

    let id1 = host.last_id();
    session.on_reply(id1, &ok_reply("Ala ma kota."));
    assert_eq!(session.state(), "done");
    assert_eq!(session.change_from(), 0);
    assert_eq!(session.change_to(), text.len());

    // Try again: another answer.
    assert!(session.retry(Some(&mut host)));
    assert_eq!(host.sent.len(), 2);
    let id2 = host.last_id();
    session.on_reply(id2, &ok_reply("Ala has a cat."));
    assert_eq!(session.state(), "done");
    assert_eq!(session.result(), "Ala has a cat.");

    session.clear(Some(&mut host));
    assert_eq!(session.target(), "");
    assert_eq!(session.original(), "");
}

#[test]
fn a_summary_of_blocks_and_a_continuation() {
    let mut host = FakeWritingHost::openai("fake");
    let mut session = WritingSession::new();
    let selected = "- Plan\n  - rano góry\n  - wieczorem kolacja";
    assert!(session.start_blocks(
        Some(&mut host),
        "summarize",
        "",
        BlocksTarget {
            markdown: selected,
            first_row: 0,
            last_row: 2,
            page: "Plan",
        },
    ));
    let id1 = host.last_id();
    session.on_reply(id1, &ok_reply("Here is the summary:\n\nKrótko o planie."));
    assert_eq!(session.state(), "done");
    assert_eq!(session.result(), "Krótko o planie.");
    assert_eq!(session.target(), "blocks");
    assert_eq!(session.first_row(), 0);
    assert_eq!(session.row(), 2);

    // Continuation of a block's text at the caret.
    assert!(session.start_inline(
        Some(&mut host),
        "continue",
        "",
        InlineTarget {
            row: 3,
            edit_text: "Inne i",
            from: 6,
            to: 6,
            page: "Plan",
        },
    ));
    assert!(host.last_user_text().starts_with("Continue the text below"));
    let id2 = host.last_id();
    session.on_reply(id2, &ok_reply("jedziemy dalej."));
    assert_eq!(session.state(), "done");
    assert_eq!(session.change_from(), 6);
    assert_eq!(session.change_text(), " jedziemy dalej.");
}

#[test]
fn source_modes_paragraph() {
    let mut host = FakeWritingHost::openai("fake");
    let mut session = WritingSession::new();
    let source = "Pierwszy akapit.\n\nDrugi akapit, który jest długi.\n\nTrzeci.\n";
    let caret = source.find("akapit, który").unwrap() + 3;
    assert!(session.start_source(
        Some(&mut host),
        "rewrite",
        "shorter",
        SourceTarget {
            source,
            from: caret,
            to: caret,
            page: "Tekst",
        },
    ));
    assert!(
        host.last_user_text()
            .contains("<text>\nDrugi akapit, który jest długi.\n</text>")
    );
    let id = host.last_id();
    session.on_reply(id, &ok_reply("Drugi akapit, krócej."));
    assert_eq!(session.state(), "done");

    let expected_from = source.find("Drugi akapit").unwrap();
    let expected_to = expected_from + "Drugi akapit, który jest długi.".len();
    assert_eq!(session.change_from(), expected_from);
    assert_eq!(session.change_to(), expected_to);
    let applied = format!(
        "{}{}{}",
        &source[..session.change_from()],
        session.change_text(),
        &source[session.change_to()..]
    );
    assert_eq!(
        applied,
        "Pierwszy akapit.\n\nDrugi akapit, krócej.\n\nTrzeci.\n"
    );
}

#[test]
fn stop_keeps_what_came_and_failures_say_so() {
    let mut host = FakeWritingHost::openai("fake");
    let mut session = WritingSession::new();
    assert!(session.start_inline(
        Some(&mut host),
        "summarize",
        "",
        InlineTarget {
            row: 0,
            edit_text: "Ala",
            from: 0,
            to: 3,
            page: "Dom",
        },
    ));
    let id1 = host.last_id();
    session.stop(Some(&mut host)); // nothing came: nothing to keep
    assert_eq!(session.state(), "");
    assert!(!session.can_accept());
    assert_eq!(host.stopped, vec![id1]);
    // Late reply for stopped request is ignored.
    session.on_reply(id1, &ok_reply("spóźniona odpowiedź"));
    assert_eq!(session.state(), "");

    // Streaming partial then stop keeps what already arrived.
    assert!(session.start_inline(
        Some(&mut host),
        "summarize",
        "",
        InlineTarget {
            row: 0,
            edit_text: "Ala ma kota",
            from: 0,
            to: "Ala ma kota".len(),
            page: "Dom",
        },
    ));
    let id2 = host.last_id();
    session.on_partial(
        id2,
        &Partial {
            text: "Krótki szkic".to_owned(),
            ..Partial::default()
        },
    );
    assert!(session.partial_timer_active());
    session.fire_partial_timer();
    assert_eq!(session.state(), "writing");
    assert_eq!(session.result(), "Krótki szkic");
    session.stop(Some(&mut host));
    assert_eq!(session.state(), "stopped");
    assert!(session.can_accept());
    assert_eq!(session.result(), "Krótki szkic");

    // Nothing to work on.
    assert!(!session.start_inline(
        Some(&mut host),
        "summarize",
        "",
        InlineTarget {
            row: 0,
            edit_text: "   ",
            from: 0,
            to: 3,
            page: "Dom",
        },
    ));
    assert_eq!(session.state(), "failed");
    assert!(!session.error().is_empty());

    // No model set up.
    host.settings.model.clear();
    assert!(!session.start_inline(
        Some(&mut host),
        "summarize",
        "",
        InlineTarget {
            row: 0,
            edit_text: "Ala",
            from: 0,
            to: 3,
            page: "Dom",
        },
    ));
    assert_eq!(session.state(), "failed");
    assert!(session.error().contains("no model"), "{}", session.error());

    // No notebook / no host.
    let mut alone = WritingSession::new();
    assert!(!alone.start_inline(
        None,
        "summarize",
        "",
        InlineTarget {
            row: 0,
            edit_text: "Ala",
            from: 0,
            to: 3,
            page: "Dom",
        },
    ));
    assert_eq!(alone.state(), "failed");
}

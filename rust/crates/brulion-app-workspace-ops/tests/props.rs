//! Property tests (`proptest`) for `brulion-app-workspace-ops`.

use brulion_ai::{Request, Settings};
use brulion_app_workspace_ops::aireportdraft::{AiReportBuildInfo, AiReportDraft};
use brulion_app_workspace_ops::automation::callback_allowed;
use brulion_app_workspace_ops::cleanupselection::{CleanupFile, CleanupSelection};
use brulion_app_workspace_ops::notebookdictionary::{DictionarySettings, NotebookDictionary};
use brulion_app_workspace_ops::workspacebackups::format_data_size;
use brulion_app_workspace_ops::workspacereminders::WorkspaceReminders;
use brulion_app_workspace_ops::writingsession::{
    InlineTarget, SourceTarget, WritingHost, WritingSession,
};
use brulion_qurl::Url;
use proptest::prelude::*;

struct NoopWritingHost;

impl WritingHost for NoopWritingHost {
    fn is_open(&self) -> bool {
        true
    }

    fn ai_settings(&self) -> Settings {
        Settings {
            provider: "openai".to_owned(),
            api_key: String::new(),
            model: "test-model".to_owned(),
            base_url: "http://127.0.0.1:1/v1".to_owned(),
            browser: false,
        }
    }

    fn send_ai(&mut self, _request: Request) -> u64 {
        1
    }

    fn stop_ai(&mut self, _transport_id: u64) {}
}

#[derive(Default)]
struct MemDictSettings {
    words: Vec<String>,
}

impl DictionarySettings for MemDictSettings {
    fn spelling_words(&self) -> Vec<String> {
        self.words.clone()
    }

    fn set_spelling_words(&mut self, words: &[String]) {
        self.words = words.to_vec();
    }
}

proptest! {
    #[test]
    fn cleanup_selection_invariants(
        specs in prop::collection::vec((any::<bool>(), 0i32..5, 0i32..5), 0..25),
        kind_idx in 0usize..4,
    ) {
        let files: Vec<CleanupFile> = specs
            .iter()
            .enumerate()
            .map(|(i, &(attachment, open_tasks, reminders))| CleanupFile {
                path: format!("item-{i}.{}", if attachment { "png" } else { "md" }),
                attachment,
                open_tasks,
                reminders,
                ..CleanupFile::default()
            })
            .collect();
        let kinds = ["all", "notes", "attachments", "other"];
        let mut sel = CleanupSelection::new();
        sel.set_files(files.clone());
        sel.set_kind(kinds[kind_idx]);

        prop_assert!(sel.shown().len() <= files.len());
        let all = sel.with_all_shown(true);
        sel.set_ticked(all);
        prop_assert_eq!(sel.shown_ticked().len(), sel.shown().len());
        prop_assert!(sel.ticked_with_work() <= sel.ticked().len());

        let none = sel.with_all_shown(false);
        sel.set_ticked(none);
        prop_assert!(sel.shown_ticked().is_empty());
    }

    #[test]
    fn ai_report_draft_reason_always_normalizes(
        reason in ".*",
        response in "[a-zA-Z0-9 ąćęłńóśźżĄĆĘŁŃÓŚŹŻ]{0,120}",
        include_q in any::<bool>(),
    ) {
        let mut draft = AiReportDraft::new(AiReportBuildInfo {
            version: "0.36.8".to_owned(),
            play_store_build: false,
            device: "Linux".to_owned(),
            build_address: "reports@example.com".to_owned(),
        });
        draft.set_reason(&reason);
        prop_assert!(draft.reason().is_empty() || draft.reasons().contains(&draft.reason()));
        draft.set_response(response.clone());
        draft.set_question("Pytanie testowe?");
        draft.set_include_question(include_q);
        prop_assert_eq!(draft.ready(), !draft.reason().is_empty());
        if draft.ready() {
            prop_assert!(draft.url().to_encoded().starts_with("mailto:"));
        }
    }

    #[test]
    fn writing_session_arbitrary_byte_offsets_never_panic(
        text in "[a-zA-Z0-9 ąćęłńóśźż\n🥑]{0,120}",
        from in 0usize..160,
        to in 0usize..160,
    ) {
        let mut host = NoopWritingHost;
        let mut session = WritingSession::new();
        let _ = session.start_inline(
            Some(&mut host),
            "rewrite",
            "clearer",
            InlineTarget {
                row: 0,
                edit_text: &text,
                from,
                to,
                page: "Strona",
            },
        );
        prop_assert!(text.is_char_boundary(session.change_from()));
        prop_assert!(text.is_char_boundary(session.change_to()));
        prop_assert!(session.change_from() <= session.change_to());

        let mut source_session = WritingSession::new();
        let _ = source_session.start_source(
            Some(&mut host),
            "rewrite",
            "shorter",
            SourceTarget {
                source: &text,
                from,
                to,
                page: "Strona",
            },
        );
        prop_assert!(text.is_char_boundary(source_session.change_from()));
        prop_assert!(text.is_char_boundary(source_session.change_to()));
        prop_assert!(source_session.change_from() <= source_session.change_to());
    }

    #[test]
    fn reminders_countdown_text_never_empty_or_unformatted(minutes in -1000i64..1_000_000) {
        let text = WorkspaceReminders::countdown_text(minutes);
        if minutes < 0 {
            prop_assert!(text.is_empty());
        } else {
            prop_assert!(!text.is_empty());
        }
        prop_assert!(!text.contains("%1"));
        prop_assert!(!text.contains("%2"));
        prop_assert!(!text.contains("%n"));
    }

    #[test]
    fn automation_callback_refuses_disallowed_schemes(
        scheme in prop_oneof![
            Just("brulion"),
            Just("web+brulion"),
            Just("file"),
            Just("data"),
            Just("javascript"),
            Just("vbscript"),
            Just("blob"),
            Just("about"),
            Just("content"),
            Just("intent"),
        ],
        path in "[a-zA-Z0-9/_-]{1,40}",
    ) {
        let url = Url::new(&format!("{scheme}://host/{path}"));
        prop_assert!(!callback_allowed(&url));
    }

    #[test]
    fn format_data_size_always_has_known_unit(bytes in any::<i64>()) {
        let s = format_data_size(bytes);
        let units = [" bytes", " kB", " MB", " GB", " TB", " PB", " EB"];
        prop_assert!(units.iter().any(|u| s.ends_with(u)), "unexpected: {s}");
    }

    #[test]
    fn notebook_dictionary_set_words_is_normalized_and_idempotent(
        raw in prop::collection::vec("[a-zA-ZąćęłńóśźżĄĆĘŁŃÓŚŹŻ ]{0,16}", 0..25),
    ) {
        let mut settings = MemDictSettings::default();
        let mut dict = NotebookDictionary::new(None, &settings);
        dict.set_words(None, &mut settings, &raw);
        let first = dict.words().to_vec();
        for w in &first {
            prop_assert!(!w.is_empty());
            prop_assert_eq!(w, w.trim());
        }
        // Idempotent when applied again.
        let _ = dict.take_events();
        dict.set_words(None, &mut settings, &first);
        prop_assert_eq!(dict.words(), first.as_slice());
        prop_assert!(dict.take_events().is_empty());
    }
}

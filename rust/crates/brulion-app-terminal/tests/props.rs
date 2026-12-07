//! Property tests for `brulion-app-terminal`: shell encoding round-trips, split edge invariants,
//! WCAG contrast lifting, chat-block fencing, layout JSON sanitization, scrollback clamping, and
//! shortcut parser safety.

use brulion_app_terminal::testing::FakeTerminalHost;
use brulion_app_terminal::{
    RgbColor, TerminalRegistry, TerminalSession, TerminalView, chat_block, contrast_ratio,
    moved_edge, parse_key_combo, power_shell_encoded, readable_on,
};
use brulion_qt::base64;
use brulion_qtjson::{Object, Value};
use proptest::prelude::*;

proptest! {
    #[test]
    fn power_shell_encoded_roundtrips(script in "\\PC{0,120}") {
        let encoded = power_shell_encoded(&script);
        prop_assert!(encoded.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=')));
        let bytes = base64::decode_lenient(encoded.as_bytes());
        prop_assert_eq!(bytes.len() % 2, 0);
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&p| u16::from_le_bytes(p))
            .collect();
        let decoded = String::from_utf16(&units).expect("valid utf-16");
        prop_assert_eq!(decoded, script);
    }

    #[test]
    fn moved_edge_preserves_sum_and_bounds(
        weights in prop::collection::vec(1u32..100, 1..=6),
        edge in 0usize..8,
        at in -1.0f64..2.0f64,
    ) {
        let total: f64 = weights.iter().map(|&w| f64::from(w)).sum();
        let shares: Vec<f64> = weights.iter().map(|&w| f64::from(w) / total).collect();
        let min = 0.1;
        let out = moved_edge(shares.clone(), edge, at, min);
        prop_assert_eq!(out.len(), shares.len());
        let sum: f64 = out.iter().sum();
        prop_assert!((sum - 1.0).abs() < 1e-9);
        if (1..shares.len()).contains(&edge) {
            let pair = shares[edge - 1] + shares[edge];
            let floor = min.min(pair / 2.0) - 1e-9;
            prop_assert!(out[edge - 1] >= floor);
            prop_assert!(out[edge] >= floor);
            for (i, (&after, &before)) in out.iter().zip(&shares).enumerate() {
                if i != edge - 1 && i != edge {
                    prop_assert!((after - before).abs() < 1e-12);
                }
            }
        }
    }

    #[test]
    fn readable_on_meets_contrast(
        fr in any::<u8>(),
        fg in any::<u8>(),
        fb in any::<u8>(),
        br in any::<u8>(),
        bg in any::<u8>(),
        bb in any::<u8>(),
    ) {
        let fg_c = RgbColor::rgb(fr, fg, fb);
        let bg_c = RgbColor::rgb(br, bg, bb);
        let lifted = readable_on(fg_c, bg_c, 4.5);
        // Every background has at least 4.58:1 contrast against either black or white.
        prop_assert!(contrast_ratio(lifted, bg_c) >= 4.4);
    }

    #[test]
    fn chat_block_fence_never_collides(
        title in "[a-zA-Z0-9ąćęłńóśźż /_-]{0,20}",
        folder in "[a-zA-Z0-9/_-]{0,30}",
        body in "[a-zA-Z0-9ąćęłńóśźż `\n]{0,120}",
    ) {
        let block = chat_block(&title, &folder, &body, "/home/user");
        if block.is_empty() {
            prop_assert!(body.chars().all(char::is_whitespace));
        } else {
            let lines: Vec<&str> = block.lines().collect();
            prop_assert!(lines.len() >= 4);
            let opener = lines[1];
            let closer = *lines.last().unwrap();
            prop_assert!(opener.ends_with("console"));
            let fence = &opener[..opener.len() - "console".len()];
            prop_assert_eq!(fence, closer);
            prop_assert!(fence.len() >= 3);
            prop_assert!(fence.chars().all(|c| c == '`'));
            for inner in &lines[2..lines.len() - 1] {
                prop_assert!(!inner.contains(fence));
            }
        }
    }

    #[test]
    fn layouts_sanitizes_and_respects_limits(
        thread_count in 0usize..15,
        tabs_per_thread in 0usize..5,
        terms_per_tab in 0usize..7,
        max_threads in 1usize..6,
        max_sessions in 1usize..12,
    ) {
        let host = FakeTerminalHost::shared();
        let mut reg = TerminalRegistry::new(host);
        reg.set_limits(max_threads, max_sessions);

        let mut threads_arr = Vec::new();
        for ti in 0..thread_count {
            let mut tabs_arr = Vec::new();
            for gi in 0..tabs_per_thread {
                let mut terms_arr = Vec::new();
                for si in 0..terms_per_tab {
                    let mut t = Object::new();
                    t.insert("folder", format!("/tmp/{ti}/{gi}/{si}"));
                    t.insert("label", "ą".repeat(250));
                    t.insert("command", "echo ok");
                    terms_arr.push(Value::Object(t));
                }
                let mut tab = Object::new();
                tab.insert("split", if gi % 2 == 0 { "right" } else { "down" });
                tab.insert("focus", 99i32);
                tab.insert("terminals", Value::Array(terms_arr));
                tabs_arr.push(Value::Object(tab));
            }
            let mut th = Object::new();
            th.insert("key", format!("T/{ti}.md"));
            th.insert("current", 99i32);
            th.insert("tabs", Value::Array(tabs_arr));
            threads_arr.push(Value::Object(th));
        }
        let mut root = Object::new();
        root.insert("threads", Value::Array(threads_arr));
        reg.set_layouts(&root);

        let out = reg.layouts();
        let saved_threads = out.value("threads").as_array().unwrap();
        prop_assert!(saved_threads.len() <= max_threads);
        let mut total_terms = 0usize;
        for th in saved_threads {
            let tabs = th.get("tabs").as_array().unwrap();
            prop_assert!(!tabs.is_empty());
            for tab in tabs {
                let terms = tab.get("terminals").as_array().unwrap();
                prop_assert!(!terms.is_empty() && terms.len() <= 4);
                for term in terms {
                    let label = term.get("label").to_qstring();
                    prop_assert!(label.encode_utf16().count() <= 200);
                }
                total_terms += terms.len();
            }
        }
        prop_assert!(total_terms <= max_sessions);
    }

    #[test]
    fn scroll_offset_clamped(line_count in 0usize..60, delta in -200isize..200isize) {
        let host = FakeTerminalHost::shared();
        let session = TerminalSession::new_shared(host.clone());
        let mut view = TerminalView::new(host);
        view.set_viewport_size(320.0, 160.0);
        view.set_session(Some(&session));
        let mut out = String::new();
        for i in 0..line_count {
            out.push_str(&format!("l{i}\r\n"));
        }
        session.borrow_mut().feed_output(out.as_bytes());
        view.sync();
        view.set_scroll_offset(delta);
        prop_assert!(view.scroll_offset() <= view.history_size());
    }

    #[test]
    fn parse_key_combo_never_panics(input in "\\PC{0,40}") {
        let _ = parse_key_combo(&input);
    }
}

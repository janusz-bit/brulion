//! Property tests (`proptest`) for `brulion-app-extensions`:
//! `ExtensionConsoleModel`, `ExtensionFormModel`, `AppScripting` (`edit_distance`,
//! `normalize_route`, `same_route`, setting revert), `ExtensionViewModel` Markdown rendering,
//! and `format_value`.

use std::rc::Rc;

use brulion_app_extensions::host::Clock;
use brulion_app_extensions::testing::{FakeClock, FakeScriptingHost};
use brulion_app_extensions::{
    AppScripting, ExtensionConsoleModel, ExtensionFormModel, ScriptingHost, edit_distance,
    format_value, markdown_blocks, markdown_html, markdown_plain, normalize_route, route_views,
    same_route,
};
use brulion_extensions::{Variant, VariantMap, vmap, vtext};
use brulion_markdown::RenderContext;
use proptest::prelude::*;

proptest! {
    #[test]
    fn console_ring_buffer_and_sequence_numbers(
        ops in prop::collection::vec(
            (prop_oneof![Just("input"), Just("result"), Just("print"), Just("error")], "[a-zA-Z0-9 ąćęłńóśźż]{0,40}"),
            0..120
        ),
        clear_at in 0usize..120,
    ) {
        let mut console = ExtensionConsoleModel::new();
        let mut expected_next = 1i64;
        for (idx, (kind, text)) in ops.iter().enumerate() {
            if idx == clear_at {
                console.clear();
                prop_assert_eq!(console.row_count(), 0);
            }
            console.append(*kind, text, "");
            prop_assert_eq!(console.last_number(), expected_next);
            expected_next += 1;
            prop_assert!(console.row_count() <= ExtensionConsoleModel::MAX_LINES);
            if console.row_count() > 0 {
                let first = console.lines().first().unwrap().number;
                let last = console.lines().last().unwrap().number;
                prop_assert_eq!(first, console.first_number());
                prop_assert_eq!(last, console.last_number());
                prop_assert_eq!(last - first + 1, console.row_count() as i64);
            }
        }
        let tail = console.lines_after(-1, 10);
        prop_assert!(tail.len() <= 10.min(console.row_count()));
    }

    #[test]
    fn form_model_clamps_numbers_and_preserves_keys(
        val in -1000.0f64..1000.0f64,
        step in 0.25f64..20.0f64,
        text in "[a-zA-Z0-9 ąćęłńóśźż]{0,40}",
    ) {
        let mut form = ExtensionFormModel::new();
        form.reset(&[
            vmap([
                ("key", vtext("num")),
                ("label", vtext("Number")),
                ("kind", vtext("number")),
                ("value", Variant::Double(10.0)),
                ("step", Variant::Double(step)),
            ]),
            vmap([
                ("key", vtext("txt")),
                ("label", vtext("Text")),
                ("kind", vtext("text")),
                ("value", vtext("init")),
            ]),
        ]);
        prop_assert_eq!(form.first_text_field(), Some(1));
        form.set_number(0, val);
        prop_assert!(form.get(0).unwrap().value >= 0.0);
        let before = form.get(0).unwrap().value;
        form.step(0, 1);
        prop_assert!(form.get(0).unwrap().value >= before);
        form.set_text(1, &text);
        let values = form.values();
        let txt = values.get("txt").map(Variant::to_qstring);
        prop_assert_eq!(txt.as_deref(), Some(text.as_str()));
        prop_assert!(values.contains_key("num"));
    }

    #[test]
    fn edit_distance_is_case_insensitive_metric(
        a in "[a-zA-Z]{0,12}",
        b in "[a-zA-Z]{0,12}",
        c in "[a-zA-Z]{0,12}",
    ) {
        prop_assert_eq!(edit_distance(&a, &a), 0);
        prop_assert_eq!(edit_distance(&a, &a.to_uppercase()), 0);
        prop_assert_eq!(edit_distance(&a, &b), edit_distance(&b, &a));
        prop_assert!(edit_distance(&a, &c) <= edit_distance(&a, &b) + edit_distance(&b, &c));
    }

    #[test]
    fn normalize_route_is_idempotent(
        view_idx in 0usize..28,
        extra in "[a-z0-9_-]{0,12}",
    ) {
        let views = route_views();
        let view = views[view_idx % views.len()];
        let mut route = VariantMap::new();
        route.insert("view".into(), vtext(view));
        if matches!(view, "page" | "history" | "drawing" | "canvas") {
            route.insert("path".into(), vtext("Dom.md"));
        }
        if view == "journal" {
            route.insert("date".into(), vtext("2026-11-20"));
        }
        if !extra.is_empty() {
            route.insert("q".into(), vtext(&extra));
        }
        let norm1 = normalize_route(&route);
        let norm2 = normalize_route(&norm1);
        prop_assert!(same_route(&norm1, &norm2));
        prop_assert!(same_route(&norm2, &norm1));
    }

    #[test]
    fn live_setting_revert_restores_previous(
        size in 12i64..=28i64,
        vim in any::<bool>(),
    ) {
        let clock: Rc<dyn Clock> = Rc::new(FakeClock::at(2026, 11, 20, 12, 0));
        let mut scripting = AppScripting::new(clock);
        let mut host = FakeScriptingHost::new();
        let orig_size = host.device_setting("editorFontSize");
        let orig_vim = host.device_setting("vim");
        scripting
            .set_setting(&mut host, "live:Agent", None, "editorFontSize", &Variant::Int(size))
            .unwrap();
        scripting
            .set_setting(&mut host, "live:Agent", None, "vim", &Variant::Bool(vim))
            .unwrap();
        let _ = scripting.revert(&mut host, "Agent");
        prop_assert_eq!(host.device_setting("editorFontSize"), orig_size);
        prop_assert_eq!(host.device_setting("vim"), orig_vim);
        prop_assert!(scripting.changes().is_empty());
    }

    #[test]
    fn markdown_html_escapes_script_tags_and_plain_is_simplified(
        body in "[a-zA-Z0-9 <>&\"'ąćęłńóśźż\n\t*`]{0,120}",
    ) {
        let input = format!("<script>{body}</script>");
        let blocks = markdown_blocks(&input, &RenderContext::default());
        let html = markdown_html(&blocks);
        prop_assert!(!html.contains("<script>"));
        let plain = markdown_plain(&blocks);
        prop_assert_eq!(plain.trim(), plain.as_str());
        prop_assert!(!plain.contains("  "));
    }

    #[test]
    fn format_value_handles_scalars_and_nested_containers(
        s in "[a-zA-Z0-9 ąćęłńóśźż]{0,24}",
        n in -1_000_000i64..1_000_000i64,
        b in any::<bool>(),
    ) {
        prop_assert_eq!(format_value(&Variant::Null, 0), "nil");
        prop_assert_eq!(format_value(&Variant::Int(n), 0), n.to_string());
        let expected_bool = if b { "true" } else { "false" };
        prop_assert_eq!(format_value(&Variant::Bool(b), 0), expected_bool);
        prop_assert_eq!(format_value(&vtext(&s), 0), s.as_str());
        let nested = vmap([("k", Variant::List(vec![vtext(&s), Variant::Int(n)]))]);
        let formatted = format_value(&nested, 0);
        let braced = formatted.starts_with('{') && formatted.ends_with('}');
        prop_assert!(braced);
    }
}

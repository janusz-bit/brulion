use brulion_app_ui::dates::normalize_time;
use brulion_app_ui::diff::{
    DEFAULT_MAX_COST, DiffHelper, DiffKind, HunkChoice, diff_sequences, resolve_hunks,
};
use brulion_app_ui::js;
use brulion_app_ui::memory::{MemoryPolicy, Presence};
use brulion_app_ui::palette::{
    Rgb, accent_bg_alpha, contrast, derive_accent, new_look_surface, over, parse_color, surface,
    surface_names, text_surfaces, to_hex,
};
use brulion_app_ui::text::{fuzzy_match, mark_matches_html};
use proptest::prelude::*;

proptest! {
    #[test]
    fn parse_color_hex_round_trip(r in any::<u8>(), g in any::<u8>(), b in any::<u8>()) {
        let c = Rgb::new(r, g, b);
        let hex = to_hex(c);
        prop_assert_eq!(parse_color(&hex), Some(c));
        prop_assert_eq!(parse_color(&hex.to_uppercase()), Some(c));
    }

    #[test]
    fn derive_accent_always_meets_wcag(
        r in any::<u8>(),
        g in any::<u8>(),
        b in any::<u8>(),
        dark in any::<bool>(),
        surface_idx in 0usize..5,
    ) {
        let mut names: Vec<&str> = surface_names(dark).to_vec();
        names.push(new_look_surface(dark));
        let s = surface(names[surface_idx % names.len()], dark);
        let a = derive_accent(Rgb::new(r, g, b), dark, &s);
        prop_assert!(contrast(a.on_accent, a.accent_solid) >= 4.5);
        for bg in text_surfaces(&s) {
            prop_assert!(contrast(a.accent, bg) >= 3.0);
            prop_assert!(contrast(a.accent_text, bg) >= 4.5);
            let tint = over(a.accent, accent_bg_alpha(dark), bg);
            prop_assert!(contrast(a.accent_text, tint) >= 4.5);
        }
    }

    #[test]
    fn diff_sequences_always_transforms(
        a in prop::collection::vec(0i32..8, 0..32),
        b in prop::collection::vec(0i32..8, 0..32),
    ) {
        let ops = diff_sequences(&a, &b, DEFAULT_MAX_COST);
        let mut out = Vec::new();
        let mut ai = 0;
        let mut bi = 0;
        let mut saw_insert_in_region = false;
        for op in ops {
            match op.kind {
                DiffKind::Equal => {
                    prop_assert_eq!(op.old_index, Some(ai));
                    prop_assert_eq!(op.new_index, Some(bi));
                    prop_assert_eq!(a[ai], b[bi]);
                    out.push(a[ai]);
                    ai += 1;
                    bi += 1;
                    saw_insert_in_region = false;
                }
                DiffKind::Delete => {
                    prop_assert!(!saw_insert_in_region);
                    prop_assert_eq!(op.old_index, Some(ai));
                    ai += 1;
                }
                DiffKind::Insert => {
                    prop_assert_eq!(op.new_index, Some(bi));
                    out.push(b[bi]);
                    bi += 1;
                    saw_insert_in_region = true;
                }
            }
        }
        prop_assert_eq!(ai, a.len());
        prop_assert_eq!(bi, b.len());
        prop_assert_eq!(out, b);
    }

    #[test]
    fn conflict_hunks_ours_round_trip(
        ours_lines in prop::collection::vec("[a-zA-Z0-9 ąćęłńóśźż]{0,16}", 0..12),
        theirs_lines in prop::collection::vec("[a-zA-Z0-9 ąćęłńóśźż]{0,16}", 0..12),
    ) {
        let ours: String = ours_lines.iter().map(|l| format!("{l}\n")).collect();
        let theirs: String = theirs_lines.iter().map(|l| format!("{l}\n")).collect();
        let h = DiffHelper::new();
        let hunks = h.conflict_hunks(&ours, &theirs);
        prop_assert_eq!(resolve_hunks(&hunks, &[]), ours);
        let count = h.conflict_indexes(&hunks).len();
        let all_theirs = vec![HunkChoice::theirs(); count];
        prop_assert_eq!(resolve_hunks(&hunks, &all_theirs), theirs);
    }

    #[test]
    fn fuzzy_match_and_mark_matches_preserve_boundaries(
        query in "\\PC{0,12}",
        text in "\\PC{0,40}",
    ) {
        let m = fuzzy_match(&query, &text);
        let mut prev: Option<usize> = None;
        for &pos in &m.positions {
            prop_assert!(pos < text.len());
            prop_assert!(text.is_char_boundary(pos));
            if let Some(p) = prev {
                prop_assert!(pos > p);
            }
            prev = Some(pos);
        }
        let html = mark_matches_html(&text, &m.positions, "#ff7a66");
        prop_assert_eq!(html.matches("<b>").count(), html.matches("</b>").count());
    }

    #[test]
    fn normalize_time_output_is_always_valid_or_empty(input in "\\PC{0,16}") {
        let out = normalize_time(&input);
        if !out.is_empty() {
            prop_assert_eq!(out.len(), 5);
            prop_assert_eq!(&out[2..3], ":");
            let h: u32 = out[0..2].parse().unwrap();
            let m: u32 = out[3..5].parse().unwrap();
            prop_assert!(h < 24 && m < 60);
        }
    }

    #[test]
    fn js_uri_component_round_trip(s in "\\PC{0,40}") {
        let encoded = js::encode_uri_component(&s);
        prop_assert_eq!(js::decode_uri_component(&encoded), s);
    }

    #[test]
    fn js_string_slicing_never_panics(
        s in "\\PC{0,32}",
        start in -40isize..40,
        end in -40isize..40,
        fill in "\\PC{0,6}",
    ) {
        let _ = js::slice(&s, start, end);
        let _ = js::substring(&s, start, end);
        let _ = js::trim(&s);
        let _ = js::pad_start(&s, end, &fill);
        let _ = js::pad_end(&s, end, &fill);
    }

    #[test]
    fn memory_policy_invariants(
        ops in prop::collection::vec((0u8..8, any::<bool>(), 0u64..200), 1..40),
    ) {
        let mut policy = MemoryPolicy::default();
        policy.set_has_host(true);
        let mut now = 0u64;
        for (op, flag, dt) in ops {
            now = now.saturating_add(dt);
            match op {
                0 => policy.set_saves_memory(flag, now),
                1 => policy.evaluate_presence(if flag { Presence::InFront } else { Presence::Shown }, now),
                2 => policy.evaluate_presence(Presence::Away, now),
                3 => policy.used(now),
                4 => policy.set_away(flag, !flag, now),
                5 => policy.low_on_memory(now),
                6 => policy.check_system_memory(flag, now),
                _ => policy.advance(now),
            }
            prop_assert_eq!(policy.build_ahead(), policy.in_use() || policy.keeps_everything());
            if policy.keeps_everything() {
                prop_assert_eq!(policy.kept_views(), -1);
                prop_assert_eq!(policy.hidden_view_ms(), 0);
            }
        }
    }
}

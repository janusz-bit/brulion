//! Property tests for `brulion-app-extensionviews` invariants.

use brulion_app_extensionviews::charts::{
    heat_columns, heat_header_named, month_grid, table_column_widths,
};
use brulion_app_extensionviews::look::ExtensionPageLook;
use brulion_app_extensionviews::markdown::{rendered_links, view_markdown_links};
use brulion_app_extensionviews::parts::{
    KeyModifiers, Keystroke, PART_LINE, PART_SUBMIT, part_named, progress_share, shortcut_name,
    timer_share,
};
use brulion_app_extensionviews::pictures::{picture_grid_layout, spinner_phase_ms};
use brulion_app_extensionviews::{Color, Rect};
use brulion_extensions::viewtree::{Day, DayState, Month};
use brulion_markdown::rendered_text_from_html;
use proptest::prelude::*;

proptest! {
    #[test]
    fn part_named_never_panics_and_round_trips_controls(index in 0i32..10_000) {
        let control_name = format!("control{index}");
        let submit_name = format!("submit{index}");
        prop_assert_eq!(part_named(&control_name), index);
        prop_assert_eq!(part_named(&submit_name), index + PART_SUBMIT);
    }

    #[test]
    fn part_named_arbitrary_strings_are_valid(s in "\\PC{0,32}") {
        let p = part_named(&s);
        prop_assert!(p == PART_LINE || p >= 0);
    }

    #[test]
    fn color_source_over_keeps_channels_in_unit_range(
        r1 in 0.0f32..=1.0, g1 in 0.0f32..=1.0, b1 in 0.0f32..=1.0, a1 in 0.0f32..=1.0,
        r2 in 0.0f32..=1.0, g2 in 0.0f32..=1.0, b2 in 0.0f32..=1.0, a2 in 0.0f32..=1.0,
    ) {
        let top = Color::new(r1, g1, b1, a1);
        let below = Color::new(r2, g2, b2, a2);
        let out = top.over(below);
        prop_assert!(out.r.is_finite() && (0.0..=1.0001).contains(&out.r));
        prop_assert!(out.g.is_finite() && (0.0..=1.0001).contains(&out.g));
        prop_assert!(out.b.is_finite() && (0.0..=1.0001).contains(&out.b));
        prop_assert!(out.a.is_finite() && (0.0..=1.0001).contains(&out.a));
    }

    #[test]
    fn color_hex_round_trips_rgb(hex in 0u32..=0x00ff_ffff) {
        let c = Color::rgb(hex);
        let s = c.to_hex();
        prop_assert_eq!(s.len(), 7);
        let parsed = Color::parse_css(&s, Color::transparent());
        prop_assert_eq!(parsed.to_hex(), s);
    }

    #[test]
    fn heat_columns_and_headers_stay_bounded(
        width in 0.0f32..2000.0,
        cols in 1usize..=104,
        notes in any::<bool>(),
        touch in any::<bool>(),
    ) {
        let h = heat_columns(width, cols, notes, touch);
        prop_assert!((0.0..=168.0).contains(&h.label));
        prop_assert!((0.0..=88.0).contains(&h.note));
        if !notes {
            prop_assert_eq!(h.note, 0.0);
        }
        let max_step = if touch { 29.0 } else { 25.0 };
        prop_assert!((5.0..=max_step).contains(&h.step));

        let named = heat_header_named(cols, h.step);
        prop_assert_eq!(named.len(), cols);
        prop_assert!(named[cols - 1]); // last column is always named
    }

    #[test]
    fn table_widths_are_non_negative_and_column_1_is_widest(
        width in 0.0f32..2000.0,
        cols in 2usize..=8,
    ) {
        let widths = table_column_widths(width, cols);
        prop_assert_eq!(widths.len(), cols);
        for &w in &widths {
            prop_assert!(w >= 0.0 && w.is_finite());
        }
        prop_assert!(widths[1] >= widths[0]);
    }

    #[test]
    fn picture_grid_layout_stays_bounded(
        width in 40.0f32..2000.0,
        count in 1usize..=8,
        touch in any::<bool>(),
    ) {
        let grid = picture_grid_layout(width, count, touch);
        let cap = if touch { 2 } else { 4 };
        prop_assert!((1..=cap).contains(&grid.per_line));
        prop_assert!(grid.height <= 360.0);
        prop_assert!(grid.width.is_finite() && grid.height.is_finite());
    }

    #[test]
    fn month_grid_preserves_every_day(
        year in 1970i32..=2100,
        month_num in 1u8..=12,
        week_start in -3i32..=10,
    ) {
        let month_str = format!("{year:04}-{month_num:02}");
        let mut days = Vec::new();
        for d in 1..=28 {
            days.push(Day {
                date: format!("{month_str}-{d:02}"),
                day: d,
                state: DayState::Rest,
                action: None,
                menu: Vec::new(),
            });
        }
        let m = Month {
            month: month_str,
            label: String::new(),
            days,
        };
        let look = ExtensionPageLook {
            week_start,
            ..ExtensionPageLook::default()
        };
        let grid = month_grid(&m, &look);
        prop_assert!(grid.offset < 7);
        let seen: Vec<usize> = grid
            .weeks
            .iter()
            .flat_map(|w| w.iter().copied().flatten())
            .collect();
        let expected: Vec<usize> = (0..28).collect();
        prop_assert_eq!(seen, expected);
    }

    #[test]
    fn alt_or_platform_modifiers_never_yield_shortcuts(
        key in "[a-z0-9]{1,8}",
        alt in any::<bool>(),
        platform in any::<bool>(),
    ) {
        prop_assume!(alt || platform);
        let k = Keystroke::with_modifiers(
            key,
            KeyModifiers {
                alt,
                platform,
                ..KeyModifiers::default()
            },
        );
        prop_assert_eq!(shortcut_name(&k), None);
    }

    #[test]
    fn progress_and_timer_shares_stay_in_unit_interval(
        value in -1000.0f64..1000.0,
        max in -100.0f64..1000.0,
        rem in -10i32..1000,
        total in -10i32..1000,
    ) {
        let ps = progress_share(value, max);
        prop_assert!((0.0..=1.0).contains(&ps));
        let ts = timer_share(rem, total);
        prop_assert!((0.0..=1.0).contains(&ts));
    }

    #[test]
    fn spinner_phase_is_monotonic(a in 0u64..1_000_000, delta in 0u64..1_000_000, calm in any::<bool>()) {
        let b = a.saturating_add(delta);
        prop_assert!(spinner_phase_ms(a, calm) <= spinner_phase_ms(b, calm));
    }

    #[test]
    fn rect_contains_its_center(
        x in -1000.0f32..1000.0,
        y in -1000.0f32..1000.0,
        w in 0.0f32..1000.0,
        h in 0.0f32..1000.0,
    ) {
        let r = Rect::new(x, y, w, h);
        prop_assert!(r.contains(r.center()));
    }

    #[test]
    fn markdown_links_always_lie_on_utf8_boundaries(label in "[a-zA-Ząćęłńóśźż0-9 ]{1,24}") {
        let html = format!("<a href=\"page:Cel\">{label}</a> <a href=\"task:0\">☐</a>");
        let rt = rendered_text_from_html(&html, &[]);
        for link in rendered_links(&rt) {
            prop_assert!(link.from <= link.to);
            prop_assert!(link.to <= rt.text.len());
            prop_assert!(rt.text.is_char_boundary(link.from));
            prop_assert!(rt.text.is_char_boundary(link.to));
        }
        for link in view_markdown_links(&rt) {
            prop_assert!(!link.href.starts_with("task:"));
        }
    }
}

//! Port of `tests/app/shell/tst_traypopup.cpp` + property tests.

use brulion_app_services::traypopup::{
    Point, Rect, Size, TRAY_POPUP_CLICK_SLOP_PX, TRAY_POPUP_HELD_CLICK_MS,
    TRAY_POPUP_REOPEN_GUARD_MS, TrayEdge, TrayScreen, tray_edge, tray_popup_position,
    tray_popup_position_on_screen, tray_popup_should_reopen,
};
use proptest::prelude::*;

#[test]
fn edge_detection_and_tie_breaking() {
    let work = Rect::new(0, 0, 1920, 1040);

    // Outside the work area (taskbar on each side).
    assert_eq!(tray_edge(Point::new(1850, 1060), work), TrayEdge::Bottom);
    assert_eq!(tray_edge(Point::new(1850, -15), work), TrayEdge::Top);
    assert_eq!(tray_edge(Point::new(-20, 500), work), TrayEdge::Left);
    assert_eq!(tray_edge(Point::new(1940, 500), work), TrayEdge::Right);

    // Inside the work area (unreserved panel / cursor).
    assert_eq!(tray_edge(Point::new(960, 1030), work), TrayEdge::Bottom);
    assert_eq!(tray_edge(Point::new(960, 10), work), TrayEdge::Top);
    assert_eq!(tray_edge(Point::new(10, 500), work), TrayEdge::Left);
    assert_eq!(tray_edge(Point::new(1910, 500), work), TrayEdge::Right);

    // Ties go Bottom -> Right -> Top -> Left.
    let square = Rect::new(0, 0, 100, 100);
    assert_eq!(tray_edge(Point::new(50, 50), square), TrayEdge::Bottom);
    assert_eq!(tray_edge(Point::new(90, 10), square), TrayEdge::Right);
    assert_eq!(tray_edge(Point::new(10, 10), square), TrayEdge::Top);
}

#[test]
fn popup_placement_on_all_four_edges_and_fallbacks() {
    let popup = Size::new(320, 420);
    let margin = 8;
    let work = Rect::new(0, 0, 1920, 1040);

    // Bottom taskbar (Windows): sits above work area bottom, clamped to right margin.
    let bottom_icon = Rect::new(1860, 1048, 24, 24);
    let pos = tray_popup_position(bottom_icon, None, work, popup, margin);
    assert_eq!(pos, Point::new(1920 - margin - 320, 1040 - margin - 420));

    // Top bar (GNOME / macOS): sits below work area top, centred on icon.
    let top_work = Rect::new(0, 32, 1920, 1048);
    let top_icon = Rect::new(1000, 4, 24, 24);
    let pos = tray_popup_position(top_icon, None, top_work, popup, margin);
    assert_eq!(pos, Point::new(1012 - 160, 32 + margin));

    // Left vertical taskbar.
    let left_work = Rect::new(48, 0, 1872, 1080);
    let left_icon = Rect::new(12, 500, 24, 24);
    let pos = tray_popup_position(left_icon, None, left_work, popup, margin);
    assert_eq!(pos, Point::new(48 + margin, 512 - 210));

    // Right vertical taskbar.
    let right_work = Rect::new(0, 0, 1872, 1080);
    let right_icon = Rect::new(1884, 500, 24, 24);
    let pos = tray_popup_position(right_icon, None, right_work, popup, margin);
    assert_eq!(pos, Point::new(1872 - margin - 320, 512 - 210));

    // Cursor fallback when icon rect is empty (Wayland/X11).
    let pos = tray_popup_position(
        Rect::default(),
        Some(Point::new(1800, 1035)),
        work,
        popup,
        margin,
    );
    assert_eq!(pos, Point::new(1920 - margin - 320, 1035 - margin - 420));

    // Neither icon nor cursor -> bottom-right corner of work area.
    let pos = tray_popup_position(Rect::default(), None, work, popup, margin);
    assert_eq!(pos, Point::new(1920 - margin - 320, 1040 - margin - 420));

    // Popup larger than work area -> starts at top-left of work area.
    let tiny = Rect::new(10, 20, 200, 200);
    let pos = tray_popup_position(Rect::default(), None, tiny, popup, margin);
    assert_eq!(pos, Point::new(10, 20));
}

#[test]
fn multi_monitor_screen_selection_and_headless_fallback() {
    let popup = Size::new(300, 400);
    let margin = 8;
    let primary = TrayScreen {
        geometry: Rect::new(0, 0, 1920, 1080),
        available: Rect::new(0, 0, 1920, 1040),
    };
    let secondary = TrayScreen {
        geometry: Rect::new(1920, 0, 1920, 1080),
        available: Rect::new(1920, 0, 1920, 1040),
    };
    let screens = [primary, secondary];

    // Anchor on secondary monitor stays on secondary monitor.
    let icon = Rect::new(3700, 1048, 24, 24);
    let pos = tray_popup_position_on_screen(icon, None, &screens, popup, margin);
    assert!(pos.x >= 1920);
    assert_eq!(pos.x, 3840 - margin - 300);

    // No screens (headless) returns anchor directly.
    assert_eq!(
        tray_popup_position_on_screen(icon, None, &[], popup, margin),
        icon.center()
    );
    assert_eq!(
        tray_popup_position_on_screen(
            Rect::default(),
            Some(Point::new(42, 99)),
            &[],
            popup,
            margin
        ),
        Point::new(42, 99)
    );
}

#[test]
fn reopen_guard_handles_fast_clicks_held_clicks_and_distinct_clicks() {
    let icon = Rect::new(1860, 1048, 24, 24);

    // Negative (never hid by deactivation) -> always opens.
    assert!(tray_popup_should_reopen(-1, None, icon, None));

    // Within short guard -> stays closed regardless of cursor.
    assert!(!tray_popup_should_reopen(0, None, Rect::default(), None));
    assert!(!tray_popup_should_reopen(
        TRAY_POPUP_REOPEN_GUARD_MS - 1,
        Some(Point::new(10, 10)),
        icon,
        Some(Point::new(500, 500)),
    ));

    // Past short guard with distinct cursor outside icon -> reopens.
    assert!(tray_popup_should_reopen(
        TRAY_POPUP_REOPEN_GUARD_MS,
        Some(Point::new(10, 10)),
        icon,
        Some(Point::new(500, 500)),
    ));

    // Held click on the tray icon -> suppressed up to TRAY_POPUP_HELD_CLICK_MS.
    assert!(!tray_popup_should_reopen(
        TRAY_POPUP_HELD_CLICK_MS - 1,
        Some(Point::new(1870, 1055)),
        icon,
        Some(Point::new(1870, 1055)),
    ));
    assert!(tray_popup_should_reopen(
        TRAY_POPUP_HELD_CLICK_MS,
        Some(Point::new(1870, 1055)),
        icon,
        Some(Point::new(1870, 1055)),
    ));

    // Held click without icon rect (Wayland) within click slop -> suppressed.
    assert!(!tray_popup_should_reopen(
        1000,
        Some(Point::new(500, 500)),
        Rect::default(),
        Some(Point::new(500 + TRAY_POPUP_CLICK_SLOP_PX, 500)),
    ));
    // Beyond click slop -> reopens.
    assert!(tray_popup_should_reopen(
        1000,
        Some(Point::new(500, 500)),
        Rect::default(),
        Some(Point::new(500 + TRAY_POPUP_CLICK_SLOP_PX + 1, 500)),
    ));
}

proptest! {
    #[test]
    fn prop_popup_stays_inside_work_area_when_it_fits(
        ax in -500i32..2500,
        ay in -500i32..1600,
        aw in 400i32..2000,
        ah in 500i32..1400,
        pw in 50i32..360,
        ph in 50i32..440,
        margin in 0i32..16,
    ) {
        let work = Rect::new(0, 0, aw, ah);
        let pos = tray_popup_position(Rect::default(), Some(Point::new(ax, ay)), work, Size::new(pw, ph), margin);
        prop_assert!(pos.x >= work.left() + margin);
        prop_assert!(pos.y >= work.top() + margin);
        prop_assert!(pos.x + pw <= work.left() + work.width - margin);
        prop_assert!(pos.y + ph <= work.top() + work.height - margin);
    }

    #[test]
    fn prop_reopen_guard_monotonic_in_time(
        t1 in 0i64..5000,
        t2 in 0i64..5000,
        hx in 0i32..100,
        hy in 0i32..100,
        cx in 0i32..100,
        cy in 0i32..100,
    ) {
        let (early, late) = if t1 <= t2 { (t1, t2) } else { (t2, t1) };
        let icon = Rect::new(20, 20, 24, 24);
        let a = tray_popup_should_reopen(early, Some(Point::new(hx, hy)), icon, Some(Point::new(cx, cy)));
        let b = tray_popup_should_reopen(late, Some(Point::new(hx, hy)), icon, Some(Point::new(cx, cy)));
        // Once reopening is allowed at `early`, it remains allowed at any `late >= early`.
        prop_assert!(!a || b);
    }
}

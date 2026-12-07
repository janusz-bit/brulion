//! Port of `TerminalView` tests from `tests/app/terminal/tst_terminal.cpp`: cursor blink, keys &
//! shortcuts, IME, links, find bar, clear, reflow, attach-after-output, context menu, chatBlock,
//! selection & clipboard, scrollback, mouse reporting, palette & contrast, layout, and frame
//! snapshots.

use brulion_app_terminal::shortcuts::qt_key;
use brulion_app_terminal::testing::FakeTerminalHost;
use brulion_app_terminal::{
    MouseButton, PointerCursor, RgbColor, SessionHandle, TerminalCellMetrics, TerminalHost,
    TerminalPlatform, TerminalSession, TerminalView, ViewEvent, chat_block, contrast_ratio,
    default_ansi_colors, default_background, readable_on, xterm_color,
};
use brulion_term::keys::{key, modifier};
use std::rc::Rc;

struct Harness {
    host: Rc<FakeTerminalHost>,
    view: TerminalView,
    time: u64,
}

impl Harness {
    fn new() -> Self {
        let host = FakeTerminalHost::shared();
        let mut view = TerminalView::new(host.clone());
        view.set_cell_metrics(TerminalCellMetrics {
            cell_width: 8.0,
            cell_height: 16.0,
            ascent: 12.0,
            underline_pos: 1.0,
            line_width: 1.0,
            strike_pos: 4.0,
        });
        view.set_viewport_size(640.0, 400.0);
        view.set_in_window(true);
        view.set_visible(true);
        view.set_focused(true);
        Self {
            host,
            view,
            time: 1000,
        }
    }

    fn cell(&self, col: usize, row: usize) -> (f64, f64) {
        (
            self.view.padding() + (col as f64 + 0.5) * self.view.cell_width(),
            self.view.padding() + (row as f64 + 0.5) * self.view.cell_height(),
        )
    }

    fn edge(&self, col: usize, row: usize) -> (f64, f64) {
        (
            self.view.padding() + col as f64 * self.view.cell_width(),
            self.view.padding() + (row as f64 + 0.5) * self.view.cell_height(),
        )
    }

    fn show(&mut self, session: &SessionHandle, bytes: &[u8]) {
        session.borrow_mut().feed_output(bytes);
        self.view.sync();
    }

    fn click(&mut self, pos: (f64, f64), mods: u32) {
        let t = self.time;
        self.view
            .mouse_press(MouseButton::Left, pos.0, pos.1, mods, t);
        self.view.mouse_release(pos.0, pos.1, mods);
    }

    fn drag(&mut self, from: (f64, f64), to: (f64, f64), mods: u32) {
        let t = self.time;
        self.view
            .mouse_press(MouseButton::Left, from.0, from.1, mods, t);
        for i in 1..=4 {
            let f = f64::from(i) / 4.0;
            self.view.mouse_move(
                from.0 + (to.0 - from.0) * f,
                from.1 + (to.1 - from.1) * f,
                mods,
            );
        }
        self.view.mouse_release(to.0, to.1, mods);
    }
}

#[test]
fn cursor_stays_drawn() {
    let mut h = Harness::new();
    let session = TerminalSession::new_shared(h.host.clone());
    session.borrow_mut().set_command("cat");
    assert!(session.borrow_mut().start());
    assert!(!h.view.cursor_blink());
    h.view.set_session(Some(&session));

    // Steady cursor stays on across multiple blink intervals.
    for _ in 0..6 {
        assert!(h.view.picture().blink_on);
        assert!(h.view.picture().focused);
        assert!(h.view.picture().running);
        h.host.advance_ms(300);
        h.view.run_timers();
    }
    assert!(h.view.picture().blink_on);

    // Enabling cursor_blink toggles blink_on at 530 ms.
    h.view.set_cursor_blink(true);
    h.host.advance_ms(530);
    h.view.run_timers();
    assert!(!h.view.picture().blink_on);

    // Losing focus restores blink_on and shows unfocused cursor outline.
    h.view.set_focused(false);
    assert!(!h.view.picture().focused);
    assert!(h.view.picture().blink_on);
}

#[test]
fn view_keys() {
    let mut h = Harness::new();
    let session = TerminalSession::new_shared(h.host.clone());
    session.borrow_mut().set_command("cat");
    h.view.set_session(Some(&session));
    assert_eq!(session.borrow().columns(), h.view.columns());
    assert_eq!(session.borrow().rows(), h.view.rows());
    assert!(session.borrow_mut().start());
    h.view.sync();
    let pty = h.host.last_pty().expect("pty");

    assert!(h.view.key_press(key::A, modifier::NONE, "a"));
    assert!(h.view.key_press(key::A + 1, modifier::NONE, "b"));
    assert!(h.view.key_press(key::RETURN, modifier::NONE, "\r"));
    assert!(h.view.key_press(key::TAB, modifier::NONE, "\t"));
    assert!(h.view.key_press(0, modifier::NONE, "ż"));
    assert!(h.view.input_method("", "ę"));
    assert_eq!(h.view.preedit(), "ę");
    assert!(h.view.input_method("ę", ""));
    assert_eq!(h.view.preedit(), "");
    assert_eq!(String::from_utf8(pty.all_written()).unwrap(), "ab\r\tżę");

    // Ctrl+Shift+C copies and sends nothing; Ctrl+C sends ^C.
    h.show(&session, b"ab\r\nab\r\n");
    h.view.select_all();
    assert!(h.view.has_selection());
    let before = pty.all_written().len();
    assert!(
        h.view
            .key_press(qt_key::C, modifier::CONTROL | modifier::SHIFT, "")
    );
    assert_eq!(pty.all_written().len(), before);
    assert!(h.host.clipboard_text().contains("ab\nab"));

    assert!(h.view.key_press(qt_key::C, modifier::CONTROL, ""));
    assert_eq!(pty.all_written().last(), Some(&0x03));

    // macOS: Command+C copies, Meta+C (physical Control) sends ^C, Option+text types text.
    h.host.set_platform(TerminalPlatform::MacOs);
    h.host.set_clipboard_text("");
    assert!(h.view.key_press(qt_key::C, modifier::CONTROL, ""));
    assert!(h.host.clipboard_text().contains("ab\nab"));
    assert!(h.view.key_press(qt_key::C, modifier::META, ""));
    assert_eq!(pty.all_written().last(), Some(&0x03));
    assert!(h.view.key_press(0, modifier::ALT, "ą"));
    assert!(String::from_utf8(pty.all_written()).unwrap().ends_with("ą"));
}

#[test]
fn view_terminal_keys() {
    let mut h = Harness::new();
    let session = TerminalSession::new_shared(h.host.clone());
    session.borrow_mut().set_command("cat");
    h.view.set_session(Some(&session));
    assert!(session.borrow_mut().start());
    h.view.sync();

    let mut lines = String::new();
    for i in 0..100 {
        lines.push_str(&format!("wiersz {i}\r\n"));
    }
    h.show(&session, lines.as_bytes());
    assert!(h.view.history_size() > 0);
    h.view.take_events();

    assert!(
        h.view
            .key_press(key::A, modifier::CONTROL | modifier::SHIFT, "")
    );
    assert!(h.view.has_selection());
    assert!(h.view.selected_text().starts_with("wiersz 0\n"));

    assert!(
        h.view
            .key_press(qt_key::F, modifier::CONTROL | modifier::SHIFT, "")
    );
    assert!(h.view.take_events().contains(&ViewEvent::FindRequested));

    assert!(
        h.view
            .key_press(key::HOME, modifier::CONTROL | modifier::SHIFT, "")
    );
    assert_eq!(h.view.scroll_offset(), h.view.history_size());
    assert!(
        h.view
            .key_press(key::END, modifier::CONTROL | modifier::SHIFT, "")
    );
    assert_eq!(h.view.scroll_offset(), 0);

    // App shortcuts left to host; other Ctrl chords belong to the running program.
    h.view
        .set_app_shortcuts(&["Ctrl+Alt+]", "Ctrl+`", "nie skrót"]);
    assert!(
        !h.view
            .shortcut_override(key::BRACKET_RIGHT, modifier::CONTROL | modifier::ALT)
    );
    assert!(
        !h.view
            .shortcut_override(qt_key::QUOTE_LEFT, modifier::CONTROL)
    );
    assert!(
        h.view
            .shortcut_override(key::BRACKET_LEFT, modifier::CONTROL | modifier::ALT)
    );
    assert!(h.view.shortcut_override(qt_key::R, modifier::CONTROL));
    assert!(
        h.view
            .shortcut_override(qt_key::F, modifier::CONTROL | modifier::SHIFT)
    );
    assert!(
        !h.view
            .shortcut_override(qt_key::K, modifier::CONTROL | modifier::SHIFT)
    );

    h.view.set_app_shortcuts(&[]);
    assert!(
        h.view
            .shortcut_override(key::BRACKET_RIGHT, modifier::CONTROL | modifier::ALT)
    );
}

#[test]
fn view_links() {
    let mut h = Harness::new();
    h.host.add_dir("/tmp/repo");
    h.host.add_file("/tmp/repo/src/main.cpp");

    let session = TerminalSession::new_shared(h.host.clone());
    session.borrow_mut().set_folder("/tmp/repo");
    h.view.set_session(Some(&session));
    h.show(
        &session,
        b"error: src/main.cpp:12:5: boom\r\nsee https://example.com/x.\r\nmissing/file.cpp:3\r\n",
    );
    h.view.take_events();

    // No hover lookup without Ctrl.
    let p10 = h.cell(10, 0);
    h.view.hover_move(p10.0, p10.1, modifier::NONE);
    assert_eq!(h.view.hovered_link(), "");
    assert_eq!(h.view.pointer_cursor(), PointerCursor::IBeam);

    // With Ctrl: file link detected and cached across same link.
    let p11 = h.cell(11, 0);
    h.view.hover_move(p11.0, p11.1, modifier::CONTROL);
    assert_eq!(h.view.hovered_link(), "/tmp/repo/src/main.cpp");
    assert_eq!(h.view.pointer_cursor(), PointerCursor::PointingHand);
    assert_eq!(
        h.view
            .take_events()
            .iter()
            .filter(|e| **e == ViewEvent::HoveredLinkChanged)
            .count(),
        1
    );

    let p15 = h.cell(15, 0);
    h.view.hover_move(p15.0, p15.1, modifier::CONTROL);
    assert_eq!(
        h.view
            .take_events()
            .iter()
            .filter(|e| **e == ViewEvent::HoveredLinkChanged)
            .count(),
        0
    );

    // Ctrl+click opens file at line 12, col 5 without selecting.
    h.time += 1000;
    h.click(p11, modifier::CONTROL);
    assert!(h.view.take_events().contains(&ViewEvent::FileActivated {
        path: "/tmp/repo/src/main.cpp".to_owned(),
        line: 12,
        column: 5,
    }));
    assert!(!h.view.has_selection());

    // Moving without Ctrl clears hovered link.
    let p12 = h.cell(12, 0);
    h.view.hover_move(p12.0, p12.1, modifier::NONE);
    assert_eq!(h.view.hovered_link(), "");

    // Web address strips trailing full stop.
    let url_pos = h.cell(8, 1);
    h.time += 1000;
    h.click(url_pos, modifier::CONTROL);
    assert!(h.view.take_events().contains(&ViewEvent::LinkActivated(
        "https://example.com/x".to_owned()
    )));

    // Missing file is no link.
    let missing_pos = h.cell(3, 2);
    h.view
        .hover_move(missing_pos.0, missing_pos.1, modifier::CONTROL);
    assert_eq!(h.view.hovered_link(), "");
    h.time += 1000;
    h.click(missing_pos, modifier::CONTROL);
    assert!(
        !h.view
            .take_events()
            .iter()
            .any(|e| matches!(e, ViewEvent::FileActivated { .. }))
    );

    // New output overwriting hovered line clears link.
    h.view.hover_move(p11.0, p11.1, modifier::CONTROL);
    assert_eq!(h.view.hovered_link(), "/tmp/repo/src/main.cpp");
    h.show(&session, b"\x1b[1;1Hnothing here anymore\x1b[K");
    assert_eq!(h.view.hovered_link(), "");

    // OSC 8 hyperlink opens directly on Ctrl+click.
    h.show(
        &session,
        b"\x1b[1;1H\x1b]8;;https://brulion.app\x07click\x1b]8;;\x07",
    );
    let osc_pos = h.cell(1, 0);
    h.time += 1000;
    h.click(osc_pos, modifier::CONTROL);
    assert!(
        h.view
            .take_events()
            .contains(&ViewEvent::LinkActivated("https://brulion.app".to_owned()))
    );
}

#[test]
fn view_find() {
    let mut h = Harness::new();
    let session = TerminalSession::new_shared(h.host.clone());
    h.view.set_session(Some(&session));

    let mut out = String::new();
    for i in 0..200 {
        out.push_str(&format!("wiersz {i}"));
        if i % 50 == 0 {
            out.push_str(" Zażółć gęślą");
        }
        out.push_str("\r\n");
    }
    h.show(&session, out.as_bytes());

    assert_eq!(h.view.find("zażółć", false), 4);
    assert_eq!(h.view.find_text(), "zażółć");
    assert_eq!(h.view.find_count(), 4);
    assert_eq!(h.view.find_index(), Some(3));
    assert!(h.view.visible_text().contains("wiersz 150 Zażółć"));

    h.view.find_older();
    h.view.find_older();
    h.view.find_older();
    assert_eq!(h.view.find_index(), Some(0));
    assert!(h.view.visible_text().contains("wiersz 0 Zażółć"));

    h.view.find_older();
    assert_eq!(h.view.find_index(), Some(3));
    h.view.find_newer();
    assert_eq!(h.view.find_index(), Some(0));

    // Case-sensitive search.
    assert_eq!(h.view.find("zażółć", true), 0);
    assert_eq!(h.view.find_index(), None);
    assert_eq!(h.view.find("Zażółć", true), 4);

    // New output re-runs find after 250 ms debounce, preserving current match index.
    h.view.find_older();
    assert_eq!(h.view.find_index(), Some(2));
    h.show(&session, "nowy Zażółć\r\n".as_bytes());
    h.host.advance_ms(250);
    h.view.run_timers();
    assert_eq!(h.view.find_count(), 5);
    assert_eq!(h.view.find_index(), Some(2));

    h.view.clear_find();
    assert_eq!(h.view.find_count(), 0);
    assert_eq!(h.view.find_text(), "");
}

#[test]
fn view_clear() {
    let mut h = Harness::new();
    let session = TerminalSession::new_shared(h.host.clone());
    h.view.set_session(Some(&session));
    let mut out = String::new();
    for i in 0..100 {
        out.push_str(&format!("wiersz {i}\r\n"));
    }
    out.push_str("$ ls -la");
    h.show(&session, out.as_bytes());
    h.view.scroll_lines(5);
    h.view.select_all();
    assert!(h.view.history_size() > 0);

    h.view.clear();
    assert_eq!(h.view.history_size(), 0);
    assert_eq!(h.view.scroll_offset(), 0);
    assert!(!h.view.has_selection());
    assert!(h.view.visible_text().starts_with("$ ls -la"));
    assert_eq!(h.view.visible_text().trim(), "$ ls -la");
}

#[test]
fn view_reflow() {
    let mut h = Harness::new();
    let session = TerminalSession::new_shared(h.host.clone());
    h.view.set_session(Some(&session));
    let columns = h.view.columns();
    let payload = format!("{}\r\n$ ", "x".repeat(columns + 10));
    h.show(&session, payload.as_bytes());
    h.view.select_all();
    assert!(h.view.has_selection());

    // Narrower viewport reflows text and clears selection.
    h.view.set_viewport_size(320.0, 400.0);
    assert!(h.view.columns() < columns);
    assert!(!h.view.has_selection());
    assert_eq!(
        session
            .borrow()
            .terminal()
            .screen()
            .text()
            .matches('x')
            .count(),
        columns + 10
    );
    {
        let sb = session.borrow();
        let sc = sb.terminal().screen();
        assert_eq!(sc.line(sc.cursor_row()).trimmed_text(), "$");
    }

    // Wider again unwraps back.
    h.view.set_viewport_size(640.0, 400.0);
    assert_eq!(h.view.columns(), columns);
    assert_eq!(
        session.borrow().terminal().screen().line(1).trimmed_text(),
        "x".repeat(10)
    );
}

#[test]
fn view_attaches_after_output() {
    let mut h = Harness::new();
    let session = TerminalSession::new_shared(h.host.clone());
    session.borrow_mut().resize(h.view.columns(), h.view.rows());
    let mut lines = String::new();
    for i in 0..2000 {
        lines.push_str(&format!("wiersz {i}\r\n"));
    }
    session.borrow_mut().feed_output(lines.as_bytes());

    h.view.set_session(Some(&session));
    h.view.scroll_lines(5);
    let before = h.view.visible_text();
    h.show(&session, b"jeszcze jeden\r\n");
    assert_eq!(h.view.scroll_offset(), 6);
    assert_eq!(h.view.visible_text(), before);

    h.view.select_all();
    h.show(&session, b"i jeszcze\r\n");
    assert!(h.view.has_selection());
}

#[test]
fn view_context_menu() {
    let mut h = Harness::new();
    let session = TerminalSession::new_shared(h.host.clone());
    h.view.set_session(Some(&session));
    h.show(&session, b"tekst do menu\r\n");
    h.view.take_events();

    let at = h.cell(3, 0);
    h.time += 1000;
    h.view
        .mouse_press(MouseButton::Right, at.0, at.1, modifier::NONE, h.time);
    h.view.mouse_release(at.0, at.1, modifier::NONE);
    assert!(
        h.view
            .take_events()
            .contains(&ViewEvent::ContextMenuRequested { x: at.0, y: at.1 })
    );

    // Under ?1000h, right click goes to program; Shift bypasses it.
    h.show(&session, b"\x1b[?1000h");
    h.view.take_events();
    h.time += 1000;
    h.view
        .mouse_press(MouseButton::Right, at.0, at.1, modifier::NONE, h.time);
    h.view.mouse_release(at.0, at.1, modifier::NONE);
    assert!(
        !h.view
            .take_events()
            .iter()
            .any(|e| matches!(e, ViewEvent::ContextMenuRequested { .. }))
    );

    h.time += 1000;
    h.view
        .mouse_press(MouseButton::Right, at.0, at.1, modifier::SHIFT, h.time);
    h.view.mouse_release(at.0, at.1, modifier::SHIFT);
    assert!(
        h.view
            .take_events()
            .contains(&ViewEvent::ContextMenuRequested { x: at.0, y: at.1 })
    );
}

#[test]
fn chat_block_rows() {
    let home = "/home/user";
    let rows = [
        (
            "zsh",
            "/home/user/projekt",
            "\n$ ls   \nzażółć.txt\n\n\n",
            "Terminal output (zsh, in ~/projekt):\n```console\n$ ls\nzażółć.txt\n```\n",
        ),
        (
            "bash",
            home,
            "x",
            "Terminal output (bash, in ~):\n```console\nx\n```\n",
        ),
        (
            "npm run dev",
            "/srv/app",
            "ready",
            "Terminal output (npm run dev, in /srv/app):\n```console\nready\n```\n",
        ),
        (
            "sh",
            "",
            "ok",
            "Terminal output (sh):\n```console\nok\n```\n",
        ),
        (
            "sh",
            "",
            "a ``` b ```` c",
            "Terminal output (sh):\n`````console\na ``` b ```` c\n`````\n",
        ),
        ("sh", home, " \n\n  \n", ""),
        ("sh", home, "", ""),
    ];
    for (title, folder, text, expected) in rows {
        assert_eq!(chat_block(title, folder, text, home), expected);
    }

    let mut h = Harness::new();
    let session = TerminalSession::new_shared(h.host.clone());
    session.borrow_mut().set_label("Powłoka");
    h.view.set_session(Some(&session));
    h.show(&session, "zażółć\r\n".as_bytes());
    assert_eq!(
        h.view.chat_text(),
        "Terminal output (Powłoka, in ~):\n```console\nzażółć\n```\n"
    );
}

#[test]
fn view_selection() {
    let mut h = Harness::new();
    let session = TerminalSession::new_shared(h.host.clone());
    h.view.set_session(Some(&session));
    h.show(
        &session,
        "hello world-foo/bar baz\r\nzażółć gęślą jaźń\r\n".as_bytes(),
    );
    let columns = h.view.columns();
    assert!(columns >= 40);

    // Drag over "hello".
    h.time += 1000;
    h.drag(h.edge(0, 0), h.edge(5, 0), modifier::NONE);
    assert!(h.view.has_selection());
    assert_eq!(h.view.selected_text(), "hello");
    assert_eq!(h.host.selection_clipboard_text(), "hello");

    // Double click selects word including path punctuation.
    let w_pos = h.cell(8, 0);
    h.time += 1000;
    h.click(w_pos, modifier::NONE);
    h.time += 20;
    h.click(w_pos, modifier::NONE);
    assert_eq!(h.view.selected_text(), "world-foo/bar");

    // Triple click selects whole line.
    h.time += 1000;
    h.click(w_pos, modifier::NONE);
    h.time += 20;
    h.click(w_pos, modifier::NONE);
    h.time += 20;
    h.click(w_pos, modifier::NONE);
    assert_eq!(h.view.selected_text(), "hello world-foo/bar baz");

    // Polish word double-click + copy.
    let pl_pos = h.cell(9, 1);
    h.time += 1000;
    h.click(pl_pos, modifier::NONE);
    h.time += 20;
    h.click(pl_pos, modifier::NONE);
    assert_eq!(h.view.selected_text(), "gęślą");
    h.view.copy();
    assert_eq!(h.host.clipboard_text(), "gęślą");

    // Single click clears selection.
    let blank_pos = h.cell(2, 3);
    h.time += 1000;
    h.click(blank_pos, modifier::NONE);
    assert!(!h.view.has_selection());

    // Wrapped line is one logical line for triple-click and copying.
    let wrapped = format!("{}\r\n", "x".repeat(columns + 5));
    h.show(&session, wrapped.as_bytes());
    let row = session.borrow().terminal().screen().cursor_row() - 2;
    let wrap_pos = h.cell(1, row);
    h.time += 1000;
    h.click(wrap_pos, modifier::NONE);
    h.time += 20;
    h.click(wrap_pos, modifier::NONE);
    h.time += 20;
    h.click(wrap_pos, modifier::NONE);
    assert_eq!(h.view.selected_text(), "x".repeat(columns + 5));

    // Across lines: joined with '\n', trailing spaces dropped.
    h.time += 1000;
    h.drag(h.edge(6, 0), h.edge(3, 1), modifier::NONE);
    assert_eq!(h.view.selected_text(), "world-foo/bar baz\nzaż");

    // Output overwriting selected line ends selection.
    h.show(&session, b"\x1b[2;1Hnowy");
    assert!(!h.view.has_selection());

    // Select all & clear.
    h.view.select_all();
    assert!(h.view.selected_text().starts_with("hello world"));
    h.view.clear_selection();
    assert!(!h.view.has_selection());
    assert_eq!(h.view.selected_text(), "");
}

#[test]
fn view_scrollback() {
    let mut h = Harness::new();
    let session = TerminalSession::new_shared(h.host.clone());
    h.view.set_session(Some(&session));
    let mut lines = String::new();
    for i in 0..200 {
        lines.push_str(&format!("line {i}\r\n"));
    }
    h.show(&session, lines.as_bytes());
    let rows = h.view.rows();
    assert!(rows > 5);
    assert_eq!(h.view.history_size(), 200 - rows + 1);
    assert_eq!(h.view.scroll_offset(), 0);
    assert!(
        h.view
            .visible_text()
            .starts_with(&format!("line {}", 200 - rows + 1))
    );

    h.view.scroll_lines(10);
    assert_eq!(h.view.scroll_offset(), 10);
    let first_line = format!("line {}", 200 - rows + 1 - 10);
    assert!(
        h.view
            .visible_text()
            .starts_with(&format!("{first_line}\n"))
    );

    // New output while scrolled back keeps the same lines in view.
    h.show(&session, b"more\r\nmore\r\n");
    assert_eq!(h.view.scroll_offset(), 12);
    assert!(
        h.view
            .visible_text()
            .starts_with(&format!("{first_line}\n"))
    );

    // Shift+PageUp/PageDown/Home/End.
    assert!(h.view.key_press(key::PAGE_UP, modifier::SHIFT, ""));
    assert_eq!(h.view.scroll_offset(), 12 + rows - 1);
    assert!(h.view.key_press(key::PAGE_DOWN, modifier::SHIFT, ""));
    assert_eq!(h.view.scroll_offset(), 12);
    assert!(h.view.key_press(key::HOME, modifier::SHIFT, ""));
    assert_eq!(h.view.scroll_offset(), h.view.history_size());
    assert!(h.view.visible_text().starts_with("line 0\n"));
    assert!(h.view.key_press(key::END, modifier::SHIFT, ""));
    assert_eq!(h.view.scroll_offset(), 0);

    // Wheel: 3 lines per 120-unit notch.
    let wpos = h.cell(5, 5);
    h.view.wheel(wpos.0, wpos.1, 0.0, 120, modifier::NONE);
    assert_eq!(h.view.scroll_offset(), 3);
    h.view.wheel(wpos.0, wpos.1, 0.0, -240, modifier::NONE);
    assert_eq!(h.view.scroll_offset(), 0);

    // Clamping.
    h.view.set_scroll_offset(100_000);
    assert_eq!(h.view.scroll_offset(), h.view.history_size());
    h.view.set_scroll_offset(-5);
    assert_eq!(h.view.scroll_offset(), 0);

    // Alternate screen: no scrollback, wheel translates to Up/Down arrows.
    assert!(session.borrow_mut().start());
    let pty = h.host.last_pty().expect("pty");
    h.show(&session, b"\x1b[?1049h");
    assert_eq!(h.view.history_size(), 0);
    h.view.wheel(wpos.0, wpos.1, 0.0, 120, modifier::NONE);
    assert_eq!(h.view.scroll_offset(), 0);
    assert_eq!(pty.all_written(), b"\x1b[A\x1b[A\x1b[A");
    h.show(&session, b"\x1b[?1049l");
    assert!(h.view.history_size() > 0);
}

#[test]
fn view_mouse_reporting() {
    let mut h = Harness::new();
    let session = TerminalSession::new_shared(h.host.clone());
    assert!(session.borrow_mut().start());
    let pty = h.host.last_pty().expect("pty");
    h.view.set_session(Some(&session));
    h.show(&session, b"clickable text\r\n");
    assert!(!h.view.mouse_reporting());
    h.view.take_events();

    h.show(&session, b"\x1b[?1002;1006h");
    assert!(h.view.mouse_reporting());
    assert!(h.view.take_events().contains(&ViewEvent::ModesChanged));

    // Drag goes to PTY rather than selecting.
    h.time += 1000;
    h.drag(h.cell(0, 0), h.cell(5, 0), modifier::NONE);
    assert!(!h.view.has_selection());
    assert!(!pty.all_written().is_empty());

    // Shift bypasses mouse reporting and selects.
    h.time += 1000;
    h.drag(h.edge(0, 0), h.edge(6, 0), modifier::SHIFT);
    assert_eq!(h.view.selected_text(), "clicka");

    h.show(&session, b"\x1b[?1002l");
    assert!(!h.view.mouse_reporting());
}

#[test]
fn view_odd_sizes_and_synchronized_output() {
    let mut h = Harness::new();
    let session = TerminalSession::new_shared(h.host.clone());
    h.view.set_session(Some(&session));
    h.show(
        &session,
        "\x1b[1;31;44mred on blue\x1b[0m zażółć gęślą jaźń\r\n".as_bytes(),
    );
    for (w, ht) in [
        (0.0, 0.0),
        (1.0, 1.0),
        (2.0, 3.0),
        (7.0, 5.0),
        (33.0, 17.0),
        (640.0, 400.0),
        (3000.0, 20.0),
        (20.0, 3000.0),
    ] {
        h.view.set_viewport_size(w, ht);
        let pic = h.view.picture();
        assert_eq!(pic.scroll_offset, h.view.scroll_offset());
    }

    // Empty view without session.
    let empty = TerminalView::new(h.host.clone());
    assert_eq!(empty.visible_text(), "");
    assert_eq!(empty.selected_text(), "");

    // Synchronized output (?2026) defers repaint until ?2026l or 150 ms timeout.
    h.view.take_events();
    h.show(&session, b"\x1b[?2026hhello");
    assert!(
        !h.view
            .take_events()
            .iter()
            .any(|e| matches!(e, ViewEvent::RepaintRows { .. } | ViewEvent::RepaintAll))
    );
    h.host.advance_ms(150);
    h.view.run_timers();
    assert!(
        h.view
            .take_events()
            .iter()
            .any(|e| matches!(e, ViewEvent::RepaintRows { .. } | ViewEvent::RepaintAll))
    );
}

#[test]
fn view_colors() {
    let host = FakeTerminalHost::shared();
    let session = TerminalSession::new_shared(host.clone());
    session
        .borrow_mut()
        .feed_output(b"\x1b[41m  \x1b[0m\x1b[48;2;1;2;3m  \x1b[0m\x1b[48;5;196m  \x1b[0m");

    for dark in [true, false] {
        let mut view = TerminalView::new(host.clone());
        view.set_dark(dark);
        view.set_session(Some(&session));
        assert_eq!(view.ansi_colors(), default_ansi_colors(dark));
        let sb = session.borrow();
        let line = sb.terminal().screen().line(0);
        assert_eq!(view.cell_colors(&line.cells[0]).1, view.ansi_colors()[1]);
        assert_eq!(view.cell_colors(&line.cells[2]).1, RgbColor::rgb(1, 2, 3));
        assert_eq!(
            view.cell_colors(&line.cells[4]).1,
            xterm_color(196).unwrap()
        );
    }

    let mut view = TerminalView::new(host.clone());
    view.set_background(Some(RgbColor::rgb(0x10, 0x20, 0x30)));
    assert_eq!(view.background(), RgbColor::rgb(0x10, 0x20, 0x30));
    view.reset_background();
    assert_eq!(view.background(), TerminalView::new(host).background());

    let mut custom = [RgbColor::BLACK; 16];
    for (i, slot) in custom.iter_mut().enumerate() {
        *slot = RgbColor::rgb((i * 10) as u8, 0, 0);
    }
    view.set_ansi_colors(&custom);
    assert_eq!(view.ansi_colors(), custom);
    view.set_ansi_colors(&[RgbColor::rgb(1, 1, 1)]); // too few -> default palette
    assert_eq!(view.ansi_colors(), default_ansi_colors(true));

    assert_eq!(xterm_color(16), Some(RgbColor::rgb(0, 0, 0)));
    assert_eq!(xterm_color(231), Some(RgbColor::rgb(255, 255, 255)));
    assert_eq!(xterm_color(232), Some(RgbColor::rgb(8, 8, 8)));
    assert_eq!(xterm_color(255), Some(RgbColor::rgb(238, 238, 238)));
    assert_eq!(xterm_color(0), None);
}

#[test]
fn ansi_colors_readable() {
    for dark in [true, false] {
        let bg = default_background(dark);
        let palette = default_ansi_colors(dark);
        for (i, &c) in palette.iter().enumerate() {
            let ratio = contrast_ratio(c, bg);
            let hue = (1..=6).contains(&i) || (9..=14).contains(&i);
            if hue || (if dark { i != 0 } else { i != 7 && i != 15 }) {
                assert!(ratio >= 4.5, "dark={dark} color {i} ({c:?}): ratio {ratio}");
            }
            let drawn = readable_on(c, bg, 4.5);
            assert!(contrast_ratio(drawn, bg) >= 4.5);
            if ratio >= 4.5 {
                assert_eq!(drawn, c);
            }
            assert!(contrast_ratio(readable_on(c, bg, 3.0), bg) >= 3.0);
        }
    }
    assert!(
        contrast_ratio(
            readable_on(
                RgbColor::rgb(0, 0, 0x80),
                RgbColor::rgb(0x16, 0x17, 0x1b),
                4.5
            ),
            RgbColor::rgb(0x16, 0x17, 0x1b),
        ) >= 4.5
    );
    assert!(
        contrast_ratio(
            readable_on(
                RgbColor::rgb(0xff, 0xff, 0),
                RgbColor::rgb(0xfb, 0xf7, 0xee),
                4.5
            ),
            RgbColor::rgb(0xfb, 0xf7, 0xee),
        ) >= 4.5
    );
    assert!((contrast_ratio(RgbColor::BLACK, RgbColor::WHITE) - 21.0).abs() < 1e-9);

    // Black text on dark terminal lifted to >= 4.5:1.
    let host = FakeTerminalHost::shared();
    let session = TerminalSession::new_shared(host.clone());
    session
        .borrow_mut()
        .feed_output("\x1b[30m██\x1b[0m".as_bytes());
    let mut view = TerminalView::new(host);
    view.set_dark(true);
    view.set_session(Some(&session));
    let sb = session.borrow();
    let (fg, bg) = view.cell_colors(&sb.terminal().screen().line(0).cells[0]);
    assert!(contrast_ratio(fg, bg) >= 4.5);
}

#[test]
fn view_layout() {
    let host = FakeTerminalHost::shared();
    let mut view = TerminalView::new(host.clone());
    view.set_viewport_size(800.0, 600.0);
    assert!(view.cell_width() >= 1.0);
    assert!(view.cell_height() >= 1.0);
    assert_eq!(
        view.columns(),
        ((800.0 - 2.0 * view.padding()) / view.cell_width()).floor() as usize
    );
    assert_eq!(
        view.rows(),
        ((600.0 - 2.0 * view.padding()) / view.cell_height()).floor() as usize
    );
    assert!(view.columns() > 40);
    assert!(view.take_events().contains(&ViewEvent::LayoutChanged));

    let session = TerminalSession::new_shared(host);
    view.set_session(Some(&session));
    assert_eq!(session.borrow().columns(), view.columns());
    assert_eq!(session.borrow().rows(), view.rows());

    // Too small for a cell: keeps previous size.
    let cols = view.columns();
    view.set_viewport_size(0.0, 0.0);
    assert_eq!(view.columns(), cols);
    assert_eq!(session.borrow().columns(), cols);

    view.set_viewport_size(400.0, 300.0);
    assert!(view.columns() < cols);
    assert_eq!(session.borrow().columns(), view.columns());

    view.set_padding(20.0);
    assert_eq!(
        view.columns(),
        ((400.0 - 40.0) / view.cell_width()).floor() as usize
    );

    // Bigger font metrics reduce grid columns.
    let before = view.columns();
    view.set_cell_metrics(TerminalCellMetrics {
        cell_width: 16.0,
        cell_height: 32.0,
        ..TerminalCellMetrics::default()
    });
    assert!(view.columns() < before);
    assert_eq!(session.borrow().columns(), view.columns());
}

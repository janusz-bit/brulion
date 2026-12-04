//! The controller's command scripts (`tests/oracle/controller.cpp`'s language): one command per
//! line, the state after it as one line, so the C++ controller and this one can be compared
//! command by command.
//!
//! `load HEX | start R C | stop | edit R HEX C | split R C | merge R | mergenext R | indent R |
//! outdent R | up R | down R | toggle R | cycle R | delete R | md R HEX | after R HEX | mode NAME |
//! undo | redo | fold R 0/1 | zoom R | zoomto R | zoomout | source HEX | save`
//!
//! Texts are the hex of their UTF-8, positions UTF-16 units (converted here against the row's
//! edit text as it is when the command runs). The state: `hex(text) editingRow cursor zoomBlock
//! canUndo canRedo dirty count | hex(kind:edit),… | visible bits` (the cursor in UTF-16 units).

use super::*;

pub fn hex(s: &str) -> String {
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

pub fn unhex(h: &str) -> String {
    let bytes: Vec<u8> = (0..h.len() / 2)
        .map(|k| u8::from_str_radix(&h[2 * k..2 * k + 2], 16).unwrap())
        .collect();
    String::from_utf8(bytes).unwrap()
}

/// A position of row `row` in UTF-16 units as bytes (-1 and others below 0 stay; past the end
/// stays past the end).
fn pos(f: &Fixture, row: isize, utf16: isize) -> isize {
    if row < 0 || row as usize >= f.count() || utf16 < 0 {
        return utf16;
    }
    let edit = f.edit(row as usize);
    let n = u16len(&edit) as isize;
    if utf16 > n {
        return edit.len() as isize + (utf16 - n);
    }
    u8at(&edit, utf16)
}

/// Runs a script's line: a `load` makes a new fixture (with its mirror), other commands run on it.
pub fn replay(f: &mut Option<Fixture>, line: &str) {
    if let Some(content) = line.strip_prefix("load ") {
        *f = Some(Fixture::new(&unhex(content)));
        return;
    }
    run(f.as_mut().expect("load first"), line);
}

/// Runs one command line (not `load`) on `f`.
pub fn run(f: &mut Fixture, line: &str) {
    let w: Vec<&str> = line.split(' ').collect();
    let i = |k: usize| -> isize { w.get(k).and_then(|s| s.parse().ok()).unwrap_or(0) };
    let t = |k: usize| unhex(w.get(k).copied().unwrap_or(""));
    match w[0] {
        "start" => {
            let c = pos(f, i(1), i(2));
            f.page.start_editing(i(1), c);
        }
        "stop" => f.page.stop_editing(),
        "edit" => {
            let text = t(2);
            let c = if i(3) < 0 { i(3) } else { u8at(&text, i(3)) };
            f.page.set_edit_text(i(1), &text, c);
        }
        "split" => {
            let c = pos(f, i(1), i(2));
            f.page.split(i(1), c);
        }
        "merge" => {
            f.page.merge_with_previous(i(1));
        }
        "mergenext" => {
            f.page.merge_next(i(1));
        }
        "indent" => {
            f.page.indent(i(1));
        }
        "outdent" => {
            f.page.outdent(i(1));
        }
        "up" => {
            f.page.move_up(i(1));
        }
        "down" => {
            f.page.move_down(i(1));
        }
        "toggle" => f.page.toggle_task(i(1)),
        "cycle" => f.page.cycle_task(i(1)),
        "delete" => {
            f.page.delete_block(i(1));
        }
        "md" => {
            f.page.insert_markdown(i(1), &t(2));
        }
        "after" => {
            f.page.insert_block_after(i(1), &t(2));
        }
        "mode" => {
            f.page.set_mode(w[1]);
        }
        "undo" => f.page.undo(),
        "redo" => f.page.redo(),
        "fold" => f.page.set_folded(i(1), i(2) != 0),
        "zoom" => f.page.zoom_into(i(1)),
        "zoomto" => f.page.zoom_to(i(1)),
        "zoomout" => f.page.zoom_out(),
        "source" => f.page.set_source_text(&t(1)),
        "select" => f.page.select_range(i(1), i(2)),
        "save" => {
            f.page.save();
        }
        other => panic!("unknown command {other}"),
    }
}

/// The state line after a command.
pub fn state(f: &Fixture) -> String {
    let rows: Vec<String> = (0..f.count())
        .map(|r| hex(&format!("{}:{}", f.model().kind_at(r), f.edit(r))))
        .collect();
    let visible: String = (0..f.count())
        .map(|r| {
            if f.model().is_row_visible(r) {
                '1'
            } else {
                '0'
            }
        })
        .collect();
    let editing = f.page.editing_row();
    let cursor = if editing >= 0 && f.page.cursor_position() >= 0 {
        let edit = f.edit(editing as usize);
        let c = (f.page.cursor_position() as usize).min(edit.len());
        brulion_text_offsets::utf16_offset(&edit, c) as isize
    } else {
        -9 // (no row: bytes and UTF-16 units of which text?)
    };
    format!(
        "{} {} {} {} {} {} {} {} | {} | {}",
        hex(&f.text()),
        editing,
        cursor,
        f.page.zoom_block(),
        u8::from(f.page.can_undo()),
        u8::from(f.page.can_redo()),
        u8::from(f.page.dirty()),
        f.count(),
        rows.join(","),
        visible
    )
}

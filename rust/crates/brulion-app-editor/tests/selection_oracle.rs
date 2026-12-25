//! The differential test of the selection and the clipboard against the C++ (R6): generated
//! scripts (`tests/oracle/selection.py`) of selecting, picking, copying, cutting, deleting,
//! indenting, moving, task statuses, pasting into a block and over a selection, mixed with edits,
//! replayed by the real C++ `PageController` + `FakeEditorHost` over the offscreen clipboard
//! (`tests/oracle/selection.cpp`, answers in `tests/qt_selection_scripts.txt.gz`) and by this
//! crate over a [`MemoryClipboard`]; every step's dump — `editor_oracle.rs`'s (the page's and the
//! file's bytes, the caret, the selection, the model's events, every row's roles) plus the
//! selected rows, the clipboard's text and the operation's result — must be the same byte for
//! byte. Positions in results are characters on both sides. [`WRONG_OUTLINES`] and [`WRONG_PLACES`]
//! list where the C++ was wrong.

mod oracle_common;

use std::io::{BufRead, BufReader};
use std::rc::Rc;

use brulion_app_editor::blockmove::BlockPlace;
use brulion_app_editor::clipboard::{
    Clipboard, ClipboardMode, MemoryClipboard, MimeData, clipboard, set_clipboard,
};
use brulion_app_editor::controller::PageController;
use brulion_app_editor::controller::selection::CopyResult;
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::{EditorHost, HostEvent};
use brulion_app_editor::model::ModelEvent;
use brulion_text_offsets::utf16_offset;
use oracle_common::{REFUSED_TAB, WrongAnswers, assert_all_met, is_listed};

const PATH: &str = "Notatki/Strona.md";
const F: char = '\u{1f}';
const R: char = '\u{1e}';
const G: char = '\u{1d}';

fn hex_decode(s: &str) -> String {
    let bytes: Vec<u8> = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect();
    String::from_utf8(bytes).expect("UTF-8")
}

/// The byte offset of the `k`-th character of `text` (clamped; -1 stays -1).
fn bytes_of(text: &str, k: i64) -> isize {
    if k < 0 {
        return -1;
    }
    text.char_indices()
        .nth(k as usize)
        .map_or(text.len(), |(i, _)| i) as isize
}

/// Byte position `at` of row `row`'s edit text as a character count (the C++'s `chars()`).
fn chars(page: &PageController, row: isize, at: isize) -> String {
    if row < 0 || row as usize >= page.blocks().count() || at < 0 {
        return at.to_string();
    }
    let text = page.blocks().edit_text_at(row as usize);
    let at = (at as usize).min(text.len());
    text[..at].chars().count().to_string()
}

fn b(v: bool) -> &'static str {
    if v { "1" } else { "0" }
}

fn copy_result(r: &CopyResult) -> String {
    // (A read-only page's map has no count.)
    let count = if r.reason == "readingMode" {
        String::new()
    } else {
        r.count.to_string()
    };
    let row = r.row.map_or("-".to_owned(), |r| r.to_string());
    format!("{}|{}|{count}|{row}", b(r.ok), r.reason)
}

fn event_text(e: &ModelEvent) -> Option<String> {
    Some(match e {
        ModelEvent::Reset => "X".to_owned(),
        ModelEvent::Inserted { first, last } => format!("I{first}-{last}"),
        ModelEvent::Removed { first, last } => format!("R{first}-{last}"),
        ModelEvent::Moved {
            first,
            last,
            destination,
        } => format!("M{first}-{last}>{destination}"),
        ModelEvent::Changed { first, last, roles } => {
            let mut names: Vec<&str> = roles.roles().iter().map(|r| r.name()).collect();
            names.sort_unstable();
            let names = if roles.is_all() {
                "*".to_owned()
            } else {
                names.join(",")
            };
            format!("C{first}-{last}:{names}")
        }
        ModelEvent::CountChanged | ModelEvent::VisibleCountChanged => return None,
    })
}

fn dump(page: &PageController, host: &FakeEditorHost, events: &[String], result: &str) -> String {
    let m = page.blocks();
    let editing = page.editing_row();
    let cursor = if editing >= 0 {
        page.cursor_position_utf16().to_string()
    } else {
        "x".to_owned()
    };
    let mut head: Vec<String> = vec![
        page.text(),
        host.file(PATH),
        editing.to_string(),
        cursor,
        page.selected_row().to_string(),
        page.selection_anchor_row().to_string(),
        page.selection_count().to_string(),
        page.selection_first_row().to_string(),
        page.selection_last_row().to_string(),
        page.zoom_block().to_string(),
        b(page.can_undo()).into(),
        b(page.can_redo()).into(),
        b(page.dirty()).into(),
        page.mode().into(),
        page.title_row().to_string(),
        b(page.source_mode()).into(),
        page.source_text(),
        m.visible_count().to_string(),
    ];
    head.push(
        page.fold_state()
            .iter()
            .map(|l| l.to_string())
            .collect::<Vec<_>>()
            .join(","),
    );
    head.push(events.join(";"));
    head.push(
        page.selected_rows()
            .iter()
            .map(|r| r.to_string())
            .collect::<Vec<_>>()
            .join(","),
    );
    head.push(format!(
        "{}{}",
        b(page.selection_picked()),
        b(page.selection_contiguous())
    ));
    head.push(clipboard().unwrap().text(ClipboardMode::Clipboard));
    head.push(result.to_owned());
    let mut rows = vec![head.join(&F.to_string())];
    for r in 0..m.count() {
        let d = m.row(r).unwrap();
        let edit_offset = utf16_offset(&d.body, d.edit_offset.min(d.body.len()));
        let f: Vec<String> = vec![
            d.raw.clone(),
            d.edit_text.clone(),
            edit_offset.to_string(),
            d.depth.to_string(),
            d.doc_depth.to_string(),
            d.kind.into(),
            d.view.into(),
            d.heading_level.to_string(),
            d.lang.clone(),
            b(d.has_children).into(),
            b(d.collapsed).into(),
            b(d.visible).into(),
            d.task_status.into(),
            b(d.task_dated).into(),
            d.block_id.clone(),
            b(d.is_editing).into(),
            b(d.is_selected).into(),
            b(d.is_zoom_root).into(),
            d.callout_type.clone(),
            b(d.callout_folded).into(),
            d.line.to_string(),
            d.plain_text.clone(),
            d.list_marker.clone(),
            d.prev_kind.into(),
            b(d.note_mode_only).into(),
            d.selection_edge.name().into(),
            d.html.clone(),
        ];
        rows.push(f.join(&F.to_string()));
    }
    rows.join(&R.to_string())
}

fn pump(page: &mut PageController, host: &FakeEditorHost) {
    loop {
        let events = host.take_events();
        if events.is_empty() {
            break;
        }
        for e in &events {
            page.handle_host_event(e);
        }
    }
}

fn set_clipboard_text(text: &str) {
    clipboard()
        .unwrap()
        .set_mime_data(MimeData::text(text), ClipboardMode::Clipboard);
}

/// Runs one script; every step's dump.
fn run(ops: &[&str]) -> Vec<String> {
    let host = Rc::new(FakeEditorHost::new());
    host.set_file(PATH, ops[0]);
    host.set_file(
        "Inna.md",
        "- Blok z innej strony #inne ^inny1\n- Drugi blok\n",
    );
    clipboard()
        .unwrap()
        .set_mime_data(MimeData::default(), ClipboardMode::Clipboard);
    let mut page = PageController::new();
    page.set_now("2026-10-15 10:00");
    page.set_save_delay(0);
    page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
    page.set_path(PATH);
    pump(&mut page, &host);
    page.take_model_events();
    let mut steps = vec![dump(&page, &host, &[], "")];
    for op in &ops[1..] {
        let o: Vec<&str> = op.split(F).collect();
        let n = |i: usize| -> i64 { o.get(i).and_then(|v| v.parse().ok()).unwrap_or(0) };
        let s = |i: usize| -> &str { o.get(i).copied().unwrap_or("") };
        let row = |i: usize| -> isize { n(i) as isize };
        let edit = |page: &PageController, r: isize| -> String {
            if r < 0 || r as usize >= page.blocks().count() {
                String::new()
            } else {
                page.blocks().edit_text_at(r as usize)
            }
        };
        let place = || BlockPlace {
            gap: n(1) as usize,
            depth: n(2) as usize,
        };
        let mut result = String::new();
        match o[0] {
            "p" => result = page.toggle_selected(row(1)).to_owned(),
            "E" => page.extend_selection_to(row(1)),
            "y" => result = b(page.extend_selection(n(1) as i32)).into(),
            "A" => page.select_all(),
            "K" => result = copy_result(&page.copy_selection(n(1) != 0)),
            "Q" => result = copy_result(&page.cut_selection()),
            "Y" => result = page.delete_selection().to_string(),
            "Ti" => {
                let can = page.can_indent_selection();
                result = format!("{}{}", b(can), b(page.indent_selection()));
            }
            "To" => result = b(page.outdent_selection()).into(),
            "Su" => result = b(page.move_selection_up()).into(),
            "Sd" => result = b(page.move_selection_down()).into(),
            "Sm" => {
                let can = page.can_move_selection_to(place());
                result = format!("{}{}", b(can), b(page.move_selection_to(place())));
            }
            "Sb" => {
                let can = page.can_insert_blocks_at(place());
                let rows = page.insert_blocks_at(place(), s(3));
                result = format!("{}|{}|{}", b(can), rows.first, rows.count);
            }
            "St" => page.set_selection_task_status(s(1)),
            "Sc" => page.cycle_selection_tasks(),
            "R" | "Vo" => {
                let r = if o[0] == "R" {
                    page.replace_selection(s(1))
                } else {
                    set_clipboard_text(s(1));
                    page.paste_over_selection()
                };
                result = format!("{}|{}|{}", r.row, r.count, r.web_pictures.join(" "));
            }
            "P" | "Pe" | "V" => {
                let t = edit(&page, row(1));
                let (from, to) = (bytes_of(&t, n(2)), bytes_of(&t, n(3)));
                match o[0] {
                    "P" => {
                        let r = page.paste_text(row(1), from, to, s(4));
                        result = format!("{}|{}", r.row, chars(&page, r.row, r.cursor));
                    }
                    "Pe" => result = page.paste_and_edit(row(1), from, to, s(4)).to_string(),
                    _ => {
                        set_clipboard_text(s(4));
                        let r = page.paste_clipboard(row(1), from, to);
                        let (url, pf, pt) = match &r.picture {
                            Some(p) => (
                                p.url.clone(),
                                chars(&page, r.row, p.from as isize),
                                chars(&page, r.row, p.to as isize),
                            ),
                            None => (String::new(), String::new(), String::new()),
                        };
                        result = format!(
                            "{}|{}|{url}|{pf}|{pt}|{}",
                            r.row,
                            chars(&page, r.row, r.cursor),
                            r.web_pictures.join(" ")
                        );
                    }
                }
            }
            "Ke" => {
                let t = edit(&page, row(1));
                result = copy_result(&page.copy_edit_text(
                    row(1),
                    bytes_of(&t, n(2)),
                    bytes_of(&t, n(3)),
                    n(4) != 0,
                ));
            }
            "e" => {
                let t = edit(&page, row(1));
                page.start_editing(row(1), bytes_of(&t, n(2)));
            }
            "s" => page.stop_editing(),
            "t" => {
                let t = edit(&page, row(1));
                let at = bytes_of(&t, n(2)) as usize;
                let end = bytes_of(&t, n(2) + n(3)) as usize;
                let updated = format!("{}{}{}", &t[..at], s(4), &t[end..]);
                page.set_edit_text(row(1), &updated, (at + s(4).len()) as isize);
            }
            "S" => {
                let t = edit(&page, row(1));
                page.split(row(1), bytes_of(&t, n(2)));
            }
            "B" => {
                page.merge_with_previous(row(1));
            }
            "D" => {
                page.merge_next(row(1));
            }
            "L" => {
                page.leave_list(row(1));
            }
            "T" => {
                page.toggle_list(row(1));
            }
            ">" => {
                page.indent(row(1));
            }
            "<" => {
                page.outdent(row(1));
            }
            "^" => {
                page.move_up(row(1));
            }
            "v" => {
                page.move_down(row(1));
            }
            "x" => page.toggle_task(row(1)),
            "c" => page.cycle_task(row(1)),
            "X" => page.set_task_status(row(1), s(2)),
            "d" => {
                page.delete_block(row(1));
            }
            "i" => {
                page.insert_block_after(row(1), s(2));
            }
            "a" => {
                page.append_empty_block();
            }
            "z" => page.zoom_into(row(1)),
            "Z" => page.zoom_out(),
            "f" => page.toggle_fold(row(1)),
            "F" => page.fold_all(n(1) != 0),
            "u" => page.undo(),
            "U" => page.redo(),
            "m" => {
                page.set_mode(s(1));
            }
            "w" => {
                host.external_write(PATH, s(1));
                for e in host.take_events() {
                    if let HostEvent::FileChanged(_) = e {
                        page.handle_host_event(&e);
                    }
                }
            }
            "W" => {
                page.save();
            }
            "o" => page.set_source_mode(n(1) != 0),
            "O" => page.set_source_text(s(1)),
            "r" => page.select_range(row(1), row(2)),
            "C" => page.clear_selection(),
            "k" => {
                let t = edit(&page, row(1));
                page.insert_token(row(1), bytes_of(&t, n(2)), s(3));
            }
            "g" => {
                let t = edit(&page, row(1));
                page.replace_range(row(1), bytes_of(&t, n(2)), bytes_of(&t, n(3)), s(4));
            }
            "M" => {
                page.insert_markdown(row(1), s(2));
            }
            other => panic!("unknown operation {other}"),
        }
        let recorded = page.take_model_events();
        pump(&mut page, &host);
        page.take_model_events();
        let events: Vec<String> = recorded.iter().filter_map(event_text).collect();
        steps.push(dump(&page, &host, &events, &result));
    }
    steps
}

/// The first difference of two dumps, readable.
fn difference(rust: &str, cpp: &str) -> String {
    let (rr, cr): (Vec<&str>, Vec<&str>) = (rust.split(R).collect(), cpp.split(R).collect());
    for (i, (a, b)) in rr.iter().zip(&cr).enumerate() {
        if a != b {
            let (af, bf): (Vec<&str>, Vec<&str>) = (a.split(F).collect(), b.split(F).collect());
            for (j, (x, y)) in af.iter().zip(&bf).enumerate() {
                if x != y {
                    return format!(
                        "row {} (-1 = the page), field {j}:\n  rust: {x:?}\n  c++:  {y:?}\n  \
                         its first field: {:?}\n  the page: {:?}",
                        i as isize - 1,
                        af[0],
                        rr[0].split(F).next().unwrap_or("")
                    );
                }
            }
            return format!(
                "row {}: {} fields vs {}",
                i as isize - 1,
                af.len(),
                bf.len()
            );
        }
    }
    format!("{} rows vs {}", rr.len() - 1, cr.len() - 1)
}

/// The page's text of a step's dump.
fn page_text(step: &str) -> &str {
    step.split([F, R]).next().unwrap_or("")
}

const WRONG_OUTLINES: &[WrongAnswers] = &[
    WrongAnswers {
        why: "a list item moved over a block outside the list became the child of the item it \
              then came after",
        at: &[(787, 10), (1317, 11), (1517, 9)],
    },
    WrongAnswers {
        why: REFUSED_TAB,
        at: &[(1619, 6)],
    },
    WrongAnswers {
        why: "a code block was indented when a list item moved past it",
        at: &[(1636, 10)],
    },
];

const WRONG_PLACES: &[WrongAnswers] = &[
    WrongAnswers {
        why: "the first child of an item stood so far behind its text that it is code to others",
        at: &[(931, 16), (1406, 10), (1628, 7)],
    },
    WrongAnswers {
        why: "an item's lines without indentation became the text of the item it was put under",
        at: &[(45, 6), (230, 2), (657, 6), (1913, 5)],
    },
];

#[test]
fn selection_scripts_match_the_cpp() {
    // (One thread, the scripts in their order: the last cut and copy go on as in the C++ process.)
    set_clipboard(Some(Rc::new(MemoryClipboard::new()) as Rc<dyn Clipboard>));
    let file = std::fs::File::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/qt_selection_scripts.txt.gz"
    ))
    .unwrap();
    let reader = BufReader::new(flate2::read::GzDecoder::new(file));
    let mut scripts = 0;
    let mut steps = 0;
    let mut failures = Vec::new();
    let mut wrong = Vec::new();
    for line in reader.lines() {
        let line = line.unwrap();
        let (script, answer) = line.split_once('\t').unwrap();
        let script = hex_decode(script);
        let answer = hex_decode(answer);
        let ops: Vec<&str> = script.split(R).collect();
        let expected: Vec<&str> = answer.split(G).collect();
        let got = run(&ops);
        scripts += 1;
        steps += expected.len();
        for (k, (g, e)) in got.iter().zip(&expected).enumerate() {
            if g != e {
                let (cpp, rust) = (page_text(e), page_text(g));
                if is_listed(WRONG_OUTLINES, WRONG_PLACES, (scripts, k), cpp, rust) {
                    wrong.push((scripts, k));
                    break;
                }
                failures.push(format!(
                    "script {scripts} step {k} (after {:?}):\n  {}\n  ops: {:?}",
                    if k == 0 { "load" } else { ops[k] },
                    difference(g, e),
                    &ops[..=k.min(ops.len() - 1)]
                ));
                break;
            }
        }
    }
    assert!(scripts >= 1000, "{scripts} scripts");
    if !failures.is_empty() {
        let shown: Vec<&String> = failures.iter().take(8).collect();
        panic!(
            "{} of {scripts} scripts ({steps} steps) differ; the first:\n{}",
            failures.len(),
            shown
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join("\n\n")
        );
    }
    assert_all_met(WRONG_OUTLINES, &wrong);
    assert_all_met(WRONG_PLACES, &wrong);
}

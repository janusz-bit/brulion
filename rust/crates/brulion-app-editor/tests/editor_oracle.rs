//! The differential test of the editor's logic against the C++ (R6): generated edit scripts
//! (`tests/oracle/editor.py`) replayed by the real C++ `PageController` + `FakeEditorHost`
//! (`tests/oracle/editor.cpp`, answers in `tests/qt_editor_scripts.txt.gz`) and by this crate;
//! every step's dump — the page's and the file's bytes, the caret and the selection, the model's
//! events, every row's roles — must be the same byte for byte. The C++ prints positions in UTF-16
//! units; the Rust converts its byte offsets with `brulion-text-offsets` before comparing, so the
//! mapping between the two is checked at every step. [`WRONG_OUTLINES`] and [`WRONG_PLACES`] list
//! where the C++ was wrong.

mod oracle_common;

use std::io::{BufRead, BufReader};
use std::rc::Rc;

use brulion_app_editor::controller::PageController;
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::{EditorHost, HostEvent};
use brulion_app_editor::model::{BlockListModel, ModelEvent};
use brulion_markdown::Value;
use brulion_text_offsets::utf16_offset;
use oracle_common::{LEFT_OPEN, WrongAnswers, assert_all_met, is_listed};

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

fn b(v: bool) -> &'static str {
    if v { "1" } else { "0" }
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

const I: &str = "\u{1c}";
const J: &str = "\u{1b}";
const K: &str = "\u{1a}";

fn value_text(v: Option<&Value>) -> String {
    match v {
        Some(Value::Bool(b)) => b.then_some("1").unwrap_or("0").to_owned(),
        Some(Value::StringList(l)) => l.join(K),
        Some(Value::List(l)) => l.iter().map(Value::to_qstring).collect::<Vec<_>>().join(K),
        Some(v) => v.to_qstring(),
        None => String::new(),
    }
}

fn extra_fields(m: &BlockListModel, r: usize) -> Vec<String> {
    let d = m.row(r).unwrap();
    let mut out = Vec::new();
    out.push(
        d.calc_results
            .iter()
            .map(|c| {
                [
                    c.line.to_string(),
                    c.value.clone(),
                    c.error.clone(),
                    c.assigned.clone(),
                    c.label.clone(),
                ]
                .join(J)
            })
            .collect::<Vec<_>>()
            .join(I),
    );
    out.push(match &d.table_data {
        None => String::new(),
        Some(t) => [
            t.header.join(K),
            t.header_html.join(K),
            t.header_lines.to_string(),
            t.aligns.join(K),
            t.rows
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|c| {
                            [
                                c.text.as_str(),
                                &c.display,
                                &c.html,
                                &c.plain,
                                &c.error,
                                b(c.formula),
                            ]
                            .join(K)
                        })
                        .collect::<Vec<_>>()
                        .join(J)
                })
                .collect::<Vec<_>>()
                .join(J),
            t.filters.join(K),
            b(t.filtering).to_owned(),
            t.shown.iter().map(|v| b(*v)).collect::<Vec<_>>().join(K),
            t.shown_count.to_string(),
        ]
        .join(I),
    });
    out.push(
        d.properties
            .iter()
            .map(|p| {
                let q = &p.property;
                [
                    q.key.clone(),
                    q.value.clone(),
                    q.kind.clone(),
                    q.source.clone(),
                    q.items.join(K),
                    b(q.empty).into(),
                    b(q.editable).into(),
                    b(q.multiline).into(),
                    b(q.link_date).into(),
                    p.html.clone(),
                    p.items_html.join(K),
                ]
                .join(J)
            })
            .collect::<Vec<_>>()
            .join(I),
    );
    out.push(match &d.properties_info {
        None => String::new(),
        Some(i) => [
            i.source.clone(),
            b(i.editable).into(),
            i.problem.clone(),
            b(i.can_add).into(),
        ]
        .join(J),
    });
    out.push(match &d.query {
        None => String::new(),
        Some(q) => [
            q.source.clone(),
            q.filters
                .iter()
                .map(|f| [f.key.as_str(), &f.value, b(f.negated)].join(J))
                .collect::<Vec<_>>()
                .join(I),
            q.terms.join(K),
            q.view.clone(),
        ]
        .join(J),
    });
    out.push(
        d.margin_ticks
            .iter()
            .map(|t| {
                [
                    brulion_app_editor::blockmargin::margin_tick_kind_name(t.kind).to_owned(),
                    t.label.clone(),
                    t.description.clone(),
                    t.link.clone(),
                    b(t.alarm).into(),
                ]
                .join(J)
            })
            .collect::<Vec<_>>()
            .join(I),
    );
    out.push(b(d.only_embeds).into());
    out.push(
        d.embeds
            .iter()
            .map(|e| {
                [
                    "target", "alt", "image", "name", "path", "drawing", "width", "height",
                ]
                .iter()
                .map(|k| value_text(e.get(*k)))
                .collect::<Vec<_>>()
                .join(J)
            })
            .collect::<Vec<_>>()
            .join(I),
    );
    out
}

fn dump(page: &PageController, host: &FakeEditorHost, events: &[String]) -> String {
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
        let mut f = f;
        f.extend(extra_fields(m, r));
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

/// Runs one script; every step's dump.
fn run(ops: &[&str]) -> Vec<String> {
    let host = Rc::new(FakeEditorHost::new());
    host.set_file(PATH, ops[0]);
    host.set_file(
        "Inna.md",
        "- Blok z innej strony #inne ^inny1\n- Drugi blok\n",
    );
    let mut page = PageController::new();
    page.set_now("2026-10-15 10:00");
    page.set_save_delay(0);
    page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
    page.set_path(PATH);
    pump(&mut page, &host);
    page.take_model_events();
    let mut steps = vec![dump(&page, &host, &[])];
    for op in &ops[1..] {
        let o: Vec<&str> = op.split(F).collect();
        let n = |i: usize| -> i64 { o.get(i).and_then(|v| v.parse().ok()).unwrap_or(0) };
        let s = |i: usize| -> &str { o.get(i).copied().unwrap_or("") };
        let row = |i: usize| -> isize { n(i) as isize };
        let edit = |page: &PageController, r: isize| -> String {
            if r < 0 {
                String::new()
            } else {
                page.blocks().edit_text_at(r as usize)
            }
        };
        let mut recorded: Vec<ModelEvent> = Vec::new();
        match o[0] {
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
                // (The C++ host tells the editor at once: fileChanged is a direct signal.)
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
        recorded.extend(page.take_model_events());
        // (The host's queued index change: the rows follow it, not recorded.)
        pump(&mut page, &host);
        page.take_model_events();
        let events: Vec<String> = recorded.iter().filter_map(event_text).collect();
        steps.push(dump(&page, &host, &events));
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
                        "row {} (0 = the page), field {j}:\n  rust: {x:?}\n  c++:  {y:?}",
                        i as isize - 1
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

/// `BlockListModel::replaceContent` emits `dataChanged(k, k)` for each changed-in-place
/// frontmatter block by iterating a `QSet<int>`, whose order varies with Qt's per-process hash
/// seed (`C1-1:*;C0-0:*` vs `C0-0:*;C1-1:*`). Sort contiguous runs of single-row all-role
/// `dataChanged` events in the header's event field (field 19) before comparing.
fn is_single_row_all_roles(ev: &str) -> bool {
    let Some(range) = ev.strip_prefix('C').and_then(|t| t.strip_suffix(":*")) else {
        return false;
    };
    let Some((a, b)) = range.split_once('-') else {
        return false;
    };
    !a.is_empty() && a == b && a.bytes().all(|c| c.is_ascii_digit())
}

fn canonicalize_step(step: &str) -> String {
    let (head, rest) = match step.split_once(R) {
        Some((h, r)) => (h, Some(r)),
        None => (step, None),
    };
    let fields: Vec<&str> = head.split(F).collect();
    if fields.len() <= 19 || fields[19].is_empty() {
        return step.to_owned();
    }
    let mut events: Vec<&str> = fields[19].split(';').collect();
    let mut i = 0;
    let mut changed = false;
    while i < events.len() {
        if is_single_row_all_roles(events[i]) {
            let start = i;
            while i < events.len() && is_single_row_all_roles(events[i]) {
                i += 1;
            }
            if i - start > 1 {
                events[start..i].sort_unstable();
                changed = true;
            }
        } else {
            i += 1;
        }
    }
    if !changed {
        return step.to_owned();
    }
    let joined_events = events.join(";");
    let sep = F.to_string();
    let new_head = fields
        .iter()
        .enumerate()
        .map(
            |(idx, &f)| {
                if idx == 19 { joined_events.as_str() } else { f }
            },
        )
        .collect::<Vec<_>>()
        .join(&sep);
    match rest {
        Some(r) => format!("{new_head}{R}{r}"),
        None => new_head,
    }
}

/// The page's text of a step's dump.
fn page_text(step: &str) -> &str {
    step.split([F, R]).next().unwrap_or("")
}

const WRONG_OUTLINES: &[WrongAnswers] = &[
    WrongAnswers {
        why: "a list item moved over a block outside the list took the deeper indented list there \
              as its children",
        at: &[
            (79, 20),
            (464, 12),
            (806, 6),
            (1485, 3),
            (1869, 14),
            (2016, 16),
            (2269, 24),
            (2323, 13),
            (2384, 4),
        ],
    },
    WrongAnswers {
        why: "a list item moved over a block outside the list became the child of the item it \
              then came after",
        at: &[(710, 10), (915, 12), (990, 2), (1565, 10), (2362, 20)],
    },
    WrongAnswers {
        why: "a block that Tab made a list item took the deeper indented list after it as its \
              children",
        at: &[(185, 3), (1229, 13), (1774, 15), (1925, 1), (2084, 11)],
    },
    WrongAnswers {
        why: LEFT_OPEN,
        at: &[(962, 22)],
    },
];

const WRONG_PLACES: &[WrongAnswers] = &[
    WrongAnswers {
        why: "the first child of an item stood so far behind its text that it is code to others",
        at: &[(140, 13), (254, 23), (442, 4), (1831, 9), (1967, 5)],
    },
    WrongAnswers {
        why: "an item's lines without indentation became the text of the item it was put under",
        at: &[
            (265, 5),
            (485, 9),
            (1023, 4),
            (1433, 10),
            (1636, 22),
            (1892, 13),
            (2168, 3),
            (2235, 20),
        ],
    },
];

#[test]
fn edit_scripts_match_the_cpp() {
    let file = std::fs::File::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/qt_editor_scripts.txt.gz"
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
            let gc = canonicalize_step(g);
            let ec = canonicalize_step(e);
            if gc != ec {
                let (cpp, rust) = (page_text(e), page_text(g));
                if is_listed(WRONG_OUTLINES, WRONG_PLACES, (scripts, k), cpp, rust) {
                    wrong.push((scripts, k));
                    break;
                }
                failures.push(format!(
                    "script {scripts} step {k} (after {:?}):\n  {}\n  ops: {:?}",
                    if k == 0 { "load" } else { ops[k] },
                    difference(&gc, &ec),
                    &ops[..=k.min(ops.len() - 1)]
                ));
                break;
            }
        }
    }
    assert!(scripts >= 2000, "{scripts} scripts");
    if !failures.is_empty() {
        let shown: Vec<&String> = failures.iter().take(5).collect();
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

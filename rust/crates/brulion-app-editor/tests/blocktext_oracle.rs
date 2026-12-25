//! The differential test: every input of `qt_blocktext.txt.gz` (written by `oracle/blocktext.py`
//! from what the C++ blocktext and blockmargin answered: generated notes' blocks — shapes, edits,
//! fences, embeds, transclusions, properties, queries, margin ticks, headings —, completion
//! triggers at every position, line endings of edited text, source edits, token insertion, token
//! chips at every range, slash filters, table cells, text deltas) gives the same answer here, byte
//! for byte, in the format `oracle/blocktext.cpp` writes. Positions are printed in UTF-16 units and
//! in bytes, so the mapping is checked too. [`FLAT_CODE`] lists where the C++ was wrong. Set
//! BRULION_BLOCKTEXT_DUMP to a folder to have the answers that differ written there
//! (`NNNN-cpp.txt`, `NNNN-rust.txt`).

use std::io::Read;

use brulion_app_editor::blockmargin::{english, margin_tick_kind_name, margin_ticks_of};
use brulion_app_editor::blocktext::*;
use brulion_dates::UiLocale;
use brulion_markdown::{BlockDocument, Value, VaultConfig as MdConfig, qt_number};
use brulion_text_offsets::{utf8_offset, utf16_len};

const F: &str = "\u{1f}";
const R: &str = "\u{1e}";
const G: &str = "\u{1d}";
const L: &str = "\u{1c}";

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn b(v: bool) -> &'static str {
    if v { "1" } else { "0" }
}

/// A byte position of `text` as "<UTF-16 units>/<bytes>".
fn pos(text: &str, p: usize) -> String {
    format!("{}/{p}", utf16_len(&text[..p]))
}

/// A length (bytes) at the end of `text`.
fn tail_len(text: &str, len: usize) -> String {
    format!("{}/{len}", utf16_len(&text[text.len() - len..]))
}

/// A UTF-16 position of `text` in bytes; past the end by as many bytes as units.
fn bytes_at(text: &str, units: usize) -> usize {
    let len = utf16_len(text);
    if units > len {
        text.len() + (units - len)
    } else {
        utf8_offset(text, units)
    }
}

fn value(v: &Value) -> String {
    match v {
        Value::Null => "n".into(),
        Value::String(s) => format!("s:{s}"),
        Value::Int(i) => format!("i:{i}"),
        Value::Double(d) => format!("d:{}", qt_number(*d)),
        Value::Bool(v) => format!("b:{}", b(*v)),
        Value::StringList(l) => format!("l:{}", l.join("\u{1b}")),
        Value::List(_) => "?QVariantList".into(),
        Value::Map(_) => "?QVariantMap".into(),
        Value::Date(_) => "?QDate".into(),
        Value::DateTime(_) => "?QDateTime".into(),
    }
}

fn fence_text(body: &str) -> String {
    let Some(f) = parse_fence(body) else {
        return "-".into();
    };
    [
        f.open_line.clone(),
        f.close_line.clone(),
        f.lang.clone(),
        f.inner.clone(),
        f.after.clone(),
        pos(body, f.inner_offset),
        f.marker.to_string(),
        f.length.to_string(),
        b(f.closed).into(),
        b(f.only_metadata_after).into(),
    ]
    .join(G)
}

fn embeds_text(body: &str) -> String {
    embeds_of(body)
        .iter()
        .map(|e| [e.target.as_str(), &e.alt, b(e.image), b(e.web), &e.fragment].join(G))
        .collect::<Vec<_>>()
        .join(L)
}

fn transclusions_text(body: &str) -> String {
    transclusions_of(body)
        .iter()
        .map(|t| {
            let kind = match t.kind {
                TransclusionKind::Page => "0",
                TransclusionKind::Heading => "1",
                TransclusionKind::Block => "2",
            };
            [
                kind,
                &t.target,
                &t.heading,
                &t.block_id,
                &t.display,
                b(t.block_ref),
            ]
            .join(G)
        })
        .collect::<Vec<_>>()
        .join(L)
}

fn properties_text(body: &str) -> String {
    let props: Vec<String> = frontmatter_properties(body)
        .iter()
        .map(|p| {
            [
                p.key.clone(),
                p.value.clone(),
                p.kind.clone(),
                p.source.clone(),
                value(&p.raw),
                p.items.join("\u{1b}"),
                b(p.empty).into(),
                b(p.editable).into(),
                b(p.multiline).into(),
                b(p.link_date).into(),
            ]
            .join(G)
        })
        .collect();
    let info = frontmatter_properties_info(body).map_or_else(
        || "-".to_owned(),
        |i| [i.source.as_str(), b(i.editable), &i.problem, b(i.can_add)].join(G),
    );
    format!(
        "{}{F}{info}{F}{}",
        props.join(L),
        b(only_note_mode_key(body))
    )
}

fn query_text(source: &str) -> String {
    let q = query_info(source, |_| false);
    let filters: Vec<String> = q
        .filters
        .iter()
        .map(|f| [f.key.as_str(), &f.value, b(f.negated)].join(G))
        .collect();
    format!("{}{F}{}", filters.join(L), q.terms.join(L))
}

fn doc_text(content: &str, extra: &str) -> String {
    let doc = BlockDocument::new(content);
    let today = jiff::civil::date(2026, 10, 14);
    let mut records = Vec::new();
    for i in 0..doc.count() {
        let e = doc.at(i);
        let s = shape_of(e);
        let ticks: Vec<String> = margin_ticks_of(e, &s, Some(today), UiLocale::Polish, &english)
            .iter()
            .map(|t| {
                [
                    margin_tick_kind_name(t.kind),
                    &t.label,
                    &t.description,
                    &t.link,
                    b(t.alarm),
                ]
                .join(G)
            })
            .collect();
        let fields = [
            kind_name(e.kind).to_owned(),
            e.body.clone(),
            view_name(s.view).to_owned(),
            s.heading_level.to_string(),
            s.lang.clone(),
            pos(&e.body, s.edit_offset),
            tail_len(&e.body, s.edit_suffix),
            s.edit_text.clone(),
            task_status_name(s.task).to_owned(),
            s.callout_type.clone(),
            b(s.callout_folded).to_owned(),
            plain_text_of(e, 80),
            plain_text_of(e, 12),
            without_task_marker(e),
            body_with_edit_text(e, &format!("{}ż", s.edit_text)),
            body_with_edit_text(e, &format!("ą\n```\n{}", s.edit_text)),
            body_with_edit_text(e, &format!("{}\n~~~~", s.edit_text)),
            body_with_edit_text(e, extra),
            lone_fence_closed(e),
            b(lone_fence_runs_on(&doc, i)).to_owned(),
            b(has_filing_date(&e.body)).to_owned(),
            fence_text(&e.body),
            missing_closing_fence(&e.body),
            embeds_text(&e.body),
            transclusions_text(&e.body),
            b(only_embeds(&e.body, false)).to_owned(),
            b(only_embeds(&e.body, true)).to_owned(),
            properties_text(&e.body),
            query_text(&e.body),
            ticks.join(L),
            table_cell_lines(&e.body).join(L),
            retarget_web_picture(
                &e.body,
                "https://example.com/a.png",
                "assets/Mój kot (1).png",
            ),
        ];
        records.push(fields.join(F));
    }
    let (headings, rows) = document_headings_with_rows(&doc);
    let headings: Vec<String> = headings
        .iter()
        .map(|h| [h.level.to_string(), h.text.clone(), h.line.to_string()].join(G))
        .collect();
    let rows: Vec<String> = rows.iter().map(usize::to_string).collect();
    records.push(format!("{}{F}{}", headings.join(L), rows.join(L)));
    records.join(R)
}

fn boundaries(s: &str) -> impl Iterator<Item = usize> + '_ {
    s.char_indices().map(|(i, _)| i).chain([s.len()])
}

fn triggers_text(text: &str) -> String {
    let mut out = Vec::new();
    for p in boundaries(text) {
        let Some(t) = completion_trigger_at(text, p) else {
            continue;
        };
        out.push(
            [
                pos(text, p),
                t.mode,
                t.filter,
                pos(text, t.from),
                pos(text, t.to),
                t.token,
                t.closing,
            ]
            .join(F),
        );
    }
    out.join(R)
}

const CHIP_STARTS: &str = "📅📆🗓⏳⌛🛫➕✅❌⏰(🔁🔺⏫🔼🔽⏬[SD";

fn chips_text(body: &str) -> String {
    let config = MdConfig::default();
    let mut out = Vec::new();
    let mut offsets = vec![0];
    if let Some(space) = body.find(' ') {
        offsets.push(space + 1);
    }
    for k in offsets {
        let k16 = utf16_len(&body[..k]);
        for (s, c) in body[k..].char_indices().map(|(i, c)| (k + i, c)) {
            if !CHIP_STARTS.contains(c) {
                continue;
            }
            let s16 = utf16_len(&body[..s]);
            for e in boundaries(body).filter(|&e| e > s) {
                let e16 = utf16_len(&body[..e]);
                if e16 > s16 + 40 {
                    break;
                }
                for scheme in ["date", "reminder", "recur", "prio", "day"] {
                    let url = format!("{scheme}:{}-{}", s16 - k16, e16 - k16);
                    let Some(m) = token_chip(body, &url, k, true, &config) else {
                        continue;
                    };
                    let opt = |v: &Option<String>| v.clone().unwrap_or_else(|| "~".into());
                    let token_ref = m.token_ref.as_ref().map_or_else(
                        || "~".to_owned(),
                        |r| {
                            [
                                (r.kind as i32).to_string(),
                                r.value.clone(),
                                r.ordinal.to_string(),
                                r.default_time
                                    .map(brulion_dates::clock_time)
                                    .unwrap_or_default(),
                            ]
                            .join(G)
                        },
                    );
                    out.push(
                        [
                            url,
                            k16.to_string(),
                            pos(body, m.from),
                            pos(body, m.to),
                            m.kind.clone(),
                            opt(&m.at),
                            opt(&m.date),
                            opt(&m.time),
                            b(m.alarm).into(),
                            m.rule.clone(),
                            m.priority.clone(),
                            b(m.logseq).into(),
                            b(m.is_task).into(),
                            opt(&m.target),
                            token_ref,
                        ]
                        .join(F),
                    );
                }
            }
        }
    }
    out.join(R)
}

fn source_edit_text(
    original: &str,
    from16: usize,
    removed16: usize,
    inserted: &str,
    eol: &str,
) -> String {
    let shown = shown_text(original);
    let from = bytes_at(&shown, from16);
    let to = bytes_at(&shown, from16 + removed16);
    let Some(edit) = source_edit_of(original, from, to - from, inserted, eol) else {
        return "-".into();
    };
    let removed = &original[edit.from..edit.from + edit.removed];
    let result = format!(
        "{}{}{}",
        &original[..edit.from],
        edit.inserted,
        &original[edit.from + edit.removed..]
    );
    format!(
        "{}{F}{}/{}{F}{}{F}{result}",
        pos(original, edit.from),
        utf16_len(removed),
        removed.len(),
        edit.inserted
    )
}

fn slash_text(filter: &str) -> String {
    let none: &[&str] = &[];
    let ids: Vec<&str> = filter_slash_commands(filter, none)
        .iter()
        .map(|c| c.id)
        .collect();
    let rank = |r: Option<usize>| r.map_or(-1, |r| r as i64).to_string();
    let ranks: Vec<String> = slash_commands()
        .iter()
        .map(|c| {
            format!(
                "{}{G}{}",
                rank(slash_command_rank(c, filter)),
                rank(slash_match_rank(c.name_en, filter))
            )
        })
        .collect();
    format!("{}{F}{}", ids.join(L), ranks.join(L))
}

fn answer(mode: &str, input: &str) -> String {
    let f: Vec<&str> = input.split(F).collect();
    let at = |i: usize| f.get(i).copied().unwrap_or("");
    let number = |i: usize| -> usize { at(i).parse().expect("a number") };
    match mode {
        "doc" => doc_text(at(0), at(1)),
        "trig" => triggers_text(input),
        "rle" => format!(
            "{}{F}{}",
            restore_line_endings(at(0), at(1), at(2)),
            shown_text(at(0))
        ),
        "sedit" => source_edit_text(at(0), number(1), number(2), at(3), at(4)),
        "insert" => {
            let (out, cursor) = insert_token_at(at(0), bytes_at(at(0), number(1)), at(2));
            format!("{out}{F}{}", pos(&out, cursor))
        }
        "chip" => chips_text(input),
        "query" => query_text(input),
        "fm" => properties_text(input),
        "retarget" => retarget_web_picture(at(0), at(1), at(2)),
        "slash" => slash_text(input),
        "cell" => table_cell_lines(input).join(L),
        "delta" => {
            let d = TextDelta::between(at(0), at(1));
            format!("{}{F}{}{F}{}", pos(at(0), d.from), d.removed, d.inserted)
        }
        _ => "?".into(),
    }
}

/// The inputs whose answers differ: the C++ showed code in a list item without the indentation it
/// has behind the line that opens it, where that line stands before the item's text or a tab goes
/// past the column of the text.
const FLAT_CODE: &[usize] = &[79, 135, 442, 574, 641, 1062, 1223, 1365];

/// An answer without the blanks its lines begin with.
fn flat(answer: &str) -> Vec<&str> {
    let lines = answer.split('\n');
    lines.map(|l| l.trim_start_matches([' ', '\t'])).collect()
}

#[test]
fn blocktext_answers_as_the_cpp() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/qt_blocktext.txt.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).expect("the fixture"))
        .read_to_string(&mut text)
        .expect("gzip");
    let dump = std::env::var("BRULION_BLOCKTEXT_DUMP").ok();
    let mut inputs = 0;
    let mut differ = Vec::new();
    let mut flat_code = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let mut parts = line.split('\t');
        let (mode, input, expected) = (
            parts.next().expect("mode"),
            parts.next().expect("input"),
            parts.next().expect("answer"),
        );
        let input = String::from_utf8(unhex(input)).expect("UTF-8 input");
        let expected = String::from_utf8(unhex(expected)).expect("UTF-8 answer");
        let got = answer(mode, &input);
        inputs += 1;
        let is_flat = got.len() > expected.len() && flat(&got) == flat(&expected);
        if is_flat && FLAT_CODE.contains(&n) {
            flat_code.push(n);
        } else if got != expected {
            if let Some(dir) = &dump {
                std::fs::create_dir_all(dir).expect("the dump folder");
                std::fs::write(format!("{dir}/{n:04}-cpp.txt"), &expected).expect("dump");
                std::fs::write(format!("{dir}/{n:04}-rust.txt"), &got).expect("dump");
                std::fs::write(format!("{dir}/{n:04}-input.txt"), &input).expect("dump");
            }
            differ.push(format!("{n} {mode} {input:?}"));
        }
    }
    assert!(inputs >= 3000, "{inputs} inputs");
    assert!(
        differ.is_empty(),
        "{} of {inputs} answers differ:\n{}",
        differ.len(),
        differ
            .iter()
            .take(30)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert_eq!(flat_code, FLAT_CODE, "a listed answer no longer differs");
}

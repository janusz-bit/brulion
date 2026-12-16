//! The differential test against the C++ module: every session of `qt_oracle.txt.gz` (written by
//! `oracle/generate.py` from what `oracle/oracle.cpp` answered: generated notebooks, query views
//! and bases with the edits of what they show, `.base` write-backs, summaries, row edits and
//! query-text options, run in Europe/Warsaw) is run here and its dump must equal the C++'s byte
//! for byte.
//!
//! BRULION_VIEWS_ORACLE_VERBOSE=1 prints every differing item, not only the first ones;
//! BRULION_VIEWS_ORACLE_FILE=<path> runs another fixture (e.g. of other seeds).

use std::io::Read;
use std::rc::Rc;

use brulion_dataview::English;
use brulion_index::indexcache::FileStat;
use brulion_index::query::{MAX_QUERY_LIMIT, Query, QueryOptions, QueryView, parse_query};
use brulion_index::{VaultConfig, VaultIndex, run_query};
use brulion_markdown::Value;
use brulion_util::strings::utf16_cmp;
use brulion_views::*;
use jiff::civil::{Date, DateTime, Weekday};
use jiff::tz::TimeZone;

const F: char = '\u{1f}';
const R: char = '\u{1e}';
const I: char = '\u{1d}';
const J: char = '\u{1c}';

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn zone() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("zone")
}

fn b(v: bool) -> &'static str {
    if v { "1" } else { "0" }
}

fn opt(v: Option<usize>) -> String {
    v.map_or("-1".to_owned(), |v| v.to_string())
}

fn enc(v: &Value) -> String {
    match v {
        Value::Null => "N".to_owned(),
        Value::String(s) => format!("s{s}"),
        Value::Double(d) => format!("n{}", brulion_qt::number_g(*d, 17)),
        Value::Bool(x) => format!("b{}", b(*x)),
        Value::StringList(l) => format!("l{}", l.join(&I.to_string())),
        Value::Int(n) => format!("i{n}"),
        _ => "?".to_owned(),
    }
}

fn dec(s: &str) -> Value {
    let Some(first) = s.chars().next() else {
        return Value::Null;
    };
    let rest = &s[first.len_utf8()..];
    match first {
        's' => Value::String(rest.to_owned()),
        'n' => Value::Double(brulion_qt::to_double(rest).unwrap_or(0.0)),
        'b' => Value::Bool(rest == "1"),
        'l' if rest.is_empty() => Value::StringList(Vec::new()),
        'l' => Value::StringList(rest.split(I).map(str::to_owned).collect()),
        _ => Value::Null,
    }
}

fn date(d: Option<Date>) -> String {
    d.map(brulion_dates::iso_date).unwrap_or_default()
}

fn parse_date(s: &str) -> Option<Date> {
    let (y, m, d) = brulion_qt::date_from_iso(s)?;
    Date::new(y as i16, m as i8, d as i8).ok()
}

fn dump_view(v: &ViewResult) -> String {
    let mut out = vec![format!(
        "K{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}",
        view_kind_name(v.kind),
        v.rows_type as i32,
        v.total,
        b(v.limited),
        v.notice,
        v.group_kind,
        v.group_property,
        opt(v.group_column),
        opt(v.date_column),
        date(v.month)
    )];
    for c in &v.columns {
        out.push(format!(
            "C{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}",
            c.id,
            c.label,
            c.kind as i32,
            c.property,
            c.type_name,
            b(c.editable),
            c.summary,
            c.summary_label,
            c.summary_text,
            c.sort_key
        ));
    }
    for r in &v.rows {
        let mut s = format!(
            "R{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}",
            r.path,
            opt(r.block),
            r.line,
            r.own_end_line,
            r.task.as_ref().map_or("-", |t| t.text.as_str()),
            r.title,
            r.cover,
            r.cover_kind,
            date(r.date),
            opt(r.group)
        );
        for c in &r.cells {
            s += &format!(
                "\n  {}{F}{}{F}{}{F}{}{}{F}{}",
                c.markdown,
                c.text,
                enc(&c.value),
                b(c.empty),
                b(c.error),
                c.target
            );
        }
        out.push(s);
    }
    for g in &v.groups {
        let rows: Vec<String> = g.rows.iter().map(usize::to_string).collect();
        out.push(format!(
            "G{}{F}{}{F}{}{F}{}{F}{}{F}{}",
            g.key,
            g.label,
            g.value,
            rows.join(","),
            g.summary_texts.join(&J.to_string()),
            b(g.droppable)
        ));
    }
    let n = &v.new_row;
    let props: Vec<String> = n
        .properties
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    out.push(format!(
        "W{}{}{F}{}{F}{}{F}{}{F}{}",
        b(n.possible),
        b(n.task),
        n.folder,
        n.tags.join(&J.to_string()),
        props.join(&J.to_string()),
        n.task_page
    ));
    out.join("\n")
}

fn dump_edit(e: &RowEdit) -> String {
    format!(
        "{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}",
        e.field as i32,
        e.key,
        enc(&e.value),
        e.type_name,
        b(e.block_row),
        e.line,
        e.own_end_line
    )
}

fn dump_outcome(o: &EditOutcome) -> String {
    format!("{}{F}{}{F}{}", b(o.changed), o.error, o.content)
}

fn view_edits(v: &ViewResult, index: &VaultIndex, today: Date) -> String {
    let mut out = Vec::new();
    let content = |path: &str| {
        index
            .content(path)
            .map(|c| c.to_string())
            .unwrap_or_default()
    };
    for row in v.rows.iter().take(8) {
        for g in 0..v.groups.len().min(8) {
            match move_edit(v, row, row.group, g) {
                None => out.push("m-".to_owned()),
                Some(e) => out.push(format!(
                    "m{}\n{}",
                    dump_edit(&e),
                    dump_outcome(&apply_row_edit(&content(&row.path), &e, today, &English))
                )),
            }
        }
        if v.kind == ViewKind::Calendar {
            for day in [3, 17] {
                // (A base's calendar has no month: the C++'s day is invalid, no edit.)
                let edit = v.month.and_then(|m| {
                    date_edit(v, row, Date::new(m.year(), m.month(), day).expect("day"))
                });
                match edit {
                    None => out.push("d-".to_owned()),
                    Some(e) => out.push(format!(
                        "d{}\n{}",
                        dump_edit(&e),
                        dump_outcome(&apply_row_edit(&content(&row.path), &e, today, &English))
                    )),
                }
            }
        }
    }
    let day = if v.kind == ViewKind::Calendar {
        v.month.and_then(|m| brulion_dates::add_days(m, 9))
    } else {
        None
    };
    for g in -1..v.groups.len().min(8) as i64 {
        let group = usize::try_from(g).ok();
        out.push(format!("p{}", new_page_content(v, group, day)));
        let eol = if g % 2 != 0 { "\r\n" } else { "\n" };
        out.push(format!(
            "t{}",
            new_task_lines(v, "Nowe  zadanie\tżółw", group, day, eol)
        ));
    }
    out.join("\n")
}

fn view_options(f: &[&str], at: usize) -> ViewOptions {
    ViewOptions {
        current_path: f[at].to_owned(),
        today: parse_date(f[at + 1]).unwrap_or_default(),
        now: f[at + 2].parse::<DateTime>().ok(),
        month: parse_date(f[at + 3]),
        week_start: Weekday::from_monday_one_offset(f[at + 4].parse().expect("week"))
            .expect("week"),
        max_steps: f[at + 5].parse().expect("steps"),
        default_limit: f[at + 6].parse().expect("limit"),
        new_pages_folder: f[at + 7].to_owned(),
        time_zone: zone(),
        stat: Some(Rc::new(|path: &str| {
            if path.starts_with('x') {
                return None;
            }
            let bytes = path.len() as i64;
            Some(FileStat {
                size: bytes * 13,
                mtime_ms: 1_761_440_400_000 + bytes * 1_800_000,
            })
        })),
        ..ViewOptions::default()
    }
}

fn dump_base(base: &Base) -> String {
    let j = J.to_string();
    let mut out = Vec::new();
    let formulas: Vec<&str> = base.formulas.iter().map(|(n, _)| n.as_str()).collect();
    out.push(format!("F{}", formulas.join(&j)));
    let summaries: Vec<&str> = base.summaries.iter().map(|(n, _)| n.as_str()).collect();
    out.push(format!("U{}", summaries.join(&j)));
    let mut names: Vec<String> = base
        .display_names
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    names.sort_by(|a, b| utf16_cmp(a, b));
    out.push(format!("D{}", names.join(&j)));
    out.push(format!("P{}", base.problems.join(&j)));
    let arrow = |d: bool| if d { "↓" } else { "↑" };
    for v in &base.views {
        let sort: Vec<String> = v
            .sort
            .iter()
            .map(|s| format!("{}{}", s.property, arrow(s.descending)))
            .collect();
        let sums: Vec<String> = v
            .summaries
            .iter()
            .map(|(p, n)| format!("{p}={n}"))
            .collect();
        out.push(format!(
            "V{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}{F}{}",
            v.type_name,
            view_kind_name(v.kind),
            v.name,
            b(v.filters.is_some()),
            v.order.join(&j),
            sort.join(&j),
            v.group_by.as_ref().map_or("-".to_owned(), |g| format!(
                "{}{}",
                g.property,
                arrow(g.descending)
            )),
            v.group_order
                .as_ref()
                .map_or("-".to_owned(), |g| g.join(&j)),
            v.limit,
            sums.join(&j),
            v.image,
            v.notice
        ));
    }
    out.join("\n")
}

fn query_view(index: &VaultIndex, o: &ViewOptions, q: &Query) -> String {
    let qo = QueryOptions {
        current_path: o.current_path.clone(),
        now: o.now.map(|n| n.time()),
        default_limit: if q.view == QueryView::Calendar {
            MAX_QUERY_LIMIT
        } else {
            o.default_limit
        },
    };
    let r = run_query(q, index, o.today, o.week_start, &qo);
    match build_query_view(q, &r, index, o) {
        Err(e) => format!("ERR {e}"),
        Ok(v) => format!(
            "{}\n{}\nc{}",
            dump_view(&v),
            view_edits(&v, index, o.today),
            column_names(q, &v).join(&J.to_string())
        ),
    }
}

fn session(script: &str) -> String {
    let mut index = VaultIndex::new(VaultConfig::default());
    index.set_time_zone(zone());
    let mut out = Vec::new();
    for record in script.split(R) {
        let f: Vec<&str> = record.split(F).collect();
        match f[0] {
            "N" => index.update(f[1], f[2]),
            "V" => {
                let o = view_options(&f, 1);
                out.push(match parse_query(f[9]) {
                    Err(e) => format!("PERR {}", e.english()),
                    Ok(q) => query_view(&index, &o, &q),
                });
            }
            "B" => {
                let o = view_options(&f, 1);
                out.push(match parse_base(f[10], &English) {
                    Err(e) => format!("PERR {e}"),
                    Ok(base) => {
                        let view = f[9].parse().expect("view");
                        let mut s = dump_base(&base) + "\n";
                        match run_base(&base, view, &index, &o) {
                            Err(e) => s += &format!("ERR {e}"),
                            Ok(v) => {
                                s += &dump_view(&v);
                                s.push('\n');
                                s += &view_edits(&v, &index, o.today);
                            }
                        }
                        s
                    }
                });
            }
            "W" => {
                let view: usize = f[3].parse().expect("view");
                let items: Vec<String> = if f[4].is_empty() {
                    Vec::new()
                } else {
                    f[4].split(I).map(str::to_owned).collect()
                };
                let r = if f[1] == "O" {
                    set_base_view_order(f[2], view, &items)
                } else {
                    let sort: Vec<BaseSort> = items
                        .iter()
                        .map(|i| BaseSort {
                            property: i[..i.len() - 1].to_owned(),
                            descending: i.ends_with('D'),
                        })
                        .collect();
                    set_base_view_sort(f[2], view, &sort)
                };
                out.push(r.map_or("NONE".to_owned(), |r| format!("Y{r}")));
            }
            "S" => {
                let values: Vec<Value> = if f[2].is_empty() {
                    Vec::new()
                } else {
                    f[2].split(J).map(dec).collect()
                };
                out.push(summarize(f[1], &values, &English, &zone()));
            }
            "E" => {
                let field = match f[2] {
                    "0" => EditField::Property,
                    "1" => EditField::Status,
                    "2" => EditField::Priority,
                    _ => EditField::TaskDate,
                };
                let e = RowEdit {
                    field,
                    key: f[3].to_owned(),
                    value: dec(f[4]),
                    type_name: f[5].to_owned(),
                    block_row: f[6] == "1",
                    line: f[7].parse().expect("line"),
                    own_end_line: f[8].parse().expect("line"),
                };
                let today = parse_date(f[9]).expect("today");
                out.push(dump_outcome(&apply_row_edit(f[1], &e, today, &English)));
            }
            "O" => out.push(set_query_option(f[1], f[2], f[3])),
            "L" => {
                let items: Vec<String> = if f[1].is_empty() {
                    Vec::new()
                } else {
                    f[1].split(I).map(str::to_owned).collect()
                };
                out.push(query_list(&items));
            }
            other => panic!("unknown record {other}"),
        }
    }
    out.join(&R.to_string())
}

/// Legacy Qt 6 `QVariant::toList()` iterated a scalar `QString` `order:` value as individual
/// `QChar`s (splitting `"status"` into `["s","t","a","t","u","s"]`), and legacy C++ fell back
/// `type: map` views to `ViewKind::Table` with `"Map views are shown as a table: Brulion has no
/// maps."`, and legacy C++ listed a note twice in a group when two list items differed only by
/// case or diacritics (`[Pilne, pilne]` gave rows `0,0`). Rust intentionally fixes all three;
/// accept those exact divergences in the frozen C++ oracle fixture while still checking every
/// other field byte-for-byte.
fn matches_ignoring_legacy_scalar_order_split(cpp: &str, rust: &str) -> bool {
    if cpp == rust {
        return true;
    }
    let cpp_lines: Vec<&str> = cpp.split('\n').collect();
    let rust_lines: Vec<&str> = rust.split('\n').collect();
    if cpp_lines.len() != rust_lines.len() {
        return false;
    }
    let sep = J.to_string();
    const LEGACY_MAP_NOTICE: &str = "Map views are shown as a table: Brulion has no maps.";
    for (cl, rl) in cpp_lines.iter().zip(rust_lines.iter()) {
        if cl == rl {
            continue;
        }
        if cl.starts_with('K') && rl.starts_with('K') {
            let cf: Vec<&str> = cl.split(F).collect();
            let rf: Vec<&str> = rl.split(F).collect();
            if cf.len() != rf.len() || cf.len() < 5 {
                return false;
            }
            if cf[0] == "Ktable"
                && rf[0] == "Kmap"
                && cf[4] == LEGACY_MAP_NOTICE
                && rf[4].is_empty()
                && cf
                    .iter()
                    .enumerate()
                    .all(|(i, v)| i == 0 || i == 4 || *v == rf[i])
            {
                continue;
            }
            return false;
        }
        if cl.starts_with('G') && rl.starts_with('G') {
            let cf: Vec<&str> = cl.split(F).collect();
            let rf: Vec<&str> = rl.split(F).collect();
            if cf.len() != rf.len() || cf.len() < 4 {
                return false;
            }
            let mut once: Vec<&str> = Vec::new();
            for r in cf[3].split(',') {
                if !once.contains(&r) {
                    once.push(r);
                }
            }
            if once.join(",") == rf[3] && cf.iter().enumerate().all(|(i, v)| i == 3 || *v == rf[i])
            {
                continue;
            }
            return false;
        }
        if !cl.starts_with('V') || !rl.starts_with('V') {
            return false;
        }
        let cf: Vec<&str> = cl.split(F).collect();
        let rf: Vec<&str> = rl.split(F).collect();
        if cf.len() != rf.len() || cf.len() < 12 {
            return false;
        }
        let is_legacy_map_view =
            cf[1] == "table" && rf[1] == "map" && cf[11] == LEGACY_MAP_NOTICE && rf[11].is_empty();
        for idx in 0..cf.len() {
            if cf[idx] == rf[idx] {
                continue;
            }
            if is_legacy_map_view && (idx == 1 || idx == 11) {
                continue;
            }
            if idx == 4 && !rf[idx].contains(J) {
                let legacy_split = rf[idx]
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .map(|c| c.to_string())
                    .collect::<Vec<_>>()
                    .join(&sep);
                if cf[idx] == legacy_split {
                    continue;
                }
            }
            return false;
        }
    }
    true
}

#[test]
fn matches_the_cpp_module() {
    let bytes = match std::env::var_os("BRULION_VIEWS_ORACLE_FILE") {
        Some(path) => std::fs::read(path).expect("fixture file"),
        None => include_bytes!("qt_oracle.txt.gz").to_vec(),
    };
    let mut text = String::new();
    flate2::read::GzDecoder::new(&bytes[..])
        .read_to_string(&mut text)
        .expect("fixture");
    let verbose = std::env::var_os("BRULION_VIEWS_ORACLE_VERBOSE").is_some();
    let (mut items, mut differing, mut shown) = (0, 0, 0);
    for (n, line) in text.lines().enumerate() {
        let (input, answer) = line.split_once('\t').expect("tab");
        let script = String::from_utf8(unhex(input)).expect("utf-8");
        let expected = String::from_utf8(unhex(answer)).expect("utf-8");
        let got = session(&script);
        let asked: Vec<&str> = script
            .split(R)
            .filter(|r| !r.starts_with("N\u{1f}"))
            .collect();
        let (e, g): (Vec<&str>, Vec<&str>) = (expected.split(R).collect(), got.split(R).collect());
        assert_eq!(e.len(), g.len(), "session {n}: items");
        for (i, (x, y)) in e.iter().zip(g.iter()).enumerate() {
            items += 1;
            if !matches_ignoring_legacy_scalar_order_split(x, y) {
                differing += 1;
                if verbose || shown < 6 {
                    shown += 1;
                    eprintln!(
                        "session {n} item {i}: {:?}\n  C++:  {x:?}\n  Rust: {y:?}",
                        asked.get(i)
                    );
                }
            }
        }
    }
    eprintln!("{items} items, {differing} differing");
    assert_eq!(differing, 0);
}

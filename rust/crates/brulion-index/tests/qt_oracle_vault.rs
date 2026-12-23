//! The differential test of the whole index: every session of `qt_oracle_vault.txt.gz` (written by
//! `oracle_vault/generate.py` from what the C++ index module did: generated vaults and sequences of
//! updates, removes, renames, config changes, batches and prepared notes) is run here, and each of
//! its dumps — everything the index shows: lists, links, backlinks, unlinked references, tags as
//! page links, task dependencies, resolution probes, suggestions, search, page properties, the
//! graph, the change log, `describe_state`, `run_query` and a `QueryCache` kept across the steps,
//! relocation plans — must hash as the C++'s (the format `oracle_vault/oracle.cpp` writes).
//!
//! BRULION_INDEX_VAULT_DUMP=<folder> writes the Rust dumps of differing steps there
//! (`NNNN-K.txt`, as the oracle's ORACLE_DUMP does) and prints the first differing line when the
//! C++ dump is in the same folder as `NNNN-K.cpp.txt`.

use std::collections::BTreeMap;
use std::io::Read;

use brulion_dates::DateSpec;
use brulion_index::access::describe_state;
use brulion_index::indexcache::content_key;
use brulion_index::query::{Query, QueryOptions, QueryResult, QueryType, parse_query};
use brulion_index::relocate::RelocationFile;
use brulion_index::{FileMove, Links, QueryCache, VaultIndex, run_query};
use brulion_markdown::{Reminder, Task, TaskStatus};
use jiff::civil::{Date, DateTime, Time, Weekday};
use sha2::{Digest, Sha256};

const F: char = '\u{1f}';
const R: char = '\u{1e}';

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn b(v: bool) -> &'static str {
    if v { "1" } else { "0" }
}

fn opt(v: Option<usize>) -> String {
    v.map_or("-1".to_owned(), |v| v.to_string())
}

fn date(d: Option<Date>) -> String {
    d.map_or("-".to_owned(), |d| {
        format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())
    })
}

fn time(t: Time) -> String {
    format!("{:02}:{:02}:{:02}", t.hour(), t.minute(), t.second())
}

fn spec(s: Option<DateSpec>) -> String {
    match s {
        None => "-".to_owned(),
        Some(s) => match s.time {
            Some(t) => format!("{}T{}", date(Some(s.date)), time(t)),
            None => date(Some(s.date)),
        },
    }
}

fn datetime(d: Option<DateTime>) -> String {
    d.map_or("-".to_owned(), |d| {
        format!("{}T{}", date(Some(d.date())), time(d.time()))
    })
}

fn status_name(s: TaskStatus) -> &'static str {
    match s {
        TaskStatus::Todo => "todo",
        TaskStatus::Doing => "doing",
        TaskStatus::Done => "done",
        TaskStatus::Cancelled => "cancelled",
        TaskStatus::Deferred => "deferred",
    }
}

fn task_text(t: &Task) -> String {
    [
        status_name(t.status).to_owned(),
        t.marker.clone(),
        t.text.clone(),
        t.line.to_string(),
        spec(t.due),
        spec(t.scheduled),
        spec(t.start),
        date(t.created),
        date(t.done_date),
        date(t.cancelled_date),
        t.recurrence.clone(),
        (t.priority as i32).to_string(),
        t.id.clone(),
        t.depends_on.join(","),
        t.clocked_seconds.to_string(),
        datetime(t.clock_start),
    ]
    .join("|")
}

fn reminder_text(r: &Reminder) -> String {
    [
        spec(Some(r.at)),
        b(r.alarm).to_owned(),
        r.recurrence.clone(),
        r.text.clone(),
        r.line.to_string(),
    ]
    .join("|")
}

fn link_text(l: &brulion_markdown::Link) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}",
        l.kind as i32, l.target, l.display, l.heading, l.block_id, l.line, l.from, l.to
    )
}

fn paths<T: AsRef<str>>(l: &[T]) -> String {
    l.iter().map(|p| p.as_ref()).collect::<Vec<_>>().join(",")
}

/// printf's `%.17g`.
fn g17(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let e = format!("{:.16e}", v);
    let (mantissa, exponent) = e.split_once('e').expect("e");
    let exponent: i32 = exponent.parse().expect("exponent");
    if !(-4..17).contains(&exponent) {
        let m = mantissa.trim_end_matches('0').trim_end_matches('.');
        return format!(
            "{m}e{}{:02}",
            if exponent < 0 { '-' } else { '+' },
            exponent.abs()
        );
    }
    let decimals = (16 - exponent).max(0) as usize;
    let s = format!("{:.*}", decimals, v);
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    }
}

#[derive(Default)]
struct Probes {
    targets: Vec<String>,
    froms: Vec<String>,
    prefixes: Vec<String>,
    searches: Vec<String>,
    folders: Vec<String>,
    ids: Vec<String>,
    value_prefixes: Vec<String>,
    moves: Vec<Vec<FileMove>>,
}

struct Session {
    probes: Probes,
    index: VaultIndex,
    caches: BTreeMap<(usize, usize), QueryCache>,
    parsed: Vec<Option<Query>>,
    /// Notifications so far (the C++'s changed() signals).
    notified: usize,
    /// The key of a canvas without its backgrounds → its file as written.
    canvases: BTreeMap<String, String>,
}

fn query_type(t: QueryType) -> i32 {
    match t {
        QueryType::Tasks => 0,
        QueryType::Blocks => 1,
        QueryType::Pages => 2,
        QueryType::Reminders => 3,
    }
}

fn query_result_text(r: &QueryResult) -> String {
    let mut out = vec![format!("total {} type {}", r.total, query_type(r.kind))];
    for i in &r.items {
        out.push(format!(
            "item {}|{}|{}|{}",
            i.path,
            opt(i.block),
            i.task.as_ref().map_or("-".to_owned(), |t| task_text(t)),
            i.reminder.as_ref().map_or("-".to_owned(), reminder_text)
        ));
    }
    for g in &r.groups {
        let items: Vec<String> = g
            .items
            .iter()
            .map(|i| format!("{}:{}", i.path, opt(i.block)))
            .collect();
        out.push(format!(
            "group {}|{}|{}|{}",
            g.key,
            g.label,
            g.value,
            items.join(",")
        ));
    }
    out.join("\n")
}

fn dump(s: &mut Session) -> String {
    let index = &s.index;
    let p = &s.probes;
    let mut out: Vec<String> = Vec::new();
    out.push(format!("notified {}", s.notified));
    out.push(format!(
        "version {} notes {} journals {}",
        index.version(),
        index.note_count(),
        index.journal_count()
    ));
    let all = index.paths();
    for path in all.iter() {
        out.push(format!("path {path}"));
    }
    let attachments = index.attachments();
    for a in attachments.iter() {
        out.push(format!("attachment {a}"));
    }
    for q in index.notes_with_queries().iter() {
        out.push(format!("querynote {q}"));
    }
    for j in index.journals().iter() {
        out.push(format!("journal {} {}", date(Some(j.date)), j.path));
    }
    for t in index.tags().iter() {
        out.push(format!(
            "tag {}|{}|{}|{}",
            t.tag,
            t.count,
            t.display,
            paths(&t.paths)
        ));
    }
    for t in index.tasks().iter() {
        out.push(format!(
            "task {}|{}|{}",
            t.path,
            t.block,
            task_text(&t.task)
        ));
    }
    for r in index.reminders().iter() {
        out.push(format!(
            "rem {}|{}|{}|{}",
            r.path,
            r.block,
            reminder_text(&r.reminder),
            r.task.as_ref().map_or("-".to_owned(), |t| t.text.clone())
        ));
    }
    for m in index.missing_pages().iter() {
        out.push(format!("missing {}|{}", m.name, paths(&m.sources)));
    }
    for t in index.running_clocks() {
        out.push(format!("running {}|{}", t.path, t.block));
    }
    let mut subjects: Vec<String> = all.iter().map(|p| p.to_string()).collect();
    subjects.extend(attachments.iter().map(|p| p.to_string()));
    for t in &p.targets {
        let page = format!("{}.md", t.trim());
        if !subjects.contains(&page) {
            subjects.push(page);
        }
    }
    for path in &subjects {
        let h = format!("@{path} ");
        for l in index.outgoing_links(path) {
            out.push(format!(
                "{h}out {}>{}",
                link_text(&l.link),
                l.target.as_deref().unwrap_or("")
            ));
        }
        for bl in index.backlinks(path) {
            out.push(format!(
                "{h}back {}|{}|{}",
                bl.path,
                opt(bl.block),
                link_text(&bl.link)
            ));
        }
        out.push(format!("{h}linksto {}", paths(&index.links_to(path))));
        for u in index.unlinked_references(path) {
            out.push(format!("{h}unlinked {}|{}|{}", u.path, u.line, u.excerpt));
        }
        out.push(format!(
            "{h}tagsnaming {}",
            index.tags_naming(path).join(",")
        ));
        for t in index.tag_references(path) {
            out.push(format!("{h}tagref {}|{}|{}", t.path, opt(t.block), t.tag));
        }
        out.push(format!("{h}tagsto {}", paths(&index.tags_to(path))));
        out.push(format!(
            "{h}linktarget {}",
            index.link_target(path, "").unwrap_or_else(|| "-".into())
        ));
        for from in &p.froms {
            out.push(format!(
                "{h}linktarget@{from} {}",
                index.link_target(path, from).unwrap_or_else(|| "-".into())
            ));
        }
        out.push(format!(
            "{h}tagtarget {}",
            index.tag_target(path).unwrap_or_else(|| "-".into())
        ));
        if let Some(note) = index.note(path) {
            for (i, block) in note.blocks.iter().enumerate() {
                if block.task.is_none() {
                    continue;
                }
                let d = index.task_dependencies(path, i);
                let deps: Vec<String> = d
                    .depends_on
                    .iter()
                    .map(|dep| {
                        let tasks: Vec<String> = dep
                            .tasks
                            .iter()
                            .map(|t| format!("{}:{}", t.path, t.block))
                            .collect();
                        format!("{}={}/{}", dep.id, tasks.join(";"), b(dep.open))
                    })
                    .collect();
                let dependents: Vec<String> = d
                    .dependents
                    .iter()
                    .map(|t| format!("{}:{}", t.path, t.block))
                    .collect();
                out.push(format!(
                    "{h}deps {i}|{}|{}|{}{}{}{}{}",
                    deps.join(","),
                    dependents.join(","),
                    b(d.blocked),
                    b(d.missing),
                    b(d.cycle),
                    b(index.is_task_blocked(path, i)),
                    b(index.is_task_blocking(path, i))
                ));
            }
            let mut ids: Vec<&String> = note.block_ids.keys().collect();
            ids.sort_by(|a, b| brulion_util::strings::utf16_cmp(a, b));
            for id in ids {
                let r = index.block_by_id(id);
                out.push(format!(
                    "{h}blockid {id} {}",
                    r.map_or("-".to_owned(), |r| format!("{}:{}", r.path, r.block))
                ));
            }
        }
    }
    let mut froms = vec![String::new()];
    froms.extend(p.froms.iter().cloned());
    for t in &p.targets {
        for from in &froms {
            out.push(format!(
                "resolve {t}@{from} {}",
                index.resolve_link(t, from).as_deref().unwrap_or("-")
            ));
            for part in 1..=4 {
                let lp = index.resolve_link_part(t, part, from);
                out.push(format!(
                    "part {t}@{from}#{part} {}",
                    lp.map_or("-".to_owned(), |lp| format!(
                        "{}|{}|{}",
                        lp.kind as i32, lp.path, lp.prefix
                    ))
                ));
            }
        }
        out.push(format!(
            "resolvetag {t} {}",
            index.resolve_tag(t).as_deref().unwrap_or("-")
        ));
    }
    for f in &p.folders {
        out.push(format!(
            "folder {f} {}",
            index.note_folder(f).unwrap_or_else(|| "-".into())
        ));
    }
    for id in &p.ids {
        let r = index.block_by_id(id);
        out.push(format!(
            "blockid {id} {}",
            r.map_or("-".to_owned(), |r| format!("{}:{}", r.path, r.block))
        ));
        out.push(format!(
            "taskid {id} {} {}",
            b(index.has_task_id(id)),
            index.tasks_with_id(id).len()
        ));
    }
    for prefix in &p.prefixes {
        for s in index.suggest_pages(prefix, 10) {
            out.push(format!(
                "suggest {prefix} {}|{}|{}",
                s.path, s.title, s.alias
            ));
        }
        for s in index.suggest_tags(prefix, 10) {
            out.push(format!(
                "suggesttag {prefix} {}|{}|{}|{}",
                s.tag,
                s.count,
                b(s.page),
                s.path.as_deref().unwrap_or("")
            ));
        }
        for r in index.suggest_blocks(prefix, 10) {
            out.push(format!("suggestblock {prefix} {}:{}", r.path, r.block));
        }
    }
    for q in &p.searches {
        for hit in index.search(q, 20) {
            out.push(format!(
                "search {q} {}|{}|{}|{}|{}|{}",
                hit.path,
                hit.title,
                g17(hit.score),
                hit.line.map_or("-1".to_owned(), |l| l.to_string()),
                hit.excerpt,
                hit.literal
            ));
        }
    }
    for k in index.property_keys().iter() {
        out.push(format!("propkey {}|{}|{}", k.key, k.count, k.type_name));
        for prefix in &p.value_prefixes {
            for v in index.property_values(&k.key, prefix, 10) {
                out.push(format!(
                    "propvalue {}@{prefix} {}|{}",
                    k.key, v.value, v.count
                ));
            }
        }
    }
    for g in 0..2 {
        let graph = index.graph(g == 1, g == 1);
        for node in &graph.nodes {
            out.push(format!(
                "node{g} {}|{}|{}|{}{}",
                node.id,
                node.title,
                node.degree,
                b(node.is_tag),
                b(node.is_missing)
            ));
        }
        for e in &graph.edges {
            out.push(format!("edge{g} {}>{}", e.source, e.target));
        }
    }
    for v in (index.version() - 24).max(0)..=index.version() {
        let c = index.changes_since(v);
        out.push(format!(
            "changes {v} {}{} {}",
            b(c.complete),
            b(c.names),
            paths(&c.notes)
        ));
    }
    for line in describe_state(index) {
        let shown = line
            .strip_prefix("canvas ")
            .and_then(|l| l.rsplit_once(' '))
            .and_then(|(path, key)| Some((path, content_key(s.canvases.get(key)?))))
            .map(|(path, key)| format!("canvas {path} {key}"));
        out.push(format!("state {}", shown.unwrap_or(line)));
    }
    let options = QueryOptions {
        current_path: p.froms.first().cloned().unwrap_or_default(),
        now: Some(Time::constant(12, 0, 0, 0)),
        ..Default::default()
    };
    let today = jiff::civil::date(2026, 10, 14);
    for (q, parsed) in s.parsed.iter().enumerate() {
        let Some(query) = parsed else {
            continue;
        };
        for w in 0..2 {
            let start = if w == 0 {
                Weekday::Monday
            } else {
                Weekday::Sunday
            };
            out.push(format!(
                "query {q}/{w}\n{}",
                query_result_text(&run_query(query, index, today, start, &options))
            ));
            let cache = s.caches.entry((q, w)).or_default();
            out.push(format!(
                "cache {q}/{w}\n{}",
                query_result_text(&cache.run(query, index, today, start, &options))
            ));
        }
    }
    for (m, moves) in p.moves.iter().enumerate() {
        let plan = index.plan_relocation(moves);
        let moved: Vec<String> = plan
            .moves()
            .iter()
            .map(|mv| format!("{}>{}", mv.from, mv.to))
            .collect();
        out.push(format!(
            "plan {m} {} {}|{}|{}",
            moved.join(","),
            plan.links(),
            plan.tags(),
            plan.queries()
        ));
        for f in plan.files() {
            let (after, backgrounds) = shown_backgrounds(&s.canvases, f, &plan.moves());
            out.push(format!(
                "planfile {m} {}|{}|{}|{}|{}|{}\n{}",
                f.path,
                f.new_path,
                f.links + backgrounds,
                f.tags,
                f.queries,
                f.query_tags,
                after
            ));
        }
    }
    out.join("\n") + "\n"
}

const BACKGROUND: &str = "\"background\"";
const HIDDEN_BACKGROUND: &str = "\"backgrounD\"";

/// A canvas as the C++ index read it: it took no link from a group's `background` (the index does
/// now, docs/SYNTAX.md section 2 "Canvases"), so the key is one no canvas knows here.
fn without_backgrounds(
    canvases: &mut BTreeMap<String, String>,
    path: &str,
    content: &str,
) -> String {
    if !brulion_canvas::is_canvas_path(path) {
        return content.to_owned();
    }
    let hidden = content.replace(BACKGROUND, HIDDEN_BACKGROUND);
    canvases.insert(content_key(&hidden).to_string(), content.to_owned());
    hidden
}

/// A planned canvas as the C++ planned it: the keys back, the groups' pictures moved (it rewrote
/// them in a canvas it planned) and counted, a node without an id named after its own bytes.
fn shown_backgrounds(
    canvases: &BTreeMap<String, String>,
    file: &RelocationFile,
    moves: &[FileMove],
) -> (String, usize) {
    let Some(written) = canvases.get(&content_key(&file.before).to_string()) else {
        return (file.after.clone(), 0);
    };
    let mut after = file.after.replace(HIDDEN_BACKGROUND, BACKGROUND);
    let read = |json: &str| brulion_canvas::read_canvas(json).expect("a canvas");
    for (hidden, shown) in read(&file.before).nodes.iter().zip(&read(written).nodes) {
        if hidden.id != shown.id {
            after = after.replace(&hidden.id, &shown.id);
        }
    }
    let mut canvas = read(&after);
    let mut moved = 0;
    for n in canvas.nodes.iter_mut().filter(|n| n.is_group()) {
        let from = brulion_util::paths::normalize(&n.background);
        let to = moves.iter().find(|m| m.from == from).or_else(|| {
            moves
                .iter()
                .find(|m| brulion_qt::eq_ignoring_case(&m.from, &from))
        });
        if let Some(m) = to {
            n.background = m.to.clone();
            moved += 1;
        }
    }
    if moved > 0 {
        after = brulion_canvas::write_canvas(&canvas);
    }
    (after, moved)
}

fn run_session(script: &str) -> Vec<String> {
    let mut s = Session {
        probes: Probes::default(),
        index: VaultIndex::default(),
        caches: BTreeMap::new(),
        parsed: Vec::new(),
        notified: 0,
        canvases: BTreeMap::new(),
    };
    let mut dumps = Vec::new();
    let mut base = 0u64;
    for record in script.split(R) {
        if record.is_empty() {
            continue;
        }
        let f: Vec<&str> = record.split(F).collect();
        let p = &mut s.probes;
        match f[0] {
            "QY" => s.parsed.push(parse_query(f[1]).ok()),
            "TG" => p.targets.push(f[1].to_owned()),
            "FR" => p.froms.push(f[1].to_owned()),
            "PF" => p.prefixes.push(f[1].to_owned()),
            "SR" => p.searches.push(f[1].to_owned()),
            "FO" => p.folders.push(f[1].to_owned()),
            "ID" => p.ids.push(f[1].to_owned()),
            "PV" => p.value_prefixes.push(f[1].to_owned()),
            "MV" => p.moves.push(
                f[1..]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|m| FileMove {
                        from: m[0].to_owned(),
                        to: m[1].to_owned(),
                    })
                    .collect(),
            ),
            "CF" => {
                let mut c = s.index.config().clone();
                c.journals_folder = f[1].to_owned();
                s.index.set_config(c);
            }
            "UP" => s
                .index
                .update(f[1], &without_backgrounds(&mut s.canvases, f[1], f[2])),
            "RM" => s.index.remove(f[1]),
            "RN" => s.index.rename(
                f[1],
                f[2],
                &without_backgrounds(&mut s.canvases, f[2], f[3]),
            ),
            "BB" => s.index.begin_batch(if f[1] == "1" {
                Links::AtEnd
            } else {
                Links::Now
            }),
            "EB" => {
                let now = s.index.end_batch(if f[1] == "1" {
                    Links::AtEnd
                } else {
                    Links::Now
                });
                s.notified += usize::from(now);
            }
            "CT" => {
                let mut c = s.index.config().clone();
                let (h, m) = f[1].split_once(':').expect("HH:mm");
                c.default_reminder_time =
                    Time::new(h.parse().expect("hour"), m.parse().expect("minute"), 0, 0)
                        .expect("time");
                s.index.set_config(c);
            }
            "PX" => {
                let mut other = s.index.config().clone();
                other.journals_folder = f[3].to_owned();
                s.index.update_prepared(
                    VaultIndex::prepare(
                        f[1],
                        &without_backgrounds(&mut s.canvases, f[1], f[2]),
                        &other,
                        &jiff::tz::TimeZone::UTC,
                    ),
                    None,
                );
            }
            "RS" => base = s.index.reserve_sequence(f[1].parse().expect("count")),
            "PR" => {
                let prepared = VaultIndex::prepare(
                    f[1],
                    &without_backgrounds(&mut s.canvases, f[1], f[2]),
                    s.index.config(),
                    &jiff::tz::TimeZone::UTC,
                );
                let seq = (f[3] != "-").then(|| base + f[3].parse::<u64>().expect("offset"));
                s.index.update_prepared(prepared, seq);
            }
            "DU" => dumps.push(dump(&mut s)),
            other => panic!("unknown record {other}"),
        }
        // The event loop's turn after each operation: the coalesced notification.
        s.notified += usize::from(s.index.take_changed());
    }
    dumps
}

/// Runs session `number` (a fixture line): the dumps compared, the differences described.
fn check_session(number: usize, line: &str, dump_dir: Option<&str>) -> (usize, Vec<String>) {
    let (script, hashes) = line.split_once('\t').expect("tab");
    let script = String::from_utf8(unhex(script)).expect("utf-8");
    let expected: Vec<&str> = hashes.split(',').filter(|h| !h.is_empty()).collect();
    let dumps = run_session(&script);
    assert_eq!(dumps.len(), expected.len(), "session {number}: dumps");
    let mut failures = Vec::new();
    for (k, (d, want)) in dumps.iter().zip(&expected).enumerate() {
        if hex(&Sha256::digest(d.as_bytes())) == *want {
            continue;
        }
        let mut note = format!("session {number} dump {}", k + 1);
        if let Some(dir) = dump_dir {
            let name = format!("{dir}/{number:04}-{}", k + 1);
            std::fs::write(format!("{name}.rs.txt"), d).expect("write dump");
            if let Ok(cpp) = std::fs::read_to_string(format!("{name}.txt")) {
                let first = d
                    .lines()
                    .zip(cpp.lines())
                    .position(|(a, b)| a != b)
                    .unwrap_or(d.lines().count().min(cpp.lines().count()));
                note += &format!(
                    ": line {}\n  rust: {}\n  c++:  {}",
                    first + 1,
                    d.lines().nth(first).unwrap_or("<end>"),
                    cpp.lines().nth(first).unwrap_or("<end>")
                );
            }
        }
        failures.push(note);
    }
    (dumps.len(), failures)
}

// The C++'s answers hash full-precision doubles from the platform's libm (ln: search's BM25 scores, which order the hits): dumped on
// Linux, 26 of 4445 dumps differ on Windows, whose MSVC runtime rounds them differently in the last digit
// (CI, 2026-12-05) — as the C++'s own would there.
#[cfg_attr(windows, ignore = "dumped with Linux's libm (full-precision doubles)")]
#[test]
fn every_session_dumps_as_the_cpp_index_does() {
    let mut gz = Vec::new();
    std::fs::File::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/qt_oracle_vault.txt.gz"
    ))
    .expect("fixture")
    .read_to_end(&mut gz)
    .expect("read");
    let mut text = String::new();
    flate2::read::GzDecoder::new(&gz[..])
        .read_to_string(&mut text)
        .expect("gunzip");
    let dump_dir = std::env::var("BRULION_INDEX_VAULT_DUMP").ok();
    let lines: Vec<&str> = text.lines().collect();
    let sessions = lines.len();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: std::sync::Mutex<Vec<(usize, usize, Vec<String>)>> = Default::default();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let number = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(line) = lines.get(number) else {
                        break;
                    };
                    let outcome = check_session(number, line, dump_dir.as_deref());
                    results
                        .lock()
                        .expect("results")
                        .push((number, outcome.0, outcome.1));
                }
            });
        }
    });
    let mut results = results.into_inner().expect("results");
    results.sort_by_key(|r| r.0);
    let steps: usize = results.iter().map(|r| r.1).sum();
    let failures: Vec<String> = results.into_iter().flat_map(|r| r.2).collect();
    assert!(
        failures.is_empty(),
        "{} of {steps} dumps differ (of {sessions} sessions):\n{}",
        failures.len(),
        failures
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

//! `tst_agentusage.cpp`'s history tests: the folders read with the incremental cache (only
//! appended bytes read; a file shrunk, rewritten, gone; a malformed cache rebuilt), local days
//! across DST and a +05:45 zone, retention, symlinks.

mod common;

use brulion_agentusage::{
    FAST, History, MAX_DEPTH, MAX_LINE_BYTES, PRICES_AS_OF, Query, RETENTION_DAYS, ReadStats,
    Source, read_history, read_history_with, report,
};
use brulion_qt::base64;
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use common::*;
use jiff::civil::date;
use jiff::tz::TimeZone;

fn read(source: &Source, cache: &str) -> History {
    read_history(source, &options(cache))
}

fn read_stats(source: &Source, cache: &str) -> (History, ReadStats) {
    let mut stats = ReadStats::default();
    let h = read_history_with(source, &options(cache), &mut stats);
    (h, stats)
}

fn requests(h: &History) -> i64 {
    total_of(h).tokens.requests
}

fn day_requests(h: &History, day: jiff::civil::Date) -> i64 {
    report(h, &day_query(day)).total.tokens.requests
}

#[test]
fn claude_history() {
    let dir = TempDir::new();
    let project = dir.file("projects/-home-ola-Za----");
    let u = ClaudeUse {
        cwd: "/home/ola/Zażółć".to_owned(),
        ..ClaudeUse::default()
    };
    // One message logged three times while it streams.
    let mut log = user_line("Napisz \"usage\"");
    for _ in 0..3 {
        log.extend(claude_line(&u));
    }
    let second = ClaudeUse {
        model: "some-new-model".to_owned(), // (unknown: tokens, no cost)
        input: 7,
        output: 3,
        ..u.numbered(2)
    };
    log.extend(claude_line(&second));
    log.extend(b"{\"type\":\"assistant\",\"message\":{\"usage\":{broken\n");
    write_file(&format!("{project}/s1.jsonl"), &log);
    // A subagent's file below the session.
    let sub = ClaudeUse {
        model: "claude-haiku-5-5".to_owned(),
        ..u.numbered(3)
    };
    write_file(
        &format!("{project}/s1/subagents/agent-a1.jsonl"),
        &claude_line(&sub),
    );
    // Not a log.
    write_file(
        &format!("{project}/s1/tool-results/x.txt"),
        &claude_line(&sub),
    );

    let (h, stats) = read_stats(&claude_source(dir.path()), &dir.file("cache.json"));
    assert!(h.found);
    assert!(h.error.is_empty());
    assert_eq!(h.files, 2);
    assert_eq!(h.skipped_lines, 1);
    assert_eq!(stats.duplicates, 2);
    let t = total_of(&h);
    assert_eq!(t.tokens.requests, 3);
    assert_eq!(t.tokens.input, 100 + 7 + 100);
    assert_eq!(t.tokens.output, 50 + 3 + 50);
    assert_eq!(t.unpriced_requests, 1);
    assert_eq!(t.unpriced_tokens, 10);
    assert!(!t.cost_known());
    // 100 in + 50 out of Opus 5.5 (4 / 20) and of Haiku 5.5 (0.10 / 0.50).
    assert!(near(
        t.cost,
        (100.0 * 4.0 + 50.0 * 20.0 + 100.0 * 0.10 + 50.0 * 0.50) / 1e6
    ));
    let q = |folder: &str| Query {
        from: date(2026, 11, 24),
        to: date(2026, 11, 24),
        folder: folder.to_owned(),
    };
    let r = report(&h, &q("/home/ola/Zażółć"));
    assert_eq!(r.total.tokens.requests, 3);
    assert_eq!(r.projects.len(), 1);
    assert_eq!(r.projects[0].name, "/home/ola/Zażółć");
    assert_eq!(report(&h, &q("/home/ola/Inne")).total.tokens.requests, 0);
}

#[test]
fn claude_resumed_session_counts_once() {
    // A resumed session copies the conversation into a file of its own: each message counts once.
    let dir = TempDir::new();
    let project = dir.file("projects/-home-ola-Notatki");
    let a = ClaudeUse::default();
    let b = a.numbered(2);
    let c = a.numbered(3);
    write_file(
        &format!("{project}/first.jsonl"),
        &[claude_line(&a), claude_line(&b)].concat(),
    );
    let resumed = format!("{project}/resumed.jsonl");
    write_file(
        &resumed,
        &[claude_line(&a), claude_line(&b), claude_line(&c)].concat(),
    );
    let cache = dir.file("cache.json");
    assert_eq!(requests(&read(&claude_source(dir.path()), &cache)), 3);
    // And again from the cache, with a new copy appended to the second.
    append_file(&resumed, &claude_line(&c));
    touch(&resumed, 5);
    assert_eq!(requests(&read(&claude_source(dir.path()), &cache)), 3);
}

#[test]
fn truncated_last_line() {
    let dir = TempDir::new();
    let file = dir.file("projects/p/s.jsonl");
    let a = ClaudeUse::default();
    let second = claude_line(&a.numbered(2));
    // The second line is still being written.
    write_file(&file, &[claude_line(&a), second[..40].to_vec()].concat());
    let cache = dir.file("cache.json");
    let mut h = read(&claude_source(dir.path()), &cache);
    assert_eq!(requests(&h), 1);
    assert_eq!(h.skipped_lines, 0);
    append_file(&file, &second[40..]);
    touch(&file, 5);
    h = read(&claude_source(dir.path()), &cache);
    assert_eq!(requests(&h), 2);
    assert_eq!(h.skipped_lines, 0);
}

#[test]
fn huge_line() {
    let dir = TempDir::new();
    let file = dir.file("projects/p/s.jsonl");
    let a = ClaudeUse::default();
    let mut huge = claude_object(&a);
    huge.insert("padding", s(&"x".repeat(MAX_LINE_BYTES + 10)));
    // A too long line between two ordinary ones (a picture in a tool result).
    write_file(
        &file,
        &[
            claude_line(&a.numbered(2)),
            json_line(&huge),
            claude_line(&a.numbered(3)),
        ]
        .concat(),
    );
    let cache = dir.file("cache.json");
    let mut h = read(&claude_source(dir.path()), &cache);
    assert_eq!(requests(&h), 2);
    assert_eq!(h.skipped_lines, 1);
    // A huge line still being written at the end: skipped on, also across readings.
    let line = json_line(&huge);
    append_file(&file, &line[..line.len() - 100]);
    touch(&file, 5);
    h = read(&claude_source(dir.path()), &cache);
    assert_eq!(requests(&h), 2);
    let rest = [
        line[line.len() - 100..].to_vec(),
        claude_line(&a.numbered(4)),
    ]
    .concat();
    append_file(&file, &rest);
    touch(&file, 10);
    let (h, stats) = read_stats(&claude_source(dir.path()), &cache);
    assert_eq!(requests(&h), 3);
    assert_eq!(h.skipped_lines, 2);
    // (On from where the long line's reading stopped.)
    assert_eq!(stats.bytes_read, rest.len() as i64);
}

#[test]
fn line_at_the_limit() {
    // A line of MAX_LINE_BYTES is read; one byte more, and it is left out.
    for extra in [0usize, 1] {
        let dir = TempDir::new();
        let mut padded = claude_object(&ClaudeUse::default());
        padded.insert("padding", s(""));
        let bare = json_line(&padded).len() - 1; // (without its newline)
        padded.insert("padding", s(&"x".repeat(MAX_LINE_BYTES + extra - bare)));
        let line = json_line(&padded);
        assert_eq!(line.len() - 1, MAX_LINE_BYTES + extra);
        write_file(&dir.file("projects/p/s.jsonl"), &line);
        let h = read(&claude_source(dir.path()), "");
        assert_eq!(requests(&h), 1 - extra as i64, "{extra}");
        assert_eq!(h.skipped_lines, extra as i64, "{extra}");
    }
}

#[test]
fn codex_history() {
    let dir = TempDir::new();
    let name = "rollout-2026-11-24T08-00-00-0199.jsonl";
    let file = dir.file(&format!("sessions/2026/11/24/{name}"));
    let mut log = codex_meta_default("/home/ola/Notatki");
    log.extend(codex_turn("gpt-5.3-codex"));
    log.extend(codex_count_same(
        "2026-11-24T08:01:00Z",
        codex_usage_object(1000, 800, 200, 50),
    ));
    log.extend(codex_count_same(
        "2026-11-24T08:01:01Z",
        codex_usage_object(1000, 800, 200, 50),
    ));
    log.extend(codex_count(
        "2026-11-24T08:02:00Z",
        codex_usage_object(3000, 2500, 500, 100),
        Some(codex_usage_object(2000, 1700, 300, 50)),
    ));
    write_file(&file, &log);
    // The same rollout archived: read once (sessions/ wins).
    write_file(&dir.file(&format!("archived_sessions/{name}")), &log);
    // Not a rollout.
    write_file(&dir.file("sessions/2026/11/24/notes.jsonl"), &log);
    let h = read(&codex_source(dir.path()), &dir.file("cache.json"));
    assert_eq!(h.files, 1);
    let t = total_of(&h);
    assert_eq!(t.tokens.requests, 2);
    assert_eq!(t.tokens.input + t.tokens.cache_read, 3000);
    assert_eq!(t.tokens.cache_read, 2500);
    assert_eq!(t.tokens.output, 500);
    assert_eq!(t.tokens.reasoning, 100);
    assert!(t.cost_known());
    assert!(near(
        t.cost,
        (500.0 * 1.75 + 2500.0 * 0.175 + 500.0 * 14.0) / 1e6
    ));
}

#[test]
fn codex_fork_counts_once() {
    let dir = TempDir::new();
    let mut parent = codex_meta_default("/home/ola/Notatki");
    parent.extend(codex_turn("gpt-5.3-codex"));
    parent.extend(codex_count_same(
        "2026-11-24T08:01:00Z",
        codex_usage_object(1000, 0, 100, 0),
    ));
    write_file(
        &dir.file("sessions/2026/11/24/rollout-2026-11-24T08-00-00-a.jsonl"),
        &parent,
    );
    // The fork repeats the parent's count (its cumulative totals), then goes on.
    let mut fork = codex_meta("/home/ola/Notatki", "2026-11-24T09:00:00Z");
    fork.extend(codex_turn("gpt-5.3-codex"));
    fork.extend(codex_count_same(
        "2026-11-24T09:00:00Z",
        codex_usage_object(1000, 0, 100, 0),
    ));
    fork.extend(codex_count(
        "2026-11-24T09:01:00Z",
        codex_usage_object(1500, 0, 150, 0),
        Some(codex_usage_object(500, 0, 50, 0)),
    ));
    write_file(
        &dir.file("sessions/2026/11/24/rollout-2026-11-24T09-00-00-b.jsonl"),
        &fork,
    );
    let h = read(&codex_source(dir.path()), &dir.file("cache.json"));
    let t = total_of(&h);
    assert_eq!(t.tokens.requests, 2);
    assert_eq!(t.tokens.input, 1500);
    assert_eq!(t.tokens.output, 150);
}

#[test]
fn codex_records_history() {
    let dir = TempDir::new();
    let name = "sessions/2026/11/24/rollout-2026-11-24T08-00-00-ż.jsonl";
    let mut log = codex_meta_default("/home/ola/Notatki");
    log.extend(codex_turn("gpt-6-astra"));
    log.extend(codex_record(
        "2026-11-24T08:01:00Z",
        "resp_1",
        codex_usage_object(1000, 800, 200, 50),
    ));
    log.extend(codex_record(
        "2026-11-24T08:01:30Z",
        "resp_2",
        codex_usage_object(500, 0, 40, 0),
    ));
    log.extend(codex_count_same(
        "2026-11-24T08:02:00Z",
        codex_usage_object(1000, 800, 200, 50),
    ));
    write_file(&dir.file(name), &log);
    // A fork copies its parent's records (the same response ids), then goes on.
    let mut fork = codex_meta("/home/ola/Notatki", "2026-11-24T09:00:00Z");
    fork.extend(codex_turn("gpt-6-astra"));
    fork.extend(codex_record(
        "2026-11-24T08:01:00Z",
        "resp_1",
        codex_usage_object(1000, 800, 200, 50),
    ));
    fork.extend(codex_record(
        "2026-11-24T09:01:00Z",
        "resp_9",
        codex_usage_object(3000, 0, 300, 0),
    ));
    write_file(
        &dir.file("sessions/2026/11/24/rollout-2026-11-24T09-00-00-b.jsonl"),
        &fork,
    );
    let cache = dir.file("cache.json");
    let (h, stats) = read_stats(&codex_source(dir.path()), &cache);
    let t = total_of(&h);
    assert_eq!(t.tokens.requests, 3);
    assert_eq!(t.tokens.input + t.tokens.cache_read, 4500);
    assert_eq!(t.tokens.output, 540);
    assert_eq!(stats.duplicates, 1);
    // The rollout goes on — the state read back from the cache: its next count still counts
    // nothing, its next record counts.
    let mut more = codex_count(
        "2026-11-24T08:05:00Z",
        codex_usage_object(1700, 800, 270, 50),
        Some(codex_usage_object(700, 0, 70, 0)),
    );
    more.extend(codex_record(
        "2026-11-24T08:05:00Z",
        "resp_3",
        codex_usage_object(700, 0, 70, 0),
    ));
    append_file(&dir.file(name), &more);
    touch(&dir.file(name), 5);
    let (h, stats) = read_stats(&codex_source(dir.path()), &cache);
    assert_eq!(stats.files_read, 1);
    assert_eq!(stats.bytes_read, more.len() as i64);
    let t = total_of(&h);
    assert_eq!(t.tokens.requests, 4);
    assert_eq!(t.tokens.input + t.tokens.cache_read, 5200);
    assert_eq!(t.tokens.output, 610);
}

#[test]
fn codex_auto_review() {
    // Rollouts of Codex's automatic approval review (ChatGPT sign-in), their lines as Codex wrote
    // them: the model is "codex-auto-review", priced as gpt-5.6-luna.
    for row in auto_review::ROWS {
        let dir = TempDir::new();
        let log = row
            .lines
            .iter()
            .map(|l| format!("{l}\n"))
            .collect::<String>();
        write_file(
            &dir.file("sessions/2026/09/26/rollout-2026-09-26T02-26-09-01a0db1a.jsonl"),
            log.as_bytes(),
        );
        let mut o = options(&dir.file("cache.json"));
        o.now_ms = brulion_agentlimits::iso_text_ms("2026-09-27T12:00:00Z").unwrap();
        let h = read_history(&codex_source(dir.path()), &o);
        assert_eq!(h.skipped_lines, 0, "{}", row.name);
        let r = report(
            &h,
            &Query {
                from: date(2026, 9, 1),
                to: date(2026, 9, 30),
                folder: String::new(),
            },
        );
        assert_eq!(r.total.tokens.requests, 1, "{}", row.name);
        assert_eq!(r.total.tokens.input, row.input, "{}", row.name);
        assert_eq!(r.total.tokens.cache_read, row.cached, "{}", row.name);
        assert_eq!(r.total.tokens.output, row.output, "{}", row.name);
        assert_eq!(r.total.tokens.reasoning, row.reasoning, "{}", row.name);
        assert!(r.total.cost_known(), "{}", row.name);
        assert_eq!(r.models.len(), 1);
        assert_eq!(r.models[0].name, "codex-auto-review");
        assert_eq!(r.projects[0].name, row.project);
        let expected =
            (row.input as f64 * 0.20 + row.cached as f64 * 0.02 + row.output as f64 * 1.20) / 1e6;
        assert!(
            near(r.total.cost, expected),
            "{}: {}",
            row.name,
            r.total.cost
        );
    }
}

#[path = "common/auto_review.rs"]
mod auto_review;

#[test]
fn compressed_rollouts() {
    // A rollout Codex compressed (one untouched for a week becomes "….jsonl.zst"), read through
    // its frames.
    struct Row {
        name: &'static str,
        bytes: Vec<u8>,
        requests: i64,
        input: i64,
        cached: i64,
        skipped: i64,
    }
    let ok = |name, file: &str| Row {
        name,
        bytes: fixture(file),
        requests: ROLLOUT_REQUESTS,
        input: ROLLOUT_INPUT,
        cached: ROLLOUT_CACHED,
        skipped: 0,
    };
    let broken = |name, bytes: Vec<u8>, requests, input, cached| Row {
        name,
        bytes,
        requests,
        input,
        cached,
        skipped: 1,
    };
    let rows = vec![
        ok("as Codex compresses it", "rollout.jsonl.zst"),
        ok("with a checksum", "rollout-checksum.jsonl.zst"),
        ok("two frames", "rollout-frames.jsonl.zst"),
        // A line of 5 MiB in the middle: left out, the lines after it read.
        Row {
            skipped: 1,
            ..ok("a line too long", "rollout-huge-line.jsonl.zst")
        },
        // Broken: what came before the break counts, the rest is one line left out.
        broken(
            "no frame after the first",
            fixture("rollout-garbage.jsonl.zst"),
            1,
            4000,
            8000,
        ),
        broken("cut short", fixture("rollout-cut.jsonl.zst"), 0, 0, 0),
        broken(
            "a window too large",
            fixture("rollout-window.jsonl.zst"),
            0,
            0,
            0,
        ),
        broken(
            "no zstd at all",
            "zażółć gęślą jaźń\n".as_bytes().to_vec(),
            0,
            0,
            0,
        ),
        broken("empty", Vec::new(), 0, 0, 0),
    ];
    for row in rows {
        let dir = TempDir::new();
        write_file(
            &dir.file(&format!("sessions/2026/11/24/{ROLLOUT_NAME}.zst")),
            &row.bytes,
        );
        let cache = dir.file("cache.json");
        let (h, _) = read_stats(&codex_source(dir.path()), &cache);
        assert_eq!(h.files, 1, "{}", row.name);
        assert_eq!(h.skipped_lines, row.skipped, "{}", row.name);
        let r = report(&h, &month_query(2026, 11));
        assert_eq!(r.total.tokens.requests, row.requests, "{}", row.name);
        assert_eq!(r.total.tokens.input, row.input, "{}", row.name);
        assert_eq!(r.total.tokens.cache_read, row.cached, "{}", row.name);
        if row.requests > 0 {
            assert_eq!(r.models[0].name, "gpt-6-astra", "{}", row.name);
            assert_eq!(
                r.projects[0].name, "/home/ola/Projekty/Żółw",
                "{}",
                row.name
            );
            assert!(r.total.cost_known(), "{}", row.name);
        }
        if row.requests == ROLLOUT_REQUESTS {
            assert_eq!(r.total.tokens.output, ROLLOUT_OUTPUT, "{}", row.name);
            assert!(near(
                r.total.cost,
                (ROLLOUT_INPUT as f64 * 10.0
                    + ROLLOUT_CACHED as f64 * 1.0
                    + ROLLOUT_OUTPUT as f64 * 50.0)
                    / 1e6
            ));
        }
        // Unchanged: not opened again, the same use.
        let (again, stats) = read_stats(&codex_source(dir.path()), &cache);
        assert_eq!(stats.files_read, 0, "{}", row.name);
        assert_eq!(requests(&again), row.requests, "{}", row.name);
        assert_eq!(again.skipped_lines, row.skipped, "{}", row.name);
    }
}

#[test]
fn compressed_later() {
    // A rollout read while Codex wrote it, compressed a week later (the same text, the same
    // time): nothing counts again; materialized back to plain and appended to: only what is new
    // is read.
    let dir = TempDir::new();
    let plain = dir.file(&format!("sessions/2026/11/24/{ROLLOUT_NAME}"));
    write_file(&plain, &fixture("rollout.jsonl"));
    let written = std::fs::metadata(&plain).unwrap().modified().unwrap();
    let cache = dir.file("cache.json");
    let (h, _) = read_stats(&codex_source(dir.path()), &cache);
    assert_eq!(requests(&h), ROLLOUT_REQUESTS);

    write_file(&format!("{plain}.zst"), &fixture("rollout.jsonl.zst"));
    set_time(&format!("{plain}.zst"), written);
    std::fs::remove_file(&plain).unwrap();
    let (h, stats) = read_stats(&codex_source(dir.path()), &cache);
    assert_eq!(h.files, 1);
    assert_eq!(stats.files_read, 1);
    assert_eq!(stats.bytes_read, 0); // (its text up to where it was read: decoded, not parsed)
    assert_eq!(stats.events, 0);
    assert_eq!(stats.duplicates, 0);
    let t = total_of(&h);
    assert_eq!(t.tokens.requests, ROLLOUT_REQUESTS);
    assert_eq!(t.tokens.input, ROLLOUT_INPUT);
    assert_eq!(h.skipped_lines, 0);

    // Resumed in Codex: plain again, one more response appended.
    let more = codex_record(
        "2026-11-24T09:00:00Z",
        "resp_9",
        codex_usage_object(2000, 1000, 100, 0),
    );
    write_file(&plain, &[fixture("rollout.jsonl"), more.clone()].concat());
    std::fs::remove_file(format!("{plain}.zst")).unwrap();
    let (h, stats) = read_stats(&codex_source(dir.path()), &cache);
    assert_eq!(stats.files_read, 1);
    assert_eq!(stats.bytes_read, more.len() as i64);
    assert_eq!(stats.events, 1);
    let t = total_of(&h);
    assert_eq!(t.tokens.requests, ROLLOUT_REQUESTS + 1);
    assert_eq!(t.tokens.input, ROLLOUT_INPUT + 1000);
}

#[test]
fn archived_rollout_counts_once() {
    // The user archives a thread: Codex moves its rollout from sessions/ to archived_sessions/
    // (its time kept), later perhaps compressed there. Its use counts once — also of lines no key
    // tells apart (a response without its id).
    let dir = TempDir::new();
    let name = "rollout-2026-11-24T08-00-00-0199.jsonl";
    let live = dir.file(&format!("sessions/2026/11/24/{name}"));
    let mut log = codex_meta_default("/home/ola/Notatki");
    log.extend(codex_turn("gpt-6-astra"));
    log.extend(codex_record(
        "2026-11-24T08:01:00Z",
        "",
        codex_usage_object(1000, 0, 100, 0),
    ));
    log.extend(codex_record(
        "2026-11-24T08:02:00Z",
        "",
        codex_usage_object(500, 0, 50, 0),
    ));
    write_file(&live, &log);
    let cache = dir.file("cache.json");
    let (h, _) = read_stats(&codex_source(dir.path()), &cache);
    assert_eq!(requests(&h), 2);
    let archived = dir.file(&format!("archived_sessions/{name}"));
    std::fs::create_dir_all(dir.file("archived_sessions")).unwrap();
    std::fs::rename(&live, &archived).unwrap();
    let (h, stats) = read_stats(&codex_source(dir.path()), &cache);
    assert_eq!(requests(&h), 2);
    assert_eq!(total_of(&h).tokens.input, 1500);
    assert_eq!(h.files, 1);
    assert_eq!(stats.files_read, 0); // (the same rollout, the same size and time: not even opened)
}

#[test]
fn both_representations() {
    // While Codex compresses or materializes a rollout both files are there for a moment: read
    // once.
    let dir = TempDir::new();
    let plain = dir.file(&format!("archived_sessions/{ROLLOUT_NAME}"));
    write_file(&plain, &fixture("rollout.jsonl"));
    write_file(&format!("{plain}.zst"), &fixture("rollout.jsonl.zst"));
    let (h, stats) = read_stats(&codex_source(dir.path()), &dir.file("cache.json"));
    assert_eq!(h.files, 1);
    assert_eq!(stats.files_read, 1);
    assert_eq!(stats.duplicates, 0);
    assert_eq!(requests(&h), ROLLOUT_REQUESTS);
}

#[test]
fn compressed_rewritten_shorter() {
    // A compressed rollout replaced by a shorter text with the same start: read again from its
    // start — its first response alone.
    let dir = TempDir::new();
    let file = dir.file(&format!("archived_sessions/{ROLLOUT_NAME}.zst"));
    write_file(&file, &fixture("rollout.jsonl.zst"));
    let cache = dir.file("cache.json");
    assert_eq!(
        requests(&read(&codex_source(dir.path()), &cache)),
        ROLLOUT_REQUESTS
    );
    write_file(&file, &fixture("rollout-seven.jsonl.zst"));
    touch(&file, 5);
    let (h, stats) = read_stats(&codex_source(dir.path()), &cache);
    assert_eq!(stats.files_read, 1);
    assert_eq!(requests(&h), 1);
    assert_eq!(total_of(&h).tokens.input, 4000);
    assert_eq!(h.skipped_lines, 0);
}

#[derive(Clone)]
enum Edit {
    Nothing,
    Set(&'static str, Value),
    Remove(&'static str),
}

fn numbers(values: &[i64]) -> Value {
    Value::Array(values.iter().map(|&v| n(v)).collect())
}

#[test]
fn malformed_cache_entry() {
    // One field of a compressed rollout's entry in the cache changed: an entry that cannot be
    // trusted rebuilds the cache (the logs read again: the same use).
    let rows: Vec<(&str, Edit, bool)> = vec![
        ("as written", Edit::Nothing, false),
        ("negative size", Edit::Set("size", n(-1)), true),
        ("size in words", Edit::Set("size", s("duży")), true),
        ("no time", Edit::Remove("mtime"), true),
        ("negative offset", Edit::Set("offset", n(-5)), true),
        ("head too long", Edit::Set("headLength", n(5000)), true),
        (
            "a plain file's offset past its size",
            Edit::Set("compressed", Value::Bool(false)),
            true,
        ),
        (
            "keys cut",
            Edit::Set("keys", Value::from(base64::encode(&[b'k'; 7]))),
            true,
        ),
        (
            "a bucket too short",
            Edit::Set(
                "buckets",
                Value::Array(vec![numbers(&[1, 0, 0, 0, 1, 2, 3])]),
            ),
            true,
        ),
        (
            "a bucket's name not there",
            Edit::Set(
                "buckets",
                Value::Array(vec![numbers(&[1, 0, 99, 0, 1, 2, 3, 4, 5, 6, 7, 0])]),
            ),
            true,
        ),
        (
            "a bucket's negative count",
            Edit::Set(
                "buckets",
                Value::Array(vec![numbers(&[1, 0, 0, 0, 1, -2, 3, 4, 5, 6, 7, 0])]),
            ),
            true,
        ),
        (
            "codex totals cut",
            Edit::Set(
                "codex",
                Value::Object(obj(vec![
                    ("has", Value::Bool(true)),
                    ("totals", numbers(&[1, 2])),
                ])),
            ),
            true,
        ),
        ("no key", Edit::Set("key", s("")), true),
    ];
    for (name, edit, rebuilt) in rows {
        let dir = TempDir::new();
        write_file(
            &dir.file(&format!("sessions/2026/11/24/{ROLLOUT_NAME}.zst")),
            &fixture("rollout.jsonl.zst"),
        );
        let cache = dir.file("cache.json");
        assert_eq!(
            requests(&read(&codex_source(dir.path()), &cache)),
            ROLLOUT_REQUESTS,
            "{name}"
        );
        let mut root = parse(&std::fs::read(&cache).unwrap()).unwrap().to_object();
        let mut files = root.value("files").to_array();
        assert_eq!(files.len(), 1, "{name}");
        let mut entry = files[0].to_object();
        assert_eq!(entry.value("key").to_qstring(), ROLLOUT_NAME, "{name}");
        assert!(entry.value("compressed").to_bool(), "{name}");
        assert!(
            entry.value("offset").to_integer() > entry.value("size").to_integer(),
            "{name}"
        );
        match edit {
            Edit::Nothing => {}
            Edit::Set(field, value) => entry.insert(field, value),
            Edit::Remove(field) => {
                entry.remove(field);
            }
        }
        files[0] = Value::Object(entry);
        root.insert("files", Value::Array(files));
        write_file(
            &cache,
            to_json(&Value::Object(root), JsonFormat::Indented).as_bytes(),
        );
        let (h, stats) = read_stats(&codex_source(dir.path()), &cache);
        assert_eq!(stats.cache_rebuilt, rebuilt, "{name}");
        assert_eq!(stats.files_read, i32::from(rebuilt), "{name}");
        assert_eq!(requests(&h), ROLLOUT_REQUESTS, "{name}");
        assert_eq!(total_of(&h).tokens.input, ROLLOUT_INPUT, "{name}");
    }
}

#[cfg(unix)]
#[test]
fn unreadable_file() {
    use std::os::unix::fs::PermissionsExt;
    // A log that cannot be opened now: read the next time it can.
    let dir = TempDir::new();
    let file = dir.file(&format!("sessions/2026/11/24/{ROLLOUT_NAME}.zst"));
    write_file(&file, &fixture("rollout.jsonl.zst"));
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o200)).unwrap();
    if std::fs::File::open(&file).is_ok() {
        return; // the file can be read anyway (root)
    }
    let cache = dir.file("cache.json");
    let (h, stats) = read_stats(&codex_source(dir.path()), &cache);
    assert_eq!(stats.files_read, 0);
    assert_eq!(requests(&h), 0);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    let (h, stats) = read_stats(&codex_source(dir.path()), &cache);
    assert_eq!(stats.files_read, 1);
    assert_eq!(requests(&h), ROLLOUT_REQUESTS);
}

#[test]
fn gone_long_ago() {
    // A log gone from the disk keeps its use — until that use is older than the history: then
    // the cache forgets it, and its messages count again should it come back.
    let dir = TempDir::new();
    let file = dir.file("projects/p/stary.jsonl");
    let a = ClaudeUse::default();
    write_file(&file, &claude_line(&a));
    let cache = dir.file("cache.json");
    assert_eq!(requests(&read(&claude_source(dir.path()), &cache)), 1);
    std::fs::remove_file(&file).unwrap();
    let mut later = options(&cache);
    later.now_ms += (RETENTION_DAYS + 1) * 24 * 3600 * 1000;
    let h = read_history(&claude_source(dir.path()), &later);
    assert_eq!(requests(&h), 0);
    // (Back with a time of its own within the history: read anew, counted once.)
    write_file(&file, &claude_line(&a));
    let (h, stats) = read_stats(&claude_source(dir.path()), &cache);
    assert_eq!(stats.duplicates, 0);
    assert_eq!(requests(&h), 1);
    // A log untouched for longer than the history: not even opened.
    touch(&file, -(RETENTION_DAYS + 2) * 24 * 3600);
    std::fs::remove_file(&cache).unwrap();
    later.cache_file = cache.clone();
    later.now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let mut stats = ReadStats::default();
    let h = read_history_with(&claude_source(dir.path()), &later, &mut stats);
    assert_eq!(stats.files_read, 0);
    assert_eq!(h.files, 0);
}

#[test]
fn no_source() {
    let mut stats = ReadStats::default();
    let h = read_history_with(&Source::default(), &options(""), &mut stats);
    assert_eq!(h.error, "no_source");
    assert!(!h.found);
    assert_eq!(stats.files_read, 0);
    // A source with folders that are not there: nothing found, nothing read, no error.
    let none = Source {
        provider: brulion_agentlimits::Provider::Claude,
        folders: vec!["/nieistniejący/folder/projects".to_owned()],
    };
    let h = read_history(&none, &options(""));
    assert!(!h.found);
    assert!(h.error.is_empty());
    assert_eq!(h.files, 0);
    assert_eq!(h.read_at_ms, Some(now_ms()));
}

#[test]
fn cache_round_trip() {
    // What the cache keeps comes back as it was: a cost the log gave, fast mode's flag, the keys
    // of the messages counted (a fork read later repeats one of them: counted once).
    let dir = TempDir::new();
    let a = ClaudeUse::default();
    let mut with_cost = claude_object(&a);
    with_cost.insert("costUSD", Value::Double(0.25));
    write_file(&dir.file("projects/p/s.jsonl"), &json_line(&with_cost));
    let cache = dir.file("claude.json");
    let claude = total_of(&read(&claude_source(dir.path()), &cache));
    assert!(near(claude.cost, 0.25));
    let (h, stats) = read_stats(&claude_source(dir.path()), &cache);
    assert!(near(total_of(&h).cost, claude.cost));
    assert_eq!(stats.files_read, 0);

    let live = dir.file("sessions/2026/11/24/rollout-2026-11-24T08-00-00-a.jsonl");
    let mut log = codex_meta_default("/home/ola/Notatki");
    log.extend(codex_turn("gpt-5.4"));
    log.extend(codex_settings(obj(vec![("service_tier", s("priority"))])));
    // (Three quarters of an hour: three buckets of one model and one project.)
    log.extend(codex_record(
        "2026-11-24T08:01:00Z",
        "resp_1",
        codex_usage_object(1000, 0, 100, 0),
    ));
    log.extend(codex_record(
        "2026-11-24T08:20:00Z",
        "resp_2",
        codex_usage_object(2000, 0, 200, 0),
    ));
    log.extend(codex_record(
        "2026-11-24T08:40:00Z",
        "resp_3",
        codex_usage_object(3000, 0, 300, 0),
    ));
    write_file(&live, &log);
    let codex_cache = dir.file("codex.json");
    let first = total_of(&read(&codex_source(dir.path()), &codex_cache));
    assert!(near(first.cost, 2.0 * (6000.0 * 2.50 + 600.0 * 15.0) / 1e6)); // (fast: twice the price)
    let (again, stats) = read_stats(&codex_source(dir.path()), &codex_cache);
    assert!(!stats.cache_rebuilt);
    assert_eq!(stats.files_read, 0);
    assert!(near(total_of(&again).cost, first.cost));
    assert_eq!(again.days.len(), 1);
    assert_eq!(again.days[0].model, "gpt-5.4");
    assert_eq!(again.days[0].project, "/home/ola/Notatki");
    assert_eq!(again.days[0].flags, FAST);
    // A fork made later: the parent's last response copied, then one of its own.
    let mut fork = codex_meta("/home/ola/Notatki", "2026-11-24T09:00:00Z");
    fork.extend(codex_turn("gpt-5.4"));
    fork.extend(codex_record(
        "2026-11-24T08:40:00Z",
        "resp_3",
        codex_usage_object(3000, 0, 300, 0),
    ));
    fork.extend(codex_record(
        "2026-11-24T09:01:00Z",
        "resp_9",
        codex_usage_object(500, 0, 50, 0),
    ));
    write_file(
        &dir.file("sessions/2026/11/24/rollout-2026-11-24T09-00-00-b.jsonl"),
        &fork,
    );
    let (h, stats) = read_stats(&codex_source(dir.path()), &codex_cache);
    let both = total_of(&h);
    assert_eq!(stats.duplicates, 1);
    assert_eq!(both.tokens.requests, 4);
    assert_eq!(both.tokens.input, 6500);
}

#[test]
fn folder_depth() {
    // At most MAX_DEPTH folders below a log folder; a plain rollout before its compressed copy
    // (the one read is the one the next reading knows unchanged).
    let dir = TempDir::new();
    let mut deep = dir.file("sessions");
    for i in 0..MAX_DEPTH - 1 {
        deep.push_str(&format!("/d{i}"));
    }
    write_file(&format!("{deep}/{ROLLOUT_NAME}"), &fixture("rollout.jsonl"));
    write_file(
        &format!("{deep}/x/rollout-2026-11-24T09-00-00-za-gleboko.jsonl"),
        &fixture("rollout.jsonl"),
    );
    write_file(
        &format!("{deep}/{ROLLOUT_NAME}.zst"),
        &fixture("rollout.jsonl.zst"),
    );
    let cache = dir.file("cache.json");
    let h = read(&codex_source(dir.path()), &cache);
    assert_eq!(h.files, 1);
    assert_eq!(requests(&h), ROLLOUT_REQUESTS);
    std::fs::remove_file(format!("{deep}/{ROLLOUT_NAME}.zst")).unwrap();
    let (h, stats) = read_stats(&codex_source(dir.path()), &cache);
    assert_eq!(stats.files_read, 0);
    assert_eq!(h.files, 1);
}

#[test]
fn claude_line_without_cwd() {
    // A Claude Code line without its cwd belongs to the folder of the file's last line that had
    // one.
    let dir = TempDir::new();
    let a = ClaudeUse {
        cwd: "/home/ola/Zażółć".to_owned(),
        ..ClaudeUse::default()
    };
    let mut without = claude_object(&a.numbered(2));
    without.remove("cwd");
    write_file(
        &dir.file("projects/p/s.jsonl"),
        &[claude_line(&a), json_line(&without)].concat(),
    );
    let h = read(&claude_source(dir.path()), "");
    let r = report(&h, &month_query(2026, 11));
    assert_eq!(r.total.tokens.requests, 2);
    assert_eq!(r.projects.len(), 1);
    assert_eq!(r.projects[0].name, "/home/ola/Zażółć");
}

#[test]
fn crlf_lines() {
    // A log written with Windows' line ends reads the same.
    let dir = TempDir::new();
    let a = ClaudeUse::default();
    let log = [claude_line(&a), claude_line(&a.numbered(2))].concat();
    let mut crlf = Vec::new();
    for byte in log {
        if byte == b'\n' {
            crlf.push(b'\r');
        }
        crlf.push(byte);
    }
    write_file(&dir.file("projects/p/s.jsonl"), &crlf);
    let h = read(&claude_source(dir.path()), "");
    assert_eq!(h.skipped_lines, 0);
    assert_eq!(requests(&h), 2);
}

#[test]
fn cache_not_written() {
    // A cache that cannot be written: the history read all the same, and said so.
    let dir = TempDir::new();
    write_file(
        &dir.file("projects/p/s.jsonl"),
        &claude_line(&ClaudeUse::default()),
    );
    write_file(&dir.file("plik"), b"nie folder");
    let h = read(&claude_source(dir.path()), &dir.file("plik/cache.json"));
    assert_eq!(h.error, "cache_not_written");
    assert_eq!(requests(&h), 1);
}

#[test]
fn unpacked_limit() {
    // A compressed file whose text goes on beyond the limit (a "zip bomb"): the lines within it
    // count, the rest is one line left out. The first response's lines end at 7 385 bytes.
    let dir = TempDir::new();
    write_file(
        &dir.file(&format!("sessions/2026/11/24/{ROLLOUT_NAME}.zst")),
        &fixture("rollout.jsonl.zst"),
    );
    for (limit, expected) in [(4096i64, 0i64), (7500, 1)] {
        let mut o = options("");
        o.max_unpacked_bytes = limit;
        let h = read_history(&codex_source(dir.path()), &o);
        assert_eq!(requests(&h), expected, "{limit}");
        assert_eq!(h.skipped_lines, 1, "{limit}");
    }
}

#[test]
fn incremental_cache() {
    let dir = TempDir::new();
    let file = dir.file("projects/p/s.jsonl");
    let other = dir.file("projects/p/t.jsonl");
    let a = ClaudeUse::default();
    write_file(&file, &claude_line(&a));
    write_file(&other, &claude_line(&a.numbered(9)));
    let cache = dir.file("cache.json");
    let (h, stats) = read_stats(&claude_source(dir.path()), &cache);
    assert_eq!(stats.files_read, 2);
    assert_eq!(requests(&h), 2);
    assert!(std::path::Path::new(&cache).exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&cache).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "the cache is the owner's");
    }

    // Nothing changed: no file opened.
    let (h, stats) = read_stats(&claude_source(dir.path()), &cache);
    assert_eq!(stats.files_read, 0);
    assert_eq!(stats.bytes_read, 0);
    assert_eq!(requests(&h), 2);

    // Two lines appended to one: only they are read.
    let c = ClaudeUse {
        input: 1,
        ..a.numbered(2)
    };
    let d = c.numbered(3);
    let appended = [claude_line(&c), claude_line(&d)].concat();
    append_file(&file, &appended);
    touch(&file, 5);
    let (h, stats) = read_stats(&claude_source(dir.path()), &cache);
    assert_eq!(stats.files_read, 1);
    assert_eq!(stats.bytes_read, appended.len() as i64);
    assert_eq!(stats.events, 2);
    assert_eq!(requests(&h), 4);
    assert_eq!(total_of(&h).tokens.input, 100 + 100 + 1 + 1);

    // Without a cache: everything again, the same totals.
    let (whole, stats) = read_stats(&claude_source(dir.path()), "");
    assert_eq!(stats.files_read, 2);
    assert_eq!(total_of(&whole).tokens, total_of(&h).tokens);
}

#[test]
fn rewritten_file() {
    let dir = TempDir::new();
    let file = dir.file("projects/p/s.jsonl");
    let a = ClaudeUse::default();
    write_file(
        &file,
        &[claude_line(&a), claude_line(&a.numbered(2))].concat(),
    );
    let cache = dir.file("cache.json");
    assert_eq!(requests(&read(&claude_source(dir.path()), &cache)), 2);
    // Shorter: read again from its start.
    let c = ClaudeUse {
        input: 9,
        ..a.numbered(5)
    };
    write_file(&file, &claude_line(&c));
    touch(&file, 5);
    let mut h = read(&claude_source(dir.path()), &cache);
    assert_eq!(requests(&h), 1);
    assert_eq!(total_of(&h).tokens.input, 9);
    // As long as before but other first bytes: read again too.
    let e = ClaudeUse {
        id: "msg_06".to_owned(), // (the same length as msg_05)
        input: 8,
        ..c
    };
    write_file(&file, &claude_line(&e));
    touch(&file, 10);
    h = read(&claude_source(dir.path()), &cache);
    assert_eq!(requests(&h), 1);
    assert_eq!(total_of(&h).tokens.input, 8);
}

#[test]
fn gone_file_keeps_its_use() {
    // Claude Code deletes old sessions: what was read of them stays in the history.
    let dir = TempDir::new();
    let file = dir.file("projects/p/old.jsonl");
    let a = ClaudeUse::default();
    write_file(&file, &claude_line(&a));
    let cache = dir.file("cache.json");
    assert_eq!(requests(&read(&claude_source(dir.path()), &cache)), 1);
    std::fs::remove_file(&file).unwrap();
    let mut h = read(&claude_source(dir.path()), &cache);
    assert_eq!(h.files, 0);
    assert_eq!(requests(&h), 1);
    // Back again: read anew, not twice.
    write_file(&file, &claude_line(&a));
    h = read(&claude_source(dir.path()), &cache);
    assert_eq!(h.files, 1);
    assert_eq!(requests(&h), 1);
}

#[test]
fn malformed_cache() {
    let dir = TempDir::new();
    write_file(
        &dir.file("projects/p/s.jsonl"),
        &claude_line(&ClaudeUse::default()),
    );
    let cache = dir.file("cache.json");
    let current = format!(r#"{{"version":1,"prices":"{PRICES_AS_OF}","source":"x","files":[]}}"#);
    let broken = [
        "{nie json",
        "[]",
        r#"{"version":99,"files":[]}"#,
        r#"{"version":1,"prices":"1999-01-01","files":[]}"#,
        current.as_str(),
        "",
    ];
    for bytes in broken {
        write_file(&cache, bytes.as_bytes());
        let (h, stats) = read_stats(&claude_source(dir.path()), &cache);
        assert!(stats.cache_rebuilt, "{bytes}");
        assert_eq!(requests(&h), 1, "{bytes}");
    }
    // A file entry that is no file state: rebuilt.
    let mut root = parse(&std::fs::read(&cache).unwrap()).unwrap().to_object();
    let mut files = root.value("files").to_array();
    let mut first = files[0].to_object();
    first.insert(
        "buckets",
        Value::Array(vec![Value::Array(vec![n(1), n(99), n(99), n(0)])]),
    );
    files[0] = Value::Object(first);
    root.insert("files", Value::Array(files));
    write_file(
        &cache,
        to_json(&Value::Object(root), JsonFormat::Indented).as_bytes(),
    );
    let (h, stats) = read_stats(&claude_source(dir.path()), &cache);
    assert!(stats.cache_rebuilt);
    assert_eq!(requests(&h), 1);
    // An unreadable one — a folder where the file should be — is no cache either.
    let folder_cache = dir.file("cache-folder");
    std::fs::create_dir_all(&folder_cache).unwrap();
    let (h, stats) = read_stats(&claude_source(dir.path()), &folder_cache);
    assert!(stats.cache_rebuilt);
    assert_eq!(requests(&h), 1);
    assert_eq!(h.error, "cache_not_written");
}

#[test]
fn local_days() {
    let warsaw = TimeZone::get("Europe/Warsaw").expect("the zone");
    let dir = TempDir::new();
    let mut log = Vec::new();
    let mut count = 0;
    let mut at = |time: &str| {
        count += 1;
        let u = ClaudeUse {
            time: time.to_owned(),
            ..ClaudeUse::default().numbered(count)
        };
        log.extend(claude_line(&u));
    };
    // Autumn: 23:59 CEST on the 24th, 00:00 CEST on the 25th; the 25th is 25 hours long (until
    // 23:00 UTC).
    at("2026-10-24T21:59:00Z");
    at("2026-10-24T22:00:00Z");
    at("2026-10-25T00:30:00Z");
    at("2026-10-25T22:59:00Z");
    at("2026-10-25T23:00:00Z");
    // Spring: 23:59 CET on 28 March, 00:00 CET on the 29th; the 29th ends at 22:00 UTC.
    at("2026-03-28T22:59:00Z");
    at("2026-03-28T23:00:00Z");
    at("2026-03-29T21:59:00Z");
    at("2026-03-29T22:00:00Z");
    write_file(&dir.file("projects/p/s.jsonl"), &log);
    let cache = dir.file("cache.json");
    let h = read_history(&claude_source(dir.path()), &options_in(&cache, warsaw));
    assert_eq!(day_requests(&h, date(2026, 10, 24)), 1);
    assert_eq!(day_requests(&h, date(2026, 10, 25)), 3);
    assert_eq!(day_requests(&h, date(2026, 10, 26)), 1);
    assert_eq!(day_requests(&h, date(2026, 3, 28)), 1);
    assert_eq!(day_requests(&h, date(2026, 3, 29)), 2);
    assert_eq!(day_requests(&h, date(2026, 3, 30)), 1);
    // The same cache in UTC: other days.
    let utc = read(&claude_source(dir.path()), &cache);
    assert_eq!(day_requests(&utc, date(2026, 10, 24)), 2);
}

#[test]
fn quarter_hour_zones() {
    let kathmandu = TimeZone::get("Asia/Kathmandu").expect("the zone"); // +05:45
    let dir = TempDir::new();
    let a = ClaudeUse {
        time: "2026-11-24T18:14:59Z".to_owned(), // 23:59:59
        ..ClaudeUse::default()
    };
    let b = ClaudeUse {
        time: "2026-11-24T18:15:00Z".to_owned(), // 00:00 on the 25th
        ..a.numbered(2)
    };
    write_file(
        &dir.file("projects/p/s.jsonl"),
        &[claude_line(&a), claude_line(&b)].concat(),
    );
    let h = read_history(
        &claude_source(dir.path()),
        &options_in(&dir.file("cache.json"), kathmandu),
    );
    assert_eq!(day_requests(&h, date(2026, 11, 24)), 1);
    assert_eq!(day_requests(&h, date(2026, 11, 25)), 1);
}

#[test]
fn retention() {
    let dir = TempDir::new();
    let old = ClaudeUse {
        time: "2025-01-01T10:00:00Z".to_owned(), // older than RETENTION_DAYS before "now" (2026-11-25)
        ..ClaudeUse::default()
    };
    let recent = ClaudeUse::default().numbered(2);
    write_file(
        &dir.file("projects/p/s.jsonl"),
        &[claude_line(&old), claude_line(&recent)].concat(),
    );
    let cache = dir.file("cache.json");
    let h = read(&claude_source(dir.path()), &cache);
    assert_eq!(requests(&h), 1);
    assert_eq!(h.days[0].date, date(2026, 11, 24));
    // Exactly RETENTION_DAYS before "now": still in the history.
    let edge_ms = now_ms() - RETENTION_DAYS * 24 * 3600 * 1000;
    let edge = ClaudeUse {
        time: jiff::Timestamp::from_millisecond(edge_ms)
            .unwrap()
            .to_string(),
        ..recent.numbered(3)
    };
    write_file(&dir.file("projects/p/t.jsonl"), &claude_line(&edge));
    let with_edge = read(&claude_source(dir.path()), &cache);
    assert_eq!(requests(&with_edge), 2);
    // A second before it: out.
    let before = ClaudeUse {
        time: jiff::Timestamp::from_millisecond(edge_ms - 1000)
            .unwrap()
            .to_string(),
        ..recent.numbered(4)
    };
    write_file(&dir.file("projects/p/u.jsonl"), &claude_line(&before));
    assert_eq!(requests(&read(&claude_source(dir.path()), &cache)), 2);
}

#[cfg(unix)]
#[test]
fn symlink_out_of_folder() {
    use std::os::unix::fs::symlink;
    let dir = TempDir::new();
    write_file(
        &dir.file("elsewhere/secret.jsonl"),
        &claude_line(&ClaudeUse::default()),
    );
    write_file(&dir.file("projects/p/real.jsonl"), b"");
    std::fs::create_dir_all(dir.file("projects/q")).unwrap();
    symlink(
        dir.file("elsewhere/secret.jsonl"),
        dir.file("projects/q/link.jsonl"),
    )
    .unwrap();
    symlink(dir.file("elsewhere"), dir.file("projects/linkdir")).unwrap();
    let h = read(&claude_source(dir.path()), "");
    assert_eq!(requests(&h), 0);
    assert_eq!(h.files, 1);
    // A link to a file inside the folder is read.
    symlink(
        dir.file("projects/p/real.jsonl"),
        dir.file("projects/q/inside.jsonl"),
    )
    .unwrap();
    write_file(
        &dir.file("projects/p/real.jsonl"),
        &claude_line(&ClaudeUse::default().numbered(7)),
    );
    let h = read(&claude_source(dir.path()), "");
    assert_eq!(h.files, 2);
    assert_eq!(requests(&h), 1); // (once: the same message in both)
}

// ---- where the Rust differs from the C++, and the cache's format ---------------------------

#[test]
fn the_cache_has_the_c_plus_plus_keys() {
    let dir = TempDir::new();
    let a = ClaudeUse::default();
    write_file(&dir.file("projects/p/s.jsonl"), &claude_line(&a));
    let cache = dir.file("cache.json");
    read(&claude_source(dir.path()), &cache);
    let root = parse(&std::fs::read(&cache).unwrap()).unwrap();
    let keys = |o: &Object| o.keys().map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(
        keys(root.as_object().unwrap()),
        ["files", "prices", "source", "version"]
    );
    assert_eq!(root.get("version").to_int(), 3);
    assert_eq!(root.get("prices").to_qstring(), PRICES_AS_OF);
    assert_eq!(
        root.get("source").to_qstring(),
        claude_source(dir.path()).key()
    );
    let entry = &root.get("files").items()[0];
    assert_eq!(
        keys(entry.as_object().unwrap()),
        [
            "buckets",
            "compressed",
            "gone",
            "head",
            "headLength",
            "key",
            "keys",
            "mtime",
            "names",
            "offset",
            "project",
            "size",
            "skipped",
            "skipping"
        ]
    );
    // (No Codex state: no "codex" member.)
    assert_eq!(
        entry.get("key").to_qstring(),
        dir.file("projects/p/s.jsonl")
    );
    assert_eq!(entry.get("head").to_qstring().len(), 40); // SHA-1 in hex
    assert_eq!(entry.get("keys").to_qstring().len(), 12); // one 8-byte key in base64
    let bucket = &entry.get("buckets").items()[0];
    assert_eq!(bucket.items().len(), 12);
    // The compact JSON has no white space.
    let text = std::fs::read_to_string(&cache).unwrap();
    assert!(!text.contains('\n') && !text.contains(": "), "{text}");
}

#[test]
fn a_cache_the_c_plus_plus_wrote_is_read() {
    // The shape `fileJson` writes, by hand: names once, buckets by their index, a head hash in
    // hex, keys in base64.
    let dir = TempDir::new();
    let file = dir.file("projects/p/s.jsonl");
    write_file(&file, &claude_line(&ClaudeUse::default()));
    let meta = std::fs::metadata(&file).unwrap();
    let mtime = meta
        .modified()
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let slot =
        (brulion_agentlimits::iso_text_ms("2026-11-24T10:00:00Z").unwrap()) / (15 * 60 * 1000);
    let cache = dir.file("cpp.json");
    let text = format!(
        r#"{{"files":[{{"buckets":[[{slot},0,1,0,100,50,0,0,0,0,1,0]],"compressed":false,"gone":false,"head":"","headLength":0,"key":"{file}","keys":"","mtime":{mtime},"names":["claude-opus-5-5","/home/ola/Notatki"],"offset":{size},"project":"/home/ola/Notatki","size":{size},"skipped":0,"skipping":false}}],"prices":"{PRICES_AS_OF}","source":{source},"version":3}}"#,
        size = meta.len(),
        source = to_json(&s(&claude_source(dir.path()).key()), JsonFormat::Compact),
    );
    write_file(&cache, text.as_bytes());
    let (h, stats) = read_stats(&claude_source(dir.path()), &cache);
    assert!(!stats.cache_rebuilt);
    assert_eq!(stats.files_read, 0);
    let t = total_of(&h);
    assert_eq!(t.tokens.requests, 1);
    assert_eq!(t.tokens.input, 100);
    assert_eq!(t.tokens.output, 50);
    assert_eq!(h.days[0].model, "claude-opus-5-5");
    assert_eq!(h.days[0].project, "/home/ola/Notatki");
    assert_eq!(h.days[0].date, date(2026, 11, 24));
}

#[test]
fn a_cache_written_twice_is_the_same() {
    // (The C++'s buckets are in QHash order; here in key order: the same bytes every time.)
    let dir = TempDir::new();
    let a = ClaudeUse::default();
    let mut log = Vec::new();
    for i in 1..=30u32 {
        let u = ClaudeUse {
            time: format!("2026-11-24T{:02}:{:02}:00Z", i % 24, (i * 7) % 60),
            model: format!("model-{}", i % 3),
            ..a.numbered(i)
        };
        log.extend(claude_line(&u));
    }
    write_file(&dir.file("projects/p/s.jsonl"), &log);
    let one = dir.file("one.json");
    let two = dir.file("two.json");
    read(&claude_source(dir.path()), &one);
    read(&claude_source(dir.path()), &two);
    // (Each cache names its source: the same source, the same bytes.)
    let first = std::fs::read(&one).unwrap();
    let second = std::fs::read(&two).unwrap();
    assert_eq!(first, second);
}

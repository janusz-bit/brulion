//! `tst_agentusage.cpp`'s `readerRhythm` and `readerCancelled`: the reader's five-minute rhythm
//! per source, a reading the host runs on its own thread, a cancelled one.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use brulion_agentusage::{ReadStats, Source, UsageReader, cache_file_for, read_history_with};
use brulion_host::testing::FixedClock;
use common::*;

fn clock() -> Arc<FixedClock> {
    Arc::new(FixedClock::new(
        jiff::civil::date(2026, 11, 25).at(12, 0, 0, 0),
        now_ms(),
    ))
}

#[test]
fn reader_rhythm() {
    let dir = TempDir::new();
    write_file(
        &dir.file("projects/p/s.jsonl"),
        &claude_line(&ClaudeUse::default()),
    );
    let clock = clock();
    let mut reader = UsageReader::new(&dir.file("cache"), clock.clone());
    let source = claude_source(dir.path());
    assert_eq!(reader.history(&source).read_at_ms, None);
    // A reading starts; one at a time, even forced.
    let job = reader.refresh(&source, false).expect("a reading");
    assert!(reader.busy(&source));
    assert!(reader.refresh(&source, true).is_none());
    assert_eq!(reader.requested_at_ms(&source), Some(now_ms()));
    // The host runs it on a thread of its own.
    let outcome = std::thread::spawn(move || job.run()).join().unwrap();
    assert_eq!(outcome.stats.files_read, 1);
    reader.finished(outcome);
    assert!(!reader.busy(&source));
    assert_eq!(total_of(&reader.history(&source)).tokens.requests, 1);
    assert_eq!(reader.history(&source).read_at_ms, Some(now_ms()));
    let changed = reader.take_changed();
    assert!(changed.len() >= 2);
    assert_eq!(changed[0], source.key());
    assert!(reader.take_changed().is_empty());
    assert!(std::path::Path::new(&cache_file_for(&dir.file("cache"), &source)).exists());

    // Within five minutes: not again, unless forced.
    clock.advance(60_000);
    assert!(reader.refresh(&source, false).is_none());
    let job = reader.refresh(&source, true).expect("a forced reading");
    reader.finished(job.run());
    assert!(!reader.busy(&source));
    clock.advance(5 * 60_000);
    let job = reader.refresh(&source, false).expect("after five minutes");
    let outcome = job.run();
    // (Nothing changed on the disk: the cache answers without opening a file.)
    assert_eq!(outcome.stats.files_read, 0);
    reader.finished(outcome);
    assert!(!reader.busy(&source));
    assert!(reader.refresh(&Source::default(), false).is_none());
    assert_eq!(reader.requested_at_ms(&Source::default()), None);
}

#[test]
fn a_source_is_its_own() {
    let dir = TempDir::new();
    let mut reader = UsageReader::new("", clock());
    let claude = claude_source(dir.path());
    let codex = codex_source(dir.path());
    let a = reader.refresh(&claude, false).expect("a reading");
    let b = reader
        .refresh(&codex, false)
        .expect("another source, another reading");
    assert_ne!(a.key(), b.key());
    assert!(reader.busy(&claude) && reader.busy(&codex));
    // No cache folder: none written, the history read all the same.
    let outcome = a.run();
    assert!(outcome.history.error.is_empty());
    reader.finished(outcome);
    reader.finished(b.run());
    assert!(!reader.busy(&claude) && !reader.busy(&codex));
    assert!(!std::path::Path::new(&dir.file("agent-usage")).exists());
}

#[test]
fn the_days_are_the_readers_zone() {
    let dir = TempDir::new();
    let u = ClaudeUse {
        time: "2026-11-24T23:30:00Z".to_owned(),
        ..ClaudeUse::default()
    };
    write_file(&dir.file("projects/p/s.jsonl"), &claude_line(&u));
    let mut reader = UsageReader::new("", clock());
    reader.set_time_zone(jiff::tz::TimeZone::get("Europe/Warsaw").unwrap());
    let source = claude_source(dir.path());
    let job = reader.refresh(&source, false).unwrap();
    reader.finished(job.run());
    // 23:30 UTC is half past midnight in Warsaw: the 25th.
    let h = reader.history(&source);
    assert_eq!(h.days[0].date, jiff::civil::date(2026, 11, 25));
}

fn big_log() -> Vec<u8> {
    let mut log = Vec::new();
    for i in 0..1000 {
        log.extend(claude_line(&ClaudeUse::default().numbered(i)));
    }
    log
}

#[test]
fn reader_cancelled() {
    // A reader dropped while it reads cancels; a cancelled reading writes no cache.
    let dir = TempDir::new();
    let log = big_log();
    for f in 0..10 {
        write_file(&dir.file(&format!("projects/p/s{f}.jsonl")), &log);
    }
    let job = {
        let mut reader = UsageReader::new(&dir.file("cache"), clock());
        reader
            .refresh(&claude_source(dir.path()), false)
            .expect("a reading")
        // (The reader is dropped here, the reading on its way.)
    };
    let outcome = job.run();
    assert_eq!(outcome.history.error, "cancelled");
    assert!(outcome.stats.cancelled);
    assert!(!std::path::Path::new(&dir.file("cache")).exists());

    let cancel = AtomicBool::new(true);
    let mut o = options(&dir.file("other.json"));
    o.cancel = Some(&cancel);
    let mut stats = ReadStats::default();
    let h = read_history_with(&claude_source(dir.path()), &o, &mut stats);
    assert_eq!(h.error, "cancelled");
    assert!(stats.cancelled);
    assert!(!std::path::Path::new(&dir.file("other.json")).exists());
    cancel.store(false, Ordering::Relaxed);
    let h = read_history_with(&claude_source(dir.path()), &o, &mut stats);
    assert!(h.error.is_empty());
    assert!(std::path::Path::new(&dir.file("other.json")).exists());
}

#[test]
fn a_cancelled_reading_keeps_the_last_history() {
    let dir = TempDir::new();
    write_file(
        &dir.file("projects/p/s.jsonl"),
        &claude_line(&ClaudeUse::default()),
    );
    let clock = clock();
    let mut reader = UsageReader::new("", clock.clone());
    let source = claude_source(dir.path());
    let job = reader.refresh(&source, false).unwrap();
    reader.finished(job.run());
    assert_eq!(total_of(&reader.history(&source)).tokens.requests, 1);
    clock.advance(10 * 60_000);
    let job = reader.refresh(&source, false).unwrap();
    reader.cancel_all();
    let outcome = job.run();
    assert_eq!(outcome.history.error, "cancelled");
    reader.finished(outcome);
    // Not busy any more, the earlier history still there.
    assert!(!reader.busy(&source));
    assert_eq!(total_of(&reader.history(&source)).tokens.requests, 1);
    assert!(reader.history(&source).error.is_empty());
}

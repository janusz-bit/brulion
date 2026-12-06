//! `tests/core/speech/tst_speech_live.cpp`, the half about the threads on a busy processor
//! (`load.h`): /proc/stat's and /proc/<pid>/stat's lines (names with spaces and parentheses, old
//! kernels, garbage), what others kept busy between two looks, the threads chosen from it.

use std::path::PathBuf;

use brulion_host::testing::FixedClock;
use brulion_speech::{
    CpuSample, CpuTimes, MAX_SPEECH_THREADS, SELF_FILE, STAT_FILE, others_busy, parse_proc_stat,
    parse_process_time, sample_cpu, speech_threads,
};

fn clock() -> FixedClock {
    FixedClock::new(jiff::civil::date(2026, 12, 6).at(9, 0, 0, 0), 0)
}

/// A row of the table: its name, the text read and (busy, total) when it is a line of the processor.
type StatRow<'a> = (&'a str, &'a [u8], Option<(i64, i64)>);

#[test]
fn proc_stat() {
    let rows: [StatRow; 7] = [
        (
            "Linux 6",
            b"cpu  4705 356 584 3699 23 23 0 0 0 0\ncpu0 1 2 3 4 5 6 7 8 9 10\n",
            Some((5668, 9390)),
        ),
        ("an old kernel", b"cpu 10 0 5 85", Some((15, 100))),
        ("not the processor", b"intr 12345 0 0", None),
        ("words", b"cpu a b c d", None),
        ("too short", b"cpu 1 2", None),
        ("negative", b"cpu 1 -2 3 4", None),
        ("empty", b"", None),
    ];
    for (name, text, expected) in rows {
        assert_eq!(
            parse_proc_stat(text),
            expected.map(|(busy, total)| CpuTimes { busy, total }),
            "{name}"
        );
    }
}

#[test]
fn proc_stat_beyond_the_rows() {
    // The guest columns are inside user and nice; a line of every field; white space as the
    // kernel and Qt's `simplified()` see it; a number with a sign or trailing garbage.
    assert_eq!(
        parse_proc_stat(b"cpu\t1  2\t3 4 5 6 7 8 900 1000"),
        Some(CpuTimes {
            busy: 1 + 2 + 3 + 6 + 7 + 8,
            total: 1 + 2 + 3 + 6 + 7 + 8 + 4 + 5
        })
    );
    assert_eq!(
        parse_proc_stat(b"cpu +1 0 0 0"),
        Some(CpuTimes { busy: 1, total: 1 })
    );
    assert_eq!(parse_proc_stat(b"cpu 1x 0 0 0"), None);
    assert_eq!(parse_proc_stat(b"cpu0 1 2 3 4 5"), None);
    assert_eq!(parse_proc_stat(b"cpu 99999999999999999999 0 0 0"), None);
    assert_eq!(parse_proc_stat(b"\ncpu 1 2 3 4"), None);
}

#[test]
fn process_time() {
    let rows: [(&str, &[u8], i64); 5] = [
        (
            "a process",
            b"1234 (brulion) S 1 1234 1234 0 -1 4194560 100 0 0 0 250 50 0 0 20 0 8 0",
            300,
        ),
        (
            "a name with spaces and parentheses",
            "77 (głos (test) 2) R 1 77 77 0 -1 0 1 0 0 0 7 3 0 0 20 0 1 0".as_bytes(),
            10,
        ),
        ("too short", b"1 (x) S 1 2", -1),
        ("no name", b"garbage", -1),
        ("not numbers", b"1 (x) S 1 1 1 0 -1 0 1 0 0 0 a b", -1),
    ];
    for (name, text, ticks) in rows {
        assert_eq!(parse_process_time(text), ticks, "{name}");
    }
    // Negative times are none.
    assert_eq!(
        parse_process_time(b"1 (x) S 1 1 1 0 -1 0 1 0 0 0 -5 7 0 0"),
        -1
    );
}

/// A folder in the temporary directory, removed at the end.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let path = std::env::temp_dir().join(format!(
            "brulion-speech-load-{}-{nanos:x}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().to_string()
    }

    fn write(&self, name: &str, bytes: &[u8]) {
        std::fs::write(self.file(name), bytes).unwrap();
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn others_busy_between_two_looks() {
    let dir = TempDir::new();
    let clock = clock();
    dir.write("stat", b"cpu  700 0 300 3000 0 0 0 0\n");
    dir.write("self", b"9 (brulion) S 1 9 9 0 -1 0 0 0 0 0 80 20 0 0\n");
    let before = sample_cpu(&dir.file("stat"), &dir.file("self"), &clock);
    assert!(before.is_valid());
    clock.advance(1000);
    // 400 ticks passed on 4 processors (one tenth of a second each): 300 busy, 100 of them ours.
    dir.write("stat", b"cpu  900 0 400 3100 0 0 0 0\n");
    dir.write("self", b"9 (brulion) S 1 9 9 0 -1 0 0 0 0 0 150 50 0 0\n");
    let after = sample_cpu(&dir.file("stat"), &dir.file("self"), &clock);
    assert_eq!(after.at_ms - before.at_ms, 1000);
    assert_eq!(others_busy(&before, &after, 4), 2.0);
    // Ours alone: nobody else.
    dir.write("self", b"9 (brulion) S 1 9 9 0 -1 0 0 0 0 0 300 100 0 0\n");
    let ours = sample_cpu(&dir.file("stat"), &dir.file("self"), &clock);
    assert_eq!(others_busy(&before, &ours, 4), 0.0);
    // Not known: a system that tells nothing, no time passed.
    let none = sample_cpu(&dir.file("nie ma"), &dir.file("self"), &clock);
    assert!(!none.is_valid());
    assert_eq!(others_busy(&none, &after, 4), -1.0);
    assert_eq!(others_busy(&after, &after, 4), -1.0);
    assert_eq!(others_busy(&before, &after, 0), -1.0);
    // This machine's own files, where it has them (Linux, Android).
    if std::path::Path::new(STAT_FILE).exists() && std::path::Path::new(SELF_FILE).exists() {
        assert!(sample_cpu(STAT_FILE, SELF_FILE, &clock).is_valid());
    }
}

#[test]
fn others_busy_beyond_the_rows() {
    let sample = |busy: i64, total: i64, own: i64| CpuSample {
        all: Some(CpuTimes { busy, total }),
        own,
        at_ms: 0,
    };
    // Others busy more than the time that passed cannot be: at most all the processors.
    assert_eq!(others_busy(&sample(0, 0, 0), &sample(900, 100, 0), 4), 4.0);
    // The process itself ran more than the processor was busy: nobody else.
    assert_eq!(others_busy(&sample(0, 0, 0), &sample(50, 100, 80), 4), 0.0);
    // The counters went back (a reboot between two looks, a negative difference): not known.
    assert_eq!(
        others_busy(&sample(100, 200, 5), &sample(50, 300, 9), 4),
        -1.0
    );
    assert_eq!(
        others_busy(&sample(0, 200, 5), &sample(50, 100, 9), 4),
        -1.0
    );
    assert_eq!(others_busy(&sample(0, 0, 9), &sample(50, 100, 5), 4), -1.0);
    // A sample without the process's own time is no sample.
    assert!(!sample(1, 2, -1).is_valid());
    assert!(!CpuSample::default().is_valid());
}

#[test]
fn threads() {
    let rows: [(&str, i32, i32, f64, i32); 9] = [
        ("fast cores, load not known", 4, 8, -1.0, 4),
        ("at most four", 8, 16, 0.3, 4),
        ("no fast cores told: half", 0, 4, -1.0, 2),
        ("a phone's four fast cores", 4, 8, 1.2, 4),
        ("a busy Raspberry Pi", 4, 4, 3.6, 1),
        ("one core taken", 4, 4, 1.4, 3),
        ("two fast cores", 2, 8, 0.0, 2),
        ("load 65 on 16 cores", 4, 16, 65.0, 1),
        ("one processor", 0, 1, -1.0, 1),
    ];
    for (name, fast, cpus, busy, threads) in rows {
        assert_eq!(speech_threads(fast, cpus, busy), threads, "{name}");
    }
    assert_eq!(MAX_SPEECH_THREADS, 4);
}

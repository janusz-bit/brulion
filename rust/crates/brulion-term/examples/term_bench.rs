//! The terminal's throughput for scripts/term-bench.py: each file given is fed to a new 120 × 40
//! terminal with a 5000-line scrollback in 4 KB reads (a pty's), `runs` times; prints
//! "<file> <nanoseconds>" per run.

use std::time::Instant;

use brulion_term::Terminal;

fn main() {
    let mut args = std::env::args().skip(1);
    let runs: usize = args.next().and_then(|r| r.parse().ok()).unwrap_or(1);
    for file in args {
        let data = std::fs::read(&file).expect("workload");
        for _ in 0..runs {
            let mut t = Terminal::new(120, 40, 5000);
            let timer = Instant::now();
            for chunk in data.chunks(4096) {
                t.feed(chunk);
                // (Replies and title changes go to the host: taken as it would take them.)
                let _ = t.take_events();
            }
            let elapsed = timer.elapsed().as_nanos();
            std::hint::black_box(t.screen().cursor_row());
            println!("{file} {elapsed}");
        }
    }
}

//! The differential test: every input of `qt_oracle.txt.gz` (written by `oracle/generate.py` from
//! what the C++ codethreads module answered in UTC: thread pages' states and edits, sections,
//! snooze presets and phrases, the settling and cleanup rules, times) gives the same answer here,
//! compared by the SHA-256 of the answer written in the format `oracle/oracle.cpp` writes. Set
//! BRULION_CODETHREADS_DUMP to a folder to have the answers that differ written there
//! (`NNNNN.txt`).

use std::io::{BufRead, BufReader};

use brulion_codethreads::*;
use brulion_dates::Now;
use jiff::civil::DateTime;
use sha2::{Digest, Sha256};

const F: char = '\u{1f}';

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

fn t(d: Option<DateTime>) -> String {
    d.map_or_else(|| "-".to_owned(), format_time)
}

fn at(s: &str) -> Option<DateTime> {
    if s.is_empty() { None } else { parse_time(s) }
}

/// `QString::toInt()` of the corpus's numbers (0 when it is none, as Qt gives).
fn int(s: &str) -> i64 {
    i64::from(brulion_qt::string_to_i32(s).unwrap_or(0))
}

fn pr_number(pr: PullRequest) -> i32 {
    match pr {
        PullRequest::None => 0,
        PullRequest::Open => 1,
        PullRequest::Merged => 2,
        PullRequest::Closed => 3,
    }
}

fn cleanup_text(c: Cleanup) -> String {
    match c {
        Cleanup::Never => "0:0".into(),
        Cleanup::Merged => "1:0".into(),
        Cleanup::Days(d) => format!("2:{d}"),
    }
}

fn answer(mode: &str, input: &str) -> String {
    let f: Vec<&str> = input.split(F).collect();
    let field = |i: usize| f.get(i).copied().unwrap_or("");
    match mode {
        "state" => {
            let s = read_state(input);
            format!(
                "{}{F}{}{F}{}",
                t(s.settled),
                t(s.snoozed_until),
                b(s.never_auto_settle)
            )
        }
        "edit" => {
            let c = field(0);
            let when = at(field(1));
            [
                // (`settle` with no time writes an empty key: the C++'s invalid QDateTime.)
                when.map_or_else(
                    || {
                        brulion_chat::set_field(
                            &brulion_chat::set_field(c, SNOOZED_KEY, ""),
                            SETTLED_KEY,
                            "",
                        )
                    },
                    |w| settle(c, w),
                ),
                unsettle(c),
                snooze(c, when),
                wake(c),
                set_never_auto_settle(c, true),
                set_never_auto_settle(c, false),
                reactivated(c),
            ]
            .join(&F.to_string())
        }
        "section" => {
            let s = State {
                settled: at(field(0)),
                snoozed_until: at(field(1)),
                never_auto_settle: false,
            };
            let facts = Facts {
                pinned: field(2) == "1",
                archived: field(3) == "1",
                needs_user: field(4) == "1",
            };
            section_name(section_of(&s, &facts, at(field(5)).unwrap())).into()
        }
        "snooze" => {
            let now = Now::floating(at(field(1)).unwrap());
            snooze_end(field(0), &now).map_or_else(|| "none".to_owned(), |e| t(Some(e)))
        }
        "rules" => {
            let s = State {
                settled: at(field(0)),
                snoozed_until: None,
                never_auto_settle: field(1) == "1",
            };
            let facts = Facts {
                archived: field(2) == "1",
                ..Facts::default()
            };
            let now = at(field(4)).unwrap();
            let days = int(field(5));
            let busy = field(6) == "1";
            let pr = pull_request_of(field(7));
            let cleanup = cleanup_of(field(8));
            let changes = int(field(9));
            [
                b(settles_from_inactivity(
                    &s,
                    &facts,
                    at(field(3)),
                    now,
                    days,
                    busy,
                ))
                .to_owned(),
                b(settles_from_pull_request(&s, &facts, pr, busy)).to_owned(),
                pr_number(pr).to_string(),
                cleanup_text(cleanup),
                b(removes_worktree(
                    &s,
                    pr,
                    cleanup,
                    now,
                    changes,
                    field(10) == "1",
                ))
                .to_owned(),
                b(removes_idle_worktree(
                    at(field(3)),
                    days,
                    now,
                    changes,
                    field(11) == "1",
                ))
                .to_owned(),
            ]
            .join(&F.to_string())
        }
        "time" => t(parse_time(input)),
        _ => "?".into(),
    }
}

#[test]
fn answers_as_the_cpp_module() {
    let file = std::fs::File::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/qt_oracle.txt.gz"
    ))
    .expect("fixture");
    let dump = std::env::var_os("BRULION_CODETHREADS_DUMP");
    let (mut rows, mut failures) = (0, Vec::new());
    for (i, line) in BufReader::new(flate2::read::GzDecoder::new(file))
        .lines()
        .enumerate()
    {
        let line = line.unwrap();
        let mut parts = line.split('\t');
        let (mode, input, expected) = (
            parts.next().unwrap(),
            parts.next().unwrap(),
            parts.next().unwrap(),
        );
        let input = String::from_utf8(unhex(input)).expect("UTF-8 input");
        let got = answer(mode, &input);
        rows += 1;
        if hex(&Sha256::digest(got.as_bytes())) != expected {
            if let Some(dir) = &dump {
                std::fs::create_dir_all(dir).unwrap();
                std::fs::write(std::path::Path::new(dir).join(format!("{i:05}.txt")), &got)
                    .unwrap();
            }
            failures.push(format!("{i} {mode}"));
        }
    }
    assert!(rows > 5000, "{rows} rows");
    assert!(
        failures.is_empty(),
        "{} of {rows} differ: {:?}",
        failures.len(),
        &failures[..failures.len().min(30)]
    );
}

//! The differential test: every input of `qt_oracle.txt.gz` (written by `oracle/generate.py` from
//! what the C++ comments module answered: generated comment files and their mutations,
//! serialisations over previous files, ids, threads) gives the same answer here — compared by the
//! SHA-256 of the answer, written in the format `oracle/oracle.cpp` writes. Set
//! BRULION_COMMENTS_DUMP to a folder to have the answers that differ written there (`NNNN.txt`).
//!
//! One departure on purpose: an answer that sorts before the comment it answers (in the same
//! second, or by a clock that was behind) joins that comment's thread here, where the C++ started
//! a thread of its own; and of two comments of one id (which a store never has: ids are file
//! names) an answer joins its own parent's thread, where the C++ took the thread last started by
//! a comment of its root's id. So the threads inputs are checked against [`cpp_threads_of`], the
//! C++'s grouping kept here, and `threads_of` gives the same answer for every one of them but
//! those departures ([`departs`]), which are counted.

use brulion_comments::*;
use jiff::tz::TimeZone;
use sha2::{Digest, Sha256};

const F: char = '\u{1f}';
const R: char = '\u{1e}';

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `oracle.cpp`'s `timeText`: "yyyy-MM-ddTHH:mm:ss.zzz <L|U|O<offset>>" or "-".
fn time_text(c: &Comment) -> String {
    let Some(t) = c.created else {
        return "-".to_owned();
    };
    let zone = match c.created_offset {
        None => "L".to_owned(),
        Some(0) => "U".to_owned(),
        Some(s) => format!("O{s}"),
    };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03} {zone}",
        t.year(),
        t.month(),
        t.day(),
        t.hour(),
        t.minute(),
        t.second(),
        t.subsec_nanosecond() / 1_000_000
    )
}

/// A comment's instant in ms, its local time read in UTC (as `threads_of` is given here).
fn instant_ms(c: &Comment) -> Option<i64> {
    let t = c.created?;
    let offset = jiff::tz::Offset::from_seconds(c.created_offset.unwrap_or(0)).ok()?;
    Some(offset.to_timestamp(t).ok()?.as_millisecond())
}

/// The C++'s `threadsOf`: in the order of their instants, an answer joins the thread of a comment
/// seen before it; one answering a comment not seen yet starts a thread of its own.
fn cpp_threads_of(mut comments: Vec<Comment>) -> Vec<Thread> {
    comments.sort_by_cached_key(instant_ms);
    let mut root_of: std::collections::HashMap<String, String> = Default::default();
    let mut thread_at: std::collections::HashMap<String, usize> = Default::default();
    let mut threads: Vec<Thread> = Vec::new();
    for c in comments {
        let root = root_of.get(&c.reply_to).cloned().unwrap_or_default();
        if c.reply_to.is_empty() || root.is_empty() {
            root_of.insert(c.id.clone(), c.id.clone());
            thread_at.insert(c.id.clone(), threads.len());
            threads.push(Thread {
                first: c,
                replies: Vec::new(),
            });
            continue;
        }
        root_of.insert(c.id.clone(), root.clone());
        threads[thread_at[&root]].replies.push(c);
    }
    threads
}

/// Whether `threads_of` departs from the C++ on purpose for `comments`: an answer in them names
/// a comment that sorts after it and none before it, or two of them share an id.
fn departs(comments: &[Comment]) -> bool {
    let mut ids: Vec<&str> = comments.iter().map(|c| c.id.as_str()).collect();
    ids.sort_unstable();
    if ids.windows(2).any(|w| w[0] == w[1]) {
        return true;
    }
    let mut sorted: Vec<&Comment> = comments.iter().collect();
    sorted.sort_by_cached_key(|c| instant_ms(c));
    sorted.iter().enumerate().any(|(i, c)| {
        !c.reply_to.is_empty()
            && !sorted[..i].iter().any(|p| p.id == c.reply_to)
            && sorted[i + 1..].iter().any(|p| p.id == c.reply_to)
    })
}

fn threads_text(threads: &[Thread]) -> String {
    threads
        .iter()
        .map(|t| {
            let replies: Vec<&str> = t.replies.iter().map(|c| c.id.as_str()).collect();
            format!("{}:{}", t.first.id, replies.join(","))
        })
        .collect::<Vec<_>>()
        .join("|")
}

fn threads_input(input: &str) -> Vec<Comment> {
    input
        .split(R)
        .map(|record| {
            let r: Vec<&str> = record.split(F).collect();
            let (created, created_offset) = parse_created(r.get(1).copied().unwrap_or(""));
            Comment {
                id: r[0].into(),
                created,
                created_offset,
                reply_to: r.get(2).copied().unwrap_or("").into(),
                ..Default::default()
            }
        })
        .collect()
}

fn answer(mode: &str, input: &str) -> String {
    let f: Vec<&str> = input.split(F).collect();
    let at = |i: usize| f.get(i).copied().unwrap_or("");
    match mode {
        "parse" => match parse_comment(at(0), at(1)) {
            None => "0".to_owned(),
            Some(c) => [
                "1".to_owned(),
                c.id.clone(),
                c.note.clone(),
                c.block.clone(),
                c.author.clone(),
                time_text(&c),
                c.reply_to.clone(),
                if c.resolved { "1" } else { "0" }.to_owned(),
                c.text.clone(),
            ]
            .join(&F.to_string()),
        },
        "ser" => {
            let (created, created_offset) = parse_created(at(3));
            let c = Comment {
                id: "x".into(),
                note: at(0).into(),
                block: at(1).into(),
                author: at(2).into(),
                created,
                created_offset,
                reply_to: at(4).into(),
                resolved: at(5) == "1",
                text: at(6).into(),
            };
            serialize_comment(&c, at(7))
        }
        "id" => {
            let d: Vec<i32> = at(0)
                .split(['-', ' ', ':'])
                .map(|p| p.parse().expect("number"))
                .collect();
            let when = jiff::civil::date(d[0] as i16, d[1] as i8, d[2] as i8)
                .at(d[3] as i8, d[4] as i8, d[5] as i8, 0);
            new_comment_id(&when, at(1), at(2).parse().expect("random"))
        }
        "threads" => threads_text(&cpp_threads_of(threads_input(input))),
        _ => panic!("unknown mode {mode}"),
    }
}

#[test]
fn every_input_as_the_cpp_module_answers_it() {
    let dump = std::env::var("BRULION_COMMENTS_DUMP").ok();
    let mut differ = Vec::new();
    let mut rows = 0;
    let mut departing = 0;
    let mut fixture = String::new();
    std::io::Read::read_to_string(
        &mut flate2::read::GzDecoder::new(&include_bytes!("qt_oracle.txt.gz")[..]),
        &mut fixture,
    )
    .expect("gzip");
    for (i, line) in fixture.lines().enumerate() {
        let mut parts = line.split('\t');
        let (Some(mode), Some(input), Some(expected)) = (parts.next(), parts.next(), parts.next())
        else {
            panic!("{line}");
        };
        let input = String::from_utf8(unhex(input)).expect("UTF-8");
        if mode == "threads" {
            let list = threads_input(&input);
            let got = threads_text(&threads_of(list.clone(), &TimeZone::UTC));
            if got != threads_text(&cpp_threads_of(list.clone())) {
                assert!(departs(&list), "{i:04}: {got} departs from the C++");
                departing += 1;
            }
        }
        let got = answer(mode, &input);
        if sha256_hex(got.as_bytes()) != expected {
            if let Some(dir) = &dump {
                std::fs::create_dir_all(dir).expect("dump folder");
                std::fs::write(format!("{dir}/{i:04}.txt"), got.as_bytes()).expect("dump");
            }
            differ.push(format!(
                "{i:04} {mode} {:?}",
                input.chars().take(120).collect::<String>()
            ));
        }
        rows += 1;
    }
    assert_eq!(rows, 11975);
    assert_eq!(
        departing, 483,
        "threads inputs where threads_of departs from the C++ on purpose"
    );
    assert!(
        differ.is_empty(),
        "{} of {rows} differ:\n{}",
        differ.len(),
        differ
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

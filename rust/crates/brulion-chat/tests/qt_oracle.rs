//! The differential test: every input of `qt_oracle.txt` (written by `oracle/generate.py` from
//! what the C++ chat module answered: generated pages, their edits, titles, pictures, wakes) gives
//! the same answer here — compared by the SHA-256 of the answer, written in the format
//! `oracle/oracle.cpp` writes. An edit's page is "@<n>": the n-th parse row's page. Set
//! BRULION_CHAT_DUMP to a folder to have the answers that differ written there (`NNNN.txt`).

use brulion_chat::*;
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

fn b(v: bool) -> &'static str {
    if v { "1" } else { "0" }
}

fn time_of(text: &str) -> Option<DateTime> {
    if text.is_empty() {
        return None;
    }
    let d: Vec<i32> = text
        .split(['-', ' ', ':'])
        .map(|p| p.parse().expect("number"))
        .collect();
    let date = jiff::civil::Date::new(d[0] as i16, d[1] as i8, d[2] as i8).ok()?;
    Some(date.at(d[3] as i8, d[4] as i8, 0, 0))
}

fn time_text(t: Option<DateTime>) -> String {
    t.map_or("-".to_owned(), |t| {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            t.year(),
            t.month(),
            t.day(),
            t.hour(),
            t.minute()
        )
    })
}

fn flag_number(f: Flag) -> i32 {
    match f {
        Flag::None => 0,
        Flag::Reported => 1,
        Flag::Hidden => 2,
    }
}

fn conversation_text(c: &Conversation) -> String {
    let mut out = [
        c.page.clone(),
        c.partner.clone(),
        c.fork.clone(),
        c.parent.clone(),
        b(c.pinned).into(),
        b(c.archived).into(),
        c.side.clone(),
        c.side_from.to_string(),
        c.project.clone(),
        c.worktree.clone(),
        c.branch.clone(),
        c.computer.clone(),
    ]
    .join(&F.to_string());
    for m in &c.messages {
        out.push(R);
        out += &[
            if m.role == Role::User { "U" } else { "A" }.to_owned(),
            m.text.clone(),
            m.line.to_string(),
            m.end_line.to_string(),
            time_text(m.time),
            m.pictures.join("|"),
            flag_number(m.flag).to_string(),
            m.from.clone(),
            cost(m).to_string(),
        ]
        .join(&F.to_string());
    }
    out
}

fn history_text(h: &[HistoryMessage]) -> String {
    let mut out = String::new();
    for m in h {
        out.push(R);
        out += &format!(
            "{}{F}{}{F}{}{F}{}",
            m.role,
            m.content,
            m.images.join("|"),
            b(!m.images.is_empty())
        );
    }
    out
}

fn role(s: &str) -> Role {
    if s == "U" {
        Role::User
    } else {
        Role::Assistant
    }
}

/// `QString::toInt()` of the corpus's numbers (plain, maybe negative).
fn int(s: &str) -> i64 {
    s.parse().expect("number")
}

fn answer(mode: &str, input: &str) -> String {
    let f: Vec<&str> = input.split(F).collect();
    let at = |i: usize| f.get(i).copied().unwrap_or("");
    match mode {
        "parse" => {
            let c = parse(input);
            format!(
                "{}{R}prompts{F}{}{R}first{F}{}{F}{}{R}history{}{R}nopic{}",
                conversation_text(&c),
                prompts(&c).join(&F.to_string()),
                first_sent(&c, 30),
                first_sent(&c, 3000),
                history_text(&history(&c, 0, true)),
                history_text(&history(&c, 1, false))
            )
        }
        "append" => append_message(at(0), role(at(1)), at(2), time_of(at(3)), at(4)),
        "format" => format_message(role(at(0)), at(1), at(2), time_of(at(3)), at(4)),
        "new" => new_conversation(at(0), at(1), at(2), time_of(at(3)), at(4), at(5)),
        "field" => set_field(at(0), at(1), at(2)),
        "fm" => set_frontmatter_value(at(0), at(1), at(2)),
        "flag" => {
            let flag = match at(2) {
                "1" => Flag::Reported,
                "2" => Flag::Hidden,
                _ => Flag::None,
            };
            set_flag(at(0), int(at(1)) as i32, flag, at(3))
        }
        "mark" => set_mark(
            at(0),
            if at(1) == "P" {
                Mark::Pinned
            } else {
                Mark::Archived
            },
            at(2) == "1",
            at(3),
        ),
        "pictures" => {
            let (date, name) = split_title(input);
            format!(
                "{}{R}{}{R}{}{R}{}{R}{}{R}{}{R}{date}{F}{name}",
                pictures_in(input).join(&F.to_string()),
                without_pictures(input),
                quoted(input),
                wake_source(input),
                preview(input, 20),
                preview(input, 120)
            )
        }
        "title" => page_title(at(0), jiff::civil::date(2026, 11, 15), at(1)),
        "cut" => {
            // C++'s negative index: no such message.
            let index = usize::try_from(int(at(1))).unwrap_or(usize::MAX);
            format!(
                "{}{R}{}",
                truncated(at(0), index),
                forked(at(0), index, at(2))
            )
        }
        "side" => side_chat(at(0), at(1), at(2), time_of(at(3)), at(4)),
        "wake" => {
            let wake =
                [Wake::Answered, Wake::Failed, Wake::Asking, Wake::Stopped][int(at(0)) as usize];
            let held = [WakeHeld::No, WakeHeld::Limit, WakeHeld::Archived][int(at(4)) as usize];
            wake_message(wake, at(1), at(2), at(3), held, int(at(5)) as i32)
        }
        "with" => with_pictures(at(0), &f[1..]),
        _ => panic!("mode {mode}"),
    }
}

#[test]
fn every_input_as_the_cs() {
    let dump = std::env::var("BRULION_CHAT_DUMP").ok();
    let rows: Vec<(String, String, String)> = include_str!("qt_oracle.txt")
        .lines()
        .map(|line| {
            let mut parts = line.split('\t');
            let (Some(mode), Some(input), Some(expected)) =
                (parts.next(), parts.next(), parts.next())
            else {
                panic!("{line}");
            };
            let input = String::from_utf8(unhex(input)).expect("UTF-8");
            (mode.to_owned(), input, expected.to_owned())
        })
        .collect();
    let pages: Vec<&str> = rows
        .iter()
        .filter(|(mode, _, _)| mode == "parse")
        .map(|(_, input, _)| input.as_str())
        .collect();
    let mut differ = Vec::new();
    for (i, (mode, input, expected)) in rows.iter().enumerate() {
        // "@<n>" names a page among the parse rows.
        let input: String = input
            .split(F)
            .map(|field| {
                match field
                    .strip_prefix('@')
                    .and_then(|n| n.parse::<usize>().ok())
                {
                    Some(n) if mode != "parse" => pages[n].to_owned(),
                    _ => field.to_owned(),
                }
            })
            .collect::<Vec<_>>()
            .join(&F.to_string());
        let got = answer(mode, &input);
        if &sha256_hex(got.as_bytes()) != expected {
            if let Some(dir) = &dump {
                std::fs::create_dir_all(dir).expect("dump folder");
                std::fs::write(format!("{dir}/{i:04}.txt"), got.as_bytes()).expect("dump");
            }
            differ.push(format!(
                "{i:04} {mode} {:?}",
                input.chars().take(100).collect::<String>()
            ));
        }
    }
    assert_eq!(rows.len(), 5107);
    assert!(
        differ.is_empty(),
        "{} of {} differ:\n{}",
        differ.len(),
        rows.len(),
        differ
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

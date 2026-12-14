//! The differential test of the query parser and the full-text index: every input of
//! `qt_oracle.txt.gz` (written by `oracle/generate.py` from what the C++ index module answered:
//! queries, key tokens, notes with ```query blocks and the edits of their names, sessions of a
//! full-text index, search sections) gives the same answer here — compared by the SHA-256 of the
//! answer, written in the format `oracle/oracle.cpp` writes. Set BRULION_INDEX_DUMP to a folder
//! to have the answers that differ written there (`NNNNN.txt`).

use std::io::Read;

use brulion_index::query::*;
use brulion_index::search::{SearchIndex, decode_search, encode_search};
use brulion_markdown::{VaultConfig, parse_note};
use sha2::{Digest, Sha256};

const F: char = '\u{1f}';
const R: char = '\u{1e}';
const L: char = '\u{1d}';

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

fn join<T: AsRef<str>>(items: &[T], sep: char) -> String {
    let mut out = String::new();
    for (i, s) in items.iter().enumerate() {
        if i > 0 {
            out.push(sep);
        }
        out.push_str(s.as_ref());
    }
    out
}

fn query_text(q: &Query) -> String {
    let mut out: Vec<String> = vec![
        (q.kind as i32).to_string(),
        b(q.explicit_type).into(),
        (q.group as i32).to_string(),
        q.group_property.clone(),
        q.group_property_name.clone(),
        q.limit.map_or(-1, |l| l as i64).to_string(),
        (q.view as i32).to_string(),
    ];
    for f in &q.filters {
        let statuses: Vec<String> = f.statuses.iter().map(|s| (*s as i32).to_string()).collect();
        let priorities: Vec<String> = f
            .priorities
            .iter()
            .map(|p| (*p as i32).to_string())
            .collect();
        let dates: Vec<String> = f
            .dates
            .iter()
            .map(|d| format!("{}={}", d.op as i32, d.expr))
            .collect();
        let conditions: Vec<String> = f
            .conditions
            .iter()
            .map(|c| format!("{}={}={}={}", c.op as i32, c.value, c.to, b(c.quoted)))
            .collect();
        out.push(format!(
            "F{} {} {} {} {} {} {} {} {} {}",
            f.kind as i32,
            b(f.negate),
            join(&f.values, L),
            join(&statuses, L),
            join(&priorities, L),
            f.field as i32,
            join(&dates, L),
            f.property,
            f.property_name,
            join(&conditions, L)
        ));
    }
    for s in &q.sort {
        out.push(format!(
            "S{} {} {} {}",
            s.key as i32,
            b(s.descending),
            s.property,
            s.name
        ));
    }
    for c in &q.columns {
        out.push(format!(
            "C{}{L}{}{L}{}{L}{}{L}{}",
            c.kind as i32, c.name, c.property, c.formula, c.label
        ));
    }
    for s in &q.summaries {
        out.push(format!("M{}{L}{}", s.column, s.function));
    }
    join(&out, F)
}

fn hits_text(hits: &[brulion_index::search::Hit]) -> String {
    let out: Vec<String> = hits
        .iter()
        .map(|h| {
            format!(
                "{}{L}{}{L}{}{L}{}",
                h.id,
                g17(h.score),
                join(&h.terms, '|'),
                h.literal
            )
        })
        .collect();
    join(&out, F)
}

/// printf's `%.17g`.
fn g17(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let exp = v.abs().log10().floor() as i32;
    let e = format!("{:.16e}", v);
    let (mantissa, exponent) = e.split_once('e').expect("e");
    let exponent: i32 = exponent.parse().expect("exponent");
    let _ = exp;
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

fn answer(mode: &str, input: &[u8]) -> String {
    match mode {
        "parse" => {
            let input = std::str::from_utf8(input).expect("utf-8");
            match parse_query(input) {
                Ok(q) => format!("Q{}", query_text(&q)),
                Err(e) => format!("E{}", e.english()),
            }
        }
        "keys" => {
            let input = std::str::from_utf8(input).expect("utf-8");
            let toks: Vec<String> = query_key_tokens(input)
                .iter()
                .map(|k| {
                    format!(
                        "{}{L}{}{L}{}{L}{}{L}{}",
                        k.key,
                        k.from,
                        k.to,
                        k.value_from,
                        b(k.negated)
                    )
                })
                .collect();
            format!(
                "{}{R}{}{R}{}",
                join(&toks, F),
                query_property_key(input),
                query_summary_function(input)
            )
        }
        "names" => {
            let input = std::str::from_utf8(input).expect("utf-8");
            let (content, values) = input.split_once(F).unwrap_or((input, ""));
            let values: Vec<&str> = if values.is_empty() {
                Vec::new()
            } else {
                values.split(L).collect()
            };
            let names = find_query_names(content, None);
            let mut out = Vec::new();
            let mut edits = Vec::new();
            for (i, r) in names.iter().enumerate() {
                let value = if values.is_empty() {
                    ""
                } else {
                    values[i % values.len()]
                };
                out.push(format!(
                    "{}{L}{}{L}{}{L}{}{L}{}{L}{}{L}{}",
                    r.kind as i32,
                    r.value,
                    r.from,
                    r.to,
                    b(r.bracketed),
                    r.quote.map(String::from).unwrap_or_default(),
                    format_query_name(r, value)
                ));
                if !values.is_empty() {
                    edits.push(QueryNameEdit {
                        from: r.from,
                        to: r.to,
                        value: value.to_owned(),
                    });
                }
            }
            let (after, applied) = retarget_query_names(content, &edits);
            let note = parse_note(
                "a.md",
                content,
                &VaultConfig::default(),
                &jiff::tz::TimeZone::UTC,
            );
            format!(
                "{}{R}{}{R}{applied}{R}{after}",
                join(&out, F),
                b(has_query_blocks(content, &note))
            )
        }
        "search" => {
            let input = std::str::from_utf8(input).expect("utf-8");
            let mut s = SearchIndex::new();
            let mut out = Vec::new();
            for record in input.split(R) {
                let f: Vec<&str> = record.split(F).collect();
                let line = match f[0] {
                    "S" => {
                        let aliases: Vec<String> = if f[3].is_empty() {
                            Vec::new()
                        } else {
                            f[3].split(L).map(str::to_owned).collect()
                        };
                        s.set(f[1], f[2], &aliases, f[4]);
                        continue;
                    }
                    "X" => {
                        s.remove(f[1]);
                        continue;
                    }
                    "Z" => {
                        s.squeeze();
                        continue;
                    }
                    "Q" => hits_text(&s.search(f[1], f[2].parse().expect("limit"))),
                    "E" => hex(&encode_search(&s)),
                    "T" => join(&SearchIndex::tokenize(f[1]), L),
                    "D" => match decode_search(&encode_search(&s)) {
                        Some(d) => {
                            s = d;
                            "ok".into()
                        }
                        None => "fail".into(),
                    },
                    _ => "?".into(),
                };
                out.push(format!("{line} {} {}", s.len(), s.term_count()));
            }
            join(&out, R)
        }
        "decode" => {
            let bytes = unhex(std::str::from_utf8(input).expect("hex"));
            match decode_search(&bytes) {
                None => "fail".into(),
                Some(d) => format!("{}{R}{}", hex(&encode_search(&d)), d.len()),
            }
        }
        _ => "?".into(),
    }
}

/// The rows whose answer changed on purpose after the C++ module wrote the fixture: (row, the
/// SHA-256 of the answer now, why).
const CHANGED_SINCE: &[(usize, &str, &str)] = &[(
    9775,
    "8e09f79f885c06cb7253595f9a2c3a3dc8e25a3865b9a0f1cadf1487979b90bd",
    "`art:https://e.pl`: `art:` is German for `type:` now (docs/SYNTAX.md §10), so the error is \
     the value's (“Invalid value … in “art:””), not “Unknown key”",
)];

// The C++'s answers hash full-precision doubles from the platform's libm (ln: search's BM25 scores, which order the hits): dumped on
// Linux, 3 of 23861 rows (all searches) differ on Windows, whose MSVC runtime rounds them differently in the last digit
// (CI, 2026-12-05) — as the C++'s own would there.
#[cfg_attr(windows, ignore = "dumped with Linux's libm (full-precision doubles)")]
#[test]
fn answers_as_the_cpp_module() {
    let mut text = String::new();
    flate2::read::GzDecoder::new(&include_bytes!("qt_oracle.txt.gz")[..])
        .read_to_string(&mut text)
        .expect("fixture");
    let dump = std::env::var_os("BRULION_INDEX_DUMP");
    let mut differ = Vec::new();
    let mut count = 0;
    for (i, line) in text.lines().enumerate() {
        let mut parts = line.split('\t');
        let (mode, input, expected) = (
            parts.next().unwrap(),
            parts.next().unwrap(),
            parts.next().unwrap(),
        );
        let expected = CHANGED_SINCE
            .iter()
            .find(|(row, _, _)| *row == i)
            .map_or(expected, |(_, digest, _)| digest);
        let got = answer(mode, &unhex(input));
        let digest = hex(&Sha256::digest(got.as_bytes()));
        count += 1;
        if digest != expected {
            if let Some(dir) = &dump {
                std::fs::create_dir_all(dir).unwrap();
                std::fs::write(
                    std::path::Path::new(dir).join(format!("{i:05}.txt")),
                    got.as_bytes(),
                )
                .unwrap();
            }
            differ.push(format!("{i:05} {mode}"));
        }
    }
    assert!(count > 20000, "{count} inputs");
    assert!(
        differ.is_empty(),
        "{} of {count} differ: {:?}",
        differ.len(),
        &differ[..differ.len().min(40)]
    );
}

#[test]
fn g17_is_printf() {
    assert_eq!(g17(1.0), "1");
    assert_eq!(g17(0.5), "0.5");
    assert_eq!(g17(1.0 / 3.0), "0.33333333333333331");
    assert_eq!(g17(12.345678901234567), "12.345678901234567");
    assert_eq!(g17(1e-5), "1.0000000000000001e-05");
    assert_eq!(g17(123456789012345678.0), "1.2345678901234568e+17");
}

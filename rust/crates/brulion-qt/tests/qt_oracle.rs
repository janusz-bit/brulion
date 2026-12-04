//! The differential test: every row of `qt_oracle.txt` (written by `oracle/generate.py` from what
//! Qt 6.12 itself answered through `rust/tools/qt-oracle`) gives Qt's answer here.

use brulion_qt::{base64, *};

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn ok_or_err<T: std::fmt::Display>(v: Option<T>) -> String {
    v.map_or_else(|| "ERR".to_owned(), |v| format!("OK {v}"))
}

fn flag(b: bool) -> String {
    u8::from(b).to_string()
}

/// Our answer to one row, in the oracle's words.
fn answer(mode: &str, input: &[u8]) -> String {
    let text = || String::from_utf8(input.to_vec()).expect("UTF-8 input");
    let pair = || {
        let t = text();
        let (a, b) = t.split_once('\n').expect("two parts");
        (a.to_owned(), b.to_owned())
    };
    let base_and = || {
        let t = text();
        let (base, rest) = t.split_once(' ').expect("a base");
        (base.parse::<u32>().expect("base"), rest.to_owned())
    };
    match mode {
        "fromutf8" => hex(from_utf8(input).as_bytes()),
        "simplified" => hex(simplified(&text()).as_bytes()),
        "htmlescape" => hex(to_html_escaped(&text()).as_bytes()),
        "graphemes" => {
            let t = text();
            grapheme_boundaries(&t)
                .iter()
                .map(|&b| t[..b].encode_utf16().count().to_string())
                .collect::<Vec<_>>()
                .join(" ")
        }
        "arg" => {
            let t = text();
            let f: Vec<&str> = t.split('\u{1f}').collect();
            hex(arg(f[0], &f[1..]).as_bytes())
        }
        "icase" => {
            let (a, b) = pair();
            flag(eq_ignoring_case(&a, &b))
        }
        "icasestarts" => {
            let (a, b) = pair();
            flag(starts_with_ignoring_case(&a, &b))
        }
        "icaseends" => {
            let (a, b) = pair();
            flag(ends_with_ignoring_case(&a, &b))
        }
        "icasecontains" => {
            let (a, b) = pair();
            flag(contains_ignoring_case(&a, &b))
        }
        "strtoint" => ok_or_err(string_to_i32(&text())),
        "strtoll" => ok_or_err(string_to_i64(&text())),
        "bytetoll" => ok_or_err(bytes_to_i64(input)),
        "bytetouint" => {
            let (base, rest) = base_and();
            ok_or_err(bytes_to_u32(rest.as_bytes(), base))
        }
        "strtouint" => {
            let (base, rest) = base_and();
            ok_or_err(string_to_u32(&rest, base))
        }
        "strtod" => match to_double(&text()) {
            Some(v) => format!("OK {}", c_double(v)),
            None => "ERR".to_owned(),
        },
        "number" => {
            let t = text();
            let parts: Vec<&str> = t.split(' ').collect();
            let precision: usize = parts[1].parse().expect("precision");
            let v = to_double(parts[2]).unwrap_or(0.0);
            match parts[0] {
                "f" => number_f(v, precision),
                "e" => number_e(v, precision),
                _ => number_g(v, precision),
            }
        }
        "tobase64" => hex(base64::encode(input).as_bytes()),
        "frombase64" => hex(&base64::decode_lenient(input)),
        "frombase64strict" => base64::decode_strict(input)
            .map_or_else(|| "ERR".to_owned(), |b| format!("OK {}", hex(&b))),
        _ => panic!("unknown mode {mode}"),
    }
}

/// A double as the oracle prints it (`%.17g`), compared by value: Qt's text read back.
fn c_double(v: f64) -> String {
    format!("{v:e}")
}

fn same_double(qt: &str, ours: &str) -> bool {
    let (Some(q), Some(o)) = (qt.strip_prefix("OK "), ours.strip_prefix("OK ")) else {
        return qt == ours;
    };
    // (The oracle's printf follows the locale: a decimal comma in Polish.)
    let q: f64 = q.replace(',', ".").parse().expect("Qt's double");
    let o: f64 = o.parse().expect("our double");
    q.to_bits() == o.to_bits() || (q.is_nan() && o.is_nan())
}

#[test]
fn every_row_as_qt_answers_it() {
    let mut failures = Vec::new();
    let mut checked = 0;
    for line in include_str!("qt_oracle.txt").lines() {
        let mut parts = line.splitn(3, '\t');
        let mode = parts.next().expect("a mode");
        let input = unhex(parts.next().expect("an input"));
        let expected = parts.next().expect("an answer");
        let ours = answer(mode, &input);
        let same = if mode == "strtod" {
            same_double(expected, &ours)
        } else {
            ours == expected
        };
        if !same {
            failures.push(format!(
                "{mode} {:?}: qt {expected:?}, ours {ours:?}",
                String::from_utf8_lossy(&input)
            ));
        }
        checked += 1;
    }
    assert!(checked > 10_000);
    assert!(
        failures.is_empty(),
        "{} of {checked} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

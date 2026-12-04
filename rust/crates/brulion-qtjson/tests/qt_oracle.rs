//! The differential test: every document of `qt_oracle.txt` (written by `oracle/generate.py`
//! from what Qt 6.12 itself answered) is read and written here and must give Qt's error, or Qt's
//! indented and compact text byte for byte.

use brulion_qtjson::{JsonFormat, parse, to_json};

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

#[test]
fn every_document_as_qt_reads_and_writes_it() {
    let fixture = include_str!("qt_oracle.txt");
    let mut checked = 0;
    let mut failures = Vec::new();
    for (number, line) in fixture.lines().enumerate() {
        let (input, expected) = line.split_once('\t').expect("a tab");
        let input = unhex(input);
        let got = parse(&input);
        let shown = String::from_utf8_lossy(&input)
            .chars()
            .take(120)
            .collect::<String>();
        match expected.split(' ').collect::<Vec<_>>().as_slice() {
            ["ERR", code] => {
                let code: i32 = code.parse().expect("a code");
                match got {
                    Err(e) if e.error as i32 == code => {}
                    other => failures.push(format!(
                        "line {}: {shown:?}: want error {code}, got {other:?}",
                        number + 1
                    )),
                }
            }
            ["OK", indented, compact] => {
                match got {
                    Ok(value) => {
                        let compact = String::from_utf8(unhex(compact)).expect("Qt writes UTF-8");
                        let ours = to_json(&value, JsonFormat::Compact);
                        if ours != compact {
                            failures.push(format!("line {}: {shown:?}: compact\n  qt:   {compact:?}\n  ours: {ours:?}", number + 1));
                        }
                        if *indented != "-" {
                            let indented =
                                String::from_utf8(unhex(indented)).expect("Qt writes UTF-8");
                            let ours = to_json(&value, JsonFormat::Indented);
                            if ours != indented {
                                failures.push(format!("line {}: {shown:?}: indented\n  qt:   {indented:?}\n  ours: {ours:?}", number + 1));
                            }
                        }
                    }
                    Err(e) => failures.push(format!(
                        "line {}: {shown:?}: want a document, got {e:?}",
                        number + 1
                    )),
                }
            }
            _ => panic!("line {}: malformed fixture", number + 1),
        }
        checked += 1;
    }
    assert!(checked > 1000, "{checked}");
    assert!(
        failures.is_empty(),
        "{} of {checked} differ:\n{}",
        failures.len(),
        failures
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

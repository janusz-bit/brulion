//! The differential test: every source of `qt_oracle.txt` (written by `oracle/generate.py` from
//! what the C++ diagram module answered) gives the same kind, error and SVG here, compared by the
//! SHA-256 of the whole answer. Set BRULION_DIAGRAM_DUMP to a folder to have the answers that
//! differ written there (`NNNN.txt`, as the generator's dump names them).

use brulion_diagram::svg::{SvgOptions, to_svg};
use brulion_diagram::{Kind, approximate_metrics, dark_palette, light_palette, render};

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn kind_number(k: Kind) -> i32 {
    match k {
        Kind::Flowchart => 0,
        Kind::Sequence => 1,
        Kind::Pie => 2,
        Kind::Unsupported => 3,
        Kind::Unknown => 4,
        // Only render_extended reports it; the C++ had no such kind.
        Kind::Extended => 5,
    }
}

#[test]
fn every_source_as_the_cs() {
    let metrics = approximate_metrics(14.0);
    let (light, dark) = (light_palette(), dark_palette());
    let dump = std::env::var("BRULION_DIAGRAM_DUMP").ok();
    let mut failures = Vec::new();
    let mut checked = 0;
    for (number, line) in include_str!("qt_oracle.txt").lines().enumerate() {
        let mut parts = line.split('\t');
        let source = String::from_utf8(unhex(parts.next().expect("a source"))).expect("UTF-8");
        let head = parts.next().expect("a head");
        let hash = parts.next().expect("a hash");
        let r = render(&source, &metrics);
        let code = r.error.as_ref().map_or(-1, |e| e.code as i32);
        let error_line = r.error.as_ref().map_or(0, |e| e.line);
        let mut answer = format!(
            "{} {code} {error_line}\n{}\n{}\n",
            kind_number(r.kind),
            r.type_name,
            r.error.as_ref().map_or("", |e| e.detail.as_str())
        );
        if r.ok() {
            answer.push_str(&to_svg(
                &r.scene,
                &light,
                Some(&dark),
                &SvgOptions::default(),
            ));
        }
        if brulion_crypto::sha256_hex(answer.as_bytes()) != hash {
            let ours_head = answer.lines().next().unwrap_or_default().to_owned();
            failures.push(format!(
                "{number:04}: {:?}: qt {head}, ours {ours_head}",
                source.chars().take(80).collect::<String>()
            ));
            if let Some(dir) = &dump {
                std::fs::create_dir_all(dir).expect("a dump folder");
                std::fs::write(format!("{dir}/{number:04}.txt"), &answer).expect("written");
            }
        }
        checked += 1;
    }
    assert!(checked > 2000, "{checked}");
    assert!(
        failures.is_empty(),
        "{} of {checked} differ:\n{}",
        failures.len(),
        failures
            .iter()
            .take(30)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

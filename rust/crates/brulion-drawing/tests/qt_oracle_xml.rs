//! The differential test of `xml.rs`: every input of `qt_oracle_xml.txt.gz` (written by
//! `oracle/generate_xml.py` from what Qt's QXmlStreamReader/QXmlStreamWriter answered through the
//! C++ drawing module, `oracle/xml.cpp`) gives the same answer here — compared by the SHA-256 of
//! the answer, in the format `xml.cpp` writes. Modes: `dark` (`palette::dark_svg`), `tag`
//! (`xml::first_start_tag`), `scene` (`svgwrite::svg_with_scene_json`, which reads the picture's
//! start tag on prefixes of its head). Set BRULION_DRAWING_DUMP to a folder to have the inputs
//! that differ written there with both answers' hashes and the Rust answer.

use std::io::Read;

use brulion_drawing::palette::dark_svg;
use brulion_drawing::svgwrite::svg_with_scene_json;
use brulion_drawing::xml::first_start_tag;
use sha2::{Digest, Sha256};

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len() / 2)
        .map(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).expect("hex"))
        .collect()
}

fn hex_units(text: &str) -> String {
    text.encode_utf16().map(|u| format!("{u:04x}")).collect()
}

fn answer(mode: &str, input: &[u8]) -> Vec<u8> {
    match mode {
        "dark" => match dark_svg(input) {
            Some(svg) => [b"+".as_slice(), &svg].concat(),
            None => b"-".to_vec(),
        },
        "tag" => {
            let text: Vec<u16> = input
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&p| u16::from_le_bytes(p))
                .collect();
            match first_start_tag(&text) {
                Some(tag) => {
                    let mut out = format!("{}\u{1f}{}", hex_units(&tag.name), tag.end);
                    for (name, value) in &tag.attributes {
                        out += &format!("\u{1e}{}\u{1f}{}", hex_units(name), hex_units(value));
                    }
                    out.into_bytes()
                }
                None => b"-".to_vec(),
            }
        }
        "scene" => match svg_with_scene_json(input, br#"{"type":"excalidraw"}"#) {
            Some(svg) => [b"+".as_slice(), &svg].concat(),
            None => b"-".to_vec(),
        },
        _ => b"?".to_vec(),
    }
}

#[test]
fn qt_xml_oracle() {
    let mut text = String::new();
    flate2::read::GzDecoder::new(&include_bytes!("qt_oracle_xml.txt.gz")[..])
        .read_to_string(&mut text)
        .expect("gzip");
    let dump = std::env::var("BRULION_DRAWING_DUMP").ok();
    let mut total = 0;
    let mut failed: Vec<String> = Vec::new();
    for line in text.lines() {
        let mut fields = line.split('\t');
        let (Some(mode), Some(input), Some(expected)) =
            (fields.next(), fields.next(), fields.next())
        else {
            panic!("bad line: {line}");
        };
        total += 1;
        let input = unhex(input);
        let got = answer(mode, &input);
        let hash: String = Sha256::digest(&got)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if hash != expected {
            if let Some(dir) = &dump {
                let n = failed.len();
                let _ = std::fs::create_dir_all(dir);
                let _ = std::fs::write(format!("{dir}/{n:05}-{mode}.in"), &input);
                let _ = std::fs::write(format!("{dir}/{n:05}-{mode}.rust"), &got);
            }
            failed.push(format!("{mode} {}", String::from_utf8_lossy(&input)));
        }
    }
    assert!(total > 0);
    assert!(
        failed.is_empty(),
        "{} of {total} differ, the first: {:?}",
        failed.len(),
        &failed[..failed.len().min(5)]
    );
}

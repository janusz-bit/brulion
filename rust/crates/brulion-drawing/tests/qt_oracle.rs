//! The differential test: every input of `qt_oracle.txt` (written by `oracle/generate.py` from
//! what the C++ drawing module answered: strokes, numbers, LZ-String texts and base64, colours)
//! gives the same answer here — compared by the SHA-256 of the answer, written in the format
//! `oracle/oracle.cpp` writes. Set BRULION_DRAWING_DUMP to a folder to have the answers that
//! differ written there.

use brulion_drawing::palette::*;
use brulion_drawing::*;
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

fn hex_units(u: &[u16]) -> String {
    u.iter().map(|x| format!("{x:04x}")).collect()
}

/// `QString::number(v, 'g', 17)` of the values the palette gives (none is beyond 21, none tiny
/// but zero): the shortest digits Rust writes for them are what 17 significant digits trim to
/// only when they round-trip, so the exact 17 digits are built here.
fn g17(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let s = format!("{:.16e}", v);
    let (mantissa, exponent) = s.split_once('e').expect("exponent");
    let exponent: i32 = exponent.parse().expect("number");
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let digits = digits.trim_end_matches('0');
    let negative = v < 0.0;
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    if !(-5..17).contains(&exponent) {
        out.push_str(&digits[..1]);
        if digits.len() > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out += &format!(
            "e{}{:02}",
            if exponent < 0 { '-' } else { '+' },
            exponent.abs()
        );
    } else if exponent < 0 {
        out.push_str("0.");
        out.push_str(&"0".repeat((-exponent - 1) as usize));
        out.push_str(digits);
    } else {
        let point = exponent as usize + 1;
        if digits.len() <= point {
            out.push_str(digits);
            out.push_str(&"0".repeat(point - digits.len()));
        } else {
            out.push_str(&digits[..point]);
            out.push('.');
            out.push_str(&digits[point..]);
        }
    }
    out
}

fn answer(mode: &str, input: &str) -> String {
    let f: Vec<&str> = input.split(F).collect();
    match mode {
        "outline" => {
            let mut o = OutlineOptions {
                size: f[0].parse::<f64>().unwrap_or(0.0) * 4.25,
                ..OutlineOptions::default()
            };
            o.simulate_pressure = f[1] == "1";
            o.last = f[2] == "1";
            let points: Vec<StrokePoint> = f[3..]
                .iter()
                .map(|p| {
                    let c: Vec<f64> = p.split(',').map(|v| v.parse().unwrap_or(0.0)).collect();
                    StrokePoint {
                        x: c[0],
                        y: c[1],
                        pressure: c[2],
                    }
                })
                .collect();
            let outline = stroke_outline(&points, &o);
            format!(
                "{}{F}{}{F}{}",
                outline.len(),
                outline_to_svg_path(&outline, 0.0, 0.0),
                outline_to_svg_path(&outline, 10.5, -3.25)
            )
        }
        "number" => {
            let v: f64 = input.parse().expect("number");
            (0..=4)
                .map(|d| format!("{}{F}", format_number(v, d)))
                .collect()
        }
        "lz" => {
            let units: Vec<u16> = (0..input.len() / 4)
                .map(|i| u16::from_str_radix(&input[4 * i..4 * i + 4], 16).expect("hex"))
                .collect();
            let b64 = lzstring::compress_to_base64_units(&units);
            let back = lzstring::decompress_from_base64_units(&b64, lzstring::MAX_SCENE_BYTES);
            format!("{b64}{F}{}", back.map_or("-".into(), |b| hex_units(&b)))
        }
        "lzd" => {
            let max: usize = f[1].parse().expect("number");
            lzstring::decompress_from_base64_units(f[0], max).map_or("-".into(), |b| hex_units(&b))
        }
        "color" => {
            let c = parse_color(input);
            let mut out = c.map_or("-".into(), |c| {
                format!("{}{F}{}", color_name(c), color_name(dark_rgba(c)))
            });
            out += &format!(
                "{R}{}{F}{}{F}{}{F}{}{F}{}",
                dark_color(input, "brak"),
                display_paper(input, false),
                display_paper(input, true),
                display_rule(false, input),
                display_rule(true, input)
            );
            for opacity in [-5, 0, 30, 40, 81, 100, 130] {
                for dark in [false, true] {
                    let a = display_ink(input, opacity, Tool::Pen, dark);
                    let b = display_ink(input, opacity, Tool::Highlighter, dark);
                    out += &format!("{F}{}/{} {}/{}", a.color, a.opacity, b.color, b.opacity);
                }
            }
            if let Some(c) = c {
                out += &format!(
                    "{R}{}{F}{}{F}{}",
                    g17(luminance(c)),
                    g17(contrast(c, Rgba::new(18, 18, 18, 255))),
                    if is_dark_shade(c) { "1" } else { "0" }
                );
                for opacity in [0, 33, 50, 100] {
                    out += &format!(
                        "{F}{}",
                        color_name(over(c, opacity, Rgba::new(18, 52, 86, 255)))
                    );
                }
            }
            out
        }
        _ => panic!("mode {mode}"),
    }
}

#[test]
fn every_input_as_the_cs() {
    let dump = std::env::var("BRULION_DRAWING_DUMP").ok();
    let mut differ = Vec::new();
    let mut count = 0;
    for (i, line) in include_str!("qt_oracle.txt").lines().enumerate() {
        let mut parts = line.split('\t');
        let (Some(mode), Some(input), Some(expected)) = (parts.next(), parts.next(), parts.next())
        else {
            panic!("{line}");
        };
        let input = String::from_utf8(unhex(input)).expect("UTF-8");
        let got = answer(mode, &input);
        count += 1;
        if sha256_hex(got.as_bytes()) != expected {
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
    assert_eq!(count, 1714);
    assert!(
        differ.is_empty(),
        "{} of {count} differ:\n{}",
        differ.len(),
        differ
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

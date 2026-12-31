//! The differential test: every input of `qt_oracle.txt` (written by `oracle/generate.py` from
//! what the C++ codefiles module answered) gives the same answer here — compared by the SHA-256
//! of the answer, written in the format `oracle/oracle.cpp` writes (positions in UTF-16 units:
//! the crate's byte offsets converted). Set BRULION_CODEFILES_DUMP to a folder to have the
//! answers that differ written there (`NNNN.txt`).
//!
//! Rows whose expected answer is this crate's, not the C++'s (deliberate improvements):
//! * row 3529 (0-based; line 3530 of the file), `lex` Luau `> q )x" \` / `` `t` `` / …: Luau
//!   continues a quoted string after a `\` (or `\z`) that ends its line, so the first line leaves
//!   the quoted-string state (`7/4`) and the second line is inside that string; the legacy C++
//!   highlighter ended the string with its line (`0/0`).

use brulion_codefiles::*;
use brulion_text_offsets::{utf8_offset, utf16_len, utf16_offset};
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

use brulion_qt::from_utf8;

/// `QString::toInt()` of the corpus's numbers.
fn int(s: &str) -> i64 {
    s.trim().parse().unwrap_or(0)
}

fn options(f: &[&str], at: usize) -> SearchOptions {
    SearchOptions {
        pattern: f.get(at).copied().unwrap_or("").to_owned(),
        case_sensitive: f.get(at + 1) == Some(&"1"),
        whole_word: f.get(at + 2) == Some(&"1"),
        regex: f.get(at + 3) == Some(&"1"),
        ..SearchOptions::default()
    }
}

fn match_text(m: &SearchMatch) -> String {
    let ranges: Vec<String> = m
        .ranges
        .iter()
        .map(|&(a, z)| format!("{}-{}", utf16_offset(&m.text, a), utf16_offset(&m.text, z)))
        .collect();
    format!(
        "{}{F}{}{F}{}{F}{}",
        m.path,
        m.line,
        m.text,
        ranges.join(",")
    )
}

fn caret_bytes(text: &str, caret: i64) -> Option<usize> {
    if caret < 0 || caret as usize > utf16_len(text) {
        return None;
    }
    Some(utf8_offset(text, caret as usize))
}

fn answer(mode: &str, bytes: &[u8]) -> String {
    let input = from_utf8(bytes);
    let f: Vec<&str> = input.split(F).collect();
    let at = |i: usize| f.get(i).copied().unwrap_or("");
    match mode {
        "fuzzy" => {
            let q = prepare_query(at(0));
            let path = at(1);
            let ns = int(at(2));
            // C++ clamps the base name's start into the path (UTF-16).
            let ns16 = ns.clamp(0, utf16_len(path) as i64) as usize;
            let ns_bytes = utf8_offset(path, ns16);
            let m = match_path(&q, path, ns_bytes);
            let positions: Vec<String> = m
                .positions
                .iter()
                .map(|&p| utf16_offset(path, p).to_string())
                .collect();
            format!(
                "{}{F}{}{F}{}{F}{}{F}{}{F}{}",
                q.folded(),
                b(q.has_slash()),
                m.score,
                positions.join(","),
                b(m.in_name),
                score_path(&q, path, ns_bytes)
            )
        }
        "index" => {
            let index = FileIndex::from_nul_separated(at(0).as_bytes(), int(at(4)) as usize);
            let mut out = format!(
                "{}{F}{}{F}{}{F}{}",
                index.len(),
                index.file_count(),
                index.folder_count(),
                b(index.truncated())
            );
            for i in 0..index.len() {
                let p = index.path(i);
                out += &format!(
                    "{R}{p}{F}{}{F}{}",
                    b(index.is_folder(i)),
                    utf16_offset(p, index.name_start(i))
                );
            }
            out += &format!("{R}folders{F}{}", index.folders(5).join(&F.to_string()));
            let kinds = match at(3) {
                "F" => Kinds::Files,
                "D" => Kinds::Folders,
                _ => Kinds::All,
            };
            for h in index.search(at(1), int(at(2)).max(0) as usize, kinds) {
                let p = index.path(h.entry);
                let pos: Vec<String> = h
                    .positions
                    .iter()
                    .map(|&x| utf16_offset(p, x).to_string())
                    .collect();
                out += &format!("{R}hit{F}{}{F}{}{F}{}", h.entry, h.score, pos.join(","));
            }
            for p in &f[5.min(f.len())..] {
                out += &format!("{R}find{F}{}", index.find(p).map_or(-1, |i| i as i64));
            }
            out
        }
        "clean" => clean_relative_path(&input),
        "rg" => parse_ripgrep_line(bytes).map_or("-".into(), |m| match_text(&m)),
        "gitgrep" => {
            let output = unhex(at(4));
            parse_git_grep(&output, &options(&f, 0), 50)
                .iter()
                .map(|m| format!("{R}{}", match_text(m)))
                .collect()
        }
        "search" => {
            let o = options(&f, 0);
            let mut out = b(pattern_error(&o).is_empty()).to_owned();
            for m in search_text("a/b.txt", at(4), &search_expression(&o), 100) {
                out.push(R);
                out += &match_text(&m);
            }
            out += &format!(
                "{R}{}{R}{}",
                ripgrep_arguments(&o).join(&F.to_string()),
                git_grep_arguments(&o).join(&F.to_string())
            );
            out
        }
        "link" => parse_file_link(&input).map_or("-".into(), |l| {
            format!("{}{F}{}{F}{}{F}{}", l.path, l.line, l.column, l.end_line)
        }),
        "shape" => {
            let s = shape_of(bytes);
            let hex = |v: Vec<u8>| v.iter().map(|x| format!("{x:02x}")).collect::<String>();
            format!(
                "{}{F}{}{F}{}{F}{}{F}{}{F}{}",
                s.newline,
                b(s.bom),
                b(s.final_newline),
                b(s.lossy),
                hex(encode_edited("a\r\nż\rb\nc", &s)),
                hex(encode_edited(&input, &s))
            )
        }
        "path" => {
            let raw = bytes.splitn(2, |&c| c == 0x1f).nth(1).unwrap_or(&[]);
            format!(
                "{}{F}{}{F}{}{F}{}",
                language_for_path(at(0)),
                table_separator(at(0), at(1)).map_or("-".to_owned(), String::from),
                b(is_picture_name(at(0))),
                b(looks_binary(&[at(0).as_bytes(), &[0x1f], raw].concat()))
            )
        }
        "inside" => relative_inside(at(0), at(1)),
        "mention" => {
            let text = at(0);
            let caret = int(at(1));
            let token = at(2);
            let start = |s: Option<usize>| s.map_or(-1, |s| utf16_offset(text, s) as i64);
            let Some(c) = caret_bytes(text, caret) else {
                return format!("-1{F}{F}{F}{caret}{F}-1{F}{F}{F}{caret}");
            };
            let (m, h) = (mention_at(text, c), hash_at(text, c));
            let wm = with_mention(text, c, token);
            let wh = with_hash(text, c, token);
            // An end is a position in the text after the change (UTF-16 there), else the caret.
            let me = mention_end(text, c, token);
            let me = match &wm {
                Some(new) => utf16_offset(new, me) as i64,
                None => utf16_offset(text, me) as i64,
            };
            let he = hash_end(text, c, token);
            let he = match (&wh, h.start) {
                (Some(new), _) => utf16_offset(new, he) as i64,
                (None, Some(_)) => utf16_offset(text, he) as i64,
                (None, None) => utf16_offset(text, he) as i64,
            };
            format!(
                "{}{F}{}{F}{}{F}{me}{F}{}{F}{}{F}{}{F}{he}",
                start(m.start),
                m.query,
                wm.unwrap_or_default(),
                start(h.start),
                h.query,
                wh.unwrap_or_default()
            )
        }
        "message" => format!(
            "{}{R}{}{R}{}",
            mentioned_paths(&input).join(&F.to_string()),
            threads_named(&input).join(&F.to_string()),
            review_label(&input)
        ),
        "dropped" => {
            let paths: Vec<&str> = f[1.min(f.len())..].to_vec();
            let d = dropped_files(at(0), &paths);
            format!("{}{R}{}", d.pictures.join(&F.to_string()), d.text)
        }
        "review" => review_comment(at(0), int(at(1)) as i32, int(at(2)) as i32, at(3), at(4)),
        "lex" => {
            let language = at(0);
            let mut state = CodeState::default();
            let mut out = b(has_syntax(language)).to_owned();
            for line in &f[1.min(f.len())..] {
                out.push(R);
                for s in lex_code_line(language, line, &mut state) {
                    let from = utf16_offset(line, s.from);
                    let to = utf16_offset(line, s.from + s.length);
                    out += &format!("{}+{}:{} ", from, to - from, code_token_name(s.kind));
                }
                out += &format!("{F}{}/{}", state.kind, state.data);
            }
            out
        }
        _ => panic!("mode {mode}"),
    }
}

#[test]
fn every_input_as_the_cs() {
    let dump = std::env::var("BRULION_CODEFILES_DUMP").ok();
    let mut differ = Vec::new();
    let mut count = 0;
    let mut skipped_luau = 0;
    for (i, line) in include_str!("qt_oracle.txt").lines().enumerate() {
        let mut parts = line.split('\t');
        let (Some(mode), Some(input), Some(expected)) = (parts.next(), parts.next(), parts.next())
        else {
            panic!("{line}");
        };
        let bytes = unhex(input);
        count += 1;
        // Plugin Kernel Stage 2 retired the Luau lexer (`lua`/`luau` replaced by `blood`).
        if mode == "lex"
            && let Some(lang) = bytes.split(|&b| b == 0x1f).next()
            && matches!(lang, b"lua" | b"luau")
        {
            skipped_luau += 1;
            continue;
        }
        let got = answer(mode, &bytes);
        if sha256_hex(got.as_bytes()) != expected {
            if let Some(dir) = &dump {
                std::fs::create_dir_all(dir).expect("dump folder");
                std::fs::write(format!("{dir}/{i:04}.txt"), got.as_bytes()).expect("dump");
            }
            differ.push(format!(
                "{i:04} {mode} {:?}",
                String::from_utf8_lossy(&bytes)
                    .chars()
                    .take(100)
                    .collect::<String>()
            ));
        }
    }
    assert_eq!(count, 3625);
    assert_eq!(skipped_luau, 30);
    assert!(
        differ.is_empty(),
        "{} of {} differ:\n{}",
        differ.len(),
        count - skipped_luau,
        differ
            .iter()
            .take(60)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

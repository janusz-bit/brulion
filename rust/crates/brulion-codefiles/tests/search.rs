//! The rows of `tests/core/codefiles/tst_codefiles_search.cpp`: ranges, pattern errors, the
//! programs' arguments, rg's and git grep's output read, Brulion's own search, long lines, and —
//! where rg and git are on PATH — the real programs' output read. Ranges are byte ranges here.

use std::path::Path;
use std::process::{Command, Stdio};

use brulion_codefiles::*;

fn options(pattern: &str, case_sensitive: bool, whole_word: bool, regex: bool) -> SearchOptions {
    SearchOptions {
        pattern: pattern.into(),
        case_sensitive,
        whole_word,
        regex,
        ..SearchOptions::default()
    }
}

fn lit(pattern: &str) -> SearchOptions {
    options(pattern, false, false, false)
}

/// Byte ranges of `text` as the C++'s UTF-16 ones.
fn utf16(text: &str, ranges: &[(usize, usize)]) -> Vec<(usize, usize)> {
    ranges
        .iter()
        .map(|&(a, b)| {
            (
                text[..a].encode_utf16().count(),
                text[..b].encode_utf16().count(),
            )
        })
        .collect()
}

/// (line, pattern, case sensitive, whole word, regex, the UTF-16 ranges).
type Row<'a> = (&'a str, &'a str, bool, bool, bool, &'a [(usize, usize)]);

#[test]
fn ranges() {
    let rows: &[Row<'_>] = &[
        ("a.b a.b", "a.b", false, false, false, &[(0, 3), (4, 7)]),
        ("axb", "a.b", false, false, false, &[]),
        ("Żółw żółw", "ŻÓŁW", false, false, false, &[(0, 4), (5, 9)]),
        ("Żółw żółw", "żółw", true, false, false, &[(5, 9)]),
        ("żółw żółwik", "żółw", false, true, false, &[(0, 4)]),
        ("ażółw żółw", "żółw", false, true, false, &[(6, 10)]),
        (
            "foo1 foo22",
            "foo\\d+",
            false,
            false,
            true,
            &[(0, 4), (5, 10)],
        ),
        ("foo1 xfoo2", "foo\\d", false, true, true, &[(0, 4)]),
        ("abc", "x*", false, false, true, &[]),
        ("a(b", "a(", false, false, true, &[]),
        ("abc", "", false, false, false, &[]),
    ];
    for &(line, pattern, cs, ww, re, expected) in rows {
        let got = match_ranges_of(line, &options(pattern, cs, ww, re), 50);
        assert_eq!(utf16(line, &got), expected, "{line} {pattern}");
    }
}

#[test]
fn pattern_errors() {
    assert!(!pattern_error(&lit("")).is_empty());
    assert!(pattern_error(&lit("a(")).is_empty());
    assert!(!pattern_error(&options("a(", false, false, true)).is_empty());
    assert!(pattern_error(&options("a+", false, false, true)).is_empty());
}

#[test]
fn arguments() {
    let mut o = options("-rf $(rm) `x`", true, true, false);
    o.max_per_file = 7;
    let rg = ripgrep_arguments(&o);
    for a in [
        "--json",
        "--no-config",
        "--fixed-strings",
        "--word-regexp",
        "--case-sensitive",
        "--max-count=7",
    ] {
        assert!(rg.iter().any(|x| x == a), "{a}");
    }
    assert!(rg.iter().any(|x| x == "--regexp=-rf $(rm) `x`"));
    assert_eq!(rg.last().unwrap(), ".");
    assert_eq!(rg[rg.len() - 2], "--");
    let regex = ripgrep_arguments(&options("a+", false, false, true));
    assert!(!regex.iter().any(|x| x == "--fixed-strings"));
    assert!(regex.iter().any(|x| x == "--ignore-case"));
    let git = git_grep_arguments(&o);
    assert_eq!(git[0], "grep");
    assert!(
        git.contains(&"-F".into()) && git.contains(&"-w".into()) && !git.contains(&"-i".into())
    );
    assert!(
        git.contains(&"--untracked".into())
            && git.contains(&"-I".into())
            && git.contains(&"-z".into())
    );
    let e = git.iter().position(|x| x == "-e").unwrap();
    assert_eq!(git[e + 1], o.pattern);
    let git_regex = git_grep_arguments(&options("a+", false, false, true));
    assert!(git_regex.contains(&"-E".into()) && git_regex.contains(&"-i".into()));
}

fn b64(bytes: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            out.push(if i <= c.len() {
                char::from(A[((n >> (18 - 6 * i)) & 63) as usize])
            } else {
                '='
            });
        }
    }
    out
}

#[test]
fn ripgrep_output() {
    let line = "{\"type\":\"match\",\"data\":{\"path\":{\"text\":\"./docs/żółw.md\"},\"lines\":{\"text\":\"żółw idzie, ŻÓŁW stoi\\n\"},\"line_number\":3,\"absolute_offset\":10,\"submatches\":[{\"match\":{\"text\":\"żółw\"},\"start\":0,\"end\":7},{\"match\":{\"text\":\"ŻÓŁW\"},\"start\":15,\"end\":22}]}}";
    let m = parse_ripgrep_line(line.as_bytes()).unwrap();
    assert_eq!(m.path, "docs/żółw.md");
    assert_eq!(m.line, 3);
    assert_eq!(m.text, "żółw idzie, ŻÓŁW stoi");
    assert_eq!(utf16(&m.text, &m.ranges), [(0, 4), (12, 16)]);
    let bytes = format!(
        "{{\"type\":\"match\",\"data\":{{\"path\":{{\"bytes\":\"{}\"}},\"lines\":{{\"bytes\":\"{}\"}},\"line_number\":1,\"submatches\":[{{\"match\":{{\"text\":\"y\"}},\"start\":2,\"end\":3}}]}}}}",
        b64(b"a\xff.txt"),
        b64(b"x\xffy\r\n")
    );
    let b = parse_ripgrep_line(bytes.as_bytes()).unwrap();
    assert_eq!(b.line, 1);
    assert_eq!(b.text, "x\u{fffd}y");
    assert_eq!(utf16(&b.text, &b.ranges), [(2, 3)]);
    for garbage in [
        "{\"type\":\"begin\",\"data\":{\"path\":{\"text\":\"a\"}}}",
        "{\"type\":\"summary\",\"data\":{\"elapsed_total\":{\"secs\":0}}}",
        "not json \"match\"",
        "",
        "{\"type\":\"match\",\"data\":{\"path\":{\"text\":\"../../etc/passwd\"},\"lines\":{\"text\":\"x\"},\"line_number\":1}}",
        "{\"type\":\"match\",\"data\":{\"path\":{\"text\":\"a\"},\"lines\":{\"text\":\"x\"},\"line_number\":0}}",
    ] {
        assert!(
            parse_ripgrep_line(garbage.as_bytes()).is_none(),
            "{garbage}"
        );
    }
    let c = parse_ripgrep_line(b"{\"type\":\"match\",\"data\":{\"path\":{\"text\":\"a\"},\"lines\":{\"text\":\"abc\"},\"line_number\":2,\"submatches\":[{\"start\":1,\"end\":99},{\"start\":50,\"end\":60}]}}").unwrap();
    assert_eq!(c.ranges, [(1, 3)]);
}

#[test]
fn git_grep_output() {
    let out: &[u8] = b"docs/\xC5\xBC\xC3\xB3\xC5\x82w.md\x003\x001\x00\xc5\xbc\xc3\xb3\xc5\x82w idzie\nsrc/main.cpp\x002\x0024\x00    return zolw(); // \xc5\xbb\xc3\xb3\xc5\x82w\nbad\x00x\x001\x00\xc5\xbc\xc3\xb3\xc5\x82w\nlast\x009\x00\xc5\xbc\xc3\xb3\xc5\x82w";
    let matches = parse_git_grep(out, &lit("żółw"), 100);
    assert_eq!(matches.len(), 3);
    assert_eq!(matches[0].path, "docs/żółw.md");
    assert_eq!(matches[0].line, 3);
    assert_eq!(utf16(&matches[0].text, &matches[0].ranges), [(0, 4)]);
    assert_eq!(utf16(&matches[1].text, &matches[1].ranges), [(22, 26)]);
    assert_eq!(matches[2].path, "last");
    assert_eq!(matches[2].line, 9);
    assert_eq!(parse_git_grep(out, &lit("żółw"), 1).len(), 1);
    assert!(parse_git_grep(b"garbage without nul", &lit("x"), 10).is_empty());
    assert!(parse_git_grep(b"", &lit("x"), 10).is_empty());
}

#[test]
fn own_search() {
    let text = "pierwsza\r\nżółw raz\rtrzecia\nŻÓŁW i żółw\n\n";
    let m = search_text("a.txt", text, &search_expression(&lit("żółw")), 10);
    assert_eq!(m.len(), 2);
    assert_eq!(m[0].line, 2);
    assert_eq!(m[0].text, "żółw raz");
    assert_eq!(m[1].line, 4);
    assert_eq!(utf16(&m[1].text, &m[1].ranges), [(0, 4), (7, 11)]);
    assert_eq!(
        search_text("a.txt", text, &search_expression(&lit("żółw")), 1).len(),
        1
    );
    assert!(search_text("a.txt", text, &search_expression(&lit("")), 10).is_empty());
    assert!(search_text("a.txt", "", &search_expression(&lit("x")), 10).is_empty());
}

#[test]
fn long_lines() {
    let text = format!("{}żółw{}", "x".repeat(1000), "y".repeat(1000));
    let m = SearchMatch {
        path: "a".into(),
        line: 1,
        text: text.clone(),
        ranges: vec![(1000, 1000 + "żółw".len())],
    };
    let c = clipped(m);
    assert!(c.text.encode_utf16().count() <= MAX_LINE_LENGTH + 2);
    assert!(c.text.starts_with('…') && c.text.ends_with('…'));
    assert_eq!(c.ranges.len(), 1);
    assert_eq!(&c.text[c.ranges[0].0..c.ranges[0].1], "żółw");
    let s = SearchMatch {
        path: "a".into(),
        line: 1,
        text: "krótka".into(),
        ranges: vec![(0, 2)],
    };
    assert_eq!(clipped(s.clone()), s);
    let start = SearchMatch {
        path: "a".into(),
        line: 1,
        text: format!("żółw{}", "y".repeat(1000)),
        ranges: vec![(0, "żółw".len())],
    };
    let cs = clipped(start);
    assert!(cs.text.starts_with("żółw"));
    assert_eq!(cs.ranges[0], (0, "żółw".len()));
}

/// A project with Polish text, a binary file, an ignored file and a .git folder.
fn make_project(root: &Path) {
    let write = |p: &str, b: &[u8]| {
        let path = root.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b).unwrap();
    };
    write(
        "src/main.cpp",
        "int main() {\n    return zolw(); // Żółw\n}\n".as_bytes(),
    );
    write(
        "docs/żółw.md",
        "# Żółw\n\nżółw idzie wolno, ŻÓŁW stoi.\nżółwik\n".as_bytes(),
    );
    write("bin.dat", b"\xc5\xbc\xc3\xb3\xc5\x82w\0\x01\x02");
    write("ignored.log", "żółw w logu\n".as_bytes());
    write(".gitignore", b"*.log\n");
}

fn temp_project(name: &str) -> std::path::PathBuf {
    let root =
        std::env::temp_dir().join(format!("brulion-codefiles-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    make_project(&root);
    root
}

fn found(program: &str) -> bool {
    Command::new(program)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

#[test]
fn real_ripgrep() {
    if !found("rg") || !found("git") {
        eprintln!("no rg or git on PATH: skipped");
        return;
    }
    let root = temp_project("rg");
    Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["init", "-q"])
        .status()
        .unwrap();
    let run = |o: &SearchOptions| {
        let out = Command::new("rg")
            .args(ripgrep_arguments(o))
            .current_dir(&root)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        out.stdout
            .split(|&b| b == b'\n')
            .filter_map(parse_ripgrep_line)
            .collect::<Vec<_>>()
    };
    let matches = run(&lit("żółw"));
    let paths: Vec<String> = matches
        .iter()
        .map(|m| format!("{}:{}", m.path, m.line))
        .collect();
    assert_eq!(
        paths,
        [
            "docs/żółw.md:1",
            "docs/żółw.md:3",
            "docs/żółw.md:4",
            "src/main.cpp:2"
        ]
    );
    assert_eq!(
        utf16(&matches[1].text, &matches[1].ranges),
        [(0, 4), (18, 22)]
    );
    assert_eq!(run(&options("żółw", true, true, false)).len(), 1);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn real_git_grep() {
    if !found("git") {
        eprintln!("no git on PATH: skipped");
        return;
    }
    let root = temp_project("git");
    assert!(
        Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["init", "-q"])
            .status()
            .unwrap()
            .success()
    );
    let run = |o: &SearchOptions| {
        let out = Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(git_grep_arguments(o))
            .stdin(Stdio::null())
            .output()
            .unwrap();
        parse_git_grep(&out.stdout, o, 100)
    };
    let paths: Vec<String> = run(&lit("żółw"))
        .iter()
        .map(|m| format!("{}:{}", m.path, m.line))
        .collect();
    assert!(
        paths.contains(&"docs/żółw.md:3".into())
            && paths.contains(&"docs/żółw.md:4".into())
            && !paths.contains(&"ignored.log:1".into())
            && !paths.contains(&"bin.dat:1".into()),
        "{paths:?}"
    );
    let re = options("ret[a-z]+n", false, false, true);
    let m = run(&re);
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].ranges, [(4, 10)]);
    let _ = std::fs::remove_dir_all(&root);
}

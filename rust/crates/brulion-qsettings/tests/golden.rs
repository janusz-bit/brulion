//! The Qt oracle's files: `tests/data/qsettings/<case>.ini` are what a real `QSettings` writes
//! (checked by `tests/ipc/tst_ipc_settings_ini.cpp`, which runs in CI's core job). Every case
//! lists the same values as that test; writing them here must give the same bytes, and reading
//! the file must give what a reader gets from `QSettings::value()`.
//!
//! Keep the cases in step with `makeCases()` in the C++ test.

use std::path::Path;

use brulion_qsettings::{LineEnding, Settings, Value};

/// A key of a case: the value written, the value read back from the file.
struct Row {
    key: &'static str,
    written: Value,
    read: Value,
}

fn same(key: &'static str, value: Value) -> Row {
    Row {
        key,
        written: value.clone(),
        read: value,
    }
}

/// A value that reads back as text (numbers and booleans are strings in a file).
fn as_text(key: &'static str, written: Value, text: &str) -> Row {
    Row {
        key,
        written,
        read: string(text),
    }
}

fn row(key: &'static str, written: Value, read: Value) -> Row {
    Row { key, written, read }
}

fn string(s: &str) -> Value {
    Value::String(s.to_owned())
}

fn strings(items: &[&str]) -> Value {
    Value::StringList(items.iter().map(|s| (*s).to_owned()).collect())
}

fn golden(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/data/qsettings")
        .join(format!("{name}.ini"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// `QSettings(seed on disk).setValue(rows…)` + `sync()` against the golden bytes; the golden
/// file read; `allKeys()`.
fn check(name: &str, seed: &str, rows: Vec<Row>) {
    let want = golden(name);

    let mut settings = Settings::parse(seed.as_bytes());
    for row in &rows {
        settings.set(row.key, row.written.clone());
    }
    let got = settings.to_bytes(LineEnding::Lf);
    assert_eq!(
        String::from_utf8_lossy(&got),
        String::from_utf8_lossy(&want),
        "case {name}: written bytes {got:?} against the golden file {want:?}"
    );

    let read = Settings::parse(&want);
    assert!(!read.format_error(), "case {name}: a format error");
    for row in &rows {
        assert!(
            read.contains(row.key),
            "case {name}: {} is missing",
            row.key
        );
        assert_eq!(
            read.value(row.key),
            Some(&row.read),
            "case {name}: {} read back",
            row.key
        );
    }
    if seed.is_empty() {
        let mut keys = read.keys();
        keys.sort();
        let mut expected: Vec<String> = rows.iter().map(|r| r.key.replace('\\', "/")).collect();
        expected.sort();
        assert_eq!(keys, expected, "case {name}: allKeys");
    }
}

#[test]
fn plain_strings() {
    check(
        "plain_strings",
        "",
        vec![
            same("name", string("Brulion")),
            same("ui/language", string("pl")),
            same("ui/theme", string("dark")),
            same("vaults/current", string("/home/jan/Notatki")),
            same("text", string("hello world")),
        ],
    );
}

#[test]
fn polish() {
    check(
        "polish",
        "",
        vec![
            same("ąćęłńóśźż", string("wartość")),
            same("notatki/zażółć", string("Gęślą jaźń ĄĆĘŁŃÓŚŹŻ")),
            same("język/ustawienia", string("Zażółć")),
        ],
    );
}

#[test]
fn key_chars() {
    check(
        "key_chars",
        "",
        vec![
            same("key with spaces", string("1")),
            same("grp/key with spaces", string("2")),
            same("pct/100%", string("3")),
            same("100%/x", string("4")),
            same("eq/a=b", string("5")),
            same("semi/a;b", string("6")),
            same("plus/a+b", string("7")),
            same("dots/a.b-c_d", string("8")),
        ],
    );
}

#[test]
fn key_backslash() {
    check("key_backslash", "", vec![same("back\\slash", string("1"))]);
}

#[test]
fn value_quoting() {
    check(
        "value_quoting",
        "",
        vec![
            same("v/comma", string("a, b")),
            same("v/semicolon", string("a;b")),
            same("v/equals", string("a=b")),
            same("v/quotes", string("say \"hi\"")),
            same("v/leading", string("  lead")),
            same("v/trailing", string("trail  ")),
            same("v/inner", string("in ner")),
            same("v/empty", string("")),
            same("v/backslash", string("C:\\dir\\file")),
            same("v/single", string("it's")),
        ],
    );
}

#[test]
fn value_escapes() {
    check(
        "value_escapes",
        "",
        vec![
            same("e/newline", string("line1\nline2")),
            same("e/tab", string("a\tb")),
            same("e/cr", string("a\rb")),
            same("e/control", string("\u{1}abc")),
            same("e/del", string("\u{7f}")),
            same("e/bell", string("\u{7}\u{8}\u{c}\u{b}")),
        ],
    );
}

#[test]
fn value_unicode() {
    check(
        "value_unicode",
        "",
        vec![
            same("u/pl", string("zażółć gęślą jaźń")),
            same("u/emoji", string("😀")),
            same("u/latin1", string("é")),
        ],
    );
}

#[test]
fn value_bom() {
    check(
        "value_bom",
        "",
        vec![
            row("bom/lead", string("\u{feff}x"), string("x")),
            same("bom/mid", string("a\u{feff}b")),
            row("bom/after_escape", string("a\n\u{feff}b"), string("a\nb")),
        ],
    );
}

#[test]
fn string_lists() {
    check(
        "string_lists",
        "",
        vec![
            row("l/empty", strings(&[]), Value::Invalid),
            row("l/one", strings(&["solo"]), string("solo")),
            same("l/two", strings(&["a", "b"])),
            same("l/comma", strings(&["x, y", "z"])),
            same("l/spaces", strings(&[" lead", "trail "])),
            same("l/polish", strings(&["zażółć", "gęślą"])),
            same("l/emptyitem", strings(&["a", "", "b"])),
            row("l/one_empty", strings(&[""]), string("")),
        ],
    );
}

#[test]
fn numbers_bools() {
    check(
        "numbers_bools",
        "",
        vec![
            as_text("n/int", Value::Int(42), "42"),
            as_text("n/negative", Value::Int(-7), "-7"),
            as_text("n/double", Value::Double(1.5), "1.5"),
            as_text("n/whole_double", Value::Double(3.0), "3"),
            as_text("n/small_double", Value::Double(0.1), "0.1"),
            as_text("n/bool_true", Value::Bool(true), "true"),
            as_text("n/bool_false", Value::Bool(false), "false"),
            as_text(
                "n/longlong",
                Value::LongLong(9_223_372_036_854_775_807),
                "9223372036854775807",
            ),
            as_text("n/uint", Value::UInt(4_000_000_000), "4000000000"),
        ],
    );
}

#[test]
fn double_formats() {
    check(
        "double_formats",
        "",
        vec![
            as_text("d/exp_big", Value::Double(1e100), "1e+100"),
            as_text("d/exp_small", Value::Double(1e-7), "1e-07"),
            as_text("d/million", Value::Double(1_234_567.0), "1234567"),
            as_text("d/third", Value::Double(1.0 / 3.0), "0.3333333333333333"),
        ],
    );
}

#[test]
fn bytearray() {
    check(
        "bytearray",
        "",
        vec![
            same("b/plain", Value::ByteArray(b"abc".to_vec())),
            same("b/empty", Value::ByteArray(Vec::new())),
            same("b/zeros", Value::ByteArray(b"a\0b\0".to_vec())),
            same("b/parens", Value::ByteArray(b"(x)".to_vec())),
        ],
    );
}

#[test]
fn bytearray_high() {
    check(
        "bytearray_high",
        "",
        vec![same("b/high", Value::ByteArray(vec![0xff, 0x80, 0xe9]))],
    );
}

#[test]
fn variant_single_list() {
    check(
        "variant_single_list",
        "",
        vec![
            same("s/one", Value::List(vec![string("a")])),
            same("s/stringlist", Value::List(vec![strings(&["a", "b"])])),
        ],
    );
}

#[test]
fn variant_map() {
    check(
        "variant_map",
        "",
        vec![
            same(
                "m/map",
                Value::map([
                    ("n", Value::Int(7)),
                    ("s", string("txt")),
                    ("b", Value::Bool(true)),
                    ("list", strings(&["p", "q"])),
                ]),
            ),
            same("m/polish", Value::map([("zażółć", string("gęślą"))])),
        ],
    );
}

#[test]
fn variant_lists_text() {
    check(
        "variant_lists_text",
        "",
        vec![
            row(
                "l2/two",
                Value::List(vec![Value::Int(1), Value::Bool(true)]),
                strings(&["1", "true"]),
            ),
            row("l2/empty", Value::List(Vec::new()), Value::Invalid),
        ],
    );
}

fn recent(path: &str, name: &str, last_opened: &str) -> Value {
    Value::map([
        ("path", string(path)),
        ("name", string(name)),
        ("lastOpened", string(last_opened)),
    ])
}

#[test]
fn vaults_recent() {
    check(
        "vaults_recent",
        "",
        vec![same(
            "vaults/recent",
            Value::List(vec![
                recent("/home/jan/Notatki", "Notatki", "2026-12-06T10:00:00"),
                recent("/home/jan/Zażółć", "Zażółć", "2026-12-05T08:30:00"),
            ]),
        )],
    );
}

#[test]
fn vaults_recent_one() {
    check(
        "vaults_recent_one",
        "",
        vec![same(
            "vaults/recent",
            Value::List(vec![recent(
                "/home/jan/Notatki",
                "Notatki",
                "2026-12-06T10:00:00",
            )]),
        )],
    );
}

#[test]
fn qt_geometry() {
    // `QRect`, `QSize` and `QPoint` are kept as the text Qt wrote.
    check(
        "qt_geometry",
        "",
        vec![
            same("g/rect", Value::Raw("@Rect(1 2 3 4)".to_owned())),
            same("g/size", Value::Raw("@Size(5 6)".to_owned())),
            same("g/point", Value::Raw("@Point(7 8)".to_owned())),
        ],
    );
}

#[test]
fn invalid() {
    check(
        "invalid",
        "",
        vec![
            same("i/invalid", Value::Invalid),
            same("i/after", string("x")),
        ],
    );
}

#[test]
fn groups() {
    check(
        "groups",
        "",
        vec![
            same("top", string("1")),
            same("a/b", string("2")),
            same("a/c", string("3")),
            same("a/d/e", string("4")),
            same("a/d/f", string("5")),
            same("a/d/g/h", string("6")),
            same("x/y/z", string("7")),
        ],
    );
}

#[test]
fn general_section() {
    check(
        "general_section",
        "",
        vec![
            same("top", string("1")),
            same("General/viaGroup", string("2")),
            same("a/b", string("3")),
        ],
    );
}

#[test]
fn order_fresh() {
    check(
        "order_fresh",
        "",
        vec![
            same("zeta", string("1")),
            same("alpha", string("2")),
            same("mid", string("3")),
            same("g2/b", string("4")),
            same("g1/z", string("5")),
            same("g1/a", string("6")),
            same("g2/a", string("7")),
        ],
    );
}

#[test]
fn order_case() {
    check(
        "order_case",
        "",
        vec![
            same("Zed", string("1")),
            same("alpha", string("2")),
            same("Upper", string("3")),
            same("lower", string("4")),
            same("Beta/x", string("5")),
            same("alpha2/y", string("6")),
        ],
    );
}

#[test]
fn rewrite() {
    check(
        "rewrite",
        "[General]\nzeta=1\nalpha=2\nunknown=keep\n\n[ui]\nz=1\na=2\n; a comment\n",
        vec![
            same("ui/m", string("3")),
            same("ui/a", string("9")),
            same("new/k", string("x")),
        ],
    );
}

#[test]
fn appsettings_like() {
    check(
        "appsettings_like",
        "",
        vec![
            same("ui/language", string("pl")),
            same("ui/theme", string("dark")),
            as_text("ui/fontScale", Value::Double(1.25), "1.25"),
            as_text("ui/reducedMotion", Value::Bool(true), "true"),
            same("ui/more/hidden", strings(&["habits", "gym"])),
            row("ui/rail/order", strings(&["notes"]), string("notes")),
            row("search/recent", strings(&[]), Value::Invalid),
            as_text("chatHooks/port", Value::Int(8791), "8791"),
            same("vaults/current", string("/home/jan/Notatki")),
            same(
                "app/newNotebookConfig",
                Value::map([
                    ("weekStartsOn", Value::Int(1)),
                    ("defaultReminderTime", string("9:00")),
                    ("journalFileFormat", string("yyyy-MM-dd")),
                ]),
            ),
        ],
    );
}

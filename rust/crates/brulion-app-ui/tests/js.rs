use std::collections::BTreeMap;

use brulion_app_ui::js;
use brulion_qtjson::{Object, Value as JsonValue};

fn same_f64(a: f64, b: f64) -> bool {
    (a.is_nan() && b.is_nan()) || a == b
}

#[test]
fn strings() {
    assert_eq!(js::index_of("Zażółć gęślą jaźń", "gęś"), Some(11));
    assert_eq!(js::index_of("", "a"), None);
    assert_eq!(js::index_of("abc", ""), Some(0));
    assert_eq!(js::index_of("abc", "x"), None);
    assert_eq!(js::index_of("ąbąbą", "ą"), Some(0));
    assert_eq!(js::last_index_of("ąbąbą", "ą"), Some(6));
    assert_eq!(js::last_index_of("abc", ""), Some(3));
    assert_eq!(js::index_of("a😀b😀", "😀"), Some(1));
    assert_eq!(js::last_index_of("a😀b😀", "😀"), Some(6));
    assert_eq!(js::index_of_from("ąbąbą", "ą", 1), Some(0)); // rounds down to char boundary
    assert_eq!(js::index_of_from("ąbąbą", "ą", 2), Some(3));
    assert_eq!(js::index_of_from("abc", "", 99), Some(3));
    assert!(js::includes("Zażółć gęślą jaźń", "gęś"));
    assert!(!js::includes("abc", "x"));
    assert!(js::starts_with("ŻÓŁW Straße", "Ż"));
    assert!(js::starts_with_at("abc", "bc", 1));
    assert!(!js::starts_with_at("abc", "bc", 2));
    assert!(js::ends_with("Zażółć gęślą jaźń", "jaźń"));
    assert_eq!(js::to_lower_case("ŻÓŁW Straße"), "żółw straße");
    assert_eq!(js::to_upper_case("ŻÓŁW Straße"), "ŻÓŁW STRASSE");
    assert_eq!(js::replace("ąbąbą", "ą", "<>"), "<>bąbą");
    assert_eq!(js::replace("abc", "x", "<>"), "abc");
    assert_eq!(js::replace_all("ąbąbą", "ą", "–"), "–b–b–");
    assert_eq!(js::replace_all("abc", "", "–"), "–a–b–c–");
    assert_eq!(js::repeat("ą", 3), "ąąą");
    assert_eq!(js::repeat("ą", 0), "");
    assert_eq!(js::repeat("ą", -2), "");
    assert_eq!(js::char_at("źdźbło", -1), "");
    assert_eq!(js::char_at("źdźbło", 0), "ź");
    assert_eq!(js::char_at("źdźbło", 5), "o");
    assert_eq!(js::char_at("źdźbło", 6), "");
    assert_eq!(js::char_code_at("źdźbło", 0), Some(u32::from('ź')));
    assert_eq!(js::char_code_at("źdźbło", -1), None);
    assert_eq!(js::char_code_at("źdźbło", 6), None);
    assert_eq!(js::arg2("%1 %2", "%2", "y"), "%2 y");
}

#[test]
fn indices() {
    let s = "źdźbło";
    let chars: Vec<char> = s.chars().collect();
    let n = chars.len() as isize;
    for a in [-9, -3, -1, 0, 1, 2, 5, 9] {
        for b in [-9, -2, -1, 0, 1, 3, 5, 9] {
            let rel = |x: isize| {
                if x < 0 {
                    (n + x).max(0) as usize
                } else {
                    x.min(n) as usize
                }
            };
            let sf = rel(a);
            let st = rel(b);
            let exp_slice: String = if st <= sf {
                String::new()
            } else {
                chars[sf..st].iter().collect()
            };
            assert_eq!(js::slice(s, a, b), exp_slice, "slice({a},{b})");
            let exp_slice_from: String = chars[sf..].iter().collect();
            assert_eq!(js::slice_from(s, a), exp_slice_from, "slice_from({a})");

            let mut uf = a.clamp(0, n) as usize;
            let mut ut = b.clamp(0, n) as usize;
            if uf > ut {
                std::mem::swap(&mut uf, &mut ut);
            }
            let exp_sub: String = chars[uf..ut].iter().collect();
            assert_eq!(js::substring(s, a, b), exp_sub, "substring({a},{b})");
            let exp_sub_from: String = chars[a.clamp(0, n) as usize..].iter().collect();
            assert_eq!(js::substring_from(s, a), exp_sub_from);
        }
    }
}

#[test]
fn trim_rows() {
    let rows = [
        ("  łódź  ", "łódź", "łódź  ", "  łódź"),
        (
            "\t\n\r\u{000b}\u{000c} x \r\n",
            "x",
            "x \r\n",
            "\t\n\r\u{000b}\u{000c} x",
        ),
        (
            "\u{00a0}\u{feff}x\u{2028}\u{2029}",
            "x",
            "x\u{2028}\u{2029}",
            "\u{00a0}\u{feff}x",
        ),
        (
            "\u{2003}\u{3000}x\u{202f}",
            "x",
            "x\u{202f}",
            "\u{2003}\u{3000}x",
        ),
        ("\u{0085}x\u{0085}", "x", "x\u{0085}", "\u{0085}x"),
        (" \t ", "", "", ""),
        ("", "", "", ""),
    ];
    for (s, trimmed, start, end) in rows {
        assert_eq!(js::trim(s), trimmed, "trim({s:?})");
        assert_eq!(js::trim_start(s), start, "trim_start({s:?})");
        assert_eq!(js::trim_end(s), end, "trim_end({s:?})");
        assert_eq!(
            js::trimmed_strings(&[s.into(), s.into()]),
            vec![trimmed.to_string(), trimmed.to_string()]
        );
    }
}

#[test]
fn split_rows() {
    let rows: &[(&str, &str, &[&str])] = &[
        ("a,ą,,b,", ",", &["a", "ą", "", "b", ""]),
        ("żółw", "", &["ż", "ó", "ł", "w"]),
        ("", ",", &[""]),
        ("", "", &[]),
        ("a::b::", "::", &["a", "b", ""]),
        ("abc", ";", &["abc"]),
    ];
    for &(s, sep, expected) in rows {
        let want: Vec<String> = expected.iter().map(|x| (*x).to_string()).collect();
        assert_eq!(js::split(s, sep), want);
    }
}

#[test]
fn pad_rows() {
    let rows = [
        ("7", 2, "0", "07", "70"),
        ("123", 2, "0", "123", "123"),
        ("x", 6, "ąb", "ąbąbąx", "xąbąbą"),
        ("x", 6, "", "x", "x"),
        ("x", -1, " ", "x", "x"),
    ];
    for (s, len, fill, start, end) in rows {
        assert_eq!(js::pad_start(s, len, fill), start);
        assert_eq!(js::pad_end(s, len, fill), end);
    }
}

#[test]
fn uri_component() {
    let rows = [
        ("", ""),
        ("praca-2026_v1.md~", "praca-2026_v1.md~"),
        (
            "Zażółć gęślą jaźń",
            "Za%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85%20ja%C5%BA%C5%84",
        ),
        (
            "a b&c=d/e?f#g:h@i+j,k;l$",
            "a%20b%26c%3Dd%2Fe%3Ff%23g%3Ah%40i%2Bj%2Ck%3Bl%24",
        ),
        ("!*'()", "!*'()"),
        ("100% pewne", "100%25%20pewne"),
        ("tag 🎉", "tag%20%F0%9F%8E%89"),
    ];
    for (s, expected_encoded) in rows {
        let encoded = js::encode_uri_component(s);
        assert_eq!(encoded, expected_encoded);
        assert_eq!(js::decode_uri_component(&encoded), s);
    }
    assert_eq!(
        js::decode_uri_component("tag%3Apraca%2Fdom"),
        "tag:praca/dom"
    );
    assert_eq!(js::decode_uri_component("100%"), "100%");
    assert_eq!(js::decode_uri_component("%zz%41"), "%zzA");
}

#[test]
fn numbers_rows() {
    let nan = f64::NAN;
    let inf = f64::INFINITY;
    let ninf = f64::NEG_INFINITY;
    // (input, Number(s), parseInt(s), parseFloat(s))
    let rows: &[(&str, f64, f64, f64)] = &[
        ("", 0.0, nan, nan),
        (" ", 0.0, nan, nan),
        ("0", 0.0, 0.0, 0.0),
        ("42", 42.0, 42.0, 42.0),
        (" 42 ", 42.0, 42.0, 42.0),
        ("-7", -7.0, -7.0, -7.0),
        ("+3", 3.0, 3.0, 3.0),
        ("3.5", 3.5, 3.0, 3.5),
        (".5", 0.5, nan, 0.5),
        ("5.", 5.0, 5.0, 5.0),
        ("1e3", 1000.0, 1.0, 1000.0),
        ("1E-2", 0.01, 1.0, 0.01),
        ("-1.5e+2", -150.0, -1.0, -150.0),
        ("0x1F", 31.0, 31.0, 0.0),
        ("0X1f", 31.0, 31.0, 0.0),
        ("0o17", 15.0, 0.0, 0.0),
        ("0b101", 5.0, 0.0, 0.0),
        ("0x", nan, nan, 0.0),
        ("0xg", nan, nan, 0.0),
        ("-0x10", nan, -16.0, 0.0),
        ("12px", nan, 12.0, 12.0),
        ("px12", nan, nan, nan),
        ("1,5", nan, 1.0, 1.0),
        ("1.2.3", nan, 1.0, 1.2),
        ("Infinity", inf, nan, inf),
        ("-Infinity", ninf, nan, ninf),
        ("+Infinity", inf, nan, inf),
        ("infinity", nan, nan, nan),
        ("NaN", nan, nan, nan),
        ("1e400", inf, 1.0, inf),
        ("1e-400", 0.0, 1.0, 0.0),
        ("٣", nan, nan, nan),
        ("  -12.5abc", nan, -12.0, -12.5),
        ("\t\n7", 7.0, 7.0, 7.0),
        ("00012", 12.0, 12.0, 12.0),
        ("1_000", nan, 1.0, 1.0),
        ("e5", nan, nan, nan),
        (".", nan, nan, nan),
        ("-", nan, nan, nan),
        ("+", nan, nan, nan),
        ("-.5", -0.5, nan, -0.5),
    ];
    for &(s, exp_num, exp_int, exp_flt) in rows {
        let num = js::to_number(s);
        assert!(same_f64(num, exp_num), "Number({s:?}) = {num} vs {exp_num}");
        let i = js::parse_int(s);
        assert!(same_f64(i, exp_int), "parseInt({s:?}) = {i} vs {exp_int}");
        let f = js::parse_float(s);
        assert!(same_f64(f, exp_flt), "parseFloat({s:?}) = {f} vs {exp_flt}");
        assert_eq!(js::is_nan(num), exp_num.is_nan());
        assert_eq!(js::is_finite(num), exp_num.is_finite());
    }
}

#[test]
#[allow(clippy::excessive_precision)]
fn number_to_string_rows() {
    let rows: &[(f64, &str)] = &[
        (0.0, "0"),
        (-0.0, "0"),
        (1.0, "1"),
        (-1.0, "-1"),
        (0.5, "0.5"),
        (0.1, "0.1"),
        (0.1 + 0.2, "0.30000000000000004"),
        (1.0 / 3.0, "0.3333333333333333"),
        (123456789012345680000.0, "123456789012345680000"),
        (1e21, "1e+21"),
        (1.5e21, "1.5e+21"),
        (1e-6, "0.000001"),
        (1e-7, "1e-7"),
        (0.000001234, "0.000001234"),
        (123.456, "123.456"),
        (-1e-7, "-1e-7"),
        (9007199254740992.0, "9007199254740992"),
        (9007199254740994.0, "9007199254740994"),
        (f64::INFINITY, "Infinity"),
        (f64::NEG_INFINITY, "-Infinity"),
        (f64::NAN, "NaN"),
        (5e-324, "5e-324"),
        (1.7976931348623157e308, "1.7976931348623157e+308"),
        (100.0, "100"),
        (1e20, "100000000000000000000"),
    ];
    for &(x, expected) in rows {
        assert_eq!(js::number_to_string(x), expected, "x={x:?}");
    }
}

#[test]
fn to_fixed_rows() {
    let rows: &[(f64, i32, &str)] = &[
        (0.0, 0, "0"),
        (-0.0, 2, "0.00"),
        (1.005, 2, "1.00"),
        (2.5, 0, "3"),
        (0.5, 0, "1"),
        (-2.5, 0, "-3"),
        (1.45, 1, "1.4"),
        (123.456, 2, "123.46"),
        (-0.001, 2, "-0.00"),
        (1e21, 2, "1e+21"),
        (1e20, 0, "100000000000000000000"),
        (f64::NAN, 2, "NaN"),
        (f64::INFINITY, 2, "Infinity"),
        (0.000001, 5, "0.00000"),
    ];
    for &(x, digits, expected) in rows {
        assert_eq!(js::to_fixed(x, digits), expected, "({x}).toFixed({digits})");
    }
}

#[test]
fn atan2_rows() {
    let pairs = [
        (1.0, 1.0),
        (-1.0, 1.0),
        (1.0, -1.0),
        (-1.0, -1.0),
        (0.0, 0.0),
        (-0.0, -1.0),
        (0.0, -1.0),
        (1.0, 0.0),
        (-1.0, 0.0),
        (f64::INFINITY, f64::INFINITY),
        (f64::NAN, 1.0),
        (3.0, -4.0),
        (1e-300, 1e300),
    ];
    for (y, x) in pairs {
        assert!(same_f64(js::atan2(y, x), y.atan2(x)));
    }
}

#[test]
fn reg_exp_rows() {
    assert!(js::test("a1b22c333", r"\d+", ""));
    assert_eq!(js::search("a1b22c333", r"\d+", ""), Some(1));
    assert_eq!(js::match_regex("a1b22c333", r"\d+", ""), vec!["1"]);
    assert_eq!(
        js::match_regex("a1b22c333", r"\d+", "g"),
        vec!["1", "22", "333"]
    );
    assert_eq!(
        js::replace_regex("a1b22c333", r"\d+", "", "<$&>"),
        "a<1>b22c333"
    );
    assert_eq!(
        js::replace_regex("a1b22c333", r"\d+", "g", "<$&>"),
        "a<1>b<22>c<333>"
    );
    assert_eq!(
        js::replace_regex("2026-11-05", r"(\d+)-(\d+)-(\d+)", "", "$3.$2.$1"),
        "05.11.2026"
    );
    assert_eq!(
        js::replace_regex("key: wartość", r"(?<k>\w+):\s*(?<v>.*)", "", "$<v>=$<k>"),
        "$<v>=$<k>"
    );
    assert_eq!(
        js::replace_regex("Żółw ŻÓŁW żółw", "żółw", "gi", "[$&]"),
        "[Żółw] [ŻÓŁW] [żółw]"
    );
    assert_eq!(
        js::replace_regex("a\nb\nc", r"^(\w)$", "gm", "-$1-"),
        "-a-\n-b-\n-c-"
    );
    assert_eq!(js::replace_regex("abc", "x+", "g", "Y"), "abc");
    assert_eq!(
        js::replace_regex("cena 5", r"(\d)", "", "$$$1 $9 $"),
        "cena $5 $9 $"
    );
    assert_eq!(js::replace_regex("abc", "b", "", "[$`|$']"), "a[a|c]c");
    assert_eq!(js::replace_regex("zażółć", r"\u017c", "g", "Ż"), "zaŻółć");
    assert_eq!(js::replace_regex("zażółć", r"\u{17c}", "gu", "Ż"), "zaŻółć");
    assert_eq!(js::replace_regex("ab", r"a(x)?b", "", "[$1]"), "[]");
    assert_eq!(js::match_regex("ab", r"a(x)?b", ""), vec!["ab", ""]);
    assert_eq!(
        js::split_regex(" a  b c ", r"\s+", ""),
        vec!["", "a", "b", "c", ""]
    );
    assert_eq!(
        js::split_regex("a1b2c", r"(\d)", ""),
        vec!["a", "1", "b", "2", "c"]
    );
    assert_eq!(js::split_regex("abc", "", ""), vec!["a", "b", "c"]);
    assert_eq!(js::split_regex("", "x", ""), vec![""]);
    assert_eq!(
        js::replace_regex("[[link]] #tag", r"\[\[([^\]]+)\]\]", "g", "<$1>"),
        "<link> #tag"
    );
}

#[test]
fn reg_exp_beyond_the_engine() {
    assert!(js::test("a\nb", "a.b", "s"));
    assert!(!js::test("a\nb", "a.b", ""));
    assert!(js::split_regex("", "x*", "").is_empty());
    assert!(!js::test("((", "((", ""));
    assert_eq!(js::replace_regex("((", "((", "g", "x"), "((");
}

#[test]
fn lists() {
    let list = [1, 2, 3];
    assert_eq!(js::appended(&list, 4), vec![1, 2, 3, 4]);
    assert_eq!(js::concat(&list, &[4, 5]), vec![1, 2, 3, 4, 5]);
    assert_eq!(js::removed_at(&list, 1), vec![1, 3]);
    assert_eq!(js::removed_at(&list, 3), list);
    assert_eq!(js::removed_at(&list, -1), list);
    assert_eq!(js::inserted_at(&list, 1, 0), vec![1, 0, 2, 3]);
    assert_eq!(js::inserted_at(&list, 9, 0), vec![1, 2, 3, 0]);
    assert_eq!(js::inserted_at(&list, -4, 0), vec![0, 1, 2, 3]);
    assert_eq!(js::reversed(&list), vec![3, 2, 1]);
    assert_eq!(js::reversed::<i32>(&[]), Vec::<i32>::new());
    assert_eq!(js::filled(3, "-"), vec!["-", "-", "-"]);
    assert!(js::filled(-1, 0).is_empty());
    assert_eq!(js::range(4), vec![0, 1, 2, 3]);
    assert!(js::range(0).is_empty());

    let strings: Vec<String> = ["żaba", "Zebra", "", "ąb", "ab", "żaba", "10", "9"]
        .into_iter()
        .map(String::from)
        .collect();
    assert_eq!(
        js::without_string(&strings, "żaba").len(),
        strings.len() - 2
    );
    assert_eq!(
        js::sorted_strings(&strings),
        vec!["", "10", "9", "Zebra", "ab", "ąb", "żaba", "żaba"]
    );
    assert_eq!(
        js::unique_strings(&strings),
        vec!["żaba", "Zebra", "", "ąb", "ab", "10", "9"]
    );
    assert_eq!(
        js::non_empty_strings(&strings),
        vec!["żaba", "Zebra", "ąb", "ab", "żaba", "10", "9"]
    );
    assert_eq!(
        js::join_non_empty(&["a".into(), String::new(), "b".into()], ", "),
        "a, b"
    );
}

#[test]
fn objects() {
    let mut map = BTreeMap::new();
    map.insert("b".to_string(), "2".to_string());
    map.insert("a".to_string(), "ą".to_string());
    assert_eq!(js::keys(&map), vec!["a", "b"]);
    assert!(js::keys::<String>(&BTreeMap::new()).is_empty());

    let mut changes = BTreeMap::new();
    changes.insert("b".to_string(), "3".to_string());
    changes.insert("c".to_string(), "true".to_string());
    let m = js::merged(&map, &changes);
    assert_eq!(m["a"], "ą");
    assert_eq!(m["b"], "3");
    assert_eq!(m["c"], "true");

    assert_eq!(js::with_key(&map, "c", "1".to_string())["c"], "1");
    assert!(!js::without_key(&map, "a").contains_key("a"));
    assert_eq!(js::without_key(&map, "x"), map);
    assert!(js::has_key(&map, "a"));
    assert!(!js::has_key(&map, "c"));
}

#[test]
fn stringify_rows() {
    assert_eq!(js::stringify(&JsonValue::from(1)), "1");
    assert_eq!(js::stringify(&JsonValue::from(1.5)), "1.5");
    assert_eq!(js::stringify(&JsonValue::from(-0.0)), "0");
    assert_eq!(
        js::stringify(&JsonValue::from("zażółć \" \\ \n")),
        "\"zażółć \\\" \\\\ \\n\""
    );
    assert_eq!(js::stringify(&JsonValue::from(true)), "true");
    assert_eq!(js::stringify(&JsonValue::Null), "null");
    assert_eq!(js::stringify(&JsonValue::Undefined), "");
    assert_eq!(js::stringify(&JsonValue::Array(vec![])), "[]");
    assert_eq!(js::stringify(&JsonValue::Object(Object::new())), "{}");
    assert_eq!(
        js::stringify(&JsonValue::Array(vec![
            JsonValue::from(1),
            JsonValue::from("a"),
            JsonValue::Null,
            JsonValue::Array(vec![JsonValue::from(2)]),
        ])),
        "[1,\"a\",null,[2]]"
    );
    let mut inner = Object::new();
    inner.insert("c", "ł");
    let mut outer = Object::new();
    outer.insert("b", 1);
    outer.insert(
        "a",
        JsonValue::Array(vec![JsonValue::from(true), JsonValue::Object(inner)]),
    );
    assert_eq!(
        js::stringify(&JsonValue::Object(outer)),
        "{\"a\":[true,{\"c\":\"ł\"}],\"b\":1}"
    );
    assert_eq!(js::stringify(&JsonValue::from(f64::NAN)), "null");
    assert_eq!(js::stringify(&JsonValue::from(1e21)), "1e+21");
    assert_eq!(js::stringify(&JsonValue::from("\u{0001}")), "\"\\u0001\"");
}

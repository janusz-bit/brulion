//! The expression engine: operators and precedence, functions, units API and resource limits
//! (`tests/core/calc/tst_calc_engine.cpp`; its tokenizer rows are unit tests in `src/lexer.rs`).

mod common;

use std::time::{Duration, Instant};

use brulion_calc::{
    CalcError, CalcErrorCode, Currency, NumberFormatOptions, Scope, Unit, Value, boolean_word,
    evaluate_calc, find_unit, is_identifier, sanitize_identifier, superscript,
};
use common::{DE, EN, PL, inl, inl_in, last, last_in, nb, results};

const OPTS: NumberFormatOptions = NumberFormatOptions { grouping: true };

fn check_inline(rows: &[(&str, &str)]) {
    for (source, expected) in rows {
        assert_eq!(inl(source), *expected, "{source}");
    }
}

fn ambiguous(name: &str) -> String {
    format!(
        "!Niejednoznaczny przecinek w {name}(…): ułamek zapisz z kropką, a argumenty rozdziel średnikiem"
    )
}

fn unit(name: &str) -> Unit {
    Unit::new(find_unit(name).unwrap())
}

#[test]
fn lex_apostrophes() {
    assert_eq!(inl("concat('a', 'b')"), "ab");
    assert_eq!(inl("x'"), "!Nieoczekiwany fragment „'”");
}

// --- operators and precedence -------------------------------------------------------------------

#[test]
fn operators() {
    check_inline(&[
        ("2 + 3 * 4", "14"),
        ("(2 + 3) * 4", "20"),
        ("2^3^2", "512"),
        ("2**10", "1024"),
        ("-2^2", "-4"),
        ("2^-1", "0,5"),
        ("-(2 + 3)", "-5"),
        ("+5", "5"),
        ("--5", "5"),
        ("5!", "120"),
        ("0!", "1"),
        ("3!!", "720"),
        ("10 mod 3", "1"),
        ("10 MOD 4", "2"),
        ("7 % 2.5", "2"),
        ("2(3 + 4)", "14"),
        ("(1 + 1)(2 + 2)", "8"),
        ("2 pi", "6,283185307"),
        ("√(9) + √16", "7"),
        ("√16²", "16"),
        ("1 - 2 - 3", "-4"),
        ("12 / 3 / 2", "2"),
        ("e", "2,718281828"),
        ("0.1 + 0.2 == 0.3", "prawda"),
        ("1 = 1", "prawda"),
        ("2 <> 3", "prawda"),
    ]);
}

// mathjs' "rule 2" (the v1 engine): `number / number factor` divides the numbers first, so
// `1/2 kg` is half a kilogram, not 1/(2 kg). Other divisions keep the usual precedence.
#[test]
fn number_division_before_implicit_multiplication() {
    check_inline(&[
        ("1/2 kg", "0,5 kg"),
        ("1/2kg", "0,5 kg"),
        ("3/4 h to min", "45 min"),
        ("1/2 l + 250 ml", "0,75 l"),
        ("-1/2 kg", "-0,5 kg"),
        ("2 * 1/2 kg", "1 kg"),
        ("12,5 / 2 kg", "6,25 kg"),
        ("1/2 (3 + 1)", "2"),
        ("6 / 2 (1 + 2)", "9"),
        ("1/2 pi", "1,570796327"),
        ("1/2 PLN", "0,50 PLN"),
        ("1/2 €", "0,50 €"),
        ("20% of 1/2 kg", "0,1 kg"),
        ("1 / 2 / 2 kg", "1 kg⁻¹"),
        ("100 km / 2 h", "50 km/h"),
        ("8 pi / 2 pi", "4"),
        ("12 / 3 / 2", "2"),
        ("2^1/2 kg", "1 kg⁻¹"),
        ("1/2 to kg", "!Niezgodne jednostki"),
    ]);
}

#[test]
fn variable_division_keeps_precedence() {
    assert_eq!(last("x = 4\nx / 2 kg"), "2 kg⁻¹");
    assert_eq!(last("x = 4\n1 / 2 x"), "2");
}

#[test]
fn logic() {
    check_inline(&[
        ("false and brak", "fałsz"),
        ("true or brak", "prawda"),
        ("3 < 2 < brak", "fałsz"),
        ("1 < 2 < 3", "prawda"),
        ("1 < 2 <= 2 > 1", "prawda"),
        ("3 > 2 > 1 > 1", "fałsz"),
        ("true and false", "fałsz"),
        ("not true", "fałsz"),
        ("not 1 == 2", "prawda"),
        ("!false", "prawda"),
        ("true xor false", "prawda"),
        ("prawda && fałsz", "fałsz"),
        ("0 || 5", "prawda"),
        ("1 ? 2 : 3", "2"),
        ("0 ? 2 : 1 ? 3 : 4", "3"),
        ("\"a\" == \"a\"", "prawda"),
        ("\"a\" < \"b\"", "prawda"),
        ("true + 1", "2"),
        ("1 km == 1000 m", "prawda"),
        ("20°C > 60°F", "prawda"),
        ("1 km > 2 kg", "!Niezgodne jednostki"),
        ("true and brak", "!Nieznana zmienna: brak"),
    ]);
}

#[test]
fn english_booleans() {
    assert_eq!(inl_in("1 < 2", EN), "true");
    assert_eq!(inl_in("1 > 2", EN), "false");
}

// --- functions ----------------------------------------------------------------------------------

#[test]
fn functions() {
    check_inline(&[
        ("sum(1, 2, 3)", "6"),
        ("SUM(1; 2; 3)", "6"),
        ("suma(1; 2,5)", "3,5"),
        ("sum()", "0"),
        ("avg(1, 2, 3, 4)", "2,5"),
        ("average(2; 4)", "3"),
        ("mean(2; 4)", "3"),
        ("średnia(2; 4)", "3"),
        ("Średnia(2; 4)", "3"),
        ("min(3, 1, 2)", "1"),
        ("max(3, 1, 2)", "3"),
        ("max(2 h, 90 min)", "2 h"),
        ("min(2 h, 90 min)", "90 min"),
        ("count(1, \"a\", 2, true)", "2"),
        ("ile(1; 2)", "2"),
        ("median(3, 1, 2)", "2"),
        ("mediana(4; 1; 3; 2)", "2,5"),
        ("round(2.5)", "3"),
        ("round(-2.5)", "-3"),
        ("round(2.345, 2)", "2,35"),
        ("round(1.005, 2)", "1,01"),
        ("round(1234.5, -2)", "1200"),
        ("round(0.004, 2)", "0"),
        ("round(9.995, 2)", "10"),
        ("zaokr(2,345; 1)", "2,3"),
        ("round(12.345%, 1)", "12,3%"),
        ("round(2.567 km, 1)", "2,6 km"),
        ("floor(2.7)", "2"),
        ("floor(-2.5)", "-3"),
        ("ceil(2.1)", "3"),
        ("trunc(-2.7)", "-2"),
        ("abs(-5 zł)", "5 zł"),
        ("sign(-3)", "-1"),
        ("sqrt(2)", "1,414213562"),
        ("pierwiastek(9)", "3"),
        ("cbrt(-27)", "-3"),
        ("pow(2, 10)", "1024"),
        ("potęga(3; 2)", "9"),
        ("exp(1)", "2,718281828"),
        ("ln(e)", "1"),
        ("log(1000)", "3"),
        ("log(8, 2)", "3"),
        ("log10(0.01)", "-2"),
        ("log2(1024)", "10"),
        ("sin(pi / 2)", "1"),
        ("sin(90°)", "1"),
        ("cos(0)", "1"),
        ("tan(45 deg)", "1"),
        ("asin(1) * 2", "3,141592654"),
        ("acos(1)", "0"),
        ("atan(1) * 4", "3,141592654"),
        ("atan2(1, 1) * 4", "3,141592654"),
        ("mod(-1, 3)", "2"),
        ("MOD(7,5; 2)", "1,5"),
        ("not (1 > 2)", "prawda"),
        ("if(1 > 0, \"tak\", \"nie\")", "tak"),
        ("jeżeli(0; 1; 2)", "2"),
        ("jeśli(0; 1)", "fałsz"),
        ("if(1, 5, brak)", "5"),
        ("factorial(5)", "120"),
        ("silnia(4)", "24"),
    ]);
}

#[test]
fn function_errors() {
    check_inline(&[
        ("foo(1)", "!Nieznana funkcja: foo"),
        ("sin()", "!Za mało argumentów funkcji sin"),
        ("round(1, 2, 3)", "!Za dużo argumentów funkcji round"),
        ("avg()", "!Brak wartości liczbowych"),
        ("max(\"a\")", "!Brak wartości liczbowych"),
        ("sum(1 km, 2 kg)", "!Niezgodne jednostki"),
        ("min(1 km, 2 kg)", "!Niezgodne jednostki"),
        ("ln(0)", "!Argument poza dziedziną funkcji ln"),
        ("log(-1)", "!Argument poza dziedziną funkcji log"),
        ("log(8, 1)", "!Argument poza dziedziną funkcji log"),
        ("asin(2)", "!Argument poza dziedziną funkcji asin"),
        ("sqrt(2 m)", "!Niezgodne jednostki"),
        ("exp(2 m)", "!Niezgodne jednostki"),
        ("sin(2 m)", "!Niezgodne jednostki"),
        ("(-1)!", "!Argument poza dziedziną funkcji !"),
        ("2.5!", "!Argument poza dziedziną funkcji !"),
        ("171!", "!Liczba jest za duża"),
        ("(-8)^(1/3)", "!Argument poza dziedziną funkcji ^"),
        ("x(1)", "!Nieznana funkcja: x"),
        ("round(2.5, 0/0)", "!Argument poza dziedziną funkcji round"),
        ("round(2.5, ∞)", "2,5"),
        ("import(\"x\")", "!Nieznana funkcja: import"),
        ("evaluate(\"1 + 1\")", "!Nieznana funkcja: evaluate"),
    ]);
}

#[test]
fn decimal_comma_in_calls() {
    // A ',' between digits in a call without ';' is never silently read the wrong way: it is a
    // decimal comma when only that gives the function a valid number of arguments, a separator
    // when only that does, and an error when both would.
    let rows: &[(&str, &str)] = &[
        ("sqrt(2,25)", "1,5"),
        ("pierwiastek(2,25)", "1,5"),
        ("floor(1,5)", "1"),
        ("ceil(1,5)", "2"),
        ("abs(-1,5)", "1,5"),
        ("ln(1,0)", "0"),
        ("sqrt(2,25) + 1,5", "3"),
        ("sqrt(sqrt(5,0625))", "1,5"),
        ("pow(2,5)", "32"),
        ("potęga(2,5)", "32"),
        ("mod(7,5)", "2"),
        ("atan2(0,5)", "0"),
        ("round(2,5)", "@round"),
        ("zaokr(12,75)", "@zaokr"),
        ("zaokrąglij(12,75)", "@zaokrąglij"),
        ("max(1,5)", "@max"),
        ("średnia(2,5)", "@średnia"),
        ("log(8,2)", "@log"),
        ("max(sqrt(2,25), round(2,5))", "@round"),
        ("concat(\"a\", 1,5)", "@concat"),
        ("round(2,5; 0)", "3"),
        ("max(1,5; 2)", "2"),
        ("round(2.5)", "3"),
        ("round(2, 5)", "2"),
        ("max(1, 5)", "5"),
        ("round(2.345,2)", "2,35"),
        ("sum(1,2,3)", "6"),
        ("max(1,5, 2)", "@max"),
        ("sqrt(2,25, 4)", "!Za dużo argumentów funkcji sqrt"),
    ];
    for (source, expected) in rows {
        let expected = match expected.strip_prefix('@') {
            Some(name) => ambiguous(name),
            None => expected.to_string(),
        };
        assert_eq!(inl(source), expected, "{source}");
    }
}

#[test]
fn decimal_comma_in_calls_elsewhere() {
    // Variables, block lines, user functions (their arguments as written: a wrong count is an
    // error), table formulas and English.
    assert_eq!(
        results("netto = 100\nzaokr(netto * 1,23)\nzaokr(netto * 1,23; 2)\nnetto * 1,23"),
        [
            "100".to_string(),
            ambiguous("zaokr"),
            "123".into(),
            "123".into()
        ]
    );
    assert_eq!(last("f(x) = x^2\nf(2,5)"), "!Za dużo argumentów funkcji f");
    assert_eq!(inl_in("sqrt(2,25)", EN), "1.5");
    assert_eq!(inl_in("sqrt(1,000)", EN), "31.6227766"); // English thousands
    assert_eq!(
        inl_in("max(1,000)", EN),
        "!Ambiguous comma in max(…): write decimals with a dot or separate arguments with “;”"
    );
}

#[test]
fn english_errors() {
    assert_eq!(inl_in("ln(0)", EN), "!Argument out of range for ln");
    assert_eq!(inl_in("foo(1)", EN), "!Unknown function: foo");
    assert_eq!(inl_in("1 km + 1 kg", EN), "!Units do not match");
    assert_eq!(inl_in("\"x\" * 2", EN), "!Cannot convert “x” to a number");
}

#[test]
fn german_errors() {
    assert_eq!(
        inl_in("ln(0)", DE),
        "!Argument außerhalb des Definitionsbereichs von ln"
    );
    assert_eq!(inl_in("foo(1)", DE), "!Unbekannte Funktion: foo");
    assert_eq!(
        inl_in("1 km + 1 kg", DE),
        "!Einheiten passen nicht zusammen"
    );
    assert_eq!(
        inl_in("\"x\" * 2", DE),
        "!„x“ lässt sich nicht in eine Zahl umwandeln"
    );
}

// German words: functions, booleans, "von" (percent of), sums of a block, numbers as Polish.
#[test]
fn german_words() {
    assert_eq!(inl_in("summe(1; 2; 3)", DE), "6");
    assert_eq!(inl_in("durchschnitt(2; 4)", DE), "3");
    assert_eq!(inl_in("mittelwert(2; 4)", DE), "3");
    assert_eq!(inl_in("anzahl(5; 6; 7)", DE), "3");
    assert_eq!(inl_in("wurzel(16)", DE), "4");
    assert_eq!(inl_in("potenz(2; 10)", DE), "1024");
    assert_eq!(inl_in("runden(2,456; 1)", DE), "2,5");
    assert_eq!(inl_in("wenn(1 > 2; 10; 20)", DE), "20");
    assert_eq!(inl_in("fakultät(5)", DE), "120");
    assert_eq!(inl_in("20% von 300", DE), "60");
    assert_eq!(inl_in("1 = 1", DE), "wahr");
    assert_eq!(inl_in("wahr and falsch", DE), "falsch");
    assert_eq!(inl_in("1234567,5", DE), nb("1_234_567,5"));
    assert_eq!(inl_in("2 Stunden + 30 Minuten", DE), "2,5 h");
    assert_eq!(inl_in("3 Wochen", DE), "3 Wo.");
    assert_eq!(last_in("10\n20\nsumme", DE), "30");
    assert_eq!(last_in("10\n20\ngesamt", DE), "30");
    // The words of every language work in each.
    assert_eq!(inl_in("summe(1; 2)", PL), "3");
    assert_eq!(inl_in("suma(1; 2)", DE), "3");
}

#[test]
fn german_names_are_their_functions() {
    // A German name is its English function: the same result, the same error for too few or too
    // many arguments.
    let rows = [
        ("summe", "sum"),
        ("durchschnitt", "avg"),
        ("mittelwert", "avg"),
        ("anzahl", "count"),
        ("runden", "round"),
        ("wurzel", "sqrt"),
        ("potenz", "pow"),
        ("wenn", "if"),
        ("fakultät", "factorial"),
        ("fakultat", "factorial"),
    ];
    for (german, english) in rows {
        for arguments in ["()", "(4)", "(4; 2)", "(4; 2; 1)", "(4; 2; 1; 3)"] {
            let expected = inl_in(&format!("{english}{arguments}"), DE).replace(english, german);
            assert_eq!(
                inl_in(&format!("{german}{arguments}"), DE),
                expected,
                "{german}{arguments}"
            );
        }
    }
}

// --- overflow and limits ------------------------------------------------------------------------

#[test]
fn overflow() {
    assert_eq!(inl("10^400"), "!Liczba jest za duża");
    assert_eq!(inl("1e999"), "!Liczba jest za duża");
    assert_eq!(inl("1e308 * 10"), "!Liczba jest za duża");
    assert_eq!(inl("1e308 + 1e308"), "!Liczba jest za duża");
    assert_eq!(inl("exp(1000)"), "!Liczba jest za duża");
    assert_eq!(inl("0^-1"), "∞");
    assert_eq!(inl("m^1000"), "!Niezgodne jednostki");
}

#[test]
fn unit_powers_are_bounded() {
    // Each step is a legal exponent, but the unit's power would overflow an int.
    assert_eq!(inl("((((m^99)^99)^99)^99)^99"), "!Niezgodne jednostki");
    assert_eq!(inl("(m^99)^2"), "!Niezgodne jednostki");
    assert_eq!(inl("(m³)^40"), "!Niezgodne jednostki");
    assert_eq!(inl("1 km to (m^99)^99"), "!Niezgodne jednostki");
    assert_eq!(inl("(m^9)^9"), "1 m⁸¹");
    assert_eq!(inl("(1 m³)^33"), "1 m⁹⁹");
    // The Unit API saturates instead of wrapping around.
    let m = unit("m");
    assert!(m.power(i32::MAX).power(i32::MAX).dimension()[0] > 0);
    assert!(m.power(i32::MIN).power(3).dimension()[0] < 0);
    assert!(Unit::product(&m.power(i32::MAX), &m.power(i32::MAX)).dimension()[0] > 0);
}

#[test]
fn too_long() {
    let expr = format!("{}1", "1+".repeat(3000));
    assert_eq!(inl(&expr), "!Wyrażenie jest za długie");
    assert_eq!(last(&expr), "!Wyrażenie jest za długie");
}

#[test]
fn deep_nesting() {
    assert_eq!(
        inl(&format!("{}1{}", "(".repeat(150), ")".repeat(150))),
        "1"
    );
    assert_eq!(
        inl(&format!("{}1{}", "(".repeat(1500), ")".repeat(1500))),
        "!Obliczenie jest zbyt złożone"
    );
    assert_eq!(
        inl(&format!("3{}", "!".repeat(1000))),
        "!Obliczenie jest zbyt złożone"
    );
    assert_eq!(
        inl(&format!("2{}", "^1".repeat(1000))),
        "!Obliczenie jest zbyt złożone"
    );
    assert_eq!(
        inl(&format!("{}1", "-".repeat(1500))),
        "!Obliczenie jest zbyt złożone"
    );
}

#[test]
fn long_operator_chains() {
    // A long line of terms (as v1 allowed up to the 4000-character limit): left-associative
    // chains are evaluated iteratively, so their length is not a nesting depth.
    let sum = format!("1{}", "+1".repeat(1999));
    assert_eq!(inl(&sum), "2000");
    assert_eq!(last(&sum), "2000");
    let mut mixed = String::from("1000");
    for i in 0..600 {
        mixed += match i % 3 {
            0 => " - 1",
            1 => " * 1",
            _ => " / 1",
        };
    }
    assert_eq!(inl(&mixed), "800");
    let percents = format!("100 zł{}", " + 0%".repeat(700));
    assert_eq!(inl(&percents), "100 zł");
    let implicit = format!("x = 1\n1{}", " x".repeat(1300));
    assert_eq!(last(&implicit), "1");
    let target = format!("1 m to m{}", "*m".repeat(1300));
    assert!(!inl(&target).is_empty()); // bounded, never a crash
}

fn run_with_stack<T: Send + 'static>(stack: usize, work: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(stack)
        .spawn(work)
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn deep_evaluation_fits_a_small_stack() {
    // Calculations may run on worker threads (512 KiB stacks on some platforms): realistic deep
    // expressions must fit, and hostile ones that hit the evaluation-depth limit must fit in
    // 2 MiB (debug builds optimise brulion-calc too: rust/Cargo.toml).
    let (shown_sum, recursive) = run_with_stack(512 * 1024, || {
        (
            inl(&format!("1{}", "+1".repeat(1999))),
            last("f(n) = n < 1 ? 0 : 1 + f(n - 1)\nf(99)"),
        )
    });
    assert_eq!(shown_sum, "2000");
    assert_eq!(recursive, "99");
    let mut nested = String::from("g(n - 1)"); // the recursion happens inside 90 levels of nesting
    for _ in 0..90 {
        nested = format!("20% of ({nested})");
    }
    let hostile = format!("g(n) = n < 1 ? 0 : {nested}\ng(99)");
    let deepest = run_with_stack(2 * 1024 * 1024, move || last(&hostile));
    assert_eq!(deepest, "!Zbyt głęboka rekurencja");
}

#[test]
fn infinite_recursion() {
    let mut scope = Scope::default();
    let lines = evaluate_calc("f(x) = f(x)\nf(1)\n2 + 2", &mut scope, PL);
    assert_eq!(lines[1].error, "Zbyt głęboka rekurencja");
    assert_eq!(lines[2].value, "4");
}

#[test]
fn exponential_recursion_is_bounded() {
    let started = Instant::now();
    let mut scope = Scope::default();
    let lines = evaluate_calc(
        "f(n) = n < 1 ? 1 : f(n - 1) + f(n - 1)\nf(40)\nf(10)\n2 + 2",
        &mut scope,
        PL,
    );
    assert_eq!(lines[1].error, "Obliczenie jest zbyt złożone");
    assert_eq!(lines[2].value, "1024");
    assert_eq!(lines[3].value, "4");
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "the work budget must stop the evaluation quickly"
    );
    assert_eq!(
        last("fib(n) = n < 2 ? n : fib(n - 1) + fib(n - 1 - 1)\nfib(15)"),
        "610"
    );
}

#[test]
fn total_budget_per_block() {
    // Each line alone fits the per-expression budget; together they exceed the total.
    let block = "f(n) = n < 1 ? 1 : f(n - 1) + f(n - 1)\nf(14)\n".repeat(40);
    let mut scope = Scope::default();
    let lines = evaluate_calc(&block, &mut scope, PL);
    assert_eq!(lines[1].value, nb("16_384"));
    assert_eq!(lines[lines.len() - 2].error, "Obliczenie jest zbyt złożone");
    let mut fresh = Scope::default();
    assert_eq!(
        evaluate_calc(
            "f(n) = n < 1 ? 1 : f(n - 1) + f(n - 1)\nf(14)",
            &mut fresh,
            PL
        )[1]
        .value,
        nb("16_384")
    );
}

#[test]
fn long_strings() {
    let mut scope = Scope::default();
    let lines = evaluate_calc(
        "s = \"abcdefghij\"\nf(x, n) = n < 1 ? x : f(concat(x, x), n - 1)\nf(s, 20)",
        &mut scope,
        PL,
    );
    assert_eq!(lines[2].error, "Wynik jest za duży (limit 100000)");
    assert_eq!(inl("concat(\"zażółć\", \" \", \"gęślą\")"), "zażółć gęślą");
}

#[test]
fn string_work_is_metered() {
    // Copying and comparing long strings costs work by length, not one unit per node: a block
    // cannot keep the CPU busy for seconds with 64 KiB strings.
    let mut block = String::from(
        "d(x, n) = n < 1 ? x : d(concat(x, x), n - 1)\nt = d(\"abcdefgh\", 13)\n\
         h(n) = n < 1 ? concat(t, \"\") : if(h(n - 1) == h(n - 1), \"\", \"\")\n",
    );
    block += &"h(17)\n".repeat(5);
    let mut scope = Scope::default();
    let started = Instant::now();
    let lines = evaluate_calc(&block, &mut scope, PL);
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(lines[1].value.chars().count(), 1000); // 65 536 characters, shown truncated
    assert_eq!(lines[3].error, "Obliczenie jest zbyt złożone");
    assert_eq!(inl("concat(\"a\", 1, \"b\") == \"a1b\""), "prawda");
}

#[test]
fn lists_are_bounded_before_allocation() {
    // Regression: list values were deep-copied on every use and charged only after being built,
    // so three short lines (x: 1300 items, y: 700 × x, sum(y, y, …)) allocated gigabytes.
    let x = format!("x = [{}]", vec!["1"; 1300].join(", "));
    let y = format!("y = [{}]", vec!["x"; 700].join(", "));
    let sum = format!("sum({})", vec!["y"; 40].join(", "));
    let mut scope = Scope::default();
    let started = Instant::now();
    let lines = evaluate_calc(&format!("{x}\n{y}\n{sum}"), &mut scope, PL);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(lines[0].assigned, "x");
    assert_eq!(lines[1].error, "Wynik jest za duży (limit 20000)");
    assert!(lines[2].has_error());
    // Realistic lists still work, also when nested and passed around.
    assert_eq!(
        last(&format!("{x}\nz = [x, x, x]\nsum(z) + count(z, z, z)")),
        nb("15_600")
    );
    assert_eq!(inl("[[1, 2], [3]]"), "[1; 2; 3]");
    let mut copies = Scope::default();
    evaluate_calc(&format!("{x}\nw = x"), &mut copies, PL);
    assert_eq!(copies.value("w").items().len(), 1300);
    assert_eq!(copies.value("w"), copies.value("x"));
    assert_eq!(Value::list(Vec::new()).items().len(), 0);
    assert!(Value::number(1.0).items().is_empty());
}

// --- units API ----------------------------------------------------------------------------------

#[test]
fn unit_lookup() {
    assert!(find_unit("km").is_some());
    assert!(find_unit("godz").is_some());
    let same = |a: &str, b: &str| std::ptr::eq(find_unit(a).unwrap(), find_unit(b).unwrap());
    assert!(same("godz", "h"));
    assert!(same("dni", "d"));
    assert!(same("°C", "C"));
    assert!(!same("MB", "Mb"));
    assert!(find_unit("KM2").is_none());
    assert!(find_unit("").is_none());
    assert!(find_unit("°C").unwrap().is_temperature());
    assert_eq!(find_unit("km").unwrap().factor, 1000.0);
}

#[test]
fn unit_algebra() {
    let (km, h, m) = (unit("km"), unit("h"), unit("m"));
    assert_eq!(Unit::quotient(&km, &h).to_string(PL), "km/h");
    assert_eq!(Unit::quotient(&km, &h).dimension(), [1, 0, -1, 0, 0, 0]);
    assert!(Unit::quotient(&km, &m).is_empty());
    assert_eq!(Unit::product(&km, &m).to_string(PL), "km²");
    assert_eq!(Unit::quotient(&Unit::default(), &h).to_string(PL), "h⁻¹");
    assert_eq!(
        Unit::quotient(&m, &Unit::product(&h, &h)).to_string(PL),
        "m/h²"
    );
    let (kg, s) = (unit("kg"), unit("s"));
    assert_eq!(
        Unit::quotient(&Unit::product(&kg, &m), &s.power(2)).to_string(PL),
        "N"
    );
    assert_eq!(
        Unit::quotient(&kg, &Unit::product(&m, &s.power(2))).to_string(PL),
        "Pa"
    );
    assert_eq!(Unit::product(&unit("kW"), &h).to_string(PL), "kWh");
    assert_eq!(unit("m2").root(2).unwrap().to_string(PL), "m");
    assert!(m.root(2).is_none());
    assert_eq!(m.power(3).to_string(PL), "m³");
    assert_eq!(unit("km").scale(), 1000.0);
    assert_eq!(superscript(-12), "⁻¹²");
    assert_eq!(unit("week").to_string(EN), "wk");
    assert_eq!(unit("rok").to_string(PL), "r.");
}

#[test]
fn value_api() {
    let v = Value::quantity(5000.0, unit("km"));
    assert_eq!(v.magnitude(), 5.0);
    assert_eq!(v.format(PL, OPTS), "5 km");
    assert_eq!(v.numeric_value(), Some(5.0));
    assert_eq!(Value::percent(0.15).format(PL, OPTS), "15%");
    let pln = Currency {
        code: "PLN".into(),
        symbol: "zł".into(),
        prefix: false,
    };
    assert_eq!(Value::money(12.5, pln).format(PL, OPTS), "12,50 zł");
    assert_eq!(Value::boolean(true).format(EN, OPTS), "true");
    assert_eq!(Value::boolean(true).numeric_value(), None);
    assert_eq!(Value::string("żółw").format(PL, OPTS), "żółw");
    assert!(Value::default().format(PL, OPTS).is_empty());
    assert_eq!(Value::number(2.0), Value::number(2.0));
    assert!(Value::number(2.0) != Value::percent(2.0));
    assert_eq!(
        Value::string("x".repeat(2000))
            .format(PL, OPTS)
            .chars()
            .count(),
        1000
    );
}

#[test]
fn scope_api() {
    let mut scope = Scope::default();
    scope.set("ilos\u{301}c\u{301}", Value::number(3.0)); // stored as NFC
    assert!(scope.contains("ilość"));
    assert_eq!(scope.number("ilość"), Some(3.0));
    assert!(scope.find("ilość").is_some());
    assert!(scope.ans().is_none());
    scope.set("ans", Value::number(1.0));
    assert_eq!(scope.ans().unwrap().si(), 1.0);
    assert!(scope.remove("ans"));
    assert_eq!(scope.len(), 1);
    assert_eq!(scope.number("brak"), None);
    assert!(scope.formatted("brak", PL).is_empty());
    scope.clear();
    assert!(scope.is_empty());
}

#[test]
fn identifiers() {
    assert!(is_identifier("ilość"));
    assert!(is_identifier("_x"));
    assert!(is_identifier("żółć_2"));
    assert!(!is_identifier("2x"));
    assert!(!is_identifier("a b"));
    assert!(!is_identifier("a-b"));
    assert!(!is_identifier(""));
    assert_eq!(sanitize_identifier("due-date"), "due_date");
    assert_eq!(sanitize_identifier("cena netto"), "cena_netto");
    assert_eq!(sanitize_identifier("Cena"), "Cena");
    assert_eq!(sanitize_identifier("2026"), "_2026");
    assert_eq!(sanitize_identifier("  kurs EUR "), "kurs_EUR");
    assert_eq!(sanitize_identifier("---"), "");
    assert_eq!(sanitize_identifier(""), "");
    assert_eq!(sanitize_identifier("zażółć gęślą"), "zażółć_gęślą");
}

#[test]
fn error_messages() {
    assert_eq!(
        CalcError::new(CalcErrorCode::RefError, "B1").message(PL),
        "Błąd w komórce B1"
    );
    assert_eq!(
        CalcError::new(CalcErrorCode::RefError, "B1").message(EN),
        "Error in cell B1"
    );
    assert_eq!(
        CalcError::new(CalcErrorCode::UndefinedSymbol, "%1 %2").message(PL),
        "Nieznana zmienna: %1 %2"
    );
    assert!(!CalcError::default().is_error());
    assert!(CalcError::default().message(PL).is_empty());
    assert_eq!(boolean_word(false, PL), "fałsz");
}

#[test]
fn nan_extremes_ignore_argument_order() {
    // Any NaN argument makes min, max and median NaN, wherever it stands.
    for (expression, expected) in [
        ("max(0/0; 5)", "NaN"),
        ("max(5; 0/0)", "NaN"),
        ("min(0/0; 5)", "NaN"),
        ("min(5; 0/0)", "NaN"),
        ("median(0/0; 1; 2)", "NaN"),
        ("median(1; 2; 0/0)", "NaN"),
        ("median(1; 0/0; 2)", "NaN"),
        ("median(1; 2; 0/0; 3)", "NaN"),
        ("max(1 km; 0/0 m)", "NaN m"),
        ("max(3; 1; 2)", "3"),
        ("min(3; 1; 2)", "1"),
        ("median(3; 1; 2)", "2"),
        ("median(4; 1; 3; 2)", "2,5"),
        ("median(-0; 0)", "0"),
    ] {
        assert_eq!(inl(expression), expected, "{expression}");
    }
    // Long lists (sort_by may panic on an order that is not total past 20 items).
    let mut items: Vec<String> = (1..=30).map(|i| i.to_string()).collect();
    for at in [0, 7, 15, 29] {
        items[at] = "0/0".to_string();
    }
    let list = items.join("; ");
    for function in ["max", "min", "median"] {
        assert_eq!(inl(&format!("{function}({list})")), "NaN", "{function}");
    }
    let rev: Vec<String> = items.iter().rev().cloned().collect();
    for function in ["max", "min", "median"] {
        assert_eq!(
            inl(&format!("{function}({})", rev.join("; "))),
            "NaN",
            "{function}"
        );
    }
}

#[test]
fn root_units() {
    for (expression, expected) in [
        ("sqrt(1 ha)", "100 m"),
        ("sqrt(4 ha)", "200 m"),
        ("sqrt(1 a)", "10 m"),
        ("sqrt(1 km^2)", "1 km"),
        ("sqrt(16 m²)", "4 m"),
        ("cbrt(1 l)", "0,1 m"),
        ("cbrt(1 ml)", "0,01 m"),
        ("cbrt(1000 l)", "1 m"),
        ("cbrt(8 cm³)", "2 cm"),
        ("sqrt(1 m)", "!Niezgodne jednostki"),
        ("sqrt(1 l)", "!Niezgodne jednostki"),
        ("cbrt(1 ha)", "!Niezgodne jednostki"),
        ("sqrt(2 kg)", "!Niezgodne jednostki"),
    ] {
        assert_eq!(inl(expression), expected, "{expression}");
    }
}

//! Limit-ladder parser and evaluator tests for `brulion-calc`: deeply nested expressions
//! (`64..=2048`), recursive user functions, mid-UTF-8 / structural truncations, and Polish
//! diacritics (`ąćęłńóśźżĄĆĘŁŃÓŚŹŻ`) executed on a bounded-stack worker thread.

use brulion_calc::{
    CalcLocale, Scope, evaluate_calc, evaluate_inline, evaluate_table, parse_table,
};

const LADDER_DEPTHS: &[usize] = &[64, 256, 512, 1024, 2048];
const POLISH_SAMPLE: &str = "Zażółć gęślą jaźń ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ";

/// Runs `work` on a 2 MiB stack (matches `brulion-calc/src/lib.rs` stack budget guarantee).
fn run_on_bounded_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .name("calc-limit-ladder".to_owned())
        .stack_size(2 * 1024 * 1024)
        .spawn(work)
        .expect("spawn bounded-stack worker")
        .join()
        .expect("worker panicked or overflowed stack")
}

#[test]
fn expression_nesting_ladder_returns_graceful_errors() {
    run_on_bounded_stack(|| {
        let scope = Scope::default();
        for &depth in LADDER_DEPTHS {
            // Nested parentheses.
            let parens = format!("{}1 + 2{}", "(".repeat(depth), ")".repeat(depth));
            let res = evaluate_inline(&parens, &scope, CalcLocale::Polish);
            if depth <= 64 {
                assert!(!res.has_error(), "depth {depth} should succeed: {res:?}");
                assert_eq!(res.value, "3");
            } else {
                assert!(
                    res.has_error(),
                    "depth {depth} past MAX_PARSE_DEPTH must return a CalcError, got {res:?}"
                );
            }

            // Unary chains.
            let unary = format!("{}1", "-".repeat(depth));
            let ures = evaluate_inline(&unary, &scope, CalcLocale::Polish);
            if depth > 200 {
                assert!(ures.has_error(), "unary depth {depth} must error cleanly");
            }

            // Right-associative power tower.
            let mut power = String::with_capacity(depth * 2 + 1);
            for _ in 0..depth {
                power.push_str("2^");
            }
            power.push('1');
            let _ = evaluate_inline(&power, &scope, CalcLocale::Polish);

            // Nested lists.
            let lists = format!("{}42{}", "[".repeat(depth), "]".repeat(depth));
            let lres = evaluate_inline(&lists, &scope, CalcLocale::Polish);
            if depth > 200 {
                assert!(
                    lres.has_error(),
                    "nested list depth {depth} must error cleanly"
                );
            }

            // Nested function calls with Polish text.
            let calls = format!(
                "{}\"{POLISH_SAMPLE}\"{}",
                "lower(".repeat(depth),
                ")".repeat(depth)
            );
            let cres = evaluate_inline(&calls, &scope, CalcLocale::Polish);
            if depth > 200 {
                assert!(
                    cres.has_error(),
                    "nested call depth {depth} must error cleanly"
                );
            }
        }
    });
}

#[test]
fn recursive_user_functions_stop_gracefully_at_call_limit() {
    run_on_bounded_stack(|| {
        let mut scope = Scope::default();
        let direct = "f(x) = f(x - 1)\nf(10000)";
        let res = evaluate_calc(direct, &mut scope, CalcLocale::Polish);
        assert_eq!(res.len(), 2);
        assert!(
            res[1].has_error(),
            "unbounded user recursion must return CalcError instead of overflowing stack"
        );

        let mut scope2 = Scope::default();
        let mutual = "żółć(x) = gęślą(x + 1)\ngęślą(x) = żółć(x + 1)\nżółć(1)";
        let res2 = evaluate_calc(mutual, &mut scope2, CalcLocale::Polish);
        assert_eq!(res2.len(), 3);
        assert!(
            res2[2].has_error(),
            "mutual user recursion must return CalcError instead of overflowing stack"
        );
    });
}

#[test]
fn table_formula_nesting_and_polish_headers_ladder() {
    run_on_bounded_stack(|| {
        let scope = Scope::default();
        for &depth in &[64usize, 256, 512] {
            let expr = format!("{}10 + 5{}", "(".repeat(depth), ")".repeat(depth));
            let md = format!(
                "| Żółć | Gęślą | Wynik ąćę |\n| --- | --- | --- |\n| 12,5 zł | ={expr} | =SUM(A1:B1) |\n"
            );
            if let Some(table) = parse_table(&md) {
                let eval = evaluate_table(&table, CalcLocale::Polish, &scope);
                assert_eq!(eval.values.len(), 1);
            }
        }
    });
}

#[test]
fn mid_utf8_and_structural_truncation_ladder() {
    run_on_bounded_stack(|| {
        let program = concat!(
            "żółć = 12,5 zł + 3,75 zł\n",
            "gęślą(x) = (x * 2) + 1\n",
            "wynik = gęślą(4) + sum([1; 2; 3])\n",
            "tekst = concat(\"Zażółć gęślą jaźń \", \"ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ\")\n",
            "długość = 1500 m to km\n",
        );

        let raw_bytes = program.as_bytes();
        let empty_scope = Scope::default();
        for cut in 0..=raw_bytes.len() {
            let prefix = String::from_utf8_lossy(&raw_bytes[..cut]);
            let mut scope = Scope::default();
            let _ = evaluate_calc(&prefix, &mut scope, CalcLocale::Polish);
            let _ = evaluate_inline(&prefix, &empty_scope, CalcLocale::Polish);
        }

        // Verify valid full program succeeds and preserves Polish diacritics.
        let mut final_scope = Scope::default();
        let results = evaluate_calc(program, &mut final_scope, CalcLocale::Polish);
        assert!(
            results.iter().all(|r| !r.has_error()),
            "valid Polish calc program failed: {results:?}"
        );
        assert_eq!(results[3].value, "Zażółć gęślą jaźń ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ");
    });
}

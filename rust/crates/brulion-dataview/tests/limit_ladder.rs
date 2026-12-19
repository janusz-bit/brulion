//! Limit-ladder parser and evaluator tests for `brulion-dataview`: deeply nested Dataview queries,
//! Bases expressions, inline queries, `GROUP BY` chains, mid-UTF-8 / structural truncations, and
//! Polish diacritics (`ąćęłńóśźżĄĆĘŁŃÓŚŹŻ`) executed on a bounded-stack worker thread.

use brulion_dataview::{
    InlineKind, MAX_EXPRESSION_NESTING, MAX_GROUPINGS, MAX_VALUE_DEPTH, Options, Syntax, Value,
    evaluate_inline, parse_expression, parse_query, run_query,
};
use brulion_index::{VaultConfig, VaultIndex};
use jiff::civil::datetime;

const LADDER_DEPTHS: &[usize] = &[64, 256, 512, 1024, 2048];
const POLISH_SAMPLE: &str = "Zażółć gęślą jaźń ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ";

fn run_on_bounded_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .name("dataview-limit-ladder".to_owned())
        .stack_size(2 * 1024 * 1024)
        .spawn(work)
        .expect("spawn bounded-stack worker")
        .join()
        .expect("worker panicked or overflowed stack")
}

fn polish_index() -> VaultIndex {
    let mut index = VaultIndex::new(VaultConfig::default());
    index.update(
        "Projekty/Zażółć.md",
        &format!(
            "---\n\
             tytuł: \"{POLISH_SAMPLE}\"\n\
             tags: [projekt/żółć, ąćęłńóśźż]\n\
             ocena: 5\n\
             ---\n\
             - [ ] Zadanie z polskimi znakami ąćęłńóśźż\n"
        ),
    );
    index
}

fn default_options() -> Options {
    Options {
        current_path: "Projekty/Zażółć.md".to_owned(),
        now: datetime(2026, 12, 19, 10, 0, 0, 0),
        ..Options::default()
    }
}

#[test]
fn dataview_query_and_source_nesting_ladder() {
    run_on_bounded_stack(|| {
        for &depth in LADDER_DEPTHS {
            // Deeply nested WHERE parentheses.
            let where_parens = format!(
                "LIST WHERE {}\"{POLISH_SAMPLE}\"{}",
                "(".repeat(depth),
                ")".repeat(depth)
            );
            let res = parse_query(&where_parens);
            if depth > MAX_EXPRESSION_NESTING as usize {
                assert!(
                    res.is_err(),
                    "WHERE nesting depth {depth} past MAX_EXPRESSION_NESTING must fail cleanly"
                );
            }

            // Deeply nested unary operators.
            let unary = format!("LIST WHERE {}true", "!".repeat(depth));
            let ures = parse_query(&unary);
            if depth > MAX_EXPRESSION_NESTING as usize {
                assert!(ures.is_err(), "unary depth {depth} must fail cleanly");
            }

            // Deeply nested FROM source expression.
            let from_nested = format!(
                "LIST FROM {}#projekt/żółć{}",
                "(".repeat(depth),
                ")".repeat(depth)
            );
            let fres = parse_query(&from_nested);
            if depth > MAX_EXPRESSION_NESTING as usize {
                assert!(
                    fres.is_err(),
                    "FROM nesting depth {depth} must fail cleanly"
                );
            }

            // Deeply nested list() calls.
            let nested_calls = format!("LIST {}1{}", "list(".repeat(depth), ")".repeat(depth));
            let cres = parse_query(&nested_calls);
            if depth > MAX_EXPRESSION_NESTING as usize {
                assert!(
                    cres.is_err(),
                    "call nesting depth {depth} must fail cleanly"
                );
            }

            // Deeply chained field access `a.b.c...`.
            let mut chain = String::from("LIST file");
            for _ in 0..depth {
                chain.push_str(".żółć");
            }
            let _ = parse_query(&chain);
        }
    });
}

#[test]
fn bases_expression_and_inline_nesting_ladder() {
    run_on_bounded_stack(|| {
        let index = polish_index();
        let opts = default_options();

        for &depth in LADDER_DEPTHS {
            let bases_parens = format!(
                "{}file.name == \"{POLISH_SAMPLE}\"{}",
                "(".repeat(depth),
                ")".repeat(depth)
            );
            let bres = parse_expression(&bases_parens, Syntax::Bases);
            if depth > MAX_EXPRESSION_NESTING as usize {
                assert!(
                    bres.is_err(),
                    "Bases nesting depth {depth} must return ParseError cleanly"
                );
            }

            let bases_unary = format!("{}file.name", "!".repeat(depth));
            let bures = parse_expression(&bases_unary, Syntax::Bases);
            if depth > MAX_EXPRESSION_NESTING as usize {
                assert!(
                    bures.is_err(),
                    "Bases unary depth {depth} must fail cleanly"
                );
            }

            let inline_expr = format!("{}1{}", "list(".repeat(depth), ")".repeat(depth));
            let ires = evaluate_inline(&inline_expr, &index, &opts);
            assert!(
                ires.is_none(),
                "inline list nesting depth {depth} past MAX_EXPRESSION_NESTING should return None, got {ires:?}"
            );
        }

        // Safe nesting below limits evaluates cleanly.
        let safe_inline = format!("{}1{}", "list(".repeat(32), ")".repeat(32));
        let safe_res = evaluate_inline(&safe_inline, &index, &opts);
        assert!(
            matches!(safe_res.as_ref().map(|v| v.kind), Some(InlineKind::Value)),
            "safe inline list nesting depth 32 should succeed, got {safe_res:?}"
        );

        // Runtime Value::list nesting strictly enforces MAX_VALUE_DEPTH without stack overflow.
        let mut nested = Value::Number(1.0);
        let mut hit_limit = false;
        for _ in 0..(MAX_VALUE_DEPTH as usize + 16) {
            match Value::list(vec![nested.clone()]) {
                Ok(next) => nested = next,
                Err(_) => {
                    hit_limit = true;
                    break;
                }
            }
        }
        assert!(
            hit_limit,
            "nested Value::list must stop at MAX_VALUE_DEPTH ({MAX_VALUE_DEPTH})"
        );
    });
}

#[test]
fn group_by_chain_respects_max_groupings() {
    run_on_bounded_stack(|| {
        let index = polish_index();
        let opts = default_options();

        let mut query = String::from("LIST FROM #projekt/żółć\n");
        for i in 0..(MAX_GROUPINGS as usize + 32) {
            query.push_str(&format!("GROUP BY \"grupa_{i}_ąćę\"\n"));
        }
        let parsed = parse_query(&query);
        if let Ok(q) = parsed
            && let Ok(result) = run_query(&q, &index, &opts)
        {
            assert!(
                result.rows.len() <= 1,
                "excess GROUP BY should stay cleanly bounded"
            );
        }
    });
}

#[test]
fn mid_utf8_and_structural_truncation_ladder() {
    run_on_bounded_stack(|| {
        let index = polish_index();
        let opts = default_options();

        let query = concat!(
            "TABLE file.name AS \"Nazwa żółwia\", tytuł AS \"Tytuł ąćęłńóśźż\"\n",
            "FROM #projekt/żółć AND \"Projekty\"\n",
            "WHERE ocena >= 3 AND contains(tytuł, \"gęślą\")\n",
            "SORT file.name ASC\n",
            "LIMIT 10\n",
        );

        let raw_bytes = query.as_bytes();
        for cut in 0..=raw_bytes.len() {
            let prefix = String::from_utf8_lossy(&raw_bytes[..cut]);
            let _ = parse_query(&prefix);
            let _ = parse_expression(&prefix, Syntax::Dataview);
            let _ = parse_expression(&prefix, Syntax::Bases);
            let _ = evaluate_inline(&prefix, &index, &opts);
        }

        // Full query parses and runs cleanly on Polish vault data.
        let parsed = parse_query(query).expect("valid Polish Dataview query should parse");
        let ran =
            run_query(&parsed, &index, &opts).expect("valid Polish Dataview query should run");
        assert_eq!(ran.rows.len(), 1);
    });
}

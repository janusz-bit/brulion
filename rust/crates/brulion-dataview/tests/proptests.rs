//! Property tests: the parsers and the evaluator take anything a synced note may hold — never a
//! panic, every run ends (with rows or a message).

use brulion_dataview::*;
use brulion_index::{VaultConfig, VaultIndex};
use proptest::prelude::*;

const ALPHABET: &[&str] = &[
    "LIST",
    "TABLE",
    "TASK",
    "CALENDAR",
    "FROM",
    "WHERE",
    "SORT",
    "GROUP BY",
    "FLATTEN",
    "LIMIT",
    "AS",
    "WITHOUT ID",
    "#projekt",
    "\"Projekty\"",
    "[[Dom]]",
    "![[x]]",
    "(",
    ")",
    "[",
    "]",
    "{",
    "}",
    ",",
    ".",
    "=>",
    "+",
    "-",
    "*",
    "/",
    "%",
    "=",
    "!=",
    "<",
    ">=",
    "&&",
    "||",
    "!",
    "and",
    "or",
    "date(today)",
    "dur(3 days)",
    "date(2026-10-15)",
    "file.name",
    "this",
    "row",
    "x",
    "żółw",
    "ąę",
    "🦕",
    "1",
    "2.5",
    "\"tekst\"",
    "'a'",
    "`b`",
    "null",
    "true",
    "map",
    "filter",
    "reduce",
    "sort",
    "length",
    "split",
    "padleft",
    "(x) => x",
    "\n",
    " ",
    "//",
    ":",
    "?",
    "\\",
    "\"",
    "value",
    "note",
    "formula",
    "file.hasTag",
    "now()",
    "\"1M\"",
    "==",
    "===",
];

fn text() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(ALPHABET), 0..24).prop_map(|parts| parts.join(" "))
}

fn index() -> VaultIndex {
    let mut index = VaultIndex::new(VaultConfig::default());
    index.update("Projekty/Dom.md", "---\nstatus: w toku\nbudżet: 12000\ntags: [projekt]\n---\n# Dom\n- [ ] Kupić 📅 2026-10-10\nkoszt:: 5");
    index.update(
        "Ludzie/Jan.md",
        "rola:: [[Dom]], [[Ogród]]\n- [x] zrobione #praca",
    );
    index
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, .. ProptestConfig::default() })]

    #[test]
    fn queries_never_panic(source in text(), raw in "\\PC{0,40}") {
        let index = index();
        let options = Options { max_steps: 200_000, current_path: "Projekty/Dom.md".to_owned(), ..Options::default() };
        for s in [source.as_str(), raw.as_str()] {
            if let Ok(q) = parse_query(s) {
                let _ = run_query(&q, &index, &options);
            }
            let _ = is_calendar_query(s);
            let _ = evaluate_inline(s, &index, &options);
        }
    }

    #[test]
    fn expressions_never_panic(source in text(), raw in "\\PC{0,40}") {
        let index = index();
        let options = Options { max_steps: 200_000, ..Options::default() };
        for syntax in [Syntax::Dataview, Syntax::Bases] {
            for s in [source.as_str(), raw.as_str()] {
                if let Ok(e) = parse_expression(s, syntax) {
                    let mut ev = Evaluator::new(&index, options.clone());
                    let row = ev.file("Projekty/Dom.md");
                    if let Ok(v) = ev.evaluate(&e, &row, &Vec::new()) {
                        let _ = ev.to_markdown(&v);
                        let _ = ev.to_plain_text(&v);
                    }
                }
            }
        }
    }

    #[test]
    fn value_readers_never_panic(raw in "\\PC{0,60}") {
        let _ = parse_duration(&raw);
        let _ = parse_date(&raw);
        let _ = brulion_dataview::bases::bases_duration(&raw);
        let _ = brulion_dataview::bases::parse_bases_date(&raw);
        let _ = canonical_key(&raw);
    }
}

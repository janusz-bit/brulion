//! Property tests: what the C++ holds as invariants — a `.base` write-back reads back as asked and
//! leaves every other view as it was, a query option set is the one the query's text then holds,
//! a refused or unchanged edit leaves the note byte for byte — and that any text a synced note may
//! hold (bases, queries, edits, summaries) never panics.

mod common;

use brulion_dataview::English;
use brulion_index::query::{parse_query, query_key_tokens};
use brulion_index::{VaultConfig, VaultIndex};
use brulion_markdown::Value;
use brulion_views::*;
use common::*;
use proptest::prelude::*;

const BASE_PARTS: &[&str] = &[
    "views:\n",
    "  - type: table\n",
    "  - type: cards   # karty\n",
    "- type: list\n",
    "    name: Żółwie\n",
    "    order: [file.name, status]\n",
    "    order:\n      - file.name\n      - \"Data zakupu\"\n",
    "    sort:\n      - property: cena\n        direction: DESC\n",
    "    limit: 3\n",
    "    groupBy:\n      property: status\n",
    "\n",
    "    # komentarz\n",
    "filters: 'status != \"zrobione\"'\n",
    "formulas:\n  brutto: \"cena * 1.23\"\n",
    "  - {type: table}\n",
    "views: [a]\n",
    "\r\n",
    "    image: okladka\n",
    "  ",
    "ąę",
    "\t",
];

const IDS: &[&str] = &[
    "file.name",
    "cena",
    "Data zakupu",
    "note.właściciel",
    "formula.brutto",
    "true",
    "123",
    "a\"b",
    "🦕",
    "x: y",
    "#tag",
    "",
];

fn base_text() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(BASE_PARTS), 0..14).prop_map(|p| p.concat())
}

fn ids() -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec(prop::sample::select(IDS).prop_map(str::to_owned), 0..5)
}

const QUERY_PARTS: &[&str] = &[
    "type:pages ",
    "type:tasks ",
    "tag:projekt ",
    "sort:-koszt ",
    "sortuj:x ",
    "-sort:y ",
    "\"sort:z\" ",
    "view:table ",
    "kolumny:a,b ",
    "columns:title ",
    "// komentarz sort:q\n",
    "\r\n",
    "\n",
    "żółw ",
    "status::\"w toku\" ",
    "\"",
    "group:status ",
    "limit:3 ",
];

fn query_text() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(QUERY_PARTS), 0..10).prop_map(|p| p.concat())
}

fn value() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<f64>().prop_map(Value::Double),
        any::<bool>().prop_map(Value::Bool),
        ".{0,12}".prop_map(Value::String),
        prop::collection::vec(".{0,6}", 0..4).prop_map(Value::StringList),
        prop::sample::select(
            &[
                "2026-10-14",
                "2026-10-14 09:30",
                "12,5",
                "true",
                "[[Dom]], #tag"
            ][..]
        )
        .prop_map(|s| Value::String(s.to_owned())),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn order_written_back_reads_back(yaml in base_text(), view in 0usize..3, order in ids()) {
        if let Some(out) = set_base_view_order(&yaml, view, &order) {
            let before = parse_base(&yaml, &English).expect("before");
            let after = parse_base(&out, &English).expect("after");
            let wanted: Vec<String> = order.iter().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect();
            prop_assert_eq!(&after.views[view].order, &wanted);
            prop_assert_eq!(before.views.len(), after.views.len());
            for (i, (a, b)) in before.views.iter().zip(&after.views).enumerate() {
                if i != view {
                    prop_assert_eq!(&a.order, &b.order);
                }
                prop_assert_eq!(&a.sort, &b.sort);
                prop_assert_eq!(&a.name, &b.name);
            }
            // Every line ending stays the file's: no lone "\n" in a CRLF file that had none.
            if yaml.contains("\r\n") && !yaml.replace("\r\n", "").contains('\n') {
                prop_assert!(!out.replace("\r\n", "").contains('\n'));
            }
        }
    }

    #[test]
    fn sort_written_back_reads_back(yaml in base_text(), view in 0usize..3, props in ids(), desc in any::<bool>()) {
        let sort: Vec<BaseSort> = props
            .iter()
            .filter(|p| !p.trim().is_empty() && p.trim() == p.as_str())
            .map(|p| BaseSort { property: p.clone(), descending: desc })
            .collect();
        if let Some(out) = set_base_view_sort(&yaml, view, &sort) {
            let after = parse_base(&out, &English).expect("after");
            prop_assert_eq!(&after.views[view].sort, &sort);
        }
    }

    #[test]
    fn bases_never_panic(yaml in base_text(), view in 0usize..4) {
        let mut index = VaultIndex::new(VaultConfig::default());
        index.update("Książki/Lalka.md", "---\ncena: 39.9\nstatus: czytam\n---\nPowieść.");
        index.update("Książki/okładka.png", "");
        if let Ok(base) = parse_base(&yaml, &English) {
            let o = ViewOptions { today: TODAY, ..ViewOptions::default() };
            let _ = run_base(&base, view, &index, &o);
        }
    }

    #[test]
    fn query_option_is_set(source in query_text(), value in "[a-z,:-]{0,8}") {
        let out = set_query_option(&source, "sort", &value);
        if parse_query(&source).is_ok() && !value.is_empty() && !value.contains(':') {
            let sorts: Vec<String> = query_key_tokens(&out)
                .iter()
                .filter(|t| t.key == "sort" && !t.negated)
                .map(|t| out[t.value_from..t.to].to_owned())
                .collect();
            prop_assert_eq!(sorts.len(), 1, "{:?}", out);
        }
        if value.is_empty() {
            prop_assert!(query_key_tokens(&out).iter().all(|t| t.key != "sort" || t.negated));
        }
    }

    #[test]
    fn edits_keep_the_note_when_nothing_changes(
        content in "(---\nstatus: w toku\n---\n)?(- \\[ \\] Zadanie ąę 📅 2026-10-15\n  etap:: x\n|Treść\r\n|status:: a\n){0,4}",
        field in 0..4usize,
        key in prop::sample::select(&["status", "etap", "koszt", "właściciel", "due", "tags", ""][..]),
        value in value(),
        type_name in prop::sample::select(&["", "text", "number", "checkbox", "date", "list", "tags"][..]),
        block_row in any::<bool>(),
        line in 0usize..6,
    ) {
        let edit = RowEdit {
            field: [EditField::Property, EditField::Status, EditField::Priority, EditField::TaskDate][field],
            key: key.to_owned(),
            value,
            type_name: type_name.to_owned(),
            block_row,
            line,
            own_end_line: line + 1,
        };
        let r = apply_row_edit(&content, &edit, TODAY, &English);
        if !r.changed {
            prop_assert_eq!(&r.content, &content);
        }
        if !r.error.is_empty() {
            prop_assert!(!r.changed);
        }
    }

    #[test]
    fn summaries_never_panic(values in prop::collection::vec(value(), 0..8), f in prop::sample::select(
        &["sum", "average", "median", "min", "max", "range", "stddev", "count", "empty", "filled", "unique",
          "checked", "unchecked", "earliest", "latest", "x"][..])) {
        let s = summarize(f, &values, &English, &jiff::tz::TimeZone::UTC);
        if f == "count" {
            prop_assert_eq!(s, values.len().to_string());
        }
    }
}

proptest! {
    #[test]
    fn coordinates_never_panic_on_any_text(raw in any::<String>()) {
        let _ = parse_coordinates_str(&raw);
        let _ = parse_coordinates_str(&format!("geo:{raw}"));
        let _ = parse_coordinates_str(&format!("[{raw}]"));
        let _ = parse_coordinates_yaml_value(&Value::String(raw));
    }

    #[test]
    fn coordinates_never_panic_on_polish_mixed_text(
        raw in "[gGeEoO:ąćęłńóśźż😀\\[\\]()0-9.,; NSEW°+-]{0,12}"
    ) {
        let _ = parse_coordinates_str(&raw);
    }
}

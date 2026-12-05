//! Property tests: any block text is read or refused with an error on one of its lines; any page
//! draws or refuses without a panic, every coordinate finite, the width clamped, the description
//! within its bound.

use brulion_calc::CalcLocale;
use brulion_chart::*;
use proptest::prelude::*;

fn cell() -> impl Strategy<Value = String> {
    prop_oneof![
        "[0-9]{1,4}",
        "-?[0-9]{1,3},[0-9]{1,2}",
        Just("nan".to_owned()),
        Just("=1/0".to_owned()),
        Just("=sum(above)".to_owned()),
        "\\PC{0,12}".prop_map(|s| s.replace(['|', '\n', '\r'], " ")),
    ]
}

fn page() -> impl Strategy<Value = String> {
    (
        1usize..5,
        proptest::collection::vec(proptest::collection::vec(cell(), 1..5), 0..12),
    )
        .prop_map(|(cols, rows)| {
            let mut t = format!(
                "| {} |\n|{}|\n",
                (0..cols)
                    .map(|c| format!("k{c}"))
                    .collect::<Vec<_>>()
                    .join(" | "),
                "---|".repeat(cols)
            );
            for row in rows {
                t += &format!("| {} |\n", row.join(" | "));
            }
            t + "\n"
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn any_block_is_read_or_refused(source in "\\PC{0,200}") {
        let r = parse_spec(&source);
        if let Some(e) = r.error {
            let lines = source.split('\n').count();
            prop_assert!(e.line <= lines);
            prop_assert!(!e.message(&english).is_empty());
        }
    }

    #[test]
    fn any_page_draws_or_refuses(
        table in page(),
        chart in prop_oneof![
            Just(String::new()), Just("type: pie".to_owned()), Just("type: line".to_owned()),
            Just("y: k1, k2\nx: k0".to_owned()), Just("title: Żółw 🦕".to_owned())
        ],
        width in prop_oneof![Just(1.0), 100.0f64..5000.0, Just(f64::INFINITY), Just(f64::NAN)],
        bound in 0usize..300,
    ) {
        let content = format!("{table}```chart\n{chart}\n```\n");
        let page = page_sources(&content, table.matches('\n').count(), CalcLocale::Polish);
        let options = LayoutOptions { width, ..LayoutOptions::default() };
        let r = render(&chart, &page, &options);
        if r.ok() {
            prop_assert!(r.scene.size.width >= limits::MIN_WIDTH && r.scene.size.width <= limits::MAX_WIDTH);
            prop_assert!(r.scene.size.height.is_finite());
            for it in &r.scene.items {
                for op in &it.path {
                    prop_assert!(op.p.x.is_finite() && op.p.y.is_finite());
                }
            }
            for s in &r.data.series {
                prop_assert_eq!(s.values.len(), r.data.labels.len());
            }
            let text = describe_chart(&r.spec, &r.data, CalcLocale::Polish, bound, &english);
            prop_assert!(brulion_util::strings::utf16_len(&text) <= bound.max(1) + 1);
        } else {
            prop_assert!(r.scene.items.is_empty());
        }
    }
}

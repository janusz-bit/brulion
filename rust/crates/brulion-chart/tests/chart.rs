//! `tst_chart.cpp` ported function by function, every row: the ```chart syntax, the data from
//! tables, calc blocks and queries, hostile input and the layout's bounds; the scene as SVG is
//! well-formed and holds nothing active.

use brulion_calc::CalcLocale;
use brulion_chart::*;
use brulion_diagram::{ItemKind, dark_palette, light_palette, series_role, svg};

type Code = ErrorCode;

fn msg(e: &Option<Error>) -> String {
    e.as_ref().map_or(String::new(), |e| e.message(&english))
}

/// The element names of `svg`, or `None` when it is not well-formed XML.
fn elements(svg: &str) -> Option<Vec<String>> {
    let mut reader = quick_xml::Reader::from_str(svg);
    let mut out = Vec::new();
    loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Start(e)) | Ok(quick_xml::events::Event::Empty(e)) => {
                out.push(String::from_utf8_lossy(e.name().as_ref()).into_owned());
            }
            Ok(quick_xml::events::Event::Eof) => return Some(out),
            Err(_) => return None,
            _ => {}
        }
    }
}

/// A page: `before`, then the chart block `chart` (its first line is the fence), then `after`.
fn render_on(before: &str, chart: &str, after: &str) -> ChartResult {
    let page = format!("{before}```chart\n{chart}\n```\n{after}");
    let line = before.matches('\n').count();
    render(
        chart,
        &page_sources(&page, line, CalcLocale::Polish),
        &LayoutOptions::default(),
    )
}

const BUDGET: &str = concat!(
    "# Budżet\n\n| Miesiąc | Przychód | Koszt | Uwagi |\n|---|--:|--:|---|\n",
    "| Styczeń | 1 200 zł | 900 | zimno |\n| Luty | 1 500 zł | =B2-300 | |\n",
    "| Marzec | 900 zł | 950 | **źle** |\n| Razem | =sum(above) | =sum(above) | |\n\n"
);

fn values(r: &ChartResult, series: usize) -> Vec<f64> {
    r.data
        .series
        .get(series)
        .map_or(Vec::new(), |s| s.values.clone())
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn spec() {
    #[allow(clippy::type_complexity)]
    let rows: [(&str, &str, Type, SourceKind, usize, &str, &[&str], &str); 9] = [
        (
            "empty: defaults",
            "",
            Type::Bar,
            SourceKind::Table,
            0,
            "",
            &[],
            "",
        ),
        (
            "english",
            "type: line\ntable: 2\nx: Month\ny: Income, Cost\ntitle: Budget 2026",
            Type::Line,
            SourceKind::Table,
            2,
            "Month",
            &["Income", "Cost"],
            "Budget 2026",
        ),
        (
            "polish",
            "Typ: Kołowy\nTabela: powyżej\nEtykiety: Miesiąc\nWartości: Przychód\nTytuł: Żółć",
            Type::Pie,
            SourceKind::Table,
            0,
            "Miesiąc",
            &["Przychód"],
            "Żółć",
        ),
        (
            "no diacritics",
            "typ: slupkowy\nwartosci: Koszt",
            Type::Bar,
            SourceKind::Table,
            0,
            "",
            &["Koszt"],
            "",
        ),
        (
            "comments and blanks",
            "// mój wykres\n\n# też komentarz\ntype: line   // linie\n  y: A ; \"B, C\" ; [D]\n",
            Type::Line,
            SourceKind::Table,
            0,
            "",
            &["A", "B, C", "D"],
            "",
        ),
        (
            "calc",
            "type: pie\ncalc: above",
            Type::Pie,
            SourceKind::Calc,
            0,
            "",
            &[],
            "",
        ),
        (
            "calc numbered",
            "obliczenia: 3",
            Type::Bar,
            SourceKind::Calc,
            3,
            "",
            &[],
            "",
        ),
        (
            "query",
            "query: type:tasks group:status // zadania",
            Type::Bar,
            SourceKind::Query,
            0,
            "",
            &[],
            "",
        ),
        (
            "title with a url",
            "title: http://example.com",
            Type::Bar,
            SourceKind::Table,
            0,
            "",
            &[],
            "http://example.com",
        ),
    ];
    for (name, source, t, kind, index, x, y, title) in rows {
        let r = parse_spec(source);
        assert!(r.error.is_none(), "{name}: {}", msg(&r.error));
        assert_eq!(r.spec.chart_type, t, "{name}");
        assert_eq!(r.spec.source, kind, "{name}");
        assert_eq!(r.spec.source_index, index, "{name}");
        assert_eq!(r.spec.x, x, "{name}");
        assert_eq!(r.spec.y, strings(y), "{name}");
        assert_eq!(r.spec.title, title, "{name}");
        if kind == SourceKind::Query {
            assert_eq!(r.spec.query, "type:tasks group:status");
        }
    }
}

#[test]
fn spec_errors() {
    let long = "a".repeat(limits::MAX_SPEC_LENGTH + 1);
    let rows: [(&str, &str, Code, usize); 10] = [
        ("no colon", "type: bar\nhello", Code::Syntax, 2),
        ("unknown key", "\ncolour: red", Code::UnknownKey, 2),
        ("unknown type", "type: radar", Code::InvalidType, 1),
        ("bad table", "table: ostatnia", Code::InvalidSource, 1),
        ("table zero", "table: 0", Code::InvalidSource, 1),
        ("negative", "calc: -1", Code::InvalidSource, 1),
        ("two sources", "table: 1\ncalc: 1", Code::SeveralSources, 2),
        ("empty query", "query:   ", Code::EmptyQuery, 1),
        ("colon first", ": bar", Code::Syntax, 1),
        ("too long", &long, Code::TooLarge, 0),
    ];
    for (name, source, code, line) in rows {
        let r = parse_spec(source);
        let e = r
            .error
            .clone()
            .unwrap_or_else(|| panic!("{name}: no error"));
        assert_eq!(e.code, code, "{name}");
        assert_eq!(e.line, line, "{name}");
        let m = e.message(&english);
        assert!(!m.is_empty(), "{name}");
        if line > 0 {
            assert!(m.contains(&line.to_string()), "{name}: {m}");
        }
    }
}

#[test]
fn from_table() {
    // Defaults: the labels from the first column, every column of numbers, the summary row out.
    let r = render_on(BUDGET, "", "");
    assert!(r.ok(), "{}", msg(&r.error));
    assert_eq!(r.data.labels, strings(&["Styczeń", "Luty", "Marzec"]));
    assert_eq!(r.data.labels_name, "Miesiąc");
    assert_eq!(r.data.series.len(), 2);
    assert_eq!(r.data.series[0].name, "Przychód");
    assert_eq!(values(&r, 0), [1200.0, 1500.0, 900.0]);
    assert_eq!(values(&r, 1), [900.0, 1200.0, 950.0]); // a formula's result
    assert!(r.scene.size.width > 0.0 && r.scene.size.height > 0.0);
    assert!(!r.scene.items.is_empty());
}

#[test]
fn labels_as_they_show() {
    // Labels and series names read as the table shows them, as "Copy as plain text" does:
    // emphasis inside the text, links (their labels), code spans and line breaks; tags stay.
    let table = concat!(
        "| **Pozycja** | Cena *netto* | `Ilość` |\n|---|--:|--:|\n",
        "| **Płytki** z Castorama | 120 | 3 |\n",
        "| Klej *elastyczny* | 45 | 2 |\n",
        "| [[Fuga szara]] #zakupy | 30 | 1 |\n",
        "| `Silikon` i [taśma](https://example.com/tasma) | 20 | 4 |\n",
        "| Listwy<br>__przypodłogowe__ | 18 | 40 |\n\n"
    );
    let r = render_on(table, "", "");
    assert!(r.ok(), "{}", msg(&r.error));
    assert_eq!(
        r.data.labels,
        strings(&[
            "Płytki z Castorama",
            "Klej elastyczny",
            "Fuga szara #zakupy",
            "Silikon i taśma",
            "Listwy przypodłogowe"
        ])
    );
    assert_eq!(r.data.labels_name, "Pozycja");
    assert_eq!(r.data.series.len(), 2);
    assert_eq!(r.data.series[0].name, "Cena netto");
    assert_eq!(r.data.series[1].name, "Ilość");
    assert_eq!(values(&r, 0), [120.0, 45.0, 30.0, 20.0, 18.0]);
    let text = describe_chart(&r.spec, &r.data, CalcLocale::Polish, 2000, &english);
    assert!(
        text.contains("Płytki z Castorama: Cena netto 120")
            && !text.contains('*')
            && !text.contains('`')
            && !text.contains("https"),
        "{text}"
    );
    // A formula's label is its result.
    let f = render_on(
        "| Tydzień | Wynik |\n|---|--:|\n| =40+5 | 5 |\n| **46** | 7 |\n\n",
        "x: Tydzień",
        "",
    );
    assert!(f.ok(), "{}", msg(&f.error));
    assert_eq!(f.data.labels, strings(&["45", "46"]));
}

#[test]
fn columns() {
    #[allow(clippy::type_complexity)]
    let rows: [(&str, &str, &[&str], &[f64], usize); 4] = [
        (
            "by name, any case",
            "x: miesiąc\ny: KOSZT",
            &["Styczeń", "Luty", "Marzec"],
            &[900.0, 1200.0, 950.0],
            1,
        ),
        (
            "without diacritics",
            "x: miesiac\ny: przychod",
            &["Styczeń", "Luty", "Marzec"],
            &[1200.0, 1500.0, 900.0],
            1,
        ),
        (
            "by letter",
            "x: D\ny: C, B",
            &["zimno", "", "źle"],
            &[900.0, 1200.0, 950.0],
            2,
        ),
        (
            "the same twice",
            "y: Koszt, koszt",
            &["Styczeń", "Luty", "Marzec"],
            &[900.0, 1200.0, 950.0],
            1,
        ),
    ];
    for (name, chart, labels, first, series) in rows {
        let r = render_on(BUDGET, chart, "");
        assert!(r.ok(), "{name}: {}", msg(&r.error));
        assert_eq!(r.data.labels, strings(labels), "{name}");
        assert_eq!(values(&r, 0), first, "{name}");
        assert_eq!(r.data.series.len(), series, "{name}");
    }
}

#[test]
fn data_errors() {
    let rows: [(&str, &str, &str, Code); 10] = [
        ("no table above", "", "", Code::NoTable),
        ("table below only", "", "table: above", Code::NoTable),
        ("no such table", BUDGET, "table: 2", Code::NoTable),
        ("no calc", BUDGET, "calc: above", Code::NoCalc),
        ("unknown x", BUDGET, "x: Rok", Code::UnknownColumn),
        (
            "unknown y",
            BUDGET,
            "y: Przychód, Zysk",
            Code::UnknownColumn,
        ),
        (
            "no numbers",
            "| a | b |\n|---|---|\n| x | y |\n\n",
            "",
            Code::NoValues,
        ),
        ("text column", BUDGET, "y: Uwagi", Code::NoValues),
        (
            "pie of negatives",
            "| a | b |\n|---|---|\n| x | -1 |\n| y | 0 |\n\n",
            "type: pie",
            Code::NoPositiveValues,
        ),
        (
            "query here",
            "",
            "query: type:tasks",
            Code::QueryUnavailable,
        ),
    ];
    for (name, before, chart, code) in rows {
        let after = if name == "table below only" {
            BUDGET
        } else {
            ""
        };
        let r = render_on(before, chart, after);
        assert!(!r.ok(), "{name}");
        assert_eq!(r.error.as_ref().unwrap().code, code, "{name}");
        assert!(r.scene.items.is_empty(), "{name}");
    }
}

#[test]
fn numbered_table() {
    // `table: 1` is the page's first table, also one below the chart.
    let r = render_on("", "table: 1\ntype: line", BUDGET);
    assert!(r.ok(), "{}", msg(&r.error));
    assert_eq!(r.data.labels.len(), 3);
}

#[test]
fn formulas_see_calc_variables() {
    let before = concat!(
        "```calc\nstawka = 100\n```\n\n| Dzień | Godziny | Kwota |\n|---|---|---|\n",
        "| pn | 2 | =[Godziny]*stawka |\n| wt | 3 | =[Godziny]*stawka |\n\n"
    );
    let r = render_on(before, "y: Kwota", "");
    assert!(r.ok(), "{}", msg(&r.error));
    assert_eq!(values(&r, 0), [200.0, 300.0]);
    // Without the page's scope: the calc blocks above (PageSources by hand, as the export does).
    let page = PageSources {
        chart_line: 100,
        calcs: vec![SourceCalc {
            line: 0,
            source: "stawka = 10".into(),
        }],
        tables: vec![SourceTable {
            line: 4,
            text: "| Dzień | Godziny | Kwota |\n|---|---|---|\n| pn | 2 | =[Godziny]*stawka |"
                .into(),
        }],
        ..PageSources::default()
    };
    let e = render("y: Kwota", &page, &LayoutOptions::default());
    assert!(e.ok());
    assert_eq!(values(&e, 0), [20.0]);
}

#[test]
fn from_calc() {
    let before = concat!(
        "```calc\n# wydatki\nczynsz = 1800\nJedzenie: 1 200\n300 + 50   // inne\n\nsuma\n",
        "błąd = 1/0\ntekst = \"abc\"\n```\n"
    );
    let r = render_on(before, "calc: above\ntype: pie", "");
    assert!(r.ok(), "{}", msg(&r.error));
    assert_eq!(r.data.labels, strings(&["czynsz", "Jedzenie", "300 + 50"]));
    assert_eq!(values(&r, 0), [1800.0, 1200.0, 350.0]);
}

#[test]
fn from_query() {
    let asked = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let seen = asked.clone();
    let mut page = PageSources {
        run_query: Some(Box::new(move |q: &str| {
            *seen.borrow_mut() = q.to_owned();
            QueryCounts {
                groups: vec![
                    ("Do zrobienia".into(), 3.0),
                    ("W toku".into(), 1.0),
                    ("Zrobione".into(), f64::INFINITY),
                ],
                error: String::new(),
            }
        })),
        ..PageSources::default()
    };
    let o = LayoutOptions::default();
    let r = render("query: type:tasks group:status\ntype: pie", &page, &o);
    assert!(r.ok());
    assert_eq!(*asked.borrow(), "type:tasks group:status");
    assert_eq!(r.data.labels.len(), 3);
    assert!(values(&r, 0)[2].is_nan()); // infinity: a gap
    page.run_query = Some(Box::new(|_: &str| QueryCounts {
        groups: Vec::new(),
        error: "Nieznany klucz „x”".into(),
    }));
    let failed = render("query: x:y", &page, &o);
    assert!(!failed.ok());
    assert_eq!(failed.error.as_ref().unwrap().code, Code::QueryFailed);
    assert!(msg(&failed.error).contains("Nieznany klucz"));
    page.run_query = Some(Box::new(|_: &str| QueryCounts::default()));
    assert_eq!(
        render("query: type:tasks", &page, &o).error.unwrap().code,
        Code::NoValues
    );
}

#[test]
fn hostile_values() {
    // NaN, infinities, huge numbers and text are gaps; the chart still draws the rest.
    let before = concat!(
        "| a | b |\n|---|---|\n| x | nan |\n| y | inf |\n| z | 1e300 |\n| w | 5 |\n",
        "| v | =1/0 |\n| u | dużo |\n\n"
    );
    for t in ["bar", "line", "pie"] {
        let r = render_on(before, &format!("y: b\ntype: {t}"), "");
        assert!(r.ok(), "{t}");
        let v = values(&r, 0);
        assert_eq!(v.len(), 6);
        assert_eq!(v.iter().filter(|d| d.is_nan()).count(), 5);
        assert!(r.scene.size.width.is_finite() && r.scene.size.height.is_finite());
        for it in &r.scene.items {
            for op in &it.path {
                assert!(op.p.x.is_finite() && op.p.y.is_finite());
            }
        }
    }
}

#[test]
fn huge_table() {
    let mut big = String::from("| a | b |\n|---|---|\n");
    for i in 0..=limits::MAX_POINTS {
        big += &format!("| r{i} | {i} |\n");
    }
    let started = std::time::Instant::now();
    let r = render_on(&(big + "\n"), "", "");
    assert!(!r.ok());
    assert_eq!(r.error.unwrap().code, Code::TooLarge);
    // At the bound: drawn, in bounded time, labels thinned out.
    let mut at_bound = String::from("| a | b |\n|---|---|\n");
    for i in 0..limits::MAX_POINTS as i32 {
        at_bound += &format!("| Wiersz z długą etykietą {i} | {} |\n", i % 17 - 8);
    }
    for t in ["bar", "line"] {
        let ok = render_on(&format!("{at_bound}\n"), &format!("type: {t}"), "");
        assert!(ok.ok());
        let texts = ok
            .scene
            .items
            .iter()
            .filter(|it| it.kind == ItemKind::Text)
            .count();
        assert!(texts < 100, "{texts}");
    }
    assert!(started.elapsed().as_secs() < 60);
    // Too many series asked for.
    let (mut wide, mut delimiter, mut row) =
        (String::from("|"), String::from("|"), String::from("|"));
    let mut names = Vec::new();
    for c in 0..=limits::MAX_SERIES + 1 {
        wide += &format!(" k{c} |");
        delimiter += "---|";
        row += " 1 |";
        if c > 0 {
            names.push(format!("k{c}"));
        }
    }
    let table = format!("{wide}\n{delimiter}\n{row}\n\n");
    let series = render_on(&table, &format!("y: {}", names.join(", ")), "");
    assert_eq!(series.error.unwrap().code, Code::TooLarge);
    // Without `y`: the first MAX_SERIES columns of numbers.
    let capped = render_on(&table, "", "");
    assert!(capped.ok());
    assert_eq!(capped.data.series.len(), limits::MAX_SERIES);
}

#[test]
fn long_labels() {
    let label = "ż".repeat(5000);
    let before = format!("| a | b |\n|---|---|\n| {label} | 3 |\n| krótka | 4 |\n\n");
    let r = render_on(&before, &format!("title: {}\ny: b", "T".repeat(300)), "");
    assert!(r.ok());
    assert_eq!(r.data.labels[0].chars().count(), limits::MAX_LABEL_LENGTH);
    let narrow = LayoutOptions {
        width: 1.0, // clamped
        ..LayoutOptions::default()
    };
    for t in [Type::Bar, Type::Line, Type::Pie] {
        let spec = Spec {
            chart_type: t,
            ..r.spec.clone()
        };
        let s = layout_chart(&spec, &r.data, &narrow);
        assert_eq!(s.size.width, limits::MIN_WIDTH);
        for it in &s.items {
            if it.kind == ItemKind::Text {
                let n = it.lines.first().map_or(0, |l| l.chars().count());
                assert!(n < 200, "{n}");
            }
        }
    }
    let mut huge = LayoutOptions {
        width: f64::INFINITY,
        ..LayoutOptions::default()
    };
    assert_eq!(layout_chart(&r.spec, &r.data, &huge).size.width, 640.0);
    huge.width = 1e9;
    assert_eq!(
        layout_chart(&r.spec, &r.data, &huge).size.width,
        limits::MAX_WIDTH
    );
}

fn svg_of(scene: &brulion_diagram::Scene) -> String {
    let dark = dark_palette();
    svg::to_svg(
        scene,
        &light_palette(),
        Some(&dark),
        &svg::SvgOptions::default(),
    )
}

#[test]
fn layouts() {
    for t in ["bar", "line", "pie"] {
        let chart = format!("title: Budżet & <koszty>\ntype: {t}");
        let r = render_on(BUDGET, &chart, "");
        assert!(r.ok());
        assert_eq!(r.scene.title, "Budżet & <koszty>");
        // Every item inside the scene.
        for it in &r.scene.items {
            for op in &it.path {
                assert!(
                    op.p.x >= -1.0
                        && op.p.y >= -1.0
                        && op.p.x <= r.scene.size.width + 1.0
                        && op.p.y <= r.scene.size.height + 1.0,
                    "{t}"
                );
            }
        }
        let svg = svg_of(&r.scene);
        let names = elements(&svg).expect("well-formed");
        assert!(!svg.contains("<koszty>"));
        for e in &names {
            assert!(
                ["svg", "title", "style", "path", "rect", "text"].contains(&e.as_str()),
                "{e}"
            );
        }
        // Deterministic.
        assert_eq!(svg_of(&render_on(BUDGET, &chart, "").scene), svg);
    }
    // Two series: a legend with both names.
    let two = render_on(BUDGET, "", "");
    let texts: Vec<&String> = two.scene.items.iter().flat_map(|it| &it.lines).collect();
    assert!(texts.iter().any(|t| *t == "Przychód") && texts.iter().any(|t| *t == "Koszt"));
    assert!(texts.iter().any(|t| *t == "Styczeń"));
}

#[test]
fn palettes() {
    // The roles a chart paints in have colours in both themes.
    for p in [light_palette(), dark_palette()] {
        for s in 0..14 {
            assert!(!p[series_role(s)].is_empty());
        }
        assert!(!p[brulion_diagram::Role::Grid].is_empty());
    }
    assert_ne!(
        light_palette()[series_role(0)],
        dark_palette()[series_role(0)]
    );
}

#[test]
fn describe() {
    let r = render_on(BUDGET, "title: Budżet", "");
    let text = describe_chart(&r.spec, &r.data, CalcLocale::Polish, 2000, &english);
    assert!(
        text.starts_with("Bar chart “Budżet”: Styczeń: Przychód 1"),
        "{text}"
    );
    assert!(text.contains("Marzec"));
    let pie = render_on(BUDGET, "type: pie\ny: Koszt", "");
    let pie_text = describe_chart(&pie.spec, &pie.data, CalcLocale::Polish, 2000, &english);
    assert!(
        pie_text.contains("Luty: 1") && pie_text.contains("%)"),
        "{pie_text}"
    );
    // Bounded.
    let mut big = String::from("| a | b |\n|---|---|\n");
    for i in 0..300 {
        big += &format!("| etykieta {i} | {i} |\n");
    }
    let many = render_on(&(big + "\n"), "", "");
    assert!(many.ok());
    assert!(
        describe_chart(&many.spec, &many.data, CalcLocale::Polish, 500, &english)
            .chars()
            .count()
            <= 500
    );
}

#[test]
fn translated_messages() {
    // (Rust only) the messages go through the translator, markers filled after it.
    let tr = |s: &'static str| match s {
        "Line %1: %2" => "Wiersz %1: %2".to_owned(),
        "unknown key “%1” (type, table, calc, query, x, y, title)." => {
            "nieznany klucz „%1”.".to_owned()
        }
        "there are no numbers to draw." => "nie ma liczb.".to_owned(),
        other => other.to_owned(),
    };
    let e = parse_spec("\nkolor: czerwony").error.unwrap();
    assert_eq!(e.message(&tr), "Wiersz 2: nieznany klucz „kolor”.");
    let none = Error {
        code: Code::NoValues,
        line: 0,
        detail: String::new(),
    };
    assert_eq!(none.message(&tr), "Nie ma liczb.");
}

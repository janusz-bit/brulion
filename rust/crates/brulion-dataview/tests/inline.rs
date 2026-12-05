//! tst_dataview_inline.cpp ported: the code of `` `= this.file.name` `` evaluated for the page it
//! is on, over a small Polish notebook. "Now" is Wednesday 2026-10-14, 10:00 local time.

use brulion_dataview::*;
use brulion_index::{VaultConfig, VaultIndex};
use jiff::civil::datetime;

fn lines(l: &[&str]) -> String {
    l.join("\n")
}

fn build() -> VaultIndex {
    let mut index = VaultIndex::new(VaultConfig::default());
    index.update(
        "Projekty/Łąka zielona.md",
        &lines(&[
            "---",
            "właściciel: \"[[Żaneta Kowalska]]\"",
            "budżet: 1500",
            "termin: 2026-10-20",
            "Data oddania: 2026-11-02",
            "tags: [projekt]",
            "---",
            "postęp:: 40",
            "",
            "Nazwa: `= this.file.name`, termin `= this.termin`.",
            "- [ ] Skosić trawę 📅 2026-10-15",
            "- [x] Kupić nasiona",
        ]),
    );
    index.update(
        "Ludzie/Żaneta Kowalska.md",
        &lines(&["miasto:: Kraków", "telefon:: 600 100 200"]),
    );
    index.update(
        "Strona.md",
        &lines(&["pole:: wartość ąę", "Zobacz [[Łąka zielona]]."]),
    );
    index.update("journals/2026-10-14.md", "- Spotkanie w [[Łąka zielona]]");
    index
}

fn options(current: &str) -> Options {
    Options {
        current_path: current.to_owned(),
        now: datetime(2026, 10, 14, 10, 0, 0, 0),
        ..Options::default()
    }
}

fn shown(v: &Option<InlineValue>) -> String {
    match v {
        None => "none".to_owned(),
        Some(v) => match v.kind {
            InlineKind::Value => format!("value: {}", v.text),
            InlineKind::Null => "null".to_owned(),
            InlineKind::Error => "error".to_owned(),
        },
    }
}

#[test]
fn values() {
    let index = build();
    let page = "Projekty/Łąka zielona.md";
    for (current, expression, expected) in [
        (page, "this.file.name", "value: Łąka zielona"),
        (page, "file.name", "value: Łąka zielona"),
        (page, "this.file.folder", "value: Projekty"),
        (page, "this.budżet * 2", "value: 3000"),
        (page, "budżet + postęp", "value: 1540"),
        (page, "date(today) + dur(1 week)", "value: 2026-10-21"),
        (
            page,
            "date(\"2026-10-15 23:30\")",
            "value: 2026-10-15 23:30",
        ),
        (page, "(this.termin - date(today)).days", "value: 6"),
        (page, "this[\"data oddania\"]", "value: 2026-11-02"),
        (page, "[[Strona]].pole", "value: wartość ąę"),
        (page, "[[Żaneta Kowalska]].miasto", "value: Kraków"),
        (page, "this.właściciel.miasto", "value: Kraków"),
        (page, "this.file.link", "value: Łąka zielona"),
        (page, "length(this.file.inlinks)", "value: 2"),
        (
            page,
            "length(filter(this.file.tasks, (t) => !t.completed))",
            "value: 1",
        ),
        (page, "upper(\"zażółć\")", "value: ZAŻÓŁĆ"),
        (page, "this.brak", "null"),
        (page, "null", "null"),
        ("Nie ma.md", "this.file.name", "value: Nie ma"),
        ("Nie ma.md", "this.budżet", "null"),
        ("Nie ma.md", "1 + 1", "value: 2"),
        (page, "this.file.name +", "none"),
        (page, "żółw(1)", "none"),
        (page, "regextest(\"a\", \"b\")", "none"),
        (page, "20% of 150", "none"),
        (page, "5 km to mi", "none"),
        (page, "[[Strona", "none"),
        (page, "", "none"),
    ] {
        assert_eq!(
            shown(&evaluate_inline(expression, &index, &options(current))),
            expected,
            "{expression}"
        );
    }
}

#[test]
fn markdown_of_a_link() {
    let index = build();
    let v = evaluate_inline("[[Żaneta Kowalska]]", &index, &options("Strona.md")).expect("a value");
    assert_eq!(v.kind, InlineKind::Value);
    assert_eq!(v.markdown, "[[Żaneta Kowalska]]");
    assert_eq!(v.text, "Żaneta Kowalska");
    let list =
        evaluate_inline("this.file.outlinks", &index, &options("Strona.md")).expect("a value");
    assert_eq!(list.markdown, "[[Łąka zielona]]");
}

#[test]
fn too_costly() {
    let index = build();
    let o = Options {
        max_steps: 5,
        ..options("Strona.md")
    };
    let v = evaluate_inline("1 + 2 + 3 + 4 + 5 + 6 + 7 + 8", &index, &o).expect("a value");
    assert_eq!(v.kind, InlineKind::Error);
    assert!(v.text.contains("too long"), "{}", v.text);
}

#[test]
fn bounded_budget() {
    let index = build();
    let started = std::time::Instant::now();
    let v = evaluate_inline(
        "length(map(split(padleft(\"\", 10000, \"a\"), \"\"), (x) => map(split(padleft(\"\", 10000, \"ż\"), \"\"), (y) => y)))",
        &index,
        &options("Strona.md"),
    )
    .expect("a value");
    assert_eq!(v.kind, InlineKind::Error);
    assert!(started.elapsed().as_secs() < 20);
}

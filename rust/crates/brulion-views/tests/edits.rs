//! tst_views_edits.cpp ported: edits of database views — table cells writing page properties
//! (YAML and Logseq lines) and block properties, task fields, board moves — byte for byte
//! everywhere else.

mod common;

use brulion_dataview::English;
use brulion_index::query::query_property_key;
use brulion_index::{VaultConfig, VaultIndex};
use brulion_markdown::Value;
use brulion_markdown::pageprops::read_page_properties;
use brulion_views::*;
use common::*;

fn page_edit(key: &str, value: Value, type_name: &str) -> RowEdit {
    RowEdit {
        field: EditField::Property,
        key: key.to_owned(),
        value,
        type_name: type_name.to_owned(),
        ..RowEdit::default()
    }
}

fn block_edit(key: &str, value: Value, line: usize, own_end: usize, type_name: &str) -> RowEdit {
    RowEdit {
        block_row: true,
        line,
        own_end_line: own_end,
        ..page_edit(key, value, type_name)
    }
}

fn apply(content: &str, e: &RowEdit) -> EditOutcome {
    apply_row_edit(content, e, TODAY, &English)
}

fn yaml() -> String {
    lines(&[
        "---",
        "status: w toku  # stan",
        "koszt: 1200",
        "Budżet: 5000",
        "termin: 2026-10-20",
        "pilne: true",
        "etykiety:",
        "  - remont",
        "  - \"łazienka\"",
        "---",
        "# Dom",
        "",
        "Treść **bez zmian**.",
        "",
    ])
}

fn str_(v: &str) -> Value {
    Value::String(v.to_owned())
}

#[test]
fn yaml_properties() {
    let rows: Vec<(&str, &str, Value, &str, &str)> = vec![
        (
            "text keeps its comment",
            "status",
            str_("zrobione"),
            "text",
            "status: zrobione  # stan",
        ),
        (
            "number from a number",
            "koszt",
            Value::Double(1250.5),
            "number",
            "koszt: 1250.5",
        ),
        (
            "number typed with a comma",
            "koszt",
            str_("1 300,5"),
            "number",
            "koszt: 1300.5",
        ),
        (
            "Polish key",
            "Budżet",
            Value::Double(6000.0),
            "number",
            "Budżet: 6000",
        ),
        (
            "key folded",
            "budzet",
            Value::Double(7000.0),
            "number",
            "Budżet: 7000",
        ),
        (
            "date",
            "termin",
            str_("2026-11-01"),
            "date",
            "termin: 2026-11-01",
        ),
        (
            "checkbox",
            "pilne",
            Value::Bool(false),
            "checkbox",
            "pilne: false",
        ),
        (
            "list keeps untouched items",
            "etykiety",
            Value::StringList(s(&["remont", "łazienka", "kuchnia"])),
            "list",
            "etykiety:\n  - remont\n  - \"łazienka\"\n  - kuchnia",
        ),
        (
            "list from a text",
            "etykiety",
            str_("a, [[B]]"),
            "list",
            "etykiety:\n  - a\n  - \"[[B]]\"",
        ),
        (
            "text that YAML would read otherwise",
            "status",
            str_("yes"),
            "text",
            "status: \"yes\"  # stan",
        ),
        (
            "type kept when not given",
            "koszt",
            str_("99"),
            "",
            "koszt: 99",
        ),
        (
            "new key",
            "właściciel",
            str_("[[Jan Kowalski]]"),
            "text",
            "właściciel: \"[[Jan Kowalski]]\"",
        ),
        (
            "new number key from the value",
            "ocena",
            Value::Double(4.0),
            "",
            "ocena: 4",
        ),
    ];
    for (name, key, value, type_name, line) in rows {
        for eol in ["\n", "\r\n"] {
            let content = yaml().replace('\n', eol);
            let r = apply(&content, &page_edit(key, value.clone(), type_name));
            assert!(r.changed, "{name}: {}", r.error);
            let want = line.replace('\n', eol);
            assert!(r.content.contains(&want), "{name}: {}", r.content);
            // The body stays byte for byte; so do the other properties.
            assert!(
                r.content
                    .ends_with(&["---", "# Dom", "", "Treść **bez zmian**.", ""].join(eol))
            );
            for kept in ["koszt: 1200", "termin: 2026-10-20", "pilne: true"] {
                if !line.starts_with(kept.split(':').next().unwrap_or("")) {
                    assert!(r.content.contains(kept), "{name}: {kept}");
                }
            }
            assert_eq!(
                r.content.matches("\r\n").count(),
                if eol == "\r\n" {
                    r.content.matches('\n').count()
                } else {
                    0
                }
            );
            // Reading it back gives the value.
            let back = read_page_properties(&r.content);
            assert!(
                back.items
                    .iter()
                    .any(|p| query_property_key(&p.key) == query_property_key(key) && !p.empty)
            );
        }
    }
}

#[test]
fn yaml_remove_and_same() {
    let y = yaml();
    let removed = apply(&y, &page_edit("pilne", Value::Null, ""));
    assert!(removed.changed);
    assert!(!removed.content.contains("pilne"));
    let empty_list = apply(
        &y,
        &page_edit("etykiety", Value::StringList(Vec::new()), ""),
    );
    assert!(empty_list.changed);
    assert!(!empty_list.content.contains("remont"));
    // The same value is not rewritten.
    let same = apply(&y, &page_edit("koszt", Value::Double(1200.0), "number"));
    assert!(!same.changed);
    assert_eq!(same.content, y);
    // Removing what is not there changes nothing.
    assert!(!apply(&y, &page_edit("brak", str_(""), "")).changed);
    // A number that is none.
    let bad = apply(&y, &page_edit("koszt", str_("dużo"), "number"));
    assert!(!bad.changed);
    assert!(!bad.error.is_empty());
    // A page without properties gets a frontmatter.
    let fresh = apply("Treść.\n", &page_edit("status", str_("nowy"), ""));
    assert_eq!(fresh.content, "---\nstatus: nowy\n---\nTreść.\n");
}

#[test]
fn logseq_page_properties() {
    let content = lines(&["status:: zrobione", "koszt:: 99.5", "", "- Treść", ""]);
    let r = apply(&content, &page_edit("status", str_("planowany"), ""));
    assert_eq!(
        r.content,
        lines(&["status:: planowany", "koszt:: 99.5", "", "- Treść", ""])
    );
    let n = apply(
        &content,
        &page_edit("koszt", Value::Double(100.0), "number"),
    );
    assert_eq!(
        n.content,
        lines(&["status:: zrobione", "koszt:: 100", "", "- Treść", ""])
    );
    // A new key goes after the last property line; a Polish one cannot be a `key::` line.
    let added = apply(&content, &page_edit("etap", str_("zakupy"), ""));
    assert!(
        added
            .content
            .starts_with("status:: zrobione\nkoszt:: 99.5\netap:: zakupy\n")
    );
    let polish = apply(&content, &page_edit("właściciel", str_("Jan"), ""));
    assert!(!polish.changed);
    assert!(polish.error.contains("właściciel"));
}

#[test]
fn block_properties() {
    let content = lines(&[
        "# Zadania",
        "",
        "- [ ] Kupić płytki 📅 2026-10-15",
        "  etap:: zakupy",
        "  - [ ] Podzadanie",
        "- [ ] Drugie",
        "",
    ]);
    // Change an existing line.
    let r = apply(&content, &block_edit("etap", str_("montaż"), 2, 3, ""));
    assert_eq!(r.content, content.replace("etap:: zakupy", "etap:: montaż"));
    // A new line under the block's text.
    let r = apply(
        &content,
        &block_edit("koszt", Value::Double(120.0), 5, 5, "number"),
    );
    assert!(
        r.content.contains("- [ ] Drugie\n  koszt:: 120\n"),
        "{}",
        r.content
    );
    // After the block's last property line.
    let r = apply(
        &content,
        &block_edit("koszt", Value::Double(12.5), 2, 3, "number"),
    );
    assert!(
        r.content
            .contains("  etap:: zakupy\n  koszt:: 12.5\n  - [ ] Podzadanie")
    );
    // A list, a checkbox.
    let r = apply(
        &content,
        &block_edit(
            "ludzie",
            Value::StringList(s(&["Jan", "[[Anna]]"])),
            5,
            5,
            "list",
        ),
    );
    assert!(r.content.contains("  ludzie:: [[Jan]], [[Anna]]\n"));
    let r = apply(
        &content,
        &block_edit("pilne", Value::Bool(true), 5, 5, "checkbox"),
    );
    assert!(r.content.contains("  pilne:: true\n"));
    // Removed.
    let r = apply(&content, &block_edit("etap", Value::Null, 2, 3, ""));
    assert!(!r.content.contains("etap::"));
    assert!(
        r.content
            .contains("- [ ] Kupić płytki 📅 2026-10-15\n  - [ ] Podzadanie")
    );
    // The same value: nothing written.
    assert!(!apply(&content, &block_edit("etap", str_("zakupy"), 2, 3, "")).changed);
    // Refused: a Polish key, a line break, a date that is none.
    assert!(!apply(&content, &block_edit("właściciel", str_("x"), 2, 3, "")).changed);
    assert!(!apply(&content, &block_edit("termin", str_("jutro"), 2, 3, "date")).changed);
    let multi = apply(&content, &block_edit("opis", str_("a\nb"), 5, 5, "text"));
    assert!(multi.content.contains("  opis:: a b\n"));
    // CRLF kept.
    let crlf = content.replace('\n', "\r\n");
    let r = apply(&crlf, &block_edit("etap", str_("montaż"), 2, 3, ""));
    assert_eq!(r.content, crlf.replace("etap:: zakupy", "etap:: montaż"));
}

#[test]
fn task_fields() {
    let rows: Vec<(&str, EditField, &str, Value, &str)> = vec![
        (
            "status done",
            EditField::Status,
            "",
            str_("done"),
            "- [x] Kupić płytki 📅 2026-10-15 ✅ 2026-10-14",
        ),
        (
            "status doing",
            EditField::Status,
            "",
            str_("doing"),
            "- [/] Kupić płytki 📅 2026-10-15",
        ),
        (
            "no status",
            EditField::Status,
            "",
            str_(""),
            "- Kupić płytki 📅 2026-10-15",
        ),
        (
            "priority",
            EditField::Priority,
            "",
            str_("high"),
            "- [ ] Kupić płytki 📅 2026-10-15 ⏫",
        ),
        (
            "due moved",
            EditField::TaskDate,
            "due",
            str_("2026-10-22"),
            "- [ ] Kupić płytki 📅 2026-10-22",
        ),
        (
            "due removed",
            EditField::TaskDate,
            "due",
            Value::Null,
            "- [ ] Kupić płytki",
        ),
        (
            "scheduled added",
            EditField::TaskDate,
            "scheduled",
            str_("2026-10-16 09:30"),
            "- [ ] Kupić płytki 📅 2026-10-15 ⏳ 2026-10-16 09:30",
        ),
    ];
    let content = lines(&[
        "Notatka.",
        "- [ ] Kupić płytki 📅 2026-10-15",
        "- [ ] Inne",
        "",
    ]);
    for (name, field, key, value, expected) in rows {
        let e = RowEdit {
            field,
            key: key.to_owned(),
            value,
            line: 1,
            block_row: true,
            ..RowEdit::default()
        };
        let r = apply(&content, &e);
        assert_eq!(
            r.content,
            lines(&["Notatka.", expected, "- [ ] Inne", ""]),
            "{name}"
        );
    }
}

#[test]
fn bad_task_values() {
    let content = "- [ ] Zadanie\n";
    let mut e = RowEdit {
        field: EditField::Status,
        value: str_("bogus"),
        ..RowEdit::default()
    };
    assert!(!apply(content, &e).changed);
    e.field = EditField::TaskDate;
    e.key = "due".into();
    e.value = str_("2026-02-30");
    assert!(!apply(content, &e).changed);
    e.key = "when".into();
    e.value = str_("2026-02-03");
    assert!(!apply(content, &e).changed);
    e.field = EditField::Priority;
    e.value = str_("pilne");
    assert!(!apply(content, &e).changed);
}

#[test]
fn board_move_round_trip() {
    // A board by a page property: moving a card writes the property, reading it again puts the
    // card in its new column.
    let mut index = VaultIndex::new(VaultConfig::default());
    index.update("A.md", &lines(&["---", "etap: nowy", "---", "Treść."]));
    index.update("B.md", &lines(&["---", "etap: gotowy", "---", "Treść."]));
    let o = ViewOptions {
        today: TODAY,
        ..ViewOptions::default()
    };
    let view = |index: &VaultIndex| {
        view_of(index, "type:pages view:board group:etap sort:page", &o).expect("view")
    };
    let v = view(&index);
    assert_eq!(v.groups.len(), 3); // gotowy, nowy, No value
    assert_eq!(v.rows[0].path, "A.md");
    let from = v.rows[0].group.expect("group");
    assert_eq!(v.groups[from].value, "nowy");
    let e = move_edit(&v, &v.rows[0], Some(from), 0).expect("edit");
    let r = apply(&index.content("A.md").expect("content"), &e);
    assert_eq!(r.content, lines(&["---", "etap: gotowy", "---", "Treść."]));
    index.update("A.md", &r.content);
    let v = view(&index);
    assert_eq!(v.groups[0].value, "gotowy");
    assert_eq!(v.groups[0].rows.len(), 2);
}

//! Page properties in the block editor (`tests/app/editor/tst_editor_pageprops.cpp`, docs/UI.md
//! "Page properties"): the controller's `page_properties` and its single-property edits (one undo
//! step each, source mode, refusals), the suggestions, the model's `properties` /
//! `properties_info`, and the leading frontmatter row that keeps its row through edits, undo and
//! external changes.
//!
//! Differences from the C++ test: `listFromQml` passes a `Value::List` (no `QJSValue` here);
//! `pathAboutToChange` cannot edit from inside the signal (the events are queued): the edit is made
//! just before `set_path`, which saves it to the page it was typed on; `QAbstractItemModelTester`
//! has no counterpart.

mod common;

use brulion_app_editor::blocktext::PagePropertyMap;
use brulion_app_editor::controller::ControllerEvent;
use brulion_app_editor::controller::properties::PropertyEditResult;
use brulion_app_editor::model::ModelEvent;
use brulion_markdown::Value;
use common::PageFixture as Fixture;

const PAGE: &str = "Notatki/Remont.md";

fn fixture(content: &str) -> Fixture {
    Fixture::new(PAGE, content, "2026-10-28 10:00")
}

fn s(text: &str) -> Value {
    Value::String(text.into())
}

fn items(f: &Fixture) -> Vec<PagePropertyMap> {
    f.page.page_properties().items.clone()
}

fn item(f: &Fixture, key: &str) -> Option<PagePropertyMap> {
    f.page
        .page_properties()
        .items
        .iter()
        .find(|p| p.key == key)
        .cloned()
}

fn names(f: &Fixture, tags: bool) -> Vec<String> {
    let p = f.page.page_properties();
    let list = if tags { &p.tags } else { &p.aliases };
    list.iter().map(|n| n.name.clone()).collect()
}

fn ok(r: PropertyEditResult) -> bool {
    r.ok
}

#[test]
fn edit_is_one_undo_step() {
    let content = "---\nstatus: stary # wybrany\ntags: [dom]\n---\n- Zażółć gęślą jaźń\n";
    let mut f = fixture(content);
    let r = f.page.set_page_property("", "status", &s("w toku"), "text");
    assert!(r.ok);
    assert_eq!(r.status, "changed");
    assert_eq!(r.reason, "");
    let edited = "---\nstatus: w toku # wybrany\ntags: [dom]\n---\n- Zażółć gęślą jaźń\n";
    assert_eq!(f.text(), edited);
    assert!(f.page.can_undo());
    // The toast's "Undo": the edit is the last step.
    let token = f.page.undo_token();
    assert!(f.page.undo_step(&token));
    assert_eq!(f.text(), content);
    assert!(!f.page.can_undo());
    f.page.redo();
    assert_eq!(f.text(), edited);
    assert!(f.page.save());
    assert_eq!(f.file(), edited);
    // Already so: nothing changes, no new step.
    f.page.undo();
    f.page.redo();
    let same = f
        .page
        .set_page_property("yaml", "status", &s("w toku"), "text");
    assert!(same.ok);
    assert_eq!(same.status, "unchanged");
    assert_eq!(f.text(), edited);
}

#[test]
fn row_survives_edits() {
    let mut f = fixture("---\nstatus: a\n---\n- x\n- y\n");
    assert_eq!(f.row(0).kind, "frontmatter");
    let mut events: Vec<ModelEvent> = Vec::new();
    // A property edit, the note mode, undo, redo and another device's change: the row stays.
    assert!(ok(f.page.set_page_property("", "status", &s("b"), "text")));
    events.extend(f.model_events());
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ModelEvent::Changed { first: 0, .. }))
    );
    assert!(ok(f.page.set_page_property(
        "",
        "termin",
        &s("2026-10-28"),
        "date"
    )));
    assert!(f.page.set_mode("document"));
    f.page.undo();
    f.page.undo();
    f.page.redo();
    assert!(f.page.save());
    f.external_write("---\nstatus: z innego urządzenia\n---\n- x\n- y\n");
    events.extend(f.model_events());
    assert_eq!(
        f.text(),
        "---\nstatus: z innego urządzenia\n---\n- x\n- y\n"
    );
    let removed = |events: &[ModelEvent]| {
        events
            .iter()
            .filter(|e| matches!(e, ModelEvent::Removed { .. }))
            .count()
    };
    let inserted = events
        .iter()
        .filter(|e| matches!(e, ModelEvent::Inserted { .. }))
        .count();
    assert_eq!(removed(&events), 0);
    assert_eq!(inserted, 0);
    assert_eq!(item(&f, "status").unwrap().value, "z innego urządzenia");
    assert_eq!(f.row(0).properties.len(), 1);
    // A block whose kind changes is no frontmatter row any more: removed and inserted as before.
    assert!(ok(f.page.remove_page_property("", "status")));
    events.extend(f.model_events());
    assert_eq!(f.text(), "- x\n- y\n");
    assert_eq!(removed(&events), 1);
    assert_eq!(f.count(), 2);
}

#[test]
fn list_from_qml() {
    // A list's value from the view: a list of strings is written.
    let mut f = fixture("---\na: 1\n---\nTreść\n");
    let list = Value::List(vec![s("remont"), s("łazienka")]);
    assert!(ok(f.page.set_page_property("", "tags", &list, "tags")));
    assert_eq!(names(&f, true), ["remont", "łazienka"]);
    let aliases = Value::List(vec![s("Remont łazienki")]);
    assert!(ok(f
        .page
        .add_page_property("", "aliases", &aliases, "aliases")));
    assert_eq!(names(&f, false), ["Remont łazienki"]);
}

#[test]
fn source_mode() {
    let mut f = fixture("---\na: 1\n---\nTreść\n");
    f.page.set_source_mode(true);
    let r = f.page.set_page_property("", "b", &s("Łódź"), "text");
    assert!(r.ok);
    assert_eq!(f.page.source_text(), "---\na: 1\nb: Łódź\n---\nTreść\n");
    assert_eq!(item(&f, "b").unwrap().value, "Łódź"); // the header follows
    assert_eq!(f.file(), "---\na: 1\nb: Łódź\n---\nTreść\n"); // saved (no delay here)
    assert!(ok(f.page.add_page_list_item("tags", "#remont")));
    assert_eq!(
        f.page.source_text(),
        "---\na: 1\nb: Łódź\ntags:\n  - remont\n---\nTreść\n"
    );
    assert_eq!(names(&f, true), ["remont"]);
    f.page.set_source_mode(false);
    assert_eq!(
        f.text(),
        "---\na: 1\nb: Łódź\ntags:\n  - remont\n---\nTreść\n"
    );
}

#[test]
fn refusals() {
    let indented = "---\n  a: 1\n---\nx\n";
    let mut f = fixture(indented);
    assert!(!f.page.page_properties().can_add);
    assert_eq!(f.page.page_properties().problem, "indented");
    let r = f.page.set_page_property("", "b", &s("x"), "text");
    assert!(!r.ok);
    assert_eq!(r.status, "unsafe");
    assert!(!r.reason.is_empty());
    assert_eq!(f.text(), indented);
    assert!(!f.page.can_undo());
    assert!(!f.row(0).properties_info.unwrap().editable);

    let mut g = fixture("---\nStatus: a\nliczba: 1\n---\n");
    assert_eq!(
        g.page
            .set_page_property("yaml", "status", &s("b"), "text")
            .status,
        "keyExists"
    );
    assert_eq!(
        g.page
            .set_page_property("", "brulion", &s("x"), "text")
            .status,
        "reserved"
    );
    let number = g.page.set_page_property("", "liczba", &s("dużo"), "number");
    assert_eq!(number.status, "invalidValue");
    assert_eq!(number.reason, "Not a number");
    assert_eq!(
        g.page.rename_page_property("", "liczba", "STATUS").status,
        "keyExists"
    );
    assert_eq!(
        g.page.rename_page_property("", "liczba", "").status,
        "invalidKey"
    );
    assert_eq!(g.page.remove_page_property("", "brak").status, "notFound");
    assert_eq!(
        g.page.remove_page_property("", "brak").reason,
        "This property was changed elsewhere"
    );
    assert_eq!(
        g.page.add_page_list_item("aliases", "a|b").status,
        "invalidValue"
    );
    assert_eq!(g.text(), "---\nStatus: a\nliczba: 1\n---\n");
}

#[test]
fn first_property() {
    // No properties at all: a new YAML block (the row appears above the blocks).
    let mut f = fixture("- a\n");
    assert_eq!(f.page.page_properties().visible_row, -1);
    assert_eq!(f.page.page_properties().add_target, "yaml");
    assert!(ok(f.page.set_page_property(
        "",
        "status",
        &Value::Null,
        "text"
    )));
    assert_eq!(f.text(), "---\nstatus:\n---\n- a\n");
    assert_eq!(f.row(0).kind, "frontmatter");
    assert_eq!(f.page.page_properties().visible_row, 0);
    assert!(item(&f, "status").unwrap().empty);
    f.page.undo();
    assert_eq!(f.text(), "- a\n");
    assert_eq!(items(&f).len(), 0);

    // A frontmatter holding only the note mode is hidden: the property makes it visible.
    let mut g = fixture("---\nbrulion: outline\n---\n- a\n");
    assert!(!g.row(0).visible);
    assert_eq!(g.page.page_properties().visible_row, -1);
    g.model_events();
    assert!(ok(g.page.set_page_property("", "status", &s("x"), "text")));
    assert_eq!(g.text(), "---\nbrulion: outline\nstatus: x\n---\n- a\n");
    assert!(g.row(0).visible);
    assert_eq!(g.page.page_properties().visible_row, 0);
    assert!(
        !g.model_events()
            .iter()
            .any(|e| matches!(e, ModelEvent::Removed { .. }))
    );
    assert_eq!(g.page.mode(), "outline");

    // Only Logseq lines: a new line there; a key Logseq cannot hold is refused.
    let mut h = fixture("tags:: a\n\n- x\n");
    assert_eq!(h.page.page_properties().add_target, "logseq");
    assert!(ok(h.page.set_page_property(
        "",
        "status",
        &s("nowy"),
        "text"
    )));
    assert_eq!(h.text(), "tags:: a\nstatus:: nowy\n\n- x\n");
    let polish = h.page.set_page_property("", "źródło", &s("x"), "text");
    assert_eq!(polish.status, "invalidKey");
    assert!(polish.reason.contains("Logseq"));
}

#[test]
fn add_never_overwrites() {
    // "Add property" with a key the page has (any spelling, either block): refused, the value
    // kept, no undo step.
    let content = "---\nstatus: w toku # wybrany\ntags: [projekt, dom]\n---\nstan:: x\n\n- a\n";
    let mut f = fixture(content);
    for key in ["status", "tags", "Status", "STAN"] {
        let r = f.page.add_page_property("", key, &Value::Null, "text");
        assert!(!r.ok, "{key}");
        assert_eq!(r.status, "keyExists");
        assert_eq!(r.reason, "A property with this name exists");
        assert_eq!(f.text(), content);
        assert!(!f.page.can_undo());
    }
    // A new key is written empty, one undo step.
    let added = f
        .page
        .add_page_property("yaml", "źródło", &Value::List(Vec::new()), "list");
    assert!(added.ok);
    assert_eq!(
        f.text(),
        "---\nstatus: w toku # wybrany\ntags: [projekt, dom]\nźródło: []\n---\nstan:: x\n\n- a\n"
    );
    f.page.undo();
    assert_eq!(f.text(), content);
    assert_eq!(
        f.page
            .add_page_property("", "brulion", &Value::Null, "text")
            .status,
        "reserved"
    );
}

#[test]
fn add_row_of_hidden_frontmatter() {
    // The note mode's frontmatter (hidden) and shown `key::` lines: new properties go to the
    // hidden block, which has no shown add row — the editor's draft adds them.
    let mut f = fixture("---\nbrulion: document\n---\nstatus:: w toku\n- a\n");
    let props = f.page.page_properties().clone();
    assert_eq!(props.add_target, "yaml");
    assert_eq!(props.visible_row, 1);
    assert_eq!(props.add_row, -1);
    assert!(ok(f.page.add_page_property(
        "",
        "termin",
        &Value::Null,
        "date"
    )));
    assert_eq!(
        f.text(),
        "---\nbrulion: document\ntermin:\n---\nstatus:: w toku\n- a\n"
    );
    let props = f.page.page_properties().clone();
    assert_eq!(props.visible_row, 0);
    assert_eq!(props.add_row, 0);
    // Only `key::` lines: their row; a shown frontmatter: its row; none: -1.
    let g = fixture("status:: a\n- b\n");
    assert_eq!(g.page.page_properties().add_row, 0);
    let mut h = fixture("---\nźródło: x\n---\nstatus:: a\n- b\n\t- c\n");
    assert_eq!(h.page.page_properties().add_row, 0);
    let k = fixture("- b\n");
    assert_eq!(k.page.page_properties().add_row, -1);
    // Zoomed in: not shown.
    h.page.zoom_into(2);
    assert_eq!(h.page.page_properties().add_row, -1);
}

#[test]
fn path_about_to_change() {
    // Before another page is read, a field still holding a typed value writes it — to the page it
    // was typed on (then saved with it). (The C++ edits from the pathAboutToChange signal; here
    // the edit comes just before the path changes.)
    let mut f = fixture("---\nstatus: w toku\n---\n- a\n");
    f.host.set_file("Inna.md", "---\nstatus: inny\n---\n- b\n");
    f.page.set_save_delay(1000);
    assert!(ok(f.page.set_page_property(
        "",
        "status",
        &s("WYCIEK"),
        "text"
    )));
    f.page.take_events();
    f.page.set_path("Inna.md");
    let events = f.page.take_events();
    assert_eq!(
        events
            .iter()
            .filter(|e| **e == ControllerEvent::PathAboutToChange)
            .count(),
        1
    );
    assert_eq!(f.host.file(PAGE), "---\nstatus: WYCIEK\n---\n- a\n");
    assert_eq!(f.host.file("Inna.md"), "---\nstatus: inny\n---\n- b\n");
    assert_eq!(f.text(), "---\nstatus: inny\n---\n- b\n");
}

#[test]
fn page_properties_follow() {
    let mut f =
        fixture("---\naliases: [Remont łazienki]\ntags: [dom]\n---\ntags:: projekt\n\n- a\n");
    assert_eq!(names(&f, true), ["dom", "projekt"]);
    assert_eq!(names(&f, false), ["Remont łazienki"]);
    assert!(f.page.page_properties().has_yaml);
    assert!(f.page.page_properties().has_logseq);
    assert!(ok(f.page.add_page_list_item("tags", "Żółw")));
    assert_eq!(
        f.text(),
        "---\naliases: [Remont łazienki]\ntags: [dom, Żółw]\n---\ntags:: projekt\n\n- a\n"
    );
    assert_eq!(names(&f, true), ["dom", "Żółw", "projekt"]);
    assert!(f.count_events(|e| *e == ControllerEvent::PagePropertiesChanged) >= 1);
    assert_eq!(
        f.page.add_page_list_item("tags", "żółw").status,
        "unchanged"
    );
    assert!(ok(f.page.remove_page_list_item("tags", "projekt")));
    assert_eq!(
        f.text(),
        "---\naliases: [Remont łazienki]\ntags: [dom, Żółw]\n---\n- a\n"
    );
    assert_eq!(names(&f, true), ["dom", "Żółw"]);
    f.page.undo();
    assert_eq!(names(&f, true), ["dom", "Żółw", "projekt"]);
    assert!(f.page.save());
    f.external_write("---\naliases: [Łazienka]\n---\n- a\n");
    assert_eq!(names(&f, false), ["Łazienka"]);
    assert!(names(&f, true).is_empty());
    // Zoomed in: the properties row is not shown (the editor zooms out to add one).
    let mut g = fixture("---\na: 1\n---\n- a\n\t- b\n");
    assert_eq!(g.page.page_properties().visible_row, 0);
    g.page.zoom_into(1);
    assert_eq!(g.page.page_properties().visible_row, -1);
    g.page.zoom_out();
    assert_eq!(g.page.page_properties().visible_row, 0);
}

#[test]
fn only_the_first_key_block_is_the_pages() {
    // `key::` blocks after a blank line are the page's text: the panel lists the first block only.
    let mut f = fixture("status:: szkic\n\nautor:: Jan\n\nTreść\n");
    assert_eq!(f.row(0).kind, "frontmatter");
    assert_eq!(items(&f).len(), 1);
    assert_eq!(item(&f, "status").unwrap().value, "szkic");
    assert!(item(&f, "autor").is_none());
    assert!(ok(f.page.set_page_property(
        "logseq",
        "status",
        &s("gotowe"),
        "text"
    )));
    assert_eq!(f.text(), "status:: gotowe\n\nautor:: Jan\n\nTreść\n");
    assert_eq!(f.page.page_properties().add_row, 0);
    // YAML, a `k::` block and a `j::` block: YAML and `k::` are the page's.
    let g = fixture("---\na: 1\n---\nk:: x\n\nj:: y\n\n- tekst\n");
    assert_eq!(items(&g).len(), 2);
    assert_eq!(item(&g, "k").unwrap().value, "x");
    assert!(item(&g, "j").is_none());
    assert_eq!(g.page.page_properties().add_row, 0);
}

#[test]
fn lone_fence_is_closed_before_an_edit() {
    // "```js" typed in a paragraph (still the edited block), then a tag removed in the page header
    // or the note mode switched: the fence is closed as save() writes it.
    let head = "---\ntags: [dom, praca]\nbrulion: document\n---\n";
    let rest = "\n\nAkapit drugi\n\nAkapit trzeci\n";
    let mut f = fixture(&format!("{head}Akapit pierwszy{rest}"));
    assert_eq!(f.count(), 4);
    f.page.start_editing(1, 15);
    f.page.set_edit_text(1, "```js", 5);
    assert!(ok(f.page.remove_page_list_item("tags", "praca")));
    assert_eq!(f.count(), 4);
    let edited = format!("---\ntags: [dom]\nbrulion: document\n---\n```js\n```{rest}");
    assert_eq!(f.text(), edited);
    assert!(f.page.save());
    assert_eq!(f.file(), edited);
    // Adding one and the mode switch the same way.
    f.page.start_editing(2, 0);
    f.page.set_edit_text(2, "~~~", 3);
    assert!(ok(f.page.add_page_list_item("tags", "żółw")));
    assert_eq!(f.count(), 4);
    f.page.start_editing(3, 0);
    f.page.set_edit_text(3, "```", 3);
    assert!(f.page.set_mode("outline"));
    assert_eq!(f.count(), 4);
    assert!(f.text().ends_with("~~~\n~~~\n\n```\n```\n"), "{}", f.text());
}

#[test]
fn type_menu() {
    let mut f = fixture("---\nkoszt: dużo\nlista: a, b\n---\n");
    let r = f.page.set_page_property_type("", "koszt", "number");
    assert!(r.ok);
    assert!(r.lost);
    assert_eq!(
        r.reason,
        "The value “dużo” is not a number — it was cleared."
    );
    assert_eq!(f.text(), "---\nkoszt:\nlista: a, b\n---\n");
    f.page.undo();
    assert_eq!(f.text(), "---\nkoszt: dużo\nlista: a, b\n---\n");
    let list = f.page.set_page_property_type("", "lista", "list");
    assert!(!list.lost);
    assert_eq!(f.text(), "---\nkoszt: dużo\nlista:\n  - a\n  - b\n---\n");
    assert_eq!(item(&f, "lista").unwrap().kind, "list");
    assert_eq!(
        f.page.set_page_property_type("", "brak", "text").status,
        "notFound"
    );
}

#[test]
fn rename() {
    let mut f = fixture("---\nstatus: w toku\n---\nstan:: x\n");
    assert!(ok(f.page.rename_page_property(
        "yaml",
        "status",
        "Stan projektu"
    )));
    assert_eq!(f.text(), "---\nStan projektu: w toku\n---\nstan:: x\n");
    assert!(ok(f.page.rename_page_property("logseq", "stan", "faza")));
    assert_eq!(f.text(), "---\nStan projektu: w toku\n---\nfaza:: x\n");
}

#[test]
fn suggestions() {
    let mut f = fixture("---\nstatus: w toku\n---\n- a\n");
    f.host.set_file(
        "Dom.md",
        "---\nstatus: gotowe\nźródło: Wikipedia\ntermin: 2026-10-01\ntags: [dom, ogród]\nrel: [\"[[Ogród]]\"]\nbrulion: document\n---\n",
    );
    f.host.set_file(
        "Ogród.md",
        "---\nźródło: Książka\ntermin: 2026-11-01\nStatus: w toku\n---\n",
    );
    let keys: Vec<String> = f
        .page
        .suggest_property_keys("", 12)
        .into_iter()
        .map(|k| k.key)
        .collect();
    // Not the page's own keys (any case), never the note mode.
    assert_eq!(keys, ["termin", "źródło", "rel", "tags"]);
    let zro = f.page.suggest_property_keys("zro", 12);
    assert_eq!(zro.len(), 1);
    assert_eq!(zro[0].key, "źródło");
    assert_eq!(zro[0].count, 2);
    assert_eq!(zro[0].type_name, "text");
    assert_eq!(f.page.suggest_property_keys("r", 12)[0].key, "rel");
    // Values: the notebook's values of the key, without the one the page holds.
    let values: Vec<String> = f
        .page
        .suggest_property_values("status", "", 12)
        .into_iter()
        .map(|v| v.value)
        .collect();
    assert_eq!(values, ["gotowe"]);
    let pages = f.page.suggest_property_values("rel", "[[Ogr", 12);
    assert!(!pages.is_empty());
    assert_eq!(pages[0].value, "[[Ogród]]");
    assert_eq!(pages[0].kind, "page");
    let tags = f.page.suggest_property_values("tags", "og", 12);
    assert!(!tags.is_empty());
    assert_eq!(tags[0].kind, "tag");
    assert_eq!(tags[0].value, "ogród");
    assert!(
        f.page
            .suggest_property_values("aliases", "a", 12)
            .is_empty()
    );
    // The notebook's type of a key (an empty value takes it); follows the index.
    assert_eq!(f.page.notebook_property_type("Termin"), "date");
    assert_eq!(f.page.notebook_property_type("brak"), "");
    f.host.set_file("Nowa.md", "---\nocena: 5\n---\n");
    assert_eq!(f.page.notebook_property_type("ocena"), ""); // cached
    f.page
        .handle_host_event(&brulion_app_editor::host::HostEvent::IndexChanged);
    assert_eq!(f.page.notebook_property_type("ocena"), "number");
}

#[test]
fn properties_role() {
    let mut f = fixture(
        "---\nopis: \"<b>[[Dom]]</b> #remont\"\nn: 3\nl: [\"[[Ogród]]\", x]\ngotowe: false\n---\n- a\n",
    );
    let props = f.row(0).properties;
    assert_eq!(props.len(), 4);
    let opis = &props[0];
    assert_eq!(opis.property.kind, "text");
    assert_eq!(opis.property.source, "yaml");
    assert!(opis.html.contains("&lt;b&gt;")); // escaped, never raw HTML
    assert!(!opis.html.contains("<b>"));
    assert!(opis.html.contains("page:"));
    assert!(opis.html.contains("tag:"));
    assert_eq!(props[1].property.kind, "number");
    assert_eq!(props[1].property.raw, Value::Int(3));
    assert_eq!(props[2].property.items, ["[[Ogród]]", "x"]);
    assert_eq!(props[2].items_html.len(), 2);
    assert_eq!(props[3].property.kind, "checkbox");
    assert_eq!(props[3].property.raw, Value::Bool(false));
    let info = f.row(0).properties_info.unwrap();
    assert_eq!(info.source, "yaml");
    assert!(info.editable);
    assert!(info.can_add);
    // The cache follows the text.
    assert!(ok(f.page.set_page_property(
        "",
        "gotowe",
        &Value::Bool(true),
        "checkbox"
    )));
    assert_eq!(f.row(0).properties[3].property.raw, Value::Bool(true));
    assert!(f.row(1).properties.is_empty());
    assert!(f.row(1).properties_info.is_none());
}

#[test]
fn large_page() {
    let mut content = String::from("---\nstatus: a\n---\n");
    for i in 0..5000 {
        content.push_str(&format!("- blok {i} zażółć\n"));
    }
    let mut f = fixture(&content);
    let start = std::time::Instant::now();
    assert!(ok(f.page.set_page_property("", "status", &s("b"), "text")));
    let ms = start.elapsed().as_millis();
    eprintln!("a property edit on a 5000-block page: {ms} ms");
    assert!(ms < 5000, "an edit costs one apply_text, not more");
    assert_eq!(f.count(), 5001);
}

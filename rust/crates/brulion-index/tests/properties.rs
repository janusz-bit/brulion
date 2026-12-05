//! `tst_index_properties.cpp`: the page-property keys and values in use (`property_keys`,
//! `property_values`) — the suggestions of the "Properties" panel.

use brulion_index::*;

fn key_info<'a>(keys: &'a [PropertyKeyInfo], key: &str) -> Option<&'a PropertyKeyInfo> {
    keys.iter().find(|k| k.key == key)
}

fn keys_of(keys: &[PropertyKeyInfo]) -> Vec<String> {
    keys.iter().map(|k| k.key.clone()).collect()
}

fn values_of(values: &[PropertyValueCount]) -> Vec<String> {
    values
        .iter()
        .map(|v| format!("{}={}", v.value, v.count))
        .collect()
}

fn build(index: &mut VaultIndex) {
    index.begin_batch(Links::Now);
    index.update(
        "Dom.md",
        "---\nstatus: w toku\ntermin: 2026-10-28\ntags: [dom, Żółw]\nbrulion: outline\n\
         rel:\n  - \"[[Ogród]]\"\n  - Łódź\n---\n# Dom\n- koszt:: 1200\n",
    );
    index.update(
        "Ogród.md",
        "---\nStatus: gotowe\ntermin: 2026-11-02\ntags:\n  - żółw\n  - ogród\n---\n",
    );
    index.update(
        "Notatka.md",
        "---\nstatus: w toku\ntermin: jutro\npusta:\nliczba:\n---\nTreść\n",
    );
    index.update(
        "Logseq.md",
        "status:: w toku\nrel:: [[Dom]], [[Łódź]]\nocena:: 4\n\n- a\n",
    );
    index.update(
        "Liczby.md",
        "---\nliczba: 3\n---\n> [!note] Uwaga\n> treść\n",
    );
    index.update("zdjęcie.png", "");
    index.end_batch(Links::Now);
}

#[test]
fn keys() {
    let mut index = VaultIndex::default();
    build(&mut index);
    let keys = index.property_keys();
    assert_eq!(
        keys_of(&keys),
        [
            "status", "termin", "liczba", "rel", "tags", "ocena", "pusta"
        ]
    );
    let status = key_info(&keys, "status").expect("status");
    assert_eq!(status.count, 4);
    assert_eq!(status.type_name, "text");
    assert_eq!(key_info(&keys, "termin").unwrap().type_name, "date");
    assert_eq!(key_info(&keys, "tags").unwrap().type_name, "tags");
    assert_eq!(key_info(&keys, "rel").unwrap().type_name, "list");
    assert_eq!(key_info(&keys, "rel").unwrap().count, 2);
    assert_eq!(key_info(&keys, "ocena").unwrap().type_name, "number");
    assert_eq!(key_info(&keys, "liczba").unwrap().type_name, "number");
    assert_eq!(key_info(&keys, "pusta").unwrap().type_name, "");
    assert!(key_info(&keys, "brulion").is_none());
    assert!(key_info(&keys, "koszt").is_none());
    assert!(key_info(&keys, "callouttype").is_none());
}

#[test]
fn values() {
    let mut index = VaultIndex::default();
    build(&mut index);
    assert_eq!(
        values_of(&index.property_values("STATUS", "", 20)),
        ["w toku=3", "gotowe=1"]
    );
    let mut rel = values_of(&index.property_values("rel", "", 20));
    assert_eq!(rel.len(), 3);
    assert_eq!(rel.remove(0), "Łódź=2");
    rel.sort();
    assert_eq!(rel, ["Dom=1", "[[Ogród]]=1"]);
    assert_eq!(
        values_of(&index.property_values("tags", "", 20)),
        ["Żółw=2", "dom=1", "ogród=1"]
    );
    assert_eq!(
        values_of(&index.property_values("tags", "zol", 20)),
        ["Żółw=2"]
    );
    assert_eq!(
        values_of(&index.property_values("tags", "o", 20)),
        ["ogród=1", "Żółw=2", "dom=1"]
    );
    assert_eq!(
        values_of(&index.property_values("tags", "o", 1)),
        ["ogród=1"]
    );
    assert_eq!(
        values_of(&index.property_values("termin", "", 20)),
        ["2026-10-28=1", "2026-11-02=1", "jutro=1"]
    );
    assert_eq!(values_of(&index.property_values("ocena", "", 20)), ["4=1"]);
    assert!(index.property_values("pusta", "", 20).is_empty());
    assert!(index.property_values("brak", "", 20).is_empty());
    assert!(index.property_values("", "", 20).is_empty());
    assert!(index.property_values("status", "", 0).is_empty());
}

#[test]
fn cache_follows_changes() {
    let mut index = VaultIndex::default();
    build(&mut index);
    assert_eq!(key_info(&index.property_keys(), "status").unwrap().count, 4);
    assert_eq!(
        values_of(&index.property_values("status", "", 20)),
        ["w toku=3", "gotowe=1"]
    );
    index.update("Nowa.md", "---\nstatus: gotowe\nźródło: Wikipedia\n---\n");
    assert_eq!(key_info(&index.property_keys(), "status").unwrap().count, 5);
    assert!(key_info(&index.property_keys(), "źródło").is_some());
    assert_eq!(
        values_of(&index.property_values("status", "", 20)),
        ["w toku=3", "gotowe=2"]
    );
    index.remove("Notatka.md");
    assert_eq!(key_info(&index.property_keys(), "status").unwrap().count, 4);
    assert!(key_info(&index.property_keys(), "pusta").is_none());
    assert_eq!(
        values_of(&index.property_values("status", "", 20)),
        ["gotowe=2", "w toku=2"]
    );
    index.rename("Ogród.md", "Sad.md", "---\nStatus: zrobione\n---\n");
    assert_eq!(
        values_of(&index.property_values("status", "", 20)),
        ["w toku=2", "gotowe=1", "zrobione=1"]
    );
    assert_eq!(key_info(&index.property_keys(), "tags").unwrap().count, 1);
}

#[test]
fn empty_index() {
    let index = VaultIndex::default();
    assert!(index.property_keys().is_empty());
    assert!(index.property_values("a", "", 20).is_empty());
}

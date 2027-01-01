//! Pure-Rust macro view, template variable, and `MacroCache` tests (no Luau VM).
//! WASM plugin macro execution is covered in `brulion-wasm-plugins` and
//! `brulion-app-shell/tests/extensions_in_note.rs`.

use brulion_extensions::macros::{
    MAX_MACRO_CHARACTERS, MAX_MACRO_PIECES, MAX_MACROS_PER_PAGE, MacroCache, MacroRequest,
    macro_view_from, variable_text_from,
};
use brulion_extensions::{Reads, Variant, vmap, vtext};
use brulion_markdown::{MacroPieceKind, MacroView, MacroViewState, macro_view_text};

fn reads_of(paths: &[&str], names: &[&str], everything: bool) -> Reads {
    let mut r = Reads::default();
    for p in paths {
        r.paths.insert((*p).to_owned());
    }
    for m in names {
        r.names.insert((*m).to_owned());
    }
    r.everything = everything;
    r
}

#[test]
fn macro_view_formats_scalars_nodes_and_rejects_invalid_values() {
    assert_eq!(
        macro_view_text(&macro_view_from(&vtext("żółw"), true)),
        "żółw"
    );
    assert_eq!(
        macro_view_text(&macro_view_from(&Variant::Double(3.5), true)),
        "3,5"
    );
    assert_eq!(
        macro_view_text(&macro_view_from(&Variant::Double(3.5), false)),
        "3.5"
    );
    assert_eq!(
        macro_view_text(&macro_view_from(&Variant::Bool(true), false)),
        "true"
    );
    assert_eq!(
        macro_view_text(&macro_view_from(&Variant::Double(f64::NAN), false)),
        "—"
    );
    assert!(macro_view_from(&Variant::Null, false).pieces.is_empty());

    let row = vmap([
        ("type", vtext("row")),
        (
            "children",
            Variant::List(vec![
                vmap([("type", vtext("heading")), ("text", vtext("Tytuł\nlinia"))]),
                vmap([
                    ("type", vtext("text")),
                    ("text", vtext("ok")),
                    ("tone", vtext("success")),
                ]),
                vmap([
                    ("type", vtext("text")),
                    ("text", vtext("ciszej")),
                    ("muted", Variant::Bool(true)),
                ]),
                vmap([
                    ("type", vtext("link")),
                    ("page", vtext("Żółw")),
                    ("label", vtext("Otwórz")),
                ]),
            ]),
        ),
    ]);
    let view = macro_view_from(&row, false);
    assert_eq!(view.state, MacroViewState::Ok);
    assert_eq!(view.pieces.len(), 4);
    assert!(view.pieces[0].bold);
    assert_eq!(view.pieces[0].text, "Tytuł linia");
    assert_eq!(view.pieces[1].tone, "success");
    assert_eq!(view.pieces[2].tone, "muted");
    assert_eq!(view.pieces[3].kind, MacroPieceKind::Link);
    assert_eq!(view.pieces[3].page, "Żółw");
    assert_eq!(view.pieces[3].text, "Otwórz");

    // Arbitrary tables and unsupported UI node types produce Error views.
    let bad_table = vmap([("k", vtext("v"))]);
    assert_eq!(
        macro_view_from(&bad_table, false).state,
        MacroViewState::Error
    );
    let bad_node = vmap([("type", vtext("chart"))]);
    let err_view = macro_view_from(&bad_node, false);
    assert_eq!(err_view.state, MacroViewState::Error);
    assert!(err_view.message.contains("chart"), "{}", err_view.message);
}

#[test]
fn macro_view_enforces_piece_character_and_depth_bounds() {
    let too_many_pieces = Variant::List(
        (0..MAX_MACRO_PIECES + 5)
            .map(|i| vtext(i.to_string()))
            .collect(),
    );
    let capped_pieces = macro_view_from(&too_many_pieces, false);
    assert_eq!(capped_pieces.pieces.len(), MAX_MACRO_PIECES);
    assert_eq!(capped_pieces.pieces.last().unwrap().text, "…");

    let long_text = vtext("ż".repeat(MAX_MACRO_CHARACTERS + 50));
    let capped_chars = macro_view_from(&long_text, false);
    let rendered = macro_view_text(&capped_chars);
    assert!(rendered.ends_with('…'), "{rendered}");
    assert_eq!(rendered.chars().count(), MAX_MACRO_CHARACTERS);

    let mut nested = vtext("leaf");
    for _ in 0..10 {
        nested = Variant::List(vec![nested]);
    }
    let deep = macro_view_from(&nested, false);
    assert_eq!(deep.state, MacroViewState::Error);
    assert!(deep.message.contains("deeply"), "{}", deep.message);
}

#[test]
fn variable_text_formats_scalars_and_rejects_complex_values() {
    assert_eq!(
        variable_text_from(&Variant::Null, true),
        Some(String::new())
    );
    assert_eq!(
        variable_text_from(&Variant::Double(12.25), true),
        Some("12,25".into())
    );
    assert_eq!(
        variable_text_from(&Variant::Double(12.25), false),
        Some("12.25".into())
    );
    assert_eq!(
        variable_text_from(&Variant::Bool(false), false),
        Some("false".into())
    );
    assert_eq!(variable_text_from(&Variant::List(vec![]), false), None);
    assert_eq!(
        variable_text_from(&vmap([("type", vtext("text"))]), false),
        None
    );
}

#[test]
fn cache() {
    let mut cache = MacroCache::default();
    let home = MacroRequest {
        extension: "g".into(),
        name: "pierwsza".into(),
        arguments: "Dom".into(),
        path: "journals/2026-11-20.md".into(),
    };
    let fresh = MacroRequest {
        extension: "g".into(),
        name: "pierwsza".into(),
        arguments: "Nowa".into(),
        path: "journals/2026-11-20.md".into(),
    };
    let record = MacroRequest {
        extension: "g".into(),
        name: "rekord".into(),
        arguments: "Przysiad".into(),
        path: "Inna.md".into(),
    };
    let home_key = MacroCache::key_of(&home);
    let fresh_key = MacroCache::key_of(&fresh);
    let record_key = MacroCache::key_of(&record);
    assert!(cache.needs_run(&home_key));
    assert!(cache.view(&home_key).is_none());
    assert!(cache.ask(&home_key, &home, 10));
    assert!(cache.ask(&fresh_key, &fresh, 11));
    assert!(cache.ask(&record_key, &record, 12));
    // The latest asked first.
    assert_eq!(
        cache.pending(0),
        vec![record_key.clone(), fresh_key.clone(), home_key.clone()]
    );
    let store_text = |cache: &mut MacroCache, key: &str, value: &str, reads: Reads| {
        let view: MacroView = macro_view_from(&vtext(value), false);
        cache.store(key, view, reads, false, 20)
    };
    assert!(store_text(
        &mut cache,
        &home_key,
        "Pierwsza linia domu",
        reads_of(&["Dom.md"], &[], false)
    ));
    assert!(store_text(
        &mut cache,
        &fresh_key,
        "Brak",
        reads_of(&[], &["nowa"], false)
    ));
    assert!(store_text(
        &mut cache,
        &record_key,
        "100 kg",
        reads_of(&[], &[], true)
    ));
    assert!(!cache.needs_run(&home_key));
    assert_eq!(
        macro_view_text(&cache.view(&home_key).unwrap()),
        "Pierwsza linia domu"
    );
    assert!(cache.pending(0).is_empty());
    // Another note changed: only the macro that reads everything goes stale.
    assert_eq!(cache.notes_changed(&["Ogród.md".into()]), vec![record_key]);
    // Dom.md changed: the macro reading it.
    assert_eq!(
        cache.notes_changed(&["Dom.md".into()]),
        vec![home_key.clone()]
    );
    assert!(cache.needs_run(&home_key));
    // While stale it still shows its old value.
    assert_eq!(
        macro_view_text(&cache.view(&home_key).unwrap()),
        "Pierwsza linia domu"
    );
    assert!(store_text(
        &mut cache,
        &home_key,
        "Nowa pierwsza",
        reads_of(&["Dom.md"], &[], false)
    ));
    assert_eq!(
        macro_view_text(&cache.view(&home_key).unwrap()),
        "Nowa pierwsza"
    );
    // The same again: no change to show.
    assert!(!store_text(
        &mut cache,
        &home_key,
        "Nowa pierwsza",
        reads_of(&["Dom.md"], &[], false)
    ));
    // A page of the name the macro looked for is made: it goes stale.
    assert_eq!(
        cache.notes_changed(&["Projekty/Nowa.md".into()]),
        vec![fresh_key]
    );
    // The extension loads again: all of its macros.
    assert_eq!(cache.extension_changed("g").len(), 3);
    assert!(cache.extension_changed("inne").is_empty());
    // Timeouts: given up on after two in a row, until the extension changes.
    cache.count_timeout(&home_key);
    cache.count_timeout(&home_key);
    assert!(!cache.needs_run(&home_key));
    assert!(!cache.pending(0).contains(&home_key));
    cache.extension_changed("g");
    assert!(cache.needs_run(&home_key));
    // The keys of a note; old entries go.
    assert_eq!(cache.keys_of("journals/2026-11-20.md").len(), 2);
    cache.ask(&home_key, &home, 1000);
    cache.prune(500, 1000);
    assert_eq!(cache.size(), 1);
    assert!(cache.contains(&home_key));
}

#[test]
fn per_page_bound() {
    let mut cache = MacroCache::default();
    for i in 0..MAX_MACROS_PER_PAGE {
        let r = MacroRequest {
            extension: "g".into(),
            name: "liczba".into(),
            arguments: i.to_string(),
            path: "Długa.md".into(),
        };
        assert!(cache.ask(&MacroCache::key_of(&r), &r, i as i64));
    }
    let over = MacroRequest {
        extension: "g".into(),
        name: "liczba".into(),
        arguments: "jeszcze".into(),
        path: "Długa.md".into(),
    };
    assert!(!cache.ask(&MacroCache::key_of(&over), &over, 1));
    let elsewhere = MacroRequest {
        extension: "g".into(),
        name: "liczba".into(),
        arguments: "jeszcze".into(),
        path: "Inna.md".into(),
    };
    assert!(cache.ask(&MacroCache::key_of(&elsewhere), &elsewhere, 1));
    cache.prune(0, 50);
    assert_eq!(cache.size(), 50);
}

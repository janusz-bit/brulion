//! Property tests across navigation, tabs, shortcuts/keys, fuzzy matching, folder choices,
//! ViewKeeper, and FolderTreeModel.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::{Rc, Weak};

use brulion_app_navigation::{
    FakeFolderTreeHost, FolderChoiceTexts, FolderTreeModel, ROUTE_VIEWS, Route, RouteHistory,
    ShortcutAction, ShortcutMap, TabSet, Value, ViewKeeper, ViewLoader, folder_choices,
    fuzzy_match, normalize_route, route_page, route_view, same_route, shortcut_keys,
};
use proptest::prelude::*;

fn arb_view_route() -> impl Strategy<Value = Route> {
    prop_oneof![
        (0..ROUTE_VIEWS.len()).prop_map(|i| {
            let v = ROUTE_VIEWS[i];
            match v {
                "page" | "history" | "drawing" | "canvas" => {
                    let mut r = route_view(v);
                    r.insert("path".to_owned(), Value::from(format!("Strona_{i}.md")));
                    r
                }
                "journal" => {
                    let mut r = route_view("journal");
                    r.insert("date".to_owned(), Value::from("2026-10-14"));
                    r
                }
                _ => route_view(v),
            }
        }),
        "[a-zA-Z0-9_/żółćąęśźń ]{1,20}".prop_map(|p| route_page(format!("{p}.md"))),
    ]
}

#[derive(Default)]
struct DummyLoader {
    kept: bool,
}

impl ViewLoader for DummyLoader {
    fn set_kept(&mut self, kept: bool) {
        self.kept = kept;
    }
}

proptest! {
    #[test]
    fn normalize_route_is_idempotent(r in arb_view_route()) {
        let once = normalize_route(&r);
        let twice = normalize_route(&once);
        prop_assert_eq!(once, twice);
    }

    #[test]
    fn route_history_respects_max_depth_and_back_forward_roundtrip(
        routes in prop::collection::vec(arb_view_route(), 1..150)
    ) {
        let mut h = RouteHistory::default();
        for r in &routes {
            h.navigate(r);
            prop_assert!(h.back_depth() <= RouteHistory::MAX_DEPTH);
            prop_assert!(!h.can_go_forward());
        }
        let end_current = h.current().clone();
        let depth = h.back_depth();
        for _ in 0..depth {
            prop_assert!(h.back());
        }
        prop_assert!(!h.can_go_back());
        prop_assert_eq!(h.forward_depth(), depth);
        for _ in 0..depth {
            prop_assert!(h.forward());
        }
        prop_assert!(!h.can_go_forward());
        prop_assert!(same_route(h.current(), &end_current));
    }

    #[test]
    fn tabset_invariants_and_save_restore_roundtrip(
        ops in prop::collection::vec(0_u8..12, 1..80),
        pages in prop::collection::vec("[a-zA-Z0-9żółć]{1,8}", 1..20),
    ) {
        let mut tabs = TabSet::default();
        for (step, op) in ops.into_iter().enumerate() {
            let page = route_page(format!("{}.md", pages[step % pages.len()]));
            match op {
                0 => { tabs.open(&page, true); }
                1 => { tabs.open(&page, false); }
                2 => { tabs.navigate(0, &page); }
                3 => { tabs.back(0); }
                4 => { tabs.forward(0); }
                5 => { tabs.split(0); }
                6 => { tabs.close_split(); }
                7 => { tabs.open_window(&page); }
                8 => {
                    let id = tabs.active();
                    tabs.close(id);
                }
                9 => {
                    let id = tabs.neighbour(1);
                    tabs.select(id);
                }
                10 => {
                    let id = tabs.main_tab();
                    tabs.detach(id);
                }
                _ => {
                    if let Some(&w) = tabs.windows().first() {
                        tabs.attach(w);
                    }
                }
            }
            // Core invariants must always hold.
            prop_assert!(!tabs.bar().is_empty());
            prop_assert!(tabs.len() <= TabSet::MAX_TABS);
            prop_assert!(tabs.index_of(tabs.main_tab()).is_some());
            prop_assert!(tabs.contains(tabs.active()));
            if tabs.split_tab() != 0 {
                prop_assert!(tabs.index_of(tabs.split_tab()).is_some());
                prop_assert_ne!(tabs.split_tab(), tabs.main_tab());
            }
        }

        let bytes = tabs.save();
        let mut restored = TabSet::default();
        prop_assert!(restored.restore(&bytes));
        prop_assert_eq!(restored.bar().len(), tabs.len());
        prop_assert!(restored.windows().is_empty());
        let again_bytes = restored.save();
        let mut restored2 = TabSet::default();
        prop_assert!(restored2.restore(&again_bytes));
        prop_assert_eq!(restored2.save(), again_bytes);
    }

    #[test]
    fn shortcut_normalize_is_idempotent_and_never_panics(s in "\\PC{0,32}") {
        let n = ShortcutMap::normalize(&s);
        if !n.is_empty() {
            prop_assert_eq!(ShortcutMap::normalize(&n), n.clone());
            // shortcut_keys never panics and returns non-empty caps for any valid chord.
            prop_assert!(!shortcut_keys(&n).is_empty());
        }
    }

    #[test]
    fn shortcut_map_effective_sequences_are_unique_per_scope(
        custom in prop::collection::vec(
            (0_usize..6, prop_oneof![
                Just("Ctrl+Alt+J"),
                Just("Ctrl+Alt+K"),
                Just("Ctrl+Alt+U"),
                Just("F9"),
                Just("Ctrl+Shift+Y"),
                Just(""),
            ]),
            0..20
        )
    ) {
        let mut map = ShortcutMap::default();
        let actions = vec![
            ShortcutAction::new("a", "A", "Ctrl+J"),
            ShortcutAction::new("b", "B", "Ctrl+K"),
            ShortcutAction::new("c", "C", ""),
            ShortcutAction::new("d", "D", "F8"),
            ShortcutAction::new("e", "E", "Ctrl+O").with_scope("code"),
            ShortcutAction::new("f", "F", "Ctrl+D").with_scope("code"),
        ];
        map.set_actions(actions.clone());
        for (idx, seq) in custom {
            let id = &actions[idx].id;
            if seq.is_empty() {
                map.clear(id);
            } else {
                let _ = map.assign(id, seq, true);
            }
            let mut seen = HashSet::new();
            for b in map.bindings() {
                prop_assert!(seen.insert((b.scope, b.sequence)));
            }
        }
    }

    #[test]
    fn fuzzy_match_positions_are_sorted_unique_char_boundaries(
        query in "[a-zA-Z0-9 ąćęłńóśźżĄĆĘŁŃÓŚŹŻ]{0,12}",
        text in "[a-zA-Z0-9 /_-ąćęłńóśźżĄĆĘŁŃÓŚŹŻ]{0,64}",
    ) {
        let m = fuzzy_match(&query, &text);
        for &pos in &m.positions {
            prop_assert!(pos < text.len());
            prop_assert!(text.is_char_boundary(pos));
        }
        for pair in m.positions.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }
    }

    #[test]
    fn folder_choices_never_includes_own_or_descendants(
        folders in prop::collection::vec("[A-Za-ząćęłńóśźż]{1,6}(/[A-Za-ząćęłńóśźż]{1,6}){0,2}", 0..20),
        query in "[A-Za-z/ ąćęłńóśźż]{0,16}",
        own_idx in prop::option::of(0_usize..20),
    ) {
        let own = own_idx
            .and_then(|i| folders.get(i))
            .map(String::as_str)
            .unwrap_or("");
        let texts = FolderChoiceTexts {
            root_name: "Notebook root".to_owned(),
            new_folder: "New folder “%1”".to_owned(),
            create_subtitle: "Create it".to_owned(),
        };
        let rows = folder_choices(&folders, &query, own, "", true, &texts);
        if !own.is_empty() {
            let prefix = format!("{own}/");
            for r in &rows {
                if !r.create {
                    prop_assert_ne!(r.folder.as_str(), own);
                    prop_assert!(!r.folder.starts_with(&prefix));
                }
            }
        }
    }

    #[test]
    fn view_keeper_never_exceeds_limit_and_shown_is_not_hidden(
        limit in 0_i32..5,
        seq in prop::collection::vec(0_usize..6, 1..40),
    ) {
        let keys = ["journals", "tasks", "calendar", "allPages", "search", ""];
        let mut keeper = ViewKeeper::new();
        keeper.set_limit(limit);
        let mut holders = Vec::new();
        for &k in &keys[..5] {
            let loader = Rc::new(RefCell::new(DummyLoader::default()));
            let weak: Weak<RefCell<dyn ViewLoader>> = Rc::downgrade(&loader) as _;
            keeper.add(k, weak);
            holders.push(loader);
        }
        for idx in seq {
            let k = keys[idx];
            if idx < 5 {
                holders[idx].borrow_mut().kept = true;
            }
            keeper.show(k);
            prop_assert!(keeper.hidden().len() <= limit as usize);
            if !k.is_empty() {
                prop_assert!(!keeper.hidden().iter().any(|h| h == k));
            }
            let uniq: HashSet<&String> = keeper.hidden().iter().collect();
            prop_assert_eq!(uniq.len(), keeper.hidden().len());
        }
    }

    #[test]
    fn folder_tree_matches_fresh_build_after_edits(
        initial in prop::collection::vec("[A-Za-z0-9ąćęłńóśźż]{1,5}(/[A-Za-z0-9ąćęłńóśźż]{1,5}){0,2}", 1..15),
        extra in prop::collection::vec("[A-Za-z0-9ąćęłńóśźż]{1,5}(/[A-Za-z0-9ąćęłńóśźż]{1,5}){0,2}", 1..10),
    ) {
        let mut host = FakeFolderTreeHost::new();
        for p in &initial {
            host.add_file(&format!("{p}.md"));
        }
        let mut model = FolderTreeModel::new();
        model.on_open_changed(&mut host);
        for p in &initial {
            let _ = model.reveal(&mut host, &format!("{p}.md"));
        }
        for p in &extra {
            host.add_file(&format!("{p}.md"));
        }
        model.refresh(&mut host);

        let mut fresh = FolderTreeModel::new();
        fresh.on_open_changed(&mut host);
        let actual: Vec<String> = (0..model.count())
            .map(|i| model.path_at(i).unwrap().to_owned())
            .collect();
        let expected: Vec<String> = (0..fresh.count())
            .map(|i| fresh.path_at(i).unwrap().to_owned())
            .collect();
        prop_assert_eq!(actual, expected);
    }
}

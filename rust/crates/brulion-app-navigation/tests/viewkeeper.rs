//! All 11 test functions and `_data` rows ported from `tests/app/shell/tst_viewkeeper.cpp`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use brulion_app_navigation::{Route, Value, ViewKeeper, ViewKeeperEvent, ViewLoader};

#[derive(Default)]
struct FakeLoader {
    kept: bool,
    state: Option<Route>,
}

impl ViewLoader for FakeLoader {
    fn set_kept(&mut self, kept: bool) {
        self.kept = kept;
    }

    fn view_state(&self) -> Option<Route> {
        self.state.clone()
    }
}

struct Loaders {
    by_key: HashMap<String, Rc<RefCell<FakeLoader>>>,
}

impl Loaders {
    fn new(keeper: &mut ViewKeeper) -> Self {
        let mut by_key = HashMap::new();
        for key in ["journals", "allPages", "search", "tasks", "calendar"] {
            let loader = Rc::new(RefCell::new(FakeLoader::default()));
            let weak: Weak<RefCell<dyn ViewLoader>> = Rc::downgrade(&loader) as _;
            keeper.add(key, weak);
            by_key.insert(key.to_owned(), loader);
        }
        Self { by_key }
    }

    fn show(&self, keeper: &mut ViewKeeper, key: &str) {
        if let Some(loader) = self.by_key.get(key) {
            loader.borrow_mut().kept = true;
        }
        keeper.show(key);
    }

    fn kept(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .by_key
            .iter()
            .filter(|(_, l)| l.borrow().kept)
            .map(|(k, _)| k.clone())
            .collect();
        out.sort();
        out
    }
}

fn let_go_events(events: &[ViewKeeperEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match e {
            ViewKeeperEvent::LetGo(k) => Some(k.clone()),
            _ => None,
        })
        .collect()
}

fn hidden_changed_count(events: &[ViewKeeperEvent]) -> usize {
    events
        .iter()
        .filter(|e| matches!(e, ViewKeeperEvent::HiddenChanged))
        .count()
}

#[test]
fn keeps_all_by_default() {
    let mut keeper = ViewKeeper::new();
    assert_eq!(keeper.limit(), -1);
    assert_eq!(keeper.idle_ms(), 0);
    let loaders = Loaders::new(&mut keeper);
    for key in ["journals", "tasks", "calendar", "allPages", "search"] {
        loaders.show(&mut keeper, key);
    }
    assert_eq!(
        keeper.hidden(),
        &["allPages", "calendar", "tasks", "journals"]
    );
    assert_eq!(loaders.kept().len(), 5);
}

#[test]
fn the_most_recently_shown_stay() {
    let mut keeper = ViewKeeper::new();
    keeper.set_limit(2);
    let loaders = Loaders::new(&mut keeper);
    keeper.take_events();

    loaders.show(&mut keeper, "journals");
    assert!(keeper.hidden().is_empty());
    loaders.show(&mut keeper, "tasks");
    loaders.show(&mut keeper, "calendar");
    assert_eq!(keeper.hidden(), &["tasks", "journals"]);
    assert!(let_go_events(&keeper.take_events()).is_empty());

    // A third hidden one: the one shown longest ago goes.
    loaders.show(&mut keeper, "search");
    assert_eq!(keeper.hidden(), &["calendar", "tasks"]);
    assert_eq!(let_go_events(&keeper.take_events()), vec!["journals"]);
    assert_eq!(loaders.kept(), vec!["calendar", "search", "tasks"]);

    // Going back to a hidden one takes it out of the hidden ones; the one left joins them.
    loaders.show(&mut keeper, "tasks");
    assert_eq!(keeper.hidden(), &["search", "calendar"]);
    assert!(let_go_events(&keeper.take_events()).is_empty());

    // Back and forth between two views never lets go of either.
    for i in 0..6 {
        loaders.show(&mut keeper, if i % 2 == 1 { "tasks" } else { "search" });
    }
    assert!(let_go_events(&keeper.take_events()).is_empty());
    assert_eq!(loaders.kept(), vec!["calendar", "search", "tasks"]);
}

#[test]
fn a_view_that_is_not_kept_hides_the_shown_one() {
    let mut keeper = ViewKeeper::new();
    keeper.set_limit(1);
    let loaders = Loaders::new(&mut keeper);

    loaders.show(&mut keeper, "journals");
    loaders.show(&mut keeper, "");
    assert_eq!(keeper.hidden(), &["journals"]);

    loaders.show(&mut keeper, "tasks");
    loaders.show(&mut keeper, "page"); // unknown key is none of the kept views
    assert_eq!(keeper.hidden(), &["tasks"]);
    assert_eq!(loaders.kept(), vec!["tasks"]);

    // The same view again changes nothing.
    loaders.show(&mut keeper, "page");
    assert_eq!(keeper.hidden(), &["tasks"]);
}

#[test]
fn limits_rows() {
    let rows: &[(&str, i32, &[&str])] = &[
        ("none", 0, &[]),
        ("one", 1, &["calendar"]),
        ("three", 3, &["calendar", "tasks", "journals"]),
        ("all", -1, &["calendar", "tasks", "journals"]),
    ];
    for &(name, limit, expected_hidden) in rows {
        let mut keeper = ViewKeeper::new();
        keeper.set_limit(limit);
        let loaders = Loaders::new(&mut keeper);
        for key in ["journals", "tasks", "calendar", "search"] {
            loaders.show(&mut keeper, key);
        }
        assert_eq!(keeper.hidden(), expected_hidden, "row: {name}");
        assert_eq!(
            loaders.kept().len(),
            expected_hidden.len() + 1,
            "row: {name}"
        );
    }
}

#[test]
fn a_lower_limit_lets_go_at_once() {
    let mut keeper = ViewKeeper::new();
    let loaders = Loaders::new(&mut keeper);
    for key in ["journals", "tasks", "calendar", "search"] {
        loaders.show(&mut keeper, key);
    }
    keeper.take_events();
    keeper.set_limit(1);
    let events = keeper.take_events();
    assert_eq!(keeper.hidden(), &["calendar"]);
    assert_eq!(loaders.kept(), vec!["calendar", "search"]);
    assert_eq!(hidden_changed_count(&events), 1);
}

#[test]
fn built_ahead() {
    let mut keeper = ViewKeeper::new();
    keeper.set_limit(2);
    let loaders = Loaders::new(&mut keeper);
    loaders.show(&mut keeper, "journals");
    loaders.by_key["tasks"].borrow_mut().kept = true;
    keeper.built("tasks");
    assert_eq!(keeper.hidden(), &["tasks"]);
    keeper.built("tasks"); // again: nothing
    keeper.built("journals"); // the one shown: nothing
    keeper.built("nothing");
    assert_eq!(keeper.hidden(), &["tasks"]);

    keeper.take_events();
    loaders.show(&mut keeper, "tasks");
    assert!(let_go_events(&keeper.take_events()).is_empty());
    assert_eq!(keeper.hidden(), &["journals"]);
}

#[test]
fn idle_timer() {
    let mut keeper = ViewKeeper::new();
    keeper.set_idle_ms(120);
    let loaders = Loaders::new(&mut keeper);
    keeper.take_events();

    loaders.show(&mut keeper, "journals");
    assert!(!keeper.idle_timer_active()); // no hidden views yet
    loaders.show(&mut keeper, "tasks");
    assert_eq!(keeper.idle_timer_ms(), Some(120));
    let gen1 = keeper.idle_timer_generation();

    loaders.show(&mut keeper, "calendar");
    let gen2 = keeper.idle_timer_generation();
    assert!(gen2 > gen1);

    // Switching views restarts the idle timer every time without letting go.
    loaders.show(&mut keeper, "tasks");
    let gen3 = keeper.idle_timer_generation();
    assert!(gen3 > gen2);
    loaders.show(&mut keeper, "calendar");
    let gen4 = keeper.idle_timer_generation();
    assert!(gen4 > gen3);
    assert!(let_go_events(&keeper.take_events()).is_empty());

    // When the host fires the idle timer, hidden views go and the shown one stays.
    keeper.fire_idle_timer();
    assert_eq!(let_go_events(&keeper.take_events()).len(), 2);
    assert!(keeper.hidden().is_empty());
    assert!(!keeper.idle_timer_active());
    assert_eq!(loaders.kept(), vec!["calendar"]);

    // Shown again later, the previous view joins hidden and the timer restarts.
    loaders.show(&mut keeper, "tasks");
    assert_eq!(keeper.hidden(), &["calendar"]);
    assert!(keeper.idle_timer_active());
    keeper.fire_idle_timer();
    assert_eq!(let_go_events(&keeper.take_events()), vec!["calendar"]);
    assert_eq!(loaders.kept(), vec!["tasks"]);
}

#[test]
fn let_go_hidden() {
    let mut keeper = ViewKeeper::new();
    let loaders = Loaders::new(&mut keeper);
    for key in ["journals", "tasks", "calendar"] {
        loaders.show(&mut keeper, key);
    }
    keeper.take_events();
    keeper.let_go_hidden();
    let events = keeper.take_events();
    assert_eq!(let_go_events(&events).len(), 2);
    assert_eq!(hidden_changed_count(&events), 1);
    assert!(keeper.hidden().is_empty());
    assert_eq!(loaders.kept(), vec!["calendar"]);

    // Nothing hidden: nothing happens.
    keeper.let_go_hidden();
    assert!(keeper.take_events().is_empty());
}

#[test]
fn a_view_let_go_keeps_where_it_was_scrolled() {
    let mut keeper = ViewKeeper::new();
    keeper.set_limit(1);
    let loaders = Loaders::new(&mut keeper);

    let mut saved = Route::new();
    saved.insert("row".to_owned(), Value::Int(240));
    saved.insert("offset".to_owned(), Value::Int(12));
    loaders.by_key["tasks"].borrow_mut().state = Some(saved.clone());

    loaders.show(&mut keeper, "tasks");
    loaders.show(&mut keeper, "search");
    assert!(keeper.take_state("tasks").is_empty()); // still kept

    loaders.show(&mut keeper, "calendar"); // over limit: tasks goes
    assert!(!loaders.by_key["tasks"].borrow().kept);
    assert!(keeper.has_state("tasks"));
    assert_eq!(keeper.take_state("tasks"), saved);
    assert!(!keeper.has_state("tasks"));
    assert!(keeper.take_state("tasks").is_empty());
    assert!(keeper.take_state("search").is_empty());
}

#[test]
fn clear() {
    let mut keeper = ViewKeeper::new();
    keeper.set_limit(2);
    let loaders = Loaders::new(&mut keeper);
    for key in ["journals", "tasks", "calendar"] {
        loaders.show(&mut keeper, key);
    }
    keeper.take_events();
    keeper.clear();
    let events = keeper.take_events();
    assert!(keeper.hidden().is_empty());
    assert!(let_go_events(&events).is_empty());

    // The view shown before clear is no longer "the one shown before".
    loaders.show(&mut keeper, "search");
    assert!(keeper.hidden().is_empty());
}

#[test]
fn a_loader_that_is_gone() {
    let mut keeper = ViewKeeper::new();
    keeper.set_limit(0);
    let first = Rc::new(RefCell::new(FakeLoader::default()));
    let second = Rc::new(RefCell::new(FakeLoader::default()));
    let w1: Weak<RefCell<dyn ViewLoader>> = Rc::downgrade(&first) as _;
    let w2: Weak<RefCell<dyn ViewLoader>> = Rc::downgrade(&second) as _;
    let dead: Weak<RefCell<dyn ViewLoader>> = Weak::<RefCell<FakeLoader>>::new();
    keeper.add("tasks", w1);
    keeper.add("calendar", w2.clone());
    keeper.add("", w2);
    keeper.add("none", dead);

    keeper.show("tasks");
    drop(first);
    keeper.show("calendar"); // lets go of "tasks", whose loader is gone
    assert!(keeper.hidden().is_empty());
}

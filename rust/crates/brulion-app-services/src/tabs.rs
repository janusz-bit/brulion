//! Tabs of the main window, its split view, and detached windows (`src/app/shell/tabs.{h,cpp}`).
//!
//! Pure model: every tab owns a [`RouteHistory`] and per-route `view_state` (dropped whenever the
//! route changes). Invariants:
//! - the bar is never empty (closing the last tab opens a fresh one at home);
//! - `main_tab` is always a bar tab;
//! - `split_tab` is `0` or another bar tab distinct from `main_tab`;
//! - `active` is `main_tab`, `split_tab`, or a windowed tab.

use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};

use crate::navigation::{Route, RouteHistory, home_route, normalize_route, same_route};

/// One tab in the bar or in its own window.
#[derive(Debug, Clone, PartialEq)]
pub struct Tab {
    pub id: i32,
    pub history: RouteHistory,
    /// Where its view was scrolled for the current route (dropped whenever the route changes).
    pub view_state: Object,
    /// Shown in a window of its own instead of the main window's bar.
    pub windowed: bool,
}

/// The main window's tab bar, split pane, and detached windows.
#[derive(Debug, Clone, PartialEq)]
pub struct TabSet {
    home: Route,
    bar: Vec<Tab>,
    windows: Vec<Tab>,
    next_id: i32,
    main: i32,
    split: i32,
    split_focused: bool,
    active: i32,
}

fn routes_json(routes: &[Route], count: usize) -> Value {
    let start = routes.len().saturating_sub(count);
    Value::Array(routes[start..].iter().cloned().map(Value::Object).collect())
}

fn routes_from(value: &Value, count: usize) -> Vec<Route> {
    let Some(array) = value.as_array() else {
        return Vec::new();
    };
    let mut out: Vec<Route> = array
        .iter()
        .filter_map(|v| v.as_object().cloned())
        .collect();
    if out.len() > count {
        let drop = out.len() - count;
        out.drain(..drop);
    }
    out
}

fn index_in(tabs: &[Tab], id: i32) -> Option<usize> {
    tabs.iter().position(|t| t.id == id)
}

fn route_changed(tab: &mut Tab, changed: bool) -> bool {
    if changed {
        tab.view_state = Object::new();
    }
    changed
}

impl TabSet {
    /// Maximum tabs open at once (bar + detached windows).
    pub const MAX_TABS: usize = 100;
    /// Back/forward entries preserved per side across restarts.
    pub const SAVED_DEPTH: usize = 20;

    pub fn new(home: Route) -> Self {
        let normalized = if home.is_empty() {
            home_route()
        } else {
            let n = normalize_route(&home);
            if n.is_empty() { home_route() } else { n }
        };
        let mut set = Self {
            home: normalized,
            bar: Vec::new(),
            windows: Vec::new(),
            next_id: 1,
            main: 0,
            split: 0,
            split_focused: false,
            active: 0,
        };
        set.reset();
        set
    }

    pub fn home(&self) -> &Route {
        &self.home
    }

    pub fn bar(&self) -> Vec<i32> {
        self.bar.iter().map(|t| t.id).collect()
    }

    pub fn windows(&self) -> Vec<i32> {
        self.windows.iter().map(|t| t.id).collect()
    }

    pub fn size(&self) -> usize {
        self.bar.len() + self.windows.len()
    }

    pub fn contains(&self, id: i32) -> bool {
        self.tab(id).is_some()
    }

    pub fn tab(&self, id: i32) -> Option<&Tab> {
        self.bar
            .iter()
            .find(|t| t.id == id)
            .or_else(|| self.windows.iter().find(|t| t.id == id))
    }

    /// Position in the bar, or `None` if absent or windowed.
    pub fn index_of(&self, id: i32) -> Option<usize> {
        index_in(&self.bar, id)
    }

    pub fn active(&self) -> i32 {
        self.active
    }

    pub fn main_tab(&self) -> i32 {
        self.main
    }

    pub fn split_tab(&self) -> i32 {
        self.split
    }

    pub fn split_focused(&self) -> bool {
        self.split != 0 && self.split_focused
    }

    pub fn focused_bar_tab(&self) -> i32 {
        if self.split_focused() {
            self.split
        } else {
            self.main
        }
    }

    pub fn route(&self, id: i32) -> Route {
        self.tab(id)
            .map(|t| t.history.current().clone())
            .unwrap_or_default()
    }

    pub fn history(&self, id: i32) -> Option<&RouteHistory> {
        let target = if id == 0 { self.active } else { id };
        self.tab(target).map(|t| &t.history)
    }

    fn find_mut(&mut self, id: i32) -> Option<&mut Tab> {
        let target = if id == 0 { self.active } else { id };
        if let Some(at) = index_in(&self.bar, target) {
            return Some(&mut self.bar[at]);
        }
        if let Some(at) = index_in(&self.windows, target) {
            return Some(&mut self.windows[at]);
        }
        None
    }

    // ---- One tab's navigation (id 0 = active tab) ----------------------------------------------

    pub fn navigate(&mut self, id: i32, route: &Route) -> bool {
        let Some(tab) = self.find_mut(id) else {
            return false;
        };
        let changed = tab.history.navigate(route);
        route_changed(tab, changed)
    }

    pub fn replace(&mut self, id: i32, route: &Route) -> bool {
        let Some(tab) = self.find_mut(id) else {
            return false;
        };
        let before = tab.history.current().clone();
        tab.history.replace(route) && !same_route(&before, tab.history.current())
    }

    pub fn back(&mut self, id: i32) -> bool {
        let Some(tab) = self.find_mut(id) else {
            return false;
        };
        let changed = tab.history.back();
        route_changed(tab, changed)
    }

    pub fn forward(&mut self, id: i32) -> bool {
        let Some(tab) = self.find_mut(id) else {
            return false;
        };
        let changed = tab.history.forward();
        route_changed(tab, changed)
    }

    pub fn go_home(&mut self, id: i32) -> bool {
        let home = self.home.clone();
        self.navigate(id, &home)
    }

    pub fn set_view_state(&mut self, id: i32, state: Object) -> bool {
        let Some(tab) = self.find_mut(id) else {
            return false;
        };
        if tab.view_state == state {
            return false;
        }
        tab.view_state = state;
        true
    }

    // ---- Tabs ----------------------------------------------------------------------------------

    fn make_tab(&mut self, route: &Route, windowed: bool) -> Tab {
        let id = self.next_id;
        self.next_id += 1;
        let mut history = RouteHistory::new(self.home.clone());
        history.replace(route);
        Tab {
            id,
            history,
            view_state: Object::new(),
            windowed,
        }
    }

    fn insert_position(&self) -> usize {
        self.index_of(self.focused_bar_tab())
            .map_or(self.bar.len(), |at| at + 1)
    }

    /// Open a new bar tab showing `route` (or home when empty/invalid). Returns its id, or `0`
    /// when [`Self::MAX_TABS`] are already open.
    pub fn open(&mut self, route: &Route, select_new: bool) -> i32 {
        if self.size() >= Self::MAX_TABS {
            return 0;
        }
        let tab = self.make_tab(route, false);
        let id = tab.id;
        let at = self.insert_position();
        self.bar.insert(at, tab);
        if select_new {
            self.select(id);
        }
        id
    }

    /// Open a new detached window tab. Returns its id, or `0` when [`Self::MAX_TABS`] are open.
    pub fn open_window(&mut self, route: &Route) -> i32 {
        if self.size() >= Self::MAX_TABS {
            return 0;
        }
        let tab = self.make_tab(route, true);
        let id = tab.id;
        self.windows.push(tab);
        self.active = id;
        id
    }

    pub fn select(&mut self, id: i32) -> bool {
        let Some(windowed) = self.tab(id).map(|t| t.windowed) else {
            return false;
        };
        let mut changed = self.active != id;
        if windowed {
            self.active = id;
            return changed;
        }
        if id == self.split {
            changed |= !self.split_focused;
            self.split_focused = true;
        } else if id == self.main {
            changed |= self.split_focused;
            self.split_focused = false;
        } else {
            if self.split_focused() {
                self.split = id;
            } else {
                self.main = id;
            }
            changed = true;
        }
        self.active = id;
        changed
    }

    /// Select the bar tab at `index`; negative or out-of-range selects the last bar tab (`Ctrl+9`).
    pub fn select_index(&mut self, index: i32) -> bool {
        if self.bar.is_empty() {
            return false;
        }
        let pos = if index < 0 || (index as usize) >= self.bar.len() {
            self.bar.len() - 1
        } else {
            index as usize
        };
        let id = self.bar[pos].id;
        self.select(id)
    }

    /// Bar tab `step` places from the focused one (wrapping around; `0` if bar is empty).
    pub fn neighbour(&self, step: i32) -> i32 {
        let n = self.bar.len() as i32;
        if n == 0 {
            return 0;
        }
        let at = self.index_of(self.focused_bar_tab()).unwrap_or(0) as i32;
        let to = ((at + step) % n + n) % n;
        self.bar[to as usize].id
    }

    fn bar_tab_left(&mut self, id: i32, index: usize) {
        if self.bar.is_empty() {
            let home = self.home.clone();
            let fresh = self.make_tab(&home, false);
            self.main = fresh.id;
            self.bar.push(fresh);
            self.split = 0;
            self.split_focused = false;
        } else if id == self.split {
            self.split = 0;
            self.split_focused = false;
        } else if id == self.main {
            let mut next = 0;
            let len = self.bar.len() as isize;
            let idx = index as isize;
            for d in 0..=len {
                if next != 0 {
                    break;
                }
                for candidate in [idx + d, idx - 1 - d] {
                    if next == 0
                        && (0..len).contains(&candidate)
                        && self.bar[candidate as usize].id != self.split
                    {
                        next = self.bar[candidate as usize].id;
                    }
                }
            }
            if next != 0 {
                self.main = next;
            } else {
                self.main = self.split;
                self.split = 0;
                self.split_focused = false;
            }
        }
        if self.active == id || !self.contains(self.active) {
            self.active = self.focused_bar_tab();
        }
    }

    pub fn close(&mut self, id: i32) -> bool {
        if let Some(win) = index_in(&self.windows, id) {
            self.windows.remove(win);
            if self.active == id {
                self.active = self.focused_bar_tab();
            }
            return true;
        }
        let Some(index) = self.index_of(id) else {
            return false;
        };
        self.bar.remove(index);
        self.bar_tab_left(id, index);
        true
    }

    pub fn close_others(&mut self, id: i32) -> bool {
        let Some(index) = self.index_of(id) else {
            return false;
        };
        if self.bar.len() == 1 && self.split == 0 {
            return false;
        }
        let kept = self.bar.swap_remove(index);
        self.bar.clear();
        self.bar.push(kept);
        self.main = id;
        self.split = 0;
        self.split_focused = false;
        if self.tab(self.active).is_none_or(|t| !t.windowed) {
            self.active = id;
        }
        true
    }

    pub fn move_tab(&mut self, from: usize, to: usize) -> bool {
        if from >= self.bar.len() || to >= self.bar.len() || from == to {
            return false;
        }
        let tab = self.bar.remove(from);
        self.bar.insert(to, tab);
        true
    }

    pub fn split(&mut self, mut id: i32) -> bool {
        if id == 0 {
            if self.size() >= Self::MAX_TABS {
                return false;
            }
            let r = self.route(self.focused_bar_tab());
            let tab = self.make_tab(&r, false);
            id = tab.id;
            let at = self.insert_position();
            self.bar.insert(at, tab);
        } else {
            let Some(t) = self.tab(id) else {
                return false;
            };
            if t.windowed
                || id == self.main
                || (id == self.split && self.split_focused && self.active == id)
            {
                return false;
            }
        }
        self.split = id;
        self.split_focused = true;
        self.active = id;
        true
    }

    pub fn close_split(&mut self) -> bool {
        if self.split == 0 {
            return false;
        }
        let was_active = self.active == self.split;
        self.split = 0;
        self.split_focused = false;
        if was_active {
            self.active = self.main;
        }
        true
    }

    pub fn focus_pane(&mut self, split: bool) -> bool {
        if split && self.split == 0 {
            return false;
        }
        let focused = if split { self.split } else { self.main };
        let changed = self.split_focused != split || self.active != focused;
        self.split_focused = split;
        self.active = focused;
        changed
    }

    pub fn focus_main_window(&mut self) -> bool {
        let focused = self.focused_bar_tab();
        if self.active == focused {
            return false;
        }
        self.active = focused;
        true
    }

    pub fn detach(&mut self, id: i32) -> bool {
        let Some(index) = self.index_of(id) else {
            return false;
        };
        let mut tab = self.bar.remove(index);
        tab.windowed = true;
        self.windows.push(tab);
        self.bar_tab_left(id, index);
        self.active = id;
        true
    }

    pub fn attach(&mut self, id: i32) -> bool {
        let Some(win) = index_in(&self.windows, id) else {
            return false;
        };
        let mut tab = self.windows.remove(win);
        tab.windowed = false;
        let at = self.insert_position();
        self.bar.insert(at, tab);
        self.select(id);
        true
    }

    pub fn reset(&mut self) {
        let home = self.home.clone();
        let fresh = self.make_tab(&home, false);
        self.main = fresh.id;
        self.bar = vec![fresh];
        self.windows.clear();
        self.split = 0;
        self.split_focused = false;
        self.active = self.main;
    }

    /// Serialize tabs to compact JSON matching C++ `TabSet::save()`.
    pub fn save(&self) -> Vec<u8> {
        let mut tabs = Vec::with_capacity(self.size());
        for t in self.bar.iter().chain(self.windows.iter()) {
            let mut o = Object::new();
            o.insert(
                "back",
                routes_json(t.history.back_routes(), Self::SAVED_DEPTH),
            );
            o.insert("current", Value::Object(t.history.current().clone()));
            o.insert(
                "forward",
                routes_json(t.history.forward_routes(), Self::SAVED_DEPTH),
            );
            if !t.view_state.is_empty() {
                o.insert("view", Value::Object(t.view_state.clone()));
            }
            tabs.push(Value::Object(o));
        }
        let mut root = Object::new();
        root.insert("tabs", Value::Array(tabs));
        root.insert(
            "main",
            self.index_of(self.main).map_or(-1_i32, |i| i as i32),
        );
        root.insert(
            "split",
            self.index_of(self.split).map_or(-1_i32, |i| i as i32),
        );
        root.insert("splitFocused", self.split_focused());
        to_json(&Value::Object(root), JsonFormat::Compact).into_bytes()
    }

    /// Replace everything with what [`Self::save`] wrote. Returns `false` (and resets to one home
    /// tab) on malformed JSON or when no valid tab survives.
    pub fn restore(&mut self, json: &[u8]) -> bool {
        let Ok(Value::Object(root)) = parse(json) else {
            self.reset();
            return false;
        };
        let Some(saved) = root.value("tabs").as_array() else {
            self.reset();
            return false;
        };
        let mut bar: Vec<Tab> = Vec::new();
        let mut id_of_saved: Vec<i32> = Vec::with_capacity(saved.len());
        for value in saved {
            id_of_saved.push(0);
            let Some(o) = value.as_object() else {
                continue;
            };
            if bar.len() >= Self::MAX_TABS {
                continue;
            }
            let Some(current) = o.value("current").as_object() else {
                continue;
            };
            let mut history = RouteHistory::new(self.home.clone());
            if !history.restore(
                &routes_from(o.value("back"), Self::SAVED_DEPTH),
                current,
                &routes_from(o.value("forward"), Self::SAVED_DEPTH),
            ) {
                continue;
            }
            let id = self.next_id;
            self.next_id += 1;
            let view_state = o.value("view").as_object().cloned().unwrap_or_default();
            if let Some(last) = id_of_saved.last_mut() {
                *last = id;
            }
            bar.push(Tab {
                id,
                history,
                view_state,
                windowed: false,
            });
        }
        if bar.is_empty() {
            self.reset();
            return false;
        }
        let saved_id = |v: &Value| -> i32 {
            let idx = v.to_int_or(-1);
            if idx < 0 {
                0
            } else {
                id_of_saved.get(idx as usize).copied().unwrap_or(0)
            }
        };
        self.bar = bar;
        self.windows.clear();
        self.main = saved_id(root.value("main"));
        if self.main == 0 {
            self.main = self.bar[0].id;
        }
        self.split = saved_id(root.value("split"));
        if self.split == self.main {
            self.split = 0;
        }
        self.split_focused = self.split != 0 && root.value("splitFocused").to_bool();
        self.active = self.focused_bar_tab();
        true
    }

    pub fn transform(&mut self, mut f: impl FnMut(&mut Route)) {
        for t in self.bar.iter_mut().chain(self.windows.iter_mut()) {
            t.history.transform(&mut f);
        }
    }

    /// Remove matching routes across every tab. Returns `(current_changed_ids, history_only_ids)`.
    pub fn remove_if(&mut self, mut pred: impl FnMut(&Route) -> bool) -> (Vec<i32>, Vec<i32>) {
        let mut changed = Vec::new();
        let mut history_only = Vec::new();
        for t in self.bar.iter_mut().chain(self.windows.iter_mut()) {
            let before = t.history.current().clone();
            if !t.history.remove_if(&mut pred) {
                continue;
            }
            if !same_route(&before, t.history.current()) {
                t.view_state = Object::new();
                changed.push(t.id);
            } else {
                history_only.push(t.id);
            }
        }
        (changed, history_only)
    }
}

impl Default for TabSet {
    fn default() -> Self {
        Self::new(home_route())
    }
}

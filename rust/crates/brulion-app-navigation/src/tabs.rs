//! Tabs of the main window, its split view and pages in windows of their own
//! (`src/app/shell/tabs.h/.cpp`, docs/UI.md "Tabs, split view and windows").
//!
//! Pure model: every tab has its own [`RouteHistory`] and the view state of its current route
//! (dropped whenever the route changes). Persistence uses `brulion-qtjson` (`save` / `restore`)
//! so the JSON matches `QJsonDocument::Compact` byte for byte (R8).

use brulion_qtjson::{JsonFormat, Object as JsonObject, Value as JsonValue};

use crate::navigation::{Route, RouteHistory, Value, normalize_route, route_view, same_route};

/// One tab (either in the main window's bar or in a window of its own).
#[derive(Debug, Clone, PartialEq)]
pub struct Tab {
    pub id: i32,
    pub history: RouteHistory,
    /// Where its view was scrolled for the current route (empty = nothing kept). Dropped
    /// whenever the current route changes.
    pub view_state: Route,
    /// Shown in a window of its own (desktop) instead of the main window's bar.
    pub windowed: bool,
}

/// All open tabs of one notebook: the bar, an optional split pane, and any detached windows.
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

impl Default for TabSet {
    fn default() -> Self {
        Self::new(Route::new())
    }
}

impl TabSet {
    /// Tabs at most (the bar and windows together): `open` / `open_window` / `split` refuse more.
    pub const MAX_TABS: usize = 100;
    /// Back / forward entries a tab keeps across restarts (each side; the nearest ones).
    pub const SAVED_DEPTH: usize = 20;

    /// New tab set with one tab at `home` (invalid or empty `home` falls back to `"journals"`).
    pub fn new(home: Route) -> Self {
        let normalized = if home.is_empty() {
            Route::new()
        } else {
            normalize_route(&home)
        };
        let home = if normalized.is_empty() {
            route_view("journals")
        } else {
            normalized
        };
        let mut set = Self {
            home,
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

    /// The ids of the main window's bar, in order.
    pub fn bar(&self) -> Vec<i32> {
        self.bar.iter().map(|t| t.id).collect()
    }

    /// The ids of the tabs in windows of their own, in the order they were opened.
    pub fn windows(&self) -> Vec<i32> {
        self.windows.iter().map(|t| t.id).collect()
    }

    /// Number of tabs in the bar and windows combined.
    pub fn len(&self) -> usize {
        self.bar.len() + self.windows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bar.is_empty() && self.windows.is_empty()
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

    /// Position in the bar, or `None` (also for a windowed tab).
    pub fn index_of(&self, id: i32) -> Option<usize> {
        self.bar.iter().position(|t| t.id == id)
    }

    pub fn active(&self) -> i32 {
        self.active
    }

    pub fn main_tab(&self) -> i32 {
        self.main
    }

    /// Split pane's tab id, or `0` when no split is open.
    pub fn split_tab(&self) -> i32 {
        self.split
    }

    pub fn split_focused(&self) -> bool {
        self.split != 0 && self.split_focused
    }

    /// The main window's focused pane's tab: the split one when focused, else the main one.
    pub fn focused_bar_tab(&self) -> i32 {
        if self.split_focused() {
            self.split
        } else {
            self.main
        }
    }

    /// The tab's current route (empty for none).
    pub fn route(&self, id: i32) -> Route {
        self.tab(id)
            .map(|t| t.history.current().clone())
            .unwrap_or_default()
    }

    /// History of tab `id` (`0` = the active tab); `None` when unknown.
    pub fn history(&self, id: i32) -> Option<&RouteHistory> {
        let target = if id == 0 { self.active } else { id };
        self.tab(target).map(|t| &t.history)
    }

    fn find_mut(&mut self, id: i32) -> Option<&mut Tab> {
        let target = if id == 0 { self.active } else { id };
        if let Some(t) = self.bar.iter_mut().find(|t| t.id == target) {
            return Some(t);
        }
        self.windows.iter_mut().find(|t| t.id == target)
    }

    // ---- One tab's navigation (id 0: the active tab) ----------------------------------------

    pub fn navigate(&mut self, id: i32, route: &Route) -> bool {
        let Some(t) = self.find_mut(id) else {
            return false;
        };
        if t.history.navigate(route) {
            t.view_state.clear();
            true
        } else {
            false
        }
    }

    pub fn replace(&mut self, id: i32, route: &Route) -> bool {
        let Some(t) = self.find_mut(id) else {
            return false;
        };
        let before = t.history.current().clone();
        // A view updates its parameters as the user scrolls or types: its view state stays.
        t.history.replace(route) && !same_route(&before, t.history.current())
    }

    pub fn back(&mut self, id: i32) -> bool {
        let Some(t) = self.find_mut(id) else {
            return false;
        };
        if t.history.back() {
            t.view_state.clear();
            true
        } else {
            false
        }
    }

    pub fn forward(&mut self, id: i32) -> bool {
        let Some(t) = self.find_mut(id) else {
            return false;
        };
        if t.history.forward() {
            t.view_state.clear();
            true
        } else {
            false
        }
    }

    /// Back to the home route (pushes the current one, as [`RouteHistory::navigate`]).
    pub fn go_home(&mut self, id: i32) -> bool {
        let home = self.home.clone();
        self.navigate(id, &home)
    }

    pub fn set_view_state(&mut self, id: i32, state: Route) -> bool {
        let Some(t) = self.find_mut(id) else {
            return false;
        };
        if t.view_state == state {
            return false;
        }
        t.view_state = state;
        true
    }

    // ---- Tabs -------------------------------------------------------------------------------

    fn make_tab(&mut self, route: &Route, windowed: bool) -> Tab {
        let id = self.next_id;
        self.next_id += 1;
        let mut history = RouteHistory::new(self.home.clone());
        // The route as the tab's first one: nothing to go back to.
        history.replace(route);
        Tab {
            id,
            history,
            view_state: Route::new(),
            windowed,
        }
    }

    fn insert_position(&self) -> usize {
        self.index_of(self.focused_bar_tab())
            .map_or(self.bar.len(), |at| at + 1)
    }

    /// Open a new bar tab showing `route` (home when empty or invalid), right after the focused
    /// tab. When `select` is true, shows it in the focused pane and makes it active. Returns its
    /// id, or `0` when [`Self::MAX_TABS`] are open.
    pub fn open(&mut self, route: &Route, select: bool) -> i32 {
        if self.len() >= Self::MAX_TABS {
            return 0;
        }
        let t = self.make_tab(route, false);
        let id = t.id;
        let pos = self.insert_position();
        self.bar.insert(pos, t);
        if select {
            self.select(id);
        }
        id
    }

    /// Open a new tab in a window of its own (active). Returns its id, or `0` when full.
    pub fn open_window(&mut self, route: &Route) -> i32 {
        if self.len() >= Self::MAX_TABS {
            return 0;
        }
        let t = self.make_tab(route, true);
        let id = t.id;
        self.windows.push(t);
        self.active = id;
        id
    }

    /// Make `id` active: a bar tab shown in a pane focuses that pane, another bar tab replaces
    /// the focused pane's tab; a windowed tab gets focus. Returns `false` when unknown or
    /// unchanged.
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

    /// Select the bar tab at `index`; negative or past the end selects the last one (Ctrl+9).
    pub fn select_index(&mut self, index: isize) -> bool {
        if self.bar.is_empty() {
            return false;
        }
        let idx = if index < 0 || index as usize >= self.bar.len() {
            self.bar.len() - 1
        } else {
            index as usize
        };
        let id = self.bar[idx].id;
        self.select(id)
    }

    /// The bar tab `step` places from the focused one (wrapping around; `0`: that one).
    pub fn neighbour(&self, step: isize) -> i32 {
        let n = self.bar.len() as isize;
        if n == 0 {
            return 0;
        }
        let at = self.index_of(self.focused_bar_tab()).unwrap_or(0) as isize;
        let to = (at + step).rem_euclid(n) as usize;
        self.bar[to].id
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
            // Its neighbour, the next one first, never the split pane's tab.
            let mut next = 0;
            let len = self.bar.len() as isize;
            let idx = index as isize;
            for d in 0..=len {
                if next != 0 {
                    break;
                }
                for candidate in [idx + d, idx - 1 - d] {
                    if next == 0 && candidate >= 0 && candidate < len {
                        let cid = self.bar[candidate as usize].id;
                        if cid != self.split {
                            next = cid;
                        }
                    }
                }
            }
            if next != 0 {
                self.main = next;
            } else {
                // Only the split pane's tab is left: it takes the whole width.
                self.main = self.split;
                self.split = 0;
                self.split_focused = false;
            }
        }
        if self.active == id || !self.contains(self.active) {
            self.active = self.focused_bar_tab();
        }
    }

    /// Drop tab `id`. A shown bar tab's pane gets its neighbour; closing the last bar tab opens a
    /// fresh one at home. Returns `false` when unknown.
    pub fn close(&mut self, id: i32) -> bool {
        if let Some(pos) = self.windows.iter().position(|t| t.id == id) {
            self.windows.remove(pos);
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

    /// Drop every bar tab but `id` (the split closes); windows stay.
    pub fn close_others(&mut self, id: i32) -> bool {
        let Some(index) = self.index_of(id) else {
            return false;
        };
        if self.bar.len() == 1 && self.split == 0 {
            return false;
        }
        let kept = self.bar.remove(index);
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

    /// Move the bar tab at `from` to `to` (drag and drop in the bar).
    pub fn move_tab(&mut self, from: usize, to: usize) -> bool {
        if from >= self.bar.len() || to >= self.bar.len() || from == to {
            return false;
        }
        let t = self.bar.remove(from);
        self.bar.insert(to, t);
        true
    }

    /// Show bar tab `id` in the split pane, focused (it may not be the main pane's); `id == 0`
    /// creates a new tab with the focused tab's route. Returns `false` when nothing changed.
    pub fn split(&mut self, mut id: i32) -> bool {
        if id == 0 {
            if self.len() >= Self::MAX_TABS {
                return false;
            }
            let r = self.route(self.focused_bar_tab());
            let t = self.make_tab(&r, false);
            id = t.id;
            let pos = self.insert_position();
            self.bar.insert(pos, t);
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

    /// Close the split pane (its tab stays in the bar); the main pane is focused.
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

    /// Focus the main window's split pane (`true`) or main pane (`false`); it becomes active.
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

    /// The main window got focus: its focused pane's tab becomes active again.
    pub fn focus_main_window(&mut self) -> bool {
        let focused = self.focused_bar_tab();
        if self.active == focused {
            return false;
        }
        self.active = focused;
        true
    }

    /// Move bar tab `id` into a window of its own (active); its pane gets another tab.
    pub fn detach(&mut self, id: i32) -> bool {
        let Some(index) = self.index_of(id) else {
            return false;
        };
        let mut t = self.bar.remove(index);
        t.windowed = true;
        self.windows.push(t);
        self.bar_tab_left(id, index);
        self.active = id;
        true
    }

    /// Move windowed tab `id` back into the bar, after the focused tab, shown in the focused pane.
    pub fn attach(&mut self, id: i32) -> bool {
        let Some(pos) = self.windows.iter().position(|t| t.id == id) else {
            return false;
        };
        let mut t = self.windows.remove(pos);
        t.windowed = false;
        let insert_at = self.insert_position();
        self.bar.insert(insert_at, t);
        self.select(id);
        true
    }

    /// Reset to one tab at home, nothing else.
    pub fn reset(&mut self) {
        let home = self.home.clone();
        let first = self.make_tab(&home, false);
        self.main = first.id;
        self.bar = vec![first];
        self.windows.clear();
        self.split = 0;
        self.split_focused = false;
        self.active = self.main;
    }

    // ---- Saving & restoring -----------------------------------------------------------------

    /// Compact JSON `{ tabs: [{ back, current, forward, view? }], main, split, splitFocused }` —
    /// windowed tabs come back as bar tabs after the others; histories trimmed to
    /// [`Self::SAVED_DEPTH`] per side.
    pub fn save(&self) -> Vec<u8> {
        let mut tabs = Vec::with_capacity(self.len());
        for t in self.bar.iter().chain(self.windows.iter()) {
            let mut o = JsonObject::new();
            o.insert(
                "back",
                routes_to_json(t.history.back_routes(), Self::SAVED_DEPTH),
            );
            o.insert("current", route_to_json(t.history.current()));
            o.insert(
                "forward",
                routes_to_json(t.history.forward_routes(), Self::SAVED_DEPTH),
            );
            if !t.view_state.is_empty() {
                o.insert("view", route_to_json(&t.view_state));
            }
            tabs.push(JsonValue::Object(o));
        }
        let mut root = JsonObject::new();
        root.insert("tabs", JsonValue::Array(tabs));
        root.insert(
            "main",
            self.index_of(self.main).map_or(-1_i64, |i| i as i64),
        );
        root.insert(
            "split",
            self.index_of(self.split).map_or(-1_i64, |i| i as i64),
        );
        root.insert("splitFocused", self.split_focused());
        brulion_qtjson::to_json(&JsonValue::Object(root), JsonFormat::Compact).into_bytes()
    }

    /// Replace everything with what [`Self::save`] wrote. Invalid routes are dropped (a tab
    /// without a valid current route goes); returns `false` — and resets to one tab at home —
    /// for malformed JSON or no valid tab left. Ids are new.
    pub fn restore(&mut self, json: &[u8]) -> bool {
        let Ok(parsed) = brulion_qtjson::parse(json) else {
            self.reset();
            return false;
        };
        let Some(root) = parsed.as_object() else {
            self.reset();
            return false;
        };
        let Some(saved) = root.value("tabs").as_array() else {
            self.reset();
            return false;
        };
        let mut bar = Vec::new();
        let mut id_of_saved = Vec::with_capacity(saved.len());
        for value in saved {
            id_of_saved.push(0);
            let Some(o) = value.as_object() else {
                continue;
            };
            if bar.len() >= Self::MAX_TABS {
                continue;
            }
            let Some(current_obj) = o.value("current").as_object() else {
                continue;
            };
            let mut history = RouteHistory::new(self.home.clone());
            let back = routes_from_json(o.value("back"), Self::SAVED_DEPTH);
            let current = json_to_route(current_obj);
            let forward = routes_from_json(o.value("forward"), Self::SAVED_DEPTH);
            if !history.restore(&back, &current, &forward) {
                continue;
            }
            let id = self.next_id;
            self.next_id += 1;
            let view_state = o
                .value("view")
                .as_object()
                .map(json_to_route)
                .unwrap_or_default();
            if let Some(slot) = id_of_saved.last_mut() {
                *slot = id;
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
        let saved_id = |v: &JsonValue| -> i32 {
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

    // ---- Bulk updates (renames & deletions) -------------------------------------------------

    /// Apply `f` to every route of every tab (a renamed page or folder).
    pub fn transform(&mut self, mut f: impl FnMut(&mut Route)) {
        for t in self.bar.iter_mut().chain(self.windows.iter_mut()) {
            t.history.transform(&mut f);
        }
    }

    /// Run [`RouteHistory::remove_if`] on every tab. Returns `(changed, history_only)`:
    /// `changed` holds ids whose current route changed (their view state is cleared);
    /// `history_only` holds ids whose back/forward lost entries while their current route stayed.
    pub fn remove_if(&mut self, mut pred: impl FnMut(&Route) -> bool) -> (Vec<i32>, Vec<i32>) {
        let mut changed = Vec::new();
        let mut history_only = Vec::new();
        for t in self.bar.iter_mut().chain(self.windows.iter_mut()) {
            let before = t.history.current().clone();
            if !t.history.remove_if(&mut pred) {
                continue;
            }
            if !same_route(&before, t.history.current()) {
                t.view_state.clear();
                changed.push(t.id);
            } else {
                history_only.push(t.id);
            }
        }
        (changed, history_only)
    }
}

fn value_to_json(v: &Value) -> JsonValue {
    match v {
        Value::Null => JsonValue::Null,
        Value::Bool(b) => JsonValue::Bool(*b),
        Value::Int(n) => JsonValue::Integer(*n),
        Value::Double(d) => JsonValue::Double(*d),
        Value::String(s) => JsonValue::from(s.as_str()),
        Value::StringList(list) => {
            JsonValue::Array(list.iter().map(|s| JsonValue::from(s.as_str())).collect())
        }
        Value::List(list) => JsonValue::Array(list.iter().map(value_to_json).collect()),
        Value::Map(map) => JsonValue::Object(route_to_json(map)),
        Value::Date(_) | Value::DateTime(_) => JsonValue::from(v.to_qstring()),
    }
}

fn json_to_value(v: &JsonValue) -> Value {
    match v {
        JsonValue::Null | JsonValue::Undefined => Value::Null,
        JsonValue::Bool(b) => Value::Bool(*b),
        JsonValue::Integer(n) => Value::Int(*n),
        JsonValue::Double(d) => Value::Double(*d),
        JsonValue::String(s) => Value::String(s.as_str().to_owned()),
        JsonValue::Array(arr) => Value::List(arr.iter().map(json_to_value).collect()),
        JsonValue::Object(obj) => Value::Map(json_to_route(obj)),
    }
}

fn route_to_json(route: &Route) -> JsonObject {
    let mut obj = JsonObject::new();
    for (k, v) in route {
        obj.insert(k.as_str(), value_to_json(v));
    }
    obj
}

fn json_to_route(obj: &JsonObject) -> Route {
    let mut out = Route::new();
    for (k, v) in obj.iter() {
        out.insert(k.as_str().to_owned(), json_to_value(v));
    }
    out
}

fn routes_to_json(routes: &[Route], count: usize) -> JsonValue {
    let start = routes.len().saturating_sub(count);
    JsonValue::Array(
        routes[start..]
            .iter()
            .map(|r| JsonValue::Object(route_to_json(r)))
            .collect(),
    )
}

fn routes_from_json(value: &JsonValue, count: usize) -> Vec<Route> {
    let Some(arr) = value.as_array() else {
        return Vec::new();
    };
    let mut out: Vec<Route> = arr
        .iter()
        .filter_map(JsonValue::as_object)
        .map(json_to_route)
        .collect();
    if out.len() > count {
        let excess = out.len() - count;
        out.drain(..excess);
    }
    out
}

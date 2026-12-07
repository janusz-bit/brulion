//! Routes and the back/forward history of the main view (`src/app/shell/navigation.h/.cpp`,
//! docs/UI.md "Navigation").
//!
//! A [`Route`] is a map `{view, path?, line?, blockId?, date?, tag?, query?, ...}` using
//! [`Value`] (`brulion-markdown`'s `QVariant` representation). [`normalize_route`] keeps
//! non-empty values (`line` as a non-negative integer), maps the alias `"home"` to `"journals"`,
//! redirects `.canvas` pages to `"canvas"` unless `asFile` is set, turns `{view: "tag"}` without
//! a tag into `"tags"`, and returns an empty map for an unknown view or a missing required
//! parameter.

use std::collections::BTreeMap;

use brulion_canvas::is_canvas_path;
pub use brulion_markdown::Value;

/// A navigation route (parameters keyed by name).
pub type Route = BTreeMap<String, Value>;

/// The known route views, in the C++ order (`routeViews()`).
pub const ROUTE_VIEWS: &[&str] = &[
    "journals",
    "journal",
    "page",
    "calendar",
    "tasks",
    "habits",
    "graph",
    "search",
    "allPages",
    "tags",
    "tag",
    "sync",
    "importExport",
    "history",
    "trash",
    "cleanup",
    "replace",
    "settings",
    "logs",
    "drawing",
    "gym",
    "console",
    "extension",
    "chat",
    "flashcards",
    "canvas",
    "notifications",
    "code",
];

/// The known route views.
pub fn route_views() -> &'static [&'static str] {
    ROUTE_VIEWS
}

/// Convenience constructor for `{ "view": view }`.
pub fn route_view(view: impl Into<String>) -> Route {
    let mut r = Route::new();
    r.insert("view".to_owned(), Value::String(view.into()));
    r
}

/// Convenience constructor for `{ "view": "page", "path": path }`.
pub fn route_page(path: impl Into<String>) -> Route {
    let mut r = route_view("page");
    r.insert("path".to_owned(), Value::String(path.into()));
    r
}

/// Helper: string value of `key` in a route (`""` when missing).
pub fn route_string(route: &Route, key: &str) -> String {
    route.get(key).map(Value::to_qstring).unwrap_or_default()
}

/// Helper: `QVariant::toInt(&ok)` for route parameters (`line`).
fn value_to_int(v: &Value) -> Option<i64> {
    match v {
        Value::Int(n) => Some(*n),
        Value::Double(d) if d.is_finite() => {
            let rounded = d.round();
            if rounded >= f64::from(i32::MIN) && rounded <= f64::from(i32::MAX) {
                Some(rounded as i64)
            } else {
                None
            }
        }
        Value::String(s) => brulion_qt::string_to_i32(s).map(i64::from),
        Value::Bool(b) => Some(i64::from(*b)),
        _ => None,
    }
}

/// Helper: `QVariant::toBool()` for route parameters (`asFile`).
fn value_to_bool(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Int(n) => *n != 0,
        Value::Double(d) => *d != 0.0,
        Value::String(s) => !s.is_empty() && !s.eq_ignore_ascii_case("false") && s != "0",
        _ => false,
    }
}

/// Clean a route: known view (else empty), only non-empty parameters, `line` as integer `>= 0`.
pub fn normalize_route(route: &Route) -> Route {
    let mut view = route_string(route, "view");
    if view == "home" {
        view = "journals".to_owned();
    }
    if !ROUTE_VIEWS.contains(&view.as_str()) {
        return Route::new();
    }
    let mut out = Route::new();
    out.insert("view".to_owned(), Value::String(view.clone()));
    for (key, v) in route {
        if key == "view" {
            continue;
        }
        if key == "line" {
            if let Some(line) = value_to_int(v)
                && (0..=i64::from(i32::MAX)).contains(&line)
            {
                out.insert("line".to_owned(), Value::Int(line));
            }
            continue;
        }
        if v.is_null() || matches!(v, Value::String(s) if s.is_empty()) {
            continue;
        }
        out.insert(key.clone(), v.clone());
    }
    // Views that need a path parameter.
    if matches!(view.as_str(), "page" | "history" | "drawing" | "canvas")
        && route_string(&out, "path").is_empty()
    {
        return Route::new();
    }
    // A canvas opens in the canvas view wherever a page route names it — as a file only when asked.
    if view == "page" && is_canvas_path(&route_string(&out, "path")) {
        if out.get("asFile").is_some_and(value_to_bool) {
            out.remove("asFile");
        } else {
            out.insert("view".to_owned(), Value::String("canvas".to_owned()));
            out.remove("heading");
            out.remove("blockId");
        }
    }
    if view == "journal" {
        let Some((y, m, d)) = brulion_qt::date_from_iso(&route_string(&out, "date")) else {
            return Route::new();
        };
        out.insert(
            "date".to_owned(),
            Value::String(format!("{y:04}-{m:02}-{d:02}")),
        );
    }
    if view == "tag" && route_string(&out, "tag").is_empty() {
        out.insert("view".to_owned(), Value::String("tags".to_owned()));
    }
    out
}

/// Routes that show the same thing (same view and parameters; `line`/`blockId` included).
/// Values compare as `QVariant::toString()` (numbers as `Int(3)` and `Double(3.0)` agree).
pub fn same_route(a: &Route, b: &Route) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().all(|(key, value)| {
        b.get(key)
            .is_some_and(|other| value.to_qstring() == other.to_qstring())
    })
}

/// The breadcrumb's folders (the top bar, `AppController::folderChain`): every folder down to the
/// one given, keeping empty parts as JavaScript's `split("/")` did.
pub fn folder_chain(folder: &str) -> Vec<String> {
    if folder.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<String> = folder
        .match_indices('/')
        .map(|(slash, _)| folder[..slash].to_owned())
        .collect();
    out.push(folder.to_owned());
    out
}

/// Back/forward history: the current route plus the routes before and after it.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteHistory {
    home: Route,
    current: Route,
    back: Vec<Route>,
    forward: Vec<Route>,
}

impl Default for RouteHistory {
    fn default() -> Self {
        Self::new(Route::new())
    }
}

impl RouteHistory {
    /// Maximum history depth kept on each side (back and forward).
    pub const MAX_DEPTH: usize = 100;

    /// New history starting at `home` (defaults to `{ "view": "journals" }` when empty).
    pub fn new(home: Route) -> Self {
        let home = if home.is_empty() {
            route_view("journals")
        } else {
            normalize_route(&home)
        };
        Self {
            current: home.clone(),
            home,
            back: Vec::new(),
            forward: Vec::new(),
        }
    }

    pub fn current(&self) -> &Route {
        &self.current
    }

    pub fn home(&self) -> &Route {
        &self.home
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    pub fn back_depth(&self) -> usize {
        self.back.len()
    }

    pub fn forward_depth(&self) -> usize {
        self.forward.len()
    }

    /// The routes before the current one (oldest first).
    pub fn back_routes(&self) -> &[Route] {
        &self.back
    }

    /// The routes after the current one (nearest last: the order [`Self::forward`] pops them).
    pub fn forward_routes(&self) -> &[Route] {
        &self.forward
    }

    /// Go to `route` (pushes the current one, clears forward). Returns `false` (and changes
    /// nothing) when it is invalid or the same as the current route.
    pub fn navigate(&mut self, route: &Route) -> bool {
        let r = normalize_route(route);
        if r.is_empty() || same_route(&r, &self.current) {
            return false;
        }
        self.back.push(std::mem::replace(&mut self.current, r));
        if self.back.len() > Self::MAX_DEPTH {
            let excess = self.back.len() - Self::MAX_DEPTH;
            self.back.drain(..excess);
        }
        self.forward.clear();
        true
    }

    /// Replace the current route without touching back/forward. Returns `false` when invalid.
    pub fn replace(&mut self, route: &Route) -> bool {
        let r = normalize_route(route);
        if r.is_empty() {
            return false;
        }
        self.current = r;
        true
    }

    /// Step back in history.
    pub fn back(&mut self) -> bool {
        let Some(prev) = self.back.pop() else {
            return false;
        };
        let cur = std::mem::replace(&mut self.current, prev);
        self.forward.push(cur);
        true
    }

    /// Step forward in history.
    pub fn forward(&mut self) -> bool {
        let Some(next) = self.forward.pop() else {
            return false;
        };
        let cur = std::mem::replace(&mut self.current, next);
        self.back.push(cur);
        true
    }

    /// Clear everything and show the home route.
    pub fn reset(&mut self) {
        self.back.clear();
        self.forward.clear();
        self.current = self.home.clone();
    }

    /// Replace everything with these routes (as [`Self::back_routes`] / [`Self::forward_routes`]
    /// give them): each one normalised, invalid ones dropped, neighbouring duplicates collapsed,
    /// at most [`Self::MAX_DEPTH`] on each side (the farthest ones go). Returns `false` — and
    /// leaves state unchanged — when `current` is invalid.
    pub fn restore(&mut self, back: &[Route], current: &Route, forward: &[Route]) -> bool {
        let now = normalize_route(current);
        if now.is_empty() {
            return false;
        }
        let clean = |routes: &[Route]| -> Vec<Route> {
            let mut out: Vec<Route> = Vec::new();
            for route in routes {
                let r = normalize_route(route);
                if !r.is_empty() && out.last().is_none_or(|prev| !same_route(prev, &r)) {
                    out.push(r);
                }
            }
            while out.last().is_some_and(|last| same_route(last, &now)) {
                out.pop();
            }
            if out.len() > Self::MAX_DEPTH {
                let excess = out.len() - Self::MAX_DEPTH;
                out.drain(..excess);
            }
            out
        };
        self.back = clean(back);
        self.forward = clean(forward);
        self.current = now;
        true
    }

    /// Apply `f` to every route (back, current, forward), e.g. to follow a renamed page.
    pub fn transform(&mut self, mut f: impl FnMut(&mut Route)) {
        for route in &mut self.back {
            f(route);
        }
        f(&mut self.current);
        for route in &mut self.forward {
            f(route);
        }
    }

    /// Drop history entries for which `pred` is true, e.g. pages that were deleted. When the
    /// current route goes, the previous remaining one (else home) becomes current. Neighbouring
    /// duplicates left behind (also next to current) collapse.
    pub fn remove_if(&mut self, mut pred: impl FnMut(&Route) -> bool) -> bool {
        let mut changed = false;
        for list in [&mut self.back, &mut self.forward] {
            let before = list.len();
            list.retain(|r| !pred(r));
            changed |= list.len() != before;
        }
        if pred(&self.current) {
            self.current = self.back.pop().unwrap_or_else(|| self.home.clone());
            changed = true;
        }
        for list in [&mut self.back, &mut self.forward] {
            list.dedup_by(|a, b| same_route(a, b));
            while list.last().is_some_and(|r| same_route(r, &self.current)) {
                list.pop();
            }
        }
        changed
    }
}

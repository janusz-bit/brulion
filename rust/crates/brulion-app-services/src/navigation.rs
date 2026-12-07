//! Pure navigation routes and per-tab back/forward history (`src/app/shell/navigation.{h,cpp}`).
//!
//! A route is a JSON object (`brulion_qtjson::Object`) with a `"view"` key naming one of
//! [`ROUTE_VIEWS`] plus view-specific parameters (`"path"`, `"date"`, `"tag"`, `"line"`, ...).

use brulion_canvas::is_canvas_path;
use brulion_qt::{date_from_iso, number_g};
use brulion_qtjson::{Object, Value};

/// Route map representation (sorted JSON object matching Qt's `QVariantMap` / `QJsonObject`).
pub type Route = Object;

/// Every view name [`normalize_route`] accepts (`"home"` is an alias for `"journals"`).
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

/// Build the default home route `{ "view": "journals" }`.
pub fn home_route() -> Route {
    let mut r = Object::new();
    r.insert("view", "journals");
    r
}

/// Build a simple `{ "view": view }` route.
pub fn view_route(view: &str) -> Route {
    let mut r = Object::new();
    r.insert("view", view);
    r
}

/// String representation matching `QVariant::toString()` for scalar route comparison.
fn value_as_comparison_string(v: &Value) -> String {
    match v {
        Value::Null | Value::Undefined => String::new(),
        Value::Bool(b) => if *b { "true" } else { "false" }.to_owned(),
        Value::Integer(i) => i.to_string(),
        Value::Double(d) => {
            if d.fract() == 0.0
                && d.is_finite()
                && (i64::MIN as f64..9_223_372_036_854_775_808.0).contains(d)
            {
                (*d as i64).to_string()
            } else {
                number_g(*d, 15)
            }
        }
        Value::String(s) => s.as_str().to_owned(),
        Value::Array(_) | Value::Object(_) => String::new(),
    }
}

/// Parse an integer `line` parameter the way `QVariant::toInt(&ok)` does.
fn parse_line_number(v: &Value) -> Option<i32> {
    match v {
        Value::Integer(i) => i32::try_from(*i).ok(),
        Value::Double(d) => {
            if d.is_finite() {
                let rounded = d.round();
                if (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&rounded) {
                    Some(rounded as i32)
                } else {
                    None
                }
            } else {
                None
            }
        }
        Value::String(s) => s.as_str().trim().parse::<i32>().ok(),
        Value::Bool(b) => Some(i32::from(*b)),
        _ => None,
    }
}

/// Canonicalize `route`, returning an empty [`Route`] when invalid.
pub fn normalize_route(route: &Route) -> Route {
    let raw_view = route.value("view").to_qstring();
    let view = if raw_view == "home" {
        "journals".to_owned()
    } else {
        raw_view
    };
    if !ROUTE_VIEWS.contains(&view.as_str()) {
        return Object::new();
    }
    let mut out = Object::new();
    out.insert("view", view.clone());
    for (key, value) in route.iter() {
        let k = key.as_str();
        if k == "view" {
            continue;
        }
        if k == "line" {
            if let Some(line) = parse_line_number(value)
                && line >= 0
            {
                out.insert("line", line);
            }
            continue;
        }
        if value.is_undefined() || value.is_null() || value.as_str().is_some_and(str::is_empty) {
            continue;
        }
        out.insert(k, value.clone());
    }
    // Views that need a path parameter.
    if matches!(view.as_str(), "page" | "history" | "drawing" | "canvas")
        && out.value("path").to_qstring().is_empty()
    {
        return Object::new();
    }
    // A canvas opens in the canvas view wherever a page route names it — as a file only when
    // `asFile` is set.
    if view == "page" && is_canvas_path(&out.value("path").to_qstring()) {
        if out.value("asFile").to_bool() {
            out.remove("asFile");
        } else {
            out.insert("view", "canvas");
            out.remove("heading");
            out.remove("blockId");
        }
    }
    if view == "journal" {
        let date_str = out.value("date").to_qstring();
        let Some((y, m, d)) = date_from_iso(&date_str) else {
            return Object::new();
        };
        out.insert("date", format!("{y:04}-{m:02}-{d:02}"));
    }
    if view == "tag" && out.value("tag").to_qstring().is_empty() {
        out.insert("view", "tags");
    }
    out
}

/// Whether two routes represent the same destination (comparing values as strings, matching Qt).
pub fn same_route(a: &Route, b: &Route) -> bool {
    if a.len() != b.len() {
        return false;
    }
    for (key, value) in a.iter() {
        let Some(other) = b.get(key.as_str()) else {
            return false;
        };
        if value_as_comparison_string(value) != value_as_comparison_string(other) {
            return false;
        }
    }
    true
}

/// Per-tab back/forward history stack (`src/app/shell/navigation.h`).
#[derive(Debug, Clone, PartialEq)]
pub struct RouteHistory {
    home: Route,
    current: Route,
    back: Vec<Route>,
    forward: Vec<Route>,
}

impl RouteHistory {
    /// Maximum history depth kept on each side (back / forward).
    pub const MAX_DEPTH: usize = 100;

    pub fn new(home: Route) -> Self {
        let normalized = if home.is_empty() {
            home_route()
        } else {
            let n = normalize_route(&home);
            if n.is_empty() { home_route() } else { n }
        };
        Self {
            current: normalized.clone(),
            home: normalized,
            back: Vec::new(),
            forward: Vec::new(),
        }
    }

    pub fn home(&self) -> &Route {
        &self.home
    }

    pub fn current(&self) -> &Route {
        &self.current
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    pub fn back_routes(&self) -> &[Route] {
        &self.back
    }

    pub fn forward_routes(&self) -> &[Route] {
        &self.forward
    }

    pub fn navigate(&mut self, route: &Route) -> bool {
        let r = normalize_route(route);
        if r.is_empty() || same_route(&r, &self.current) {
            return false;
        }
        self.back.push(std::mem::replace(&mut self.current, r));
        while self.back.len() > Self::MAX_DEPTH {
            self.back.remove(0);
        }
        self.forward.clear();
        true
    }

    pub fn replace(&mut self, route: &Route) -> bool {
        let r = normalize_route(route);
        if r.is_empty() {
            return false;
        }
        self.current = r;
        true
    }

    pub fn back(&mut self) -> bool {
        let Some(prev) = self.back.pop() else {
            return false;
        };
        self.forward
            .push(std::mem::replace(&mut self.current, prev));
        true
    }

    pub fn forward(&mut self) -> bool {
        let Some(next) = self.forward.pop() else {
            return false;
        };
        self.back.push(std::mem::replace(&mut self.current, next));
        true
    }

    pub fn restore(&mut self, back: &[Route], current: &Route, forward: &[Route]) -> bool {
        let now = normalize_route(current);
        if now.is_empty() {
            return false;
        }
        let clean = |routes: &[Route]| -> Vec<Route> {
            let mut out: Vec<Route> = Vec::new();
            for route in routes {
                let r = normalize_route(route);
                if !r.is_empty() && out.last().is_none_or(|last| !same_route(last, &r)) {
                    out.push(r);
                }
            }
            while out.last().is_some_and(|last| same_route(last, &now)) {
                out.pop();
            }
            if out.len() > Self::MAX_DEPTH {
                let drop = out.len() - Self::MAX_DEPTH;
                out.drain(..drop);
            }
            out
        };
        self.back = clean(back);
        self.forward = clean(forward);
        self.current = now;
        true
    }

    pub fn reset(&mut self) {
        self.back.clear();
        self.forward.clear();
        self.current = self.home.clone();
    }

    /// Transform every stored route in place (e.g. when a page is renamed).
    pub fn transform(&mut self, mut f: impl FnMut(&mut Route)) {
        f(&mut self.current);
        for r in &mut self.back {
            f(r);
        }
        for r in &mut self.forward {
            f(r);
        }
    }

    /// Remove every route matching `pred`. If the current route matches, falls back to the nearest
    /// surviving back entry, or `home`. Returns `true` if anything changed.
    pub fn remove_if(&mut self, mut pred: impl FnMut(&Route) -> bool) -> bool {
        let mut changed = false;
        let before_back = self.back.len();
        self.back.retain(|r| !pred(r));
        if self.back.len() != before_back {
            changed = true;
        }
        let before_fwd = self.forward.len();
        self.forward.retain(|r| !pred(r));
        if self.forward.len() != before_fwd {
            changed = true;
        }
        if pred(&self.current) {
            self.current = self.back.pop().unwrap_or_else(|| self.home.clone());
            changed = true;
        }
        // Collapse adjacent duplicates introduced by removals.
        let mut deduped: Vec<Route> = Vec::with_capacity(self.back.len());
        for r in self.back.drain(..) {
            if deduped.last().is_none_or(|last| !same_route(last, &r)) {
                deduped.push(r);
            }
        }
        while deduped
            .last()
            .is_some_and(|last| same_route(last, &self.current))
        {
            deduped.pop();
        }
        self.back = deduped;
        changed
    }
}

impl Default for RouteHistory {
    fn default() -> Self {
        Self::new(home_route())
    }
}

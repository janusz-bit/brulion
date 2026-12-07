//! Macros of extensions as the app shows them (`macros.h`, docs/EXTENSIONS.md "Macros"): what a
//! macro's value becomes in the text ([`macro_view_from`]: a text, a number, `brulion.ui.text` /
//! `brulion.ui.link` nodes or a list of them — bounded, never HTML), and the cache of computed
//! macros ([`MacroCache`]): each value with what its call read of the notebook (the engine's
//! [`Reads`]), stale when one of those notes changes, its extension loads again or switches off —
//! shown as it was until its new value is there. GUI-free: the app runs the calls, the editor's
//! renderer asks for the views.
//!
//! ```ignore
//! let mut cache = MacroCache::default();
//! let key = MacroCache::key_of(&MacroRequest { extension: "silownia".into(), name: "rekord".into(), .. });
//! if cache.needs_run(&key) { /* engine.run_macro(…) */ cache.store(&key, view, reads, false, now_ms); }
//! cache.view(&key)                       // what the text shows now (None: nothing yet)
//! cache.notes_changed(&["Siłownia.md".into()])   // the keys that went stale
//! ```

use std::collections::{HashMap, HashSet};

use brulion_markdown::{MacroPiece, MacroPieceKind, MacroView, MacroViewState};
use brulion_util::strings::utf16_len;

use crate::engine::Reads;
use crate::host::{Variant, VariantExt};
use crate::text::left;
use crate::viewtree::format_number;

/// Pieces of a macro's output (docs/EXTENSIONS.md "Sandbox and limits").
pub const MAX_MACRO_PIECES: usize = 32;
/// All its pieces' texts together; more is cut with "…".
pub const MAX_MACRO_CHARACTERS: usize = 400;
/// Per call.
pub const MACRO_TIMEOUT_MS: i64 = 250;
/// Distinct macros a note computes; the rest say "too many".
pub const MAX_MACROS_PER_PAGE: usize = 200;
/// Macro calls per page and round of changes, all together.
pub const MACRO_BUDGET_MS: i64 = 2000;

const MAX_DEPTH: usize = 8;
const MAX_TIMEOUTS: i32 = 2;
const MAX_VARIABLE_TEXT: usize = 20000;

/// A number as `brulion.formatNumber` writes it by default: at most two decimals, no trailing
/// zeros.
fn number_text(value: f64, comma: bool) -> String {
    if value.is_finite() {
        format_number(value, comma)
    } else {
        "—".into()
    }
}

/// One line of text: line breaks and tabs are blanks, other control characters go.
fn one_line(text: &str) -> String {
    text.chars()
        .filter_map(|c| match c {
            '\n' | '\r' | '\t' => Some(' '),
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect()
}

fn scalar_text(v: &Variant, comma: bool) -> String {
    match v {
        Variant::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        Variant::Double(d) => number_text(*d, comma),
        other => other.to_qstring(),
    }
}

fn tone_of(node: &crate::host::VariantMap) -> String {
    if node.get("muted").is_some_and(VariantExt::to_bool) {
        return "muted".into();
    }
    let tone = node
        .get("tone")
        .map(Variant::to_qstring)
        .unwrap_or_default();
    if matches!(tone.as_str(), "success" | "danger" | "accent") {
        tone
    } else {
        String::new()
    }
}

fn text_piece(text: String, tone: String, bold: bool) -> MacroPiece {
    MacroPiece {
        kind: MacroPieceKind::Text,
        text,
        page: String::new(),
        tone,
        bold,
    }
}

struct Builder {
    comma: bool,
    view: MacroView,
    characters: usize,
    /// The bounds are reached: what follows is left out.
    full: bool,
    error: String,
}

impl Builder {
    fn add(&mut self, mut piece: MacroPiece) {
        if self.full {
            return;
        }
        piece.text = one_line(&piece.text);
        let size = utf16_len(&piece.text);
        if self.view.pieces.len() >= MAX_MACRO_PIECES
            || self.characters + size > MAX_MACRO_CHARACTERS
        {
            // The last piece that fits says that something follows: "…".
            let room = MAX_MACRO_CHARACTERS as i64 - self.characters as i64;
            let more = text_piece("…".into(), String::new(), false);
            if self.view.pieces.len() >= MAX_MACRO_PIECES {
                if let Some(last) = self.view.pieces.last_mut() {
                    *last = more;
                }
            } else if room > 1 {
                piece.text = format!("{}…", left(&piece.text, (room - 1) as usize));
                self.view.pieces.push(piece);
            } else {
                self.view.pieces.push(more);
            }
            self.full = true;
            return;
        }
        self.characters += size;
        self.view.pieces.push(piece);
    }

    fn walk(&mut self, value: &Variant, depth: usize) -> bool {
        if matches!(value, Variant::Null) {
            return true;
        }
        if depth > MAX_DEPTH {
            self.error = "the value is nested too deeply".into();
            return false;
        }
        match value {
            Variant::String(_) | Variant::Int(_) | Variant::Double(_) | Variant::Bool(_) => {
                self.add(text_piece(
                    scalar_text(value, self.comma),
                    String::new(),
                    false,
                ));
                true
            }
            Variant::List(items) => items.iter().all(|item| self.walk(item, depth + 1)),
            Variant::Map(node) => {
                let kind = node
                    .get("type")
                    .map(Variant::to_qstring)
                    .unwrap_or_default();
                match kind.as_str() {
                    "text" => {
                        let text = node
                            .get("text")
                            .map(|t| scalar_text(t, self.comma))
                            .unwrap_or_default();
                        self.add(text_piece(text, tone_of(node), false));
                        true
                    }
                    "heading" => {
                        let text = node
                            .get("text")
                            .map(|t| scalar_text(t, self.comma))
                            .unwrap_or_default();
                        self.add(text_piece(text, String::new(), true));
                        true
                    }
                    "link" => {
                        let page = one_line(
                            &node
                                .get("page")
                                .map(Variant::to_qstring)
                                .unwrap_or_default(),
                        )
                        .trim()
                        .to_string();
                        let label = node
                            .get("label")
                            .map(Variant::to_qstring)
                            .unwrap_or_default();
                        if page.is_empty() {
                            self.add(text_piece(label, String::new(), false));
                        } else {
                            self.add(MacroPiece {
                                kind: MacroPieceKind::Link,
                                text: if label.is_empty() {
                                    page.clone()
                                } else {
                                    label
                                },
                                page,
                                tone: String::new(),
                                bold: false,
                            });
                        }
                        true
                    }
                    "row" | "column" | "card" => node
                        .get("children")
                        .map(VariantExt::to_list)
                        .unwrap_or_default()
                        .iter()
                        .all(|item| self.walk(item, depth + 1)),
                    _ => {
                        self.error = if kind.is_empty() {
                            "a table that is no brulion.ui node".into()
                        } else {
                            format!("the node brulion.ui.{}", left(&kind, 40))
                        };
                        false
                    }
                }
            }
            other => {
                self.error = format!("a value of type {}", type_name(other));
                false
            }
        }
    }
}

fn type_name(v: &Variant) -> &'static str {
    match v {
        Variant::StringList(_) => "QStringList",
        Variant::Date(_) => "QDate",
        Variant::DateTime(_) => "QDateTime",
        _ => "QVariant",
    }
}

/// What a macro's value shows: a text, a number (as `brulion.formatNumber` writes it: `comma` in a
/// Polish notebook), a boolean, `brulion.ui.text` (muted, tone), `brulion.ui.link` (page, label),
/// `brulion.ui.heading` (bold), or a list or `brulion.ui.row` of those; nil shows nothing.
/// Anything else — a table of another kind, a node of another kind — is an Error view whose
/// `message` says so. Line breaks are blanks; at most [`MAX_MACRO_PIECES`] pieces and
/// [`MAX_MACRO_CHARACTERS`] characters.
pub fn macro_view_from(value: &Variant, comma: bool) -> MacroView {
    let mut b = Builder {
        comma,
        view: MacroView::default(),
        characters: 0,
        full: false,
        error: String::new(),
    };
    if !b.walk(value, 0) {
        return MacroView {
            state: MacroViewState::Error,
            pieces: Vec::new(),
            message: format!(
                "a macro returns a text, a number, brulion.ui.text, brulion.ui.link or a list of them, not {}",
                b.error
            ),
        };
    }
    b.view
}

/// A template variable's value as the text it puts into the note (a text as written, a number as
/// [`macro_view_from`] writes it, a boolean, nil: ""); `None` for anything else. At most 20 000
/// characters.
pub fn variable_text_from(value: &Variant, comma: bool) -> Option<String> {
    match value {
        Variant::Null => Some(String::new()),
        Variant::String(_) | Variant::Int(_) | Variant::Double(_) | Variant::Bool(_) => {
            Some(left(&scalar_text(value, comma), MAX_VARIABLE_TEXT).to_string())
        }
        _ => None,
    }
}

/// What a macro is asked for: its extension, name, arguments (as written) and the note it is in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MacroRequest {
    pub extension: String,
    pub name: String,
    pub arguments: String,
    /// The note's path in the notebook ("" none).
    pub path: String,
}

#[derive(Debug, Clone)]
struct Entry {
    request: MacroRequest,
    view: Option<MacroView>,
    reads: Reads,
    stale: bool,
    timeouts: i32,
    asked_ms: i64,
}

/// The cache of computed macros.
#[derive(Debug, Clone, Default)]
pub struct MacroCache {
    entries: HashMap<String, Entry>,
}

impl MacroCache {
    pub fn key_of(request: &MacroRequest) -> String {
        format!(
            "{}\u{1f}{}\u{1f}{}\u{1f}{}",
            request.extension, request.name, request.arguments, request.path
        )
    }

    /// What the macro shows now: the last value computed (also while it is stale), `None` before
    /// the first.
    pub fn view(&self, key: &str) -> Option<MacroView> {
        self.entries.get(key).and_then(|e| e.view.clone())
    }

    /// It has to be computed: never yet, or stale — and not given up on.
    pub fn needs_run(&self, key: &str) -> bool {
        match self.entries.get(key) {
            None => true,
            Some(e) => (e.stale || e.view.is_none()) && e.timeouts < MAX_TIMEOUTS,
        }
    }

    pub fn is_stale(&self, key: &str) -> bool {
        self.entries
            .get(key)
            .is_none_or(|e| e.stale || e.view.is_none())
    }

    pub fn contains(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    /// The request a key was made of (stored or asked for).
    pub fn request(&self, key: &str) -> Option<MacroRequest> {
        self.entries.get(key).map(|e| e.request.clone())
    }

    /// Asked for (the renderer showed it): kept while it is asked for; returns false when it is
    /// new and the note has [`MAX_MACROS_PER_PAGE`] other macros already (it is not kept then).
    pub fn ask(&mut self, key: &str, request: &MacroRequest, now_ms: i64) -> bool {
        if let Some(e) = self.entries.get_mut(key) {
            e.asked_ms = now_ms;
            return true;
        }
        if !request.path.is_empty() && self.keys_of(&request.path).len() >= MAX_MACROS_PER_PAGE {
            return false;
        }
        self.entries.insert(
            key.to_string(),
            Entry {
                request: request.clone(),
                view: None,
                reads: Reads::default(),
                stale: true,
                timeouts: 0,
                asked_ms: now_ms,
            },
        );
        true
    }

    /// A value computed: kept with what it read; a failed call (`failed`) counts towards giving
    /// up. True when what it shows changed.
    pub fn store(
        &mut self,
        key: &str,
        view: MacroView,
        reads: Reads,
        failed: bool,
        now_ms: i64,
    ) -> bool {
        let Some(e) = self.entries.get_mut(key) else {
            return false; // forgotten meanwhile (its extension went)
        };
        let changed = e.view.as_ref() != Some(&view);
        e.view = Some(view);
        e.reads = reads;
        e.stale = false;
        if !failed {
            e.timeouts = 0;
        }
        if e.asked_ms == 0 {
            e.asked_ms = now_ms;
        }
        changed
    }

    /// Consecutive failures that timed out (a macro given up on after two: not run again until
    /// its extension loads again).
    pub fn timeouts(&self, key: &str) -> i32 {
        self.entries.get(key).map_or(0, |e| e.timeouts)
    }

    pub fn count_timeout(&mut self, key: &str) {
        if let Some(e) = self.entries.get_mut(key) {
            e.timeouts += 1;
        }
    }

    /// Notes changed: the keys whose call read one of them (or everything, or a name one of them
    /// now has) — they go stale. Sorted.
    pub fn notes_changed(&mut self, paths: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        if paths.is_empty() {
            return out;
        }
        let names: HashSet<String> = paths
            .iter()
            .map(|p| {
                brulion_qt::simplified(&brulion_text::fold_key(brulion_util::paths::page_title(p)))
            })
            .collect();
        for (key, e) in &mut self.entries {
            if e.stale || e.view.is_none() {
                continue;
            }
            let hit = e.reads.everything
                || paths.iter().any(|p| e.reads.paths.contains(p))
                || (!e.reads.names.is_empty() && e.reads.names.iter().any(|n| names.contains(n)));
            if hit {
                e.stale = true;
                out.push(key.clone());
            }
        }
        out.sort();
        out
    }

    /// An extension loaded again, or was switched on or off: its macros go stale (their timeouts
    /// forgotten). Returns their keys, sorted.
    pub fn extension_changed(&mut self, extension: &str) -> Vec<String> {
        let mut out = Vec::new();
        for (key, e) in &mut self.entries {
            if e.request.extension != extension {
                continue;
            }
            e.stale = true;
            e.timeouts = 0;
            out.push(key.clone());
        }
        out.sort();
        out
    }

    /// Every macro goes stale (extensions were loaded again): their keys, sorted.
    pub fn mark_all_stale(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        for (key, e) in &mut self.entries {
            e.stale = true;
            e.timeouts = 0;
            out.push(key.clone());
        }
        out.sort();
        out
    }

    /// The stale or never computed keys asked for since `since_ms`, the most recently asked
    /// first.
    pub fn pending(&self, since_ms: i64) -> Vec<String> {
        let mut found: Vec<(i64, &String)> = self
            .entries
            .iter()
            .filter(|(_, e)| {
                (e.stale || e.view.is_none()) && e.timeouts < MAX_TIMEOUTS && e.asked_ms >= since_ms
            })
            .map(|(k, e)| (e.asked_ms, k))
            .collect();
        found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        found.into_iter().map(|(_, k)| k.clone()).collect()
    }

    /// The keys of a note's macros (the per-page bound, the budget), sorted.
    pub fn keys_of(&self, path: &str) -> Vec<String> {
        let mut out: Vec<String> = self
            .entries
            .iter()
            .filter(|(_, e)| e.request.path == path)
            .map(|(k, _)| k.clone())
            .collect();
        out.sort();
        out
    }

    /// Forgets the entries not asked for since `before_ms`, then the oldest beyond `max_entries`.
    pub fn prune(&mut self, before_ms: i64, max_entries: usize) {
        self.entries.retain(|_, e| e.asked_ms >= before_ms);
        if self.entries.len() <= max_entries {
            return;
        }
        let mut by_age: Vec<(i64, String)> = self
            .entries
            .iter()
            .map(|(k, e)| (e.asked_ms, k.clone()))
            .collect();
        by_age.sort();
        let drop = by_age.len() - max_entries;
        for (_, key) in by_age.into_iter().take(drop) {
            self.entries.remove(&key);
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn size(&self) -> usize {
        self.entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{vmap, vtext};

    fn texts(view: &MacroView) -> Vec<String> {
        view.pieces.iter().map(|p| p.text.clone()).collect()
    }

    #[test]
    fn a_value_becomes_pieces() {
        let v = macro_view_from(&Variant::Double(82.5), true);
        assert_eq!(texts(&v), vec!["82,5"]);
        let list = Variant::List(vec![
            vtext("Seria"),
            vmap([
                ("type", vtext("text")),
                ("text", vtext("5×5")),
                ("tone", vtext("success")),
            ]),
            vmap([
                ("type", vtext("link")),
                ("page", vtext("Przysiad")),
                ("label", vtext("")),
            ]),
        ]);
        let v = macro_view_from(&list, false);
        assert_eq!(texts(&v), vec!["Seria", "5×5", "Przysiad"]);
        assert_eq!(v.pieces[1].tone, "success");
        assert_eq!(v.pieces[2].kind, MacroPieceKind::Link);
        assert_eq!(macro_view_from(&Variant::Null, false).pieces.len(), 0);
        let bad = macro_view_from(&vmap([("type", vtext("button"))]), false);
        assert_eq!(bad.state, MacroViewState::Error);
        assert!(
            bad.message.contains("the node brulion.ui.button"),
            "{}",
            bad.message
        );
        // Line breaks are blanks.
        let v = macro_view_from(&vtext("a\nb\tc"), false);
        assert_eq!(texts(&v), vec!["a b c"]);
    }

    #[test]
    fn the_output_is_bounded() {
        let many = Variant::List((0..100).map(|i| vtext(i.to_string())).collect());
        let v = macro_view_from(&many, false);
        assert_eq!(v.pieces.len(), MAX_MACRO_PIECES);
        assert_eq!(v.pieces.last().map(|p| p.text.as_str()), Some("…"));
        let long = macro_view_from(&vtext("ż".repeat(1000)), false);
        assert_eq!(long.pieces.len(), 1);
        assert!(long.pieces[0].text.ends_with('…'));
        assert!(utf16_len(&long.pieces[0].text) <= MAX_MACRO_CHARACTERS);
    }

    #[test]
    fn variables_put_text_into_a_note() {
        assert_eq!(
            variable_text_from(&Variant::Null, false),
            Some(String::new())
        );
        assert_eq!(variable_text_from(&vtext("x"), false), Some("x".into()));
        assert_eq!(
            variable_text_from(&Variant::Double(2.5), true),
            Some("2,5".into())
        );
        assert_eq!(
            variable_text_from(&Variant::Bool(true), false),
            Some("true".into())
        );
        assert_eq!(variable_text_from(&Variant::List(Vec::new()), false), None);
    }

    #[test]
    fn the_cache_goes_stale_with_what_was_read() {
        let mut cache = MacroCache::default();
        let request = MacroRequest {
            extension: "g".into(),
            name: "rekord".into(),
            arguments: "Przysiad".into(),
            path: "journals/2026-11-20.md".into(),
        };
        let key = MacroCache::key_of(&request);
        assert!(cache.needs_run(&key));
        assert!(cache.ask(&key, &request, 10));
        assert!(cache.needs_run(&key));
        let mut reads = Reads::default();
        reads.paths.insert("journals/2026-11-18.md".into());
        let view = macro_view_from(&vtext("140 kg"), false);
        assert!(cache.store(&key, view.clone(), reads, false, 20));
        assert!(!cache.needs_run(&key));
        assert!(!cache.store(&key, view, Reads::default(), false, 30) || cache.is_stale(&key));
        assert!(cache.notes_changed(&["Dom.md".into()]).is_empty());
        let mut reads = Reads::default();
        reads.paths.insert("journals/2026-11-18.md".into());
        cache.store(
            &key,
            macro_view_from(&vtext("140 kg"), false),
            reads,
            false,
            40,
        );
        assert_eq!(
            cache.notes_changed(&["journals/2026-11-18.md".into()]),
            vec![key.clone()]
        );
        assert!(cache.needs_run(&key));
        assert_eq!(cache.pending(0), vec![key.clone()]);
        cache.count_timeout(&key);
        cache.count_timeout(&key);
        assert!(!cache.needs_run(&key)); // given up on
        assert_eq!(cache.extension_changed("g"), vec![key.clone()]);
        assert!(cache.needs_run(&key));
        cache.prune(1000, 10);
        assert_eq!(cache.size(), 0);
    }
}

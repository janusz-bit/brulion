//! Deterministic Plugin Kernel slot resolver across all five cardinalities (`single`, `list`,
//! `keyed`, `chain`, `wrap`) with Restricted Mode filtering, protected-slot guards, cycle
//! detection, and hard `MAX_WRAP_DEPTH = 4` bounding.

#![forbid(unsafe_code)]

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use brulion_extensions::appapi::{
    MAX_BOTTOM_NAV_ITEMS, MAX_COMPOSER_BELOW_ITEMS, MAX_COMPOSER_BELOW_PER_EXTENSION,
    MAX_COMPOSER_CONTROLS_ITEMS, MAX_COMPOSER_CONTROLS_PER_EXTENSION, MAX_CONTRIBUTIONS_IN_SLOT,
    MAX_CONTRIBUTIONS_PER_SLOT, MAX_KEYBOARD_TOOLBAR_ITEMS, MAX_KEYBOARD_TOOLBAR_PER_EXTENSION,
    MAX_PAGE_SLOT_ITEMS, MAX_PAGE_SLOT_PER_EXTENSION, MAX_SHARE_ACTIONS,
    MAX_SHARE_ACTIONS_PER_EXTENSION, is_protected_slot as appapi_is_protected_slot,
};

use crate::ext_overlay::normalize_replaceable_view_id;
use crate::ext_registry::is_builtin_extension_id;
use crate::protocol::{ExtensionDecoratorDto, SlotCardinality};

/// Maximum nested `wrap` decorator layers applied around a built-in UI slot.
pub const MAX_WRAP_DEPTH: usize = brulion_extensions::viewtree::MAX_WRAP_DEPTH;

/// Default sort order for `list` decorators without an explicit `order`.
pub const DEFAULT_LIST_ORDER: i32 = 100;

/// Per-extension and total item caps for a slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotLimits {
    pub per_extension: usize,
    pub total: usize,
}

/// Filtering policy applied by every cardinality resolver.
#[derive(Debug, Clone, Default)]
pub struct SlotResolvePolicy<'a> {
    /// When `true`, Restricted Mode suppresses all non-built-in plugin slots (and any built-in
    /// currently overridden in `replaced_builtins`).
    pub restricted_mode: bool,
    /// Optional allowlist of enabled + approved/live extension IDs. When `None`, every extension
    /// in the input slice is eligible subject to `restricted_mode` and protected-slot guards.
    pub allowed_extensions: Option<&'a HashSet<String>>,
    /// Optional set of built-in extension IDs whose code was overridden by a vault note or live
    /// load (suppressed in Restricted Mode).
    pub replaced_builtins: Option<&'a HashSet<String>>,
}

/// Result of resolving a `wrap` slot outer-to-inner with cycle detection and `MAX_WRAP_DEPTH`.
#[derive(Debug, Clone, PartialEq)]
pub struct WrapResolution<'a> {
    /// Ordered outer-to-inner decorator chain, truncated to at most [`MAX_WRAP_DEPTH`] entries.
    pub chain: Vec<&'a ExtensionDecoratorDto>,
    /// Number of valid, non-cyclic decorators dropped because `chain.len() == MAX_WRAP_DEPTH`.
    pub truncated: usize,
    /// Number of duplicate `(extension, view)` entries skipped by the cycle guard.
    pub cycles_skipped: usize,
}

/// Canonical slot ID normalizer (`journals` -> `journal`, `mobileBar` -> `keyboardToolbar`).
pub fn normalize_slot_id(slot: &str) -> &str {
    match slot.trim() {
        "journals" => "journal",
        "mobileBar" => "keyboardToolbar",
        other => other,
    }
}

/// Returns `true` for protected built-in views/slots (`settings`, `extensions`) that may never be
/// decorated, replaced, or wrapped.
pub fn is_protected_slot(slot: &str) -> bool {
    let trimmed = slot.trim();
    appapi_is_protected_slot(trimmed)
        || matches!(
            normalize_replaceable_view_id(trimmed),
            "settings" | "extensions"
        )
}

/// Per-extension and total item caps for `slot` (matching `appapi::contribution_limits` plus the
/// keyed/list Stage 3 slots).
pub fn slot_limits(slot: &str) -> SlotLimits {
    let (per_extension, total) = match normalize_slot_id(slot) {
        "bottomNav" => (MAX_BOTTOM_NAV_ITEMS, MAX_BOTTOM_NAV_ITEMS),
        "keyboardToolbar" => (
            MAX_KEYBOARD_TOOLBAR_PER_EXTENSION,
            MAX_KEYBOARD_TOOLBAR_ITEMS,
        ),
        "share" => (MAX_SHARE_ACTIONS_PER_EXTENSION, MAX_SHARE_ACTIONS),
        "page.header" | "page.footer" => (MAX_PAGE_SLOT_PER_EXTENSION, MAX_PAGE_SLOT_ITEMS),
        "agents.composer.controls" => (
            MAX_COMPOSER_CONTROLS_PER_EXTENSION,
            MAX_COMPOSER_CONTROLS_ITEMS,
        ),
        "agents.composer.below" => (MAX_COMPOSER_BELOW_PER_EXTENSION, MAX_COMPOSER_BELOW_ITEMS),
        "agents.toolCard" => (4, 16),
        "note.blockRenderer" => (8, 32),
        "agents.mentionProvider" => (4, 16),
        _ => (MAX_CONTRIBUTIONS_PER_SLOT, MAX_CONTRIBUTIONS_IN_SLOT),
    };
    SlotLimits {
        per_extension,
        total,
    }
}

/// Parse a wire cardinality string (`"single" | "list" | "keyed" | "chain" | "wrap"`).
pub fn parse_slot_cardinality(raw: &str) -> SlotCardinality {
    match raw.trim() {
        "single" => SlotCardinality::Single,
        "list" => SlotCardinality::List,
        "keyed" => SlotCardinality::Keyed,
        "chain" => SlotCardinality::Chain,
        _ => SlotCardinality::Wrap,
    }
}

fn is_extension_eligible(ext_id: &str, policy: &SlotResolvePolicy<'_>) -> bool {
    if policy.restricted_mode {
        if !is_builtin_extension_id(ext_id) {
            return false;
        }
        if policy
            .replaced_builtins
            .is_some_and(|replaced| replaced.contains(ext_id))
        {
            return false;
        }
    }
    if let Some(allowed) = policy.allowed_extensions
        && !allowed.contains(ext_id)
    {
        return false;
    }
    true
}

fn cmp_priority_desc(a: &ExtensionDecoratorDto, b: &ExtensionDecoratorDto) -> Ordering {
    b.priority
        .cmp(&a.priority)
        .then_with(|| a.extension.cmp(&b.extension))
        .then_with(|| a.id.cmp(&b.id))
}

fn cmp_list_order(a: &ExtensionDecoratorDto, b: &ExtensionDecoratorDto) -> Ordering {
    a.order
        .unwrap_or(DEFAULT_LIST_ORDER)
        .cmp(&b.order.unwrap_or(DEFAULT_LIST_ORDER))
        .then_with(|| cmp_priority_desc(a, b))
}

fn eligible_for_slot<'a>(
    decorators: &'a [ExtensionDecoratorDto],
    slot: &str,
    cardinality: SlotCardinality,
    policy: &SlotResolvePolicy<'_>,
) -> Vec<&'a ExtensionDecoratorDto> {
    if is_protected_slot(slot) {
        return Vec::new();
    }
    let wanted_slot = normalize_slot_id(slot);
    if wanted_slot.is_empty() {
        return Vec::new();
    }
    decorators
        .iter()
        .filter(|d| {
            d.cardinality == cardinality
                && !is_protected_slot(&d.slot)
                && normalize_slot_id(&d.slot) == wanted_slot
                && !d.view.trim().is_empty()
                && is_extension_eligible(&d.extension, policy)
        })
        .collect()
}

/// Resolve a `single` cardinality slot: highest `priority` desc, then `extension` asc, `id` asc.
pub fn resolve_single_slot<'a>(
    decorators: &'a [ExtensionDecoratorDto],
    slot: &str,
    policy: &SlotResolvePolicy<'_>,
) -> Option<&'a ExtensionDecoratorDto> {
    let mut candidates = eligible_for_slot(decorators, slot, SlotCardinality::Single, policy);
    candidates.sort_by(|a, b| cmp_priority_desc(a, b));
    candidates.into_iter().next()
}

/// Resolve a `list` cardinality slot: `order` asc (default 100), `priority` desc, `extension` asc,
/// `id` asc, enforcing per-extension and total slot caps.
pub fn resolve_list_slot<'a>(
    decorators: &'a [ExtensionDecoratorDto],
    slot: &str,
    policy: &SlotResolvePolicy<'_>,
) -> Vec<&'a ExtensionDecoratorDto> {
    let mut candidates = eligible_for_slot(decorators, slot, SlotCardinality::List, policy);
    candidates.sort_by(|a, b| cmp_list_order(a, b));
    let limits = slot_limits(slot);
    let mut per_ext: HashMap<&str, usize> = HashMap::new();
    let mut out = Vec::new();
    for dec in candidates {
        if out.len() >= limits.total {
            break;
        }
        let count = per_ext.entry(dec.extension.as_str()).or_insert(0);
        if *count >= limits.per_extension {
            continue;
        }
        *count += 1;
        out.push(dec);
    }
    out
}

/// Resolve a `keyed` cardinality slot for `entry_key`: case-insensitive exact Unicode match first,
/// falling back to `"*"` wildcard; tie-breaks by `priority` desc, `extension` asc, `id` asc.
pub fn resolve_keyed_slot<'a>(
    decorators: &'a [ExtensionDecoratorDto],
    slot: &str,
    entry_key: &str,
    policy: &SlotResolvePolicy<'_>,
) -> Option<&'a ExtensionDecoratorDto> {
    let wanted = entry_key.trim().to_lowercase();
    let candidates = eligible_for_slot(decorators, slot, SlotCardinality::Keyed, policy);
    let mut exact: Vec<&ExtensionDecoratorDto> = Vec::new();
    let mut wildcard: Vec<&ExtensionDecoratorDto> = Vec::new();
    for dec in candidates {
        let key = dec.entry_key.trim();
        if key.is_empty() {
            continue;
        }
        if key == "*" {
            wildcard.push(dec);
        } else if !wanted.is_empty() && key.to_lowercase() == wanted {
            exact.push(dec);
        }
    }
    if !exact.is_empty() {
        exact.sort_by(|a, b| cmp_priority_desc(a, b));
        return exact.into_iter().next();
    }
    wildcard.sort_by(|a, b| cmp_priority_desc(a, b));
    wildcard.into_iter().next()
}

/// Resolve a `chain` cardinality slot into an ordered candidate chain (`priority` desc,
/// `extension` asc, `id` asc).
pub fn resolve_chain_slot<'a>(
    decorators: &'a [ExtensionDecoratorDto],
    slot: &str,
    policy: &SlotResolvePolicy<'_>,
) -> Vec<&'a ExtensionDecoratorDto> {
    let mut candidates = eligible_for_slot(decorators, slot, SlotCardinality::Chain, policy);
    candidates.sort_by(|a, b| cmp_priority_desc(a, b));
    candidates
}

/// Evaluate a resolved `chain` candidate list in order and return the first `Some(...)` result.
pub fn eval_chain<'a, T, F>(chain: &[&'a ExtensionDecoratorDto], mut f: F) -> Option<T>
where
    F: FnMut(&'a ExtensionDecoratorDto) -> Option<T>,
{
    for dec in chain {
        if let Some(value) = f(dec) {
            return Some(value);
        }
    }
    None
}

/// Resolve a `wrap` cardinality slot outer-to-inner (`priority` desc, `extension` asc, `id` asc)
/// with a `(extension, view)` cycle guard and hard truncation at [`MAX_WRAP_DEPTH`] (4).
pub fn resolve_wrap_slot<'a>(
    decorators: &'a [ExtensionDecoratorDto],
    slot: &str,
    policy: &SlotResolvePolicy<'_>,
) -> WrapResolution<'a> {
    let mut candidates = eligible_for_slot(decorators, slot, SlotCardinality::Wrap, policy);
    candidates.sort_by(|a, b| cmp_priority_desc(a, b));

    let mut seen: HashSet<(&str, &str)> = HashSet::new();
    let mut chain = Vec::new();
    let mut truncated = 0usize;
    let mut cycles_skipped = 0usize;

    for dec in candidates {
        let pair = (dec.extension.as_str(), dec.view.as_str());
        if !seen.insert(pair) {
            cycles_skipped += 1;
            continue;
        }
        if chain.len() >= MAX_WRAP_DEPTH {
            truncated += 1;
            continue;
        }
        chain.push(dec);
    }

    WrapResolution {
        chain,
        truncated,
        cycles_skipped,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(
        extension: &str,
        id: &str,
        slot: &str,
        cardinality: SlotCardinality,
        priority: i32,
        view: &str,
    ) -> ExtensionDecoratorDto {
        ExtensionDecoratorDto {
            extension: extension.into(),
            extension_title: extension.into(),
            generation: 1,
            id: id.into(),
            slot: slot.into(),
            cardinality,
            priority,
            order: None,
            entry_key: String::new(),
            view: view.into(),
            params: serde_json::Map::new(),
        }
    }

    #[test]
    fn single_slot_picks_highest_priority_then_extension_then_id() {
        let items = vec![
            dec(
                "beta",
                "b1",
                "file.viewer",
                SlotCardinality::Single,
                10,
                "v",
            ),
            dec(
                "alpha",
                "a2",
                "file.viewer",
                SlotCardinality::Single,
                10,
                "v",
            ),
            dec(
                "alpha",
                "a1",
                "file.viewer",
                SlotCardinality::Single,
                10,
                "v",
            ),
            dec(
                "gamma",
                "g1",
                "file.viewer",
                SlotCardinality::Single,
                5,
                "v",
            ),
        ];
        let winner = resolve_single_slot(&items, "file.viewer", &SlotResolvePolicy::default())
            .expect("winner");
        assert_eq!(
            (winner.extension.as_str(), winner.id.as_str()),
            ("alpha", "a1")
        );

        let mut higher = items.clone();
        higher.push(dec(
            "zeta",
            "z1",
            "file.viewer",
            SlotCardinality::Single,
            25,
            "v",
        ));
        let winner2 = resolve_single_slot(&higher, "file.viewer", &SlotResolvePolicy::default())
            .expect("winner");
        assert_eq!(winner2.extension, "zeta");
    }

    #[test]
    fn list_slot_sorts_by_order_priority_extension_id_and_enforces_caps() {
        let mut items = Vec::new();
        // agents.composer.below cap is (per_extension: 2, total: 4)
        for i in 0..3 {
            let mut d = dec(
                "ext-a",
                &format!("a-{i}"),
                "agents.composer.below",
                SlotCardinality::List,
                i,
                "v",
            );
            d.order = Some(20);
            items.push(d);
        }
        for i in 0..3 {
            let mut d = dec(
                "ext-b",
                &format!("b-{i}"),
                "agents.composer.below",
                SlotCardinality::List,
                10 - i,
                "v",
            );
            d.order = if i == 0 { None } else { Some(10) }; // default order = 100
            items.push(d);
        }
        let mut c = dec(
            "ext-c",
            "c-0",
            "agents.composer.below",
            SlotCardinality::List,
            50,
            "v",
        );
        c.order = Some(5);
        items.push(c);

        let resolved = resolve_list_slot(
            &items,
            "agents.composer.below",
            &SlotResolvePolicy::default(),
        );
        assert_eq!(
            resolved.len(),
            4,
            "total cap for agents.composer.below is 4"
        );
        let ids: Vec<&str> = resolved.iter().map(|d| d.id.as_str()).collect();
        // order 5: c-0; order 10: b-1 (prio 9), b-2 (prio 8) [ext-b hits per_ext=2]; order 20: a-2 (prio 2)
        assert_eq!(ids, vec!["c-0", "b-1", "b-2", "a-2"]);
    }

    #[test]
    fn keyed_slot_matches_case_insensitive_polish_utf8_and_wildcard_fallback() {
        let mut polish = dec(
            "ext-pl",
            "k-pl",
            "note.blockRenderer",
            SlotCardinality::Keyed,
            10,
            "render_pl",
        );
        polish.entry_key = "ZażółćGęśląJaźń_ĄĆĘŁŃÓŚŹŻ".into();

        let mut wildcard = dec(
            "ext-any",
            "k-any",
            "note.blockRenderer",
            SlotCardinality::Keyed,
            50,
            "render_any",
        );
        wildcard.entry_key = "*".into();

        let items = vec![wildcard, polish];
        // Exact match wins over higher-priority wildcard, case-insensitively with Polish diacritics
        let exact = resolve_keyed_slot(
            &items,
            "note.blockRenderer",
            "zażółćgęśląjaźń_ąćęłńóśźż",
            &SlotResolvePolicy::default(),
        )
        .expect("exact Polish UTF-8 match");
        assert_eq!(exact.id, "k-pl");

        // Unmatched key falls back to "*"
        let fallback = resolve_keyed_slot(
            &items,
            "note.blockRenderer",
            "unknown-lang",
            &SlotResolvePolicy::default(),
        )
        .expect("wildcard fallback");
        assert_eq!(fallback.id, "k-any");
    }

    #[test]
    fn chain_slot_orders_candidates_and_short_circuits_on_first_some() {
        let items = vec![
            dec(
                "b",
                "c1",
                "editor.pasteTransform",
                SlotCardinality::Chain,
                10,
                "v1",
            ),
            dec(
                "a",
                "c2",
                "editor.pasteTransform",
                SlotCardinality::Chain,
                20,
                "v2",
            ),
            dec(
                "c",
                "c3",
                "editor.pasteTransform",
                SlotCardinality::Chain,
                5,
                "v3",
            ),
        ];
        let chain = resolve_chain_slot(
            &items,
            "editor.pasteTransform",
            &SlotResolvePolicy::default(),
        );
        let ids: Vec<&str> = chain.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids, vec!["c2", "c1", "c3"]);

        let mut visited = Vec::new();
        let out = eval_chain(&chain, |d| {
            visited.push(d.id.as_str());
            if d.id == "c1" {
                Some("handled-by-c1")
            } else {
                None
            }
        });
        assert_eq!(out, Some("handled-by-c1"));
        assert_eq!(
            visited,
            vec!["c2", "c1"],
            "chain must short-circuit after first Some"
        );
    }

    #[test]
    fn wrap_slot_enforces_priority_order_cycle_guard_and_max_wrap_depth_4() {
        assert_eq!(MAX_WRAP_DEPTH, 4);
        let items = vec![
            dec(
                "ext1",
                "w1",
                "page.footer",
                SlotCardinality::Wrap,
                50,
                "wrap_v",
            ),
            // Duplicate (ext1, wrap_v) -> cycle guard skips
            dec(
                "ext1",
                "w1-dup",
                "page.footer",
                SlotCardinality::Wrap,
                45,
                "wrap_v",
            ),
            dec(
                "ext2",
                "w2",
                "page.footer",
                SlotCardinality::Wrap,
                40,
                "wrap_a",
            ),
            dec(
                "ext3",
                "w3",
                "page.footer",
                SlotCardinality::Wrap,
                30,
                "wrap_b",
            ),
            dec(
                "ext4",
                "w4",
                "page.footer",
                SlotCardinality::Wrap,
                20,
                "wrap_c",
            ),
            // 5th and 6th distinct wrappers exceed MAX_WRAP_DEPTH = 4 -> truncated
            dec(
                "ext5",
                "w5",
                "page.footer",
                SlotCardinality::Wrap,
                10,
                "wrap_d",
            ),
            dec(
                "ext6",
                "w6",
                "page.footer",
                SlotCardinality::Wrap,
                5,
                "wrap_e",
            ),
        ];

        let res = resolve_wrap_slot(&items, "page.footer", &SlotResolvePolicy::default());
        let ids: Vec<&str> = res.chain.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids, vec!["w1", "w2", "w3", "w4"]);
        assert_eq!(res.cycles_skipped, 1);
        assert_eq!(res.truncated, 2);
    }

    #[test]
    fn restricted_mode_disabled_filter_and_protected_slots_block_all_cardinalities() {
        let mut allowed = HashSet::new();
        allowed.insert("silownia".to_string());
        allowed.insert("wasm:Plugins/demo.md".to_string());

        let mut replaced = HashSet::new();
        replaced.insert("nawyki".to_string());

        let items = vec![
            dec(
                "wasm:Plugins/demo.md",
                "s1",
                "page.footer",
                SlotCardinality::Single,
                10,
                "v",
            ),
            dec(
                "wasm:Plugins/demo.md",
                "l1",
                "page.footer",
                SlotCardinality::List,
                10,
                "v",
            ),
            {
                let mut k = dec(
                    "wasm:Plugins/demo.md",
                    "k1",
                    "agents.toolCard",
                    SlotCardinality::Keyed,
                    10,
                    "v",
                );
                k.entry_key = "bash".into();
                k
            },
            dec(
                "wasm:Plugins/demo.md",
                "c1",
                "editor.pasteTransform",
                SlotCardinality::Chain,
                10,
                "v",
            ),
            dec(
                "wasm:Plugins/demo.md",
                "w1",
                "page.footer",
                SlotCardinality::Wrap,
                10,
                "v",
            ),
            // Built-in that is NOT replaced stays allowed under Restricted Mode
            dec(
                "silownia",
                "w-builtin",
                "page.footer",
                SlotCardinality::Wrap,
                5,
                "v",
            ),
            // Built-in that IS replaced is suppressed under Restricted Mode
            dec(
                "nawyki",
                "w-replaced",
                "page.footer",
                SlotCardinality::Wrap,
                9,
                "v",
            ),
            // Unapproved/disabled extension not in `allowed`
            dec(
                "wasm:Plugins/off.md",
                "w-off",
                "page.footer",
                SlotCardinality::Wrap,
                99,
                "v",
            ),
            // Protected slots settings / extensions must NEVER resolve
            dec(
                "silownia",
                "p-settings",
                "settings",
                SlotCardinality::Wrap,
                99,
                "v",
            ),
            dec(
                "silownia",
                "p-extensions",
                "extensions",
                SlotCardinality::Wrap,
                99,
                "v",
            ),
        ];

        let restricted = SlotResolvePolicy {
            restricted_mode: true,
            allowed_extensions: Some(&allowed),
            replaced_builtins: Some(&replaced),
        };
        assert!(resolve_single_slot(&items, "page.footer", &restricted).is_none());
        assert!(resolve_list_slot(&items, "page.footer", &restricted).is_empty());
        assert!(resolve_keyed_slot(&items, "agents.toolCard", "bash", &restricted).is_none());
        assert!(resolve_chain_slot(&items, "editor.pasteTransform", &restricted).is_empty());
        let wrap = resolve_wrap_slot(&items, "page.footer", &restricted);
        assert_eq!(wrap.chain.len(), 1);
        assert_eq!(wrap.chain[0].id, "w-builtin");

        // Protected slots return empty even when Restricted Mode is OFF
        let open = SlotResolvePolicy::default();
        assert!(
            resolve_wrap_slot(&items, "settings", &open)
                .chain
                .is_empty()
        );
        assert!(
            resolve_wrap_slot(&items, "extensions", &open)
                .chain
                .is_empty()
        );

        // Disabled extension filtered when allowed_extensions is provided
        let enabled_only = SlotResolvePolicy {
            restricted_mode: false,
            allowed_extensions: Some(&allowed),
            replaced_builtins: None,
        };
        let wrap_enabled = resolve_wrap_slot(&items, "page.footer", &enabled_only);
        let ids: Vec<&str> = wrap_enabled.chain.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids, vec!["w1", "w-builtin"]);
    }
}

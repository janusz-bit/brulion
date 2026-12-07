//! Keyboard shortcuts of the shell's commands (`src/app/shell/shortcutmap.h/.cpp`,
//! docs/UI.md "Custom shortcuts", docs/CODE.md "Shortcuts").
//!
//! Pure state machine: settings persistence comes in through [`ShortcutSettings`], and changes are
//! reported as [`ShortcutMapEvent::Changed`] via [`ShortcutMap::take_events`].

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::rc::Rc;
use std::sync::LazyLock;

use brulion_qt::contains_ignoring_case;
use brulion_text::fold_key;
use brulion_tr::tr;

use crate::keys::{
    ALT_MODIFIER, COMMAND_MODIFIERS, CONTROL_MODIFIER, KEY_A, KEY_BACKTAB, KEY_C, KEY_E, KEY_F1,
    KEY_F35, KEY_L, KEY_N, KEY_O, KEY_S, KEY_TAB, KEY_X, KEY_Z, KeyCombination, SHIFT_MODIFIER,
    SHORTCUT_MODIFIERS, format_chord, is_no_shortcut_key, parse_chord,
};

/// One action registered in [`ShortcutMap`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShortcutAction {
    pub id: String,
    pub title: String,
    /// Portable text (e.g. `"Ctrl+J"`), `""` for none.
    pub default_sequence: String,
    /// `""` everywhere, `"code"` Code mode only.
    pub scope: String,
}

impl ShortcutAction {
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        default_sequence: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            default_sequence: default_sequence.into(),
            scope: String::new(),
        }
    }

    pub fn with_scope(mut self, scope: impl Into<String>) -> Self {
        self.scope = scope.into();
        self
    }
}

/// One stored value under the `shortcuts` settings group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutSettingValue {
    /// A stored string (empty string = explicitly cleared).
    String(String),
    /// Any non-string value (e.g. an INI list from an unquoted comma, or a number): ignored.
    Other,
}

/// Narrow settings seam for custom shortcuts (`AppSettings::shortcutOverrides`,
/// `setShortcutOverride`, `clearShortcutOverrides`).
pub trait ShortcutSettings {
    fn shortcut_overrides(&self) -> BTreeMap<String, ShortcutSettingValue>;
    fn set_shortcut_override(&mut self, id: &str, value: Option<&str>);
    fn clear_shortcut_overrides(&mut self);
}

/// In-memory [`ShortcutSettings`] for tests and hosts without an INI file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryShortcutSettings {
    pub overrides: BTreeMap<String, ShortcutSettingValue>,
}

impl ShortcutSettings for MemoryShortcutSettings {
    fn shortcut_overrides(&self) -> BTreeMap<String, ShortcutSettingValue> {
        self.overrides.clone()
    }

    fn set_shortcut_override(&mut self, id: &str, value: Option<&str>) {
        match value {
            Some(v) => {
                self.overrides
                    .insert(id.to_owned(), ShortcutSettingValue::String(v.to_owned()));
            }
            None => {
                self.overrides.remove(id);
            }
        }
    }

    fn clear_shortcut_overrides(&mut self) {
        self.overrides.clear();
    }
}

/// Verdict kind of [`ShortcutMap::check`] / [`ShortcutMap::check_in`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutStatus {
    Ok,
    Same,
    Invalid,
    Typing,
    Reserved,
    Conflict,
    Unknown,
}

impl ShortcutStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Same => "same",
            Self::Invalid => "invalid",
            Self::Typing => "typing",
            Self::Reserved => "reserved",
            Self::Conflict => "conflict",
            Self::Unknown => "unknown",
        }
    }
}

/// Result of [`ShortcutMap::check`] / [`ShortcutMap::check_in`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutCheck {
    pub status: ShortcutStatus,
    pub message: String,
    pub sequence: String,
    pub conflict_id: String,
    pub conflict_title: String,
}

/// One active binding (`ShortcutMap::bindings` / `ShortcutMap::shell_bindings`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutBinding {
    pub id: String,
    /// Always equal to `id` (QML delegates cannot name a property `"id"`).
    pub action: String,
    pub sequence: String,
    pub scope: String,
    /// True when `scope` is empty and a `"code"` action has the same shortcut.
    pub shadowed: bool,
}

/// One row of Settings → Keyboard shortcuts (`ShortcutMap::entries`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutEntry {
    pub id: String,
    pub action: String,
    pub title: String,
    pub sequence: String,
    pub default_sequence: String,
    pub scope: String,
    pub custom: bool,
}

/// Events emitted by [`ShortcutMap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutMapEvent {
    Changed,
}

type SettingsRef = Rc<RefCell<dyn ShortcutSettings>>;

/// The reserved shortcuts map (normalized portable text -> area name), built once.
fn reserved_keys() -> &'static HashMap<String, &'static str> {
    static KEYS: LazyLock<HashMap<String, &'static str>> = LazyLock::new(|| {
        let mut out = HashMap::new();
        let mut add = |area: &'static str, sequences: &[&str]| {
            for &s in sequences {
                let n = ShortcutMap::normalize(s);
                debug_assert!(!n.is_empty(), "invalid reserved shortcut {s}");
                out.insert(n, area);
            }
        };
        add(
            "text",
            &[
                "Ctrl+A",
                "Ctrl+C",
                "Ctrl+V",
                "Ctrl+X",
                "Ctrl+Z",
                "Ctrl+Y",
                "Ctrl+Shift+Z",
                "Ctrl+Ins",
                "Shift+Ins",
                "Shift+Del",
                "Ctrl+Backspace",
                "Ctrl+Del",
                "Ctrl+Left",
                "Ctrl+Right",
                "Ctrl+Up",
                "Ctrl+Down",
                "Ctrl+Home",
                "Ctrl+End",
                "Ctrl+Shift+Left",
                "Ctrl+Shift+Right",
                "Ctrl+Shift+Up",
                "Ctrl+Shift+Down",
                "Ctrl+Shift+Home",
                "Ctrl+Shift+End",
                "Ctrl+Return",
                "Ctrl+Enter",
                "Alt+Return",
                "Alt+Enter",
                "Alt+Shift+Return",
                "Alt+Shift+Enter",
            ],
        );
        add(
            "blocks",
            &[
                "Ctrl+.",
                "Ctrl+Shift+Return",
                "Ctrl+Shift+Enter",
                "Alt+Up",
                "Alt+Down",
            ],
        );
        add(
            "drawing",
            &[
                "Ctrl+D",
                "Ctrl+]",
                "Ctrl+[",
                "Ctrl+Shift+]",
                "Ctrl+Shift+[",
                "Ctrl+Shift+}",
                "Ctrl+Shift+{",
                "Alt+H",
                "Alt+V",
                "Ctrl+0",
                "Ctrl++",
                "Ctrl+-",
                "Ctrl+=",
                "Ctrl+Shift+=",
            ],
        );
        add("pdf", &["Ctrl+G", "F3", "Shift+F3"]);
        add("canvas", &["Ctrl+Shift+G"]);
        add(
            "tabs",
            &[
                "Ctrl+1",
                "Ctrl+2",
                "Ctrl+3",
                "Ctrl+4",
                "Ctrl+5",
                "Ctrl+6",
                "Ctrl+7",
                "Ctrl+8",
                "Ctrl+9",
                "Ctrl+PgUp",
                "Ctrl+PgDown",
            ],
        );
        add("menus", &["F10", "Shift+F10"]);
        add(
            "chat",
            &[
                "Alt+1", "Alt+2", "Alt+3", "Alt+4", "Alt+5", "Alt+6", "Alt+7", "Alt+8", "Alt+9",
            ],
        );
        out
    });
    &KEYS
}

/// Ctrl+Alt with these letters is AltGr on Windows: ą ć ę ł ń ó ś ź ż on the Polish keyboard.
fn is_altgr_letter(c: KeyCombination) -> bool {
    let ctrl_alt = CONTROL_MODIFIER | ALT_MODIFIER;
    if (c.modifiers & ctrl_alt) != ctrl_alt {
        return false;
    }
    matches!(
        c.key,
        KEY_A | KEY_C | KEY_E | KEY_L | KEY_N | KEY_O | KEY_S | KEY_X | KEY_Z
    )
}

fn area_name(area: &str) -> String {
    match area {
        "text" => tr!("brulion::shell::ShortcutMap", "editing text"),
        "blocks" => tr!("brulion::shell::ShortcutMap", "blocks in the editor"),
        "drawing" => tr!("brulion::shell::ShortcutMap", "drawings"),
        "pdf" => tr!("brulion::shell::ShortcutMap", "the PDF viewer"),
        "canvas" => tr!("brulion::shell::ShortcutMap", "the canvas"),
        "tabs" => tr!("brulion::shell::ShortcutMap", "switching tabs"),
        "chat" => tr!(
            "brulion::shell::ShortcutMap",
            "opening the AI chat's conversations"
        ),
        _ => tr!("brulion::shell::ShortcutMap", "menus"),
    }
}

/// Keyboard shortcut registry with custom overrides, scopes, conflict checking and persistence.
pub struct ShortcutMap {
    settings: Option<SettingsRef>,
    actions: Vec<ShortcutAction>,
    /// Custom shortcuts: id -> portable text (`""` = explicitly none).
    custom: HashMap<String, String>,
    /// Resolved effective shortcuts: id -> portable text (only those that have one).
    effective: HashMap<String, String>,
    /// `owner_key(scope, portable text)` -> action id.
    owner: HashMap<String, String>,
    events: Vec<ShortcutMapEvent>,
}

impl fmt::Debug for ShortcutMap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShortcutMap")
            .field("has_settings", &self.settings.is_some())
            .field("actions", &self.actions.len())
            .field("custom", &self.custom)
            .field("effective", &self.effective)
            .finish()
    }
}

impl Default for ShortcutMap {
    fn default() -> Self {
        Self::new(None)
    }
}

impl ShortcutMap {
    pub fn new(settings: Option<SettingsRef>) -> Self {
        Self {
            settings,
            actions: Vec::new(),
            custom: HashMap::new(),
            effective: HashMap::new(),
            owner: HashMap::new(),
            events: Vec::new(),
        }
    }

    pub fn take_events(&mut self) -> Vec<ShortcutMapEvent> {
        std::mem::take(&mut self.events)
    }

    /// One key chord as portable text (`"ctrl+shift+f"` -> `"Ctrl+Shift+F"`); `""` for anything
    /// else.
    pub fn normalize(text: &str) -> String {
        let Some(combo) = parse_chord(text) else {
            return String::new();
        };
        let clean = KeyCombination {
            modifiers: combo.modifiers & SHORTCUT_MODIFIERS,
            key: combo.key,
        };
        let Some(out) = format_chord(clean) else {
            return String::new();
        };
        if parse_chord(&out) == Some(clean) {
            out
        } else {
            String::new()
        }
    }

    /// Where `normalized` is used without being a command (`"text"`, `"blocks"`, `"drawing"`,
    /// `"pdf"`, `"canvas"`, `"tabs"`, `"menus"`, `"chat"`, `"altgr"`), or `""` when free.
    pub fn reserved_use(normalized: &str) -> &'static str {
        let Some(combo) = parse_chord(normalized) else {
            return "";
        };
        if is_altgr_letter(combo) {
            return "altgr";
        }
        reserved_keys().get(normalized).copied().unwrap_or("")
    }

    /// [`Self::reserved_use`] for an action of `scope`: Code mode (`"code"`) may use the keys of
    /// what it never shows (drawings, PDF viewer, canvas, tabs' Ctrl+1–9, AI chat's list).
    pub fn reserved_in(normalized: &str, scope: &str) -> &'static str {
        let area = Self::reserved_use(normalized);
        if scope == "code" && matches!(area, "drawing" | "pdf" | "canvas" | "tabs" | "chat") {
            return "";
        }
        area
    }

    /// True when `normalized` types text (no Ctrl, Alt or Meta, and no function key F1–F35).
    pub fn types_text(normalized: &str) -> bool {
        let Some(combo) = parse_chord(normalized) else {
            return true;
        };
        if (combo.modifiers & COMMAND_MODIFIERS) != 0 {
            return false;
        }
        !(KEY_F1..=KEY_F35).contains(&combo.key)
    }

    fn owner_key(scope: &str, sequence: &str) -> String {
        if scope.is_empty() {
            sequence.to_owned()
        } else {
            format!("{scope}\n{sequence}")
        }
    }

    /// Register the actions in their order, then reload any stored custom shortcuts.
    pub fn set_actions(&mut self, actions: Vec<ShortcutAction>) {
        self.actions = actions;
        self.load();
    }

    pub fn actions(&self) -> &[ShortcutAction] {
        &self.actions
    }

    fn find(&self, id: &str) -> Option<&ShortcutAction> {
        self.actions.iter().find(|a| a.id == id)
    }

    fn load(&mut self) {
        self.custom.clear();
        let stored = self
            .settings
            .as_ref()
            .map(|s| s.borrow().shortcut_overrides())
            .unwrap_or_default();
        for a in &self.actions {
            let Some(ShortcutSettingValue::String(raw)) = stored.get(&a.id) else {
                continue;
            };
            let text = raw.trim();
            if text.is_empty() {
                if !a.default_sequence.is_empty() {
                    self.custom.insert(a.id.clone(), String::new());
                }
                continue;
            }
            let n = Self::normalize(text);
            if n.is_empty()
                || n == a.default_sequence
                || Self::types_text(&n)
                || !Self::reserved_in(&n, &a.scope).is_empty()
            {
                continue;
            }
            self.custom.insert(a.id.clone(), n);
        }
        self.rebuild();
    }

    fn rebuild(&mut self) {
        self.effective.clear();
        self.owner.clear();
        // Custom shortcuts first, in the actions' order: one already taken goes.
        let mut dropped = Vec::new();
        for a in &self.actions {
            let Some(seq) = self.custom.get(&a.id) else {
                continue;
            };
            if seq.is_empty() {
                continue;
            }
            let key = Self::owner_key(&a.scope, seq);
            if self.owner.contains_key(&key) {
                dropped.push(a.id.clone());
                continue;
            }
            self.owner.insert(key, a.id.clone());
            self.effective.insert(a.id.clone(), seq.clone());
        }
        for id in dropped {
            self.custom.remove(&id);
        }
        for a in &self.actions {
            if self.custom.contains_key(&a.id) || a.default_sequence.is_empty() {
                continue;
            }
            let key = Self::owner_key(&a.scope, &a.default_sequence);
            if self.owner.contains_key(&key) {
                continue;
            }
            self.owner.insert(key, a.id.clone());
            self.effective
                .insert(a.id.clone(), a.default_sequence.clone());
        }
        self.events.push(ShortcutMapEvent::Changed);
    }

    fn store(&self, id: &str) {
        if let Some(settings) = &self.settings {
            let value = self.custom.get(id).map(String::as_str);
            settings.borrow_mut().set_shortcut_override(id, value);
        }
    }

    fn set_none(&mut self, id: &str) {
        if self.default_sequence(id).is_empty() {
            self.custom.remove(id);
        } else {
            self.custom.insert(id.to_owned(), String::new());
        }
        self.store(id);
    }

    /// Map of every action that has an active shortcut (`id -> sequence`).
    pub fn sequences(&self) -> BTreeMap<String, String> {
        self.effective
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// Active bindings in action order.
    pub fn bindings(&self) -> Vec<ShortcutBinding> {
        self.actions
            .iter()
            .filter_map(|a| {
                let s = self.effective.get(&a.id)?;
                if s.is_empty() {
                    return None;
                }
                let shadowed =
                    a.scope.is_empty() && self.owner.contains_key(&Self::owner_key("code", s));
                Some(ShortcutBinding {
                    id: a.id.clone(),
                    action: a.id.clone(),
                    sequence: s.clone(),
                    scope: a.scope.clone(),
                    shadowed,
                })
            })
            .collect()
    }

    /// Bindings handled by AppShell's own shortcuts: without the views' own (`page.find`,
    /// `page.replace`, `page.source`, `page.addProperty`) and `block.copyRef` on `Ctrl+Shift+C`.
    pub fn shell_bindings(&self) -> Vec<ShortcutBinding> {
        const VIEWS_OWN: &[&str] = &[
            "page.find",
            "page.replace",
            "page.source",
            "page.addProperty",
        ];
        self.bindings()
            .into_iter()
            .filter(|b| {
                !VIEWS_OWN.contains(&b.id.as_str())
                    && !(b.id == "block.copyRef" && b.sequence == "Ctrl+Shift+C")
            })
            .collect()
    }

    pub fn custom_count(&self) -> usize {
        self.custom.len()
    }

    pub fn sequence(&self, id: &str) -> &str {
        self.effective.get(id).map_or("", String::as_str)
    }

    pub fn default_sequence(&self, id: &str) -> &str {
        self.find(id).map_or("", |a| a.default_sequence.as_str())
    }

    pub fn is_custom(&self, id: &str) -> bool {
        self.custom.contains_key(id)
    }

    /// The action whose shortcut `sequence` is (`""` for none): everywhere first, else `"code"`.
    pub fn action_for(&self, sequence: &str) -> &str {
        let n = Self::normalize(sequence);
        if let Some(everywhere) = self.owner.get(&n) {
            return everywhere.as_str();
        }
        self.owner
            .get(&Self::owner_key("code", &n))
            .map_or("", String::as_str)
    }

    /// The action of `scope` whose shortcut `sequence` is (`""` for none).
    pub fn action_in(&self, sequence: &str, scope: &str) -> &str {
        let n = Self::normalize(sequence);
        self.owner
            .get(&Self::owner_key(scope, &n))
            .map_or("", String::as_str)
    }

    pub fn scope_of(&self, id: &str) -> &str {
        self.find(id).map_or("", |a| a.scope.as_str())
    }

    pub fn title(&self, id: &str) -> &str {
        self.find(id).map_or("", |a| a.title.as_str())
    }

    /// Check whether `sequence` can be assigned to `id`.
    pub fn check(&self, id: &str, sequence: &str) -> ShortcutCheck {
        let Some(action) = self.find(id) else {
            return ShortcutCheck {
                status: ShortcutStatus::Unknown,
                message: tr!("brulion::shell::ShortcutMap", "There is no such command."),
                sequence: Self::normalize(sequence),
                conflict_id: String::new(),
                conflict_title: String::new(),
            };
        };
        let scope = action.scope.clone();
        self.judge(id, &scope, sequence)
    }

    /// Check a shortcut of `scope` that is not in the actions list yet (e.g. a project script
    /// being edited), ignoring conflicts with `except`.
    pub fn check_in(&self, scope: &str, sequence: &str, except: &str) -> ShortcutCheck {
        self.judge(except, scope, sequence)
    }

    fn judge(&self, id: &str, scope: &str, sequence: &str) -> ShortcutCheck {
        let n = Self::normalize(sequence);
        let mk = |status: ShortcutStatus,
                  message: String,
                  conflict_id: String,
                  conflict_title: String| ShortcutCheck {
            status,
            message,
            sequence: n.clone(),
            conflict_id,
            conflict_title,
        };
        if n.is_empty() {
            return mk(
                ShortcutStatus::Invalid,
                tr!(
                    "brulion::shell::ShortcutMap",
                    "“%1” is not a key combination Brulion can use: press one key with Ctrl, Alt or a function key.",
                    sequence.trim()
                ),
                String::new(),
                String::new(),
            );
        }
        if Self::types_text(&n) {
            return mk(
                ShortcutStatus::Typing,
                tr!(
                    "brulion::shell::ShortcutMap",
                    "%1 types or moves the caret in text. Add Ctrl or Alt, or use a function key (F1–F12).",
                    n
                ),
                String::new(),
                String::new(),
            );
        }
        let reserved = Self::reserved_in(&n, scope);
        if reserved == "altgr" {
            return mk(
                ShortcutStatus::Reserved,
                tr!(
                    "brulion::shell::ShortcutMap",
                    "%1 types a Polish letter on Windows (AltGr). Choose another key.",
                    n
                ),
                String::new(),
                String::new(),
            );
        }
        if !reserved.is_empty() {
            return mk(
                ShortcutStatus::Reserved,
                tr!(
                    "brulion::shell::ShortcutMap",
                    "%1 is used for %2 and cannot be a command's shortcut.",
                    n,
                    area_name(reserved)
                ),
                String::new(),
                String::new(),
            );
        }
        if !id.is_empty() && (sequence == self.sequence(id) || n == self.sequence(id)) {
            return mk(
                ShortcutStatus::Same,
                String::new(),
                String::new(),
                String::new(),
            );
        }
        if let Some(owner) = self.owner.get(&Self::owner_key(scope, &n))
            && owner != id
        {
            let owner_title = self.title(owner).to_owned();
            let msg = tr!(
                "brulion::shell::ShortcutMap",
                "%1 is already the shortcut of “%2”.",
                n,
                owner_title
            );
            return mk(ShortcutStatus::Conflict, msg, owner.clone(), owner_title);
        }
        mk(
            ShortcutStatus::Ok,
            String::new(),
            String::new(),
            String::new(),
        )
    }

    /// Assign `sequence` to `id`. Refuses conflicts unless `take_over` is true (which clears the
    /// previous owner). Persists immediately.
    pub fn assign(&mut self, id: &str, sequence: &str, take_over: bool) -> bool {
        let verdict = self.check(id, sequence);
        if verdict.status == ShortcutStatus::Same {
            return true;
        }
        if verdict.status != ShortcutStatus::Ok
            && !(verdict.status == ShortcutStatus::Conflict && take_over)
        {
            return false;
        }
        if verdict.status == ShortcutStatus::Conflict {
            self.set_none(&verdict.conflict_id);
        }
        if verdict.sequence == self.default_sequence(id) {
            self.custom.remove(id);
        } else {
            self.custom.insert(id.to_owned(), verdict.sequence);
        }
        self.store(id);
        self.rebuild();
        true
    }

    /// Clear `id`'s shortcut (set to none).
    pub fn clear(&mut self, id: &str) {
        if self.find(id).is_none() || self.sequence(id).is_empty() {
            return;
        }
        self.set_none(id);
        self.rebuild();
    }

    /// Reset `id` to its default shortcut. If another action held that default shortcut, it is
    /// cleared and its id is returned (else `""`).
    pub fn reset(&mut self, id: &str) -> String {
        let Some((scope, default_seq)) = self
            .find(id)
            .map(|a| (a.scope.clone(), a.default_sequence.clone()))
        else {
            return String::new();
        };
        if !self.custom.contains_key(id) {
            return String::new();
        }
        let mut loser = self
            .owner
            .get(&Self::owner_key(&scope, &default_seq))
            .cloned()
            .unwrap_or_default();
        if loser == id {
            loser.clear();
        }
        if !loser.is_empty() {
            self.set_none(&loser);
        }
        self.custom.remove(id);
        self.store(id);
        self.rebuild();
        loser
    }

    /// Reset every action back to its default shortcut.
    pub fn reset_all(&mut self) {
        self.custom.clear();
        if let Some(settings) = &self.settings {
            settings.borrow_mut().clear_shortcut_overrides();
        }
        self.rebuild();
    }

    /// Filtered entries for Settings → Keyboard shortcuts / the shortcuts sheet.
    pub fn entries(&self, query: &str, assigned_only: bool) -> Vec<ShortcutEntry> {
        let q = fold_key(query.trim());
        self.actions
            .iter()
            .filter_map(|a| {
                let s = self.sequence(&a.id);
                if assigned_only && s.is_empty() {
                    return None;
                }
                if !q.is_empty()
                    && !fold_key(&a.title).contains(&q)
                    && !contains_ignoring_case(&a.id, &q)
                    && !contains_ignoring_case(s, &q)
                {
                    return None;
                }
                Some(ShortcutEntry {
                    id: a.id.clone(),
                    action: a.id.clone(),
                    title: a.title.clone(),
                    sequence: s.to_owned(),
                    default_sequence: a.default_sequence.clone(),
                    scope: a.scope.clone(),
                    custom: self.custom.contains_key(&a.id),
                })
            })
            .collect()
    }

    /// Convert a key press (`Qt::Key` and `Qt::KeyboardModifiers` bitmask) to a normalized
    /// portable sequence (`""` for a lone modifier or unknown key).
    pub fn sequence_for_key(key: i32, modifiers: i32) -> String {
        if is_no_shortcut_key(key) {
            return String::new();
        }
        let mut mods = modifiers & SHORTCUT_MODIFIERS;
        let mut k = key;
        if k == KEY_BACKTAB {
            k = KEY_TAB;
            mods |= SHIFT_MODIFIER;
        }
        let Some(formatted) = format_chord(KeyCombination {
            modifiers: mods,
            key: k,
        }) else {
            return String::new();
        };
        Self::normalize(&formatted)
    }
}

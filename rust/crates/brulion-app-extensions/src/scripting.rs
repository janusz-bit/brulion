//! App scripting and live changes (`appscripting.{h,cpp}` + route/sidebar helpers from
//! `navigation.cpp` and `appsettings.cpp`; docs/EXTENSIONS.md "The app (`brulion.app`)").
//!
//! Handles `brulion.app.*` operations, device and notebook settings validation, theme layer
//! composition (page theme -> extension themes -> live client themes), slot contribution
//! activation, toast action buttons, and undoable live changes (`changes`, `live_clients`,
//! `revert`).

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;

use brulion_canvas::is_canvas_path;
use brulion_dates::iso_date;
use brulion_extensions::appapi::{
    ThemeLayer, app_operations, merged_theme, normalized_theme_color, notebook_setting,
    notebook_setting_change, notebook_setting_value, notebook_settings, theme_layer_table,
};
use brulion_extensions::text::left;
use brulion_extensions::{ThemeInfo, Variant, VariantExt, VariantMap, vmap, vtext};
use brulion_markdown::types::NoteMode;
use brulion_notebook::vault_config_json;
use brulion_periodic::{Period, is_usable_format};
use brulion_qtjson::{Object as JsonObject, Value as JsonValue};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::strings::utf16_len;
use brulion_vault::config::{VaultConfig, apply_flashcards_config, is_usable_journal_format};
use jiff::civil::Time;

use crate::events::ScriptingEvent;
use crate::host::{Clock, ScriptingHost, SystemClock};
use crate::workspace_extensions::WorkspaceExtensions;

/// Sidebar item keys accepted by the `sidebarHidden` setting (`AppSettings::sidebarItems`).
pub fn sidebar_items() -> &'static [&'static str] {
    &[
        "journals",
        "calendar",
        "tasks",
        "habits",
        "gym",
        "flashcards",
        "allPages",
        "tags",
        "graph",
        "search",
        "favorites",
        "recent",
    ]
}

/// Sidebar section ids accepted by `sidebarSections` (`AppSettings::sidebarSectionIds`).
pub fn sidebar_section_ids() -> &'static [&'static str] {
    &["pages", "favorites", "recent"]
}

/// Bottom navigation views accepted by `bottomNav` (`AppSettings::bottomNavViews`).
pub fn bottom_nav_views() -> &'static [&'static str] {
    &[
        "journals",
        "calendar",
        "search",
        "tasks",
        "habits",
        "gym",
        "flashcards",
        "allPages",
        "tags",
        "graph",
    ]
}

/// Valid navigation route view names (`navigation.cpp`'s `routeViews`).
pub fn route_views() -> &'static [&'static str] {
    &[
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
    ]
}

/// Normalizes a navigation route map (`navigation.cpp`'s `normalizeRoute`).
/// Returns an empty map if the route is invalid or missing required parameters.
pub fn normalize_route(route: &VariantMap) -> VariantMap {
    let mut view = route
        .get("view")
        .map(Variant::to_qstring)
        .unwrap_or_default();
    if view == "home" {
        view = "journals".into();
    }
    if !route_views().contains(&view.as_str()) {
        return VariantMap::new();
    }
    let mut out = VariantMap::new();
    out.insert("view".into(), vtext(&view));
    for (key, v) in route {
        if key == "view" {
            continue;
        }
        if key == "line" {
            let line = match v {
                Variant::Int(n) => Some(*n),
                Variant::Double(d) if d.is_finite() => Some(*d as i64),
                Variant::String(s) => s.trim().parse::<i64>().ok(),
                _ => None,
            };
            if let Some(line) = line
                && line >= 0
            {
                out.insert("line".into(), Variant::Int(line));
            }
            continue;
        }
        if v.is_null() {
            continue;
        }
        if let Variant::String(s) = v
            && s.is_empty()
        {
            continue;
        }
        out.insert(key.clone(), v.clone());
    }
    if matches!(view.as_str(), "page" | "history" | "drawing" | "canvas")
        && out
            .get("path")
            .map(Variant::to_qstring)
            .unwrap_or_default()
            .is_empty()
    {
        return VariantMap::new();
    }
    if view == "page" {
        let path = out.get("path").map(Variant::to_qstring).unwrap_or_default();
        if is_canvas_path(&path) {
            if out.get("asFile").is_some_and(VariantExt::to_bool) {
                out.remove("asFile");
            } else {
                out.insert("view".into(), vtext("canvas"));
                out.remove("heading");
                out.remove("blockId");
            }
        }
    }
    if view == "journal" {
        let date_str = out.get("date").map(Variant::to_qstring).unwrap_or_default();
        let Some((y, m, d)) = brulion_qt::date_from_iso(&date_str) else {
            return VariantMap::new();
        };
        let Some(date) = brulion_dates::make_date(i64::from(y), i64::from(m), i64::from(d)) else {
            return VariantMap::new();
        };
        out.insert("date".into(), vtext(iso_date(date)));
    }
    if view == "tag"
        && out
            .get("tag")
            .map(Variant::to_qstring)
            .unwrap_or_default()
            .is_empty()
    {
        out.insert("view".into(), vtext("tags"));
    }
    out
}

/// Whether two normalized routes are identical (comparing values as strings, matching C++ `sameRoute`).
pub fn same_route(a: &VariantMap, b: &VariantMap) -> bool {
    if a.len() != b.len() {
        return false;
    }
    for (k, v) in a {
        let Some(other) = b.get(k) else {
            return false;
        };
        if v.to_qstring() != other.to_qstring() {
            return false;
        }
    }
    true
}

/// Specification of one scriptable setting (`SettingSpec` in `appscripting.h`).
#[derive(Debug, Clone, PartialEq)]
pub struct SettingSpec {
    pub key: String,
    pub group: String,
    /// `"choice"` | `"toggle"` | `"number"` | `"color"` | `"text"` | `"list"` | `"path"`.
    pub kind: String,
    /// Property name on the host settings / app object (or config key for notebook settings).
    pub property: String,
    pub options: Vec<String>,
    pub min: f64,
    pub max: f64,
    pub integer: bool,
    /// Exact required list length (`0` = any length).
    pub list_size: usize,
    pub label: String,
    /// Lives on the app controller rather than `AppSettings`.
    pub on_app: bool,
    /// Writing it reloads extensions, so it is deferred until after the call.
    pub deferred: bool,
    /// Notebook setting (`.brulion/config.json`) rather than a device setting.
    pub notebook: bool,
}

fn choice(key: &str, group: &str, property: &str, options: &[&str], label: &str) -> SettingSpec {
    SettingSpec {
        key: key.into(),
        group: group.into(),
        kind: "choice".into(),
        property: property.into(),
        options: options.iter().map(|s| (*s).to_string()).collect(),
        min: 0.0,
        max: 0.0,
        integer: false,
        list_size: 0,
        label: label.into(),
        on_app: false,
        deferred: false,
        notebook: false,
    }
}

fn toggle(key: &str, group: &str, property: &str, label: &str) -> SettingSpec {
    SettingSpec {
        key: key.into(),
        group: group.into(),
        kind: "toggle".into(),
        property: property.into(),
        options: Vec::new(),
        min: 0.0,
        max: 0.0,
        integer: false,
        list_size: 0,
        label: label.into(),
        on_app: false,
        deferred: false,
        notebook: false,
    }
}

fn number(
    key: &str,
    group: &str,
    property: &str,
    min: f64,
    max: f64,
    integer: bool,
    label: &str,
) -> SettingSpec {
    SettingSpec {
        key: key.into(),
        group: group.into(),
        kind: "number".into(),
        property: property.into(),
        options: Vec::new(),
        min,
        max,
        integer,
        list_size: 0,
        label: label.into(),
        on_app: false,
        deferred: false,
        notebook: false,
    }
}

fn text_spec(key: &str, group: &str, property: &str, label: &str, kind: &str) -> SettingSpec {
    SettingSpec {
        key: key.into(),
        group: group.into(),
        kind: kind.into(),
        property: property.into(),
        options: Vec::new(),
        min: 0.0,
        max: 0.0,
        integer: false,
        list_size: 0,
        label: label.into(),
        on_app: false,
        deferred: false,
        notebook: false,
    }
}

fn list_spec(
    key: &str,
    group: &str,
    property: &str,
    options: &[&str],
    size: usize,
    label: &str,
) -> SettingSpec {
    SettingSpec {
        key: key.into(),
        group: group.into(),
        kind: "list".into(),
        property: property.into(),
        options: options.iter().map(|s| (*s).to_string()).collect(),
        min: 0.0,
        max: 0.0,
        integer: false,
        list_size: size,
        label: label.into(),
        on_app: false,
        deferred: false,
        notebook: false,
    }
}

fn make_specs() -> Vec<SettingSpec> {
    let mut specs = vec![
        // Appearance
        choice(
            "theme",
            "appearance",
            "themeMode",
            &["system", "light", "dark"],
            "the theme's mode",
        ),
        choice(
            "accent",
            "appearance",
            "accentColor",
            &[
                "coral", "red", "blue", "green", "teal", "violet", "graphite", "custom",
            ],
            "the accent colour (custom: customAccent)",
        ),
        text_spec(
            "customAccent",
            "appearance",
            "customAccent",
            "the custom accent colour, \"#rrggbb\"",
            "color",
        ),
        choice(
            "lightSurface",
            "appearance",
            "lightSurface",
            &["paper", "white"],
            "the light background",
        ),
        choice(
            "darkSurface",
            "appearance",
            "darkSurface",
            &["graphite", "ink", "black", "slate"],
            "the dark background",
        ),
        choice(
            "density",
            "appearance",
            "density",
            &["comfortable", "compact"],
            "the density of controls and rows (desktop)",
        ),
        number(
            "fontScale",
            "appearance",
            "fontScale",
            0.85,
            1.4,
            false,
            "the interface's text size, a factor",
        ),
        text_spec(
            "uiFont",
            "appearance",
            "uiFontFamily",
            "the interface's font family (\"\": the default)",
            "text",
        ),
        toggle(
            "reducedMotion",
            "appearance",
            "reducedMotion",
            "no animations",
        ),
        // Layout
        list_spec(
            "sidebarHidden",
            "layout",
            "sidebarHidden",
            sidebar_items(),
            0,
            "the sidebar's entries that are hidden",
        ),
        list_spec(
            "sidebarSections",
            "layout",
            "sidebarSections",
            sidebar_section_ids(),
            0,
            "the sidebar's sections in their order",
        ),
        list_spec(
            "bottomNav",
            "layout",
            "bottomNavTabs",
            bottom_nav_views(),
            5,
            "the phone's bottom navigation: five views",
        ),
        toggle(
            "railExpands",
            "layout",
            "railExpands",
            "the rail of views widens with their names under the pointer (desktop)",
        ),
    ];

    let mut status_bar = toggle(
        "statusBar",
        "layout",
        "statusBarShown",
        "the status bar (desktop)",
    );
    status_bar.on_app = true;
    specs.push(status_bar);

    let mut side_panel = toggle("sidePanel", "layout", "sidePanelVisible", "the side panel");
    side_panel.on_app = true;
    specs.push(side_panel);

    // Editor
    specs.extend([
        choice(
            "editorFont",
            "editor",
            "editorFont",
            &["sans", "serif"],
            "the notes' font",
        ),
        text_spec(
            "editorFontFamily",
            "editor",
            "editorFontFamily",
            "a font family for notes (\"\": editorFont decides)",
            "text",
        ),
        text_spec(
            "monoFont",
            "editor",
            "editorMonoFamily",
            "the code's font family (\"\": the default)",
            "text",
        ),
        number(
            "editorFontSize",
            "editor",
            "editorFontSize",
            12.0,
            28.0,
            true,
            "the notes' text size in px",
        ),
        number(
            "editorWidth",
            "editor",
            "editorWidth",
            0.0,
            1600.0,
            true,
            "the text column's width in px (480 … 1600; 0: the full width)",
        ),
        choice(
            "lineSpacing",
            "editor",
            "editorLineSpacing",
            &["compact", "normal", "relaxed"],
            "the notes' line spacing",
        ),
        toggle(
            "sourceMode",
            "editor",
            "editorSourceMode",
            "pages open as Markdown source",
        ),
        toggle(
            "propertiesExpanded",
            "editor",
            "propertiesExpanded",
            "the page properties open expanded",
        ),
        toggle(
            "webPictures",
            "editor",
            "webPicturesShown",
            "pictures from the internet shown without asking",
        ),
        toggle(
            "pictureFrames",
            "editor",
            "pictureFrames",
            "a frame around the pictures in notes",
        ),
        toggle(
            "lightPictureBacking",
            "editor",
            "lightPictureBacking",
            "a light background under pictures in a dark theme",
        ),
        toggle(
            "codeLineNumbers",
            "editor",
            "codeLineNumbers",
            "line numbers beside code blocks",
        ),
        toggle(
            "taskStatusHistory",
            "editor",
            "taskStatusHistory",
            "a task's status changes are noted",
        ),
        toggle("spellCheck", "editor", "spellCheck", "spell checking"),
        toggle(
            "wordCount",
            "editor",
            "wordCountShown",
            "the word count in a page's corner",
        ),
        toggle(
            "focusMode",
            "editor",
            "focusMode",
            "focus mode: the text column alone",
        ),
        toggle(
            "readingMode",
            "editor",
            "readingMode",
            "reading mode: notes are not edited",
        ),
        toggle(
            "typewriter",
            "editor",
            "typewriterScrolling",
            "typewriter scrolling",
        ),
        toggle("vim", "editor", "vimMode", "Vim keys"),
    ]);

    // Built-in extensions (deferred)
    for (key, property, label) in [
        ("gym", "gymEnabled", "the gym"),
        ("habits", "habitsEnabled", "the habits"),
        ("flashcards", "flashcardsEnabled", "the flashcards"),
        ("assistant", "assistantEnabled", "the AI assistant"),
    ] {
        let mut s = toggle(key, "extensions", property, label);
        s.deferred = true;
        specs.push(s);
    }

    // Reminders & App
    specs.extend([
        toggle(
            "reminders",
            "reminders",
            "remindersEnabled",
            "reminders and alarms",
        ),
        number(
            "snoozeMinutes",
            "reminders",
            "snoozeMinutes",
            1.0,
            120.0,
            true,
            "a snooze, in minutes",
        ),
        number(
            "alarmRingMinutes",
            "reminders",
            "alarmRingMinutes",
            1.0,
            60.0,
            true,
            "how long an alarm rings",
        ),
        toggle(
            "notifyMissed",
            "reminders",
            "notifyMissed",
            "missed reminders are shown",
        ),
        toggle(
            "closeToTray",
            "app",
            "closeToTray",
            "closing the window keeps Brulion in the tray",
        ),
        choice(
            "trayClick",
            "app",
            "trayClick",
            &["calendar", "window"],
            "what a click on the tray icon opens",
        ),
    ]);

    specs
}

fn make_notebook_specs() -> Vec<SettingSpec> {
    notebook_settings()
        .iter()
        .map(|n| SettingSpec {
            key: n.key.into(),
            group: "notebook".into(),
            kind: n.kind.into(),
            property: n.key.into(),
            options: n.options.iter().map(|o| (*o).to_string()).collect(),
            min: 0.0,
            max: 0.0,
            integer: false,
            list_size: 0,
            label: n.label.into(),
            on_app: false,
            deferred: false,
            notebook: true,
        })
        .collect()
}

/// Every device setting spec, in Settings order.
pub fn setting_specs() -> &'static [SettingSpec] {
    static SPECS: OnceLock<Vec<SettingSpec>> = OnceLock::new();
    SPECS.get_or_init(make_specs)
}

/// Every notebook setting spec, in Settings -> Notebook order.
pub fn notebook_setting_specs() -> &'static [SettingSpec] {
    static SPECS: OnceLock<Vec<SettingSpec>> = OnceLock::new();
    SPECS.get_or_init(make_notebook_specs)
}

/// Look up a device or notebook setting spec by exact key.
pub fn setting_spec(key: &str) -> Option<&'static SettingSpec> {
    setting_specs()
        .iter()
        .chain(notebook_setting_specs().iter())
        .find(|s| s.key == key)
}

/// Case-insensitive Levenshtein edit distance (used for "did you mean" suggestions).
#[allow(clippy::needless_range_loop)]
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let same = a[i - 1].to_lowercase().eq(b[j - 1].to_lowercase());
            let cost = usize::from(!same);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

fn nearest(name: &str, names: &[&str]) -> Option<String> {
    let mut best: Option<&str> = None;
    let mut best_distance = 4;
    for &candidate in names {
        let d = edit_distance(name, candidate);
        if d < best_distance {
            best_distance = d;
            best = Some(candidate);
        }
    }
    best.map(str::to_string)
}

fn unknown_with(what: &str, name: &str, names: &[&str]) -> String {
    match nearest(name, names) {
        Some(near) => format!("no {what} “{name}” (did you mean “{near}”?)"),
        None => format!("no {what} “{name}”"),
    }
}

/// Strip the `"live:"` prefix from a live client identity.
pub fn client_name(who: &str) -> &str {
    who.strip_prefix("live:").unwrap_or(who)
}

/// Whether `who` identifies a live scripting client (`"live:<name>"`).
pub fn is_live_who(who: &str) -> bool {
    who.starts_with("live:")
}

/// Convert a `brulion_qtjson::Object` into a `VariantMap`.
pub fn json_object_to_variant_map(obj: &JsonObject) -> VariantMap {
    let mut out = VariantMap::new();
    for (k, v) in obj.iter() {
        out.insert(k.as_str().to_string(), json_value_to_variant(v));
    }
    out
}

fn json_value_to_variant(v: &JsonValue) -> Variant {
    match v {
        JsonValue::Null | JsonValue::Undefined => Variant::Null,
        JsonValue::Bool(b) => Variant::Bool(*b),
        JsonValue::Integer(n) => Variant::Int(*n),
        JsonValue::Double(d) => Variant::Double(*d),
        JsonValue::String(s) => Variant::String(s.as_str().to_string()),
        JsonValue::Array(items) => Variant::List(items.iter().map(json_value_to_variant).collect()),
        JsonValue::Object(obj) => Variant::Map(json_object_to_variant_map(obj)),
    }
}

/// Apply a `notebook_setting_change` patch map to a [`VaultConfig`], validating formats, times,
/// modes, weekdays, flashcards, and theme page paths as `Workspace::setConfig` does.
pub fn apply_vault_config_patch(config: &mut VaultConfig, patch: &VariantMap) -> bool {
    let mut next = config.clone();
    for (key, value) in patch {
        match key.as_str() {
            "journalsFolder" => next.journals_folder = paths::normalize(&value.to_qstring()),
            "journalFileFormat" => {
                let fmt = value.to_qstring();
                let fmt = fmt.trim();
                if !is_usable_journal_format(fmt) {
                    return false;
                }
                next.journal_file_format = fmt.to_string();
            }
            "newPagesFolder" => next.new_pages_folder = paths::normalize(&value.to_qstring()),
            "attachmentsFolder" => next.attachments_folder = paths::normalize(&value.to_qstring()),
            "templatesFolder" => next.templates_folder = paths::normalize(&value.to_qstring()),
            "journalTemplate" => next.journal_template = paths::normalize(&value.to_qstring()),
            "weeklyFolder" => next.weekly_folder = paths::normalize(&value.to_qstring()),
            "weeklyFileFormat" => {
                let fmt = value.to_qstring();
                let fmt = fmt.trim();
                if !is_usable_format(Period::Week, fmt) {
                    return false;
                }
                next.weekly_file_format = fmt.to_string();
            }
            "weeklyTemplate" => next.weekly_template = paths::normalize(&value.to_qstring()),
            "monthlyFolder" => next.monthly_folder = paths::normalize(&value.to_qstring()),
            "monthlyFileFormat" => {
                let fmt = value.to_qstring();
                let fmt = fmt.trim();
                if !is_usable_format(Period::Month, fmt) {
                    return false;
                }
                next.monthly_file_format = fmt.to_string();
            }
            "monthlyTemplate" => next.monthly_template = paths::normalize(&value.to_qstring()),
            "defaultReminderTime" => {
                let text = value.to_qstring();
                let Some((hh, mm)) = parse_hh_mm(text.trim()) else {
                    return false;
                };
                let Ok(time) = Time::new(hh, mm, 0, 0) else {
                    return false;
                };
                next.default_reminder_time = time;
            }
            "weekStartsOn" => {
                let day = value.to_i64();
                if !(1..=7).contains(&day) {
                    return false;
                }
                next.week_starts_on = day as u8;
            }
            "journalMode" => match value.to_qstring().to_lowercase().as_str() {
                "outline" => next.journal_mode = NoteMode::Outline,
                "document" => next.journal_mode = NoteMode::Document,
                _ => return false,
            },
            "pageMode" => match value.to_qstring().to_lowercase().as_str() {
                "outline" => next.page_mode = NoteMode::Outline,
                "document" => next.page_mode = NoteMode::Document,
                _ => return false,
            },
            "flashcards" => {
                let Variant::Map(fc_map) = value else {
                    return false;
                };
                if !apply_flashcards_config(&mut next.flashcards, fc_map) {
                    return false;
                }
            }
            "themePage" => {
                let path = paths::normalize(&value.to_qstring());
                if !path.is_empty() && !paths::is_markdown(&path) {
                    return false;
                }
                next.theme_page = path;
            }
            _ => return false,
        }
    }
    *config = next;
    true
}

fn parse_hh_mm(s: &str) -> Option<(i8, i8)> {
    let (h, m) = s.split_once(':')?;
    if !(1..=2).contains(&h.len()) || m.len() != 2 {
        return None;
    }
    if !h.bytes().all(|b| b.is_ascii_digit()) || !m.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hh: i8 = h.parse().ok()?;
    let mm: i8 = m.parse().ok()?;
    if (0..=23).contains(&hh) && (0..=59).contains(&mm) {
        Some((hh, mm))
    } else {
        None
    }
}

/// A deferred action scheduled by `AppScripting::call` (executed after the current Luau call via
/// [`AppScripting::flush_deferred`]).
#[derive(Debug, Clone, PartialEq)]
pub enum DeferredAction {
    SetDeviceSetting {
        key: String,
        value: Variant,
    },
    Navigate(VariantMap),
    OpenPage {
        page: String,
        line: Option<usize>,
        side: bool,
    },
    Back,
    RunCommand(String),
    Toast {
        text: String,
        tone: String,
        button_label: String,
        button_extension: String,
        button_command: String,
    },
}

/// Pending toast action button waiting to be clicked or dismissed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingToastButton {
    pub id: i64,
    pub extension: String,
    pub command: String,
}

/// Undo callback for non-setting/non-theme live changes (such as `load_live`).
pub type LiveUndoFn = Box<dyn FnMut()>;

struct LiveChange {
    at: String,
    who: String,
    kind: String,
    key: String,
    before: Variant,
    after: Variant,
    undo: Option<LiveUndoFn>,
}

/// UI-free controller for `brulion.app.*`, theme override layering, UI slot activation, and
/// revertable live scripting (`AppScripting` in `appscripting.{h,cpp}`).
pub struct AppScripting {
    clock: Rc<dyn Clock>,
    extension_themes: Vec<ThemeInfo>,
    live_themes: Vec<(String, ThemeLayer)>,
    page_theme_path: String,
    page_theme: ThemeLayer,
    changes: Vec<LiveChange>,
    live_revision: i64,
    deferred: Vec<DeferredAction>,
    toast_buttons: HashMap<i64, PendingToastButton>,
    next_toast_id: i64,
    ui_state: VariantMap,
    events: Vec<ScriptingEvent>,
}

impl std::fmt::Debug for AppScripting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppScripting")
            .field("live_revision", &self.live_revision)
            .field("changes", &self.changes.len())
            .field("extension_themes", &self.extension_themes.len())
            .field("live_themes", &self.live_themes.len())
            .field("page_theme_path", &self.page_theme_path)
            .field("deferred", &self.deferred.len())
            .field("toast_buttons", &self.toast_buttons.len())
            .finish()
    }
}

impl Default for AppScripting {
    fn default() -> Self {
        Self::new(Rc::new(SystemClock::new()))
    }
}

impl AppScripting {
    pub fn new(clock: Rc<dyn Clock>) -> Self {
        Self {
            clock,
            extension_themes: Vec::new(),
            live_themes: Vec::new(),
            page_theme_path: String::new(),
            page_theme: ThemeLayer::default(),
            changes: Vec::new(),
            live_revision: 0,
            deferred: Vec::new(),
            toast_buttons: HashMap::new(),
            next_toast_id: 1,
            ui_state: VariantMap::new(),
            events: Vec::new(),
        }
    }

    /// Optional extra UI viewport metrics merged into `brulion.app.state()` (`dark`, `narrow`,
    /// `width`, `height`, `platform`, `version`, `touch`).
    pub fn set_ui_state(&mut self, state: VariantMap) {
        self.ui_state = state;
    }

    pub fn live_revision(&self) -> i64 {
        self.live_revision
    }

    pub fn pending_toast_button_count(&self) -> usize {
        self.toast_buttons.len()
    }

    pub fn pending_deferred_count(&self) -> usize {
        self.deferred.len()
    }

    /// Drain queued events.
    pub fn take_events(&mut self) -> Vec<ScriptingEvent> {
        std::mem::take(&mut self.events)
    }

    /// Drain queued deferred actions so the host can apply them after the Luau call returns.
    pub fn take_deferred(&mut self) -> Vec<DeferredAction> {
        std::mem::take(&mut self.deferred)
    }

    /// Execute all queued deferred actions immediately against `host`, emitting corresponding
    /// [`ScriptingEvent`]s (and registering any toast action buttons).
    pub fn flush_deferred(&mut self, host: &mut dyn ScriptingHost) {
        let actions = self.take_deferred();
        for action in actions {
            match action {
                DeferredAction::SetDeviceSetting { key, value } => {
                    if let Err(err) = host.set_device_setting(&key, &value) {
                        log::warn!("brulion.app.set: {key} was not written: {err}");
                    }
                }
                DeferredAction::Navigate(route) => {
                    self.events.push(ScriptingEvent::Navigate(route));
                }
                DeferredAction::OpenPage { page, line, side } => {
                    self.events
                        .push(ScriptingEvent::OpenPage { page, line, side });
                }
                DeferredAction::Back => {
                    self.events.push(ScriptingEvent::Back);
                }
                DeferredAction::RunCommand(id) => {
                    self.events.push(ScriptingEvent::RunCommand(id));
                }
                DeferredAction::Toast {
                    text,
                    tone,
                    button_label,
                    button_extension,
                    button_command,
                } => {
                    let button_id = if button_label.is_empty() || button_command.is_empty() {
                        0
                    } else {
                        let id = self.next_toast_id;
                        self.next_toast_id += 1;
                        self.toast_buttons.insert(
                            id,
                            PendingToastButton {
                                id,
                                extension: button_extension,
                                command: button_command,
                            },
                        );
                        id
                    };
                    self.events.push(ScriptingEvent::Toast {
                        text,
                        tone,
                        button_label,
                        button_id,
                    });
                }
            }
        }
    }

    /// Called by the UI when the user clicks a toast action button. Consumes the waiting entry
    /// (fires once) and returns `(extension, command)` to run.
    pub fn on_toast_action(&mut self, button_id: i64) -> Option<(String, String)> {
        self.toast_buttons
            .remove(&button_id)
            .map(|b| (b.extension, b.command))
    }

    /// Called by the UI when a toast is dismissed without clicking its action button.
    pub fn on_toast_removed(&mut self, button_id: i64) -> bool {
        self.toast_buttons.remove(&button_id).is_some()
    }

    // ---- settings -------------------------------------------------------------------------------

    fn read_setting(&self, host: &dyn ScriptingHost, spec: &SettingSpec) -> Variant {
        if spec.notebook {
            let Some(cfg) = host.vault_config() else {
                return Variant::Null;
            };
            let Some(ns) = notebook_setting(&spec.key) else {
                return Variant::Null;
            };
            let json = vault_config_json(&cfg);
            let map = json_object_to_variant_map(&json);
            return notebook_setting_value(ns, &map);
        }
        let v = host.device_setting(&spec.key);
        match spec.kind.as_str() {
            "number" => {
                if spec.integer {
                    Variant::Int(v.to_i64())
                } else {
                    Variant::Double(v.to_f64())
                }
            }
            "list" => Variant::StringList(v.to_string_list()),
            "toggle" => Variant::Bool(v.to_bool()),
            _ => Variant::String(v.to_qstring()),
        }
    }

    fn write_setting(
        &self,
        host: &mut dyn ScriptingHost,
        spec: &SettingSpec,
        value: &Variant,
    ) -> bool {
        if spec.notebook {
            let Some(ns) = notebook_setting(&spec.key) else {
                return false;
            };
            let Some(mut cfg) = host.vault_config() else {
                return false;
            };
            let patch = notebook_setting_change(ns, value);
            if !apply_vault_config_patch(&mut cfg, &patch) {
                return false;
            }
            return host.save_vault_config(&cfg).is_ok();
        }
        host.set_device_setting(&spec.key, value).is_ok()
    }

    /// List all visible settings (device settings + notebook settings when a notebook is open).
    pub fn settings(&self, host: &dyn ScriptingHost) -> Vec<Variant> {
        let mut specs: Vec<&SettingSpec> = setting_specs().iter().collect();
        if host.is_notebook_open() {
            specs.extend(notebook_setting_specs().iter());
        }
        specs
            .into_iter()
            .map(|s| {
                let mut row = VariantMap::new();
                row.insert("key".into(), vtext(&s.key));
                row.insert(
                    "scope".into(),
                    vtext(if s.notebook { "notebook" } else { "device" }),
                );
                row.insert("group".into(), vtext(&s.group));
                row.insert("kind".into(), vtext(&s.kind));
                row.insert("label".into(), vtext(&s.label));
                row.insert("value".into(), self.read_setting(host, s));
                if !s.options.is_empty() {
                    row.insert("options".into(), Variant::StringList(s.options.clone()));
                }
                if s.kind == "number" {
                    row.insert("min".into(), Variant::Double(s.min));
                    row.insert("max".into(), Variant::Double(s.max));
                }
                if s.list_size > 0 {
                    row.insert("size".into(), Variant::Int(s.list_size as i64));
                }
                Variant::Map(row)
            })
            .collect()
    }

    /// Read a single setting by key.
    pub fn setting(&self, host: &dyn ScriptingHost, key: &str) -> Result<Variant, String> {
        let Some(spec) = setting_spec(key) else {
            let keys: Vec<&str> = setting_specs()
                .iter()
                .chain(notebook_setting_specs().iter())
                .map(|s| s.key.as_str())
                .collect();
            return Err(unknown_with("setting", key, &keys));
        };
        if spec.notebook && !host.is_notebook_open() {
            return Err(format!(
                "“{key}” is a setting of the notebook, and no notebook is open"
            ));
        }
        Ok(self.read_setting(host, spec))
    }

    /// Validate and apply a setting change, recording it for revert if `who_set` (or its live
    /// owner) is a live client.
    pub fn set_setting(
        &mut self,
        host: &mut dyn ScriptingHost,
        who_set: &str,
        live_owner: Option<&str>,
        key: &str,
        value: &Variant,
    ) -> Result<(), String> {
        let Some(spec) = setting_spec(key) else {
            return self.setting(host, key).map(|_| ());
        };
        let normalized = validate_setting_value(host, spec, value)?;
        if spec.notebook && !host.is_notebook_open() {
            return Err(format!(
                "“{key}” is a setting of the notebook, and no notebook is open"
            ));
        }
        let before = self.read_setting(host, spec);
        if before == normalized {
            return Ok(());
        }
        let live = if is_live_who(who_set) {
            who_set.to_string()
        } else {
            live_owner.unwrap_or_default().to_string()
        };
        if spec.notebook {
            if !self.write_setting(host, spec, &normalized) {
                return Err(format!(
                    "“{key}” cannot be {} in this notebook",
                    left(&normalized.to_qstring(), 60)
                ));
            }
        } else if spec.deferred {
            self.deferred.push(DeferredAction::SetDeviceSetting {
                key: spec.key.clone(),
                value: normalized.clone(),
            });
        } else if !self.write_setting(host, spec, &normalized) {
            log::warn!("brulion.app.set: {} was not written", spec.key);
        }

        if !live.is_empty() {
            self.changes.push(LiveChange {
                at: format_iso_datetime(self.clock.now()),
                who: live,
                kind: "setting".into(),
                key: key.to_string(),
                before,
                after: normalized,
                undo: None,
            });
            self.live_revision += 1;
            self.events.push(ScriptingEvent::LiveChanged);
        }
        Ok(())
    }

    /// Snapshot of current app state (`brulion.app.state()`).
    pub fn state(&self, host: &dyn ScriptingHost) -> VariantMap {
        let route = host.current_route();
        let view = route
            .get("view")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        let mut out = VariantMap::new();
        out.insert("view".into(), vtext(view));
        out.insert("route".into(), Variant::Map(route.clone()));
        out.insert("sidePanel".into(), host.device_setting("sidePanel"));
        out.insert("language".into(), vtext(host.language()));
        out.insert("dark".into(), Variant::Bool(host.dark_mode()));
        out.insert("narrow".into(), Variant::Bool(host.is_compact()));
        out.insert("width".into(), Variant::Int(0));
        out.insert("height".into(), Variant::Int(0));
        let path = route
            .get("path")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        if !path.is_empty() {
            out.insert("path".into(), vtext(&path));
            out.insert("page".into(), vtext(paths::page_title(&path)));
        }
        if let Some(date) = route.get("date") {
            out.insert("date".into(), vtext(date.to_qstring()));
        }
        for (k, v) in host.extra_state() {
            out.insert(k, v);
        }
        for (k, v) in &self.ui_state {
            out.insert(k.clone(), v.clone());
        }
        out
    }

    /// Execute one `brulion.app.<operation>` call (`AppScripting::call`).
    pub fn call(
        &mut self,
        host: &mut dyn ScriptingHost,
        who_calls: &str,
        live_owner: Option<&str>,
        operation: &str,
        args: &VariantMap,
    ) -> Result<Variant, String> {
        match operation {
            "state" => Ok(Variant::Map(self.state(host))),
            "commands" => {
                let rows = host
                    .commands()
                    .into_iter()
                    .map(|c| {
                        vmap([
                            ("id", vtext(c.id)),
                            ("title", vtext(c.label)),
                            ("subtitle", vtext(c.category)),
                            ("shortcut", vtext(c.shortcut)),
                            ("enabled", Variant::Bool(true)),
                        ])
                    })
                    .collect();
                Ok(Variant::List(rows))
            }
            "settings" => Ok(Variant::List(self.settings(host))),
            "get" => {
                let key = args.get("key").map(Variant::to_qstring).unwrap_or_default();
                self.setting(host, &key)
            }
            "set" => {
                let key = args.get("key").map(Variant::to_qstring).unwrap_or_default();
                let value = args.get("value").cloned().unwrap_or(Variant::Null);
                self.set_setting(host, who_calls, live_owner, &key, &value)?;
                Ok(Variant::Null)
            }
            "navigate" => {
                let r = args.get("route").cloned().unwrap_or(Variant::Null);
                let route = match r {
                    Variant::Map(m) => m,
                    other => {
                        let mut m = VariantMap::new();
                        m.insert("view".into(), vtext(other.to_qstring()));
                        m
                    }
                };
                let view = route
                    .get("view")
                    .map(Variant::to_qstring)
                    .unwrap_or_default();
                if !route_views().contains(&view.as_str()) && view != "home" {
                    return Err(unknown_with("view", &view, route_views()));
                }
                let normalized = normalize_route(&route);
                if normalized.is_empty() {
                    return Err(format!(
                        "the route {{ view = \"{view}\" }} lacks what it needs (a page's path, a day's date …)"
                    ));
                }
                self.deferred.push(DeferredAction::Navigate(normalized));
                Ok(Variant::Null)
            }
            "open" => {
                let page = args
                    .get("page")
                    .map(Variant::to_qstring)
                    .unwrap_or_default();
                let line = args
                    .get("line")
                    .map(VariantExt::to_i64)
                    .and_then(|l| usize::try_from(l - 1).ok());
                let side = args.get("side").is_some_and(VariantExt::to_bool);
                self.deferred
                    .push(DeferredAction::OpenPage { page, line, side });
                Ok(Variant::Null)
            }
            "back" => {
                self.deferred.push(DeferredAction::Back);
                Ok(Variant::Null)
            }
            "run" => {
                let id = args.get("id").map(Variant::to_qstring).unwrap_or_default();
                let cmds = host.commands();
                let ids: Vec<&str> = cmds.iter().map(|c| c.id.as_str()).collect();
                if !ids.contains(&id.as_str()) {
                    return Err(unknown_with("command", &id, &ids));
                }
                self.deferred.push(DeferredAction::RunCommand(id));
                Ok(Variant::Null)
            }
            "toast" => {
                let text = args
                    .get("text")
                    .map(Variant::to_qstring)
                    .unwrap_or_default();
                let tone = args
                    .get("tone")
                    .map(Variant::to_qstring)
                    .unwrap_or_default();
                let kind = match tone.as_str() {
                    "success" => "success",
                    "danger" => "error",
                    "warning" => "warning",
                    _ => "info",
                };
                let button = args
                    .get("button")
                    .map(VariantExt::to_map)
                    .unwrap_or_default();
                let button_label = button
                    .get("label")
                    .map(Variant::to_qstring)
                    .unwrap_or_default();
                let button_command = button
                    .get("command")
                    .map(Variant::to_qstring)
                    .unwrap_or_default();
                self.deferred.push(DeferredAction::Toast {
                    text,
                    tone: kind.into(),
                    button_label,
                    button_extension: who_calls.to_string(),
                    button_command,
                });
                Ok(Variant::Null)
            }
            other => Err(unknown_with("operation", other, app_operations())),
        }
    }

    /// Translate the warning shown when a deferred/slot command refuses to run.
    pub fn cannot_run_command_message(id: &str) -> String {
        tr!(
            "brulion::shell::AppScripting",
            "The command “%1” cannot run now.",
            id
        )
    }

    // ---- themes ---------------------------------------------------------------------------------

    pub fn set_extension_themes(&mut self, host: &mut dyn ScriptingHost, themes: Vec<ThemeInfo>) {
        if self.extension_themes == themes {
            return;
        }
        self.extension_themes = themes;
        self.apply_theme(host);
    }

    pub fn set_live_theme(
        &mut self,
        host: &mut dyn ScriptingHost,
        who_sets: &str,
        layer: ThemeLayer,
    ) {
        let mut before = Variant::Null;
        if let Some(idx) = self.live_themes.iter().position(|(w, _)| w == who_sets) {
            let (_, old) = self.live_themes.remove(idx);
            before = Variant::Map(theme_layer_table(&old));
        }
        if !layer.is_empty() {
            self.live_themes.push((who_sets.to_string(), layer.clone()));
        }
        self.changes.push(LiveChange {
            at: format_iso_datetime(self.clock.now()),
            who: who_sets.to_string(),
            kind: "theme".into(),
            key: String::new(),
            before,
            after: Variant::Map(theme_layer_table(&layer)),
            undo: None,
        });
        self.live_revision += 1;
        self.apply_theme(host);
        self.events.push(ScriptingEvent::LiveChanged);
    }

    pub fn set_page_theme(
        &mut self,
        host: &mut dyn ScriptingHost,
        path: impl Into<String>,
        layer: ThemeLayer,
    ) {
        let path = path.into();
        if path == self.page_theme_path && layer == self.page_theme {
            return;
        }
        self.page_theme_path = path;
        self.page_theme = layer;
        self.apply_theme(host);
    }

    /// Merged theme report (`AppScripting::theme()`).
    pub fn theme(&self) -> VariantMap {
        let mut layers = vec![self.page_theme.clone()];
        let mut extension_layers = Vec::with_capacity(self.extension_themes.len());
        for t in &self.extension_themes {
            extension_layers.push(vmap([
                ("extension", vtext(&t.extension)),
                ("tokens", Variant::Map(theme_layer_table(&t.layer))),
            ]));
            layers.push(t.layer.clone());
        }
        let mut live_layers = Vec::with_capacity(self.live_themes.len());
        for (w, layer) in &self.live_themes {
            live_layers.push(vmap([
                ("who", vtext(client_name(w))),
                ("tokens", Variant::Map(theme_layer_table(layer))),
            ]));
            layers.push(layer.clone());
        }
        let mut out = VariantMap::new();
        out.insert("extensions".into(), Variant::List(extension_layers));
        out.insert("live".into(), Variant::List(live_layers));
        out.insert("light".into(), Variant::Map(merged_theme(&layers, false)));
        out.insert("dark".into(), Variant::Map(merged_theme(&layers, true)));
        if !self.page_theme_path.is_empty() {
            out.insert(
                "page".into(),
                vmap([
                    ("path", vtext(&self.page_theme_path)),
                    ("tokens", Variant::Map(theme_layer_table(&self.page_theme))),
                ]),
            );
        }
        out
    }

    /// Re-apply merged light/dark theme tokens to `host` (e.g. after switching dark mode).
    pub fn apply_theme(&mut self, host: &mut dyn ScriptingHost) {
        let mut layers = vec![self.page_theme.clone()];
        for t in &self.extension_themes {
            layers.push(t.layer.clone());
        }
        for (_, l) in &self.live_themes {
            layers.push(l.clone());
        }
        let merged = merged_theme(&layers, host.dark_mode());
        host.set_theme_overrides(&merged);
        self.events.push(ScriptingEvent::ThemeChanged);
    }

    // ---- UI slot activation ---------------------------------------------------------------------

    /// Activate an extension's contributed UI item (`AppScripting::activate`).
    #[allow(clippy::too_many_arguments)]
    pub fn activate(
        &mut self,
        host: &dyn ScriptingHost,
        extensions: &mut WorkspaceExtensions,
        slot: &str,
        extension: &str,
        id: &str,
        path: &str,
        line: Option<usize>,
        context: &VariantMap,
    ) -> bool {
        let item = extensions.contribution(slot, extension, id);
        if item.is_empty() {
            return false;
        }
        let command = item
            .get("command")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        let view = item
            .get("view")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        let page = item
            .get("page")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        let run = item.get("run").map(Variant::to_qstring).unwrap_or_default();
        if !command.is_empty() {
            let on_block = matches!(slot, "blockMenu" | "slash" | "keyboardToolbar");
            if slot == "keyboardToolbar"
                && let Some(selection) = context.get("selection")
            {
                extensions.offer_selection(path, &selection.to_qstring());
            }
            let mut fields = VariantMap::new();
            if slot == "folderMenu" {
                fields.insert(
                    "path".into(),
                    vtext(
                        context
                            .get("path")
                            .map(Variant::to_qstring)
                            .unwrap_or_default(),
                    ),
                );
                let folder = context
                    .get("folder")
                    .map(Variant::to_qstring)
                    .unwrap_or_default();
                if !folder.is_empty() {
                    fields.insert("folder".into(), vtext(folder));
                }
            } else if slot == "share" {
                let shared = if path.is_empty() {
                    if let Some(mut s) = host.shared_content() {
                        if let Some(text) = context.get("text")
                            && !text.to_qstring().is_empty()
                        {
                            s.insert("text".into(), vtext(text.to_qstring()));
                        }
                        s
                    } else {
                        let mut m = VariantMap::new();
                        m.insert(
                            "text".into(),
                            vtext(
                                context
                                    .get("text")
                                    .map(Variant::to_qstring)
                                    .unwrap_or_default(),
                            ),
                        );
                        m.insert("incoming".into(), Variant::Bool(true));
                        m
                    }
                } else {
                    let mut m = VariantMap::new();
                    m.insert("text".into(), vtext(extensions.read_vault_file(path)));
                    m.insert("title".into(), vtext(paths::page_title(path)));
                    m.insert("incoming".into(), Variant::Bool(false));
                    m
                };
                fields.insert("shared".into(), Variant::Map(shared));
            }
            extensions.run_command_with(
                extension,
                &command,
                path,
                if on_block { line } else { None },
                &VariantMap::new(),
                &fields,
            );
            return true;
        }
        extensions.clear_selection();
        if !view.is_empty() {
            let mut route = item
                .get("params")
                .map(VariantExt::to_map)
                .unwrap_or_default();
            route.insert("view".into(), vtext("extension"));
            route.insert("extension".into(), vtext(extension));
            route.insert("name".into(), vtext(view));
            self.events.push(ScriptingEvent::Navigate(route));
        } else if !page.is_empty() {
            self.events.push(ScriptingEvent::OpenPage {
                page,
                line: None,
                side: false,
            });
        } else if !run.is_empty() {
            if host.has_command(&run) {
                self.events.push(ScriptingEvent::RunCommand(run));
            } else {
                self.events.push(ScriptingEvent::Toast {
                    text: Self::cannot_run_command_message(&run),
                    tone: "warning".into(),
                    button_label: String::new(),
                    button_id: 0,
                });
            }
        }
        true
    }

    // ---- live change log & revert ---------------------------------------------------------------

    /// Distinct live clients with recorded changes, in order of first change.
    pub fn live_clients(&self) -> Vec<Variant> {
        let mut order: Vec<&str> = Vec::new();
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for c in &self.changes {
            if !counts.contains_key(c.who.as_str()) {
                order.push(c.who.as_str());
            }
            *counts.entry(c.who.as_str()).or_insert(0) += 1;
        }
        order
            .into_iter()
            .map(|w| {
                vmap([
                    ("who", vtext(w)),
                    ("name", vtext(client_name(w))),
                    ("changes", Variant::Int(counts[w] as i64)),
                ])
            })
            .collect()
    }

    /// All recorded live changes (`AppScripting::changes()`).
    pub fn changes(&self) -> Vec<Variant> {
        self.changes
            .iter()
            .map(|c| {
                let mut row = VariantMap::new();
                row.insert("at".into(), vtext(&c.at));
                row.insert("who".into(), vtext(client_name(&c.who)));
                row.insert("kind".into(), vtext(&c.kind));
                if !c.key.is_empty() {
                    row.insert("key".into(), vtext(&c.key));
                }
                if !c.before.is_null() {
                    row.insert("before".into(), c.before.clone());
                }
                if !c.after.is_null() {
                    row.insert("after".into(), c.after.clone());
                }
                Variant::Map(row)
            })
            .collect()
    }

    /// Record a non-setting live change with an optional undo callback.
    pub fn note_live(
        &mut self,
        who_changed: impl Into<String>,
        kind: impl Into<String>,
        key: impl Into<String>,
        undo: Option<LiveUndoFn>,
    ) {
        self.changes.push(LiveChange {
            at: format_iso_datetime(self.clock.now()),
            who: who_changed.into(),
            kind: kind.into(),
            key: key.into(),
            before: Variant::Null,
            after: Variant::Null,
            undo,
        });
        self.live_revision += 1;
        self.events.push(ScriptingEvent::LiveChanged);
    }

    /// Forget recorded live changes matching `(kind, key)` (e.g. when live code is unloaded manually).
    pub fn forget_live(&mut self, kind: &str, key: &str) -> usize {
        let before = self.changes.len();
        self.changes.retain(|c| !(c.kind == kind && c.key == key));
        let forgotten = before - self.changes.len();
        if forgotten > 0 {
            self.live_revision += 1;
            self.events.push(ScriptingEvent::LiveChanged);
        }
        forgotten
    }

    /// Undo recorded live changes in reverse order (`who_reverts` empty = all clients, else
    /// matching either full `"live:<name>"` or bare `"<name>"`).
    pub fn revert(&mut self, host: &mut dyn ScriptingHost, who_reverts: &str) -> usize {
        let mut undone = 0;
        let mut theme_changed = false;
        let mut i = self.changes.len();
        while i > 0 {
            i -= 1;
            let matches = who_reverts.is_empty()
                || self.changes[i].who == who_reverts
                || client_name(&self.changes[i].who) == who_reverts;
            if !matches {
                continue;
            }
            let mut c = self.changes.remove(i);
            undone += 1;
            if c.kind == "setting" {
                if let Some(spec) = setting_spec(&c.key) {
                    self.write_setting(host, spec, &c.before);
                }
            } else if c.kind == "theme" {
                let before_len = self.live_themes.len();
                self.live_themes.retain(|(w, _)| w != &c.who);
                if self.live_themes.len() < before_len {
                    theme_changed = true;
                }
            } else if let Some(mut undo) = c.undo.take() {
                undo();
            }
        }
        if theme_changed {
            self.apply_theme(host);
        }
        if undone > 0 {
            self.live_revision += 1;
            self.events.push(ScriptingEvent::LiveChanged);
        }
        undone
    }
}

fn validate_setting_value(
    host: &dyn ScriptingHost,
    spec: &SettingSpec,
    value: &Variant,
) -> Result<Variant, String> {
    let key = &spec.key;
    match spec.kind.as_str() {
        "toggle" => match value {
            Variant::Bool(b) => Ok(Variant::Bool(*b)),
            _ => Err(format!("“{key}” is true or false")),
        },
        "number" => {
            let num = match value {
                Variant::Int(n) => Some(*n as f64),
                Variant::Double(d) => Some(*d),
                _ => None,
            };
            let Some(d) = num.filter(|d| {
                d.is_finite()
                    && *d >= spec.min
                    && *d <= spec.max
                    && (!spec.integer || *d == d.floor())
            }) else {
                let kind_word = if spec.integer {
                    "whole number"
                } else {
                    "number"
                };
                return Err(format!(
                    "“{key}” is a {kind_word} from {} to {}",
                    brulion_qt::number_g(spec.min, 6),
                    brulion_qt::number_g(spec.max, 6)
                ));
            };
            if key == "editorWidth" && d > 0.0 && d < 480.0 {
                return Err("“editorWidth” is 0 (the full width) or 480 … 1600".into());
            }
            Ok(if spec.integer {
                Variant::Int(d as i64)
            } else {
                Variant::Double(d)
            })
        }
        "choice" => match value {
            Variant::String(s) if spec.options.iter().any(|o| o == s) => {
                Ok(Variant::String(s.clone()))
            }
            _ => Err(format!("“{key}” is one of {}", spec.options.join(", "))),
        },
        "color" => {
            let color = match value {
                Variant::String(s) => normalized_theme_color(s),
                _ => String::new(),
            };
            if color.len() != 7 {
                return Err(format!("“{key}” is a colour \"#rrggbb\""));
            }
            Ok(Variant::String(color))
        }
        "list" => {
            let mut items: Vec<String> = Vec::new();
            match value {
                Variant::List(list) => {
                    for item in list {
                        let Variant::String(s) = item else {
                            return Err(format!("“{key}” holds {}", spec.options.join(", ")));
                        };
                        if !spec.options.iter().any(|o| o == s) {
                            return Err(format!("“{key}” holds {}", spec.options.join(", ")));
                        }
                        if !items.contains(s) {
                            items.push(s.clone());
                        }
                    }
                }
                Variant::StringList(list) => {
                    for s in list {
                        if !spec.options.iter().any(|o| o == s) {
                            return Err(format!("“{key}” holds {}", spec.options.join(", ")));
                        }
                        if !items.contains(s) {
                            items.push(s.clone());
                        }
                    }
                }
                Variant::Map(m) if m.is_empty() => {}
                _ => {
                    return Err(format!("“{key}” is a list of {}", spec.options.join(", ")));
                }
            }
            if spec.list_size > 0 && items.len() != spec.list_size {
                return Err(format!(
                    "“{key}” holds exactly {} of {}",
                    spec.list_size,
                    spec.options.join(", ")
                ));
            }
            Ok(Variant::StringList(items))
        }
        "path" => {
            let Variant::String(raw) = value else {
                return Err(format!(
                    "“{key}” is a path in the notebook, from its root (\"\": the root)"
                ));
            };
            let path = paths::normalize(raw);
            let has_parent = raw.split(['/', '\\']).any(|part| part == "..");
            if raw.contains('\n')
                || utf16_len(raw) > 300
                || has_parent
                || (!path.is_empty() && paths::is_ignored(&path))
            {
                return Err(format!(
                    "“{key}” is a path in the notebook, from its root (\"\": the root)"
                ));
            }
            if key == "themePage" && !path.is_empty() && !host.is_theme_page(&path) {
                return Err(format!(
                    "“{key}” is \"\" or the path of a theme page (a page tagged #theme)"
                ));
            }
            Ok(Variant::String(path))
        }
        _ => {
            let Variant::String(s) = value else {
                return Err(format!(
                    "“{key}” is one line of text (at most 200 characters)"
                ));
            };
            if utf16_len(s) > 200 || s.contains('\n') {
                return Err(format!(
                    "“{key}” is one line of text (at most 200 characters)"
                ));
            }
            Ok(Variant::String(if spec.notebook {
                s.clone()
            } else {
                s.trim().to_string()
            }))
        }
    }
}

fn format_iso_datetime(dt: jiff::civil::DateTime) -> String {
    format!(
        "{}T{:02}:{:02}:{:02}",
        iso_date(dt.date()),
        dt.hour(),
        dt.minute(),
        dt.second()
    )
}

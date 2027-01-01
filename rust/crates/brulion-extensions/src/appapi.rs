//! The app as extensions change it (`appapi.h`, `appapi.cpp`; docs/EXTENSIONS.md "The app
//! (`brulion.app`)"): what the engine checks before the app sees it — the theme's tokens an
//! extension may override and their kinds, the places in the app's UI where an extension may put
//! an item (slots) and what such an item holds, input rules, styles of blocks by tag, replaced
//! built-in views and the notebook's own settings. GUI-free: the app applies what passes.
//!
//! Lengths are UTF-16 units (`QString::size`). Differences from the C++:
//!
//! * a contribution's `id` is checked without `QRegularExpression`'s `$` quirk (`"gym\n"` matched
//!   `^[A-Za-z0-9_-]{1,64}$` there): a newline is no id character;
//! * a colour's digits are ASCII only (`QChar::isDigit` took every Unicode digit).

use brulion_markdown::tag_syntax;
use brulion_qtjson::{JsonFormat, Object, Value as Json, to_json};
use brulion_util::strings::utf16_len;
use brulion_util::unicode::nfc;

use crate::host::{Variant, VariantExt, VariantMap, vmap, vtext};

/// What a token of the theme holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeTokenKind {
    /// "#rgb", "#rrggbb" or "#aarrggbb" (alpha first, as QML reads it); kept as "#rrggbb" /
    /// "#aarrggbb".
    Color,
    /// A size in pixels, within the token's range.
    Number,
    /// A font family's name ("" = the app's default).
    Font,
}

/// A token of the theme.
#[derive(Debug, Clone, PartialEq)]
pub struct ThemeToken {
    /// As Theme.qml names it ("bg", "accent", "radius").
    pub name: &'static str,
    pub kind: ThemeTokenKind,
    pub min: f64,
    pub max: f64,
}

const COLORS: &[&str] = &[
    // surfaces
    "bg",
    "bgElevated",
    "bgElevated2",
    "bgSunken",
    "bgHover",
    "bgPressed",
    "bgSelected",
    "bgInverse",
    "scrim",
    "scrimModal",
    // text
    "fg",
    "fgMuted",
    "fgFaint",
    "fgInverse",
    "fgOnAccent",
    // lines
    "border",
    "borderSubtle",
    "borderStrong",
    "borderControl",
    "guide",
    "guideOnSunken",
    // actions, accent, links, tags
    "primary",
    "primaryHover",
    "primaryPressed",
    "primaryFg",
    "accent",
    "accentHover",
    "accentText",
    "accentBg",
    "accentSolid",
    "link",
    "linkHover",
    "linkMissing",
    "tagBg",
    "tagFg",
    // states
    "danger",
    "dangerHover",
    "dangerFg",
    "dangerText",
    "dangerBg",
    "warning",
    "warningText",
    "warningBg",
    "success",
    "successText",
    "successBg",
    "info",
    "infoText",
    "infoBg",
    // chips
    "chipDueBg",
    "chipDueFg",
    "chipOverdueBg",
    "chipOverdueFg",
    "chipScheduledBg",
    "chipScheduledFg",
    "chipReminderBg",
    "chipReminderFg",
    "chipAlarmBg",
    "chipAlarmFg",
    "chipRecurrenceBg",
    "chipRecurrenceFg",
    "chipDoneBg",
    "chipDoneFg",
    "chipNeutralBg",
    "chipNeutralFg",
    // selection, marks, diffs, the rest
    "selection",
    "selectionFg",
    "mark",
    "focusRing",
    "diffAddBg",
    "diffAddStrong",
    "diffAddFg",
    "diffDelBg",
    "diffDelStrong",
    "diffDelFg",
    "scrollbar",
    "switchThumb",
    "shadow",
];

/// The numeric tokens: name, least, most (`space` is the spacing unit: Theme.space1 is 4 px,
/// space2 … space16 its multiples).
const NUMBERS: &[(&str, f64, f64)] = &[
    ("radiusXs", 0.0, 24.0),
    ("radiusSm", 0.0, 24.0),
    ("radius", 0.0, 32.0),
    ("radiusLg", 0.0, 40.0),
    ("radiusXl", 0.0, 48.0),
    ("focusRingWidth", 1.0, 6.0),
    ("space", 3.0, 6.0),
];

const FONTS: &[&str] = &["fontUi", "fontSans", "fontSerif", "fontMono"];

/// Every token an extension may override, in Theme.qml's order: the surfaces, text, lines, accent
/// and links, tags, states, chips, selection, diffs, the radii, the focus ring, the spacing unit,
/// fonts.
pub fn theme_tokens() -> Vec<ThemeToken> {
    let mut tokens: Vec<ThemeToken> = COLORS
        .iter()
        .map(|name| ThemeToken {
            name,
            kind: ThemeTokenKind::Color,
            min: 0.0,
            max: 0.0,
        })
        .collect();
    tokens.extend(NUMBERS.iter().map(|&(name, min, max)| ThemeToken {
        name,
        kind: ThemeTokenKind::Number,
        min,
        max,
    }));
    tokens.extend(FONTS.iter().map(|name| ThemeToken {
        name,
        kind: ThemeTokenKind::Font,
        min: 0.0,
        max: 0.0,
    }));
    tokens
}

/// The token `name` (exact, case-sensitive).
pub fn theme_token(name: &str) -> Option<ThemeToken> {
    theme_tokens().into_iter().find(|t| t.name == name)
}

/// Edit distance of two short names (the nearest token in an error), case-insensitive.
#[allow(clippy::needless_range_loop)]
fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0usize; b.len() + 1];
    for i in 1..=a.len() {
        current[0] = i;
        for j in 1..=b.len() {
            let same = a[i - 1].to_lowercase().eq(b[j - 1].to_lowercase());
            let cost = usize::from(!same);
            current[j] = (previous[j] + 1)
                .min(current[j - 1] + 1)
                .min(previous[j - 1] + cost);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b.len()]
}

/// The token nearest to a misspelt `name` (at most 3 edits, any case), "" when none is near.
pub fn nearest_theme_token(name: &str) -> String {
    let mut best = "";
    let mut best_distance = 4; // farther than 3 edits suggests nothing
    for token in theme_tokens() {
        let d = distance(name, token.name);
        if d < best_distance {
            best_distance = d;
            best = token.name;
        }
    }
    best.to_string()
}

/// A Qt type name of a value, as `QVariant::typeName()` gives it (what an error names).
fn variant_type_name(value: &Variant) -> &'static str {
    match value {
        Variant::Null => "",
        Variant::Bool(_) => "bool",
        Variant::Int(_) => "qlonglong",
        Variant::Double(_) => "double",
        Variant::String(_) => "QString",
        Variant::StringList(_) => "QStringList",
        Variant::List(_) => "QVariantList",
        Variant::Map(_) => "QVariantMap",
        _ => "QDate",
    }
}

/// A number as `QString::arg(double)` prints the bounds of a token ("24", "0.5").
fn number_text(d: f64) -> String {
    brulion_qt::number_g(d, 6)
}

/// `value` checked against `token`'s kind and range, normalized (a colour lower case, a number a
/// double, a font trimmed); `Err` (English) when it does not fit.
pub fn theme_token_value(token: &ThemeToken, value: &Variant) -> Result<Variant, String> {
    match token.kind {
        ThemeTokenKind::Color => {
            let color = match value {
                Variant::String(s) => normalized_theme_color(s),
                _ => String::new(),
            };
            if color.is_empty() {
                let got = match value {
                    Variant::String(s) => {
                        format!("\"{}\"", crate::text::left(s, 40))
                    }
                    other => variant_type_name(other).to_string(),
                };
                return Err(format!(
                    "“{}” is a colour: \"#rgb\", \"#rrggbb\" or \"#aarrggbb\", not {got}",
                    token.name
                ));
            }
            Ok(Variant::String(color))
        }
        ThemeTokenKind::Number => {
            let number = match value {
                Variant::Bool(_) | Variant::Int(_) | Variant::Double(_) => Some(value.to_f64()),
                _ => None,
            };
            match number {
                Some(d) if d.is_finite() && d >= token.min && d <= token.max => {
                    Ok(Variant::Double(d))
                }
                _ => Err(format!(
                    "“{}” is a number from {} to {}",
                    token.name,
                    number_text(token.min),
                    number_text(token.max)
                )),
            }
        }
        ThemeTokenKind::Font => match value {
            Variant::String(s) if utf16_len(s) <= 100 && !s.contains('\n') => {
                Ok(Variant::String(s.trim().to_string()))
            }
            _ => Err(format!(
                "“{}” is a font family's name (one line, at most 100 characters)",
                token.name
            )),
        },
    }
}

/// One extension's overrides of the theme (`brulion.app.theme`): tokens for both modes, and
/// tokens for the dark or the light mode only (those win over `both` in their mode). Values are
/// normalized (colours lower case "#rrggbb" / "#aarrggbb", numbers as doubles, fonts trimmed).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ThemeLayer {
    pub both: VariantMap,
    pub light: VariantMap,
    pub dark: VariantMap,
}

/// At most this many tokens in one layer (both, light and dark together).
pub const MAX_THEME_TOKENS: usize = 200;

impl ThemeLayer {
    pub fn is_empty(&self) -> bool {
        self.both.is_empty() && self.light.is_empty() && self.dark.is_empty()
    }

    /// The tokens in force in a mode: `both` with that mode's on top.
    pub fn for_mode(&self, dark_mode: bool) -> VariantMap {
        let mut out = self.both.clone();
        let mode = if dark_mode { &self.dark } else { &self.light };
        for (key, value) in mode {
            out.insert(key.clone(), value.clone());
        }
        out
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Both,
    Dark,
    Light,
}

fn tokens_from(
    table: &VariantMap,
    allow_modes: bool,
    layer: &mut ThemeLayer,
    target: Target,
) -> Result<(), String> {
    for (name, value) in table {
        if allow_modes && (name == "dark" || name == "light") {
            match value {
                Variant::Map(sub) => {
                    let mode = if name == "dark" {
                        Target::Dark
                    } else {
                        Target::Light
                    };
                    tokens_from(sub, false, layer, mode)?;
                }
                Variant::List(items) if items.is_empty() => {} // {} may arrive as an empty list
                _ => return Err(format!("“{name}” is a table of tokens for the {name} mode")),
            }
            continue;
        }
        let Some(token) = theme_token(name) else {
            if !allow_modes && (name == "dark" || name == "light") {
                return Err(format!("“{name}” inside a mode's table"));
            }
            let near = nearest_theme_token(name);
            return Err(if near.is_empty() {
                format!("unknown token “{name}”")
            } else {
                format!("unknown token “{name}” (did you mean “{near}”?)")
            });
        };
        let value = theme_token_value(&token, value)?;
        let into = match target {
            Target::Both => &mut layer.both,
            Target::Dark => &mut layer.dark,
            Target::Light => &mut layer.light,
        };
        into.insert(name.clone(), value);
    }
    Ok(())
}

/// A table of `brulion.app.theme` as a layer: tokens by name, and `dark` / `light` tables of
/// tokens. An unknown token (with the nearest name), a value of the wrong kind or out of its
/// range is an error; nothing is kept then. An empty or missing table is an empty layer (the
/// overrides gone).
pub fn theme_layer_from(table: &VariantMap) -> Result<ThemeLayer, String> {
    let mut out = ThemeLayer::default();
    tokens_from(table, true, &mut out, Target::Both)?;
    if out.both.len() + out.light.len() + out.dark.len() > MAX_THEME_TOKENS {
        return Err(format!("at most {MAX_THEME_TOKENS} tokens"));
    }
    Ok(out)
}

/// "#rrggbb" / "#aarrggbb" (lower case) of a typed colour ("#ABC" → "#aabbcc"); "" when it is
/// none.
pub fn normalized_theme_color(text: &str) -> String {
    let t = text.trim().to_lowercase();
    let Some(digits) = t.strip_prefix('#') else {
        return String::new();
    };
    if !digits.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')) {
        return String::new();
    }
    match digits.len() {
        3 => {
            let mut out = String::from("#");
            for c in digits.chars() {
                out.push(c);
                out.push(c);
            }
            out
        }
        6 | 8 => t,
        _ => String::new(),
    }
}

/// The layers merged in their order (a later one wins per token), for one mode.
pub fn merged_theme(layers: &[ThemeLayer], dark_mode: bool) -> VariantMap {
    let mut out = VariantMap::new();
    for layer in layers {
        for (key, value) in layer.for_mode(dark_mode) {
            out.insert(key, value);
        }
    }
    out
}

/// A layer as a table (the remote control's `theme`, the console): {…both, dark = {…}, light =
/// {…}}.
pub fn theme_layer_table(layer: &ThemeLayer) -> VariantMap {
    let mut out = layer.both.clone();
    if !layer.dark.is_empty() {
        out.insert("dark".into(), Variant::Map(layer.dark.clone()));
    }
    if !layer.light.is_empty() {
        out.insert("light".into(), Variant::Map(layer.light.clone()));
    }
    out
}

// ---- Slots ------------------------------------------------------------------------------------------

/// The slots, as `brulion.app.contribute` names them: toolbar, statusbar, sidebar, pageMenu,
/// blockMenu, slash, tabMenu, folderMenu, bottomNav, keyboardToolbar, share, page.header,
/// page.footer, agents.composer.controls, agents.composer.below (docs/EXTENSIONS.md).
pub fn contribution_slots() -> &'static [&'static str] {
    &[
        "toolbar",
        "statusbar",
        "sidebar",
        "pageMenu",
        "blockMenu",
        "slash",
        "tabMenu",
        "folderMenu",
        "bottomNav",
        "keyboardToolbar",
        "share",
        "page.header",
        "page.footer",
        "agents.composer.controls",
        "agents.composer.below",
    ]
}

pub fn is_contribution_slot(slot: &str) -> bool {
    contribution_slots().contains(&slot)
}

/// Protected built-in views/slots that plugins may NEVER replace or wrap.
pub fn is_protected_slot(slot: &str) -> bool {
    matches!(slot.trim(), "settings" | "extensions")
}

/// Declarative UI slots that a plugin may target with `brulion.app.decorate` or ABI v2 manifest
/// `decorators`. Protected slots (`settings`, `extensions`) are hard-forbidden.
pub fn decorator_slots() -> &'static [&'static str] {
    &[
        // Stage 3 declarative slots
        "page.header",
        "page.footer",
        "agents.composer.controls",
        "agents.composer.below",
        "agents.toolCard",
        "note.blockRenderer",
        "agents.mentionProvider",
        // Built-in views (replaceable_views() + canonical aliases/extensions)
        "journals",
        "journal",
        "tasks",
        "calendar",
        "habits",
        "graph",
        "allPages",
        "tags",
        "search",
        "gym",
        "flashcards",
        // Additional kernel slots
        "inspector.panels",
        "editor.inputRule",
        "editor.pasteTransform",
        "search.quickAction",
        "file.viewer",
        "app.view",
    ]
}

/// Whether `slot` is an allowed decorator target (and never a protected slot).
pub fn is_decorator_slot(slot: &str) -> bool {
    !is_protected_slot(slot) && decorator_slots().contains(&slot)
}

/// An item an extension put into a slot. Exactly one of command, view, page, run, insert says
/// what it does (none: a text in the status bar that does nothing).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Contribution {
    pub extension: String,
    pub slot: String,
    /// The extension's own name for it: contributing the same id again replaces it.
    pub id: String,
    /// One line, at most [`MAX_CONTRIBUTION_LABEL`] characters.
    pub label: String,
    /// One of the app's icons ("dumbbell"), "" = the slot's default.
    pub icon: String,
    /// "" = the label.
    pub tooltip: String,
    /// "" | "accent" | "success" | "danger" | "warning" | "info".
    pub tone: String,
    /// One of the extension's commands (`brulion.command`): run as from the palette.
    pub command: String,
    /// One of the extension's views (`brulion.view`), opened with `params`.
    pub view: String,
    pub params: VariantMap,
    /// A page opened (made when missing, as a link).
    pub page: String,
    /// A command of the palette ("go.calendar", "theme.toggle", "ext.<id>.<name>").
    pub run: String,
    /// Slash only: Markdown that replaces the typed "/…".
    pub insert: String,
    /// Smaller first; equal ones in the order contributed.
    pub order: f64,
}

pub const MAX_CONTRIBUTION_LABEL: usize = 100;
pub const MAX_CONTRIBUTION_TOOLTIP: usize = 300;
pub const MAX_CONTRIBUTION_INSERT: usize = 20000;
/// Items of one extension in one slot (more is an error), and of every extension in one slot.
pub const MAX_CONTRIBUTIONS_PER_SLOT: usize = 16;
pub const MAX_CONTRIBUTIONS_IN_SLOT: usize = 64;
/// The bottom navigation's buttons of all extensions together (the bar keeps its views).
pub const MAX_BOTTOM_NAV_ITEMS: usize = 2;
/// The keyboard toolbar's buttons and the share dialogs' actions: of one extension, of all.
pub const MAX_KEYBOARD_TOOLBAR_PER_EXTENSION: usize = 4;
pub const MAX_KEYBOARD_TOOLBAR_ITEMS: usize = 8;
pub const MAX_SHARE_ACTIONS_PER_EXTENSION: usize = 4;
pub const MAX_SHARE_ACTIONS: usize = 8;
/// Stage 3 declarative list slot caps: of one extension, of all.
pub const MAX_PAGE_SLOT_PER_EXTENSION: usize = 4;
pub const MAX_PAGE_SLOT_ITEMS: usize = 12;
pub const MAX_COMPOSER_CONTROLS_PER_EXTENSION: usize = 2;
pub const MAX_COMPOSER_CONTROLS_ITEMS: usize = 6;
pub const MAX_COMPOSER_BELOW_PER_EXTENSION: usize = 2;
pub const MAX_COMPOSER_BELOW_ITEMS: usize = 4;

/// How many items a slot takes: of one extension, of every extension together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContributionLimits {
    pub per_extension: usize,
    pub all: usize,
}

pub fn contribution_limits(slot: &str) -> ContributionLimits {
    let (per_extension, all) = match slot {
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
        _ => (MAX_CONTRIBUTIONS_PER_SLOT, MAX_CONTRIBUTIONS_IN_SLOT),
    };
    ContributionLimits { per_extension, all }
}

fn is_id(text: &str) -> bool {
    let n = text.chars().count();
    (1..=64).contains(&n)
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn is_icon(text: &str) -> bool {
    let n = text.chars().count();
    (1..=40).contains(&n)
        && text
            .chars()
            .all(|c| c.is_ascii_digit() || c.is_ascii_lowercase() || c == '-')
}

/// A text field of an item: "" when it is missing; `Err` when it is no text or too long.
fn text_field(item: &VariantMap, key: &str, max: usize, one_line: bool) -> Result<String, String> {
    match item.get(key) {
        None | Some(Variant::Null) => Ok(String::new()),
        Some(Variant::String(s)) => {
            let text = if one_line {
                brulion_qt::simplified(s)
            } else {
                s.clone()
            };
            if utf16_len(&text) > max {
                Err(format!("“{key}” has at most {max} characters"))
            } else {
                Ok(text)
            }
        }
        Some(_) => Err(format!("“{key}” is a text")),
    }
}

/// An item table of `brulion.app.contribute` in `slot` as a [`Contribution`] (its extension left
/// empty): `id` (letters, digits, - and _, at most 64), `label`, `icon`, `tooltip`, `tone`,
/// `order` and one of `command`, `view` (+ `params`), `page`, `run`, `insert` — the slot decides
/// which it needs. Unknown keys are errors (a misspelt `comand` must not pass silently).
pub fn contribution_from(slot: &str, item: &VariantMap) -> Result<Contribution, String> {
    if !is_contribution_slot(slot) {
        return Err(format!(
            "unknown slot “{slot}” ({})",
            contribution_slots().join(", ")
        ));
    }
    const KNOWN: &[&str] = &[
        "id", "label", "icon", "tooltip", "tone", "order", "command", "view", "params", "page",
        "run", "insert",
    ];
    for key in item.keys() {
        if !KNOWN.contains(&key.as_str()) {
            return Err(format!(
                "an item has no field “{key}” (id, label, icon, tooltip, tone, order, command, view, params, page, run, insert)"
            ));
        }
    }
    let mut c = Contribution {
        slot: slot.to_string(),
        ..Contribution::default()
    };
    match item.get("id") {
        Some(Variant::String(id)) if is_id(id) => c.id = id.clone(),
        _ => {
            return Err("an item needs an “id”: letters, digits, - and _ (at most 64)".into());
        }
    }
    c.label = text_field(item, "label", MAX_CONTRIBUTION_LABEL, true)?;
    c.tooltip = text_field(item, "tooltip", MAX_CONTRIBUTION_TOOLTIP, true)?;
    c.icon = text_field(item, "icon", 40, true)?;
    c.tone = text_field(item, "tone", 20, true)?;
    c.command = text_field(item, "command", 64, true)?;
    c.view = text_field(item, "view", 64, true)?;
    c.page = text_field(item, "page", 400, true)?;
    c.run = text_field(item, "run", 200, true)?;
    c.insert = text_field(item, "insert", MAX_CONTRIBUTION_INSERT, false)?;
    if !c.icon.is_empty() && !is_icon(&c.icon) {
        return Err(
            "“icon” names one of the app's icons (\"dumbbell\", \"calendar-check\")".into(),
        );
    }
    if !["", "accent", "success", "danger", "warning", "info"].contains(&c.tone.as_str()) {
        return Err("“tone” is one of accent, success, danger, warning, info".into());
    }
    if let Some(p) = item.get("params") {
        match p {
            Variant::Map(map) => c.params = map.clone(),
            Variant::List(items) if items.is_empty() => {}
            Variant::Null => {}
            _ => return Err("“params” is a table of the view's params".into()),
        }
        if c.view.is_empty() {
            return Err("“params” go with a “view”".into());
        }
    }
    if let Some(order) = item.get("order") {
        match order {
            Variant::Bool(_) | Variant::Int(_) | Variant::Double(_)
                if order.to_f64().is_finite() =>
            {
                c.order = order.to_f64();
            }
            _ => return Err("“order” is a number".into()),
        }
    }
    let actions = [&c.command, &c.view, &c.page, &c.run, &c.insert]
        .iter()
        .filter(|s| !s.is_empty())
        .count();
    if actions > 1 {
        return Err("an item does one thing: one of command, view, page, run, insert".into());
    }
    if !c.insert.is_empty() && slot != "slash" {
        return Err("“insert” is for the slash menu only".into());
    }
    if actions == 0 && slot != "statusbar" {
        return Err(format!(
            "an item of “{slot}” needs what it does: command, view, page or run{}",
            if slot == "slash" { ", or insert" } else { "" }
        ));
    }
    if slot == "slash" && !c.view.is_empty() {
        return Err("the slash menu runs a command or inserts Markdown, not a view".into());
    }
    if slot == "share" && c.command.is_empty() {
        return Err(
            "a share action runs one of the extension's commands (it gets ctx.shared): a “command”"
                .into(),
        );
    }
    if (slot == "bottomNav" || slot == "keyboardToolbar") && c.icon.is_empty() {
        return Err(format!(
            "a button of “{slot}” shows only its icon: it needs an “icon”"
        ));
    }
    if c.label.is_empty() {
        return Err(
            if slot == "toolbar" || slot == "bottomNav" || slot == "keyboardToolbar" {
                "a button needs a “label”: its name and tooltip"
            } else {
                "an item needs a “label”"
            }
            .into(),
        );
    }
    Ok(c)
}

/// A [`Contribution`] as a table (`brulion.app.contributions()`).
pub fn contribution_table(item: &Contribution) -> VariantMap {
    let mut out = VariantMap::new();
    out.insert("extension".into(), vtext(&item.extension));
    out.insert("slot".into(), vtext(&item.slot));
    out.insert("id".into(), vtext(&item.id));
    out.insert("label".into(), vtext(&item.label));
    for (key, value) in [
        ("icon", &item.icon),
        ("tooltip", &item.tooltip),
        ("tone", &item.tone),
        ("command", &item.command),
        ("view", &item.view),
        ("page", &item.page),
        ("run", &item.run),
        ("insert", &item.insert),
    ] {
        if !value.is_empty() {
            out.insert(key.into(), vtext(value));
        }
    }
    if !item.params.is_empty() {
        out.insert("params".into(), Variant::Map(item.params.clone()));
    }
    if item.order != 0.0 {
        out.insert("order".into(), Variant::Double(item.order));
    }
    out
}

// ---- Input rules ------------------------------------------------------------------------------------

/// A replacement the block editor makes as the user types (`->` → `→`): declared once, kept by
/// the app, applied without Luau (docs/EXTENSIONS.md "Input rules").
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InputRule {
    pub extension: String,
    /// The text just typed before the caret: 1 … [`MAX_INPUT_RULE_MATCH`] characters, one line.
    pub match_text: String,
    /// What it becomes: at most [`MAX_INPUT_RULE_REPLACE`] characters, one line ("" removes it).
    pub replace: String,
    /// A whole word only: replaced when a character that ends a word follows it.
    pub word: bool,
}

pub const MAX_INPUT_RULE_MATCH: usize = 32;
pub const MAX_INPUT_RULE_REPLACE: usize = 200;
pub const MAX_INPUT_RULES_PER_EXTENSION: usize = 64;
pub const MAX_INPUT_RULES: usize = 256;

/// The fields of `table` are among `known` (listed in the error).
fn known_fields(table: &VariantMap, known: &[&str], what: &str) -> Result<(), String> {
    for key in table.keys() {
        if !known.contains(&key.as_str()) {
            return Err(format!(
                "{what} has no field “{key}” ({})",
                known.join(", ")
            ));
        }
    }
    Ok(())
}

/// An optional boolean field: `fallback` when it is missing.
fn bool_field(table: &VariantMap, key: &str, fallback: bool) -> Result<bool, String> {
    match table.get(key) {
        None | Some(Variant::Null) => Ok(fallback),
        Some(Variant::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("“{key}” is true or false")),
    }
}

/// A tag as written ("#pilne", "#[[Jan Kowalski]]", "a/") as its name: no '#', no `[[…]]`, no
/// trailing '/', NFC.
fn tag_name(tag: &str) -> String {
    let mut name = tag.trim();
    if let Some(rest) = name.strip_prefix('#') {
        name = rest;
    }
    if name.starts_with("[[") && name.ends_with("]]") && name.len() >= 4 {
        name = &name[2..name.len() - 2];
    }
    let mut name = nfc(name.trim()).into_owned();
    while name.ends_with('/') {
        name.pop();
    }
    name
}

fn has_line_break(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}'))
}

/// A table of `brulion.app.inputRule` (`{ match, replace, word? }`) as an [`InputRule`] (its
/// extension left empty): `match` a non-empty text of one line with no surrounding spaces when
/// `word`, `replace` one line, `word` a boolean. Unknown fields are errors.
pub fn input_rule_from(table: &VariantMap) -> Result<InputRule, String> {
    known_fields(table, &["match", "replace", "word"], "an input rule")?;
    let m = match table.get("match") {
        Some(Variant::String(s)) if !s.is_empty() => s,
        _ => return Err("an input rule needs “match”: the text typed (\"->\")".into()),
    };
    let Some(Variant::String(r)) = table.get("replace") else {
        return Err("an input rule needs “replace”: the text it becomes (\"→\")".into());
    };
    let rule = InputRule {
        extension: String::new(),
        match_text: nfc(m).into_owned(),
        replace: nfc(r).into_owned(),
        word: bool_field(table, "word", false)?,
    };
    if utf16_len(&rule.match_text) > MAX_INPUT_RULE_MATCH {
        return Err(format!(
            "“match” has at most {MAX_INPUT_RULE_MATCH} characters"
        ));
    }
    if utf16_len(&rule.replace) > MAX_INPUT_RULE_REPLACE {
        return Err(format!(
            "“replace” has at most {MAX_INPUT_RULE_REPLACE} characters"
        ));
    }
    if has_line_break(&rule.match_text) || has_line_break(&rule.replace) {
        return Err("an input rule's texts are one line".into());
    }
    if rule.match_text == rule.replace {
        return Err("“replace” is “match” itself".into());
    }
    if rule.word
        && (rule
            .match_text
            .chars()
            .next()
            .is_some_and(char::is_whitespace)
            || rule
                .match_text
                .chars()
                .next_back()
                .is_some_and(char::is_whitespace))
    {
        return Err("a “word” rule's “match” has no spaces around it".into());
    }
    Ok(rule)
}

/// An [`InputRule`] as a table (`brulion.app.inputRules()`).
pub fn input_rule_table(rule: &InputRule) -> VariantMap {
    let mut out = VariantMap::new();
    out.insert("extension".into(), vtext(&rule.extension));
    out.insert("match".into(), vtext(&rule.match_text));
    out.insert("replace".into(), vtext(&rule.replace));
    out.insert("word".into(), Variant::Bool(rule.word));
    out
}

// ---- Styles of blocks by tag ------------------------------------------------------------------------

/// Blocks carrying a tag drawn tinted (`#pilne` on a red band): the editor gives such a block a
/// background and a bar at its left edge in the tint, in the light and the dark theme.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagStyle {
    pub extension: String,
    /// As written after '#', NFC ("pilne", "Projekt/Dom", "Jan Kowalski").
    pub tag: String,
    /// One of [`tag_tints`] (the theme's colours) or "#rrggbb".
    pub tint: String,
    /// The tinted background.
    pub fill: bool,
    /// The bar at the left edge.
    pub bar: bool,
}

pub const MAX_TAG_STYLES_PER_EXTENSION: usize = 64;
pub const MAX_TAG_STYLES: usize = 256;

/// The tints that follow the theme.
pub fn tag_tints() -> &'static [&'static str] {
    &["accent", "success", "danger", "warning", "info", "neutral"]
}

/// A tag as tag styles compare it: without '#' (and `[[…]]`), NFC, lower case; "" when no tag can
/// be written so (docs/SYNTAX.md §3).
pub fn tag_style_key(tag: &str) -> String {
    let name = tag_name(tag);
    if name.is_empty() || tag_syntax(&name).is_empty() {
        return String::new();
    }
    name.to_lowercase()
}

/// A table of `brulion.app.tagStyle` (`{ tag, tint, fill?, bar? }`) as a [`TagStyle`] (its
/// extension left empty): `tag` a tag's name ("pilne", "#pilne", "#[[Jan Kowalski]]"), `tint` one
/// of [`tag_tints`] or a colour "#rgb" / "#rrggbb" (kept as "#rrggbb"; no alpha), `fill` / `bar`
/// booleans, not both false.
pub fn tag_style_from(table: &VariantMap) -> Result<TagStyle, String> {
    known_fields(table, &["tag", "tint", "fill", "bar"], "a tag style")?;
    let tag = match table.get("tag") {
        Some(Variant::String(s)) if !s.trim().is_empty() => s,
        _ => return Err("a tag style needs “tag”: the tag's name (\"pilne\")".into()),
    };
    if utf16_len(tag) > 200 || tag_style_key(tag).is_empty() {
        return Err(format!(
            "“{}” is no tag's name",
            crate::text::left(tag, 200)
        ));
    }
    let tint_text = match table.get("tint") {
        Some(Variant::String(s)) => s.trim().to_string(),
        _ => String::new(),
    };
    let tint = if tag_tints().contains(&tint_text.as_str()) {
        tint_text
    } else {
        let color = normalized_theme_color(&tint_text);
        if color.len() != 7 {
            return Err(format!(
                "“tint” is one of {}, or a colour \"#rrggbb\"",
                tag_tints().join(", ")
            ));
        }
        color
    };
    let style = TagStyle {
        extension: String::new(),
        tag: tag_name(tag),
        tint,
        fill: bool_field(table, "fill", true)?,
        bar: bool_field(table, "bar", true)?,
    };
    if !style.fill && !style.bar {
        return Err("a tag style shows a “fill”, a “bar” or both".into());
    }
    Ok(style)
}

/// A [`TagStyle`] as a table (`brulion.app.tagStyles()`).
pub fn tag_style_table(style: &TagStyle) -> VariantMap {
    let mut out = VariantMap::new();
    out.insert("extension".into(), vtext(&style.extension));
    out.insert("tag".into(), vtext(&style.tag));
    out.insert("tint".into(), vtext(&style.tint));
    out.insert("fill".into(), Variant::Bool(style.fill));
    out.insert("bar".into(), Variant::Bool(style.bar));
    out
}

// ---- Built-in views replaced ------------------------------------------------------------------------

/// A built-in view shown as an extension's own: the journal or the Tasks view drawn by the
/// extension. The route stays the built-in's; the app shows the extension's view `view` in its
/// place, with `params` and the route's own parameters over them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ViewReplacement {
    pub extension: String,
    /// One of [`replaceable_views`].
    pub builtin: String,
    /// One of the extension's views (`brulion.view`).
    pub view: String,
    /// What the view's render gets (the route's parameters win).
    pub params: VariantMap,
}

pub const MAX_VIEW_REPLACEMENTS: usize = 64;
/// The largest params of one replacement, as compact JSON.
pub const MAX_VIEW_REPLACEMENT_PARAMS: usize = 16 * 1024;

/// The built-in views an extension may replace.
pub fn replaceable_views() -> &'static [&'static str] {
    &[
        "journals", "tasks", "calendar", "habits", "graph", "allPages", "tags", "search",
    ]
}

/// A variant as `QJsonValue::fromVariant` writes it.
pub fn variant_to_json(value: &Variant) -> Json {
    match value {
        Variant::Null => Json::Null,
        Variant::Bool(b) => Json::Bool(*b),
        Variant::Int(n) => Json::Integer(*n),
        Variant::Double(d) => brulion_qtjson::qt_double(*d),
        Variant::String(s) => Json::from(s.as_str()),
        Variant::StringList(items) => {
            Json::Array(items.iter().map(|s| Json::from(s.as_str())).collect())
        }
        Variant::List(items) => Json::Array(items.iter().map(variant_to_json).collect()),
        Variant::Map(map) => Json::Object(variant_map_to_object(map)),
        other => Json::from(other.to_qstring().as_str()),
    }
}

/// `QJsonObject::fromVariantMap`.
pub fn variant_map_to_object(map: &VariantMap) -> Object {
    let mut object = Object::new();
    for (key, value) in map {
        object.insert(key.as_str(), variant_to_json(value));
    }
    object
}

/// `brulion.app.replaceView`'s arguments as a [`ViewReplacement`] (its extension left empty).
pub fn view_replacement_from(
    builtin: &str,
    view: &str,
    params: &VariantMap,
) -> Result<ViewReplacement, String> {
    if !replaceable_views().contains(&builtin) {
        return Err(format!(
            "“{}” cannot be replaced (one of {})",
            crate::text::left(builtin, 100),
            replaceable_views().join(", ")
        ));
    }
    if view.is_empty() || utf16_len(view) > 100 {
        return Err("argument 2 is the name of one of the extension's views".into());
    }
    let json = to_json(
        &Json::Object(variant_map_to_object(params)),
        JsonFormat::Compact,
    );
    if json.len() > MAX_VIEW_REPLACEMENT_PARAMS {
        return Err(format!(
            "the view's params are at most {MAX_VIEW_REPLACEMENT_PARAMS} bytes as JSON"
        ));
    }
    Ok(ViewReplacement {
        extension: String::new(),
        builtin: builtin.to_string(),
        view: view.to_string(),
        params: params.clone(),
    })
}

/// The route the app shows for `route` when `replacement` replaced its view: the extension's view
/// {view: "extension", extension, name, replaces: the built-in's name, …params, …the route's own
/// parameters}; `route` itself when its view is another one or it asks for the built-in
/// (`builtin = true`).
pub fn replaced_route(route: &VariantMap, replacement: &ViewReplacement) -> VariantMap {
    let view = route
        .get("view")
        .map(Variant::to_qstring)
        .unwrap_or_default();
    let builtin = route.get("builtin").is_some_and(Variant::to_bool);
    if view != replacement.builtin || builtin {
        return route.clone();
    }
    let mut out = replacement.params.clone();
    for (key, value) in route {
        out.insert(key.clone(), value.clone());
    }
    out.insert("view".into(), vtext("extension"));
    out.insert("extension".into(), vtext(&replacement.extension));
    out.insert("name".into(), vtext(&replacement.view));
    out.insert("replaces".into(), vtext(&replacement.builtin));
    out
}

/// A [`ViewReplacement`] as a table (`brulion.app.replacedViews()`).
pub fn view_replacement_table(replacement: &ViewReplacement) -> VariantMap {
    let mut out = VariantMap::new();
    out.insert("extension".into(), vtext(&replacement.extension));
    out.insert("builtin".into(), vtext(&replacement.builtin));
    out.insert("view".into(), vtext(&replacement.view));
    out.insert("params".into(), Variant::Map(replacement.params.clone()));
    out
}

// ---- The notebook's settings --------------------------------------------------------------------------

/// A setting of the notebook (.brulion/config.json, synced), not of a device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotebookSetting {
    /// `brulion.app.get`'s name, its key in the config ("journalsFolder"; "flashcards.tags"
    /// inside the "flashcards" object).
    pub key: &'static str,
    /// "path" | "text" | "choice" | "toggle".
    pub kind: &'static str,
    /// Choice: its values.
    pub options: &'static [&'static str],
    /// What it is, in English.
    pub label: &'static str,
}

const DAYS: &[&str] = &[
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];

const fn setting(
    key: &'static str,
    kind: &'static str,
    label: &'static str,
    options: &'static [&'static str],
) -> NotebookSetting {
    NotebookSetting {
        key,
        kind,
        options,
        label,
    }
}

static NOTEBOOK_SETTINGS: &[NotebookSetting] = &[
    setting(
        "journalsFolder",
        "path",
        "the folder of the daily notes",
        &[],
    ),
    setting(
        "journalFileFormat",
        "text",
        "the daily notes' file names, a date format (\"yyyy-MM-dd\")",
        &[],
    ),
    setting(
        "journalTemplate",
        "path",
        "the daily notes' template, a page's path (\"templates/journal.md\")",
        &[],
    ),
    setting(
        "templatesFolder",
        "path",
        "the folder of the templates",
        &[],
    ),
    setting(
        "newPagesFolder",
        "path",
        "the folder of new pages (\"\": the notebook's root)",
        &[],
    ),
    setting(
        "attachmentsFolder",
        "path",
        "the folder of pasted pictures and files",
        &[],
    ),
    setting(
        "weeklyFolder",
        "path",
        "the folder of the weekly notes",
        &[],
    ),
    setting(
        "weeklyFileFormat",
        "text",
        "the weekly notes' file names (\"yyyy-'W'ww\")",
        &[],
    ),
    setting("weeklyTemplate", "path", "the weekly notes' template", &[]),
    setting(
        "monthlyFolder",
        "path",
        "the folder of the monthly notes",
        &[],
    ),
    setting(
        "monthlyFileFormat",
        "text",
        "the monthly notes' file names (\"yyyy-MM\")",
        &[],
    ),
    setting(
        "monthlyTemplate",
        "path",
        "the monthly notes' template",
        &[],
    ),
    setting(
        "journalMode",
        "choice",
        "how daily notes are edited",
        &["outline", "document"],
    ),
    setting(
        "pageMode",
        "choice",
        "how new pages are edited",
        &["document", "outline"],
    ),
    setting(
        "defaultReminderTime",
        "text",
        "the time of a reminder given without one, \"HH:mm\"",
        &[],
    ),
    setting("weekStartsOn", "choice", "the first day of the week", DAYS),
    setting(
        "flashcards.tags",
        "text",
        "the tags of the decks, \"flashcards, fiszki\" (\"\": this device's)",
        &[],
    ),
    setting(
        "flashcards.singleLineSeparator",
        "text",
        "a one-line card's separator (\"::\")",
        &[],
    ),
    setting(
        "flashcards.singleLineReversedSeparator",
        "text",
        "a reversed one-line card's separator (\":::\")",
        &[],
    ),
    setting(
        "flashcards.multilineSeparator",
        "text",
        "a multi-line card's separator line (\"?\")",
        &[],
    ),
    setting(
        "flashcards.multilineReversedSeparator",
        "text",
        "a reversed multi-line card's separator (\"??\")",
        &[],
    ),
    setting(
        "flashcards.multilineEndMarker",
        "text",
        "the line that ends a multi-line card (\"\": a blank line)",
        &[],
    ),
    setting(
        "flashcards.clozeHighlights",
        "toggle",
        "==highlights== are clozes",
        &[],
    ),
    setting(
        "flashcards.clozeBold",
        "toggle",
        "**bold text** is a cloze",
        &[],
    ),
    setting(
        "flashcards.clozeCurly",
        "toggle",
        "{{curly brackets}} are clozes",
        &[],
    ),
    setting(
        "flashcards.foldersAsDecks",
        "toggle",
        "a card's deck is its note's folder",
        &[],
    ),
    setting(
        "flashcards.reviewTags",
        "text",
        "the tags of notes reviewed as a whole, \"review\" (\"\": that)",
        &[],
    ),
    setting(
        "themePage",
        "path",
        "the notebook's theme page (\"\": none; Settings → Appearance)",
        &[],
    ),
];

/// Every setting of the notebook, in Settings → Notebook's order.
pub fn notebook_settings() -> &'static [NotebookSetting] {
    NOTEBOOK_SETTINGS
}

/// The setting `key` (exact).
pub fn notebook_setting(key: &str) -> Option<&'static NotebookSetting> {
    NOTEBOOK_SETTINGS.iter().find(|s| s.key == key)
}

/// `setting`'s value in a notebook's config as `vault_config_json` gives it: a toggle a bool,
/// weekStartsOn its day's name ("monday"), the others their text.
pub fn notebook_setting_value(setting: &NotebookSetting, config: &VariantMap) -> Variant {
    let v = match setting.key.split_once('.') {
        None => config.get(setting.key).cloned().unwrap_or(Variant::Null),
        Some((head, rest)) => config.get(head).cloned().unwrap_or(Variant::Null).get(rest),
    };
    if setting.key == "weekStartsOn" {
        let day = v.to_i64();
        return vtext(if day >= 1 && day <= setting.options.len() as i64 {
            setting.options[(day - 1) as usize]
        } else {
            setting.options[0]
        });
    }
    if setting.kind == "toggle" {
        Variant::Bool(v.to_bool())
    } else {
        Variant::String(v.to_qstring())
    }
}

/// `value` (checked already) as the change of the config the app takes: {"journalsFolder":
/// "Dziennik"}, {"flashcards": {"tags": "fiszki"}}, {"weekStartsOn": 1}.
pub fn notebook_setting_change(setting: &NotebookSetting, value: &Variant) -> VariantMap {
    let mut v = value.clone();
    if setting.key == "weekStartsOn" {
        let text = value.to_qstring();
        let index = setting.options.iter().position(|o| *o == text);
        v = Variant::Int(index.map_or(-1, |i| i as i64) + 1);
    }
    let mut out = VariantMap::new();
    match setting.key.split_once('.') {
        None => {
            out.insert(setting.key.to_string(), v);
        }
        Some((head, rest)) => {
            out.insert(head.to_string(), vmap([(rest, v)]));
        }
    }
    out
}

/// `brulion.app.settings()`'s rows of the notebook's settings: {key, scope = "notebook", group =
/// "notebook", kind, label, value, options?}.
pub fn notebook_setting_rows(config: &VariantMap) -> Vec<Variant> {
    notebook_settings()
        .iter()
        .map(|s| {
            let mut row = VariantMap::new();
            row.insert("key".into(), vtext(s.key));
            row.insert("scope".into(), vtext("notebook"));
            row.insert("group".into(), vtext("notebook"));
            row.insert("kind".into(), vtext(s.kind));
            row.insert("label".into(), vtext(s.label));
            row.insert("value".into(), notebook_setting_value(s, config));
            if !s.options.is_empty() {
                row.insert(
                    "options".into(),
                    Variant::StringList(s.options.iter().map(|o| o.to_string()).collect()),
                );
            }
            Variant::Map(row)
        })
        .collect()
}

// ---- The app's operations -------------------------------------------------------------------------------

/// The operations `brulion.app` asks of the app through `Host::app`, each with its arguments:
/// state, commands, settings, get {key}, set {key, value}, navigate {route}, open {page, line?,
/// side?}, back, run {id}, toast {text, tone?, button?}.
pub fn app_operations() -> &'static [&'static str] {
    &[
        "state", "commands", "settings", "get", "set", "navigate", "open", "back", "run", "toast",
    ]
}

/// The ones that change the app need the permission "app" and are refused while the extension
/// loads and in macros.
pub fn is_app_change(operation: &str) -> bool {
    matches!(
        operation,
        "set" | "navigate" | "open" | "back" | "run" | "toast"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(&str, Variant)]) -> VariantMap {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.clone()))
            .collect()
    }

    #[test]
    fn a_theme_layer_is_checked_and_normalized() {
        let table = map(&[
            ("accent", vtext("#3A7")),
            ("radius", Variant::Int(8)),
            ("fontUi", vtext("  Inter ")),
            ("dark", vmap([("bg", vtext("#0B0D10"))])),
        ]);
        let layer = theme_layer_from(&table).unwrap();
        assert_eq!(layer.both["accent"], vtext("#33aa77"));
        assert_eq!(layer.both["radius"], Variant::Double(8.0));
        assert_eq!(layer.both["fontUi"], vtext("Inter"));
        assert_eq!(layer.dark["bg"], vtext("#0b0d10"));
        assert_eq!(layer.for_mode(true)["bg"], vtext("#0b0d10"));
        assert!(!layer.for_mode(false).contains_key("bg"));
    }

    #[test]
    fn a_misspelt_token_names_the_nearest() {
        let err = theme_layer_from(&map(&[("bgg", vtext("#000"))])).unwrap_err();
        assert_eq!(err, "unknown token “bgg” (did you mean “bg”?)");
        let err = theme_layer_from(&map(&[("zzzzzzzz", vtext("#000"))])).unwrap_err();
        assert_eq!(err, "unknown token “zzzzzzzz”");
        let err = theme_layer_from(&map(&[("radius", Variant::Int(99))])).unwrap_err();
        assert_eq!(err, "“radius” is a number from 0 to 32");
        let err = theme_layer_from(&map(&[("accent", Variant::Int(3))])).unwrap_err();
        assert_eq!(
            err,
            "“accent” is a colour: \"#rgb\", \"#rrggbb\" or \"#aarrggbb\", not qlonglong"
        );
        let err = theme_layer_from(&map(&[(
            "dark",
            vmap([("light", vmap([("bg", vtext("#000"))]))]),
        )]))
        .unwrap_err();
        assert_eq!(err, "“light” inside a mode's table");
    }

    #[test]
    fn colours_are_lower_case_and_ascii() {
        assert_eq!(normalized_theme_color(" #ABC "), "#aabbcc");
        assert_eq!(normalized_theme_color("#80112233"), "#80112233");
        assert_eq!(normalized_theme_color("#12345"), "");
        assert_eq!(normalized_theme_color("123"), "");
        // pinned difference: QChar::isDigit took any Unicode digit
        assert_eq!(normalized_theme_color("#١٢٣"), "");
    }

    #[test]
    fn contributions_follow_their_slot() {
        let item = map(&[
            ("id", vtext("gym")),
            ("icon", vtext("dumbbell")),
            ("label", vtext("  Siłownia  ")),
            ("view", vtext("today")),
            ("order", Variant::Int(2)),
        ]);
        let c = contribution_from("toolbar", &item).unwrap();
        assert_eq!(c.label, "Siłownia");
        assert_eq!(c.order, 2.0);
        assert_eq!(contribution_table(&c)["order"], Variant::Double(2.0));
        assert!(contribution_from("sidebar", &map(&[("id", vtext("a b"))])).is_err());
        // pinned difference: no trailing newline in an id
        let err = contribution_from("toolbar", &map(&[("id", vtext("gym\n"))])).unwrap_err();
        assert!(err.starts_with("an item needs an “id”"));
        let err = contribution_from(
            "toolbar",
            &map(&[("id", vtext("a")), ("comand", vtext("x"))]),
        )
        .unwrap_err();
        assert!(err.starts_with("an item has no field “comand”"));
        let err = contribution_from(
            "bottomNav",
            &map(&[
                ("id", vtext("a")),
                ("label", vtext("A")),
                ("page", vtext("P")),
            ]),
        )
        .unwrap_err();
        assert_eq!(
            err,
            "a button of “bottomNav” shows only its icon: it needs an “icon”"
        );
        assert_eq!(contribution_limits("share").all, MAX_SHARE_ACTIONS);
        assert_eq!(contribution_limits("toolbar").per_extension, 16);
    }

    #[test]
    fn input_rules_and_tag_styles() {
        let rule =
            input_rule_from(&map(&[("match", vtext("->")), ("replace", vtext("→"))])).unwrap();
        assert_eq!(
            (rule.match_text.as_str(), rule.replace.as_str()),
            ("->", "→")
        );
        assert!(!rule.word);
        assert_eq!(
            input_rule_from(&map(&[("match", vtext("a")), ("replace", vtext("a"))])).unwrap_err(),
            "“replace” is “match” itself"
        );
        assert!(
            input_rule_from(&map(&[
                ("match", vtext(" x")),
                ("replace", vtext("y")),
                ("word", Variant::Bool(true))
            ]))
            .is_err()
        );
        let style = tag_style_from(&map(&[
            ("tag", vtext("#[[Jan Kowalski]]")),
            ("tint", vtext("#ABC")),
        ]))
        .unwrap();
        assert_eq!(style.tag, "Jan Kowalski");
        assert_eq!(style.tint, "#aabbcc");
        assert_eq!(tag_style_key("#Pilne/"), "pilne");
        assert_eq!(tag_style_key("a|b"), "");
        assert!(
            tag_style_from(&map(&[
                ("tag", vtext("x")),
                ("tint", vtext("danger")),
                ("fill", Variant::Bool(false)),
                ("bar", Variant::Bool(false))
            ]))
            .is_err()
        );
    }

    #[test]
    fn views_are_replaced_by_route() {
        let r = view_replacement_from("tasks", "board", &map(&[("x", Variant::Int(1))])).unwrap();
        assert!(view_replacement_from("page", "board", &VariantMap::new()).is_err());
        let mut r = r;
        r.extension = "kanban".into();
        let route = map(&[("view", vtext("tasks")), ("x", Variant::Int(2))]);
        let out = replaced_route(&route, &r);
        assert_eq!(out["view"], vtext("extension"));
        assert_eq!(out["replaces"], vtext("tasks"));
        assert_eq!(out["x"], Variant::Int(2));
        let asks = map(&[("view", vtext("tasks")), ("builtin", Variant::Bool(true))]);
        assert_eq!(replaced_route(&asks, &r), asks);
    }

    #[test]
    fn notebook_settings_read_the_config() {
        let config = map(&[
            ("journalsFolder", vtext("Dziennik")),
            ("weekStartsOn", Variant::Int(7)),
            ("flashcards", vmap([("clozeBold", Variant::Bool(true))])),
        ]);
        let get = |key: &str| notebook_setting_value(notebook_setting(key).unwrap(), &config);
        assert_eq!(get("journalsFolder"), vtext("Dziennik"));
        assert_eq!(get("weekStartsOn"), vtext("sunday"));
        assert_eq!(get("flashcards.clozeBold"), Variant::Bool(true));
        assert_eq!(get("flashcards.clozeCurly"), Variant::Bool(false));
        let change =
            notebook_setting_change(notebook_setting("weekStartsOn").unwrap(), &vtext("tuesday"));
        assert_eq!(change["weekStartsOn"], Variant::Int(2));
        let change =
            notebook_setting_change(notebook_setting("flashcards.tags").unwrap(), &vtext("a"));
        assert_eq!(change["flashcards"], vmap([("tags", vtext("a"))]));
        assert_eq!(
            notebook_setting_rows(&config).len(),
            notebook_settings().len()
        );
    }

    #[test]
    fn stage3_slots_and_decorator_allowlist() {
        for slot in [
            "page.header",
            "page.footer",
            "agents.composer.controls",
            "agents.composer.below",
        ] {
            assert!(
                is_contribution_slot(slot),
                "{slot} must be a contribution slot"
            );
            assert!(is_decorator_slot(slot), "{slot} must be a decorator slot");
        }
        assert_eq!(
            contribution_limits("page.header"),
            ContributionLimits {
                per_extension: 4,
                all: 12
            }
        );
        assert_eq!(
            contribution_limits("page.footer"),
            ContributionLimits {
                per_extension: 4,
                all: 12
            }
        );
        assert_eq!(
            contribution_limits("agents.composer.controls"),
            ContributionLimits {
                per_extension: 2,
                all: 6
            }
        );
        assert_eq!(
            contribution_limits("agents.composer.below"),
            ContributionLimits {
                per_extension: 2,
                all: 4
            }
        );
        for slot in [
            "agents.toolCard",
            "note.blockRenderer",
            "agents.mentionProvider",
            "journal",
            "gym",
            "flashcards",
            "inspector.panels",
            "editor.inputRule",
            "editor.pasteTransform",
            "search.quickAction",
            "file.viewer",
            "app.view",
        ] {
            assert!(is_decorator_slot(slot), "{slot} must be a decorator slot");
        }
        for view in replaceable_views() {
            assert!(is_decorator_slot(view), "{view} must be a decorator slot");
        }
        assert!(is_protected_slot("settings"));
        assert!(is_protected_slot("extensions"));
        assert!(!is_decorator_slot("settings"));
        assert!(!is_decorator_slot("extensions"));
        assert!(!is_decorator_slot("unknown.slot"));
        assert!(!decorator_slots().contains(&"settings"));
        assert!(!decorator_slots().contains(&"extensions"));

        let item = map(&[
            ("id", vtext("notatka_naglowek")),
            ("label", vtext("Zażółć gęślą jaźń")),
            ("command", vtext("run")),
        ]);
        let c = contribution_from("page.header", &item).unwrap();
        assert_eq!(c.slot, "page.header");
        assert_eq!(c.label, "Zażółć gęślą jaźń");
    }
}

//! Theme pages controller (`src/app/shell/themepages.{h,cpp}`): pages tagged `#motyw` / `#theme`
//! whose ```` ```theme ```` blocks declare tokens of the app's theme.
//!
//! No Qt, no I/O of its own (R7): the host lends the open notebook's index, settings, overrides,
//! font installation check, clock, and page creation through [`ThemePagesHost`].

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::rc::Rc;

use brulion_dates::{Date, iso_date};
use brulion_extensions::appapi::{ThemeLayer, theme_token};
use brulion_extensions::themepage::{
    ThemeIssue, ThemeIssueKind, ThemePage, folded_theme_layer, is_theme_page, parse_theme_page,
    theme_block_text, theme_description,
};
use brulion_extensions::{Variant, VariantMap, vtext};
use brulion_index::VaultIndex;
use brulion_tr::tr;
use brulion_util::paths;

use crate::palette::{ThemeColors, ThemeOverrides, palette_map};

/// The appearance settings [`ThemePages`] reads for swatches and exporting the current look.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppearanceSettings {
    pub light_surface: String,
    pub dark_surface: String,
    pub accent_color: String,
    pub custom_accent: String,
    pub new_look: bool,
    pub ui_font_family: String,
    pub editor_mono_family: String,
}

/// What [`ThemePages`] asks of the application shell (R7: no Qt, no direct I/O).
pub trait ThemePagesHost {
    /// Whether a notebook is currently open.
    fn is_open(&self) -> bool;
    /// Whether the open notebook's index is ready.
    fn is_ready(&self) -> bool;
    /// Stable identifier of the open notebook (`Vault::id_for_path`), `""` when closed.
    fn notebook_id(&self) -> String;
    /// Borrow the open notebook's index, if available.
    fn with_index(&self, f: &mut dyn FnMut(&VaultIndex));
    /// The notebook's stored `themePage` setting from `.brulion/config.json`.
    fn notebook_theme(&self) -> String;
    /// Persist `themePage` in `.brulion/config.json`. Returns `false` if saving failed.
    fn set_notebook_theme(&self, path: &str) -> bool;
    /// Read a per-device boolean app setting.
    fn setting_bool(&self, key: &str, default: bool) -> bool;
    /// Write a per-device boolean app setting.
    fn set_setting_bool(&self, key: &str, value: bool);
    /// Read a per-device string app setting.
    fn setting_string(&self, key: &str) -> String;
    /// Write a per-device string app setting.
    fn set_setting_string(&self, key: &str, value: &str);
    /// Current appearance settings (surfaces, accent, new look, fonts).
    fn appearance(&self) -> AppearanceSettings;
    /// Current merged [`ThemeOverrides`] tokens (for [`ThemePages::export_current`]).
    fn overrides(&self, dark: bool) -> VariantMap;
    /// Apply the picked theme page's layer (empty path and empty layer when none).
    fn set_page_theme(&self, path: &str, layer: ThemeLayer);
    /// Whether `family` is installed on this device.
    fn is_font_installed(&self, family: &str) -> bool {
        let _ = family;
        true
    }
    /// Current UI language code (`"pl"`, `"en"`, `"de"`).
    fn language(&self) -> String;
    /// Today's local date (used in the exported theme page's description).
    fn today(&self) -> Date;
    /// Create a new page with `title` inside `folder` and `content`. Returns the created path on
    /// success, `None` when creation failed or a page already existed.
    fn create_page(&self, title: &str, folder: &str, content: &str) -> Option<String>;
}

/// One row of [`ThemePages::pages`], sorted by title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemePageRow {
    pub path: String,
    pub title: String,
    pub description: String,
    pub tokens: usize,
    pub issues: usize,
    pub current: bool,
    pub light_bg: String,
    pub light_accent: String,
    pub light_fg: String,
    pub dark_bg: String,
    pub dark_accent: String,
    pub dark_fg: String,
}

/// One translated issue of a theme page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemePageIssue {
    /// 0-based line number in the page.
    pub line: usize,
    pub text: String,
}

/// The state shown on a theme page's header chip ([`ThemePages::page_state`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemePageState {
    pub theme: bool,
    pub applied: bool,
    pub tokens: usize,
    pub blocks: usize,
    pub first_line: Option<usize>,
    pub issues: Vec<ThemePageIssue>,
}

/// Events emitted by [`ThemePages`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemePagesEvent {
    Changed,
}

/// Translated human-readable message for a [`ThemeIssue`], in the C++ context
/// `"brulion::shell::ThemePages"`.
pub fn issue_text(issue: &ThemeIssue) -> String {
    match issue.kind {
        ThemeIssueKind::Syntax => tr!(
            "brulion::shell::ThemePages",
            "“%1” is not “token: value”",
            &issue.value
        ),
        ThemeIssueKind::UnknownToken => {
            if issue.detail.is_empty() {
                tr!("brulion::shell::ThemePages", "no token “%1”", &issue.token)
            } else {
                tr!(
                    "brulion::shell::ThemePages",
                    "no token “%1” (did you mean “%2”?)",
                    &issue.token,
                    &issue.detail
                )
            }
        }
        ThemeIssueKind::BadColor => tr!(
            "brulion::shell::ThemePages",
            "“%1” is not a colour: “%2” (#rrggbb)",
            &issue.token,
            &issue.value
        ),
        ThemeIssueKind::BadNumber => tr!(
            "brulion::shell::ThemePages",
            "“%1” is a number from %2: “%3”",
            &issue.token,
            &issue.detail,
            &issue.value
        ),
        ThemeIssueKind::BadFont => tr!(
            "brulion::shell::ThemePages",
            "“%1” is not a font's name",
            &issue.token
        ),
        ThemeIssueKind::MissingFont => tr!(
            "brulion::shell::ThemePages",
            "the font “%1” is not installed on this device",
            &issue.value
        ),
        ThemeIssueKind::ModeInMode => tr!(
            "brulion::shell::ThemePages",
            "“%1:” inside “%2:”",
            &issue.token,
            &issue.detail
        ),
        ThemeIssueKind::ModeValue => tr!(
            "brulion::shell::ThemePages",
            "“%1:” starts the mode's tokens on the lines below it",
            &issue.token
        ),
        ThemeIssueKind::TooMany => tr!(
            "brulion::shell::ThemePages",
            "more than %1 tokens",
            &issue.detail
        ),
    }
}

#[derive(Debug, Clone)]
struct Entry {
    title: String,
    description: String,
    page: ThemePage,
}

/// Controller for a notebook's `#motyw` / `#theme` pages.
pub struct ThemePages {
    host: Rc<dyn ThemePagesHost>,
    pages: HashMap<String, Entry>,
    scanned: bool,
    revision: i32,
    events: Vec<ThemePagesEvent>,
}

impl fmt::Debug for ThemePages {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ThemePages")
            .field("count", &self.pages.len())
            .field("scanned", &self.scanned)
            .field("revision", &self.revision)
            .finish()
    }
}

impl ThemePages {
    pub fn new(host: Rc<dyn ThemePagesHost>) -> Self {
        let mut this = Self {
            host,
            pages: HashMap::new(),
            scanned: false,
            revision: 0,
            events: Vec::new(),
        };
        if this.host.is_ready() {
            this.rescan();
        }
        this
    }

    pub fn take_events(&mut self) -> Vec<ThemePagesEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn count(&self) -> usize {
        self.pages.len()
    }

    pub fn revision(&self) -> i32 {
        self.revision
    }

    pub fn notebook_theme(&self) -> String {
        if self.host.is_open() {
            self.host.notebook_theme()
        } else {
            String::new()
        }
    }

    pub fn device_only(&self) -> bool {
        let key = self.own_key();
        !key.is_empty() && self.host.setting_bool(&key, false)
    }

    pub fn set_device_only(&mut self, on: bool) {
        let own = self.own_key();
        if own.is_empty() || on == self.device_only() {
            return;
        }
        if on {
            let cur = self.current();
            self.host.set_setting_string(&self.page_key(), &cur);
        }
        self.host.set_setting_bool(&own, on);
        self.apply();
        self.bump();
    }

    pub fn current(&self) -> String {
        if !self.host.is_open() {
            return String::new();
        }
        if self.device_only() {
            self.host.setting_string(&self.page_key())
        } else {
            self.notebook_theme()
        }
    }

    pub fn missing(&self) -> bool {
        let path = self.current();
        !path.is_empty() && self.scanned && !self.pages.contains_key(&path)
    }

    pub fn is_theme_page_or_none(&self, path: &str) -> bool {
        path.is_empty() || self.pages.contains_key(path)
    }

    pub fn is_theme_page(&self, path: &str) -> bool {
        self.pages.contains_key(path)
    }

    pub fn page_applied(&self, path: &str) -> bool {
        self.pages.contains_key(path) && path == self.current()
    }

    pub fn page_tokens(&self, path: &str) -> usize {
        self.pages.get(path).map_or(0, |e| e.page.token_count())
    }

    pub fn page_blocks(&self, path: &str) -> usize {
        self.pages.get(path).map_or(0, |e| e.page.blocks)
    }

    pub fn page_issue_count(&self, path: &str) -> usize {
        self.pages.get(path).map_or(0, |e| e.page.issues.len())
    }

    /// 0-based line of the first ignored line, or `None` when none.
    pub fn page_issue_line(&self, path: &str) -> Option<usize> {
        self.pages
            .get(path)
            .and_then(|e| e.page.issues.first().map(|i| i.line))
    }

    /// Translated description of the first ignored line, or `""` when none.
    pub fn page_issue_text(&self, path: &str) -> String {
        self.pages
            .get(path)
            .and_then(|e| e.page.issues.first())
            .map_or_else(String::new, issue_text)
    }

    /// Full chip state for `path`, or `None` when `path` is not a theme page.
    pub fn page_state(&self, path: &str) -> Option<ThemePageState> {
        let entry = self.pages.get(path)?;
        let issues = entry
            .page
            .issues
            .iter()
            .map(|i| ThemePageIssue {
                line: i.line,
                text: issue_text(i),
            })
            .collect();
        Some(ThemePageState {
            theme: true,
            applied: path == self.current(),
            tokens: entry.page.token_count(),
            blocks: entry.page.blocks,
            first_line: entry.page.first_line,
            issues,
        })
    }

    /// Picks `raw_path` (`""` = none) as the notebook's or this device's theme page.
    pub fn pick(&mut self, raw_path: &str) -> bool {
        let path = paths::normalize(raw_path);
        if !self.host.is_open() || !self.is_theme_page_or_none(&path) {
            return false;
        }
        if self.device_only() {
            self.host.set_setting_string(&self.page_key(), &path);
        } else if !self.host.set_notebook_theme(&path) {
            return false;
        }
        self.apply();
        self.bump();
        true
    }

    /// All theme pages sorted by title (Polish collation, tie-broken by path), with swatches over
    /// the current appearance settings.
    pub fn pages(&self) -> Vec<ThemePageRow> {
        let s = self.host.appearance();
        let light = palette_map(
            false,
            &s.light_surface,
            &s.dark_surface,
            &s.accent_color,
            &s.custom_accent,
            s.new_look,
        );
        let dark = palette_map(
            true,
            &s.light_surface,
            &s.dark_surface,
            &s.accent_color,
            &s.custom_accent,
            s.new_look,
        );
        let picked = self.current();
        let mut order: Vec<&String> = self.pages.keys().collect();
        order.sort_by(|a, b| {
            let ta = &self.pages[*a].title;
            let tb = &self.pages[*b].title;
            brulion_text::compare_names(ta, tb).then_with(|| a.cmp(b))
        });
        let pick_color = |tokens: &VariantMap, palette: &BTreeMap<String, String>, token: &str| {
            tokens
                .get(token)
                .map(Variant::to_qstring)
                .filter(|s| !s.is_empty())
                .or_else(|| palette.get(token).cloned())
                .unwrap_or_default()
        };
        order
            .into_iter()
            .map(|path| {
                let e = &self.pages[path];
                let l = e.page.layer.for_mode(false);
                let d = e.page.layer.for_mode(true);
                ThemePageRow {
                    path: path.clone(),
                    title: e.title.clone(),
                    description: e.description.clone(),
                    tokens: e.page.token_count(),
                    issues: e.page.issues.len(),
                    current: *path == picked,
                    light_bg: pick_color(&l, &light, "bg"),
                    light_accent: pick_color(&l, &light, "accent"),
                    light_fg: pick_color(&l, &light, "fg"),
                    dark_bg: pick_color(&d, &dark, "bg"),
                    dark_accent: pick_color(&d, &dark, "accent"),
                    dark_fg: pick_color(&d, &dark, "fg"),
                }
            })
            .collect()
    }

    /// Exports the look currently in force as a new theme page in `"Themes"` (`"Motywy"`).
    /// Returns the created path, or `""` on failure.
    pub fn export_current(&self) -> String {
        if !self.host.is_open() {
            return String::new();
        }
        let s = self.host.appearance();
        let mut overrides_state = ThemeOverrides::new();
        overrides_state.set_tokens(self.host.overrides(false), self.host.overrides(true));
        let mut modes = [VariantMap::new(), VariantMap::new()];
        for (idx, dark) in [(0usize, false), (1usize, true)] {
            let mut colors = ThemeColors::new();
            colors.set_theme_overrides(overrides_state.clone());
            colors.set_dark(dark);
            colors.set_light_surface(&s.light_surface);
            colors.set_dark_surface(&s.dark_surface);
            colors.set_accent_name(&s.accent_color);
            colors.set_custom_accent(&s.custom_accent);
            let out = &mut modes[idx];
            for (key, value) in colors.map() {
                let name = if key == "accentOn" {
                    "fgOnAccent"
                } else {
                    key.as_str()
                };
                if theme_token(name).is_some() {
                    out.insert(name.to_string(), vtext(value.clone()));
                }
            }
            for (key, value) in self.host.overrides(dark) {
                if theme_token(&key).is_some() {
                    out.insert(key, value);
                }
            }
            if !out.contains_key("fontUi") && !s.ui_font_family.is_empty() {
                out.insert("fontUi".to_string(), vtext(s.ui_font_family.clone()));
            }
            if !out.contains_key("fontMono") && !s.editor_mono_family.is_empty() {
                out.insert("fontMono".to_string(), vtext(s.editor_mono_family.clone()));
            }
        }
        let layer = folded_theme_layer(&modes[0], &modes[1]);
        let polish = self.host.language() == "pl";
        let date = iso_date(self.host.today());
        let content = if polish {
            format!(
                "---\ntags: [motyw]\nopis: Wygląd aplikacji zapisany {date}.\n---\n\
                 Strona motywu: Ustawienia → Wygląd → Motywy włącza ją na każdym urządzeniu, które idzie \
                 za notatnikiem. Zmień kolor poniżej, a od razu będzie widać; skopiuj ten plik do innego \
                 notatnika, by zabrać motyw ze sobą.\n\n{}",
                theme_block_text(&layer)
            )
        } else {
            format!(
                "---\ntags: [theme]\ndescription: The look of the app, saved on {date}.\n---\n\
                 A theme page: Settings → Appearance → Themes applies it on every device that follows the \
                 notebook. Change a colour below and it shows at once; copy this file into another \
                 notebook to take the theme along.\n\n{}",
                theme_block_text(&layer)
            )
        };
        let title = if polish { "Mój motyw" } else { "My theme" };
        let folder = if polish { "Motywy" } else { "Themes" };
        self.host
            .create_page(title, folder, &content)
            .unwrap_or_default()
    }

    // ---- Host notifications (replacing Qt signals) ------------------------------------------

    /// Rescans all theme pages from the open notebook's index.
    pub fn rescan(&mut self) {
        self.pages.clear();
        let mut found = Vec::new();
        let mut had_index = false;
        self.host.with_index(&mut |index| {
            had_index = true;
            index.for_each_note(|path, note| {
                if is_theme_page(note) {
                    found.push(path.to_string());
                }
            });
        });
        self.scanned = had_index;
        for path in &found {
            self.update(path);
        }
        self.apply();
        self.bump();
    }

    /// Call when `Workspace::openChanged` fires.
    pub fn on_open_changed(&mut self) {
        self.pages.clear();
        self.scanned = false;
        if self.host.is_ready() {
            self.rescan();
        } else {
            self.apply();
            self.bump();
        }
    }

    /// Call when `Workspace::readyChanged` fires.
    pub fn on_ready_changed(&mut self) {
        if self.host.is_ready() && !self.scanned {
            self.rescan();
        }
    }

    /// Call when `Workspace::filesChanged` fires.
    pub fn on_files_changed(&mut self, changed: &[String]) {
        if !self.scanned {
            return;
        }
        let mut any = false;
        for path in changed {
            if self.update(path) {
                any = true;
            }
        }
        if !any {
            return;
        }
        self.apply();
        self.bump();
    }

    /// Call when `Workspace::configChanged` fires.
    pub fn on_config_changed(&mut self) {
        self.apply();
        self.bump();
    }

    /// Call when `Workspace::pathRemoved` fires.
    pub fn on_path_removed(&mut self, path: &str) {
        if self.pages.remove(path).is_some() {
            self.apply();
            self.bump();
        }
    }

    /// Call when `Workspace::folderRenamed` fires.
    pub fn on_folder_renamed(&mut self) {
        if self.scanned {
            self.rescan();
        }
    }

    /// Call when `Workspace::pathRenamed` fires.
    pub fn on_path_renamed(&mut self, old_path: &str, new_path: &str) {
        if self.scanned && self.pages.remove(old_path).is_some() {
            self.update(new_path);
            self.apply();
            self.bump();
        }
        let own = self.own_key();
        if own.is_empty() || !self.host.setting_bool(&own, false) {
            return;
        }
        let page_key = self.page_key();
        let mine = self.host.setting_string(&page_key);
        let prefix = format!("{old_path}/");
        if mine == old_path || (paths::is_markdown(&mine) && mine.starts_with(&prefix)) {
            let updated = format!("{new_path}{}", &mine[old_path.len()..]);
            self.host.set_setting_string(&page_key, &updated);
        }
    }

    /// Call when appearance settings change (`accentChanged`, `surfacesChanged`, `newLookChanged`).
    pub fn on_appearance_changed(&mut self) {
        self.bump();
    }

    /// Call when an app setting key changes (`AppSettings::valueChanged`).
    pub fn on_setting_changed(&mut self, key: &str) {
        if key == self.own_key() || key == self.page_key() {
            self.apply();
            self.bump();
        }
    }

    // ---- Internal ---------------------------------------------------------------------------

    fn own_key(&self) -> String {
        let id = self.host.notebook_id();
        if id.is_empty() {
            String::new()
        } else {
            format!("appearance/themePageOwn/{id}")
        }
    }

    fn page_key(&self) -> String {
        let id = self.host.notebook_id();
        if id.is_empty() {
            String::new()
        } else {
            format!("appearance/themePage/{id}")
        }
    }

    fn update(&mut self, path: &str) -> bool {
        let mut parsed_entry: Option<Entry> = None;
        if paths::is_markdown(path) {
            let host = &self.host;
            host.with_index(&mut |index| {
                if let Some(note) = index.note(path)
                    && is_theme_page(note)
                {
                    let content = index.content(path);
                    let font_check = |family: &str| host.is_font_installed(family.trim());
                    let font_check: &dyn Fn(&str) -> bool = &font_check;
                    let page = parse_theme_page(content.as_deref().unwrap_or(""), Some(font_check));
                    parsed_entry = Some(Entry {
                        title: note.title.clone(),
                        description: theme_description(note),
                        page,
                    });
                }
            });
        }
        let Some(entry) = parsed_entry else {
            return self.pages.remove(path).is_some();
        };
        if let Some(old) = self.pages.get(path)
            && old.title == entry.title
            && old.description == entry.description
            && old.page.layer == entry.page.layer
            && old.page.issues == entry.page.issues
            && old.page.blocks == entry.page.blocks
        {
            return false;
        }
        self.pages.insert(path.to_string(), entry);
        true
    }

    fn apply(&self) {
        let path = self.current();
        match self.pages.get(&path) {
            Some(entry) => self.host.set_page_theme(&path, entry.page.layer.clone()),
            None => self.host.set_page_theme("", ThemeLayer::default()),
        }
    }

    fn bump(&mut self) {
        self.revision += 1;
        self.events.push(ThemePagesEvent::Changed);
    }
}

// ---- In-memory host double for tests --------------------------------------------------------

/// In-memory [`ThemePagesHost`] over a real [`VaultIndex`], for unit and integration tests.
pub mod testing {
    use std::cell::RefCell;
    use std::collections::{HashMap, HashSet};

    use brulion_dates::Date;
    use brulion_extensions::VariantMap;
    use brulion_extensions::appapi::ThemeLayer;
    use brulion_index::VaultIndex;
    use brulion_markdown::VaultConfig;

    use crate::palette::ThemeOverrides;
    use crate::themepages::{AppearanceSettings, ThemePagesHost};

    /// Mutable test state behind [`FakeThemePagesHost`].
    #[derive(Debug)]
    pub struct FakeThemePagesState {
        pub open: bool,
        pub ready: bool,
        pub notebook_id: String,
        pub index: VaultIndex,
        pub notebook_theme: String,
        pub config_writable: bool,
        pub bool_settings: HashMap<String, bool>,
        pub string_settings: HashMap<String, String>,
        pub appearance: AppearanceSettings,
        pub overrides: ThemeOverrides,
        pub applied_path: String,
        pub applied_layer: ThemeLayer,
        pub installed_fonts: Option<HashSet<String>>,
        pub language: String,
        pub today: Date,
        pub created_pages: Vec<(String, String)>,
    }

    /// In-memory [`ThemePagesHost`] for tests.
    #[derive(Debug)]
    pub struct FakeThemePagesHost {
        pub state: RefCell<FakeThemePagesState>,
    }

    impl Default for FakeThemePagesHost {
        fn default() -> Self {
            Self::new()
        }
    }

    impl FakeThemePagesHost {
        pub fn new() -> Self {
            Self {
                state: RefCell::new(FakeThemePagesState {
                    open: true,
                    ready: true,
                    notebook_id: "nb-test".to_string(),
                    index: VaultIndex::new(VaultConfig::default()),
                    notebook_theme: String::new(),
                    config_writable: true,
                    bool_settings: HashMap::new(),
                    string_settings: HashMap::new(),
                    appearance: AppearanceSettings::default(),
                    overrides: ThemeOverrides::new(),
                    applied_path: String::new(),
                    applied_layer: ThemeLayer::default(),
                    installed_fonts: None,
                    language: "pl".to_string(),
                    today: Date::constant(2026, 11, 21),
                    created_pages: Vec::new(),
                }),
            }
        }

        pub fn write_note(&self, path: &str, content: &str) {
            self.state.borrow_mut().index.update(path, content);
        }

        pub fn remove_note(&self, path: &str) {
            self.state.borrow_mut().index.remove(path);
        }

        pub fn rename_note(&self, old_path: &str, new_path: &str) {
            let mut st = self.state.borrow_mut();
            let content = st
                .index
                .content(old_path)
                .map(|c| c.to_string())
                .unwrap_or_default();
            st.index.rename(old_path, new_path, &content);
        }

        pub fn overridden(&self, dark: bool, token: &str) -> String {
            self.state
                .borrow()
                .overrides
                .tokens(dark)
                .get(token)
                .map(brulion_extensions::Variant::to_qstring)
                .unwrap_or_default()
        }
    }

    impl ThemePagesHost for FakeThemePagesHost {
        fn is_open(&self) -> bool {
            self.state.borrow().open
        }

        fn is_ready(&self) -> bool {
            self.state.borrow().ready
        }

        fn notebook_id(&self) -> String {
            let st = self.state.borrow();
            if st.open {
                st.notebook_id.clone()
            } else {
                String::new()
            }
        }

        fn with_index(&self, f: &mut dyn FnMut(&VaultIndex)) {
            let st = self.state.borrow();
            if st.open {
                f(&st.index);
            }
        }

        fn notebook_theme(&self) -> String {
            self.state.borrow().notebook_theme.clone()
        }

        fn set_notebook_theme(&self, path: &str) -> bool {
            let mut st = self.state.borrow_mut();
            if !st.config_writable {
                return false;
            }
            st.notebook_theme = path.to_string();
            true
        }

        fn setting_bool(&self, key: &str, default: bool) -> bool {
            self.state
                .borrow()
                .bool_settings
                .get(key)
                .copied()
                .unwrap_or(default)
        }

        fn set_setting_bool(&self, key: &str, value: bool) {
            self.state
                .borrow_mut()
                .bool_settings
                .insert(key.to_string(), value);
        }

        fn setting_string(&self, key: &str) -> String {
            self.state
                .borrow()
                .string_settings
                .get(key)
                .cloned()
                .unwrap_or_default()
        }

        fn set_setting_string(&self, key: &str, value: &str) {
            self.state
                .borrow_mut()
                .string_settings
                .insert(key.to_string(), value.to_string());
        }

        fn appearance(&self) -> AppearanceSettings {
            self.state.borrow().appearance.clone()
        }

        fn overrides(&self, dark: bool) -> VariantMap {
            self.state.borrow().overrides.tokens(dark).clone()
        }

        fn set_page_theme(&self, path: &str, layer: ThemeLayer) {
            let mut st = self.state.borrow_mut();
            st.applied_path = path.to_string();
            let light = layer.for_mode(false);
            let dark = layer.for_mode(true);
            st.applied_layer = layer;
            st.overrides.set_tokens(light, dark);
        }

        fn is_font_installed(&self, family: &str) -> bool {
            match &self.state.borrow().installed_fonts {
                Some(set) => set.contains(family),
                None => true,
            }
        }

        fn language(&self) -> String {
            self.state.borrow().language.clone()
        }

        fn today(&self) -> Date {
            self.state.borrow().today
        }

        fn create_page(&self, title: &str, folder: &str, content: &str) -> Option<String> {
            let mut st = self.state.borrow_mut();
            let path = if folder.is_empty() {
                format!("{title}.md")
            } else {
                format!("{folder}/{title}.md")
            };
            if st.index.contains(&path) {
                return None;
            }
            st.index.update(&path, content);
            st.created_pages.push((path.clone(), content.to_string()));
            Some(path)
        }
    }
}

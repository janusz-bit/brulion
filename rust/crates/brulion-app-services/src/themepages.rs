//! Theme pages controller (`src/app/shell/themepages.{h,cpp}`, docs/SYNTAX.md §13 "Theme pages",
//! docs/UI.md "Look & feel"): scans the open notebook's index for pages tagged `motyw` / `theme`,
//! parses their ```` ```theme ```` blocks through [`brulion_extensions::themepage`], tracks the
//! active theme page (per-notebook or device-only), formats user-facing issue messages, builds
//! swatch preview rows, and exports the current appearance into a new theme page.

use std::collections::BTreeMap;
use std::fmt;

use brulion_extensions::appapi::{ThemeLayer, theme_token};
use brulion_extensions::host::{Variant, VariantMap};
use brulion_extensions::themepage::{
    ThemeIssue, ThemeIssueKind, ThemePage, folded_theme_layer, is_theme_page, parse_theme_page,
    theme_block_text, theme_description,
};
use brulion_markdown::ParsedNote;
use brulion_notebook::pages::{CreatedPage, create_page};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_vault::{ChangeSource, Vault};
use jiff::civil::Date;

/// One theme page row for Settings → Appearance → Themes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemePageSummary {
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

/// One formatted issue in a theme page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemePageIssueView {
    pub line: usize,
    pub text: String,
}

/// Per-page banner state returned by [`ThemePages::page_state`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemePageStateView {
    pub theme: bool,
    pub applied: bool,
    pub tokens: usize,
    pub blocks: usize,
    pub first_line: Option<usize>,
    pub issues: Vec<ThemePageIssueView>,
}

/// Base palette colours + overrides used for theme swatch previews and [`ThemePages::export_current`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AppearanceSnapshot {
    pub light_palette: VariantMap,
    pub dark_palette: VariantMap,
    pub light_overrides: VariantMap,
    pub dark_overrides: VariantMap,
    pub ui_font_family: String,
    pub editor_mono_family: String,
}

/// Narrow host interface supplying workspace, settings, font availability, and theme application
/// to [`ThemePages`].
pub trait ThemePagesHost {
    fn is_open(&self) -> bool;
    fn is_ready(&self) -> bool;
    fn notebook_id(&self) -> String;
    fn notebook_theme(&self) -> String;
    fn set_notebook_theme(&mut self, path: &str) -> bool;

    fn setting_bool(&self, key: &str, default: bool) -> bool;
    fn setting_string(&self, key: &str) -> String;
    fn set_setting_bool(&mut self, key: &str, value: bool);
    fn set_setting_string(&mut self, key: &str, value: &str);

    /// Iterate every indexed `(path, note)` pair in the open notebook.
    fn all_notes(&self) -> Vec<(String, ParsedNote)>;
    /// Look up one indexed note by vault path.
    fn note(&self, path: &str) -> Option<ParsedNote>;
    /// Raw Markdown text of an indexed note.
    fn content(&self, path: &str) -> String;

    /// Check whether a font family is installed on this device (`None` skips font checks).
    fn font_installed(&self, family: &str) -> bool {
        let _ = family;
        true
    }

    /// Apply (or clear, when `path` is empty) the active theme page layer.
    fn apply_page_theme(&mut self, path: &str, layer: &ThemeLayer);

    /// Current UI appearance palette & overrides for swatches / export.
    fn appearance_snapshot(&self) -> AppearanceSnapshot {
        AppearanceSnapshot::default()
    }

    /// Active extension / UI language code (`"pl"` for Polish, else English).
    fn language(&self) -> String {
        "en".to_owned()
    }

    /// Current local date for exported theme page metadata.
    fn today(&self) -> Date;

    /// Optional mutable access to the open [`Vault`] for [`ThemePages::export_current`].
    fn with_vault_mut(
        &mut self,
        f: &mut dyn FnMut(&mut Vault) -> CreatedPage,
    ) -> Option<CreatedPage> {
        let _ = f;
        None
    }
}

/// Format a [`ThemeIssue`] into its translated user-facing sentence.
pub fn format_theme_issue(issue: &ThemeIssue) -> String {
    match issue.kind {
        ThemeIssueKind::Syntax => {
            tr!(
                "brulion::shell::ThemePages",
                "“%1” is not “token: value”",
                issue.value
            )
        }
        ThemeIssueKind::UnknownToken => {
            if issue.detail.is_empty() {
                tr!("brulion::shell::ThemePages", "no token “%1”", issue.token)
            } else {
                tr!(
                    "brulion::shell::ThemePages",
                    "no token “%1” (did you mean “%2”?)",
                    issue.token,
                    issue.detail
                )
            }
        }
        ThemeIssueKind::BadColor => tr!(
            "brulion::shell::ThemePages",
            "“%1” is not a colour: “%2” (#rrggbb)",
            issue.token,
            issue.value
        ),
        ThemeIssueKind::BadNumber => tr!(
            "brulion::shell::ThemePages",
            "“%1” is a number from %2: “%3”",
            issue.token,
            issue.detail,
            issue.value
        ),
        ThemeIssueKind::BadFont => tr!(
            "brulion::shell::ThemePages",
            "“%1” is not a font's name",
            issue.token
        ),
        ThemeIssueKind::MissingFont => tr!(
            "brulion::shell::ThemePages",
            "the font “%1” is not installed on this device",
            issue.value
        ),
        ThemeIssueKind::ModeInMode => tr!(
            "brulion::shell::ThemePages",
            "“%1:” inside “%2:”",
            issue.token,
            issue.detail
        ),
        ThemeIssueKind::ModeValue => tr!(
            "brulion::shell::ThemePages",
            "“%1:” starts the mode's tokens on the lines below it",
            issue.token
        ),
        ThemeIssueKind::TooMany => tr!(
            "brulion::shell::ThemePages",
            "more than %1 tokens",
            issue.detail
        ),
    }
}

/// Build the Markdown content of an exported theme page from `snapshot`, `language`, and `today`.
pub fn build_exported_theme_page(
    snapshot: &AppearanceSnapshot,
    language: &str,
    today: Date,
) -> (String, ThemeLayer) {
    let build_mode = |palette: &VariantMap, overrides: &VariantMap| -> VariantMap {
        let mut out = VariantMap::new();
        for (k, v) in palette {
            let name = if k == "accentOn" {
                "fgOnAccent"
            } else {
                k.as_str()
            };
            if theme_token(name).is_some() {
                out.insert(name.to_owned(), v.clone());
            }
        }
        for (k, v) in overrides {
            if theme_token(k).is_some() {
                out.insert(k.clone(), v.clone());
            }
        }
        if !out.contains_key("fontUi") && !snapshot.ui_font_family.is_empty() {
            out.insert(
                "fontUi".to_owned(),
                Variant::String(snapshot.ui_font_family.clone()),
            );
        }
        if !out.contains_key("fontMono") && !snapshot.editor_mono_family.is_empty() {
            out.insert(
                "fontMono".to_owned(),
                Variant::String(snapshot.editor_mono_family.clone()),
            );
        }
        out
    };
    let light = build_mode(&snapshot.light_palette, &snapshot.light_overrides);
    let dark = build_mode(&snapshot.dark_palette, &snapshot.dark_overrides);
    let layer = folded_theme_layer(&light, &dark);
    let polish = language == "pl";
    let date = format!(
        "{:04}-{:02}-{:02}",
        today.year(),
        today.month(),
        today.day()
    );
    let header = if polish {
        format!(
            "---\ntags: [motyw]\nopis: Wygląd aplikacji zapisany {date}.\n---\n\
             Strona motywu: Ustawienia → Wygląd → Motywy włącza ją na każdym urządzeniu, które idzie za notatnikiem. \
             Zmień kolor poniżej, a od razu będzie widać; skopiuj ten plik do innego notatnika, by zabrać motyw ze sobą.\n\n"
        )
    } else {
        format!(
            "---\ntags: [theme]\ndescription: The look of the app, saved on {date}.\n---\n\
             A theme page: Settings → Appearance → Themes applies it on every device that follows the notebook. \
             Change a colour below and it shows at once; copy this file into another notebook to take the theme along.\n\n"
        )
    };
    let content = format!("{header}{}", theme_block_text(&layer));
    (content, layer)
}

#[derive(Debug, Clone)]
struct Entry {
    title: String,
    description: String,
    page: ThemePage,
}

/// Controller for notebook theme pages (`src/app/shell/themepages.h`).
pub struct ThemePages {
    pages: BTreeMap<String, Entry>,
    scanned: bool,
    revision: i32,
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

impl Default for ThemePages {
    fn default() -> Self {
        Self::new()
    }
}

impl ThemePages {
    pub fn new() -> Self {
        Self {
            pages: BTreeMap::new(),
            scanned: false,
            revision: 0,
        }
    }

    pub fn revision(&self) -> i32 {
        self.revision
    }

    pub fn scanned(&self) -> bool {
        self.scanned
    }

    fn own_key(host: &dyn ThemePagesHost) -> String {
        let id = host.notebook_id();
        if id.is_empty() {
            String::new()
        } else {
            format!("appearance/themePageOwn/{id}")
        }
    }

    fn page_key(host: &dyn ThemePagesHost) -> String {
        let id = host.notebook_id();
        if id.is_empty() {
            String::new()
        } else {
            format!("appearance/themePage/{id}")
        }
    }

    fn bump(&mut self) {
        self.revision += 1;
    }

    /// Call when the open notebook changes (`Workspace::openChanged`).
    pub fn reset(&mut self, host: &mut dyn ThemePagesHost) {
        self.pages.clear();
        self.scanned = false;
        if host.is_ready() {
            self.rescan(host);
        } else {
            self.apply(host);
            self.bump();
        }
    }

    /// Call when the workspace becomes ready (`Workspace::readyChanged`).
    pub fn on_ready(&mut self, host: &mut dyn ThemePagesHost) {
        if host.is_ready() && !self.scanned {
            self.rescan(host);
        }
    }

    /// Scan every note in the index and apply the currently selected theme page.
    pub fn rescan(&mut self, host: &mut dyn ThemePagesHost) {
        self.pages.clear();
        self.scanned = host.is_open();
        if host.is_open() {
            let found: Vec<String> = host
                .all_notes()
                .into_iter()
                .filter(|(_, note)| is_theme_page(note))
                .map(|(path, _)| path)
                .collect();
            for path in found {
                self.update(host, &path);
            }
        }
        self.apply(host);
        self.bump();
    }

    fn update(&mut self, host: &dyn ThemePagesHost, path: &str) -> bool {
        let note = if paths::is_markdown(path) {
            host.note(path)
        } else {
            None
        };
        let Some(note) = note else {
            return self.pages.remove(path).is_some();
        };
        if !is_theme_page(&note) {
            return self.pages.remove(path).is_some();
        }
        let content = host.content(path);
        let check = |family: &str| host.font_installed(family.trim());
        let entry = Entry {
            title: note.title.clone(),
            description: theme_description(&note),
            page: parse_theme_page(&content, Some(&check)),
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
        self.pages.insert(path.to_owned(), entry);
        true
    }

    /// Handle modified files (`Workspace::filesChanged`).
    pub fn on_files_changed(&mut self, host: &mut dyn ThemePagesHost, changed: &[String]) {
        if !self.scanned {
            return;
        }
        let mut any = false;
        for path in changed {
            any |= self.update(host, path);
        }
        if any {
            self.apply(host);
            self.bump();
        }
    }

    /// Handle notebook config change (`Workspace::configChanged`).
    pub fn on_config_changed(&mut self, host: &mut dyn ThemePagesHost) {
        self.apply(host);
        self.bump();
    }

    /// Handle removed page (`Workspace::pathRemoved`).
    pub fn on_path_removed(&mut self, host: &mut dyn ThemePagesHost, path: &str) {
        if self.pages.remove(path).is_some() {
            self.apply(host);
            self.bump();
        }
    }

    /// Handle folder rename (`Workspace::folderRenamed`).
    pub fn on_folder_renamed(&mut self, host: &mut dyn ThemePagesHost) {
        if self.scanned {
            self.rescan(host);
        }
    }

    /// Handle page or folder rename (`Workspace::pathRenamed`).
    pub fn on_path_renamed(
        &mut self,
        host: &mut dyn ThemePagesHost,
        old_path: &str,
        new_path: &str,
    ) {
        if self.scanned && self.pages.remove(old_path).is_some() {
            self.update(host, new_path);
            self.apply(host);
            self.bump();
        }
        let own = Self::own_key(host);
        if own.is_empty() || !host.setting_bool(&own, false) {
            return;
        }
        let key = Self::page_key(host);
        let mine = host.setting_string(&key);
        let prefix = format!("{old_path}/");
        if mine == old_path || (paths::is_markdown(&mine) && mine.starts_with(&prefix)) {
            let rebased = format!("{new_path}{}", &mine[old_path.len()..]);
            host.set_setting_string(&key, &rebased);
        }
    }

    /// Handle appearance setting changes (`accentChanged`, `surfacesChanged`, `newLookChanged`).
    pub fn on_appearance_changed(&mut self) {
        self.bump();
    }

    /// Handle a settings key change (`AppSettings::valueChanged`).
    pub fn on_setting_changed(&mut self, host: &mut dyn ThemePagesHost, key: &str) {
        if key == Self::own_key(host) || key == Self::page_key(host) {
            self.apply(host);
            self.bump();
        }
    }

    pub fn notebook_theme(&self, host: &dyn ThemePagesHost) -> String {
        if host.is_open() {
            host.notebook_theme()
        } else {
            String::new()
        }
    }

    pub fn device_only(&self, host: &dyn ThemePagesHost) -> bool {
        let key = Self::own_key(host);
        !key.is_empty() && host.setting_bool(&key, false)
    }

    pub fn set_device_only(&mut self, host: &mut dyn ThemePagesHost, on: bool) {
        let own = Self::own_key(host);
        if own.is_empty() || on == self.device_only(host) {
            return;
        }
        if on {
            let cur = self.current(host);
            let page_key = Self::page_key(host);
            host.set_setting_string(&page_key, &cur);
        }
        host.set_setting_bool(&own, on);
        self.apply(host);
        self.bump();
    }

    pub fn current(&self, host: &dyn ThemePagesHost) -> String {
        if !host.is_open() {
            return String::new();
        }
        if self.device_only(host) {
            host.setting_string(&Self::page_key(host))
        } else {
            self.notebook_theme(host)
        }
    }

    pub fn missing(&self, host: &dyn ThemePagesHost) -> bool {
        let path = self.current(host);
        !path.is_empty() && self.scanned && !self.pages.contains_key(&path)
    }

    pub fn is_theme_page_or_none(&self, path: &str) -> bool {
        path.is_empty() || self.pages.contains_key(path)
    }

    /// Select `raw_path` (or `""` for no theme page). Returns `false` if no notebook is open, the
    /// path is not a known theme page, or writing the notebook config fails.
    pub fn pick(&mut self, host: &mut dyn ThemePagesHost, raw_path: &str) -> bool {
        let path = paths::normalize(raw_path);
        if !host.is_open() || !self.is_theme_page_or_none(&path) {
            return false;
        }
        if self.device_only(host) {
            let key = Self::page_key(host);
            host.set_setting_string(&key, &path);
        } else if !host.set_notebook_theme(&path) {
            return false;
        }
        log::info!(
            "Theme page: {}{}",
            if path.is_empty() { "none" } else { &path },
            if self.device_only(host) {
                " (this device)"
            } else {
                ""
            }
        );
        self.apply(host);
        self.bump();
        true
    }

    pub fn apply(&self, host: &mut dyn ThemePagesHost) {
        let path = self.current(host);
        if let Some(entry) = self.pages.get(&path) {
            host.apply_page_theme(&path, &entry.page.layer);
        } else {
            host.apply_page_theme("", &ThemeLayer::default());
        }
    }

    /// All known theme pages sorted by title (then path) with light/dark preview swatches.
    pub fn pages(&self, host: &dyn ThemePagesHost) -> Vec<ThemePageSummary> {
        let snapshot = host.appearance_snapshot();
        let picked = self.current(host);
        let mut order: Vec<&String> = self.pages.keys().collect();
        order.sort_by(|a, b| {
            let ea = &self.pages[*a];
            let eb = &self.pages[*b];
            ea.title
                .to_lowercase()
                .cmp(&eb.title.to_lowercase())
                .then_with(|| ea.title.cmp(&eb.title))
                .then_with(|| a.cmp(b))
        });
        let pick_token = |tokens: &VariantMap, palette: &VariantMap, key: &str| -> String {
            tokens
                .get(key)
                .or_else(|| palette.get(key))
                .map(Variant::to_qstring)
                .unwrap_or_default()
        };
        let mut out = Vec::with_capacity(order.len());
        for path in order {
            let e = &self.pages[path];
            let l = e.page.layer.for_mode(false);
            let d = e.page.layer.for_mode(true);
            out.push(ThemePageSummary {
                path: path.clone(),
                title: e.title.clone(),
                description: e.description.clone(),
                tokens: e.page.token_count(),
                issues: e.page.issues.len(),
                current: *path == picked,
                light_bg: pick_token(&l, &snapshot.light_palette, "bg"),
                light_accent: pick_token(&l, &snapshot.light_palette, "accent"),
                light_fg: pick_token(&l, &snapshot.light_palette, "fg"),
                dark_bg: pick_token(&d, &snapshot.dark_palette, "bg"),
                dark_accent: pick_token(&d, &snapshot.dark_palette, "accent"),
                dark_fg: pick_token(&d, &snapshot.dark_palette, "fg"),
            });
        }
        out
    }

    pub fn page_state(&self, host: &dyn ThemePagesHost, path: &str) -> Option<ThemePageStateView> {
        let entry = self.pages.get(path)?;
        let issues = entry
            .page
            .issues
            .iter()
            .map(|issue| ThemePageIssueView {
                line: issue.line,
                text: format_theme_issue(issue),
            })
            .collect();
        Some(ThemePageStateView {
            theme: true,
            applied: path == self.current(host),
            tokens: entry.page.token_count(),
            blocks: entry.page.blocks,
            first_line: entry.page.first_line,
            issues,
        })
    }

    pub fn page_applied(&self, host: &dyn ThemePagesHost, path: &str) -> bool {
        self.pages.contains_key(path) && path == self.current(host)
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

    pub fn page_issue_line(&self, path: &str) -> Option<usize> {
        self.pages
            .get(path)
            .and_then(|e| e.page.issues.first().map(|i| i.line))
    }

    pub fn page_issue_text(&self, path: &str) -> String {
        self.pages
            .get(path)
            .and_then(|e| e.page.issues.first())
            .map(format_theme_issue)
            .unwrap_or_default()
    }

    /// Export the current appearance into a new theme page in `Themes/` (`Motywy/` in Polish).
    /// Returns the created vault path, or `""` on failure.
    pub fn export_current(&self, host: &mut dyn ThemePagesHost) -> String {
        if !host.is_open() {
            return String::new();
        }
        let snapshot = host.appearance_snapshot();
        let lang = host.language();
        let today = host.today();
        let (content, layer) = build_exported_theme_page(&snapshot, &lang, today);
        let polish = lang == "pl";
        let title = if polish { "Mój motyw" } else { "My theme" };
        let folder = if polish { "Motywy" } else { "Themes" };
        let created = host.with_vault_mut(&mut |vault| {
            create_page(
                vault,
                title,
                Some(folder),
                None,
                &content,
                ChangeSource::User,
            )
        });
        let Some(created) = created else {
            return String::new();
        };
        if created.path.is_empty() || created.existing {
            return String::new();
        }
        let total = layer.both.len() + layer.light.len() + layer.dark.len();
        log::info!("Theme page exported: {} ({} tokens)", created.path, total);
        created.path
    }
}

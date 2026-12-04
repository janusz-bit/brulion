//! PageController: the page's properties as typed fields (`pagecontroller_properties.cpp`,
//! docs/UI.md "Page properties"): the `pageProperties` description for the properties panel and
//! the page header, the page's look (icon and cover), the note's options and the title row.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

use brulion_markdown::{
    NoteOption, PageCover, PageCoverKind, PageIcon, PageIconKind, PageProperties, PageProperty,
    Properties, PropertyEditResult as MdEditResult, PropertyEditStatus, PropertySource,
    PropertyType, Value,
};

use super::{ControllerEvent, Focus, PageController};
use crate::blocktext::{self, BlockView, PagePropertyMap};
use crate::host::PropertyKeyInfo;

/// A tag or alias of the page from its properties (`{name, source, property, editable}`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PropertyName {
    pub name: String,
    pub source: &'static str,
    pub property: String,
    pub editable: bool,
}

/// The `pageProperties` description.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PagePropertiesView {
    pub items: Vec<PagePropertyMap>,
    pub tags: Vec<PropertyName>,
    pub aliases: Vec<PropertyName>,
    pub can_add: bool,
    /// "yaml" | "logseq".
    pub add_target: &'static str,
    pub has_yaml: bool,
    pub has_logseq: bool,
    pub editable: bool,
    /// "" | "notMapping" | "indented".
    pub problem: &'static str,
    /// The first shown properties row; -1: none.
    pub visible_row: isize,
    /// The shown row of the block new properties go to; -1: none.
    pub add_row: isize,
}

/// The page cover of [`LookView`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CoverView {
    /// "file" | "web" | "".
    pub kind: &'static str,
    pub target: String,
    pub position: f64,
    pub url: String,
    /// "ready" | "missing" | "ask" | "loading" | "failed" | "".
    pub state: String,
    pub host: String,
    pub error: String,
}

/// The page's look (`look`): `{icon: {kind, name}, cover}`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LookView {
    /// "emoji" | "app" | "".
    pub icon_kind: &'static str,
    pub icon_name: String,
    pub cover: CoverView,
}

/// The note's own options (`noteOptions`): "" (the device's setting) | "on" | "off"; text width
/// "" | "narrow" | "normal" | "wide" | "full"; tasks "" | "ignore".
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NoteOptionsView {
    pub line_numbers: &'static str,
    pub picture_frames: &'static str,
    pub picture_backing: &'static str,
    pub text_width: &'static str,
    pub tasks: &'static str,
}

/// The controller's state of the page's properties.
#[derive(Debug, Default)]
pub(crate) struct PropertiesState {
    pub page_properties: PagePropertiesView,
    pub text: String,
    pub read: bool,
    pub look_properties: Properties,
    pub look: LookView,
    pub note_options: NoteOptionsView,
    pub note_options_typed: brulion_markdown::NoteOptions,
    /// Folded key -> the notebook's type (`notebook_property_type`); taken when the index changes.
    pub notebook_types: OnceCell<HashMap<String, String>>,
}

fn nfc_lower(s: &str) -> String {
    brulion_util::unicode::nfc(s).to_lowercase()
}

fn flag(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "on",
        Some(false) => "off",
        None => "",
    }
}

impl PageController {
    pub fn page_properties(&self) -> &PagePropertiesView {
        &self.props.page_properties
    }

    pub fn look(&self) -> &LookView {
        &self.props.look
    }

    pub fn note_options(&self) -> &NoteOptionsView {
        &self.props.note_options
    }

    /// -1 the device's setting, 0 off, 1 on.
    pub fn code_line_numbers(&self) -> i32 {
        self.props
            .note_options_typed
            .line_numbers
            .map_or(-1, i32::from)
    }

    pub fn picture_frames(&self) -> i32 {
        self.props
            .note_options_typed
            .picture_frames
            .map_or(-1, i32::from)
    }

    pub fn picture_backing(&self) -> i32 {
        self.props
            .note_options_typed
            .picture_backing
            .map_or(-1, i32::from)
    }

    /// The width the note's text keeps within in pixels (0: full), -1: the device's setting.
    pub fn text_width(&self) -> i32 {
        self.props
            .note_options_typed
            .text_width
            .map_or(-1, |w| brulion_markdown::note_text_width_pixels(w) as i32)
    }

    /// The language the page says it is written in (`lang`, else `language`; lower case, the
    /// part before `-` or `_`); "" without one.
    pub fn note_language(&self) -> String {
        let value = |key: &str| {
            self.props
                .look_properties
                .get(key)
                .map(Value::to_qstring)
                .unwrap_or_default()
                .trim()
                .to_owned()
        };
        let mut lang = value("lang");
        if lang.is_empty() {
            lang = value("language");
        }
        lang.split(['-', '_']).next().unwrap_or("").to_lowercase()
    }

    pub(crate) fn update_title_row(&mut self) {
        let mut row: isize = -1;
        if self.zoom_block() < 0 && !self.path.is_empty() {
            let doc = self.model.document();
            let mut i = 0;
            while i < doc.count() && doc.at(i).kind == brulion_markdown::BlockKind::Frontmatter {
                i += 1;
            }
            if i < doc.count() {
                let shape = self.model.shape_at(i);
                if shape.view == BlockView::Heading
                    && shape.heading_level == 1
                    && brulion_text::fold_key(&blocktext::plain_text_of(doc.at(i), 400))
                        == brulion_text::fold_key(self.title().trim())
                {
                    row = i as isize;
                }
            }
        }
        if row == self.title_row {
            return;
        }
        self.title_row = row;
        self.events.push(ControllerEvent::TitleRowChanged);
    }

    pub(crate) fn update_page_properties(&mut self) {
        let mut property_text = if self.source_mode {
            self.source_text.clone()
        } else {
            String::new()
        };
        let mut rows = 0usize;
        let mut yaml_row: isize = -1;
        let mut logseq_row: isize = -1;
        {
            let doc = self.model.document();
            while !self.source_mode
                && rows < doc.count()
                && doc.at(rows).kind == brulion_markdown::BlockKind::Frontmatter
            {
                let yaml = brulion_markdown::find_frontmatter(&doc.at(rows).body).is_some();
                if if yaml { rows > 0 } else { logseq_row >= 0 } {
                    break;
                }
                property_text.push_str(&doc.at(rows).body);
                property_text.push('\n');
                if yaml {
                    yaml_row = rows as isize;
                } else {
                    logseq_row = rows as isize;
                }
                rows += 1;
            }
        }
        let mut map = self.props.page_properties.clone();
        if !self.props.read || property_text != self.props.text {
            self.props.read = true;
            self.props.text = property_text.clone();
            let props: PageProperties = brulion_markdown::read_page_properties(&property_text);
            let mut items = Vec::new();
            let mut tags = Vec::new();
            let mut aliases = Vec::new();
            let mut seen_tags = HashSet::new();
            let mut seen_aliases = HashSet::new();
            self.props.look_properties.clear();
            for p in &props.items {
                items.push(blocktext::page_property_map(p));
                // The look's properties (keys lower case, as parse_note keeps them): lists by
                // their items.
                self.props
                    .look_properties
                    .entry(p.key.to_lowercase())
                    .or_insert_with(|| {
                        if p.kind == PropertyType::List {
                            Value::StringList(p.items.clone())
                        } else {
                            p.value.clone()
                        }
                    });
                let Some(fixed) = brulion_markdown::fixed_property_type(&p.key) else {
                    continue;
                };
                if p.kind != fixed {
                    continue;
                }
                let (list, seen) = if fixed == PropertyType::Tags {
                    (&mut tags, &mut seen_tags)
                } else {
                    (&mut aliases, &mut seen_aliases)
                };
                for name in &p.items {
                    let folded = nfc_lower(name);
                    if seen.insert(folded) {
                        list.push(PropertyName {
                            name: name.clone(),
                            source: brulion_markdown::property_source_name(p.source),
                            property: p.key.clone(),
                            editable: p.editable,
                        });
                    }
                }
            }
            self.update_look();
            self.update_note_options();
            map = PagePropertiesView {
                items,
                tags,
                aliases,
                can_add: props.can_add(),
                add_target: brulion_markdown::property_source_name(props.add_target()),
                has_yaml: props.yaml.is_some(),
                has_logseq: props.logseq.is_some(),
                editable: props.yaml.as_ref().is_none_or(|y| y.editable),
                problem: props.yaml.as_ref().map_or("", |y| y.problem),
                visible_row: -1,
                add_row: -1,
            };
        }
        let mut shown = 0;
        while shown < rows && !self.model.is_row_visible(shown) {
            shown += 1;
        }
        map.visible_row = if shown < rows { shown as isize } else { -1 };
        let add_row = if map.add_target == "logseq" {
            logseq_row
        } else {
            yaml_row
        };
        map.add_row = if add_row >= 0 && self.model.is_row_visible(add_row as usize) {
            add_row
        } else {
            -1
        };
        if map == self.props.page_properties {
            return;
        }
        self.props.page_properties = map;
        self.events.push(ControllerEvent::PagePropertiesChanged);
    }

    pub(crate) fn update_look(&mut self) {
        let look = brulion_markdown::page_look(&self.props.look_properties);
        let c = &look.cover;
        let mut cover = CoverView {
            target: c.target.clone(),
            position: c.position,
            ..CoverView::default()
        };
        match c.kind {
            PageCoverKind::File => {
                let path = self
                    .host
                    .as_ref()
                    .map(|h| h.resolve_link(&c.target, &self.path))
                    .unwrap_or_default();
                let host = self.host.as_ref();
                let ready = !path.is_empty()
                    && brulion_util::paths::is_picture_path(&path)
                    && host.is_some_and(|h| h.can_decode_picture(&path));
                cover.kind = "file";
                cover.state = if ready { "ready" } else { "missing" }.into();
                if ready {
                    cover.url = host.unwrap().asset_url(&path);
                }
            }
            PageCoverKind::Web => {
                cover.kind = "web";
                let picture = self.host.as_ref().map(|h| h.web_picture(&c.target));
                cover.state = picture.as_ref().map_or_else(
                    || "ask".to_owned(),
                    |p| {
                        if p.state.is_empty() {
                            "ask".to_owned()
                        } else {
                            p.state.clone()
                        }
                    },
                );
                cover.url = picture.as_ref().map(|p| p.url.clone()).unwrap_or_default();
                cover.error = picture
                    .as_ref()
                    .map(|p| p.error.clone())
                    .unwrap_or_default();
                cover.host =
                    brulion_qurl::Url::parse(&c.target, brulion_qurl::ParsingMode::Tolerant).host();
            }
            PageCoverKind::None => {}
        }
        let icon = self.available_page_icon(look.icon);
        let view = LookView {
            icon_kind: match icon.kind {
                PageIconKind::Emoji => "emoji",
                PageIconKind::App => "app",
                PageIconKind::None => "",
            },
            icon_name: if icon.kind == PageIconKind::None {
                String::new()
            } else {
                icon.name
            },
            cover,
        };
        if view == self.props.look {
            return;
        }
        self.props.look = view;
        self.events.push(ControllerEvent::LookChanged);
    }

    /// `availablePageIcon`: an app icon only when the host's build has it.
    fn available_page_icon(&self, icon: brulion_markdown::PageIcon) -> brulion_markdown::PageIcon {
        if icon.kind == PageIconKind::App
            && !self
                .host
                .as_ref()
                .is_some_and(|h| h.has_app_icon(&icon.name))
        {
            return brulion_markdown::PageIcon::default();
        }
        icon
    }

    pub(crate) fn update_note_options(&mut self) {
        let o = brulion_markdown::note_options(&self.props.look_properties);
        let view = NoteOptionsView {
            line_numbers: flag(o.line_numbers),
            picture_frames: flag(o.picture_frames),
            picture_backing: flag(o.picture_backing),
            text_width: o
                .text_width
                .map_or("", brulion_markdown::note_text_width_name),
            tasks: if o.tasks_ignored { "ignore" } else { "" },
        };
        self.props.note_options_typed = o;
        if view == self.props.note_options {
            return;
        }
        self.props.note_options = view;
        self.events.push(ControllerEvent::NoteOptionsChanged);
    }

    /// The source a property edit names (`sourceFor`): `source` when it names one, else where
    /// `key` is, else where new properties go.
    pub(crate) fn property_source_for(
        props: &PageProperties,
        source: &str,
        key: &str,
    ) -> PropertySource {
        if let Some(named) = brulion_markdown::parse_property_source(source) {
            return named;
        }
        props
            .items
            .iter()
            .find(|p| {
                if p.source == PropertySource::Yaml {
                    p.key == key
                } else {
                    nfc_lower(&p.key) == nfc_lower(key)
                }
            })
            .map_or_else(|| props.add_target(), |p| p.source)
    }
}

// --- Edits (`setPageProperty` … `removePageListItem`) ------------------------------------------------

/// The result of a property edit (the C++'s `QVariantMap {ok, status, reason}`, plus `lost` of
/// [`PageController::set_page_property_type`]).
///
/// The read-only result (`readOnlyResult()`: `{ok: false, reason: "readingMode", row: -1}`) has
/// `status` "" and `reason` "readingMode"; its `row` is left out.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PropertyEditResult {
    /// Changed, or already so.
    pub ok: bool,
    /// `property_edit_status_name`: "changed" | "unchanged" | "notFound" | "unsafe" |
    /// "invalidKey" | "keyExists" | "reserved" | "invalidValue"; "" for the read-only result.
    pub status: &'static str,
    /// A sentence for a toast or a field's error (the English source text of the C++'s `tr()`);
    /// "" when ok (but a lost value's sentence, see `lost`).
    pub reason: String,
    /// `set_page_property_type`: the value could not be kept and was cleared (`reason` says so).
    /// Always false for the other edits (the C++ map has no `lost` there).
    pub lost: bool,
}

impl PropertyEditResult {
    /// `editResult(status, reason)`.
    fn new(status: PropertyEditStatus, reason: String) -> Self {
        PropertyEditResult {
            ok: matches!(
                status,
                PropertyEditStatus::Changed | PropertyEditStatus::Unchanged
            ),
            status: brulion_markdown::property_edit_status_name(status),
            reason,
            lost: false,
        }
    }

    /// `readOnlyResult()`.
    pub fn read_only() -> Self {
        PropertyEditResult {
            ok: false,
            status: "",
            reason: "readingMode".into(),
            lost: false,
        }
    }
}

/// A value suggestion of [`PageController::suggest_property_values`] (`{value, count, kind,
/// title, path}`; title and path only for a page).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PropertyValueSuggestion {
    pub value: String,
    pub count: usize,
    /// "value" | "page" | "tag".
    pub kind: &'static str,
    pub title: String,
    pub path: String,
}

/// `reasonFor`: why an edit was refused ("" when it was not).
fn reason_for(status: PropertyEditStatus, kind: &str, key_problem: &str) -> String {
    use PropertyEditStatus as S;
    match status {
        S::Changed | S::Unchanged => "",
        S::NotFound => "This property was changed elsewhere",
        S::Unsafe => {
            "The page's properties are not in a form Brulion can edit safely. Change them in the Markdown source (Ctrl+E)."
        }
        S::KeyExists => "A property with this name exists",
        S::Reserved => "The note mode is switched with the button in the page header",
        S::InvalidKey => match key_problem {
            "logseqKey" => "Logseq-style keys (key:: value) may only have letters a–z, digits, - and _",
            "lineBreak" => "A name cannot have line breaks",
            _ => "Enter a name",
        },
        S::InvalidValue => match kind {
            "number" => "Not a number",
            "date" => "Not a date",
            "datetime" => "Not a date and time",
            "checkbox" => "Neither yes nor no",
            "aliases" => "An alias with this character cannot be used in a link",
            "tags" => "Not a tag",
            _ => "This value cannot be written",
        },
    }
    .to_owned()
}

/// `lostReason`: the toast after a type change that could not keep the value.
fn lost_reason(kind: &str, value: &str) -> String {
    let template = match kind {
        "number" => "The value “%1” is not a number — it was cleared.",
        "checkbox" => "The value “%1” is neither yes nor no — it was cleared.",
        "date" => "The value “%1” is not a date — it was cleared.",
        "datetime" => "The value “%1” is not a date and time — it was cleared.",
        _ => "The value “%1” could not be kept — it was cleared.",
    };
    brulion_qt::arg(template, &[value])
}

fn list_kind(kind: &str) -> Option<PropertyType> {
    match kind {
        "tags" => Some(PropertyType::Tags),
        "aliases" => Some(PropertyType::Aliases),
        _ => None,
    }
}

/// `keyEditResult`: the result of setting or adding property `key` as `kind` in `source` (a key
/// with a fixed type is checked as that type).
fn key_edit_result(
    status: PropertyEditStatus,
    key: &str,
    kind: &str,
    source: PropertySource,
) -> PropertyEditResult {
    let kind = match brulion_markdown::fixed_property_type(key) {
        Some(fixed) => brulion_markdown::property_type_name(fixed),
        None => kind,
    };
    PropertyEditResult::new(
        status,
        reason_for(
            status,
            kind,
            brulion_markdown::check_property_key(key, source),
        ),
    )
}

/// `findAnyCase`: the first property named `key` in any case (either block).
fn find_any_case<'a>(props: &'a PageProperties, key: &str) -> Option<&'a PageProperty> {
    props
        .items
        .iter()
        .find(|p| brulion_qt::eq_ignoring_case(&p.key, key))
}

/// `setLookProperty`: set `key` where the page has it (any case: the key as written), else where
/// new properties go.
fn set_look_property(content: &str, key: &str, value: &Value, kind: PropertyType) -> MdEditResult {
    let props = brulion_markdown::read_page_properties(content);
    if let Some(p) = find_any_case(&props, key) {
        return brulion_markdown::set_page_property(content, p.source, &p.key, value, kind);
    }
    brulion_markdown::set_page_property(content, props.add_target(), key, value, kind)
}

/// `removeLookProperties`: remove every property named one of `keys` (any case, either block);
/// Unchanged when none.
fn remove_look_properties(content: &str, keys: &[&str]) -> MdEditResult {
    let mut out = MdEditResult {
        content: content.to_owned(),
        status: PropertyEditStatus::Unchanged,
    };
    for key in keys {
        for _guard in 0..8 {
            let props = brulion_markdown::read_page_properties(&out.content);
            let Some(p) = find_any_case(&props, key) else {
                break;
            };
            let r = brulion_markdown::remove_page_property(&out.content, p.source, &p.key);
            if r.status != PropertyEditStatus::Changed {
                return MdEditResult {
                    content: content.to_owned(),
                    status: r.status,
                };
            }
            out = r;
        }
    }
    out
}

/// `findFirstOf`: the first property of the page named one of `keys` (in their order; any case).
fn find_first_of<'a>(props: &'a PageProperties, keys: &[&str]) -> Option<&'a PageProperty> {
    keys.iter().find_map(|k| find_any_case(props, k))
}

impl PageController {
    /// Replace the page's text (the source text in source mode) by the edit's content as one undo
    /// step when it says Changed (`applyPropertyEdit`); NotFound before the page is loaded.
    pub(crate) fn apply_property_edit(
        &mut self,
        edit: impl FnOnce(&str) -> MdEditResult,
    ) -> PropertyEditStatus {
        if !self.loaded {
            return PropertyEditStatus::NotFound;
        }
        // A fence being typed is closed first, as save() writes it: the text read again after the
        // edit must not run its code block on over the page.
        self.close_lone_fence(self.editing_uid);
        let current = if self.source_mode {
            self.source_text.clone()
        } else {
            self.text()
        };
        let r = edit(&current);
        if r.status != PropertyEditStatus::Changed {
            return r.status;
        }
        if self.source_mode {
            self.source_text = r.content;
            self.source_edited = true;
            self.emit(ControllerEvent::SourceTextChanged);
            self.mark_dirty(0, true);
            self.update_page_properties();
        } else {
            // One undo step; the block being edited (if any) keeps its caret: it follows its block.
            self.apply_text(&r.content, &Focus::at(-1, -1));
        }
        self.resolve_mode(false, None);
        self.sync_model();
        r.status
    }

    /// Replace the page's text (the source text in source mode) by `edit(text)` as one undo step
    /// — a database view's cell or card on this page. False when the page refuses edits or
    /// nothing changed.
    pub fn apply_content_edit(&mut self, edit: impl FnOnce(&str) -> String) -> bool {
        if self.refuses_edit() {
            return false;
        }
        let status = self.apply_property_edit(|content| {
            let edited = edit(content);
            let status = if edited == content {
                PropertyEditStatus::Unchanged
            } else {
                PropertyEditStatus::Changed
            };
            MdEditResult {
                content: edited,
                status,
            }
        });
        status == PropertyEditStatus::Changed
    }

    /// Set property `key` to `value` written as `kind` (a `property_type_name`) — added when the
    /// page has no such key. `source` "yaml" | "logseq" | "" (where the key is, else where new
    /// properties go). One undo step.
    pub fn set_page_property(
        &mut self,
        source: &str,
        key: &str,
        value: &Value,
        kind: &str,
    ) -> PropertyEditResult {
        if self.refuses_edit() {
            return PropertyEditResult::read_only();
        }
        let k = key.trim();
        let mut resolved = PropertySource::Yaml;
        let status = self.apply_property_edit(|content| {
            resolved = Self::property_source_for(
                &brulion_markdown::read_page_properties(content),
                source,
                k,
            );
            let t = brulion_markdown::parse_property_type(kind).unwrap_or(PropertyType::Text);
            brulion_markdown::set_page_property(content, resolved, k, value, t)
        });
        key_edit_result(status, k, kind, resolved)
    }

    /// "Add property": the new property `key` with `value` (empty: the type's empty value) —
    /// refused with "keyExists" when the page has the key already (either block, any case).
    pub fn add_page_property(
        &mut self,
        source: &str,
        key: &str,
        value: &Value,
        kind: &str,
    ) -> PropertyEditResult {
        if self.refuses_edit() {
            return PropertyEditResult::read_only();
        }
        let k = key.trim();
        let mut resolved = PropertySource::Yaml;
        let status = self.apply_property_edit(|content| {
            resolved = brulion_markdown::parse_property_source(source)
                .unwrap_or_else(|| brulion_markdown::read_page_properties(content).add_target());
            let t = brulion_markdown::parse_property_type(kind).unwrap_or(PropertyType::Text);
            brulion_markdown::add_page_property(content, resolved, k, value, t)
        });
        key_edit_result(status, k, kind, resolved)
    }

    pub fn remove_page_property(&mut self, source: &str, key: &str) -> PropertyEditResult {
        if self.refuses_edit() {
            return PropertyEditResult::read_only();
        }
        let status = self.apply_property_edit(|content| {
            let s = Self::property_source_for(
                &brulion_markdown::read_page_properties(content),
                source,
                key,
            );
            brulion_markdown::remove_page_property(content, s, key)
        });
        PropertyEditResult::new(status, reason_for(status, "", ""))
    }

    pub fn rename_page_property(
        &mut self,
        source: &str,
        old_key: &str,
        new_key: &str,
    ) -> PropertyEditResult {
        if self.refuses_edit() {
            return PropertyEditResult::read_only();
        }
        let k = new_key.trim();
        let mut resolved = PropertySource::Yaml;
        let status = self.apply_property_edit(|content| {
            resolved = Self::property_source_for(
                &brulion_markdown::read_page_properties(content),
                source,
                old_key,
            );
            brulion_markdown::rename_page_property(content, resolved, old_key, k)
        });
        PropertyEditResult::new(
            status,
            reason_for(
                status,
                "",
                brulion_markdown::check_property_key(k, resolved),
            ),
        )
    }

    /// The type menu: the value converted to `kind` (`convert_property_value`); a value that
    /// cannot be kept is cleared and the result says `lost` (its reason the toast's sentence).
    pub fn set_page_property_type(
        &mut self,
        source: &str,
        key: &str,
        kind: &str,
    ) -> PropertyEditResult {
        if self.refuses_edit() {
            return PropertyEditResult::read_only();
        }
        let to = brulion_markdown::parse_property_type(kind);
        let mut lost = false;
        let mut previous = String::new();
        let status = self.apply_property_edit(|content| {
            let props = brulion_markdown::read_page_properties(content);
            let Some(p) = props.find(Self::property_source_for(&props, source, key), key) else {
                return MdEditResult {
                    content: content.to_owned(),
                    status: PropertyEditStatus::NotFound,
                };
            };
            let to = match to {
                Some(t)
                    if t != PropertyType::Unsupported
                        && brulion_markdown::fixed_property_type(&p.key).is_none() =>
                {
                    t
                }
                _ => {
                    return MdEditResult {
                        content: content.to_owned(),
                        status: PropertyEditStatus::InvalidValue,
                    };
                }
            };
            previous = p.text.clone();
            let converted = brulion_markdown::convert_property_value(&p.value, p.kind, to);
            lost = converted.is_none();
            brulion_markdown::set_page_property(
                content,
                p.source,
                &p.key,
                &converted.unwrap_or_default(),
                to,
            )
        });
        let mut out = PropertyEditResult::new(status, reason_for(status, kind, ""));
        out.lost = lost && out.ok;
        if out.lost {
            out.reason = lost_reason(kind, &previous);
        }
        out
    }

    /// The page icon: `kind` "emoji" | "app" with its `name`, written as the property `icon`;
    /// `kind` "" removes the icon (`icon` and `banner_icon`). One undo step.
    pub fn set_page_icon(&mut self, kind: &str, name: &str) -> PropertyEditResult {
        if self.refuses_edit() {
            return PropertyEditResult::read_only();
        }
        let icon = match kind {
            "emoji" => PageIcon::emoji(name.trim()),
            "app" => PageIcon::app(name.trim()),
            _ => PageIcon::default(),
        };
        let value = brulion_markdown::page_icon_value(&icon);
        if !kind.is_empty()
            && (value.is_empty() || brulion_markdown::parse_page_icon(&value) != icon)
        {
            return PropertyEditResult::new(
                PropertyEditStatus::InvalidValue,
                "Not an emoji or an icon of the app".into(),
            );
        }
        let status = self.apply_property_edit(|content| {
            if value.is_empty() {
                return remove_look_properties(
                    content,
                    &[
                        brulion_markdown::pagelook::PAGE_ICON_KEY,
                        brulion_markdown::pagelook::PAGE_ICON_FALLBACK_KEY,
                    ],
                );
            }
            set_look_property(
                content,
                brulion_markdown::pagelook::PAGE_ICON_KEY,
                &Value::String(value.clone()),
                PropertyType::Text,
            )
        });
        PropertyEditResult::new(status, reason_for(status, "text", ""))
    }

    /// The cover: `target` a notebook file's vault path (written `banner: "![[link]]"` with the
    /// shortest link to it) or an http(s) URL; "" removes it (`banner` and `banner_y`).
    pub fn set_page_cover(&mut self, given: &str) -> PropertyEditResult {
        if self.refuses_edit() {
            return PropertyEditResult::read_only();
        }
        let target = given.trim();
        let mut value = String::new();
        if !target.is_empty() {
            let mut cover = brulion_markdown::parse_page_cover(&Value::String(target.to_owned()));
            if cover.kind != PageCoverKind::Web {
                // A notebook file: the shortest link to it, as `[[` completion writes one.
                let path = brulion_util::paths::normalize(target);
                let mut link = self
                    .host
                    .as_ref()
                    .map(|h| h.link_target(&path, &self.path))
                    .unwrap_or_default();
                if link.is_empty() {
                    link = path;
                }
                cover = PageCover {
                    kind: PageCoverKind::File,
                    target: link,
                    position: 0.5,
                };
            }
            value = brulion_markdown::page_cover_value(&cover);
            // A name no wiki link can hold (`]]`, `|`, `#`) would read as another file.
            if brulion_markdown::parse_page_cover(&Value::String(value.clone())).target
                != cover.target
            {
                return PropertyEditResult::new(
                    PropertyEditStatus::InvalidValue,
                    "This file's name cannot be used in a link".into(),
                );
            }
        }
        let status = self.apply_property_edit(|content| {
            if value.is_empty() {
                return remove_look_properties(
                    content,
                    &[
                        brulion_markdown::pagelook::PAGE_COVER_KEY,
                        brulion_markdown::pagelook::PAGE_COVER_POSITION_KEY,
                    ],
                );
            }
            set_look_property(
                content,
                brulion_markdown::pagelook::PAGE_COVER_KEY,
                &Value::String(value.clone()),
                PropertyType::Text,
            )
        });
        PropertyEditResult::new(status, reason_for(status, "text", ""))
    }

    /// The cover's vertical position: 0 top … 1 bottom (`banner_y`, two decimals).
    pub fn set_page_cover_position(&mut self, position: f64) -> PropertyEditResult {
        if self.refuses_edit() {
            return PropertyEditResult::read_only();
        }
        let value = Value::String(brulion_markdown::cover_position_value(position));
        let status = self.apply_property_edit(|content| {
            set_look_property(
                content,
                brulion_markdown::pagelook::PAGE_COVER_POSITION_KEY,
                &value,
                PropertyType::Number,
            )
        });
        PropertyEditResult::new(status, reason_for(status, "number", ""))
    }

    /// Set option `name` ("lineNumbers" | "pictureFrames" | "pictureBacking" | "textWidth" |
    /// "tasks") to `given` as in [`NoteOptionsView`] ("on" / "off"; a width's name; "ignore");
    /// "" removes every key of the option. The key the note has keeps its place and its
    /// language; a new one is the interface's. One undo step.
    pub fn set_note_option(&mut self, name: &str, given: &str) -> PropertyEditResult {
        if self.refuses_edit() {
            return PropertyEditResult::read_only();
        }
        let option = brulion_markdown::parse_note_option_name(name);
        let value = given.trim();
        let width = brulion_markdown::note_text_width_from_name(value);
        let valid = match option {
            None => false,
            Some(_) if value.is_empty() => true,
            Some(NoteOption::TextWidth) => width.is_some(),
            Some(NoteOption::Tasks) => value == "ignore",
            Some(_) => value == "on" || value == "off",
        };
        let Some(option) = option.filter(|_| valid) else {
            return PropertyEditResult::new(
                PropertyEditStatus::InvalidValue,
                "Not an option of a note".into(),
            );
        };
        let keys = brulion_markdown::note_option_keys(option);
        let polish_ui = self.locale == brulion_dates::UiLocale::Polish;
        let status = self.apply_property_edit(|content| {
            if value.is_empty() {
                let mut out = MdEditResult {
                    content: content.to_owned(),
                    status: PropertyEditStatus::Unchanged,
                };
                for key in keys {
                    let r = remove_look_properties(&out.content, &[key]);
                    match r.status {
                        PropertyEditStatus::Changed => out = r,
                        PropertyEditStatus::Unchanged => {}
                        status => {
                            return MdEditResult {
                                content: content.to_owned(),
                                status,
                            };
                        }
                    }
                }
                return out;
            }
            // The key the note has (its language decides the value's), else the interface's.
            let props = brulion_markdown::read_page_properties(content);
            let existing = find_first_of(&props, &keys);
            let polish =
                existing.map_or(polish_ui, |p| brulion_qt::eq_ignoring_case(&p.key, keys[1]));
            let (written, kind) = match option {
                NoteOption::LineNumbers
                | NoteOption::PictureFrames
                | NoteOption::PictureBacking => {
                    (Value::Bool(value == "on"), PropertyType::Checkbox)
                }
                NoteOption::TextWidth => {
                    let width = width.expect("validated above");
                    (
                        Value::String(
                            brulion_markdown::note_text_width_value(width, polish).into(),
                        ),
                        PropertyType::Text,
                    )
                }
                NoteOption::Tasks => (
                    Value::String(if polish { "ignoruj" } else { "ignore" }.into()),
                    PropertyType::Text,
                ),
            };
            if let Some(p) = existing {
                return brulion_markdown::set_page_property(
                    content, p.source, &p.key, &written, kind,
                );
            }
            brulion_markdown::set_page_property(
                content,
                props.add_target(),
                brulion_markdown::note_option_key(option, polish),
                &written,
                kind,
            )
        });
        PropertyEditResult::new(status, reason_for(status, "", ""))
    }

    /// The page header's tags and aliases: `kind` "tags" | "aliases" (`add_page_list_item`).
    pub fn add_page_list_item(&mut self, kind: &str, item: &str) -> PropertyEditResult {
        if self.refuses_edit() {
            return PropertyEditResult::read_only();
        }
        let status = match list_kind(kind) {
            Some(k) => self.apply_property_edit(|content| {
                brulion_markdown::add_page_list_item(content, k, item)
            }),
            None => PropertyEditStatus::InvalidValue,
        };
        PropertyEditResult::new(status, reason_for(status, kind, ""))
    }

    pub fn remove_page_list_item(&mut self, kind: &str, item: &str) -> PropertyEditResult {
        if self.refuses_edit() {
            return PropertyEditResult::read_only();
        }
        let status = match list_kind(kind) {
            Some(k) => self.apply_property_edit(|content| {
                brulion_markdown::remove_page_list_item(content, k, item)
            }),
            None => PropertyEditStatus::NotFound,
        };
        PropertyEditResult::new(status, reason_for(status, kind, ""))
    }

    // --- Suggestions ------------------------------------------------------------------------------

    /// Key suggestions: the notebook's property keys whose folded text starts with / contains
    /// `prefix`, without the page's own keys and `brulion` (the C++'s default `limit` is 12).
    pub fn suggest_property_keys(&self, prefix: &str, limit: usize) -> Vec<PropertyKeyInfo> {
        let mut out = Vec::new();
        let Some(host) = self.host.as_ref() else {
            return out;
        };
        if limit == 0 {
            return out;
        }
        let mut own: HashSet<String> = HashSet::from([nfc_lower(brulion_markdown::NOTE_MODE_KEY)]);
        for p in &self.props.page_properties.items {
            own.insert(nfc_lower(&p.key));
        }
        let typed = brulion_text::fold_key(prefix.trim());
        let mut contains = Vec::new();
        for k in host.property_keys() {
            if own.contains(&nfc_lower(&k.key)) {
                continue;
            }
            let folded = brulion_text::fold_key(&k.key);
            if typed.is_empty() || folded.starts_with(&typed) {
                out.push(k);
            } else if folded.contains(&typed) {
                contains.push(k);
            }
            if out.len() >= limit {
                return out;
            }
        }
        let rest = limit - out.len();
        out.extend(contains.into_iter().take(rest));
        out
    }

    /// Value suggestions for property `key`: after "[[" pages (written "[[<link target>]]"); tags
    /// for tags / tag; none for aliases; else the values the notebook has for the key. Values the
    /// property holds already are left out (the C++'s default `limit` is 12).
    pub fn suggest_property_values(
        &self,
        key: &str,
        prefix: &str,
        limit: usize,
    ) -> Vec<PropertyValueSuggestion> {
        let mut out = Vec::new();
        let Some(host) = self.host.as_ref() else {
            return out;
        };
        if limit == 0 {
            return out;
        }
        // What the property holds already is not offered again.
        let mut held = HashSet::new();
        let folded_key = nfc_lower(key);
        for p in &self.props.page_properties.items {
            if nfc_lower(&p.key) != folded_key {
                continue;
            }
            for item in &p.items {
                held.insert(nfc_lower(item));
            }
            if p.items.is_empty() && !p.empty {
                held.insert(nfc_lower(&p.value));
            }
        }
        let more = limit + held.len();
        let mut add = |m: PropertyValueSuggestion| {
            if out.len() < limit && !held.contains(&nfc_lower(&m.value)) {
                out.push(m);
            }
        };
        let typed = prefix.trim();
        let fixed = brulion_markdown::fixed_property_type(key);
        if let Some(query) = typed.strip_prefix("[[")
            && fixed != Some(PropertyType::Tags)
            && fixed != Some(PropertyType::Aliases)
        {
            let query = query.strip_suffix("]]").unwrap_or(query);
            for page in host.suggest_pages(query, limit) {
                let target = host.link_target(&page.path, &self.path);
                if target.is_empty() {
                    continue;
                }
                add(PropertyValueSuggestion {
                    value: format!("[[{target}]]"),
                    count: 0,
                    kind: "page",
                    title: page.title,
                    path: page.path,
                });
            }
            return out;
        }
        if fixed == Some(PropertyType::Aliases) {
            return out;
        }
        if fixed == Some(PropertyType::Tags) {
            let tag = typed.strip_prefix('#').unwrap_or(typed);
            for t in host.suggest_tags(tag, more) {
                add(PropertyValueSuggestion {
                    value: t.tag,
                    count: t.count,
                    kind: "tag",
                    ..Default::default()
                });
            }
            return out;
        }
        for v in host.property_values(key, typed, more) {
            add(PropertyValueSuggestion {
                value: v.value,
                count: v.count,
                kind: "value",
                ..Default::default()
            });
        }
        out
    }

    /// The type `key` has in the notebook ("" unknown) — the type of an empty value. Cached until
    /// the host's index changes.
    pub fn notebook_property_type(&self, key: &str) -> String {
        let Some(host) = self.host.as_ref() else {
            return String::new();
        };
        let types = self.props.notebook_types.get_or_init(|| {
            host.property_keys()
                .into_iter()
                .map(|k| (nfc_lower(&k.key), k.type_name))
                .collect()
        });
        types
            .get(&nfc_lower(key.trim()))
            .cloned()
            .unwrap_or_default()
    }
}

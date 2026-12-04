//! PageController: the page's properties as typed fields (`pagecontroller_properties.cpp`,
//! docs/UI.md "Page properties"): the `pageProperties` description for the properties panel and
//! the page header, the page's look (icon and cover), the note's options and the title row.

// (Items the streams porting the rest of the controller use: dead until their merge.)
#![allow(dead_code)]

use std::collections::{HashMap, HashSet};

use brulion_markdown::{
    PageCoverKind, PageIconKind, PageProperties, Properties, PropertySource, PropertyType, Value,
};

use super::{ControllerEvent, PageController};
use crate::blocktext::{self, BlockView, PagePropertyMap};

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
    pub notebook_types: Option<HashMap<String, String>>,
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

    /// The language the page says it is written in (`lang` / `language`, lower case, primary
    /// part); "" without one.
    pub fn note_language(&self) -> String {
        for key in ["lang", "language"] {
            if let Some(Value::String(s)) = self.props.look_properties.get(key) {
                let lower = s.trim().to_lowercase();
                let primary = lower.split(['-', '_']).next().unwrap_or("").to_owned();
                if !primary.is_empty() {
                    return primary;
                }
            }
        }
        String::new()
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
                let key = p.key.to_lowercase();
                self.props.look_properties.entry(key).or_insert_with(|| {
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

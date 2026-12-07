//! Links of [`PageController`] (`pagecontroller.cpp`): what a click on a link of the rendered text
//! does, the link menus, the links copied to this page, its headings and blocks, block ids, tasks
//! of other files and locations.
//!
//! # Differences
//!
//! * `QVariantMap` results are typed: [`LinkAction`] (`activateLink`, `openLocation`; the empty
//!   map is [`LinkAction::None`]), [`LinkMenu`], [`LinkCopy`].
//! * The links' ranges (`reminder:`, `macro:`, `encrypted:`) are UTF-16 units of the rendered text
//!   as the renderer writes them; the actions give bytes of the body. A range that falls inside a
//!   character or past the text is no link here ([`LinkAction::None`]; the C++ passes such
//!   numbers on).
//! * `notebook::pageLinkTarget` and `notebook::copiedLink` (pure functions of the notebook module,
//!   not in Rust yet) are ported privately here; the index's answers come from the host
//!   ([`crate::host::EditorHost::link_target`], [`crate::host::EditorHost::link_part`]).
//! * Tasks of other files are set through [`crate::host::EditorHost::set_task_status`] whatever
//!   [`crate::host::EditorHost::queries_available`] says (the C++: only a `QueryHost`; a host that is none
//!   answers false through the trait's default).
//! * `openPdf` is the attachments stream's: [`PageController::open_pdf_from_link`] is its body,
//!   private here until that stream's `open_pdf` replaces it.

use brulion_markdown::{LinkPartTarget, LinkPartTargetKind, ReferenceKind, Value};

use super::PageController;
use super::tokens::byte_at;
use crate::blocktext::{self, BlockView};
use crate::clipboard::{self, ClipboardMode};
use crate::host::{ValueMap, map_str};

/// What a click on a link did that the view acts on (`activateLink`'s map).
#[derive(Debug, Clone, PartialEq, Default)]
pub enum LinkAction {
    /// Done (navigated, toggled, opened) or nothing to do: the C++'s empty map.
    #[default]
    None,
    /// `{action: "reminder", from, to}`: the reminder dialog for the token at `from..to` of the
    /// body (bytes).
    Reminder { from: usize, to: usize },
    /// `{action: "macro", extension, name, arguments}`: a macro's placeholder.
    Macro {
        extension: String,
        name: String,
        arguments: String,
    },
    /// `{action: "encrypted", from, to, fragment, hint}`: an encrypted fragment's chip (bytes of the
    /// body).
    Encrypted {
        from: usize,
        to: usize,
        fragment: String,
        hint: String,
    },
    /// `{action: "notFound", kind: "task" | "ref" | "block" | "heading", name}`.
    NotFound { kind: &'static str, name: String },
    /// `{action: "scrollTo", row}`: a row of this page.
    ScrollTo { row: isize },
    /// `{action: "playMedia", path, start}`: a sound this page embeds plays from `start` (ms).
    PlayMedia { path: String, start: f64 },
}

/// A link menu (`linkMenu`): `{kind, copyText, unresolved, tag?, path?, part?, target?, folder?}`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LinkMenu {
    /// "tag" | "block" | "ext" | "page".
    pub kind: String,
    pub copy_text: String,
    pub unresolved: bool,
    /// A tag: its name.
    pub tag: Option<String>,
    /// A page: the linked page's path ("" when there is none); a path part: the page's or folder's.
    pub path: Option<String>,
    /// A path part of a link.
    pub part: bool,
    /// A path part: "page" | "folder" | "new".
    pub target: Option<String>,
    /// A path part: the folder's vault path ("" unless it names a folder).
    pub folder: Option<String>,
}

/// A link to copy (`linkText`, `copyLink`, `copyText`): `{ok, text, reason}`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LinkCopy {
    pub ok: bool,
    pub text: String,
    /// "" | "noPage" | "noRow" | "sourceMode" | "notHeading" | "readOnly" | "readingMode" |
    /// "noId" | "noClipboard".
    pub reason: &'static str,
}

impl LinkCopy {
    fn failed(reason: &'static str) -> Self {
        LinkCopy {
            ok: false,
            text: String::new(),
            reason,
        }
    }

    fn copied(text: String) -> Self {
        let ok = !text.is_empty();
        LinkCopy {
            ok,
            text,
            reason: if ok { "" } else { "noPage" },
        }
    }
}

/// What a path part of a link opens (`VaultIndex::resolveLinkPart(target, part, from)`).
type ResolvePart<'a> = &'a dyn Fn(&str, usize, &str) -> Option<LinkPartTarget>;

/// What a copied link names (`notebook::CopiedLink`).
#[derive(Debug, Clone, Default)]
struct CopiedLink {
    text: String,
    path: String,
    folder: String,
}

/// A folder's path as a `path:` query value (`queryPathValue`): bare when it is one token, else
/// quoted, by « » when it holds a '"'.
fn query_path_value(path: &str) -> String {
    let bare = !path.starts_with("//")
        && !path.contains("[[")
        && !path.contains("]]")
        && !path.chars().any(|c| {
            brulion_util::unicode::is_space(c) || matches!(c, ',' | '"' | '„' | '“' | '«')
        });
    if bare {
        return path.to_owned();
    }
    if !path.contains('"') {
        return format!("\"{path}\"");
    }
    if !path.contains('»') {
        return format!("«{path}»");
    }
    path.to_owned()
}

/// `notebook::pageLinkTarget`: the page part of every link copied to `path`.
fn page_link_target(
    path: &str,
    config: &brulion_markdown::VaultConfig,
    shortest_target: &dyn Fn(&str) -> String,
    resolve_title: &dyn Fn(&str) -> String,
) -> String {
    if path.is_empty() {
        return String::new();
    }
    let title = brulion_util::paths::page_title(path);
    // A daily note by its file name ([[2026-10-22]] reads as the date), also before it exists.
    if brulion_markdown::journal_date_from_path(path, config).is_some() {
        return title.to_owned();
    }
    let shortest = shortest_target(path);
    if !shortest.is_empty() {
        return shortest;
    }
    let resolved = resolve_title(title);
    if resolved.is_empty() || resolved == path {
        return title.to_owned();
    }
    brulion_util::paths::strip_markdown_extension(path).to_owned()
}

/// `notebook::copiedLink`: what a link menu's "Copy link" copies for `url` written on `from_path`.
fn copied_link(
    url: &str,
    from_path: &str,
    config: &brulion_markdown::VaultConfig,
    resolve_link: &dyn Fn(&str, &str) -> String,
    shortest_target: &dyn Fn(&str) -> String,
    resolve_part: Option<ResolvePart<'_>>,
) -> CopiedLink {
    let Some(colon) = url.find(':').filter(|&c| c > 0) else {
        return CopiedLink::default();
    };
    let scheme = &url[..colon];
    let rest = &url[colon + 1..];
    let page_link = |page: &str, suffix: &str| {
        let target = page_link_target(page, config, shortest_target, &|title| {
            resolve_link(title, "")
        });
        format!("[[{target}{suffix}]]")
    };
    match scheme {
        "part" => {
            let parsed = brulion_markdown::parse_link_part_url(url);
            let part = match (parsed, resolve_part) {
                (Some(p), Some(resolve)) => resolve(&p.target, p.part, from_path),
                _ => None,
            };
            let Some(part) = part else {
                return CopiedLink::default();
            };
            match part.kind {
                LinkPartTargetKind::Page => CopiedLink {
                    text: page_link(&part.path, ""),
                    path: part.path,
                    folder: String::new(),
                },
                LinkPartTargetKind::Folder => CopiedLink {
                    text: query_path_value(&format!("{}/", part.path)),
                    path: part.path.clone(),
                    folder: part.path,
                },
                LinkPartTargetKind::New => CopiedLink {
                    text: format!("[[{}]]", part.prefix),
                    ..CopiedLink::default()
                },
            }
        }
        "tag" => CopiedLink {
            text: brulion_markdown::tag_syntax(&brulion_qt::percent_decoded(rest)),
            ..CopiedLink::default()
        },
        "block" => CopiedLink {
            text: format!("(({rest}))"),
            ..CopiedLink::default()
        },
        "ext" => CopiedLink {
            text: rest.to_owned(),
            ..CopiedLink::default()
        },
        "page" => {
            let (target, suffix) = match rest.find('#') {
                Some(hash) => (
                    &rest[..hash],
                    format!("#{}", brulion_qt::percent_decoded(&rest[hash + 1..])),
                ),
                None => (rest, String::new()),
            };
            let target = brulion_qt::percent_decoded(target);
            let resolved = if target.is_empty() {
                from_path.to_owned()
            } else {
                resolve_link(&target, from_path)
            };
            if resolved.is_empty() {
                let text = if target.is_empty() {
                    String::new()
                } else {
                    format!("[[{target}{suffix}]]")
                };
                return CopiedLink {
                    text,
                    ..CopiedLink::default()
                };
            }
            CopiedLink {
                text: page_link(&resolved, &suffix),
                path: resolved,
                folder: String::new(),
            }
        }
        _ => CopiedLink::default(),
    }
}

/// `linkPartRoute`: the route a path part of a link written on `from_path` navigates to
/// (`{view: "page", target: prefix, linkTarget, linkPart, from}`); empty for a malformed URL.
pub fn link_part_route(url: &str, from_path: &str) -> ValueMap {
    let mut route = ValueMap::new();
    let Some(part) = brulion_markdown::parse_link_part_url(url) else {
        return route;
    };
    route.insert("view".into(), Value::String("page".into()));
    route.insert("target".into(), Value::String(part.prefix));
    route.insert("linkTarget".into(), Value::String(part.target));
    route.insert("linkPart".into(), Value::Int(part.part as i64));
    route.insert("from".into(), Value::String(from_path.to_owned()));
    route
}

fn string_route(pairs: &[(&str, &str)]) -> ValueMap {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), Value::String((*v).to_owned())))
        .collect()
}

/// "FROM-TO" of a link's URL (`^(\d+)-(\d+)$`).
fn number_range(rest: &str) -> Option<(usize, usize)> {
    let (a, b) = rest.split_once('-')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    if !digits(a) || !digits(b) {
        return None;
    }
    // `QString::toInt()`: 0 for a number too large.
    Some((a.parse().unwrap_or(0), b.parse().unwrap_or(0)))
}

impl PageController {
    // --- Block ids ---------------------------------------------------------------------------------

    /// `row`'s block id, written as ` ^id` when it has none (avoiding every id of the notebook:
    /// the host's index completed first); "" when the block cannot carry one.
    pub fn ensure_block_ref(&mut self, row: isize) -> String {
        if !self.valid_row(row) {
            return String::new();
        }
        let existing = self.model.document().at(row as usize).block_id.clone();
        if !existing.is_empty() {
            return existing;
        }
        if self.refuses_edit() {
            return String::new();
        }
        let host = self.host.clone();
        if let Some(h) = &host {
            h.finish_indexing(); // every id of the notebook known (not inside the edit: it signals)
        }
        let mut id = String::new();
        self.begin_command();
        let r = row as usize;
        self.apply_op(|d| {
            let taken =
                |candidate: &str| host.as_ref().is_some_and(|h| h.block_id_taken(candidate));
            let res = d.ensure_block_id(r, Some(&taken));
            id = res.id;
            res.edit
        });
        let focus = self.current_focus();
        self.end_command(focus);
        if self.editing_row() == row {
            self.emit_edit_text_reset();
        }
        self.sync_model();
        id
    }

    /// `((id))` of `row` copied (the id added when missing); the id, "" when nothing was copied.
    pub fn copy_block_ref(&mut self, row: isize) -> String {
        let copied = self.copy_link(row, "blockRef");
        if copied.ok && self.valid_row(row) {
            self.model.document().at(row as usize).block_id.clone()
        } else {
            String::new()
        }
    }

    // --- Headings ----------------------------------------------------------------------------------

    /// `row` shows a heading (a Markdown heading or a list item's `## `).
    pub fn is_heading(&self, row: isize) -> bool {
        if !self.valid_row(row) {
            return false;
        }
        let shape = self.model.shape_at(row as usize);
        shape.view == BlockView::Heading && shape.heading_level > 0
    }

    /// The row of the heading a link's `#fragment` names (`markdown::findHeading`); -1 for none.
    pub fn row_of_heading(&self, fragment: &str) -> isize {
        let (headings, rows) = blocktext::document_headings_with_rows(self.model.document());
        brulion_markdown::find_heading(&headings, fragment).map_or(-1, |i| rows[i] as isize)
    }

    /// The heading whose section holds `row` (the last heading with text at or above it); -1.
    pub fn heading_row_for(&self, row: isize) -> isize {
        if !self.valid_row(row) {
            return -1;
        }
        for i in (0..=row).rev() {
            if self.is_heading(i)
                && !blocktext::plain_text_of(self.model.document().at(i as usize), 80).is_empty()
            {
                return i;
            }
        }
        -1
    }

    /// A block of this page embeds the attachment at `path`.
    pub fn embeds_attachment(&self, path: &str) -> bool {
        let name = brulion_util::paths::basename(path);
        let encoded = brulion_qt::percent_encoded(name);
        for row in 0..self.model.count() {
            // (Only blocks that name the file are rendered for their embeds.)
            let named = {
                let body = &self.model.document().at(row).body;
                body.contains("![") && (body.contains(name) || body.contains(&encoded))
            };
            if named
                && self
                    .model
                    .embeds_at(row)
                    .iter()
                    .any(|e| map_str(e, "path") == path)
            {
                return true;
            }
        }
        false
    }

    // --- Links to this page --------------------------------------------------------------------------

    /// The page part of every link copied to this page (`notebook::pageLinkTarget`); "" without a
    /// path.
    pub fn link_target(&self) -> String {
        if self.path.is_empty() {
            return String::new();
        }
        let host = self.host.clone();
        page_link_target(
            &self.path,
            &self.host_vault_config(),
            &|p| {
                host.as_ref()
                    .map(|h| h.link_target(p, ""))
                    .unwrap_or_default()
            },
            &|t| {
                host.as_ref()
                    .map(|h| h.resolve_link(t, ""))
                    .unwrap_or_default()
            },
        )
    }

    /// The link of `kind` ("page" | "heading" | "blockRef" | "blockLink" | "embed") to `row`: a
    /// block id is added when the block has none (one undo step).
    pub fn link_text(&mut self, row: isize, kind: &str) -> LinkCopy {
        let page = self.link_target();
        if page.is_empty() {
            return LinkCopy::failed("noPage");
        }
        if kind == "page" {
            return LinkCopy::copied(brulion_markdown::format_reference(
                ReferenceKind::PageLink,
                &page,
                "",
                "",
            ));
        }
        if !self.valid_row(row) {
            return LinkCopy::failed("noRow");
        }
        if self.source_mode {
            return LinkCopy::failed("sourceMode");
        }
        let heading = self.is_heading(row);
        let heading_kind = kind == "heading" || (kind == "embed" && heading);
        if kind == "heading" && !heading {
            return LinkCopy::failed("notHeading");
        }
        if !heading_kind && kind != "blockRef" && kind != "blockLink" && kind != "embed" {
            return LinkCopy::failed("noRow");
        }
        if heading_kind {
            // The heading's name, or a heading path when another heading has that name too.
            let (all, rows) = blocktext::document_headings_with_rows(self.model.document());
            let fragment = rows
                .iter()
                .position(|&r| r as isize == row)
                .map(|i| brulion_markdown::unique_heading_fragment(&all, i))
                .unwrap_or_default();
            if !fragment.is_empty() {
                let reference = if kind == "embed" {
                    ReferenceKind::HeadingEmbed
                } else {
                    ReferenceKind::HeadingLink
                };
                return LinkCopy::copied(brulion_markdown::format_reference(
                    reference, &page, &fragment, "",
                ));
            }
        }
        // The block's id, added when it has none.
        let mut id = self.model.document().at(row as usize).block_id.clone();
        if id.is_empty() {
            if !self.allow_new_block_ids() {
                return LinkCopy::failed("readOnly");
            }
            if self.read_only {
                return LinkCopy::failed("readingMode");
            }
            id = self.ensure_block_ref(row);
            if id.is_empty() {
                return LinkCopy::failed("noId");
            }
        }
        let reference = if heading_kind {
            if kind == "embed" {
                ReferenceKind::BlockLinkEmbed
            } else {
                ReferenceKind::BlockLink
            }
        } else if kind == "blockLink" {
            ReferenceKind::BlockLink
        } else if kind == "embed" {
            ReferenceKind::BlockEmbed
        } else {
            ReferenceKind::BlockRef
        };
        LinkCopy::copied(brulion_markdown::format_reference(
            reference, &page, "", &id,
        ))
    }

    /// [`PageController::link_text`] put on the clipboard (not ok with "noClipboard" when the
    /// clipboard did not take it).
    pub fn copy_link(&mut self, row: isize, kind: &str) -> LinkCopy {
        let mut result = self.link_text(row, kind);
        if !result.ok {
            return result;
        }
        let copied = self.copy_text(&result.text);
        if !copied.ok {
            result.ok = false;
            result.reason = copied.reason;
        }
        result
    }

    /// `text` on the clipboard, read back to tell whether it took it.
    pub fn copy_text(&self, text: &str) -> LinkCopy {
        let mut result = LinkCopy {
            ok: !text.is_empty(),
            text: text.to_owned(),
            reason: "",
        };
        if text.is_empty() {
            return result;
        }
        let board = clipboard::clipboard();
        if let Some(b) = &board {
            b.set_text(text, ClipboardMode::Clipboard);
        }
        if board.is_none_or(|b| b.text(ClipboardMode::Clipboard) != text) {
            result.ok = false;
            result.reason = "noClipboard";
        }
        result
    }

    // --- Following links -----------------------------------------------------------------------------

    /// The body range (bytes) of a link's UTF-16 range `from..to` of `row`'s rendered text.
    fn rendered_range(&self, row: isize, from: usize, to: usize) -> Option<(usize, usize)> {
        let offset = self.model.render_offset_at(row as usize);
        let body = &self.model.document().at(row as usize).body;
        let rendered = body.get(offset..)?;
        Some((
            offset + byte_at(rendered, from)?,
            offset + byte_at(rendered, to)?,
        ))
    }

    /// A click on the link `url` of `row`'s rendered text (`new_pane`: the side panel).
    pub fn activate_link(&mut self, row: isize, url: &str, new_pane: bool) -> LinkAction {
        let Some(colon) = url.find(':').filter(|&c| c > 0) else {
            return LinkAction::None;
        };
        let scheme = &url[..colon];
        let rest = &url[colon + 1..];
        match scheme {
            "task" => {
                if self.valid_row(row) {
                    self.toggle_task(row);
                }
                return LinkAction::None;
            }
            "reminder" => {
                if let Some((from, to)) = number_range(rest)
                    && self.valid_row(row)
                    && let Some((from, to)) = self.rendered_range(row, from, to)
                {
                    return LinkAction::Reminder { from, to };
                }
                return LinkAction::None;
            }
            // A click edits the text; their menu changes them (date_chip()).
            "date" | "recur" | "prio" => return LinkAction::None,
            "macro" => {
                // A macro's placeholder: the macro it stands for.
                let Some((from, to)) = number_range(rest).filter(|_| self.valid_row(row)) else {
                    return LinkAction::None;
                };
                let Some((from, to)) = self.rendered_range(row, from, to).filter(|(f, t)| f < t)
                else {
                    return LinkAction::None;
                };
                let body = &self.model.document().at(row as usize).body;
                let found = brulion_markdown::find_macros(&body[from..to]);
                if found.len() != 1 {
                    return LinkAction::None;
                }
                let m = &found[0];
                return LinkAction::Macro {
                    extension: m.extension.clone(),
                    name: m.name.clone(),
                    arguments: m.arguments.clone(),
                };
            }
            "encrypted" => {
                let Some((from, to)) = number_range(rest).filter(|_| self.valid_row(row)) else {
                    return LinkAction::None;
                };
                let Some((from, to)) = self.rendered_range(row, from, to) else {
                    return LinkAction::None;
                };
                let body = &self.model.document().at(row as usize).body;
                let Some(span) = brulion_markdown::encrypted_fragment_at(body, from, to) else {
                    return LinkAction::None;
                };
                return LinkAction::Encrypted {
                    from,
                    to,
                    fragment: body[from..to].to_owned(),
                    hint: span.hint,
                };
            }
            "day" => {
                // A link to a day of the journal: the page its target names.
                let page = self.date_chip_url(row, url);
                return if page.is_empty() {
                    LinkAction::None
                } else {
                    self.activate_link(row, &page, new_pane)
                };
            }
            "ext" => {
                if let Some(h) = &self.host {
                    h.open_url(rest);
                }
                return LinkAction::None;
            }
            _ => {}
        }
        let not_found = |kind: &'static str, name: &str| LinkAction::NotFound {
            kind,
            name: name.to_owned(),
        };
        match scheme {
            "taskdep" => {
                // A ⛔ id: the task it waits for, wherever it is.
                let place = self
                    .host
                    .as_ref()
                    .filter(|h| h.has_task_index())
                    .and_then(|h| h.first_task_with_id(rest));
                match place {
                    Some(p) => self.open_location(&p.path, p.line as isize, new_pane),
                    None => not_found("task", rest),
                }
            }
            "tag" => {
                self.navigate(
                    &string_route(&[("view", "tag"), ("tag", &brulion_qt::percent_decoded(rest))]),
                    new_pane,
                );
                LinkAction::None
            }
            "part" => {
                let route = link_part_route(url, &self.path);
                self.navigate(&route, new_pane);
                LinkAction::None
            }
            "block" => {
                let found = self.row_of_block_id(rest);
                if found >= 0 && !new_pane {
                    return LinkAction::ScrollTo { row: found };
                }
                // A ((reference)) is the notebook's: no page has the id.
                if self.host.is_some() && self.block_nowhere(rest) {
                    return not_found("ref", rest);
                }
                self.navigate(
                    &string_route(&[("view", "page"), ("blockId", rest)]),
                    new_pane,
                );
                LinkAction::None
            }
            "page" => self.activate_page_link(row, rest, new_pane),
            _ => LinkAction::None,
        }
    }

    /// Right after opening the index may not know the block yet: it is completed before the block
    /// is said to be nowhere.
    fn block_nowhere(&self, id: &str) -> bool {
        let Some(h) = &self.host else { return true };
        h.finish_indexing();
        !h.block_id_taken(id)
    }

    fn activate_page_link(&mut self, row: isize, rest: &str, new_pane: bool) -> LinkAction {
        let (target, fragment) = match rest.find('#') {
            Some(hash) => (
                brulion_qt::percent_decoded(&rest[..hash]),
                brulion_qt::percent_decoded(&rest[hash + 1..]),
            ),
            None => (brulion_qt::percent_decoded(rest), String::new()),
        };
        let mut resolved = self.path.clone();
        if !target.is_empty() {
            resolved = self
                .host
                .as_ref()
                .map(|h| h.resolve_link(&target, &self.path))
                .unwrap_or_default();
        }
        let has_host = self.host.is_some();
        // A link to a PDF: its viewer at that page (or another app where PDFs cannot be shown).
        if has_host && !resolved.is_empty() && brulion_util::paths::is_pdf_path(&resolved) {
            self.open_pdf_from_link(
                row,
                &resolved,
                brulion_markdown::pdf_fragment_page(&fragment),
                new_pane,
            );
            return LinkAction::None;
        }
        // A sound or a video: the player view at the moment the fragment names — a sound this page
        // embeds plays in its embed instead.
        if has_host && !resolved.is_empty() && brulion_util::paths::is_media_path(&resolved) {
            let at = brulion_media::parse_time_fragment(&fragment);
            if let Some(start) = at.start_ms
                && !new_pane
                && brulion_util::paths::is_audio_path(&resolved)
                && self.embeds_attachment(&resolved)
            {
                return LinkAction::PlayMedia {
                    path: resolved,
                    start: start as f64,
                };
            }
            let mut media = string_route(&[("view", "page"), ("path", &resolved)]);
            if let Some(start) = at.start_ms {
                media.insert("mediaStart".into(), Value::Int(start));
            }
            if let Some(end) = at.end_ms {
                media.insert("mediaEnd".into(), Value::Int(end));
            }
            self.navigate(&media, new_pane);
            return LinkAction::None;
        }
        let mut route = string_route(&[("view", "page"), ("path", &resolved)]);
        if !target.is_empty() {
            route.insert("target".into(), Value::String(target.clone()));
        }
        // A block or heading of this page scrolls here every time (the route would not change).
        let here = !new_pane && !self.path.is_empty() && resolved == self.path;
        if let Some(id) = fragment.strip_prefix('^') {
            route.insert("blockId".into(), Value::String(id.to_owned()));
            if here {
                let found = self.row_of_block_id(id);
                if found >= 0 {
                    return LinkAction::ScrollTo { row: found };
                }
                // Moved to another page: the shell opens it there.
                if self.block_nowhere(id) {
                    return LinkAction::NotFound {
                        kind: "block",
                        name: id.to_owned(),
                    };
                }
            }
        } else if !fragment.is_empty() {
            route.insert("heading".into(), Value::String(fragment.clone()));
            if here {
                let found = self.row_of_heading(&fragment);
                return if found >= 0 {
                    LinkAction::ScrollTo { row: found }
                } else {
                    LinkAction::NotFound {
                        kind: "heading",
                        name: fragment,
                    }
                };
            }
        }
        self.navigate(&route, new_pane);
        LinkAction::None
    }

    /// `openPdf`'s body (the attachments stream's): the PDF viewer at `page`, or another app.
    fn open_pdf_from_link(&mut self, row: isize, path: &str, page: u32, new_pane: bool) {
        let Some(host) = self.host.clone() else {
            return;
        };
        if path.is_empty() {
            return;
        }
        if !host.pdf_viewable() {
            host.open_in_other_app(path);
            return;
        }
        self.flush();
        let mut route = string_route(&[("view", "page"), ("path", path)]);
        if page > 1 {
            route.insert("pdfPage".into(), Value::Int(i64::from(page)));
        }
        if !self.path.is_empty() {
            route.insert("from".into(), Value::String(self.path.clone()));
            if self.valid_row(row) {
                route.insert(
                    "fromLine".into(),
                    Value::Int(self.model.document().at(row as usize).line as i64),
                );
            }
        }
        host.navigate(&route, new_pane);
    }

    /// The menu of a link of rendered text written on `from_path` ("": this page): `tag:`,
    /// `block:`, `ext:`, `page:` and `part:` links; `None` for others.
    pub fn link_menu(&self, url: &str, from_path: &str) -> Option<LinkMenu> {
        let colon = url.find(':').filter(|&c| c > 0)?;
        let scheme = &url[..colon];
        if !matches!(scheme, "tag" | "block" | "ext" | "page" | "part") {
            return None;
        }
        let config = self.host_vault_config();
        let from = if from_path.is_empty() {
            self.path.as_str()
        } else {
            from_path
        };
        let host = self.host.clone();
        let resolve = |target: &str, link_from: &str| {
            host.as_ref()
                .map(|h| h.resolve_link(target, link_from))
                .unwrap_or_default()
        };
        let shortest = |p: &str| {
            host.as_ref()
                .map(|h| h.link_target(p, ""))
                .unwrap_or_default()
        };
        if scheme == "part" {
            let parsed = brulion_markdown::parse_link_part_url(url)?;
            let part = host
                .as_ref()?
                .link_part(&parsed.target, parsed.part, from)?;
            let known = part.clone();
            let copied = copied_link(
                url,
                from,
                &config,
                &resolve,
                &shortest,
                Some(&move |_: &str, _: usize, _: &str| Some(known.clone())),
            );
            let target = match part.kind {
                LinkPartTargetKind::Page => "page",
                LinkPartTargetKind::Folder => "folder",
                LinkPartTargetKind::New => "new",
            };
            return Some(LinkMenu {
                kind: "page".into(),
                part: true,
                target: Some(target.into()),
                unresolved: target == "new",
                copy_text: copied.text,
                path: Some(part.path),
                folder: Some(copied.folder),
                tag: None,
            });
        }
        let copied = copied_link(url, from, &config, &resolve, &shortest, None);
        let mut out = LinkMenu {
            kind: scheme.into(),
            copy_text: copied.text,
            ..LinkMenu::default()
        };
        if scheme == "tag" {
            out.tag = Some(brulion_qt::percent_decoded(&url[colon + 1..]));
        }
        if scheme == "page" {
            out.unresolved = copied.path.is_empty();
            out.path = Some(copied.path);
        }
        Some(out)
    }

    /// The link under the caret at `position` (bytes of `row`'s edit text); "" for none (also in
    /// blocks whose rendered text has no links).
    pub fn link_at_cursor(&self, row: isize, position: isize) -> String {
        if !self.valid_row(row) {
            return String::new();
        }
        let shape = self.model.shape_at(row as usize);
        match shape.view {
            BlockView::Code
            | BlockView::Calc
            | BlockView::Query
            | BlockView::Math
            | BlockView::Mermaid
            | BlockView::Chart
            | BlockView::View
            | BlockView::Table
            | BlockView::Frontmatter
            | BlockView::Html
            | BlockView::Rule => return String::new(),
            _ => {}
        }
        let at = blocktext::snap_to_character(&shape.edit_text, position.max(0) as usize);
        let body = &self.model.document().at(row as usize).body;
        self.model
            .link_url_at(row as usize, body, shape.edit_offset + at)
    }

    /// The link at `position` (bytes) of `text` (a table cell's) read with `row`'s context.
    pub fn link_in_text(&self, row: isize, text: &str, position: isize) -> String {
        if !self.valid_row(row)
            || position < 0
            || position as usize > text.len()
            || !text.is_char_boundary(position as usize)
        {
            return String::new();
        }
        self.model
            .link_url_at(row as usize, text, position as usize)
    }

    /// A route for the host (`{view: …}`), nothing for an empty one.
    pub fn navigate(&self, route: &ValueMap, new_pane: bool) {
        let Some(h) = &self.host else { return };
        if route.is_empty() {
            return;
        }
        // Another note opened from this one: it says where the user came from (its `from`, the page
        // header's "From …": UX benchmark round 3, `link-backlinks`). (Notes only: a PDF's `from`
        // puts its drawings, `open_attachment`.)
        let target = map_str(route, "path");
        let is_note = target
            .as_bytes()
            .last_chunk::<3>()
            .is_some_and(|tail| tail.eq_ignore_ascii_case(b".md"));
        if map_str(route, "view") == "page"
            && !self.path.is_empty()
            && target != self.path
            && is_note
            && !route.contains_key("from")
        {
            let mut from = route.clone();
            from.insert("from".into(), Value::String(self.path.clone()));
            h.navigate(&from, new_pane);
            return;
        }
        h.navigate(route, new_pane);
    }

    // --- Tasks elsewhere, locations ------------------------------------------------------------------

    /// The status ("" removes the marker) of the task at `line` of `path`: this page's an editing
    /// command, another file's through the host.
    pub fn set_task_status_at(&mut self, path: &str, line: isize, status: &str) -> bool {
        if self.refuses_edit()
            || path.is_empty()
            || line < 0
            || (!status.is_empty() && blocktext::task_status_from_name(status).is_none())
        {
            return false;
        }
        if path == self.path {
            let row = self.row_of_line(line as usize);
            if !self.valid_row(row)
                || self.model.document().at(row as usize).kind
                    != brulion_markdown::BlockKind::ListItem
            {
                return false;
            }
            let task = self.model.shape_at(row as usize).task;
            if task.is_none() || blocktext::task_status_name(task) == status {
                return false;
            }
            self.set_task_status(row, status);
            return true;
        }
        self.host
            .as_ref()
            .is_some_and(|h| h.set_task_status(path, line as usize, status))
    }

    /// A checkbox click on a task elsewhere whose status is `current_status`.
    pub fn toggle_task_at(&mut self, path: &str, line: isize, current_status: &str) -> bool {
        if self.refuses_edit() {
            return false;
        }
        let next = Self::toggled_status(current_status);
        !next.is_empty() && self.set_task_status_at(path, line, next)
    }

    /// A place to open: a row of this page scrolls ([`LinkAction::ScrollTo`]), others navigate.
    pub fn open_location(&mut self, path: &str, line: isize, new_pane: bool) -> LinkAction {
        if path.is_empty() {
            return LinkAction::None;
        }
        if path == self.path && !new_pane {
            let row = if line >= 0 {
                self.row_of_line(line as usize)
            } else {
                -1
            };
            if row >= 0 {
                return LinkAction::ScrollTo { row };
            }
        }
        let mut route = string_route(&[("view", "page"), ("path", path)]);
        if line >= 0 {
            route.insert("line".into(), Value::Int(line as i64));
        }
        self.navigate(&route, new_pane);
        LinkAction::None
    }
}

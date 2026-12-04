//! The `transclusions` role (`blocklistmodel_transclusions.cpp`): pages, sections and blocks
//! embedded in a block (`![[Page]]`, `![[Page#Heading]]`, `![[Page#^id]]`, `![[#Heading]]`,
//! `!((id))`), rendered read-only as the editor renders blocks; and a link's hover preview
//! ([`BlockListModel::link_preview`]) and Markdown of no file rendered as an embed of it would be
//! ([`BlockListModel::text_preview`]). Sources are read through the host (this page: the live
//! document, so the embed follows unsaved edits); nested embeds are followed up to
//! [`BlockListModel::MAX_TRANSCLUSION_DEPTH`] levels, an embed of something already being shown
//! (a cycle) becomes a note instead, and at most [`BlockListModel::MAX_TRANSCLUSION_BLOCKS`]
//! blocks are rendered per transclusion.
//!
//! # The maps
//!
//! A transclusion: `{kind: "page" | "heading" | "block", target, title, href, path, found,
//! message: "" | "missingPage" | "missingSection" | "missingBlock" | "empty", more, blocks}`;
//! each of `blocks` is `{kind: "block", html, depth, view, headingLevel, task, path, line, raw}`
//! or a nested embed's header `{kind: "embed", title, href, depth, found, message (also "cycle",
//! "depth"), path}`.
//!
//! What the embeds read of other notes is recorded as the C++ records it: the rendering's reads
//! (`transclusion_reads`), the notes read or looked for (`transclusion_sources`) and the blocks of
//! other notes found by their id (`transclusion_blocks`) — what [`BlockListModel::follow_index`]
//! and [`BlockListModel::follow_macros`] build again.
//!
//! # Differences
//!
//! * The query of a block found through the host is cut at 80 UTF-16 units as the C++ cuts it,
//!   but never inside a character.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use brulion_markdown::{BlockDocument, BlockKind, InlineRenderer, Value};

use super::BlockListModel;
use crate::blocktext::{self, BlockView, Transclusion, TransclusionKind, shape_of};
use crate::host::ValueMap;

fn encoded(s: &str) -> String {
    brulion_qt::percent_encoded(s)
}

fn without_md(path: &str) -> &str {
    if path.len() >= 3
        && path.is_char_boundary(path.len() - 3)
        && path[path.len() - 3..].eq_ignore_ascii_case(".md")
    {
        &path[..path.len() - 3]
    } else {
        path
    }
}

/// `QString::trimmed()` (`QChar::isSpace`: the same characters as Rust's white space).
fn qt_trimmed(s: &str) -> &str {
    s.trim_matches(char::is_whitespace)
}

/// At most `units` UTF-16 units of `s` (`QString::truncate`), never inside a character.
fn truncated_utf16(s: &str, units: usize) -> &str {
    let mut n = 0;
    for (i, c) in s.char_indices() {
        n += c.len_utf16();
        if n > units {
            return &s[..i];
        }
    }
    s
}

/// Views of text (text, headings, quotes, callouts): their embeds of pages, sections and blocks
/// are transclusions, and a transclusion shows them as rich text.
pub(crate) fn is_text_view(view: BlockView) -> bool {
    matches!(
        view,
        BlockView::Text | BlockView::Heading | BlockView::Quote | BlockView::Callout
    )
}

/// Rows `first..end` of a document shown by a transclusion; depths relative to `base_depth`.
#[derive(Debug, Clone, Copy, Default)]
struct Range {
    first: usize,
    end: usize,
    base_depth: usize,
}

fn subtree_end(doc: &BlockDocument, i: usize) -> usize {
    doc.subtree_range(i).map_or(i + 1, |r| r.first + r.count)
}

/// The section under the heading `heading` names (`find_heading`: also an Obsidian heading path
/// "Budget#October"): the blocks after it up to the next heading of the same or a higher level
/// outside lists; for a Logseq "- # Heading" item its children.
fn section_range(doc: &BlockDocument, heading: &str) -> Option<Range> {
    let (headings, rows) = blocktext::document_headings_with_rows(doc);
    let found = brulion_markdown::find_heading(&headings, heading)?;
    let i = rows[found];
    let e = doc.at(i);
    if e.kind == BlockKind::ListItem {
        return Some(Range {
            first: i + 1,
            end: subtree_end(doc, i),
            base_depth: e.depth + 1,
        });
    }
    let level = shape_of(e).heading_level;
    let mut last = i;
    for k in i + 1..doc.count() {
        let next = doc.at(k);
        if next.depth == 0 {
            let ns = shape_of(next);
            if ns.view == BlockView::Heading && ns.heading_level > 0 && ns.heading_level <= level {
                break;
            }
        }
        last = k;
    }
    Some(Range {
        first: i + 1,
        end: last + 1,
        base_depth: 0,
    })
}

/// The block with id `id` and its children.
fn block_range(doc: &BlockDocument, id: &str) -> Option<Range> {
    (0..doc.count())
        .find(|&i| doc.at(i).block_id == id)
        .map(|i| Range {
            first: i,
            end: subtree_end(doc, i),
            base_depth: doc.at(i).depth,
        })
}

/// The whole page without its properties and without a first "# Title" repeating the title (the
/// embed's header names the page).
fn page_range(doc: &BlockDocument, path: &str) -> Range {
    let mut first = 0;
    while first < doc.count() && doc.at(first).kind == BlockKind::Frontmatter {
        first += 1;
    }
    if first < doc.count() {
        let e = doc.at(first);
        let s = shape_of(e);
        if s.view == BlockView::Heading
            && s.heading_level == 1
            && e.kind == BlockKind::Heading
            && brulion_text::fold_key(&blocktext::plain_text_of(e, 400))
                == brulion_text::fold_key(brulion_util::paths::page_title(path))
        {
            first += 1;
        }
    }
    Range {
        first,
        end: doc.count(),
        base_depth: 0,
    }
}

/// A document read by the builder: this page's own, or another's.
#[derive(Clone)]
enum Doc {
    Own,
    Read(Rc<BlockDocument>),
}

#[derive(Clone)]
struct Source {
    path: String,
    content: Rc<str>,
    doc: Doc,
}

#[derive(Default)]
struct Resolved {
    found: bool,
    message: String,
    src: Option<Source>,
    range: Range,
    title: String,
    href: String,
    path: String,
    key: String,
    /// `!((id))` whose page is unknown: the block's text.
    fallback_text: String,
}

/// Where a block is: the page holding it ("" unknown) and its text from the vault ("" for a block
/// of this page).
struct BlockPlace {
    path: String,
    text: String,
}

fn kind_name(t: &Transclusion) -> &'static str {
    match t.kind {
        TransclusionKind::Page => "page",
        TransclusionKind::Heading => "heading",
        TransclusionKind::Block => "block",
    }
}

fn sv(v: &str) -> Value {
    Value::String(v.to_owned())
}

fn int(v: i64) -> Value {
    Value::Int(v)
}

#[allow(clippy::too_many_arguments)]
fn block_entry(
    html: String,
    depth: usize,
    view: &str,
    heading_level: usize,
    task: &str,
    path: &str,
    line: i64,
    raw: &str,
) -> Value {
    let mut m = ValueMap::new();
    m.insert("kind".into(), sv("block"));
    m.insert("html".into(), Value::String(html));
    m.insert("depth".into(), int(depth as i64));
    m.insert("view".into(), sv(view));
    m.insert("headingLevel".into(), int(heading_level as i64));
    m.insert("task".into(), sv(task));
    m.insert("path".into(), sv(path));
    m.insert("line".into(), int(line));
    m.insert("raw".into(), sv(raw));
    Value::Map(m)
}

/// Builds the transclusions of one block of `model`'s page.
struct Builder<'a> {
    model: &'a BlockListModel,
    own_path: String,
    local: bool,
    docs: HashMap<String, (Rc<str>, Rc<BlockDocument>)>,
    /// The notes read or looked for (not this page): what an index change touching them shows
    /// anew.
    sources: HashSet<String>,
    /// The blocks of other notes found by their id through the host (id → text).
    blocks: HashMap<String, String>,
}

impl<'a> Builder<'a> {
    fn new(model: &'a BlockListModel) -> Self {
        Builder {
            model,
            own_path: model.path().to_owned(),
            local: false,
            docs: HashMap::new(),
            sources: HashSet::new(),
            blocks: HashMap::new(),
        }
    }

    fn doc_of<'s>(&'s self, src: &'s Source) -> &'s BlockDocument {
        match &src.doc {
            Doc::Own => self.model.document(),
            Doc::Read(d) => d,
        }
    }

    /// `from_path`: the note it is written in ("" = the model's page).
    fn build(&mut self, t: &Transclusion, from_path: &str) -> ValueMap {
        let from = if from_path.is_empty() {
            self.own_path.clone()
        } else {
            from_path.to_owned()
        };
        let r = self.resolve(t, &from);
        let mut out = ValueMap::new();
        out.insert("kind".into(), sv(kind_name(t)));
        out.insert(
            "target".into(),
            sv(if t.block_ref { &t.block_id } else { &t.target }),
        );
        out.insert("title".into(), sv(&r.title));
        out.insert("href".into(), sv(&r.href));
        out.insert("path".into(), sv(if r.found { &r.path } else { "" }));
        out.insert("found".into(), Value::Bool(r.found));
        out.insert("message".into(), sv(&r.message));
        out.insert("more".into(), int(0));
        let mut blocks = Vec::new();
        if r.found {
            let mut budget = BlockListModel::MAX_TRANSCLUSION_BLOCKS as i64;
            let mut more = 0;
            let mut visited = HashSet::from([r.key.clone()]);
            if !r.fallback_text.is_empty() {
                blocks.push(block_entry(
                    InlineRenderer::escape(&r.fallback_text),
                    0,
                    "text",
                    0,
                    "",
                    "",
                    -1,
                    "",
                ));
            } else {
                self.add_blocks(&r, 0, 1, &mut visited, &mut blocks, &mut budget, &mut more);
            }
            if blocks.is_empty() {
                out.insert("message".into(), sv("empty"));
            }
            out.insert("more".into(), int(more));
        }
        out.insert("blocks".into(), Value::List(blocks));
        out
    }

    /// Markdown that is no file's rendered as an embed of it would be, its links resolving from
    /// `from_path`: `{found: true, message ("empty" for no blocks), more, blocks}`.
    fn build_text(&mut self, text: &str, from_path: &str) -> ValueMap {
        let doc = Rc::new(BlockDocument::new(text));
        let r = Resolved {
            found: true,
            src: Some(Source {
                path: from_path.to_owned(),
                content: Rc::from(text),
                doc: Doc::Read(doc.clone()),
            }),
            range: Range {
                first: 0,
                end: doc.count(),
                base_depth: 0,
            },
            key: format!("{from_path}\n#text"),
            ..Resolved::default()
        };
        let mut blocks = Vec::new();
        let mut budget = BlockListModel::MAX_TRANSCLUSION_BLOCKS as i64;
        let mut more = 0;
        let mut visited = HashSet::from([r.key.clone()]);
        self.add_blocks(&r, 0, 1, &mut visited, &mut blocks, &mut budget, &mut more);
        let mut out = ValueMap::new();
        out.insert("found".into(), Value::Bool(true));
        out.insert(
            "message".into(),
            sv(if blocks.is_empty() { "empty" } else { "" }),
        );
        out.insert("more".into(), int(more));
        out.insert("blocks".into(), Value::List(blocks));
        out
    }

    /// The document of `path` (this page: the live document), `None` when it cannot be read.
    fn load(&mut self, path: &str) -> Option<Source> {
        if path.is_empty() {
            return None;
        }
        if path == self.own_path {
            self.local = true;
            return Some(Source {
                path: path.to_owned(),
                content: Rc::from(self.model.text()),
                doc: Doc::Own,
            });
        }
        if let Some((content, doc)) = self.docs.get(path) {
            return Some(Source {
                path: path.to_owned(),
                content: content.clone(),
                doc: Doc::Read(doc.clone()),
            });
        }
        self.sources.insert(path.to_owned());
        // Only notes are read (never another file a link resolved to: a scene, a canvas).
        let host = self.model.host()?;
        if !brulion_util::paths::is_markdown(path) {
            return None;
        }
        let content: Rc<str> = Rc::from(host.read(path)?);
        let doc = Rc::new(BlockDocument::new(&content));
        self.docs
            .insert(path.to_owned(), (content.clone(), doc.clone()));
        Some(Source {
            path: path.to_owned(),
            content,
            doc: Doc::Read(doc),
        })
    }

    /// Where block `id` is (this page first, then the vault through the host).
    fn place_of_block(&mut self, id: &str) -> BlockPlace {
        let own = self.model.document();
        if (0..own.count()).any(|i| own.at(i).block_id == id) {
            return BlockPlace {
                path: self.own_path.clone(),
                text: String::new(),
            };
        }
        let Some(host) = self.model.host() else {
            return BlockPlace {
                path: String::new(),
                text: String::new(),
            };
        };
        let text = host.block_text(id);
        self.blocks.insert(id.to_owned(), text.clone());
        if text.is_empty() {
            return BlockPlace {
                path: String::new(),
                text,
            };
        }
        // EditorHost has no "where is this block": its block suggestions carry the ids.
        let first_line = brulion_qt::simplified(text.split('\n').next().unwrap_or(""));
        let query = truncated_utf16(&first_line, 80);
        for m in host.suggest_blocks(query, 50) {
            if m.block_id == id {
                return BlockPlace { path: m.path, text };
            }
        }
        BlockPlace {
            path: String::new(),
            text,
        }
    }

    fn resolve(&mut self, t: &Transclusion, from_path: &str) -> Resolved {
        let mut r = Resolved::default();
        if t.block_ref {
            r.href = format!("block:{}", t.block_id);
            r.title = format!("(({}))", t.block_id);
            let place = self.place_of_block(&t.block_id);
            let src = self.load(&place.path);
            let range = src
                .as_ref()
                .and_then(|s| block_range(self.doc_of(s), &t.block_id));
            if !place.path.is_empty() {
                r.title = brulion_util::paths::page_title(&place.path).to_owned();
            }
            let Some(range) = range else {
                // Its page unknown, or the block gone from it: its text as the vault has it.
                r.found = !place.text.is_empty();
                if r.found {
                    r.fallback_text = brulion_qt::simplified(&place.text);
                    r.key = format!("^{}", t.block_id);
                } else {
                    r.message = "missingBlock".into();
                }
                return r;
            };
            r.found = true;
            r.src = src;
            r.range = range;
            r.key = format!("{}\n^{}", place.path, t.block_id);
            r.path = place.path;
            return r;
        }

        // ![[Page]], ![[Page#Heading]], ![[Page#^id]]; an empty target is the page it is in.
        let path = if t.target.is_empty() {
            from_path.to_owned()
        } else {
            self.model
                .host()
                .map(|h| h.resolve_link(&t.target, from_path))
                .unwrap_or_default()
        };
        let link_target = if t.target.is_empty() && from_path != self.own_path {
            without_md(from_path)
        } else {
            t.target.as_str()
        };
        let fragment = match t.kind {
            TransclusionKind::Heading => format!("#{}", encoded(&t.heading)),
            TransclusionKind::Block => format!("#^{}", encoded(&t.block_id)),
            TransclusionKind::Page => String::new(),
        };
        r.href = format!("page:{}{fragment}", encoded(link_target));
        // A daily note by its date ("Tue, Oct 13"), like links to it.
        let day_title = brulion_markdown::journal_link_title(
            &self.model.vault_config(),
            self.model.locale(),
            self.model.today(),
        );
        let shown_name = if path.is_empty() {
            t.target.clone()
        } else {
            brulion_util::paths::page_title(&path).to_owned()
        };
        let page_name = if !t.display.is_empty() {
            t.display.clone()
        } else {
            day_title(if path.is_empty() {
                &t.target
            } else {
                without_md(&path)
            })
            .unwrap_or(shown_name)
        };
        r.title = if t.kind == TransclusionKind::Heading {
            format!("{page_name} › {}", t.heading)
        } else {
            page_name
        };
        let Some(src) = self.load(&path) else {
            r.message = "missingPage".into();
            return r;
        };
        let doc = self.doc_of(&src);
        let range = match t.kind {
            TransclusionKind::Page => Some(page_range(doc, &path)),
            TransclusionKind::Heading => section_range(doc, &t.heading),
            TransclusionKind::Block => block_range(doc, &t.block_id),
        };
        let Some(range) = range else {
            r.message = if t.kind == TransclusionKind::Heading {
                "missingSection"
            } else {
                "missingBlock"
            }
            .into();
            return r;
        };
        r.found = true;
        r.src = Some(src);
        r.range = range;
        // A section by the row after its heading (heading paths and spellings that name it alike).
        r.key = format!(
            "{path}\n{}\n{}",
            kind_name(t),
            if t.kind == TransclusionKind::Heading {
                range.first.to_string()
            } else {
                t.block_id.clone()
            }
        );
        r.path = path;
        r
    }

    #[allow(clippy::too_many_arguments)]
    fn add_blocks(
        &mut self,
        r: &Resolved,
        depth_offset: usize,
        level: usize,
        visited: &mut HashSet<String>,
        out: &mut Vec<Value>,
        budget: &mut i64,
        more: &mut i64,
    ) {
        let Some(src) = r.src.clone() else { return };
        let count = self.doc_of(&src).count();
        let mut i = r.range.first;
        while i < r.range.end && i < count {
            if *budget <= 0 {
                *more += (r.range.end - i) as i64;
                return;
            }
            let (s, html, view, nested, only_nested, depth, line, raw) = {
                let doc = self.doc_of(&src);
                let e = doc.at(i);
                let s = shape_of(e);
                if s.view == BlockView::Frontmatter {
                    i += 1;
                    continue;
                }
                let depth = e.depth.saturating_sub(r.range.base_depth) + depth_offset;
                let text_like = is_text_view(s.view);
                let nested = if text_like {
                    blocktext::transclusions_of(&e.body)
                } else {
                    Vec::new()
                };
                let only_nested = !nested.is_empty() && blocktext::only_embeds(&e.body, true);
                let mut html = String::new(); // none for a rule
                let mut view = blocktext::view_name(s.view);
                if text_like || s.view == BlockView::Html || s.view == BlockView::Math {
                    let renderer = InlineRenderer::new(self.model.render_context_for(
                        &src.path,
                        &src.content,
                        e.line,
                    ));
                    html = BlockListModel::render_body_html(e, &s, &renderer).0;
                } else if s.view != BlockView::Rule {
                    // Code, calculations, queries and tables: their source as preformatted text —
                    // the text their delegate shows (`editText`): the code without its fence lines
                    // and without a block id or properties after them.
                    html = format!("<pre>{}</pre>", brulion_qt::to_html_escaped(&s.edit_text));
                    view = "code";
                }
                let raw = if text_like {
                    doc.block_source(i).to_owned()
                } else {
                    String::new()
                };
                (s, html, view, nested, only_nested, depth, e.line, raw)
            };
            if !only_nested && (!html.is_empty() || s.view == BlockView::Rule) {
                out.push(block_entry(
                    html,
                    depth,
                    view,
                    s.heading_level,
                    blocktext::task_status_name(s.task),
                    &src.path,
                    line as i64,
                    &raw,
                ));
                *budget -= 1;
            }
            for t in &nested {
                let inner = self.resolve(t, &src.path);
                let header_depth = if only_nested { depth } else { depth + 1 };
                let mut header = ValueMap::new();
                header.insert("kind".into(), sv("embed"));
                header.insert("title".into(), sv(&inner.title));
                header.insert("href".into(), sv(&inner.href));
                header.insert("depth".into(), int(header_depth as i64));
                header.insert("found".into(), Value::Bool(inner.found));
                header.insert("message".into(), sv(&inner.message));
                header.insert("path".into(), sv(&inner.path));
                // Something already being shown (a cycle), or nested too deep: a note instead.
                let cycle = inner.found && visited.contains(&inner.key);
                let too_deep =
                    inner.found && !cycle && level >= BlockListModel::MAX_TRANSCLUSION_DEPTH;
                if cycle || too_deep {
                    header.insert("message".into(), sv(if cycle { "cycle" } else { "depth" }));
                }
                out.push(Value::Map(header));
                *budget -= 1;
                if !inner.found || cycle || too_deep {
                    continue;
                }
                if !inner.fallback_text.is_empty() {
                    out.push(block_entry(
                        InlineRenderer::escape(&inner.fallback_text),
                        header_depth + 1,
                        "text",
                        0,
                        "",
                        "",
                        -1,
                        "",
                    ));
                    *budget -= 1;
                    continue;
                }
                visited.insert(inner.key.clone());
                self.add_blocks(
                    &inner,
                    header_depth + 1,
                    level + 1,
                    visited,
                    out,
                    budget,
                    more,
                );
                visited.remove(&inner.key);
            }
            i += 1;
        }
    }
}

/// The embed a link of rendered text shows in its preview: `page:Target[#Heading | #^id]` as
/// `![[Target…]]` (an empty target: the note the link is in), `block:id` as `!((id))`.
fn transclusion_of_link(url: &str) -> Option<Transclusion> {
    let mut t = Transclusion::default();
    if let Some(rest) = url.strip_prefix("block:") {
        t.kind = TransclusionKind::Block;
        t.block_ref = true;
        t.block_id = qt_trimmed(&brulion_qurl::from_percent_encoding(rest)).to_owned();
        if t.block_id.is_empty() {
            return None;
        }
        return Some(t);
    }
    let rest = url.strip_prefix("page:")?;
    let hash = rest.find('#');
    t.target = brulion_qurl::from_percent_encoding(hash.map_or(rest, |h| &rest[..h]));
    let fragment = hash
        .map(|h| brulion_qurl::from_percent_encoding(&rest[h + 1..]))
        .unwrap_or_default();
    if fragment.len() > 1 && fragment.starts_with('^') {
        t.kind = TransclusionKind::Block;
        t.block_id = fragment[1..].to_owned();
    } else if !fragment.is_empty() && fragment != "^" {
        t.kind = TransclusionKind::Heading;
        t.heading = fragment;
    } else if t.target.is_empty() {
        return None;
    }
    Some(t)
}

impl BlockListModel {
    /// Nested embeds followed at most this deep.
    pub const MAX_TRANSCLUSION_DEPTH: usize = 3;
    /// At most this many blocks rendered per transclusion (the rest counted in `more`).
    pub const MAX_TRANSCLUSION_BLOCKS: usize = 60;

    /// What the hover preview of the link `url` (`page:…`, `block:…` of rendered text) shows: the
    /// map of a transclusion (see the module docs), its links resolving from `from_path` (""
    /// = this page); empty when the link has nothing to preview (another scheme, an attachment,
    /// a drawing).
    pub fn link_preview(&self, url: &str, from_path: &str) -> ValueMap {
        let Some(t) = transclusion_of_link(url) else {
            return ValueMap::new();
        };
        let from = if from_path.is_empty() {
            self.path.as_str()
        } else {
            from_path
        };
        if !t.block_ref && !t.target.is_empty() {
            // A link to an attachment (a picture, a PDF; found or not) or to a drawing has no text
            // to show.
            if brulion_util::paths::is_attachment_extension(&brulion_util::paths::extension(
                &t.target,
            )) {
                return ValueMap::new();
            }
            let path = self
                .host
                .as_ref()
                .map(|h| h.resolve_link(&t.target, from))
                .unwrap_or_default();
            if !path.is_empty()
                && (!brulion_util::paths::is_markdown(&path)
                    || self.host.as_ref().is_some_and(|h| h.is_drawing(&path)))
            {
                return ValueMap::new();
            }
        }
        Builder::new(self).build(&t, from)
    }

    /// Markdown of no file (a canvas's text card) rendered as an embed of it would be, its links
    /// resolving from `from_path` ("" = this page): `{found: true, message, more, blocks}`.
    pub fn text_preview(&self, markdown: &str, from_path: &str) -> ValueMap {
        let from = if from_path.is_empty() {
            self.path.clone()
        } else {
            from_path.to_owned()
        };
        Builder::new(self).build_text(markdown, &from)
    }

    pub(super) fn ensure_transclusions(&self, row: usize) -> Vec<ValueMap> {
        let Some(i) = self.doc_index_of_row(row) else {
            return Vec::new();
        };
        let uid = self.rows[row];
        if let Some(t) = self
            .state
            .borrow()
            .get(&uid)
            .and_then(|st| st.transclusions.clone())
        {
            return t;
        }
        let mut out = Vec::new();
        let mut local = false;
        let mut reads = super::RenderReads::new();
        let mut sources = HashSet::new();
        let mut blocks = HashMap::new();
        if is_text_view(self.cached_shape(row).view) {
            let list = blocktext::transclusions_of(&self.doc.at(i).body);
            if !list.is_empty() {
                // What the embeds read of other notes: follow_index() builds them again when
                // one changes.
                self.recording.borrow_mut().push(super::RenderReads::new());
                let mut builder = Builder::new(self);
                for t in &list {
                    // (A page that is an Obsidian Excalidraw plugin drawing is an embed of its
                    // drawing — a transclusion again once it is none.)
                    let drawing = self.drawing_page_of(t);
                    if drawing.is_empty() {
                        out.push(builder.build(t, ""));
                    } else {
                        builder.sources.insert(drawing);
                    }
                }
                local = builder.local;
                sources = builder.sources;
                blocks = builder.blocks;
                reads = self.recording.borrow_mut().pop().unwrap_or_default();
            }
        }
        self.with_state(uid, |st| {
            st.transclusions = Some(out.clone());
            st.transclusions_local = local;
            st.transclusion_reads = reads;
            st.transclusion_sources = sources;
            st.transclusion_blocks = blocks;
        });
        if local {
            self.dependents.borrow_mut().insert(uid); // follows every change of the page (refresh_typing())
        }
        out
    }

    /// The `transclusions` role of `row` (see the module docs for the maps).
    pub fn transclusions_at(&self, row: usize) -> Vec<ValueMap> {
        self.ensure_transclusions(row)
    }

    /// A block of another note found by its id gives another text now (`foundBlocksChanged`).
    pub(super) fn found_blocks_changed(&self, blocks: &HashMap<String, String>) -> bool {
        blocks.iter().any(|(id, text)| {
            self.host
                .as_ref()
                .map(|h| h.block_text(id))
                .unwrap_or_default()
                != *text
        })
    }
}

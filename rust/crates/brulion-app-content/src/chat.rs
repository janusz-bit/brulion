//! The AI chat's models (`chatmodels.h/.cpp`; docs/UI.md "AI chat"): the messages of one
//! conversation ([`ChatMessageModel`]) and the list of conversations ([`ChatListModel`]) — pages
//! in `AI/` read through the host (`brulion-chat`), refreshed when they change like every content
//! model.
//!
//! What stays C++ until Phase 9: the rich text of a message (`renderParts`: QTextDocument HTML
//! with tables, charts, diagrams, formulas and code blocks as segments). The model asks a
//! [`MessageRenderer`] the host gives; [`PlainMessageRenderer`] (escaped text, no segments) is
//! the default. The pure rules around it — what of a growing answer is shown ([`shown_tail`],
//! [`split_live_tail`]) — are here.
//!
//! `ChatMessageModel` roles: `sender` ("user" | "assistant"), `messageHtml`, `markdown` (its
//! text), `line` (its first line in the page), `time` ("09:12"), `day` ("Today", "15 Nov": above
//! the first message of a day), `pictures`, `sent` (the model gets it), `firstSent`, `picturePaths`,
//! `flag` ("" | "reported" | "hidden"), `revealed`, `segments`, `wakeFrom` / `wakeName`, `number`.
//!
//! `ChatListModel` roles: `path`, `title`, `date`, `dateLabel`, `preview`, `fromAi`, `messages`,
//! `running`, `queued`, `pinned`, `archived`, `section`, `asking`, `question`, `failure`,
//! `unread`, `titleMatches`, `matchText`, `matchMatches`, `matchLine`, `project`, `branch`,
//! `worktree`, `settled`, `snoozedUntil`, `ageLabel`.

use std::collections::HashSet;
use std::rc::Rc;

use brulion_chat::{Flag, Role};
use brulion_codethreads::{
    Facts, Section, State, format_time, read_state, section_name, section_of,
};
use brulion_dates::{DateSpec, format_human, ui_locale_or};
use brulion_markdown::inlinerenderer::RenderContext;
use brulion_text::fold_key;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::unicode::{is_digit, to_upper};
use jiff::civil::{Date, DateTime};

use crate::events::{ListView, ModelEvent, Roles};
use crate::host::ContentHost;
use crate::listcore::{ListBase, WorkspaceList};
use crate::util::{
    contains_all, effective_today, human_time, match_positions, palette_from_map, render_context,
    search_terms, short_age,
};

// ---- the message's rich text (the host's) ---------------------------------------------------------

/// A part of a message with a drawing, shown one under another.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Segment {
    /// "text" | "chart" | "diagram" | "math" | "code".
    pub kind: String,
    pub html: String,
    pub code: String,
    pub source: String,
    /// A chart's numbers as the host gives them (opaque here).
    pub chart_data: String,
    pub lang: String,
}

/// A message rendered: its rich text and, with a drawing, its segments.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RenderedMessage {
    pub html: String,
    pub segments: Vec<Segment>,
}

/// Renders a message's Markdown as the bubble shows it (`renderParts`).
pub trait MessageRenderer {
    fn render(
        &self,
        markdown: &str,
        context: &RenderContext<'_>,
        files_folder: &str,
        wide_tables: bool,
    ) -> RenderedMessage;
}

/// The text escaped, as one paragraph; no segments.
#[derive(Debug, Clone, Copy, Default)]
pub struct PlainMessageRenderer;

impl MessageRenderer for PlainMessageRenderer {
    fn render(
        &self,
        markdown: &str,
        _context: &RenderContext<'_>,
        _files_folder: &str,
        _wide: bool,
    ) -> RenderedMessage {
        RenderedMessage {
            html: if markdown.is_empty() {
                "…".to_string()
            } else {
                brulion_markdown::InlineRenderer::escape(markdown)
            },
            segments: Vec::new(),
        }
    }
}

impl std::fmt::Debug for dyn MessageRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MessageRenderer")
    }
}

// ---- the growing answer (pure) ---------------------------------------------------------------------

/// A growing answer split around its first block of code (`LiveTail`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LiveTail {
    pub before: String,
    pub lang: String,
    pub code: String,
    pub source: String,
    pub after: String,
    pub found: bool,
    pub closed: bool,
}

/// A fence: up to three spaces, then ``` or ~~~: (is a fence, the indentation, the run's length).
fn fence_at(line: &str) -> (bool, usize, usize) {
    let b = line.as_bytes();
    let mut indent = 0;
    while indent < b.len() && indent < 4 && b[indent] == b' ' {
        indent += 1;
    }
    let rest = &b[indent..];
    let mut run = 0;
    while run < rest.len() && (rest[run] == b'`' || rest[run] == b'~') && rest[run] == rest[0] {
        run += 1;
    }
    (indent < 4 && run >= 3, indent, run)
}

/// The parts of `tail` around its first fence: the text before it (up to three spaces, then
/// ``` or ~~~), the fence's language (the info string's first word), its lines — up to the
/// closing fence or the end, open, as it is being written; each line less the fence's
/// indentation —, the block as written and the text after its closing fence. `found` false: no
/// fence (all of it `before`).
pub fn split_live_tail(tail: &str) -> LiveTail {
    let mut out = LiveTail::default();
    let mut start: Option<usize> = None;
    let mut indent = 0usize;
    let mut run = 0usize;
    let mut marker = ' ';
    let mut lines: Vec<String> = Vec::new();
    let mut at = 0usize;
    while at < tail.len() {
        let end = tail[at..].find('\n').map_or(tail.len(), |i| at + i);
        let line = &tail[at..end];
        match start {
            None => {
                let (is_fence, ind, r) = fence_at(line);
                indent = ind;
                run = r;
                if is_fence {
                    let info = line[indent + run..].trim();
                    marker = line.as_bytes()[indent] as char;
                    // (A ``` fence's info string has no backtick: "```a```" is inline code.)
                    if marker == '~' || !info.contains('`') {
                        start = Some(at);
                        out.found = true;
                        out.lang = info
                            .split(char::is_whitespace)
                            .next()
                            .unwrap_or("")
                            .to_string();
                        out.before = tail[..at].to_string();
                    }
                }
            }
            Some(s) => {
                let (is_fence, i, r) = fence_at(line);
                if is_fence
                    && line.as_bytes()[i] as char == marker
                    && r >= run
                    && line[i + r..].trim().is_empty()
                {
                    out.closed = true;
                    out.source = tail[s..end].to_string();
                    out.after = tail[(end + 1).min(tail.len())..].to_string();
                    break;
                }
                // (The last line, still being written, that may become the closing fence is
                // held back: the code shown only ever grows.)
                if end == tail.len()
                    && r > 0
                    && r == line.len() - i
                    && line.as_bytes()[i] as char == marker
                {
                    break;
                }
                // (The fence's indentation off each line, as far as the line has it.)
                let mut strip = 0;
                while strip < indent && strip < line.len() && line.as_bytes()[strip] == b' ' {
                    strip += 1;
                }
                lines.push(line[strip..].to_string());
            }
        }
        at = end + 1;
    }
    let Some(s) = start else {
        out.before = tail.to_string();
        return out;
    };
    out.code = lines.join("\n");
    if !out.closed {
        out.source = tail[s..].to_string();
    }
    // (The newline before the fence belongs to neither part.)
    while out
        .before
        .chars()
        .next_back()
        .is_some_and(char::is_whitespace)
    {
        out.before.pop();
    }
    out
}

/// `line` is only block markers — quotes, list bullets or numbers, a task's box (whole or
/// begun) — or a heading's hashes with nothing after them: drawn, it is an empty shape.
fn bare_markers(line: &[char]) -> bool {
    let n = line.len();
    let is_blank = |c: char| c == ' ' || c == '\t';
    let ends_here = |at: usize| at >= n || is_blank(line[at]);
    let mut i = 0usize;
    while i < n && is_blank(line[i]) {
        i += 1;
    }
    if i < n && line[i] == '#' {
        let mut run = 0;
        while i + run < n && line[i + run] == '#' {
            run += 1;
        }
        return run <= 6 && line[i + run..].iter().all(|c| c.is_whitespace());
    }
    let mut any = false;
    while i < n {
        let c = line[i];
        if c == '>' {
            i += 1;
        } else if (c == '-' || c == '*' || c == '+') && ends_here(i + 1) {
            i += 1;
        } else if is_digit(c) {
            let mut d = i;
            while d < n && d - i < 9 && is_digit(line[d]) {
                d += 1;
            }
            if d >= n || (line[d] != '.' && line[d] != ')') || !ends_here(d + 1) {
                return false;
            }
            i = d + 1;
        } else if c == '[' && any {
            // A task's box, whole or begun: "[", "[ ", "[x", "[ ]".
            let mut b = i + 1;
            if b < n && (line[b] == ' ' || line[b] == 'x' || line[b] == 'X') {
                b += 1;
            }
            if b < n && line[b] == ']' {
                b += 1;
            }
            if !ends_here(b) {
                return false;
            }
            i = b;
        } else {
            return false;
        }
        any = true;
        while i < n && is_blank(line[i]) {
            i += 1;
        }
    }
    any
}

/// `line` (a table's row) is its delimiter row: pipes, dashes, colons and spaces, a dash in it.
fn delimiter_row(line: &str) -> bool {
    let mut dash = false;
    for c in line.chars() {
        if c == '-' {
            dash = true;
        } else if c != '|' && c != ':' && c != ' ' && c != '\t' {
            return false;
        }
    }
    dash
}

/// A line of a table: up to three spaces, then a pipe.
fn table_line(line: &str) -> bool {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() && i < 4 && b[i] == b' ' {
        i += 1;
    }
    i < 4 && i < b.len() && b[i] == b'|'
}

/// `text` without its trailing white space.
fn chopped(text: &str) -> String {
    text.trim_end_matches(char::is_whitespace).to_string()
}

/// [`shown_tail`]'s rules for text outside a code block.
fn hold_back_lines(text: &str) -> String {
    let ended = text.ends_with('\n');
    let body = if ended { &text[..text.len() - 1] } else { text };
    let last_start = body.rfind('\n').map_or(0, |i| i + 1);
    let cut_at = |at: usize| chopped(&text[..at]);
    // The trailing run of table lines: whole once its first row ended (a header alone reads as
    // a table with nothing in it), its last row once that row has ended.
    let mut starts: Vec<usize> = vec![0];
    for (i, c) in body.char_indices() {
        if c == '\n' {
            starts.push(i + 1);
        }
    }
    let line_at = |n: usize| {
        let end = if n + 1 < starts.len() {
            starts[n + 1] - 1
        } else {
            body.len()
        };
        &body[starts[n]..end]
    };
    let mut first = starts.len(); // the run's first line
    while first > 0 && table_line(line_at(first - 1)) {
        first -= 1;
    }
    let rows = starts.len() - first;
    if rows > 0 {
        let formed = rows >= 3 && delimiter_row(line_at(first + 1)) && (rows > 3 || ended);
        if !formed {
            return cut_at(starts[first]);
        }
        if !ended && rows > 2 {
            return cut_at(last_start);
        }
        return text.to_string();
    }
    if ended {
        return text.to_string();
    }
    let last = &body[last_start..];
    // A fence's first backticks or tildes ("`", "``"): inline code's, or a block of code's.
    let trimmed = last.trim();
    let fence_begun = !trimmed.is_empty()
        && trimmed.len() <= 2
        && (trimmed.chars().all(|c| c == '`') || trimmed.chars().all(|c| c == '~'));
    let chars: Vec<char> = last.chars().collect();
    if bare_markers(&chars) || fence_begun {
        return cut_at(last_start);
    }
    text.to_string()
}

/// The part of the block being written that the live answer shows (a prefix of `tail`): an
/// unfinished last line that would draw an empty shape is held back until its first characters
/// arrive — a bare list, task or quote marker ("- ", "1.", "- [ ]", ">"), a lone heading's "#",
/// a fence's first backticks ("``"), a code fence opened with no line of code yet, a table row
/// still being written and a table until its first row has ended.
pub fn shown_tail(tail: &str) -> String {
    let t = split_live_tail(tail);
    let shown = if !t.found {
        hold_back_lines(tail)
    } else if !t.closed {
        // (A block of code opened with no line of code yet: drawn, an empty box.)
        if t.code.is_empty() {
            hold_back_lines(&tail[..tail.len() - t.source.len()])
        } else {
            tail.to_string()
        }
    } else {
        format!(
            "{}{}",
            &tail[..tail.len() - t.after.len()],
            hold_back_lines(&t.after)
        )
    };
    // (Something held back: the blank before it too.)
    if shown.len() < tail.len() {
        return chopped(&shown);
    }
    shown
}

// ---- ChatMessageModel -------------------------------------------------------------------------------

pub const MESSAGE_ROLES: &[&str] = &[
    "sender",
    "messageHtml",
    "markdown",
    "line",
    "time",
    "day",
    "pictures",
    "sent",
    "firstSent",
    "picturePaths",
    "flag",
    "revealed",
    "segments",
    "wakeFrom",
    "wakeName",
    "number",
];
const REVEALED: usize = 11;

/// A row: a message of the conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageRow {
    /// "user" | "assistant".
    pub role: String,
    pub text: String,
    pub html: String,
    pub line: usize,
    pub time: String,
    pub day: String,
    pub pictures: Vec<String>,
    pub picture_paths: Vec<String>,
    pub sent: bool,
    pub first_sent: bool,
    /// Its number in the page, from 1.
    pub number: usize,
    /// "" | "reported" | "hidden".
    pub flag: String,
    pub segments: Vec<Segment>,
    /// The sub-conversation a wake message comes from ("" none).
    pub wake_from: String,
    pub wake_name: String,
}

#[derive(Debug)]
pub struct ChatMessageModel {
    base: ListBase,
    renderer: Rc<dyn MessageRenderer>,
    rows: Vec<MessageRow>,
    /// The numbers of the folded messages opened again.
    revealed: HashSet<usize>,
    path: String,
    palette: std::collections::BTreeMap<String, String>,
    locale: String,
    page: String,
    title: String,
    exists: bool,
    budget: i64,
    omitted: usize,
    own_only: bool,
    files_folder: String,
    wide_tables: bool,
}

impl Default for ChatMessageModel {
    fn default() -> Self {
        ChatMessageModel::new()
    }
}

impl ChatMessageModel {
    pub fn new() -> Self {
        ChatMessageModel {
            base: ListBase::new(60),
            renderer: Rc::new(PlainMessageRenderer),
            rows: Vec::new(),
            revealed: HashSet::new(),
            path: String::new(),
            palette: std::collections::BTreeMap::new(),
            locale: "pl".to_string(),
            page: String::new(),
            title: String::new(),
            exists: false,
            budget: 0,
            omitted: 0,
            own_only: false,
            files_folder: String::new(),
            wide_tables: false,
        }
    }

    /// The renderer of the messages' rich text.
    pub fn set_renderer(&mut self, renderer: Rc<dyn MessageRenderer>) {
        self.renderer = renderer;
        self.schedule_refresh(0);
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    /// The conversation's page ("" = a new conversation: no rows).
    pub fn set_path(&mut self, path: &str) {
        if self.path == path {
            return;
        }
        self.path = path.to_string();
        self.revealed.clear();
        self.base.core.signal("pathChanged");
        self.schedule_refresh(0);
    }

    pub fn set_palette(&mut self, palette: &std::collections::BTreeMap<String, String>) {
        if self.palette == *palette {
            return;
        }
        self.palette = palette.clone();
        self.base.core.signal("paletteChanged");
        self.schedule_refresh(0);
    }

    pub fn set_locale(&mut self, locale: &str) {
        if self.locale == locale {
            return;
        }
        self.locale = locale.to_string();
        self.base.core.signal("localeChanged");
        self.schedule_refresh(0);
    }

    /// The page the conversation is about: its first message's (`[[Page]]`), "" none.
    pub fn page(&self) -> &str {
        &self.page
    }

    /// The conversation's name: its page's title without the date in front.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The page exists and holds a conversation.
    pub fn exists(&self) -> bool {
        self.exists
    }

    pub fn budget(&self) -> i64 {
        self.budget
    }

    /// The characters of the conversation the model gets at most (0: all of it).
    pub fn set_budget(&mut self, budget: i64) {
        if self.budget == budget {
            return;
        }
        self.budget = budget;
        self.base.core.signal("budgetChanged");
        self.schedule_refresh(0);
    }

    /// How many of its first messages the model does not get (they do not fit it).
    pub fn omitted(&self) -> usize {
        self.omitted
    }

    pub fn own_only(&self) -> bool {
        self.own_only
    }

    /// Only a side chat's own messages are rows (those from its `side-from:` on): its pane.
    pub fn set_own_only(&mut self, own: bool) {
        if self.own_only == own {
            return;
        }
        self.own_only = own;
        self.base.core.signal("ownOnlyChanged");
        self.schedule_refresh(0);
    }

    pub fn set_files_folder(&mut self, folder: &str) {
        if self.files_folder == folder {
            return;
        }
        self.files_folder = folder.to_string();
        self.base.core.signal("filesFolderChanged");
        self.schedule_refresh(0);
    }

    pub fn set_wide_tables(&mut self, wide: bool) {
        if self.wide_tables == wide {
            return;
        }
        self.wide_tables = wide;
        self.base.core.signal("wideTablesChanged");
        self.schedule_refresh(0);
    }

    /// A conversation another computer's app runs changed its page here.
    pub fn on_computer_page_changed(&mut self, path: &str) {
        if brulion_qt::eq_ignoring_case(path, &self.path) {
            self.schedule_refresh(0);
        }
    }

    pub fn message(&self, row: usize) -> Option<&MessageRow> {
        self.rows.get(row)
    }

    /// The Markdown of the message at `row` ("" for a bad row).
    pub fn text_at(&self, row: usize) -> String {
        self.rows
            .get(row)
            .map(|r| r.text.clone())
            .unwrap_or_default()
    }

    /// The parts of the message at `row` when it has a drawing, else none.
    pub fn segments_at(&self, row: usize) -> Vec<Segment> {
        self.rows
            .get(row)
            .map(|r| r.segments.clone())
            .unwrap_or_default()
    }

    /// The first line in the page of the message at `row` (`None` for a bad row).
    pub fn line_of(&self, row: usize) -> Option<usize> {
        self.rows.get(row).map(|r| r.line)
    }

    /// The row of the message at the page's line `line` (its first line, or one under it).
    pub fn row_of_line(&self, line: usize) -> Option<usize> {
        let mut found = None;
        for (i, r) in self.rows.iter().enumerate() {
            if r.line > line {
                break;
            }
            found = Some(i);
        }
        found
    }

    /// The rows whose text holds `query` — case and Polish marks aside, every word of it in any
    /// order —, in order (none for a blank query): find in the conversation.
    pub fn rows_matching(&self, query: &str) -> Vec<usize> {
        let folded_query = fold_key(query);
        let words: Vec<&str> = folded_query.split(' ').filter(|w| !w.is_empty()).collect();
        if words.is_empty() {
            return Vec::new();
        }
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                let folded = fold_key(&r.text);
                words.iter().all(|w| folded.contains(w))
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// The user's question the message at `row` answers: the user's messages of its turn (a run
    /// of them joined by a blank line) without their pictures; "" when none comes before it.
    pub fn question_before(&self, row: usize) -> String {
        if row == 0 || row >= self.rows.len() {
            return String::new();
        }
        let mut i = row as isize - 1;
        while i >= 0 && self.rows[i as usize].role != "user" {
            i -= 1; // (the answers of its turn before it)
        }
        let mut questions: Vec<String> = Vec::new();
        while i >= 0 && self.rows[i as usize].role == "user" {
            let text = brulion_chat::without_pictures(&self.rows[i as usize].text)
                .trim()
                .to_string();
            if !text.is_empty() {
                questions.insert(0, text);
            }
            i -= 1;
        }
        questions.join("\n\n")
    }

    /// Opens a reported or hidden message at `row` in this view (`shown` false folds it again):
    /// the row's `revealed`, kept while the view shows this conversation.
    pub fn reveal(&mut self, row: usize, shown: bool) {
        let Some(number) = self.rows.get(row).map(|r| r.number) else {
            return;
        };
        if shown == self.revealed.contains(&number) {
            return;
        }
        if shown {
            self.revealed.insert(number);
        } else {
            self.revealed.remove(&number);
        }
        self.base.core.push(ModelEvent::Changed {
            first: row,
            last: row,
            roles: Roles::Some(vec![REVEALED]),
        });
    }

    /// The context this conversation's messages are rendered with (links resolved in the
    /// notebook, today, the locale, the palette).
    fn render_with<R>(
        &self,
        host: &Rc<dyn ContentHost>,
        f: impl FnOnce(&RenderContext<'_>) -> R,
    ) -> R {
        let idx = host.index();
        let today = effective_today("", host.now());
        let ctx = render_context(
            Some(host.as_ref()),
            idx.as_deref(),
            &self.path,
            Some(today),
            ui_locale_or(&self.locale),
            palette_from_map(&self.palette),
        );
        f(&ctx)
    }

    /// `markdown` as a message of this conversation shows it: the answer being written, before
    /// it is one of the rows ("" without a notebook).
    pub fn render(&self, markdown: &str) -> String {
        let Some(host) = self.host() else {
            return String::new();
        };
        if markdown.is_empty() || !host.is_open() {
            return String::new();
        }
        self.render_with(&host, |ctx| {
            self.renderer
                .render(markdown, ctx, &self.files_folder, self.wide_tables)
                .html
        })
    }

    /// The segments of `markdown`: the answer being written.
    pub fn segments(&self, markdown: &str) -> Vec<Segment> {
        let Some(host) = self.host() else {
            return Vec::new();
        };
        if markdown.is_empty() || !host.is_open() {
            return Vec::new();
        }
        self.render_with(&host, |ctx| {
            self.renderer
                .render(markdown, ctx, &self.files_folder, self.wide_tables)
                .segments
        })
    }

    /// The block being written around its first block of code ([`split_live_tail`] of
    /// [`shown_tail`]): the rich text before and after it and the block as a "code" segment.
    pub fn live_tail(&self, markdown: &str) -> (String, String, Option<Segment>) {
        let t = split_live_tail(&shown_tail(markdown));
        let code = t.found.then(|| Segment {
            kind: "code".to_string(),
            code: t.code.clone(),
            source: t.source.clone(),
            lang: t.lang.clone(),
            ..Segment::default()
        });
        (self.render(&t.before), self.render(&t.after), code)
    }
}

impl WorkspaceList for ChatMessageModel {
    fn base(&self) -> &ListBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut ListBase {
        &mut self.base
    }

    fn rows(&self) -> usize {
        self.rows.len()
    }

    fn refresh(&mut self) {
        let mut next: Vec<MessageRow> = Vec::new();
        let mut page = String::new();
        let mut title = String::new();
        let mut exists = false;
        let mut omitted = 0usize;
        let host = self.host();
        if let Some(host) = host.as_ref()
            && host.is_open()
            && !self.path.is_empty()
        {
            let theirs = host.computer_page(&self.path);
            if host.exists(&self.path) || !theirs.is_empty() {
                let content = if theirs.is_empty() {
                    host.read(&self.path)
                } else {
                    Some(theirs)
                };
                let conversation = content
                    .as_deref()
                    .map(brulion_chat::parse)
                    .unwrap_or_default();
                exists = !conversation.messages.is_empty();
                page = conversation.page.clone();
                title = brulion_chat::split_title(paths::page_title(&self.path)).1;
                let today = effective_today("", host.now());
                omitted = brulion_chat::first_sent(&conversation, self.budget);
                // (A side chat's pane: not the copy of its conversation.)
                let first = if self.own_only && !conversation.side.is_empty() {
                    conversation.side_from.min(conversation.messages.len())
                } else {
                    0
                };
                let mut last_day: Option<Date> = None;
                for (i, m) in conversation.messages.iter().enumerate().skip(first) {
                    let mut r = MessageRow {
                        role: if m.role == Role::User {
                            "user"
                        } else {
                            "assistant"
                        }
                        .to_string(),
                        text: m.text.clone(),
                        html: String::new(),
                        line: m.line,
                        time: String::new(),
                        day: String::new(),
                        pictures: Vec::new(),
                        picture_paths: Vec::new(),
                        sent: i >= omitted,
                        first_sent: omitted > 0 && i == omitted,
                        number: i + 1,
                        flag: match m.flag {
                            Flag::Reported => "reported",
                            Flag::Hidden => "hidden",
                            Flag::None => "",
                        }
                        .to_string(),
                        segments: Vec::new(),
                        wake_from: String::new(),
                        wake_name: String::new(),
                    };
                    // (The pictures are shown apart: the bubble's text is the rest.)
                    let words = if m.pictures.is_empty() {
                        m.text.clone()
                    } else {
                        brulion_chat::without_pictures(&m.text)
                    };
                    if !words.trim().is_empty() || m.pictures.is_empty() {
                        let rendered = self.render_with(host, |ctx| {
                            self.renderer
                                .render(&words, ctx, &self.files_folder, self.wide_tables)
                        });
                        r.html = rendered.html;
                        r.segments = rendered.segments;
                    }
                    if let Some(t) = m.time {
                        r.time = format!("{:02}:{:02}", t.hour(), t.minute());
                        if last_day != Some(t.date()) {
                            let day = format_human(
                                &DateSpec::new(t.date(), None),
                                ui_locale_or(&self.locale),
                                Some(today),
                            );
                            // ("Dziś", "Wczoraj": a heading of its own)
                            let mut chars = day.chars();
                            r.day = match chars.next() {
                                Some(c) => {
                                    format!("{}{}", to_upper(&c.to_string()), chars.as_str())
                                }
                                None => String::new(),
                            };
                        }
                        last_day = Some(t.date());
                    }
                    for picture in &m.pictures {
                        let Some(url) = host.picture_url(picture, &self.path) else {
                            continue;
                        };
                        r.pictures.push(url);
                        let resolved = host.picture_path(picture, &self.path);
                        r.picture_paths.push(if resolved.is_empty() {
                            picture.clone()
                        } else {
                            resolved
                        });
                    }
                    if !m.from.is_empty() {
                        let from = host.resolve_parent(&m.from, &self.path);
                        r.wake_from = if from.is_empty() {
                            m.from.clone()
                        } else {
                            from
                        };
                        r.wake_name = host.chat_name(&r.wake_from);
                    }
                    next.push(r);
                }
            }
        }
        // A message opened again whose mark went: folded again when it is marked once more.
        self.revealed.retain(|number| {
            next.iter()
                .any(|r| r.number == *number && !r.flag.is_empty())
        });
        // Rows by their number: a message keeps its place, a new one comes last (its delegate
        // and the list's position stay as they are) — also when the lines above move.
        self.base.core.apply_rows(
            &mut self.rows,
            next,
            |r| r.number,
            |a, b| {
                a.role == b.role
                    && a.text == b.text
                    && a.html == b.html
                    && a.segments == b.segments
                    && a.line == b.line
                    && a.time == b.time
                    && a.day == b.day
                    && a.pictures == b.pictures
                    && a.sent == b.sent
                    && a.first_sent == b.first_sent
                    && a.flag == b.flag
                    && a.wake_from == b.wake_from
                    && a.wake_name == b.wake_name
            },
        );
        self.page = page;
        self.title = title;
        self.exists = exists;
        self.omitted = omitted;
        self.base.core.signal("loaded");
    }
}

impl ListView for ChatMessageModel {
    fn row_count(&self) -> usize {
        self.rows.len()
    }

    fn role_names(&self) -> &'static [&'static str] {
        MESSAGE_ROLES
    }

    fn role_value(&self, row: usize, role: usize) -> String {
        let Some(r) = self.rows.get(row) else {
            return String::new();
        };
        match role {
            0 => r.role.clone(),
            1 => r.html.clone(),
            2 => r.text.clone(),
            3 => r.line.to_string(),
            4 => r.time.clone(),
            5 => r.day.clone(),
            6 => format!("{:?}", r.pictures),
            7 => r.sent.to_string(),
            8 => r.first_sent.to_string(),
            9 => format!("{:?}", r.picture_paths),
            10 => r.flag.clone(),
            REVEALED => (!r.flag.is_empty() && self.revealed.contains(&r.number)).to_string(),
            12 => format!("{:?}", r.segments),
            13 => r.wake_from.clone(),
            14 => r.wake_name.clone(),
            15 => r.number.to_string(),
            _ => String::new(),
        }
    }

    fn events(&self) -> &[ModelEvent] {
        self.base.core.events()
    }
}

// ---- ChatListModel ----------------------------------------------------------------------------------

pub const LIST_ROLES: &[&str] = &[
    "path",
    "title",
    "date",
    "dateLabel",
    "preview",
    "fromAi",
    "messages",
    "running",
    "queued",
    "pinned",
    "archived",
    "section",
    "asking",
    "question",
    "failure",
    "unread",
    "titleMatches",
    "matchText",
    "matchMatches",
    "matchLine",
    "project",
    "branch",
    "worktree",
    "settled",
    "snoozedUntil",
    "ageLabel",
];
const RUNNING: usize = 7;
const QUEUED: usize = 8;

/// A message's text for a query: its first line in the page, the text, the text folded.
#[derive(Debug, Clone)]
struct EntryText {
    line: usize,
    text: String,
    folded: String,
}

/// A conversation as the last refresh read it.
#[derive(Debug, Clone)]
struct Entry {
    path: String,
    title: String,
    date: String,
    modified: i64,
    preview: String,
    from_ai: bool,
    messages: usize,
    pinned: bool,
    archived: bool,
    project: String,
    worktree: String,
    branch: String,
    state: State,
    created: i64,
    texts: Vec<EntryText>,
    folded_title: String,
}

/// A row: a conversation as it is listed now.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChatRow {
    pub path: String,
    pub title: String,
    pub date: String,
    pub modified: i64,
    pub preview: String,
    pub from_ai: bool,
    pub messages: usize,
    pub pinned: bool,
    pub archived: bool,
    /// "pinned" | "recent" | "snoozed" | "settled" | "archived".
    pub section: String,
    pub asking: bool,
    pub question: String,
    pub failure: String,
    pub unread: bool,
    pub came_back: i64,
    pub title_matches: Vec<usize>,
    pub match_text: String,
    pub match_matches: Vec<usize>,
    pub match_line: i64,
    pub project: String,
    pub worktree: String,
    pub branch: String,
    pub settled: String,
    pub snoozed_until: String,
    pub created: i64,
    /// A Code thread whose turn runs: its activity is now — before the others of its section.
    pub active_now: bool,
}

/// The part of `line` (one line of a message's Markdown) the list shows for a match of `terms`:
/// its plain words, from a little before the first match on when it is far in ("…" before it).
pub fn match_excerpt(line: &str, terms: &[String]) -> String {
    const BEFORE: usize = 24; // characters kept before the first match
    let words = brulion_chat::preview(line, 400);
    let at = match_positions(&words, terms, false);
    let Some(first) = at.first().copied() else {
        return words;
    };
    // (Positions are bytes here: the C++ counts UTF-16 units.)
    let chars_before = words[..first].chars().count();
    if chars_before <= BEFORE + 8 {
        return words;
    }
    // From a word a little before it.
    let mut from = words
        .char_indices()
        .nth(chars_before - BEFORE)
        .map_or(first, |(i, _)| i);
    if let Some(space) = words[from..].find(' ')
        && from + space < first
    {
        from = from + space + 1;
    }
    format!("…{}", &words[from..])
}

#[derive(Debug)]
pub struct ChatListModel {
    base: ListBase,
    all: Vec<Entry>,
    rows: Vec<ChatRow>,
    locale: String,
    query: String,
    show_archived: bool,
    project: String,
    filter: String,
    sort_by: String,
    archived_count: usize,
    pinned_count: usize,
    show_settled: bool,
    settled_count: usize,
    snoozed_count: usize,
    /// The next snooze that ends: the list again then (ms from now; the host drives it).
    wake_timer: Option<u64>,
    /// The turns' state changed: the rows are built again on the next turn.
    state_timer: bool,
}

impl Default for ChatListModel {
    fn default() -> Self {
        ChatListModel::new()
    }
}

impl ChatListModel {
    pub fn new() -> Self {
        ChatListModel {
            base: ListBase::new(120),
            all: Vec::new(),
            rows: Vec::new(),
            locale: "pl".to_string(),
            query: String::new(),
            show_archived: false,
            project: String::new(),
            filter: String::new(),
            sort_by: "activity".to_string(),
            archived_count: 0,
            pinned_count: 0,
            show_settled: false,
            settled_count: 0,
            snoozed_count: 0,
            wake_timer: None,
            state_timer: false,
        }
    }

    pub fn project(&self) -> &str {
        &self.project
    }

    /// Which conversations: "" those of the notebook (no `project:` — the AI chat), "*" every
    /// thread of Code mode, a project's id its threads.
    pub fn set_project(&mut self, project: &str) {
        if self.project == project {
            return;
        }
        self.project = project.to_string();
        self.base.core.signal("projectChanged");
        self.rebuild();
    }

    pub fn locale(&self) -> &str {
        &self.locale
    }

    pub fn set_locale(&mut self, locale: &str) {
        if self.locale == locale {
            return;
        }
        self.locale = locale.to_string();
        self.base.core.signal("localeChanged");
        self.schedule_refresh(0);
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// Words the conversations are filtered by ("" all of them).
    pub fn set_query(&mut self, query: &str) {
        if self.query == query {
            return;
        }
        self.query = query.to_string();
        self.base.core.signal("queryChanged");
        self.rebuild();
    }

    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// Code mode's sidebar: words the rows' title or branch has all of ("" all).
    pub fn set_filter(&mut self, filter: &str) {
        if self.filter == filter {
            return;
        }
        self.filter = filter.to_string();
        self.base.core.signal("filterChanged");
        self.rebuild();
    }

    pub fn sort_by(&self) -> &str {
        &self.sort_by
    }

    /// The order after pinned ones: "activity" (what needs the user, then the last change: the
    /// default) or "created" (the newest conversation first).
    pub fn set_sort_by(&mut self, sort: &str) {
        let clean = if sort == "created" {
            "created"
        } else {
            "activity"
        };
        if self.sort_by == clean {
            return;
        }
        self.sort_by = clean.to_string();
        self.base.core.signal("sortByChanged");
        self.rebuild();
    }

    pub fn show_archived(&self) -> bool {
        self.show_archived
    }

    pub fn set_show_archived(&mut self, show: bool) {
        if self.show_archived == show {
            return;
        }
        self.show_archived = show;
        self.base.core.signal("showArchivedChanged");
        self.rebuild();
    }

    pub fn show_settled(&self) -> bool {
        self.show_settled
    }

    pub fn set_show_settled(&mut self, show: bool) {
        if self.show_settled == show {
            return;
        }
        self.show_settled = show;
        self.base.core.signal("showSettledChanged");
        self.rebuild();
    }

    pub fn archived_count(&self) -> usize {
        self.archived_count
    }

    pub fn pinned_count(&self) -> usize {
        self.pinned_count
    }

    pub fn settled_count(&self) -> usize {
        self.settled_count
    }

    pub fn snoozed_count(&self) -> usize {
        self.snoozed_count
    }

    pub fn chat(&self, row: usize) -> Option<&ChatRow> {
        self.rows.get(row)
    }

    /// The row of the conversation `path` (any letter case), `None` when it is not listed.
    pub fn row_of(&self, path: &str) -> Option<usize> {
        self.rows
            .iter()
            .position(|r| brulion_qt::eq_ignoring_case(&r.path, path))
    }

    /// The conversation of row `row` ("" for a bad row).
    pub fn path_at(&self, row: usize) -> String {
        self.rows
            .get(row)
            .map(|r| r.path.clone())
            .unwrap_or_default()
    }

    /// Every listed conversation's path, in the rows' order.
    pub fn paths(&self) -> Vec<String> {
        self.rows.iter().map(|r| r.path.clone()).collect()
    }

    /// The first line of the row's message that matches the query (`None`: none).
    pub fn match_line_at(&self, row: usize) -> Option<usize> {
        self.rows
            .get(row)
            .and_then(|r| usize::try_from(r.match_line).ok())
    }

    /// The turns' state changed (a turn runs, waits, asks, failed; an answer was read): the
    /// rows' `running` / `queued` again at once, the rows built again on the next turn.
    pub fn turns_changed(&mut self) {
        let n = self.rows.len();
        self.base
            .core
            .changed_all(n, Roles::Some(vec![RUNNING, QUEUED]));
        self.state_timer = true;
    }

    /// The state timer is pending.
    pub fn state_timer_active(&self) -> bool {
        self.state_timer
    }

    /// The state timer fired: the rows are built again.
    pub fn fire_state_timer(&mut self) {
        if self.state_timer {
            self.rebuild();
        }
    }

    /// When the next snooze ends, in ms from now (`None`: no timer).
    pub fn wake_timer_ms(&self) -> Option<u64> {
        self.wake_timer
    }

    /// The wake timer fired: the list again.
    pub fn fire_wake_timer(&mut self) {
        if self.wake_timer.is_some() {
            self.rebuild();
        }
    }

    /// Its section ("pinned", "recent", "snoozed", "settled", "archived") at `now` and the
    /// snooze shown.
    fn place_row(r: &mut ChatRow, e: &Entry, now: DateTime) {
        let facts = Facts {
            pinned: e.pinned,
            archived: e.archived,
            needs_user: r.asking || !r.failure.is_empty(),
        };
        let section = section_of(&e.state, &facts, now);
        // (The notebook's conversations and Active threads: "recent", as the AI chat has always
        // said.)
        r.section = if section == Section::Active {
            "recent".to_string()
        } else {
            section_name(section).to_string()
        };
        r.settled = match (section, e.state.settled) {
            (Section::Settled, Some(t)) => format_time(t),
            _ => String::new(),
        };
        r.snoozed_until = match (section, e.state.snoozed_until) {
            (Section::Snoozed, Some(t)) => format_time(t),
            _ => String::new(),
        };
    }

    /// The earliest snooze of `all` that ends after `now`: the wake timer set for it.
    fn schedule_wake(&mut self, host: Option<&dyn ContentHost>, now: DateTime) {
        let next = self
            .all
            .iter()
            .filter_map(|e| e.state.snoozed_until)
            .filter(|t| *t > now)
            .min();
        let (Some(next), Some(host)) = (next, host) else {
            self.wake_timer = None;
            return;
        };
        // (At most a day ahead at a time: a clock changed meanwhile is caught up with.)
        let ms = host.epoch_ms(next) - host.epoch_ms(now);
        self.wake_timer = Some((ms + 500).clamp(500, 24 * 3600 * 1000) as u64);
    }

    /// The rows of the conversations read, as they are listed now: the query, the sections,
    /// what needs the user.
    pub fn rebuild(&mut self) {
        self.state_timer = false;
        let host = self.host();
        let terms = search_terms(&self.query);
        let searching = !terms.is_empty();
        // (Code mode's filter: the title and the branch, not the messages.)
        let filter_terms = search_terms(&self.filter);
        let has_all = |folded: &str| terms.iter().all(|t| folded.contains(t.as_str()));
        let mut next: Vec<ChatRow> = Vec::new();
        let (mut archived, mut pinned, mut settled, mut snoozed) = (0, 0, 0, 0);
        let now = host
            .as_ref()
            .map_or_else(|| jiff::civil::date(1970, 1, 1).at(0, 0, 0, 0), |h| h.now());
        for e in &self.all {
            // The notebook's conversations, or Code mode's threads (of one project).
            let skip = if self.project.is_empty() {
                !e.project.is_empty()
            } else if self.project == "*" {
                e.project.is_empty()
            } else {
                e.project != self.project
            };
            if skip {
                continue;
            }
            if !filter_terms.is_empty() {
                let folded = format!("{} {}", e.folded_title, fold_key(&e.branch));
                if !filter_terms.iter().all(|t| folded.contains(t.as_str())) {
                    continue;
                }
            }
            let mut r = ChatRow {
                match_line: -1,
                ..ChatRow::default()
            };
            if searching {
                if has_all(&e.folded_title) {
                    r.title_matches = match_positions(&e.title, &terms, false);
                } else {
                    // The newest message that has all of the words, at its line that has the most.
                    let Some(found) = e.texts.iter().rev().find(|t| has_all(&t.folded)) else {
                        continue;
                    };
                    let mut best = "";
                    let mut most: i64 = -1;
                    for line in found.text.split('\n') {
                        let folded = fold_key(line);
                        let n = terms.iter().filter(|t| folded.contains(t.as_str())).count() as i64;
                        if n > most {
                            most = n;
                            best = line;
                        }
                    }
                    r.match_text = match_excerpt(best, &terms);
                    r.match_matches = match_positions(&r.match_text, &terms, false);
                    r.match_line = found.line as i64;
                }
            }
            if let Some(h) = host.as_ref() {
                r.asking = h.chat_asking(&e.path);
                r.failure = h
                    .chat_failure(&e.path)
                    .split('\n')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string();
            }
            Self::place_row(&mut r, e, now);
            archived += usize::from(r.section == "archived");
            pinned += usize::from(r.section == "pinned");
            settled += usize::from(r.section == "settled");
            snoozed += usize::from(r.section == "snoozed");
            if r.section == "archived" && !self.show_archived && !searching {
                continue;
            }
            if (r.section == "settled" || r.section == "snoozed")
                && !self.show_settled
                && !searching
            {
                continue;
            }
            r.path = e.path.clone();
            r.title = e.title.clone();
            r.date = e.date.clone();
            r.modified = e.modified;
            r.preview = e.preview.clone();
            r.from_ai = e.from_ai;
            r.messages = e.messages;
            r.pinned = e.pinned;
            r.archived = e.archived;
            r.project = e.project.clone();
            r.worktree = e.worktree.clone();
            r.branch = e.branch.clone();
            r.created = e.created;
            if let Some(h) = host.as_ref() {
                r.question = if r.asking {
                    h.chat_question(&e.path)
                        .split('\n')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_string()
                } else {
                    String::new()
                };
                r.unread = h.chat_unread(&e.path);
                // (Code mode's threads: an unread answer is marked, not moved, and a running
                // turn is the thread's activity now — the order holds while a turn runs.)
                let thread = !self.project.is_empty();
                r.came_back = if r.asking || !r.failure.is_empty() || (r.unread && !thread) {
                    h.chat_came_back(&e.path).max(1)
                } else {
                    0
                };
                r.active_now = thread && h.chat_running(&e.path);
            }
            next.push(r);
        }
        let rank = |r: &ChatRow| {
            ["pinned", "recent", "snoozed", "settled", "archived"]
                .iter()
                .position(|s| *s == r.section)
                .unwrap_or(5)
        };
        let by_creation = self.sort_by == "created";
        next.sort_by(|a, b| {
            rank(a)
                .cmp(&rank(b))
                .then_with(|| {
                    if by_creation {
                        b.created.cmp(&a.created)
                    } else {
                        std::cmp::Ordering::Equal
                    }
                })
                // What needs the user first: by when it came back to them.
                .then_with(|| (b.came_back > 0).cmp(&(a.came_back > 0)))
                .then_with(|| b.came_back.cmp(&a.came_back))
                .then_with(|| b.active_now.cmp(&a.active_now))
                .then_with(|| b.modified.cmp(&a.modified))
                .then_with(|| brulion_util::strings::utf16_cmp(&a.path, &b.path))
        });
        let before = self.rows.len();
        self.base
            .core
            .apply_rows(&mut self.rows, next, |r| r.path.clone(), |a, b| a == b);
        self.schedule_wake(host.as_deref_dyn(), now);
        if archived != self.archived_count
            || pinned != self.pinned_count
            || settled != self.settled_count
            || snoozed != self.snoozed_count
            || before != self.rows.len()
        {
            self.archived_count = archived;
            self.pinned_count = pinned;
            self.settled_count = settled;
            self.snoozed_count = snoozed;
            self.base.core.signal("sectionsChanged");
        }
    }
}

/// `Option<Rc<dyn ContentHost>>` as `Option<&dyn ContentHost>`.
trait AsDynHost {
    fn as_deref_dyn(&self) -> Option<&dyn ContentHost>;
}

impl AsDynHost for Option<Rc<dyn ContentHost>> {
    fn as_deref_dyn(&self) -> Option<&dyn ContentHost> {
        self.as_ref().map(|h| h.as_ref())
    }
}

impl WorkspaceList for ChatListModel {
    fn base(&self) -> &ListBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut ListBase {
        &mut self.base
    }

    fn rows(&self) -> usize {
        self.rows.len()
    }

    fn refresh(&mut self) {
        let mut next: Vec<Entry> = Vec::new();
        let host = self.host();
        if let Some(host) = host.as_ref()
            && host.is_open()
        {
            for f in host.markdown_files() {
                if !brulion_chat::in_folder(&f.path) {
                    continue;
                }
                let Some(content) = host.read(&f.path) else {
                    continue;
                };
                let conversation = brulion_chat::parse(&content);
                let Some(last) = conversation.messages.last() else {
                    continue;
                };
                // A side chat (/btw): shown inside its conversation only — unless that one is
                // gone.
                if !conversation.side.is_empty()
                    && !host.resolve_parent(&conversation.side, &f.path).is_empty()
                {
                    continue;
                }
                let (date, title) = brulion_chat::split_title(paths::page_title(&f.path));
                // (An answer the user reported or hid is not shown here either.)
                let preview = match last.flag {
                    Flag::Reported => tr!("brulion::content::ChatListModel", "Reported response"),
                    Flag::Hidden => tr!("brulion::content::ChatListModel", "Hidden response"),
                    Flag::None => brulion_chat::preview(&last.text, 120),
                };
                let first = &conversation.messages[0];
                let started: Option<DateTime> = first
                    .time
                    .or_else(|| crate::util::parse_iso_date(&date).map(|d| d.at(0, 0, 0, 0)));
                let created = started.map_or(0, |t| host.epoch_ms(t));
                next.push(Entry {
                    path: f.path.clone(),
                    folded_title: fold_key(&title),
                    title,
                    date,
                    modified: f.mtime,
                    preview,
                    from_ai: last.role == Role::Assistant,
                    messages: conversation.messages.len(),
                    pinned: conversation.pinned,
                    archived: conversation.archived,
                    project: conversation.project.clone(),
                    worktree: conversation.worktree.clone(),
                    branch: if conversation.worktree.is_empty() {
                        String::new()
                    } else {
                        conversation.branch.clone()
                    },
                    state: if conversation.project.is_empty() {
                        State::default()
                    } else {
                        read_state(&content)
                    },
                    created,
                    texts: conversation
                        .messages
                        .iter()
                        .map(|m| EntryText {
                            line: m.line,
                            text: m.text.clone(),
                            folded: fold_key(&m.text),
                        })
                        .collect(),
                });
            }
        }
        self.all = next;
        self.rebuild();
    }
}

impl ListView for ChatListModel {
    fn row_count(&self) -> usize {
        self.rows.len()
    }

    fn role_names(&self) -> &'static [&'static str] {
        LIST_ROLES
    }

    fn role_value(&self, row: usize, role: usize) -> String {
        let Some(r) = self.rows.get(row) else {
            return String::new();
        };
        let host = self.host();
        let locale = ui_locale_or(&self.locale);
        match role {
            0 => r.path.clone(),
            1 => r.title.clone(),
            2 => r.date.clone(),
            3 => match host.as_ref() {
                Some(h) => human_time(
                    r.modified,
                    h.local_datetime(r.modified),
                    Some(effective_today("", h.now())),
                    locale,
                ),
                None => String::new(),
            },
            4 => r.preview.clone(),
            5 => r.from_ai.to_string(),
            6 => r.messages.to_string(),
            RUNNING => host
                .as_ref()
                .is_some_and(|h| h.chat_running(&r.path))
                .to_string(),
            QUEUED => host
                .as_ref()
                .is_some_and(|h| h.chat_queued(&r.path))
                .to_string(),
            9 => r.pinned.to_string(),
            10 => r.archived.to_string(),
            11 => r.section.clone(),
            12 => r.asking.to_string(),
            13 => r.question.clone(),
            14 => r.failure.clone(),
            15 => r.unread.to_string(),
            16 => format!("{:?}", r.title_matches),
            17 => r.match_text.clone(),
            18 => format!("{:?}", r.match_matches),
            19 => r.match_line.to_string(),
            20 => r.project.clone(),
            21 => r.branch.clone(),
            22 => r.worktree.clone(),
            23 => r.settled.clone(),
            24 => r.snoozed_until.clone(),
            25 => match host.as_ref() {
                Some(h) => {
                    let now = h.now();
                    short_age(
                        r.modified,
                        h.epoch_ms(now),
                        now,
                        &|ms| h.local_datetime(ms),
                        locale,
                    )
                }
                None => String::new(),
            },
            _ => String::new(),
        }
    }

    fn events(&self) -> &[ModelEvent] {
        self.base.core.events()
    }
}

/// Whether `text` holds every word of `query` (case and Polish marks aside): the chat list's
/// own check, as the lists' filters.
pub fn has_every_word(text: &str, query: &str) -> bool {
    contains_all(text, &search_terms(query))
}

//! Helpers shared by the planning models (`planningutil.h`): ISO date strings, the renderer's
//! palette from colours, the inline Markdown of a task as escaped rich text, plain text for
//! labels, task and priority names, the lines "Add task" / "Add reminder" / quick add write, the
//! pure "append a block to a page" edit and the names' collation.
//!
//! Differences from the C++: a QML colour map is a map of colour texts (`QColor::fromString`'s
//! forms), the system clock of `parseQuickAdd` is a `Now`, a note's path is a `&str`; positions
//! are UTF-8 byte offsets.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;

use brulion_dates::{DateSpec, Now, UiLocale};
use brulion_index::VaultIndex;
use brulion_markdown::{
    ChipColors, InlineRenderer, LinkPartTargetKind, PageIcon, PageIconKind, Palette, Priority,
    RenderContext, TaskStatus, journal_link_title, page_look,
};
use jiff::civil::{Date, Time, Weekday};
use regex::Regex;

pub use brulion_markdown::inlinerenderer::MacroCallback;

/// Strict "YYYY-MM-DD" → a date (`None` otherwise).
pub fn parse_iso_date(text: &str) -> Option<Date> {
    brulion_dates::parse_iso_date(text)
}

/// "YYYY-MM-DD" ("" without a date).
pub fn iso_date(date: Option<Date>) -> String {
    date.map(brulion_dates::iso_date).unwrap_or_default()
}

/// "HH:mm" ("" without a time).
pub fn clock_time(time: Option<Time>) -> String {
    time.map(brulion_dates::clock_time).unwrap_or_default()
}

/// `date` shifted by `days`, clamped to the range of dates (`QDate` goes on; nothing here reaches
/// the edge but a property test).
pub fn shift_days(date: Date, days: i64) -> Date {
    brulion_dates::add_days(date, days).unwrap_or(if days < 0 { Date::MIN } else { Date::MAX })
}

/// A colour text as a hex colour (`#rrggbb`, `#aarrggbb` when not opaque), the fallback for
/// anything `QColor::fromString` does not read.
fn color_string(value: Option<&String>, fallback: &str) -> String {
    match value.and_then(|v| brulion_util::colors::parse_color(v)) {
        Some(color) => brulion_util::colors::color_hex(&color),
        None => fallback.to_owned(),
    }
}

/// The renderer's palette from a map of colours (keys as `BlockEditor.rendererPalette`: `link`,
/// `unresolved`, `muted`, `codeBackground`, `highlightBackground`, `<chip>Fg` / `<chip>Bg`);
/// missing keys keep the light defaults.
pub fn palette_from_map(map: &HashMap<String, String>) -> Palette {
    let mut p = Palette::default();
    let get = |key: &str, fallback: &str| color_string(map.get(key), fallback);
    p.link = get("link", &p.link);
    p.unresolved = get("unresolved", &p.unresolved);
    p.muted = get("muted", &p.muted);
    p.code_background = get("codeBackground", &p.code_background);
    p.highlight_background = get("highlightBackground", &p.highlight_background);
    let chip = |name: &str, c: &mut ChipColors| {
        c.foreground = get(&format!("{name}Fg"), &c.foreground);
        c.background = get(&format!("{name}Bg"), &c.background);
    };
    chip("tag", &mut p.tag);
    chip("due", &mut p.due);
    chip("overdue", &mut p.overdue);
    chip("scheduled", &mut p.scheduled);
    chip("reminder", &mut p.reminder);
    chip("alarm", &mut p.alarm);
    chip("recurrence", &mut p.recurrence);
    chip("done", &mut p.done);
    chip("neutral", &mut p.neutral);
    p
}

/// Whether an app icon of that name is in the build.
pub type AppIconCheck<'a> = Rc<dyn Fn(&str) -> bool + 'a>;

/// What `render_inline` takes besides the text.
#[derive(Clone, Default)]
pub struct InlineOptions<'a> {
    /// What a macro of an extension shows (`RenderContext::macro_view`); `None`: as written.
    pub macro_view: Option<MacroCallback<'a>>,
    /// Whether an app icon of that name is in the build (`None`: every one is).
    pub has_app_icon: Option<AppIconCheck<'a>>,
}

impl std::fmt::Debug for InlineOptions<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InlineOptions")
            .field("macro_view", &self.macro_view.is_some())
            .field("has_app_icon", &self.has_app_icon.is_some())
            .finish()
    }
}

/// Inline Markdown of a task / reminder (links, tags, emphasis) as escaped rich text for a QML
/// `Text { textFormat: Text.RichText }`; links resolve against `index` seen from `from_path`.
pub fn render_inline<'a>(
    index: Option<&'a VaultIndex>,
    markdown: &str,
    from_path: &str,
    today: Date,
    locale: UiLocale,
    palette: &Palette,
    options: &InlineOptions<'a>,
) -> String {
    let mut ctx = RenderContext::default();
    if let Some(index) = index {
        let from = from_path.to_owned();
        ctx.resolve_page = Some(Rc::new({
            let from = from.clone();
            move |target: &str| index.resolve_link(target, &from).map(|p| p.to_string())
        }));
        // [[Firma/Adam]]: every path part a link (docs/SYNTAX.md §2 "Path parts").
        ctx.resolve_link_part = Some(Rc::new({
            let from = from.clone();
            move |target: &str, part: usize| {
                index
                    .resolve_link_part(target, part, &from)
                    .map_or(LinkPartTargetKind::New, |p| p.kind)
            }
        }));
        // A page's icon in front of links to it (docs/SYNTAX.md §4 "Page icon and cover").
        let has_icon = options.has_app_icon.clone();
        ctx.page_icon = Some(Rc::new({
            let from = from.clone();
            move |target: &str| -> PageIcon {
                let Some(path) = index.resolve_link(target, &from) else {
                    return PageIcon::default();
                };
                let Some(note) = index.note(&path) else {
                    return PageIcon::default();
                };
                let icon = page_look(&note.properties).icon;
                let available = icon.kind != PageIconKind::App
                    || has_icon.as_ref().is_none_or(|has| has(&icon.name));
                if available { icon } else { PageIcon::default() }
            }
        }));
        let block_text = move |id: &str| -> Option<String> {
            let r = index.block_by_id(id)?;
            let note = index.note(&r.path)?;
            note.blocks.get(r.block).map(|b| b.text.to_string())
        };
        ctx.block_text = Some(Rc::new(block_text));
        // [[Page#^id]]: the block of that page, else (moved) the notebook's block with the id.
        ctx.linked_block_text = Some(Rc::new({
            let from = from.clone();
            move |target: &str, id: &str| -> Option<String> {
                let path = if target.is_empty() {
                    Some(from.clone().into())
                } else {
                    index.resolve_link(target, &from)
                };
                let note = path.as_deref().and_then(|p: &str| index.note(p))?;
                if let Some(&i) = note.block_ids.get(id)
                    && let Some(block) = note.blocks.get(i)
                {
                    return Some(block.text.to_string());
                }
                let r = index.block_by_id(id)?;
                let note = index.note(&r.path)?;
                note.blocks.get(r.block).map(|b| b.text.to_string())
            }
        }));
    }
    ctx.today = Some(today);
    ctx.locale = locale;
    ctx.palette = palette.clone();
    ctx.task_checkbox = false;
    // [[2026-10-13]] shows as "Tue, Oct 13" (the note keeps the date as written).
    let config = index.map(|i| i.config().clone()).unwrap_or_default();
    ctx.link_title = Some(journal_link_title(&config, locale, Some(today)));
    ctx.macro_view = options.macro_view.clone();
    InlineRenderer::new(ctx).render(markdown)
}

fn regex(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("a valid pattern"))
}

/// Plain text of inline Markdown for labels and accessibility: wiki links show their display
/// text (or target), Markdown links their text, emphasis markers are removed, whitespace is
/// collapsed.
pub fn plain_text(markdown: &str) -> String {
    static WIKI: OnceLock<Regex> = OnceLock::new();
    static MD_LINK: OnceLock<Regex> = OnceLock::new();
    static BLOCK_REF: OnceLock<Regex> = OnceLock::new();
    static EMPHASIS: OnceLock<Regex> = OnceLock::new();
    static CODE: OnceLock<Regex> = OnceLock::new();
    static SPACES: OnceLock<Regex> = OnceLock::new();
    let wiki = regex(&WIKI, r"!?\[\[([^\]|]*)(?:\|([^\]]*))?\]\]");
    let md_link = regex(&MD_LINK, r"!?\[([^\]]*)\]\([^)]*\)");
    let block_ref = regex(&BLOCK_REF, r"!?\(\(([A-Za-z0-9-]+)\)\)");
    let emphasis = regex(&EMPHASIS, r"(\*\*|__|~~|==)");
    let code = regex(&CODE, r"`([^`]*)`");
    // (PCRE's \s without Unicode properties: ASCII white space only.)
    let spaces = regex(&SPACES, r"[ \t\n\x0B\x0C\r]+");
    // Wiki links: display text, else the target without its fragment.
    let mut out = String::new();
    let mut last = 0;
    for m in wiki.captures_iter(markdown) {
        let whole = m.get(0).expect("group 0");
        out.push_str(&markdown[last..whole.start()]);
        let mut shown = m.get(2).map_or("", |g| g.as_str()).trim().to_owned();
        if shown.is_empty() {
            shown = m.get(1).map_or("", |g| g.as_str()).to_owned();
            if let Some(hash) = shown.find('#')
                && hash > 0
            {
                shown.truncate(hash);
            }
        }
        out.push_str(&shown);
        last = whole.end();
    }
    out.push_str(&markdown[last..]);
    let out = md_link.replace_all(&out, "$1");
    let out = block_ref.replace_all(&out, "(($1))");
    let out = code.replace_all(&out, "$1");
    let out = emphasis.replace_all(&out, "");
    let out = spaces.replace_all(&out, " ");
    out.trim().to_owned()
}

/// "todo" | "doing" | "done" | "cancelled" | "deferred".
pub fn status_name(status: TaskStatus) -> &'static str {
    brulion_notebook::json::task_status_name(status)
}

/// A status from its name (`status_name`'s), `None` for another text.
pub fn status_from_name(name: &str) -> Option<TaskStatus> {
    [
        TaskStatus::Todo,
        TaskStatus::Doing,
        TaskStatus::Done,
        TaskStatus::Cancelled,
        TaskStatus::Deferred,
    ]
    .into_iter()
    .find(|s| status_name(*s) == name)
}

/// Done or cancelled.
pub fn is_closed(status: TaskStatus) -> bool {
    matches!(status, TaskStatus::Done | TaskStatus::Cancelled)
}

/// "" (none) | "lowest" | "low" | "medium" | "high" | "highest".
pub fn priority_name(priority: Priority) -> &'static str {
    brulion_notebook::json::priority_name_of(priority)
}

/// A date relative to `today` ("today 09:00", "tomorrow", "Fri, Oct 17"), see `format_human`.
pub fn human_date(spec: &DateSpec, locale: UiLocale, today: Date) -> String {
    brulion_dates::format_human(spec, locale, Some(today))
}

/// The user's text as one line, without a list marker / checkbox of its own.
fn clean_item_text(text: &str) -> String {
    static BREAKS: OnceLock<Regex> = OnceLock::new();
    static MARKER: OnceLock<Regex> = OnceLock::new();
    static CHECKBOX: OnceLock<Regex> = OnceLock::new();
    let breaks = regex(&BREAKS, r"[ \t\n\x0B\x0C\r]*[\r\n]+[ \t\n\x0B\x0C\r]*");
    let marker = regex(
        &MARKER,
        r"^[ \t\n\x0B\x0C\r]*(?:[-*+]|[0-9]+[.)])[ \t\n\x0B\x0C\r]+",
    );
    let checkbox = regex(&CHECKBOX, r"^\[[ xX/>\-]\][ \t\n\x0B\x0C\r]*");
    let t = breaks.replace_all(text, " ");
    let t = t.trim();
    let t = marker.replace(t, "");
    let t = checkbox.replace(&t, "");
    t.trim().to_owned()
}

/// The task line written by "Add task" / quick add: `- [ ] <text>` plus ` 📅 <due>` and
/// ` ⏰ <reminder>` (` ⏰! <reminder>` with `alarm`) when given. The text is trimmed and its line
/// breaks become spaces; a list marker or checkbox typed by the user is not doubled.
pub fn task_line(
    text: &str,
    due: Option<&DateSpec>,
    reminder: Option<&DateSpec>,
    alarm: bool,
) -> String {
    let mut line = format!("- [ ] {}", clean_item_text(text));
    if let Some(due) = due {
        line.push_str(&format!(" {} {due}", brulion_markdown::tokens::DUE));
    }
    if let Some(reminder) = reminder
        && reminder.has_time()
    {
        line.push(' ');
        line.push_str(&brulion_markdown::format_reminder_token(reminder, alarm));
    }
    line
}

/// The reminder line written by "Add reminder": `- <text> ⏰ <at>` (`⏰!` for alarms; no `at`: none) and
/// ` 🔁 <recurrence>` when given (canonical English, as BReminderDialog returns it).
pub fn reminder_line(text: &str, at: Option<&DateSpec>, alarm: bool, recurrence: &str) -> String {
    let mut line = format!("- {}", clean_item_text(text));
    if let Some(at) = at {
        line.push(' ');
        line.push_str(&brulion_markdown::format_reminder_token(at, alarm));
    }
    let rule = recurrence.trim();
    if !rule.is_empty() {
        line.push_str(&format!(" {} {rule}", brulion_markdown::tokens::RECURRENCE));
    }
    line
}

/// Append `block` (one or more lines; continuation lines get a two-space indent under a list
/// item) at the end of `content`, keeping its line endings — `notebook::append_block()`, what the
/// command line and quick capture append with. A trailing empty bullet is replaced instead of kept
/// above the new block; trailing blank lines are dropped. An empty block returns `content`.
pub fn append_block(content: &str, block: &str) -> String {
    static LIST_MARKER: OnceLock<Regex> = OnceLock::new();
    let list_marker = regex(&LIST_MARKER, r"^(?:[-*+]|[0-9]+[.)])[ \t\n\x0B\x0C\r]");
    let cleaned = block.replace('\r', "");
    let mut lines: Vec<&str> = cleaned.split('\n').collect();
    while lines.first().is_some_and(|l| l.trim().is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    if lines.is_empty() {
        return content.to_owned();
    }
    let mut item = lines[0].trim().to_owned();
    let indent = if list_marker.is_match(&item) {
        "  "
    } else {
        ""
    };
    for line in &lines[1..] {
        item.push('\n');
        item.push_str(indent);
        item.push_str(line.trim());
    }
    brulion_notebook::journals::append_block(content, &item)
}

/// The result of parsing quick-add input ("Zadzwonić do Ani jutro o 9 #praca").
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QuickAdd {
    /// The task text with the date phrase removed ("Zadzwonić do Ani #praca").
    pub text: String,
    /// The recognised date (and time); `None` when none / in the past.
    pub when: Option<DateSpec>,
    /// The matched phrase ("jutro o 9"), "" when none.
    pub phrase: String,
    /// The Markdown line to write (`task_line(text, due, reminder)`).
    pub line: String,
    /// There is text to add.
    pub ok: bool,
}

/// Natural-language quick add (TasksView): the input always becomes a task. The first date phrase
/// is taken out of the text — with a time it becomes a ⏰ reminder, without one a 📅 due date —
/// the same convention as the shell's quick capture. Dates before today stay text.
pub fn parse_quick_add(input: &str, now: &Now, week_start: Weekday, locale: UiLocale) -> QuickAdd {
    let mut r = QuickAdd::default();
    let cleaned = clean_item_text(input);
    let mut body = cleaned.clone();
    if let Some(found) = brulion_dates::parse_natural_date(&cleaned, now, week_start, locale) {
        let stripped = brulion_dates::strip_natural_date(&cleaned, &found);
        let stripped = stripped.trim();
        // A date before today is a note about the past; a phrase that is the whole text is the
        // text ("Jutro" as a task name).
        if found.spec.date >= now.datetime.date() && !stripped.is_empty() {
            r.when = Some(found.spec);
            r.phrase = cleaned
                .get(found.start..found.start + found.length)
                .unwrap_or_default()
                .to_owned();
            body = stripped.to_owned();
        }
    }
    r.text = body.trim().to_owned();
    r.ok = !r.text.is_empty();
    if !r.ok {
        return r;
    }
    // With a time the date becomes a ⏰ reminder, else a 📅 due date.
    let timed = r.when.is_some_and(|w| w.has_time());
    r.line = task_line(
        &r.text,
        if timed { None } else { r.when.as_ref() },
        if timed { r.when.as_ref() } else { None },
        false,
    );
    r
}

/// Quote a query value when needed (spaces, quotes, commas): `praca` → `praca`,
/// `do przeczytania` → `"do przeczytania"`.
pub fn query_value(value: &str) -> String {
    let v = value.trim();
    let needs_quotes = v.is_empty()
        || v.chars()
            .any(|c| c.is_whitespace() || matches!(c, ',' | '"' | '„' | '“' | '«'));
    if !needs_quotes {
        return v.to_owned();
    }
    format!("\"{}\"", v.replace('"', "'"))
}

/// Locale-aware, case- and diacritic-insensitive comparison of names (Polish collation).
pub fn compare_names(a: &str, b: &str) -> std::cmp::Ordering {
    brulion_text::compare_names(a, b)
}

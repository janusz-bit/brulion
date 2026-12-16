//! Tool schemas, model capability selection (`serving`), extension helpers, and execution
//! of all notebook & extension tools.

use brulion_plugin_sdk::prelude::*;

use crate::app_tools;
use crate::chat::{DECLINED, LineChanged, MADE, MADE_LINE, Session, TaskChanged, note_changed};
use crate::excerpt::{
    as_reminders, block_change, block_of, cut, hit_context, is_a_conversation, is_conversation,
    is_day, item_lines, line_words, links_to_conversation, loose_query, no_page, other_hit,
    page_name, page_of_ref, pages_for, preview, read_query, reminders_note, repeated_task,
    same_line, squashed, status_char, stems, task_word, without_conversation, without_fields,
};
use crate::i18n::{
    CONTEXT_BYTES, CONTEXT_HITS, Interface, Locale, MAX_DEVICE_RESULT, MAX_REFERENCE, MAX_RESULT,
    field_str, fold, parse_number, val_to_str,
};

// ---- Tool schemas -----------------------------------------------------------------------------

fn read_from_prop() -> Value {
    json!({
        "type": "integer",
        "description": "Start at this character of the page (a result cut short says where to go on); default the start"
    })
}

pub fn base_tools() -> Vec<Value> {
    vec![
        json!({
            "name": "search_notes",
            "description": "Full-text search over every note of the notebook: words in any form, diacritics optional, the best matches first. Returns each match's page, line, an excerpt and the block's ref (for update_block); under the first matches more of their page: a short page whole (a person's page, a day), of a longer one the lines after the match and other lines with the words. Call it first whenever the user asks about something that may be in the notes.",
            "input": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Words to look for" },
                    "limit": { "type": "integer", "description": "At most this many matches (default 15, at most 50)" }
                },
                "required": ["query"]
            }
        }),
        json!({
            "name": "query_notes",
            "description": "Finds tasks, blocks, reminders or pages with a query of Brulion's query language and returns each match's page, status (open, in progress, done, cancelled), dates, text and ref (for update_block). Its result answers the question: answer from it. Queries for the usual questions — overdue: type:tasks status:open due:overdue; due today: type:tasks status:open due:today; due in the coming week: type:tasks status:open due:today..+7d; in progress: type:tasks status:doing; unfinished (not done yet): type:tasks status:open; done this week: type:tasks status:done done:this-week; done in the last 7 days: type:tasks status:done done:-7d..today; open tasks with a tag (#name): type:tasks status:open tag:name; open tasks of a page: type:tasks status:open page:\"Title\"; a task by its words: type:tasks \"its words\"; reminders today: type:reminders remind:today. Filters, separated by spaces, all must hold: type:tasks|blocks|pages|reminders, status:todo|doing|done|cancelled|open|closed|all (open = unfinished: todo and in progress; closed = done and cancelled), tag:name (a #tag), page:\"Title\" (a page's name), path:folder/, words or \"a phrase\", due:/scheduled:/done:/created:/remind: with a date condition (today, tomorrow, 2026-11-20, +7d, -2w, this-week, next-month, today..+7d, <today, overdue, none), sort:due, limit:N.",
            "input": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "The query" }
                },
                "required": ["query"]
            }
        }),
        json!({
            "name": "list_pages",
            "description": "Lists the names of the notebook's pages (daily notes are named by their date), or only of the pages with a tag. Call it to see what pages exist.",
            "input": {
                "type": "object",
                "properties": {
                    "tag": { "type": "string", "description": "Only pages with this tag (without #)" }
                }
            }
        }),
        json!({
            "name": "read_page",
            "description": "Returns the whole Markdown text of a page (a daily note by its date, 2026-11-12). Call it to read what search_notes or query_notes found.",
            "input": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "The page's name, as in [[links]]" }
                },
                "required": ["name"]
            }
        }),
        json!({
            "name": "append_to_journal",
            "description": "Adds Markdown at the end of a day's journal note (today's when no date is given), creating it when needed: items (\"- …\"), tasks (\"- [ ] what to do 📅 YYYY-MM-DD\"), reminders: a task with the time (\"- [ ] what to remember ⏰ YYYY-MM-DD HH:MM\"). The user approves it first. Call it when the user asks to note something down for a day or to be reminded of something.",
            "input": {
                "type": "object",
                "properties": {
                    "markdown": { "type": "string", "description": "What to add (Markdown, usually items)" },
                    "date": { "type": "string", "description": "The day, YYYY-MM-DD (default today)" }
                },
                "required": ["markdown"]
            }
        }),
        json!({
            "name": "append_to_page",
            "description": "Adds Markdown at the end of a page that exists: a page or list the user names (shopping, a reading list, a project). Refused for a page that does not exist: a new page is write_page. The user approves it first. Prefer it to write_page for adding to a page.",
            "input": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "The page's name" },
                    "markdown": { "type": "string", "description": "What to add (Markdown)" }
                },
                "required": ["name", "markdown"]
            }
        }),
        json!({
            "name": "write_page",
            "description": "Creates a page, or replaces the whole text of an existing one (read it first: what is not in the new text is lost). The user approves it first. Use it for new pages or when the user asks to rewrite a page.",
            "input": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "The page's name" },
                    "content": { "type": "string", "description": "The page's whole Markdown text" }
                },
                "required": ["name", "content"]
            }
        }),
        json!({
            "name": "update_block",
            "description": "Changes one block's first line (the text after its marker and checkbox; its dates and id kept) and/or a task's status, by the block's ref from search_notes or query_notes. The user approves it first. Refused when the line changed since it was read: search again then.",
            "input": {
                "type": "object",
                "properties": {
                    "ref": { "type": "string", "description": "The block's ref" },
                    "text": { "type": "string", "description": "The new text of its first line, without the list marker and checkbox; leave it out to change only the status" },
                    "status": { "type": "string", "enum": ["todo", "doing", "done", "cancelled"], "description": "A task's new status" }
                },
                "required": ["ref"]
            }
        }),
        json!({
            "name": "look_at_picture",
            "description": "Looks at a picture of the notebook — a photo, a scan, a screenshot, embedded in notes as ![[name.jpg]] — and answers a question about it: what it shows, the text written on it. Returns the answer as text. Call it when the user asks about a picture, or when a picture in a note may hold what they ask about.",
            "input": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "The picture's file name, as in ![[name.jpg]]" },
                    "question": { "type": "string", "description": "What to find out about it (default: what it shows and the text on it)" }
                },
                "required": ["name"]
            }
        }),
        json!({
            "name": "extension_reference",
            "description": "Brulion's reference for writing extensions: Luau code on a page tagged #extension that adds palette commands, views and hooks through the API table b. Without a section it lists the sections; ask for the ones you need by words of their heading (\"Quick start\", \"The API\", \"Commands\", \"Views\", \"Hooks\", \"Questions\", \"Recipes\", \"Errors\", \"Extensions in the notebook\"). Read it before you write an extension: never guess the functions of b.",
            "input": {
                "type": "object",
                "properties": {
                    "section": { "type": "string", "description": "Words of a section's heading; none: the list of sections" }
                }
            }
        }),
        json!({
            "name": "check_extension",
            "description": "Loads the whole Markdown text of an extension page in a sandbox, as the app would load it, and writes nothing: whether it loads, an error with the page's line, the commands, views and hooks it registers. Call it before write_extension and fix what it reports.",
            "input": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "The page's name (title)" },
                    "content": { "type": "string", "description": "The page's whole Markdown text" }
                },
                "required": ["name", "content"]
            }
        }),
        json!({
            "name": "write_extension",
            "description": "Creates or replaces an extension page with its whole Markdown text: frontmatter with tags: [extension] (permissions: [write] or [ai] only when the code needs them; description: one line), a sentence on what it does, the code in ```luau blocks. It is checked first and refused when it does not load. A new page goes to the folder Extensions/ unless the name has a folder. The user approves the write, and the app runs the code only after they press Run on the page: tell them so, and what the extension does.",
            "input": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "The page's name (title)" },
                    "content": { "type": "string", "description": "The page's whole Markdown text" }
                },
                "required": ["name", "content"]
            }
        }),
    ]
}

pub fn app_tool_defs() -> Vec<Value> {
    vec![
        json!({
            "name": "app_settings",
            "description": "Lists the app's settings that may be changed, with their values: the theme (theme: light, dark or system; accent; density; fontScale; uiFont …), the layout, the editor (fonts, width, line spacing, focus and reading modes …), the built-in extensions, reminders; and the open notebook's own (journal folder and file names, templates, the week's first day, its theme page). Each line: key = value — its label (group, kind), the values it takes. Give words to narrow it (\"theme\", \"font\", \"journal\"). Call it before change_setting.",
            "input": {
                "type": "object",
                "properties": {
                    "words": { "type": "string", "description": "Words of the setting's key, label or group; none: all of them" }
                }
            }
        }),
        json!({
            "name": "change_setting",
            "description": "Changes one setting of the app (a key app_settings listed) to a value it takes: a choice one of its options, a toggle true or false, a number within its range, a colour \"#rrggbb\", a list of its options. Applied at once — a device's setting on this device, the notebook's for every device of the notebook. The user approves it first.",
            "input": {
                "type": "object",
                "properties": {
                    "key": { "type": "string", "description": "The setting's key, as app_settings gives it" },
                    "value": { "type": "string", "description": "Its new value (true / false for a toggle, a number, a colour, one of its options; a list as values separated by commas)" }
                },
                "required": ["key", "value"]
            }
        }),
        json!({
            "name": "app_commands",
            "description": "Lists the commands of the app's command palette whose id or title has the words given: their id, title and shortcut — opening a view (calendar, tasks, graph …), switching the theme, the side panel, focus mode, and the extensions' commands. Call it before run_app_command.",
            "input": {
                "type": "object",
                "properties": {
                    "words": { "type": "string", "description": "Words of the command's title or id" }
                },
                "required": ["words"]
            }
        }),
        json!({
            "name": "run_app_command",
            "description": "Runs one command of the app's command palette by its id (from app_commands), as the palette runs it, once this answer is written. The user approves it first.",
            "input": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "The command's id" }
                },
                "required": ["id"]
            }
        }),
        json!({
            "name": "set_theme",
            "description": "Makes a theme of the app — colours, corner radii, spacing, fonts — as a theme page of the notebook and picks it for the notebook (Settings → Appearance → Themes lists it; it syncs with the notebook). Tokens: the surfaces bg, bgElevated, bgSunken, bgHover, bgSelected; text fg, fgMuted, fgFaint; lines border, borderSubtle; accent, accentText, accentBg, primary, link, tagBg, tagFg; danger, warning, success, info; selection, mark, focusRing; the radii radiusSm (0–24), radius (0–32), radiusLg (0–40); space (3–6); the fonts fontUi, fontSans, fontSerif, fontMono (a family on the device). Colours as \"#rrggbb\". Tokens for one mode only go in light or dark. The user approves it first; an unknown token or a wrong value is refused with what is wrong.",
            "input": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "The theme's name (its page's title)" },
                    "tokens": { "type": "object", "description": "Tokens for both modes: {\"accent\": \"#1f8a80\", \"radius\": 9}" },
                    "light": { "type": "object", "description": "Tokens of the light mode only: {\"bg\": \"#f4ecd8\", \"fg\": \"#3b2f20\"}" },
                    "dark": { "type": "object", "description": "Tokens of the dark mode only: {\"bg\": \"#14110c\"}" },
                    "description": { "type": "string", "description": "One sentence on the theme" }
                },
                "required": ["name"]
            }
        }),
        json!({
            "name": "add_button",
            "description": "Adds a button to the app's UI that runs one of the app's commands (an id from app_commands) or opens a page: written as a small extension, which shows the button once the user presses Run on its page (tell them). Places: toolbar (the top bar; on phones the More menu), sidebar, statusbar, pageMenu, tabMenu, bottomNav (the phone's bottom navigation). The user approves it first.",
            "input": {
                "type": "object",
                "properties": {
                    "label": { "type": "string", "description": "The button's name (its tooltip too)" },
                    "place": { "type": "string", "enum": ["toolbar", "sidebar", "statusbar", "pageMenu", "tabMenu", "bottomNav"], "description": "Where it goes (default toolbar)" },
                    "icon": { "type": "string", "description": "One of the app's icons: star, sun, moon, calendar, timer, bookmark, zap, palette, sparkles, house, list-todo, notebook-pen … (default star)" },
                    "command": { "type": "string", "description": "The id of an app command it runs (from app_commands)" },
                    "page": { "type": "string", "description": "Or the page it opens (made when missing)" }
                },
                "required": ["label"]
            }
        }),
        json!({
            "name": "notify_user",
            "description": "Shows the user a notification on this device (a system notification, or a message in the app while it is in front). Only when the user asked to be told of something, or in a scheduled conversation when something needs them; the answer itself already notifies them, so never notify just to say the answer is ready. Changes nothing, needs no approval; the app may refuse it (notifications turned off, too many).",
            "input": {
                "type": "object",
                "properties": {
                    "text": { "type": "string", "description": "What it says: one or two short sentences" },
                    "title": { "type": "string", "description": "Its title, a few words (default the assistant's name)" },
                    "page": { "type": "string", "description": "A page a tap on it opens (its name, as [[links]] name it)" }
                },
                "required": ["text"]
            }
        }),
    ]
}

fn with_paging(mut tools: Vec<Value>) -> Vec<Value> {
    for tool in &mut tools {
        if tool.get("name").and_then(Value::as_str) == Some("read_page")
            && let Some(props) = tool
                .get_mut("input")
                .and_then(|v| v.get_mut("properties"))
                .and_then(Value::as_object_mut)
        {
            props.insert("from".into(), read_from_prop());
        }
    }
    tools
}

fn compact_tools() -> Vec<Value> {
    vec![
        json!({
            "name": "search_notes",
            "description": "Full-text search of every note: words in any form. Returns matching lines with their page and ref (for update_block), and more of the first pages. Call it first for any question about the notes.",
            "input": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Words to look for" }
                },
                "required": ["query"]
            }
        }),
        json!({
            "name": "query_notes",
            "description": "Finds tasks and reminders with a query; returns each one's page, status, dates, text and ref. Queries: overdue: type:tasks status:open due:overdue; due in the coming week: type:tasks status:open due:today..+7d; in progress: type:tasks status:doing; unfinished: type:tasks status:open; done this week: type:tasks status:done done:this-week; with a tag: type:tasks status:open tag:name; of a page: type:tasks status:open page:\"Title\"; a task by its words: type:tasks \"its words\"; reminders today: type:reminders remind:today.",
            "input": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "The query" }
                },
                "required": ["query"]
            }
        }),
        json!({
            "name": "read_page",
            "description": "Returns a page's Markdown text (a day by its date, 2026-11-12).",
            "input": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "The page's name, as in [[links]]" },
                    "from": read_from_prop()
                },
                "required": ["name"]
            }
        }),
        json!({
            "name": "append_to_journal",
            "description": "Adds Markdown to a day's journal note (today's by default): items \"- …\", tasks \"- [ ] … 📅 YYYY-MM-DD\", reminders \"- [ ] … ⏰ YYYY-MM-DD HH:MM\". The user approves it.",
            "input": {
                "type": "object",
                "properties": {
                    "markdown": { "type": "string", "description": "What to add (Markdown)" },
                    "date": { "type": "string", "description": "The day, YYYY-MM-DD (default today)" }
                },
                "required": ["markdown"]
            }
        }),
        json!({
            "name": "append_to_page",
            "description": "Adds Markdown at the end of a page that exists: a page or list the user names. The user approves it.",
            "input": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "The page's name" },
                    "markdown": { "type": "string", "description": "What to add (Markdown)" }
                },
                "required": ["name", "markdown"]
            }
        }),
        json!({
            "name": "update_block",
            "description": "Changes a task's status and/or its line's text, by its ref from search_notes or query_notes. The user approves it.",
            "input": {
                "type": "object",
                "properties": {
                    "ref": { "type": "string", "description": "The block's ref" },
                    "text": { "type": "string", "description": "The line's new text, without its marker and checkbox; leave it out to change only the status" },
                    "status": { "type": "string", "enum": ["todo", "doing", "done", "cancelled"], "description": "A task's new status" }
                },
                "required": ["ref"]
            }
        }),
        json!({
            "name": "write_page",
            "description": "Creates a new page with its whole Markdown text. The user approves it.",
            "input": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "The page's name" },
                    "content": { "type": "string", "description": "The page's Markdown text" }
                },
                "required": ["name", "content"]
            }
        }),
        json!({
            "name": "look_at_picture",
            "description": "Looks at a picture of the notes (![[name.jpg]]) and answers a question about it: what it shows, the text on it.",
            "input": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "The picture's file name, as in ![[name.jpg]]" },
                    "question": { "type": "string", "description": "What to find out about it" }
                },
                "required": ["name"]
            }
        }),
    ]
}

pub fn is_app_tool(name: &str) -> bool {
    matches!(
        name,
        "app_settings"
            | "change_setting"
            | "app_commands"
            | "run_app_command"
            | "set_theme"
            | "add_button"
            | "notify_user"
    )
}

pub fn is_reading_tool(name: &str) -> bool {
    matches!(
        name,
        "search_notes"
            | "query_notes"
            | "list_pages"
            | "read_page"
            | "look_at_picture"
            | "extension_reference"
            | "app_settings"
            | "app_commands"
            | "notify_user"
    )
}

pub fn is_changing_tool(name: &str) -> bool {
    matches!(
        name,
        "append_to_journal"
            | "append_to_page"
            | "write_page"
            | "update_block"
            | "write_extension"
            | "change_setting"
            | "run_app_command"
            | "set_theme"
            | "add_button"
    )
}

pub struct Serving {
    pub tools: Vec<Value>,
    pub system: String,
    pub result_limit: usize,
    pub reference_limit: usize,
    pub paged: bool,
}

pub fn serving(app_tools: bool, loc: &Locale) -> Serving {
    let model = brulion::ai_model().ok().flatten();
    let on_device = model
        .as_ref()
        .and_then(|m| m.get("onDevice"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let trained = model
        .as_ref()
        .and_then(|m| m.get("trained"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let small = model
        .as_ref()
        .and_then(|m| m.get("small"))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if model.is_none() || !on_device || trained {
        if app_tools && (model.is_none() || !on_device) {
            let mut tools = base_tools();
            tools.extend(app_tool_defs());
            return Serving {
                tools,
                system: format!("{}{}", loc.w.system, loc.wa.rules),
                result_limit: MAX_RESULT,
                reference_limit: MAX_REFERENCE,
                paged: false,
            };
        }
        return Serving {
            tools: base_tools(),
            system: loc.w.system.to_string(),
            result_limit: MAX_RESULT,
            reference_limit: MAX_REFERENCE,
            paged: false,
        };
    }

    let fewer_tools = brulion::setting("fewerTools")
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if small && fewer_tools {
        return Serving {
            tools: compact_tools(),
            system: loc.w.system_short.to_string(),
            result_limit: MAX_DEVICE_RESULT,
            reference_limit: MAX_DEVICE_RESULT,
            paged: true,
        };
    }

    Serving {
        tools: with_paging(base_tools()),
        system: loc.w.system.to_string(),
        result_limit: MAX_DEVICE_RESULT,
        reference_limit: MAX_RESULT,
        paged: true,
    }
}

// ---- Confirmation helper ----------------------------------------------------------------------

pub fn confirm(session: &mut Session, what: &str, t: &Interface) -> Result<bool, String> {
    if session.all {
        return Ok(true);
    }
    let options = vec![t.yes.to_string(), t.yes_all.to_string(), t.no.to_string()];
    let choice = brulion::choose(what, &options)?;
    if choice.as_deref() == Some(t.yes_all) {
        session.all = true;
    }
    Ok(choice.as_deref() == Some(t.yes) || choice.as_deref() == Some(t.yes_all))
}

// ---- Extension helpers ------------------------------------------------------------------------

struct Heading {
    level: usize,
    title: String,
    line: usize,
}

fn reference_text(cache: &mut Option<String>) -> &str {
    if cache.is_none() {
        let text = brulion::data("reference")
            .ok()
            .map(|v| val_to_str(&v))
            .unwrap_or_default();
        *cache = Some(text);
    }
    cache.as_deref().unwrap_or("")
}

fn parse_fence_run(line: &str) -> Option<(&str, &str)> {
    let first = line.as_bytes().first().copied()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let count = line.bytes().take_while(|&b| b == first).count();
    if count >= 3 {
        Some((&line[..count], &line[count..]))
    } else {
        None
    }
}

pub fn reference(cache: &mut Option<String>, section: &str) -> (String, bool) {
    let text = reference_text(cache);
    if text.is_empty() {
        return ("The reference is not available.".into(), true);
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let mut heads: Vec<Heading> = Vec::new();
    let mut fence: Option<&str> = None;

    for (i, &line) in lines.iter().enumerate() {
        if let Some((run, rest)) = parse_fence_run(line) {
            if fence.is_none() && !(run.starts_with('`') && rest.contains('`')) {
                fence = Some(run);
                continue;
            } else if let Some(f) = fence
                && run.as_bytes()[0] == f.as_bytes()[0]
                && run.len() >= f.len()
                && rest.trim().is_empty()
            {
                fence = None;
                continue;
            }
        }
        if fence.is_none() {
            let hashes = line.bytes().take_while(|&b| b == b'#').count();
            if (2..=3).contains(&hashes)
                && line.as_bytes().get(hashes) == Some(&b' ')
                && line.len() > hashes + 1
            {
                heads.push(Heading {
                    level: hashes,
                    title: line[hashes + 1..].to_string(),
                    line: i,
                });
            }
        }
    }

    let wanted = fold(section);
    if wanted.is_empty() {
        let mut names = Vec::with_capacity(heads.len());
        for h in &heads {
            let indent = "  ".repeat(h.level.saturating_sub(2));
            names.push(format!("{indent}- {}", h.title));
        }
        return (
            format!(
                "Sections of the reference (ask for one by words of its heading):\n{}",
                names.join("\n")
            ),
            false,
        );
    }

    let mut parts = Vec::new();
    let mut k = 0;
    while k < heads.len() {
        let h = &heads[k];
        if fold(&h.title).contains(&wanted) {
            let mut n = k + 1;
            while n < heads.len() && heads[n].level > h.level {
                n += 1;
            }
            let finish = if n < heads.len() {
                heads[n].line
            } else {
                lines.len()
            };
            parts.push(lines[h.line..finish].join("\n"));
            k = n;
        } else {
            k += 1;
        }
    }
    if parts.is_empty() {
        return (
            format!(
                "No section has \"{section}\" in its heading: call extension_reference without a section for the list."
            ),
            true,
        );
    }
    (parts.join("\n\n"), false)
}

pub fn check_report(r: &Value) -> (String, bool) {
    let ok = r.get("ok").and_then(Value::as_bool).unwrap_or(false);
    if !ok {
        let where_s = match r.get("line") {
            Some(v) if !v.is_null() && *v != Value::Bool(false) => {
                format!(" (line {} of the page)", val_to_str(v))
            }
            _ => String::new(),
        };
        return (
            format!("It does not load{where_s}: {}", field_str(r, "error")),
            true,
        );
    }

    let mut parts = Vec::new();
    if let Some(cmds) = r.get("commands").and_then(Value::as_array) {
        for c in cmds {
            let name = field_str(c, "name");
            let label = field_str(c, "label");
            if label != name {
                parts.push(format!("command {name} \"{label}\""));
            } else {
                parts.push(format!("command {name}"));
            }
        }
    }
    if let Some(views) = r.get("views").and_then(Value::as_array) {
        for v in views {
            let name = field_str(v, "name");
            let label = field_str(v, "label");
            if !label.is_empty() {
                parts.push(format!("view {name} \"{label}\""));
            } else {
                parts.push(format!("view {name} (not in the palette)"));
            }
        }
    }
    if let Some(hooks) = r.get("hooks").and_then(Value::as_array) {
        for event in hooks {
            parts.push(format!("hook {}", val_to_str(event)));
        }
    }

    let mut text = format!(
        "It loads and registers {}.",
        if parts.is_empty() {
            "nothing".to_string()
        } else {
            parts.join(", ")
        }
    );

    if let Some(perms) = r.get("permissions").and_then(Value::as_array)
        && !perms.is_empty()
    {
        let ps: Vec<String> = perms.iter().map(val_to_str).collect();
        text.push_str(" Permissions: ");
        text.push_str(&ps.join(", "));
        text.push('.');
    }
    if let Some(probs) = r.get("problems").and_then(Value::as_array)
        && !probs.is_empty()
    {
        let ps: Vec<String> = probs.iter().map(val_to_str).collect();
        text.push_str(" Problems: ");
        text.push_str(&ps.join("; "));
        text.push('.');
    }
    let has_writes = match r.get("writes") {
        Some(Value::Bool(b)) => *b,
        Some(Value::Array(arr)) => !arr.is_empty(),
        Some(Value::Null) | None => false,
        _ => true,
    };
    if has_writes {
        text.push_str(" Its top-level code writes to notes each time it loads (every save): do that in a command or a hook instead.");
    }
    if let Some(printed) = r.get("printed").and_then(Value::as_array)
        && !printed.is_empty()
    {
        let ps: Vec<String> = printed.iter().map(val_to_str).collect();
        text.push_str(" It printed: ");
        text.push_str(&cut(&ps.join(" | "), 400));
    }
    if let Some(types) = r.get("types").and_then(Value::as_array)
        && !types.is_empty()
    {
        let warnings: Vec<String> = types
            .iter()
            .take(5)
            .map(|t| format!("line {}: {}", field_str(t, "line"), field_str(t, "message")))
            .collect();
        text.push_str(" Type check: ");
        text.push_str(&warnings.join("; "));
        if types.len() > 5 {
            text.push_str(" …");
        }
        text.push_str(". Fix them.");
    }
    (text, false)
}

pub fn is_extension_page(page: &str) -> bool {
    let Some(info) = brulion::page(page).ok().flatten() else {
        return false;
    };
    info.get("tags")
        .and_then(Value::as_array)
        .is_some_and(|tags| {
            tags.iter()
                .any(|t| matches!(t.as_str(), Some("extension" | "rozszerzenie")))
        })
}

// ---- Tool dispatch ----------------------------------------------------------------------------

/// `search_notes`' `limit`: a number (or numeric string) clamped to 1..=50, 15 when absent or not
/// a finite number. `f64 as isize` saturates, so huge values clamp to 50 and tiny ones to 1.
fn search_limit(input: &Value) -> usize {
    input
        .get("limit")
        .and_then(parse_number)
        .map(|n| (n as isize).clamp(1, 50) as usize)
        .unwrap_or(15)
}

pub fn run_tool(
    session: &mut Session,
    reference_cache: &mut Option<String>,
    loc: &Locale,
    name: &str,
    input: &Value,
) -> Result<(String, bool), String> {
    let empty_obj = json!({});
    let input = if input.is_object() { input } else { &empty_obj };

    match name {
        "search_notes" => {
            let query_raw = field_str(input, "query");
            let query = query_raw.trim();
            if query.is_empty() {
                return Ok(("No query given.".into(), true));
            }
            let limit = search_limit(input);
            let _ = brulion::status(&loc.t.format_searching(query));
            let words = stems(query);
            let raw_hits = brulion::search(query, Some(limit + 2)).unwrap_or_default();
            let mut hits = Vec::new();
            for hit in raw_hits {
                if hits.len() >= limit {
                    break;
                }
                let has_ref = hit.get("ref").is_some_and(|v| !v.is_null());
                let ref_s = field_str(&hit, "ref");
                let page_s = field_str(&hit, "page");
                if is_conversation(session, &ref_s)
                    || (!has_ref && is_conversation(session, &page_s))
                {
                    continue;
                }
                if links_to_conversation(session, &hit) {
                    if let Some(other) = other_hit(session, &hit, &words) {
                        hits.push(other);
                    }
                } else {
                    hits.push(hit);
                }
            }
            if hits.is_empty() {
                return Ok((format!("Nothing found for \"{query}\"."), false));
            }
            let mut shown = Vec::with_capacity(hits.len());
            let mut budget = CONTEXT_BYTES;
            for (i, hit) in hits.iter().enumerate() {
                let mut line = item_lines(std::slice::from_ref(hit));
                if i < CONTEXT_HITS
                    && let Some(more) = hit_context(session, hit, &words)
                    && more.len() < budget
                {
                    line.push('\n');
                    line.push_str(&more);
                    budget -= more.len() + 1;
                }
                shown.push(line);
            }
            Ok((shown.join("\n"), false))
        }
        "query_notes" => {
            let raw_q = field_str(input, "query");
            let (mut asked, mut notes, missing) = read_query(raw_q.trim());
            let _ = brulion::status(&loc.t.format_querying(&asked));
            let mut res = brulion::query(&asked, Some(60), None);
            let empty_or_err = match &res {
                Err(_) => true,
                Ok(v) => {
                    let items = v
                        .get("items")
                        .and_then(Value::as_array)
                        .map(Vec::as_slice)
                        .unwrap_or(&[]);
                    without_conversation(session, items).is_empty()
                }
            };
            if empty_or_err {
                let (loose, read) = loose_query(&asked);
                if let Some(loose_q) = loose
                    && let Ok(other) = brulion::query(&loose_q, Some(60), None)
                {
                    let other_items = other
                        .get("items")
                        .and_then(Value::as_array)
                        .map(Vec::as_slice)
                        .unwrap_or(&[]);
                    if !without_conversation(session, other_items).is_empty() {
                        asked = loose_q;
                        res = Ok(other);
                        notes.extend(read);
                    }
                }
            }
            let result = match res {
                Ok(v) => v,
                Err(e) => return Ok((e, true)),
            };
            let raw_items = result
                .get("items")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let items = without_conversation(session, raw_items);
            let raw_total = result
                .get("total")
                .and_then(parse_number)
                .map(|n| n as usize)
                .unwrap_or(items.len());
            let total = raw_total.saturating_sub(raw_items.len() - items.len());
            let said = if notes.is_empty() {
                String::new()
            } else {
                format!("({}.)\n", notes.join("; "))
            };
            if items.is_empty() {
                let why = if let Some(m) = missing.first() {
                    format!("{} ", no_page(session, m))
                } else {
                    String::new()
                };
                return Ok((format!("{said}{why}Nothing matches \"{asked}\"."), false));
            }
            let match_word = if total == 1 { "match" } else { "matches" };
            let first_part = if total > items.len() {
                format!(", the first {}", items.len())
            } else {
                String::new()
            };
            Ok((
                format!(
                    "{said}{total} {match_word} of \"{asked}\"{first_part}:\n{}",
                    item_lines(&items)
                ),
                false,
            ))
        }
        "list_pages" => {
            let tag_raw = field_str(input, "tag");
            let tag = tag_raw.trim();
            let _ = brulion::status(loc.t.listing);
            let filter = if tag.is_empty() {
                None
            } else {
                Some(json!({ "tag": tag }))
            };
            let pages: Vec<String> = brulion::pages(filter)
                .unwrap_or_default()
                .into_iter()
                .filter(|p| !is_conversation(session, p))
                .collect();
            if pages.is_empty() {
                return Ok(("No pages.".into(), false));
            }
            let shown_len = pages.len().min(400);
            let shown = &pages[..shown_len];
            let more = if pages.len() > shown_len {
                format!("\n… and {} more", pages.len() - shown_len)
            } else {
                String::new()
            };
            Ok((
                format!("{} pages: {}{more}", pages.len(), shown.join("; ")),
                false,
            ))
        }
        "read_page" => {
            let name_raw = field_str(input, "name");
            let name_trimmed = name_raw.trim();
            if is_conversation(session, name_trimmed) {
                return Ok((
                    "That page is this conversation itself: its messages are the ones above. Look in the other notes.".into(),
                    true,
                ));
            }
            let _ = brulion::status(&loc.t.format_reading(name_trimmed));
            let Some(mut text) = brulion::read(&name_raw).ok().flatten() else {
                return Ok((format!("No page named \"{name_raw}\"."), true));
            };
            let from = input
                .get("from")
                .and_then(parse_number)
                .map(|n| n.floor().max(0.0) as usize)
                .unwrap_or(0);
            if from > 0 {
                match text.char_indices().nth(from) {
                    Some((byte_idx, _)) => {
                        text = text[byte_idx..].to_string();
                    }
                    None => {
                        return Ok((
                            format!(
                                "The page has {} characters: nothing from {from} on.",
                                text.chars().count()
                            ),
                            true,
                        ));
                    }
                }
            }
            Ok((
                if text.is_empty() {
                    "(The page is empty.)".into()
                } else {
                    text
                },
                false,
            ))
        }
        "append_to_journal" => {
            let md_raw = field_str(input, "markdown");
            let mut markdown = md_raw.trim().to_string();
            let date_raw = field_str(input, "date");
            let date = if date_raw.trim().is_empty() {
                brulion::today()?
            } else {
                date_raw.trim().to_string()
            };
            if markdown.is_empty() {
                return Ok(("Nothing to add.".into(), true));
            }
            if let Some(task) = repeated_task(session, &markdown) {
                return Ok((
                    format!(
                        "Not added: this is the task changed above in [[{}]] (\"{}\"), whose line says it already. Tell the user what you changed.",
                        task.page, task.text
                    ),
                    true,
                ));
            }
            let (rewritten, reminders) = as_reminders(session, &markdown);
            markdown = rewritten;
            let what = loc.t.format_append_day(&date, &preview(&markdown, loc.t));
            if !confirm(session, &what, loc.t)? {
                return Ok((DECLINED.into(), true));
            }
            if let Err(err) = brulion::append_to_journal(&date, &markdown) {
                return Ok((err, true));
            }
            note_changed(session, &date);
            Ok((
                format!(
                    "Added to the journal of {date}.{}",
                    reminders_note(&reminders)
                ),
                false,
            ))
        }
        "append_to_page" => {
            let page = page_name(&field_str(input, "name"));
            let md_raw = field_str(input, "markdown");
            let mut markdown = md_raw.trim().to_string();
            if page.is_empty() || markdown.is_empty() {
                return Ok(("A page's name and what to add are needed.".into(), true));
            }
            if is_day(&page) {
                let said = if brulion::page(&page).ok().flatten().is_none() {
                    format!("{} ", no_page(session, &page))
                } else {
                    String::new()
                };
                return Ok((
                    format!("{said}A day's journal is append_to_journal's, with its date."),
                    true,
                ));
            }
            if is_a_conversation(session, &page) {
                return Ok((
                    format!(
                        "[[{page}]] is a conversation with the AI, not a page to add to{}.",
                        pages_for(session, &page)
                    ),
                    true,
                ));
            }
            if brulion::page(&page).ok().flatten().is_none() {
                return Ok((
                    format!(
                        "{} append_to_page adds to a page that exists: when the user meant one of them, add to it; otherwise ask the user which page.",
                        no_page(session, &page)
                    ),
                    true,
                ));
            }
            let (rewritten, reminders) = as_reminders(session, &markdown);
            markdown = rewritten;
            let what = loc.t.format_append_page(&page, &preview(&markdown, loc.t));
            if !confirm(session, &what, loc.t)? {
                return Ok((DECLINED.into(), true));
            }
            let before = brulion::read(&page).ok().flatten().unwrap_or_default();
            let next_content = append_text_preserving_eol(&before, &markdown);
            if let Err(err) = brulion::write(&page, &next_content) {
                return Ok((err, true));
            }
            note_changed(session, &page);
            Ok((
                format!("Added to [[{page}]].{}", reminders_note(&reminders)),
                false,
            ))
        }
        "write_page" => {
            let page_raw = field_str(input, "name");
            let page = page_raw.trim();
            let content = field_str(input, "content");
            if page.is_empty() {
                return Ok(("A page's name is needed.".into(), true));
            }
            let before = brulion::read(page).ok().flatten();
            let what = match &before {
                None => loc.t.format_create_page(page, &preview(&content, loc.t)),
                Some(b) => {
                    loc.t
                        .format_replace_page(page, b.chars().count(), &preview(&content, loc.t))
                }
            };
            if !confirm(session, &what, loc.t)? {
                return Ok((DECLINED.into(), true));
            }
            if let Err(err) = brulion::write(page, &content) {
                return Ok((err, true));
            }
            note_changed(session, page);
            let verb = if before.is_none() {
                "Created"
            } else {
                "Rewrote"
            };
            Ok((format!("{verb} [[{page}]]."), false))
        }
        "update_block" => {
            let ref_raw = field_str(input, "ref");
            let reference = ref_raw.trim();
            if reference.is_empty() {
                return Ok(("A block's ref is needed.".into(), true));
            }
            if let Some(st_v) = input.get("status")
                && !st_v.is_null()
            {
                let st_s = val_to_str(st_v);
                if status_char(&st_s).is_none() {
                    return Ok((format!("Unknown status \"{st_s}\"."), true));
                }
            }
            let (mut text, status) = block_change(input);
            let asked = format!("{}\0{}", squashed(&text), status.unwrap_or(""));
            let (rewritten, reminders) = as_reminders(session, &text);
            text = rewritten;

            let current = block_of(reference);
            if text.trim().is_empty() {
                if status.is_none() {
                    return Ok((
                        "Nothing to change: give the line's new text, a status, or both.".into(),
                        true,
                    ));
                }
                let Some(ref cur) = current else {
                    return Ok((
                        format!(
                            "stale: the block changed since it was read ({reference}): search again."
                        ),
                        true,
                    ));
                };
                text = field_str(cur, "text");
            }

            let current_task: Option<String> = current.as_ref().and_then(|cur| {
                cur.get("task")
                    .filter(|v| !v.is_null())
                    .map(val_to_str)
                    .filter(|s| !s.is_empty())
                    .map(|s| if s == "X" { "x".into() } else { s })
            });
            let current_text = current
                .as_ref()
                .map(|c| field_str(c, "text"))
                .unwrap_or_default();

            if current.is_some()
                && same_line(&text, &current_text)
                && (status.is_none() || status == current_task.as_deref())
            {
                let box_prefix = match current_task.as_deref() {
                    Some(t) => format!("[{t}] "),
                    None => String::new(),
                };
                if let Some(own) = session.lines.get(reference) {
                    session.again = true;
                    if own.asked == asked {
                        return Ok((MADE.replace("%s", &own.result), false));
                    }
                    return Ok((
                        MADE_LINE.replacen("%s", &own.result, 1).replacen(
                            "%s",
                            &format!("{box_prefix}{current_text}"),
                            1,
                        ),
                        false,
                    ));
                }
                session.already = true;
                let kind = match current_task.as_deref() {
                    Some(t) => format!(" ({})", task_word(t)),
                    None => String::new(),
                };
                let reads = format!("the line already reads \"{box_prefix}{current_text}\"{kind}");
                if matches!(status, Some("x" | "-")) {
                    return Ok((
                        format!(
                            "Not changed: {reads}, the status given. Tell the user it is so already."
                        ),
                        true,
                    ));
                } else if status.is_some() {
                    return Ok((
                        format!(
                            "Not changed: {reads}, the status given, and the text is the line's own. If that status is all the user asked for, tell them it is so already; to move the task, give its text with the new date (📅 YYYY-MM-DD)."
                        ),
                        true,
                    ));
                } else if current_task.is_some() {
                    return Ok((
                        format!(
                            "Not changed: the call gives no status, and its text is the line's own: {reads}. To change the task, give what changes: its status (todo, doing, done, cancelled), or its text with the new date (📅 YYYY-MM-DD)."
                        ),
                        true,
                    ));
                }
                return Ok((
                    format!(
                        "Not changed: the call's text is the line's own: {reads}. To change it, give its new text."
                    ),
                    true,
                ));
            }

            let page = page_of_ref(reference);
            let shown = match status {
                Some(st) => format!("[{st}] {text}"),
                None => text.clone(),
            };
            let what = loc.t.format_change_block(&page, &preview(&shown, loc.t));
            if !confirm(session, &what, loc.t)? {
                return Ok((DECLINED.into(), true));
            }
            let new_ref = match brulion::replace_block(reference, &text, status) {
                Ok(r) => r,
                Err(err) => return Ok((err, true)),
            };
            note_changed(session, &page);
            if current_task.is_some() && current.is_some() {
                let before_words = line_words(&current_text);
                for (i, said) in [current_text.as_str(), text.as_str()]
                    .into_iter()
                    .enumerate()
                {
                    let words = line_words(said);
                    if !words.is_empty() && (i == 0 || words != before_words) {
                        session.tasks.push(TaskChanged {
                            page: page.clone(),
                            text: without_fields(said).trim().to_string(),
                            words,
                        });
                    }
                }
            }
            let changed = format!(
                "Changed; its ref is now {new_ref}.{}",
                reminders_note(&reminders)
            );
            session.lines.insert(
                new_ref,
                LineChanged {
                    result: changed.clone(),
                    asked,
                },
            );
            Ok((changed, false))
        }
        "look_at_picture" => {
            let raw = field_str(input, "name");
            let s = raw.trim();
            let s = s
                .strip_prefix("![[")
                .or_else(|| s.strip_prefix("[["))
                .unwrap_or(s);
            let s = s.strip_suffix("]]").unwrap_or(s);
            let s = s.split('|').next().unwrap_or(s);
            let picture = s.trim();
            if picture.is_empty() {
                return Ok(("A picture's name is needed.".into(), true));
            }
            let q_raw = field_str(input, "question");
            let question = if q_raw.trim().is_empty() {
                loc.w.look_ask
            } else {
                q_raw.trim()
            };
            let _ = brulion::status(&loc.t.format_looking(picture));
            match brulion::ai(json!({
                "prompt": question,
                "images": [picture],
                "maxTokens": 1500,
                "effort": "low"
            })) {
                Err(err) => Ok((err, true)),
                Ok((seen, _)) => {
                    let trimmed = seen.trim();
                    Ok((
                        if trimmed.is_empty() {
                            "(The model said nothing about the picture.)".into()
                        } else {
                            trimmed.to_string()
                        },
                        false,
                    ))
                }
            }
        }
        "extension_reference" => {
            let _ = brulion::status(loc.t.referencing);
            let sec = field_str(input, "section");
            Ok(reference(reference_cache, sec.trim()))
        }
        "check_extension" => {
            let page_raw = field_str(input, "name");
            let page = page_raw.trim();
            if page.is_empty() {
                return Ok(("A page's name is needed.".into(), true));
            }
            let _ = brulion::status(&loc.t.format_checking(page));
            let content = field_str(input, "content");
            let report = brulion::check_extension(page, &content)?;
            Ok(check_report(&report))
        }
        "write_extension" => {
            let page_raw = field_str(input, "name");
            let mut page = page_raw.trim().to_string();
            let content = field_str(input, "content");
            if page.is_empty() || content.trim().is_empty() {
                return Ok(("A page's name and its whole text are needed.".into(), true));
            }
            let before = brulion::read(&page).ok().flatten();
            if before.is_none() && !page.contains('/') {
                let folder = if loc.w.is_pl {
                    "Rozszerzenia/"
                } else {
                    "Extensions/"
                };
                page = format!("{folder}{page}");
            } else if before.is_some() && !is_extension_page(&page) {
                return Ok((
                    format!("[[{page}]] is a page that is no extension: choose another name."),
                    true,
                ));
            }
            let checked = brulion::check_extension(&page, &content)?;
            let (report, failed) = check_report(&checked);
            if failed {
                return Ok((
                    format!("Not written. {report} Fix it and check again."),
                    true,
                ));
            }
            let what = if before.is_none() {
                loc.t
                    .format_create_extension(&page, &preview(&content, loc.t))
            } else {
                loc.t
                    .format_replace_extension(&page, &preview(&content, loc.t))
            };
            if !confirm(session, &what, loc.t)? {
                return Ok((DECLINED.into(), true));
            }
            if let Err(err) = brulion::write(&page, &content) {
                return Ok((err, true));
            }
            note_changed(session, &page);
            Ok((
                format!(
                    "Wrote the extension [[{page}]]. {report} It runs once the user presses Run on its page (or in Settings → Extensions): tell them, and what it does."
                ),
                false,
            ))
        }
        _ if session.app_tools && is_app_tool(name) => {
            app_tools::run_app_tool(session, loc, name, input)
        }
        _ => Ok((format!("No tool named \"{name}\"."), true)),
    }
}

/// `before` with `addition` appended as its own line(s) and a closing line break, all in the
/// line ending `before` already uses (that of its first line break; `\n` when it has none).
/// `before`'s bytes are kept as they are; `addition`'s line breaks of any kind become that
/// ending, and its trailing ones collapse into the single closing break.
fn append_text_preserving_eol(before: &str, addition: &str) -> String {
    let eol = line_ending_of(before);
    let addition = addition.trim_end_matches(['\r', '\n']);
    let mut out = String::with_capacity(before.len() + addition.len() + 2 * eol.len());
    out.push_str(before);
    if !before.is_empty() && !before.ends_with(['\r', '\n']) {
        out.push_str(eol);
    }
    let mut rest = addition;
    while let Some(at) = rest.find(['\r', '\n']) {
        out.push_str(&rest[..at]);
        out.push_str(eol);
        let width = if rest[at..].starts_with("\r\n") { 2 } else { 1 };
        rest = &rest[at + width..];
    }
    out.push_str(rest);
    out.push_str(eol);
    out
}

/// The line ending `text` uses: that of its first line break, `\n` when it has none.
fn line_ending_of(text: &str) -> &'static str {
    match text.find(['\r', '\n']) {
        Some(at) if text[at..].starts_with("\r\n") => "\r\n",
        Some(at) if text[at..].starts_with('\r') => "\r",
        _ => "\n",
    }
}

#[cfg(test)]
mod tests {
    use super::append_text_preserving_eol;

    const POLISH: &str = "Zażółć\ngęślą jaźń ąćęłńóśźż";

    fn lone_lf(text: &str) -> usize {
        text.match_indices('\n')
            .filter(|(i, _)| *i == 0 || text.as_bytes()[i - 1] != b'\r')
            .count()
    }

    #[test]
    fn lf_note_gets_lf_lines() {
        assert_eq!(
            append_text_preserving_eol("a\nb\n", POLISH),
            "a\nb\nZażółć\ngęślą jaźń ąćęłńóśźż\n"
        );
    }

    #[test]
    fn crlf_note_gets_crlf_lines() {
        let out = append_text_preserving_eol("a\r\nb\r\n", POLISH);
        assert_eq!(out, "a\r\nb\r\nZażółć\r\ngęślą jaźń ąćęłńóśźż\r\n");
        assert_eq!(lone_lf(&out), 0);
    }

    #[test]
    fn crlf_note_without_closing_break_gets_crlf_separator() {
        let out = append_text_preserving_eol("a\r\nb", POLISH);
        assert_eq!(out, "a\r\nb\r\nZażółć\r\ngęślą jaźń ąćęłńóśźż\r\n");
        assert!(out.starts_with("a\r\nb"));
        assert_eq!(lone_lf(&out), 0);
    }

    #[test]
    fn cr_note_gets_cr_lines() {
        let out = append_text_preserving_eol("a\rb\r", POLISH);
        assert_eq!(out, "a\rb\rZażółć\rgęślą jaźń ąćęłńóśźż\r");
        assert!(!out.contains('\n'));
        let out = append_text_preserving_eol("a\rb", "żółw");
        assert_eq!(out, "a\rb\rżółw\r");
    }

    #[test]
    fn note_without_line_breaks_defaults_to_lf() {
        assert_eq!(
            append_text_preserving_eol("", POLISH),
            "Zażółć\ngęślą jaźń ąćęłńóśźż\n"
        );
        assert_eq!(
            append_text_preserving_eol("Tytuł żółw", POLISH),
            "Tytuł żółw\nZażółć\ngęślą jaźń ąćęłńóśźż\n"
        );
    }

    #[test]
    fn additions_line_breaks_follow_the_note() {
        let addition = "Zażółć\r\ngęślą\rjaźń\n\r\n";
        let out = append_text_preserving_eol("a\r\nb\r\n", addition);
        assert_eq!(out, "a\r\nb\r\nZażółć\r\ngęślą\r\njaźń\r\n");
        assert!(!out.contains("\r\r"));
        assert_eq!(lone_lf(&out), 0);
        assert_eq!(
            append_text_preserving_eol("a\nb\n", addition),
            "a\nb\nZażółć\ngęślą\njaźń\n"
        );
        assert_eq!(
            append_text_preserving_eol("a\rb\r", addition),
            "a\rb\rZażółć\rgęślą\rjaźń\r"
        );
    }

    #[test]
    fn blank_lines_inside_the_addition_stay() {
        assert_eq!(
            append_text_preserving_eol("a\r\n", "ą\n\nę"),
            "a\r\ną\r\n\r\nę\r\n"
        );
    }
}

#[cfg(test)]
mod dispatch_tests {
    use super::*;
    use std::collections::HashSet;

    use crate::chat::tests::session;
    use crate::i18n::current_locale;

    fn run(name: &str, input: Value) -> Result<(String, bool), String> {
        run_with(&mut session(), name, input)
    }

    fn run_with(s: &mut Session, name: &str, input: Value) -> Result<(String, bool), String> {
        run_tool(s, &mut None, &current_locale(), name, &input)
    }

    fn failed(text: &str) -> Result<(String, bool), String> {
        Ok((text.to_string(), true))
    }

    // ---- search_notes' limit --------------------------------------------------------------

    #[test]
    fn search_limit_defaults_to_15() {
        for input in [
            json!({}),
            json!({ "limit": null }),
            json!({ "limit": "" }),
            json!({ "limit": "piętnaście" }),
            json!({ "limit": "NaN" }),
            json!({ "limit": "inf" }),
            json!({ "limit": "-inf" }),
            json!({ "limit": true }),
            json!({ "limit": [5] }),
            json!({ "limit": { "n": 5 } }),
            json!("limit"),
            json!(null),
        ] {
            assert_eq!(search_limit(&input), 15, "{input}");
        }
    }

    #[test]
    fn search_limit_clamps_to_1_through_50() {
        let cases = [
            (json!(0), 1),
            (json!(-0.0), 1),
            (json!(0.99), 1),
            (json!(-1), 1),
            (json!(i64::MIN), 1),
            (json!(-1e300), 1),
            (json!("-7"), 1),
            (json!(1), 1),
            (json!(7), 7),
            (json!(7.9), 7),
            (json!(" 20 "), 20),
            (json!("3e1"), 30),
            (json!(49.999), 49),
            (json!(50), 50),
            (json!(51), 50),
            (json!(i64::MAX), 50),
            // A huge positive limit must not wrap to a negative one (and so to 1).
            (json!(u64::MAX), 50),
            (json!(1e19), 50),
            (json!(1e300), 50),
            (json!(f64::MAX), 50),
            (json!("18446744073709551615"), 50),
        ];
        for (limit, want) in cases {
            assert_eq!(search_limit(&json!({ "limit": limit })), want, "{limit}");
        }
    }

    // ---- malformed and missing arguments --------------------------------------------------

    #[test]
    fn unknown_tools_are_refused_by_name() {
        assert_eq!(run("", json!({})), failed("No tool named \"\"."));
        assert_eq!(
            run("usuń_wszystko", json!({ "a": 1 })),
            failed("No tool named \"usuń_wszystko\".")
        );
        assert_eq!(
            run("Search_Notes", json!({ "query": "x" })),
            failed("No tool named \"Search_Notes\".")
        );
        assert_eq!(
            run("read_page ", json!({})),
            failed("No tool named \"read_page \".")
        );
    }

    #[test]
    fn app_tools_need_the_app_tools_switch() {
        for name in [
            "app_settings",
            "change_setting",
            "set_theme",
            "add_button",
            "notify_user",
        ] {
            assert_eq!(
                run(name, json!({})),
                failed(&format!("No tool named \"{name}\"."))
            );
            let mut s = session();
            s.app_tools = true;
            let got = run_with(&mut s, name, json!({}));
            assert!(
                !matches!(&got, Ok((text, _)) if text.starts_with("No tool named")),
                "{name}: {got:?}"
            );
        }
    }

    #[test]
    fn missing_arguments_are_reported_for_every_input_shape() {
        let shapes = [
            json!({}),
            json!(null),
            json!("query"),
            json!(42),
            json!([{ "query": "ąę" }]),
            json!({ "query": null, "name": null, "ref": null, "markdown": null }),
            json!({ "query": "  \t\n ", "name": "   ", "ref": " ", "markdown": "  " }),
        ];
        let expected = [
            ("search_notes", "No query given."),
            (
                "append_to_page",
                "A page's name and what to add are needed.",
            ),
            ("write_page", "A page's name is needed."),
            ("update_block", "A block's ref is needed."),
            ("look_at_picture", "A picture's name is needed."),
            ("check_extension", "A page's name is needed."),
            (
                "write_extension",
                "A page's name and its whole text are needed.",
            ),
        ];
        for input in &shapes {
            for (name, why) in expected {
                assert_eq!(run(name, input.clone()), failed(why), "{name} with {input}");
            }
        }
    }

    #[test]
    fn half_given_arguments_are_still_missing() {
        assert_eq!(
            run("append_to_page", json!({ "name": "Zakupy" })),
            failed("A page's name and what to add are needed.")
        );
        assert_eq!(
            run(
                "append_to_page",
                json!({ "name": "[[ ]]", "markdown": "- śledzie" })
            ),
            failed("A page's name and what to add are needed.")
        );
        assert_eq!(
            run(
                "write_extension",
                json!({ "name": "Rozszerzenie", "content": " \n " })
            ),
            failed("A page's name and its whole text are needed.")
        );
        assert_eq!(
            run("write_extension", json!({ "content": "print('ż')" })),
            failed("A page's name and its whole text are needed.")
        );
        assert_eq!(
            run("look_at_picture", json!({ "name": "![[ | podpis]]" })),
            failed("A picture's name is needed.")
        );
        assert_eq!(
            run(
                "append_to_journal",
                json!({ "date": "2026-12-16", "markdown": "  " })
            ),
            failed("Nothing to add.")
        );
    }

    #[test]
    fn update_block_refuses_an_unknown_status() {
        for status in ["zrobione", "DONE", "", "x", "🦀"] {
            assert_eq!(
                run(
                    "update_block",
                    json!({ "ref": "Zakupy.md#L3", "status": status })
                ),
                failed(&format!("Unknown status \"{status}\".")),
            );
        }
        assert_eq!(
            run(
                "update_block",
                json!({ "ref": "Zakupy.md#L3", "status": 1 })
            ),
            failed("Unknown status \"1\".")
        );
    }

    #[test]
    fn read_page_refuses_this_conversation() {
        let mut s = session();
        s.conversation = "Rozmowa o żółwiach".into();
        let got = run_with(
            &mut s,
            "read_page",
            json!({ "name": "  Rozmowa o żółwiach " }),
        );
        assert!(
            matches!(got, Ok((ref text, true)) if text.starts_with("That page is this conversation itself")),
            "{got:?}"
        );
    }

    #[test]
    fn searches_without_the_host_find_nothing() {
        // Natively every host call fails: the tools must say so, not panic on any limit.
        for limit in [
            json!(0),
            json!(-3),
            json!(u64::MAX),
            json!("NaN"),
            json!(1e300),
        ] {
            assert_eq!(
                run(
                    "search_notes",
                    json!({ "query": " zażółć 🦀 ", "limit": limit })
                ),
                Ok(("Nothing found for \"zażółć 🦀\".".into(), false))
            );
        }
        assert_eq!(
            run("list_pages", json!({ "tag": 5 })),
            Ok(("No pages.".into(), false))
        );
        assert_eq!(
            run("read_page", json!({ "name": "Gęślą", "from": "1e300" })),
            failed("No page named \"Gęślą\".")
        );
        assert_eq!(
            run("extension_reference", json!({ "section": ["x"] })),
            failed("The reference is not available.")
        );
    }

    #[test]
    fn changes_ask_first_and_count_nothing_that_failed() {
        let mut s = session();
        let asked = run_with(
            &mut s,
            "write_page",
            json!({ "name": "Żółw", "content": "ą" }),
        );
        assert!(
            asked.is_err(),
            "the confirmation goes to the host: {asked:?}"
        );
        assert_eq!(s.writes, 0);

        let mut s = session();
        s.all = true;
        let got = run_with(
            &mut s,
            "write_page",
            json!({ "name": "Żółw", "content": "ą" }),
        );
        assert!(matches!(got, Ok((_, true))), "{got:?}");
        assert_eq!(s.writes, 0);
        assert!(s.changed.is_empty());
    }

    // ---- tool definitions -----------------------------------------------------------------

    fn names(tools: &[Value]) -> Vec<String> {
        tools.iter().map(|t| field_str(t, "name")).collect()
    }

    #[test]
    fn every_defined_tool_is_dispatched_and_classified() {
        let mut s = session();
        s.app_tools = true;
        let mut all = base_tools();
        all.extend(app_tool_defs());
        all.extend(compact_tools());
        for tool in &all {
            let name = field_str(tool, "name");
            assert!(!name.is_empty(), "{tool}");
            assert!(
                tool.get("description")
                    .and_then(Value::as_str)
                    .is_some_and(|d| !d.is_empty()),
                "{name}"
            );
            let schema = tool.get("input").expect("an input schema");
            assert_eq!(
                schema.get("type").and_then(Value::as_str),
                Some("object"),
                "{name}"
            );
            let props = schema.get("properties").and_then(Value::as_object);
            for req in schema
                .get("required")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let req = req.as_str().expect("a required name");
                assert!(
                    props.is_some_and(|p| p.contains_key(req)),
                    "{name} requires {req}"
                );
            }
            assert!(
                !(is_reading_tool(&name) && is_changing_tool(&name)),
                "{name} both reads and changes"
            );
            let got = run_with(&mut s, &name, json!({}));
            assert!(
                !matches!(&got, Ok((text, _)) if text.starts_with("No tool named")),
                "{name} is not dispatched"
            );
        }
        for name in names(&app_tool_defs()) {
            assert!(is_app_tool(&name), "{name}");
        }
        for name in names(&base_tools()) {
            assert!(!is_app_tool(&name), "{name}");
        }
    }

    #[test]
    fn tool_names_are_unique_per_set() {
        for set in [base_tools(), app_tool_defs(), compact_tools()] {
            let n = names(&set);
            let unique: HashSet<&String> = n.iter().collect();
            assert_eq!(unique.len(), n.len(), "{n:?}");
        }
    }

    #[test]
    fn paging_adds_from_to_read_page_only() {
        let paged = with_paging(base_tools());
        assert_eq!(names(&paged), names(&base_tools()));
        for tool in &paged {
            let props = &tool["input"]["properties"];
            let has_from = props.get("from").is_some();
            assert_eq!(has_from, field_str(tool, "name") == "read_page", "{tool}");
        }
        assert_eq!(
            paged.iter().find(|t| t["name"] == "read_page").unwrap()["input"]["properties"]["from"],
            read_from_prop()
        );
    }

    // ---- extension helpers ----------------------------------------------------------------

    #[test]
    fn fence_runs_need_three_of_a_kind() {
        assert_eq!(parse_fence_run("```luau"), Some(("```", "luau")));
        assert_eq!(parse_fence_run("~~~~ ż"), Some(("~~~~", " ż")));
        assert_eq!(parse_fence_run("``"), None);
        assert_eq!(parse_fence_run("~~`"), None);
        assert_eq!(parse_fence_run(" ```"), None);
        assert_eq!(parse_fence_run(""), None);
        assert_eq!(parse_fence_run("ż```"), None);
    }

    #[test]
    fn check_report_explains_a_load_failure() {
        assert_eq!(
            check_report(&json!({ "ok": false, "line": 3, "error": "brak „end”" })),
            (
                "It does not load (line 3 of the page): brak „end”".into(),
                true
            )
        );
        for line in [json!(null), json!(false)] {
            assert_eq!(
                check_report(&json!({ "ok": false, "line": line, "error": "x" })),
                ("It does not load: x".into(), true)
            );
        }
        for bad in [json!({}), json!(null), json!("ok"), json!({ "ok": "true" })] {
            assert_eq!(
                check_report(&bad),
                ("It does not load: ".into(), true),
                "{bad}"
            );
        }
    }

    #[test]
    fn check_report_lists_what_loads() {
        assert_eq!(
            check_report(&json!({ "ok": true })),
            ("It loads and registers nothing.".into(), false)
        );
        let (text, failed) = check_report(&json!({
            "ok": true,
            "commands": [{ "name": "dodaj", "label": "Dodaj żółwia" }, { "name": "x", "label": "x" }],
            "views": [{ "name": "widok", "label": "Widok 🦀" }, { "name": "ukryty" }],
            "hooks": ["save"],
            "permissions": ["write", "ai"],
            "problems": ["zła ścieżka", "brak"],
            "writes": ["Zakupy"],
            "printed": ["ą", "ę"],
            "types": [
                { "line": 1, "message": "a" }, { "line": 2, "message": "b" },
                { "line": 3, "message": "c" }, { "line": 4, "message": "d" },
                { "line": 5, "message": "e" }, { "line": 6, "message": "f" }
            ]
        }));
        assert!(!failed);
        assert_eq!(
            text,
            "It loads and registers command dodaj \"Dodaj żółwia\", command x, view widok \"Widok 🦀\", view ukryty (not in the palette), hook save. \
             Permissions: write, ai. Problems: zła ścieżka; brak. \
             Its top-level code writes to notes each time it loads (every save): do that in a command or a hook instead. \
             It printed: ą | ę Type check: line 1: a; line 2: b; line 3: c; line 4: d; line 5: e …. Fix them."
        );
    }

    #[test]
    fn check_report_reads_writes_of_any_shape() {
        let writes = |w: Value| {
            check_report(&json!({ "ok": true, "writes": w }))
                .0
                .contains("writes to notes")
        };
        assert!(writes(json!(true)));
        assert!(writes(json!(["a"])));
        assert!(writes(json!("tak")), "any other value counts as writing");
        assert!(writes(json!(1)));
        assert!(!writes(json!(false)));
        assert!(!writes(json!([])));
        assert!(!writes(json!(null)));
    }

    #[test]
    fn check_report_cuts_long_output_on_a_character() {
        // One ASCII byte first puts the 400-byte limit inside a two-byte "ż".
        let printed = vec![json!(format!("a{}", "ż".repeat(300)))];
        let (text, _) = check_report(&json!({ "ok": true, "printed": printed }));
        let shown = text.split_once("It printed: ").unwrap().1;
        assert_eq!(shown, format!("a{}\n…", "ż".repeat(199)));
    }
}

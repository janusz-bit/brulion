//! A conversation page read, written and changed (`chat/chat.h`).

use std::collections::HashMap;
use std::sync::LazyLock;

use jiff::civil::{Date, DateTime, Time};
use regex::Regex;

use crate::frontmatter::{
    FlagEntry, flag_entries, flow_list, frontmatter_of, is_fence_line, key_pattern, language_of,
    line_at, mark_keys, mark_on, newline_of,
};
use crate::qt::{S, cut_at, len16, trimmed, without_md};
use crate::text::{
    ASSISTANT, FenceTracker, USER, common_indent, embeds_in, fence_of, is_blank, link_target,
    opens_block, pattern, plain_inline, quiet_reminders, split_lines, start_of, without_embeds,
};
use crate::{
    Conversation, Flag, HistoryMessage, MAX_PICTURES, MAX_WAKE_CHARS, Mark, Message, PICTURE_CHARS,
    Role, Wake, WakeHeld,
};
use brulion_qt::simplified;

const TITLE_LENGTH: usize = 60;

fn marker_of(role: Role) -> &'static str {
    match role {
        Role::User => USER,
        Role::Assistant => ASSISTANT,
    }
}

/// "AI": the folder of conversation pages (the same in every language).
pub fn folder() -> &'static str {
    "AI"
}

/// The page `title` ("AI/2026-11-15 …", a vault path without ".md" or with it) is in
/// [`folder`] (its name in any letter case).
pub fn in_folder(title: &str) -> bool {
    brulion_qt::starts_with_ignoring_case(title, folder())
        && title.chars().nth(folder().chars().count()) == Some('/')
}

/// `value` without white space around and one pair of quotes around it.
fn unquoted(value: &str) -> String {
    let v = trimmed(value);
    let b = v.as_bytes();
    if v.chars().count() >= 2 && (b[0] == b'"' || b[0] == b'\'') && b[b.len() - 1] == b[0] {
        trimmed(&v[1..v.len() - 1]).to_owned()
    } else {
        v.to_owned()
    }
}

fn field(name: &str) -> Regex {
    crate::text::re(&format!("(?i)^{name}:[ \\t]*(.*)$"))
}

static PARTNER: LazyLock<Regex> = LazyLock::new(|| field("partner"));
static PARENT: LazyLock<Regex> = LazyLock::new(|| field("parent"));
static SIDE: LazyLock<Regex> = LazyLock::new(|| field("side"));
static PROJECT: LazyLock<Regex> = LazyLock::new(|| field("project"));
static COMPUTER: LazyLock<Regex> = LazyLock::new(|| field("computer"));
static WORKTREE: LazyLock<Regex> = LazyLock::new(|| field("worktree"));
static BRANCH: LazyLock<Regex> = LazyLock::new(|| field("branch"));
pattern!(
    FORK,
    r#"(?i)^fork:[ \t]*["']?\[\[([^\[\]|#]+)(?:[|#][^\[\]]*)?\]\]["']?[ \t]*$"#
);
pattern!(
    SIDE_FROM,
    r#"(?i)^side-from:[ \t]*["']?([0-9]{1,7})["']?[ \t]*$"#
);
pattern!(
    TIME_LINE,
    r"(?i)^[ \t]+(?:czas|time)::[ \t]*([0-9]{4}-[0-9]{2}-[0-9]{2})[ T]([0-9]{1,2}):([0-9]{2})[ \t]*$"
);
pattern!(ABOUT, r"\(\[\[([^\[\]|#]+)(?:[#|][^\[\]]*)?\]\]\)[ \t]*$");

/// A message's time line (`  czas:: 2026-11-15 09:12`, `time::`, indented): the time.
fn time_of_line(line: &str) -> Option<DateTime> {
    let m = TIME_LINE.captures(line)?;
    let d = &m[1];
    let year: i16 = d[0..4].parse().ok()?;
    if year == 0 {
        return None; // QDate has no year 0
    }
    let date = Date::new(year, d[5..7].parse().ok()?, d[8..10].parse().ok()?).ok()?;
    let time = Time::new(m[2].parse().ok()?, m[3].parse().ok()?, 0, 0).ok()?;
    Some(DateTime::from_parts(date, time))
}

/// `yyyy-MM-dd HH:mm`.
fn time_text(time: DateTime) -> String {
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        time.year(),
        time.month(),
        time.day(),
        time.hour(),
        time.minute()
    )
}

struct Open<'a> {
    role: Role,
    line: usize,
    first: &'a str,
    rest: Vec<&'a str>,
    rest_lines: Vec<usize>,
}

fn close(open: Open<'_>, messages: &mut Vec<Message>) {
    let Open {
        role,
        line,
        first,
        mut rest,
        mut rest_lines,
    } = open;
    while rest.last().is_some_and(|l| is_blank(l)) {
        rest.pop();
        rest_lines.pop();
    }
    // Its time: the line right under its first one (not part of its text).
    let time = rest.first().and_then(|l| time_of_line(l));
    if time.is_some() {
        rest.remove(0);
        rest_lines.remove(0);
    }
    let indent = common_indent(&rest);
    let mut text: Vec<&str> = Vec::new();
    if !trimmed(first).is_empty() || rest.is_empty() {
        text.push(first);
    }
    for l in &rest {
        if is_blank(l) {
            text.push("");
        } else {
            text.push(l.strip_prefix(indent).unwrap_or(l));
        }
    }
    let text = text.join("\n");
    let end_line = match rest_lines.last() {
        Some(&l) => l,
        None => line + usize::from(time.is_some()),
    };
    let pictures = pictures_in(&text);
    let from = if role == Role::User {
        wake_source(&text)
    } else {
        String::new()
    };
    messages.push(Message {
        role,
        text,
        line,
        end_line,
        time,
        pictures,
        flag: Flag::None,
        from,
    });
}

/// The messages of a conversation page; none for a page that has none.
pub fn parse(content: &str) -> Conversation {
    let mut conversation = Conversation::default();
    let lines = split_lines(content);
    let mut i = 0;
    // The frontmatter is no message, whatever its lines look like; its `partner:` says who
    // answers, its marks where the list shows it.
    if lines.first().is_some_and(|l| trimmed(l) == "---") {
        let mut c = Conversation::default();
        let mut own_from = 0;
        for (j, line) in lines.iter().enumerate().skip(1) {
            if is_fence_line(line) {
                i = j + 1;
                if c.side.is_empty() {
                    c.side_from = 0;
                } else {
                    c.side_from = own_from;
                }
                conversation = c;
                break;
            }
            if let Some(m) = FORK.captures(line) {
                c.fork = trimmed(&m[1]).to_owned();
            }
            if let Some(on) = mark_on(line, Mark::Pinned) {
                c.pinned = on;
            }
            if let Some(on) = mark_on(line, Mark::Archived) {
                c.archived = on;
            }
            let value = |re: &Regex| re.captures(line).map(|m| unquoted(&m[1]));
            if let Some(v) = value(&PARTNER) {
                c.partner = v;
            }
            if let Some(v) = value(&PARENT) {
                c.parent = link_target(&v);
            }
            if let Some(v) = value(&SIDE) {
                c.side = link_target(&v);
            }
            if let Some(v) = value(&PROJECT) {
                c.project = v;
            }
            if let Some(v) = value(&WORKTREE) {
                c.worktree = v;
            }
            if let Some(v) = value(&BRANCH) {
                c.branch = v;
            }
            if let Some(v) = value(&COMPUTER) {
                c.computer = v;
            }
            if let Some(m) = SIDE_FROM.captures(line) {
                own_from = m[1].parse::<usize>().unwrap_or(0).saturating_sub(1);
            }
        }
    }
    let mut open: Option<Open<'_>> = None;
    let mut fence = FenceTracker::default();
    while i < lines.len() {
        let line = lines[i];
        if !fence.inside()
            && let Some((role, text)) = start_of(line)
        {
            if let Some(o) = open.take() {
                close(o, &mut conversation.messages);
            }
            open = Some(Open {
                role,
                line: i,
                first: trimmed(&line[text..]),
                rest: Vec::new(),
                rest_lines: Vec::new(),
            });
            fence.feed(&line[text..]);
            i += 1;
            continue;
        }
        fence.feed(line);
        if let Some(o) = &mut open {
            o.rest.push(line);
            o.rest_lines.push(i);
        }
        i += 1;
    }
    if let Some(o) = open.take() {
        close(o, &mut conversation.messages);
    }
    // The messages reported or hidden: their numbers in the frontmatter (reported first).
    let (mut reported, mut hidden) = (Vec::new(), Vec::new());
    let fm = frontmatter_of(content);
    for e in flag_entries(content, fm.as_ref()) {
        match e.flag {
            Flag::Reported => reported.extend(e.numbers),
            _ => hidden.extend(e.numbers),
        }
    }
    for (n, m) in conversation.messages.iter_mut().enumerate() {
        let number = i32::try_from(n + 1).unwrap_or(i32::MAX);
        m.flag = if reported.contains(&number) {
            Flag::Reported
        } else if hidden.contains(&number) {
            Flag::Hidden
        } else {
            Flag::None
        };
    }
    if let Some(m) = conversation.messages.iter().find(|m| m.role == Role::User) {
        let first = m.text.split('\n').next().unwrap_or("");
        if let Some(c) = ABOUT.captures(first) {
            conversation.page = trimmed(&c[1]).to_owned();
        }
    }
    conversation
}

/// The key of a message's time in the notebook's language: "czas" ("pl"), else "time".
pub fn time_key(language: &str) -> &'static str {
    if language == "pl" { "czas" } else { "time" }
}

/// The lines of a message as a page holds them: `- 🧑 ` / `- 🤖 ` and its first line, its
/// time's line when there is one (`  czas:: 2026-11-15 09:12`, the key in `language`), the other
/// lines indented by two spaces (blank lines empty), reminders in a code span; `newline` between
/// lines and after the last one. Blank lines around the text are dropped; an empty text is the
/// bare marker. A fence left open is closed.
pub fn format_message(
    role: Role,
    markdown: &str,
    newline: &str,
    time: Option<DateTime>,
    language: &str,
) -> String {
    let time_line = time
        .map(|t| format!("  {}:: {}{newline}", time_key(language), time_text(t)))
        .unwrap_or_default();
    let mut lines = split_lines(markdown);
    while lines.first().is_some_and(|l| is_blank(l)) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| is_blank(l)) {
        lines.pop();
    }
    let mut out = format!("- {}", marker_of(role));
    if lines.is_empty() {
        return out + newline + &time_line;
    }
    let mut fence = FenceTracker::default();
    let mut from = 0;
    if !opens_block(trimmed(lines[0])) {
        out.push(' ');
        out += &quiet_reminders(trimmed(lines[0]));
        fence.feed(lines[0]);
        from = 1;
    }
    out += newline;
    out += &time_line;
    for line in &lines[from..] {
        let code = fence.inside();
        fence.feed(line);
        if is_blank(line) {
            out += newline;
        } else {
            out += "  ";
            if code && fence.inside() {
                out += line;
            } else {
                out += &quiet_reminders(line);
            }
            out += newline;
        }
    }
    if fence.inside() {
        // (An answer cut inside its code: the fence closes, the next message is one.)
        out += "  ";
        out += &char::from(fence.ch).to_string().repeat(fence.length);
        out += newline;
    }
    out
}

/// `content` with the message appended as its last one: the line ending the page uses ("\r\n"
/// or "\n"), a page without a final line break gets one first, everything before stays as it
/// was. Its time (when there is one) is written with the key the page uses already — `czas::`,
/// `time::`, else after its frontmatter's language (`zadania:` Polish), else `language`.
pub fn append_message(
    content: &str,
    role: Role,
    markdown: &str,
    time: Option<DateTime>,
    language: &str,
) -> String {
    let newline = newline_of(content);
    let mut out = content.to_owned();
    if !out.is_empty() && !out.ends_with('\n') {
        out += newline;
    }
    let mut lang = "";
    if time.is_some() {
        lang = language_of(content);
        if lang.is_empty() {
            lang = language;
        }
    }
    out + &format_message(role, markdown, newline, time, lang)
}

/// A new conversation page: the frontmatter that keeps its tasks out of the task lists, in the
/// notebook's language ("pl": `zadania: ignoruj`, else `tasks: ignore`), its `partner:` when it
/// is not "", its `parent:` link to the conversation `parent` (".md" left out) when it is not
/// "", and the user's first message — `question`, and ` ([[page]])` after its first line when it
/// is about a page —, with its time when there is one.
pub fn new_conversation(
    question: &str,
    page: &str,
    language: &str,
    time: Option<DateTime>,
    partner: &str,
    parent: &str,
) -> String {
    let mut text = trimmed(question).to_owned();
    if !trimmed(page).is_empty() {
        let link = format!("([[{}]])", trimmed(page));
        let end = text.find('\n');
        let first = &text[..end.unwrap_or(text.len())];
        if text.is_empty() {
            text = link;
        } else if opens_block(trimmed(first)) {
            text = format!("{link}\n{text}");
        } else {
            text.insert_str(end.unwrap_or(text.len()), &format!(" {link}"));
        }
    }
    let property = if language == "pl" {
        "zadania: ignoruj"
    } else {
        "tasks: ignore"
    };
    let who = if trimmed(partner).is_empty() {
        String::new()
    } else {
        format!("partner: {}\n", trimmed(partner))
    };
    // (A link, so a rename of the parent rewrites it; quoted: YAML reads "[[" as a list.)
    let from: String = without_md(trimmed(parent))
        .chars()
        .filter(|&c| c != '"')
        .collect();
    let origin = if from.is_empty() {
        String::new()
    } else {
        format!("parent: \"[[{from}]]\"\n")
    };
    format!("---\n{property}\n{who}{origin}---\n")
        + &format_message(
            Role::User,
            &text,
            "\n",
            time,
            if language == "pl" { "pl" } else { "en" },
        )
}

/// `content` with its frontmatter's `partner:` set to `partner` ("" takes the line out).
pub fn set_partner(content: &str, partner: &str) -> String {
    set_field(content, "partner", partner)
}

/// `content` with its frontmatter's `name:` set to `value` (one line: line breaks become
/// spaces; "" takes the line out): the line replaced, or added at the frontmatter's end, or a
/// frontmatter made for it; the rest byte for byte, its line endings kept.
pub fn set_field(content: &str, name: &str, value: &str) -> String {
    // (One line: a value is never a way to add another key.)
    let value = trimmed(value).replace(['\r', '\n'], " ");
    let newline = newline_of(content);
    let key = key_pattern(name, false);
    let entry = format!("{name}: {value}");
    if trimmed(line_at(content, 0).text) == "---" {
        let mut at = line_at(content, 0).end;
        while at < content.len() {
            let line = line_at(content, at);
            if is_fence_line(line.text) {
                // Not there yet: before the frontmatter's end.
                if value.is_empty() {
                    return content.to_owned();
                }
                return format!("{}{entry}{newline}{}", &content[..at], &content[at..]);
            }
            if key.is_match(line.text) {
                if value.is_empty() {
                    return format!("{}{}", &content[..at], &content[line.end..]);
                }
                let ending = &content[at + line.text.len()..line.end];
                return format!("{}{entry}{ending}{}", &content[..at], &content[line.end..]);
            }
            at = line.end;
        }
        // (A frontmatter that never closes is no frontmatter: one is made before it.)
    }
    if value.is_empty() {
        return content.to_owned();
    }
    format!("---{newline}{entry}{newline}---{newline}{content}")
}

/// The frontmatter's key of `flag` in the notebook's language: "zgłoszone" / "ukryte" ("pl"),
/// else "reported" / "hidden" ("" for `Flag::None`).
pub fn flag_key(flag: Flag, language: &str) -> &'static str {
    let pl = language == "pl";
    match flag {
        Flag::Reported => {
            if pl {
                "zgłoszone"
            } else {
                "reported"
            }
        }
        Flag::Hidden => {
            if pl {
                "ukryte"
            } else {
                "hidden"
            }
        }
        Flag::None => "",
    }
}

/// `content` with its message `number` (1-based) marked `flag` (`Flag::None`: its mark taken
/// away): the number taken out of the frontmatter's other list and put into this one
/// (`zgłoszone: [2, 5]`, the numbers in order) — the entry written again as a flow list in
/// place, added at the frontmatter's end, a list left empty taken out (a second entry of one
/// flag, in the other language, too), a frontmatter made for it —; the rest byte for byte, its
/// line endings kept. A new key in the language the page is written in, else `language`.
/// Unchanged for a `number` below 1 or a mark it has.
pub fn set_flag(content: &str, number: i32, flag: Flag, language: &str) -> String {
    if number < 1 {
        return content.to_owned();
    }
    let fm = frontmatter_of(content);
    let entries: Vec<FlagEntry<'_>> = flag_entries(content, fm.as_ref());
    let (mut reported, mut hidden) = (Vec::new(), Vec::new());
    for e in &entries {
        match e.flag {
            Flag::Reported => reported.extend(&e.numbers),
            _ => hidden.extend(&e.numbers),
        }
    }
    let now = if reported.contains(&number) {
        Flag::Reported
    } else if hidden.contains(&number) {
        Flag::Hidden
    } else {
        Flag::None
    };
    if now == flag {
        return content.to_owned();
    }
    reported.retain(|&n| n != number);
    hidden.retain(|&n| n != number);
    match flag {
        Flag::Reported => reported.push(number),
        Flag::Hidden => hidden.push(number),
        Flag::None => {}
    }
    // (Each number once, as the lists of several entries are merged.)
    for list in [&mut reported, &mut hidden] {
        list.sort_unstable();
        list.dedup();
    }
    let newline = newline_of(content);
    let mut lang = language_of(content);
    if lang.is_empty() {
        lang = language;
    }
    // The edits: {start, end, text}.
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut added = String::new(); // the entries the frontmatter gets at its end
    for kind in [Flag::Reported, Flag::Hidden] {
        let numbers = if kind == Flag::Reported {
            &reported
        } else {
            &hidden
        };
        let mut written = false;
        for e in entries.iter().filter(|e| e.flag == kind) {
            if !written && !numbers.is_empty() {
                edits.push((
                    e.start,
                    e.end,
                    format!("{}: {}{}", e.key, flow_list(numbers), e.ending),
                ));
            } else {
                edits.push((e.start, e.end, String::new()));
            }
            written = true;
        }
        if !written && !numbers.is_empty() {
            added += &format!("{}: {}{newline}", flag_key(kind, lang), flow_list(numbers));
        }
    }
    let Some(fm) = fm else {
        if added.is_empty() {
            return content.to_owned();
        }
        return format!("---{newline}{added}---{newline}{content}");
    };
    if !added.is_empty() {
        edits.push((fm.closing, fm.closing, added));
    }
    edits.sort_by_key(|e| std::cmp::Reverse(e.0));
    let mut out = content.to_owned();
    for (start, end, text) in edits {
        out.replace_range(start..end, &text);
    }
    out
}

/// `content` with the frontmatter's `mark` set (`on`) or taken out: its line — in the page's
/// language, else `language` ("pl": `przypięta: tak`, `zarchiwizowana: tak`; else
/// `pinned: true`, `archived: true`) — replaces the mark's line in either language where it is
/// (another one of it goes), or comes at the frontmatter's end, or a frontmatter is made for it;
/// off takes every line of it out. The rest byte for byte; unchanged when it says so already.
pub fn set_mark(content: &str, mark: Mark, on: bool, language: &str) -> String {
    let newline = newline_of(content);
    let mut lang = language_of(content);
    if lang.is_empty() {
        lang = if language == "pl" { "pl" } else { "en" };
    }
    let (pl, en) = mark_keys(mark);
    let wanted = if lang == "pl" {
        format!("{pl}: tak")
    } else {
        format!("{en}: true")
    };
    let first = line_at(content, 0);
    if trimmed(first.text) == "---" {
        let mut out = content[..first.end].to_owned();
        // (A line added ends as the frontmatter's first one.)
        let ending = if out.ends_with("\r\n") { "\r\n" } else { "\n" };
        let mut placed = false;
        let mut at = first.end;
        while at < content.len() {
            let line = line_at(content, at);
            if is_fence_line(line.text) {
                // Not there yet: before the frontmatter's end.
                if on && !placed {
                    out += &wanted;
                    out += ending;
                }
                out += &content[at..];
                return out;
            }
            if let Some(was) = mark_on(line.text, mark) {
                // The first line of the mark says it (kept as it is when it does already), the
                // others go.
                if on && !placed {
                    out += if was { line.text } else { &wanted };
                    out += &content[at + line.text.len()..line.end];
                    placed = true;
                }
            } else {
                out += &content[at..line.end];
            }
            at = line.end;
        }
        // (A frontmatter that never closes is no frontmatter: one is made before it.)
    }
    if !on {
        return content.to_owned();
    }
    format!("---{newline}{wanted}{newline}---{newline}{content}")
}

/// The pictures a message's Markdown embeds ([`Message::pictures`]), in order, each once.
pub fn pictures_in(markdown: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for e in embeds_in(markdown) {
        if !out.contains(&e.name) {
            out.push(e.name);
        }
    }
    out
}

/// `markdown` without its picture embeds (a line that held nothing else goes too).
pub fn without_pictures(markdown: &str) -> String {
    without_embeds(markdown, &pictures_in(markdown))
}

/// The user's message with `pictures` (vault paths) added: `text` and under it a line
/// `![[path]]` for each.
pub fn with_pictures(text: &str, pictures: &[&str]) -> String {
    let mut lines: Vec<String> = Vec::new();
    if !trimmed(text).is_empty() {
        lines.push(trimmed(text).to_owned());
    }
    for picture in pictures {
        if !trimmed(picture).is_empty() {
            lines.push(format!("![[{}]]", trimmed(picture)));
        }
    }
    lines.join("\n")
}

pattern!(TITLE_MARKER, r"^(?:[-*+]|[0-9]{1,9}[.)]|#{1,6}|>)[ \t]+");
pattern!(TRAILING, format!(r"[{S}.,;:!?…\-–—()]+$"));

/// The name of a new conversation's page in [`folder`]: "AI/2026-11-15 Co mam jutro do
/// zrobienia" — the date and the first words of the question (at most 60 UTF-16 units, cut at a
/// word; what a file name cannot hold, links, code and trailing punctuation left out), "Rozmowa"
/// / "Conversation" when nothing is left.
pub fn page_title(question: &str, date: Date, language: &str) -> String {
    let mut first = String::new();
    for line in split_lines(question) {
        if !is_blank(line) && fence_of(line).length == 0 {
            first = trimmed(line).to_owned();
            break;
        }
    }
    let first = plain_inline(&TITLE_MARKER.replace(&first, ""));
    let mut words = String::new();
    if !trimmed(&first).is_empty() {
        words = brulion_util::paths::sanitize_file_name(&first);
        if len16(&words) > TITLE_LENGTH {
            let mut cut = cut_at(&words, TITLE_LENGTH);
            // (At a word when the cut fell inside one and a word is left before it.)
            if let Some(space) = cut.rfind(' ')
                && !words[cut.len()..].starts_with(' ')
                && len16(&cut[..space]) > TITLE_LENGTH / 3
            {
                cut = &cut[..space];
            }
            words = cut.to_owned();
        }
        words = TRAILING.replace(&words, "").into_owned();
    }
    if words.is_empty() || words == "Untitled" {
        words = if language == "pl" {
            "Rozmowa"
        } else {
            "Conversation"
        }
        .to_owned();
    }
    format!(
        "{}/{:04}-{:02}-{:02} {words}",
        folder(),
        date.year(),
        date.month(),
        date.day()
    )
}

pattern!(
    DATED,
    format!(r"^([0-9]{{4}}-[0-9]{{2}}-[0-9]{{2}})[{S}]+(.+)\n?\z")
);

/// A conversation page's title as (its date, its name): "2026-11-15 Co mam jutro" →
/// ("2026-11-15", "Co mam jutro"); a title without a date in front: ("", title).
pub fn split_title(title: &str) -> (String, String) {
    match DATED.captures(title) {
        Some(m) => (m[1].to_owned(), m[2].to_owned()),
        None => (String::new(), title.to_owned()),
    }
}

/// The line the day's journal gets for a new conversation: "- 🤖 [[AI/2026-11-15 …]]".
pub fn journal_entry(title: &str) -> String {
    format!("- {ASSISTANT} [[{title}]]")
}

/// The conversation as brulion.ai's `messages`, from the message `from` on: messages of one
/// role in a row joined into one, the AI's messages before the user's first left out, empty
/// messages skipped. The pictures of the newest user's messages ([`MAX_PICTURES`] at most, with
/// `with_pictures`) are their `images` and their embeds are out of `content`; older ones stay
/// embeds in the text.
pub fn history(
    conversation: &Conversation,
    from: usize,
    with_pictures: bool,
) -> Vec<HistoryMessage> {
    let messages = &conversation.messages;
    let from = from.min(messages.len());
    // The pictures sent: those of the newest user's messages, MAX_PICTURES at most.
    let mut sent: HashMap<usize, Vec<String>> = HashMap::new();
    if with_pictures {
        let mut left = MAX_PICTURES;
        for i in (from..messages.len()).rev() {
            if left == 0 {
                break;
            }
            let m = &messages[i];
            if m.role != Role::User || m.pictures.is_empty() {
                continue;
            }
            let take = left.min(m.pictures.len());
            sent.insert(i, m.pictures[m.pictures.len() - take..].to_vec());
            left -= take;
        }
    }
    let mut out = Vec::new();
    let mut role = "";
    let mut content = String::new();
    let mut images: Vec<String> = Vec::new();
    let flush = |out: &mut Vec<HistoryMessage>,
                 role: &str,
                 content: &mut String,
                 images: &mut Vec<String>| {
        if !content.is_empty() || !images.is_empty() {
            out.push(HistoryMessage {
                role: if role == "user" { "user" } else { "assistant" },
                content: std::mem::take(content),
                images: std::mem::take(images),
            });
        }
        content.clear();
        images.clear();
    };
    let mut started = false;
    for (i, m) in messages.iter().enumerate().skip(from) {
        let pictures = sent.get(&i).cloned().unwrap_or_default();
        let text = if pictures.is_empty() {
            trimmed(&m.text).to_owned()
        } else {
            without_embeds(&m.text, &pictures)
        };
        if text.is_empty() && pictures.is_empty() {
            continue;
        }
        if !started && m.role != Role::User {
            continue;
        }
        started = true;
        let r = if m.role == Role::User {
            "user"
        } else {
            "assistant"
        };
        if r != role {
            flush(&mut out, role, &mut content, &mut images);
            role = r;
        }
        if !text.is_empty() {
            if !content.is_empty() {
                content += "\n\n";
            }
            content += &text;
        }
        images.extend(pictures);
    }
    flush(&mut out, role, &mut content, &mut images);
    out
}

/// What [`first_sent`] counts for the message: its text's length (UTF-16 units) and
/// [`PICTURE_CHARS`] a picture.
pub fn cost(message: &Message) -> i64 {
    let text = len16(&message.text).min(1 << 28) as i64;
    let pictures = i64::try_from(message.pictures.len()).unwrap_or(i64::MAX);
    text.saturating_add(pictures.saturating_mul(PICTURE_CHARS))
}

/// Where the conversation is sent from for a model that reads at most about `budget`
/// characters of it: the first message of the earliest turn from which the rest fits, whole
/// turns from the oldest left out; the latest turn is always sent, whatever its length. 0 (all
/// of it) for `budget` ≤ 0.
pub fn first_sent(conversation: &Conversation, budget: i64) -> usize {
    let messages = &conversation.messages;
    if budget <= 0 || messages.is_empty() {
        return 0;
    }
    // Where each turn starts: a user's message after none or after the AI's.
    let starts: Vec<usize> = (0..messages.len())
        .filter(|&i| {
            messages[i].role == Role::User && (i == 0 || messages[i - 1].role != Role::User)
        })
        .collect();
    let Some(&last) = starts.last() else {
        return 0;
    };
    // The cost from each message to the end.
    let mut tail = vec![0i64; messages.len() + 1];
    for i in (0..messages.len()).rev() {
        tail[i] = tail[i + 1].saturating_add(cost(&messages[i]));
    }
    if tail[0] <= budget {
        return 0;
    }
    starts
        .into_iter()
        .find(|&start| tail[start] <= budget)
        .unwrap_or(last) // (the latest turn alone, however long)
}

pattern!(
    PREVIEW_MARKER,
    r"^(?:[-*+]|[0-9]{1,9}[.)]|#{1,6}|>)[ \t]+(?:\[.\][ \t]+)?"
);

/// One line of plain text for a list of conversations: the message's text with Markdown's
/// marks taken out, white space collapsed, at most `max` UTF-16 units with "…".
pub fn preview(markdown: &str, max: usize) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut fence = FenceTracker::default();
    for line in split_lines(markdown) {
        let code = fence.inside();
        fence.feed(line);
        if is_blank(line) || fence_of(line).length > 0 {
            continue;
        }
        let s = trimmed(line);
        parts.push(if code {
            s.to_owned()
        } else {
            plain_inline(&PREVIEW_MARKER.replace(s, ""))
        });
    }
    let out = simplified(&parts.join(" "));
    if len16(&out) > max {
        return trimmed(cut_at(&out, max.saturating_sub(1).max(1))).to_owned() + "…";
    }
    out
}

/// Where line `line` (0-based) of `content` starts; `content.len()` past its last line.
fn line_start(content: &str, line: usize) -> usize {
    let mut at = 0;
    for _ in 0..line {
        match content[at..].find('\n') {
            None => return content.len(),
            Some(e) => at += e + 1,
        }
    }
    at
}

/// `content` without the reported and hidden marks of the messages after its first `count`.
fn without_flags_after(content: String, count: usize) -> String {
    let mut beyond: Vec<i32> = Vec::new();
    {
        let fm = frontmatter_of(&content);
        for e in flag_entries(&content, fm.as_ref()) {
            for n in e.numbers {
                if usize::try_from(n).is_ok_and(|n| n > count) && !beyond.contains(&n) {
                    beyond.push(n);
                }
            }
        }
    }
    let mut content = content;
    for n in beyond {
        content = set_flag(&content, n, Flag::None, "pl");
    }
    content
}

/// `content` without the messages from index `from` on — "Edit from here" takes them back:
/// everything before that message's first line byte for byte; `content` as it is when there is
/// no such message.
pub fn truncated(content: &str, from: usize) -> String {
    let conversation = parse(content);
    let Some(m) = conversation.messages.get(from) else {
        return content.to_owned();
    };
    without_flags_after(content[..line_start(content, m.line)].to_owned(), from)
}

/// `content` with its frontmatter's `key:` set to `value` ("" takes the line out): the line
/// replaced (its key matched without regard to case, spaces before the colon allowed), or added
/// at the frontmatter's end, or a frontmatter made for it; the rest byte for byte.
pub fn set_frontmatter_value(content: &str, key: &str, value: &str) -> String {
    let name = trimmed(key);
    let text = trimmed(value);
    if name.is_empty() {
        return content.to_owned();
    }
    let newline = newline_of(content);
    let entry = format!("{name}: {text}");
    if trimmed(line_at(content, 0).text) == "---" {
        let own = key_pattern(name, true);
        let mut at = line_at(content, 0).end;
        while at < content.len() {
            let line = line_at(content, at);
            if is_fence_line(line.text) {
                return if text.is_empty() {
                    content.to_owned()
                } else {
                    format!("{}{entry}{newline}{}", &content[..at], &content[at..])
                };
            }
            if own.is_match(line.text) {
                if text.is_empty() {
                    return format!("{}{}", &content[..at], &content[line.end..]);
                }
                return format!(
                    "{}{entry}{}{}",
                    &content[..at],
                    &content[at + line.text.len()..line.end],
                    &content[line.end..]
                );
            }
            at = line.end;
        }
    }
    if text.is_empty() {
        return content.to_owned();
    }
    format!("---{newline}{entry}{newline}---{newline}{content}")
}

/// `fork:`'s value for `source` ("AI/2026-11-15 Dom.md" → `"[[AI/2026-11-15 Dom]]"`).
pub fn fork_link(source: &str) -> String {
    format!("\"[[{}]]\"", without_md(trimmed(source)))
}

/// A conversation that goes on from `content`'s message `up_to` (its index) in a page of its
/// own ("Fork from here"): `content` up to that message's last line — `parent:`, the list's
/// marks and a side chat's `side:` / `side-from:` left out — with `fork: "[[source]]"` in its
/// frontmatter (`source` "": none). "" when there is no such message.
pub fn forked(content: &str, up_to: usize, source: &str) -> String {
    let conversation = parse(content);
    let Some(m) = conversation.messages.get(up_to) else {
        return String::new();
    };
    let mut out = content[..line_start(content, m.end_line + 1)].to_owned();
    if !out.is_empty() && !out.ends_with('\n') {
        out += newline_of(content);
    }
    // (A fork is the user's own: no sub-conversation of the source's parent, neither pinned nor
    // archived as the source may be.)
    out = set_frontmatter_value(&out, "parent", "");
    out = set_frontmatter_value(&out, "side", "");
    out = set_frontmatter_value(&out, "side-from", "");
    out = set_mark(&out, Mark::Pinned, false, "pl");
    out = set_mark(&out, Mark::Archived, false, "pl");
    out = without_flags_after(out, up_to + 1);
    if trimmed(source).is_empty() {
        out
    } else {
        set_frontmatter_value(&out, "fork", &fork_link(source))
    }
}

/// A side chat of the conversation `content` (its page `source`): a copy of all of it (as
/// [`forked`] of its last message) with `side: "[[source]]"` and `side-from:` (the number of its
/// first own message) in its frontmatter, and the user's `question` appended. "" for a
/// conversation without messages or an empty question.
pub fn side_chat(
    content: &str,
    source: &str,
    question: &str,
    time: Option<DateTime>,
    language: &str,
) -> String {
    let conversation = parse(content);
    if conversation.messages.is_empty() || trimmed(question).is_empty() {
        return String::new();
    }
    let count = conversation.messages.len();
    // (The whole conversation, as a fork of its last message — but beside it, not from it.)
    let mut out = forked(content, count - 1, "");
    out = set_frontmatter_value(&out, "fork", "");
    if !trimmed(source).is_empty() {
        out = set_frontmatter_value(&out, "side", &fork_link(source));
    }
    out = set_frontmatter_value(&out, "side-from", &(count + 1).to_string());
    append_message(&out, Role::User, question, time, language)
}

/// The user's message that wakes a conversation for its sub-conversation `child` whose turn
/// came to `wake`: "↩ Sub-conversation [[child]] answered:" ("↩ Podrozmowa [[child]]
/// odpowiedziała:" in "pl"; failed, waits for the user's answer, was stopped), then `text`
/// quoted, cut at [`MAX_WAKE_CHARS`] UTF-16 units with a line saying how much of it there is;
/// with `held` a last line says why it waits for the user (`limit`: the most wakes an hour).
pub fn wake_message(
    wake: Wake,
    child: &str,
    text: &str,
    language: &str,
    held: WakeHeld,
    limit: i32,
) -> String {
    let pl = language == "pl";
    let link = format!("[[{}]]", without_md(trimmed(child)));
    let who = format!(
        "{}{link}",
        if pl {
            "↩ Podrozmowa "
        } else {
            "↩ Sub-conversation "
        }
    );
    let mut body = trimmed(&without_pictures(text)).to_owned();
    let empty = body.is_empty();
    let pick = |a: &'static str, b: &'static str| if pl { a } else { b };
    let first: String = match wake {
        Wake::Answered => if empty {
            pick(" odpowiedziała bez tekstu.", " answered without text.")
        } else {
            pick(" odpowiedziała:", " answered:")
        }
        .to_owned(),
        Wake::Failed => if empty {
            pick(" nie powiodła się.", " failed.")
        } else {
            pick(" nie powiodła się:", " failed:")
        }
        .to_owned(),
        Wake::Asking => {
            pick(
                " czeka na odpowiedź użytkownika w aplikacji",
                " waits for the user's answer in the app",
            )
            .to_owned()
                + if empty { "." } else { ":" }
        }
        Wake::Stopped => {
            body.clear();
            pick(
                " została zatrzymana przez użytkownika.",
                " was stopped by the user.",
            )
            .to_owned()
        }
    };
    let mut out = who + &first;
    if !body.is_empty() {
        let length = len16(&body);
        let cut = length > MAX_WAKE_CHARS;
        if cut {
            body = trimmed(cut_at(&body, MAX_WAKE_CHARS)).to_owned() + "…";
        }
        out += "\n\n";
        out += trimmed(&quoted(&body));
        if cut {
            out += "\n\n";
            out += &if pl {
                format!("(Ucięte po {MAX_WAKE_CHARS} z {length} znaków: całość jest w {link}.)")
            } else {
                format!("(Cut at {MAX_WAKE_CHARS} of {length} characters: all of it is in {link}.)")
            };
        }
    }
    match held {
        WakeHeld::Limit => {
            out += "\n\n";
            out += &if pl {
                format!(
                    "(Nie budzi już tej rozmowy: najwyżej {limit} wybudzeń w ciągu godziny. Czeka na użytkownika — \
                     Wznów ją wysyła.)"
                )
            } else {
                format!(
                    "(It wakes this conversation no more: {limit} wakes in an hour are the most. It waits for the user \
                     — Resume sends it.)"
                )
            };
        }
        WakeHeld::Archived => {
            out += "\n\n";
            out += pick(
                "(Ta rozmowa jest zarchiwizowana: wiadomość czeka na użytkownika — Wznów ją wysyła.)",
                "(This conversation is archived: the message waits for the user — Resume sends it.)",
            );
        }
        WakeHeld::No => {}
    }
    out
}

/// The sub-conversation a message's Markdown wakes its conversation for: its first line starts
/// with "↩" and white space and names a page in [`folder`] as its first link → that page
/// ("AI/…", an alias, heading or ".md" left out); "" otherwise.
pub fn wake_source(markdown: &str) -> String {
    let first = trimmed(markdown.split('\n').next().unwrap_or(""));
    let Some(rest) = first.strip_prefix('↩') else {
        return String::new();
    };
    if !rest.chars().next().is_some_and(crate::qt::is_space) {
        return String::new();
    }
    let Some(open) = first.find("[[") else {
        return String::new();
    };
    let Some(close) = first[open + 2..].find("]]").map(|c| open + 2 + c) else {
        return String::new();
    };
    let target = link_target(&first[open..close + 2]);
    if in_folder(&target) {
        target
    } else {
        String::new()
    }
}

pattern!(PROMPT_ABOUT, r"[ \t]*\(\[\[[^\[\]]+\]\]\)[ \t]*$");

/// The user's questions, newest first, as the field gets them back: their text without the
/// pictures they embed and without the first question's link to the page it is about, each once.
pub fn prompts(conversation: &Conversation) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let messages = &conversation.messages;
    for i in (0..messages.len()).rev() {
        let m = &messages[i];
        if m.role != Role::User {
            continue;
        }
        let mut text = without_pictures(&m.text);
        if !messages[..i].iter().any(|before| before.role == Role::User) {
            // (The first question's link to the page it is about went along by itself.)
            let end = text.find('\n');
            let first = PROMPT_ABOUT
                .replace_all(&text[..end.unwrap_or(text.len())], "")
                .into_owned();
            text = match end {
                None => first,
                Some(e) => first + &text[e..],
            };
        }
        let text = trimmed(&text).to_owned();
        if !text.is_empty() && !out.contains(&text) {
            out.push(text);
        }
    }
    out
}

/// A message as a quote for the next one: its lines after "> " (pictures out), a blank line
/// after it; "" for a message of nothing but pictures.
pub fn quoted(markdown: &str) -> String {
    let text = without_pictures(markdown);
    let text = trimmed(&text);
    if text.is_empty() {
        return String::new();
    }
    let lines: Vec<String> = split_lines(text)
        .iter()
        .map(|l| {
            if trimmed(l).is_empty() {
                ">".to_owned()
            } else {
                format!("> {l}")
            }
        })
        .collect();
    lines.join("\n") + "\n\n"
}

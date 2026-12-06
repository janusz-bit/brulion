//! `codeai.h`/`codeai.cpp`.

use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::LazyLock;

use brulion_ai::{Request, text_message};
use brulion_chat::{Conversation, Role, without_pictures};
use brulion_qt::{from_utf8, left, simplified};
use brulion_qtjson::{Object, Value, parse};
use brulion_util::strings::{cut_length, utf16_len};
use brulion_util::unicode::{is_letter_or_number, to_lower};
use regex::Regex;

use crate::prompts;

const TRUNCATED: &str = "\n[truncated]";
const EARLIER_LEFT_OUT: &str = "[Earlier content truncated]\n\n";
const CONTENT_CUT: &str = "\n[Content truncated]\n";
/// Between two messages of a title's question.
const SEPARATOR: &str = "\n\n";

/// A request of `system` and one user message, answered at once ("low": the model on the device
/// does not think first), at most `max_tokens` long.
fn ask(system: &str, prompt: &str, max_tokens: i64) -> Request {
    Request {
        system: system.to_string(),
        messages: vec![text_message("user", prompt)],
        effort: "low".to_string(),
        max_tokens,
        ..Request::default()
    }
}

fn is_high_surrogate(unit: u16) -> bool {
    (0xD800..0xDC00).contains(&unit)
}

fn is_low_surrogate(unit: u16) -> bool {
    (0xDC00..0xE000).contains(&unit)
}

/// `text` cut to at most `max` characters (UTF-16 units, never between the two halves of a
/// surrogate pair), and then "\n[truncated]" when it was longer.
pub fn bounded(text: &str, max: usize) -> String {
    if utf16_len(text) <= max {
        return text.to_string();
    }
    format!("{}{TRUNCATED}", &text[..cut_length(text, max)])
}

/// `text` within `max` characters: as it is, or its start and its end (half of the room each, the
/// start's half the larger) around "\n[Content truncated]\n" — never between the halves of a
/// character; "" when not even that fits.
pub fn head_and_tail(text: &str, max: usize) -> String {
    head_and_tail_signed(text, i64::try_from(max).unwrap_or(i64::MAX))
}

fn head_and_tail_signed(text: &str, max: i64) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() as i64 <= max {
        return text.to_string();
    }
    let cut = utf16_len(CONTENT_CUT) as i64;
    if max <= cut {
        return String::new();
    }
    // (At least one character of room: `head` is never 0.)
    let room = max - cut;
    let half = (room + 1) / 2;
    let mut head = half as usize;
    if head > 0 && is_high_surrogate(units[head - 1]) {
        head -= 1;
    }
    let mut tail = (room - half) as usize;
    if tail > 0 && is_low_surrogate(units[units.len() - tail]) {
        tail -= 1;
    }
    format!(
        "{}{CONTENT_CUT}{}",
        String::from_utf16_lossy(&units[..head]),
        String::from_utf16_lossy(&units[units.len() - tail..])
    )
}

/// The longest answers asked for (tokens): a commit message, a pull request's text, a name.
pub const MAX_COMMIT_TOKENS: i64 = 1000;
pub const MAX_PULL_REQUEST_TOKENS: i64 = 2000;
pub const MAX_NAME_TOKENS: i64 = 100;

/// The answer as lines to read: CRLF made LF, trimmed, a fence around all of it taken off (its
/// first line "```lang" and its last "```"; a fence elsewhere stays: the readers skip its lines).
fn unwrapped(answer: &str) -> String {
    let text = answer.replace("\r\n", "\n");
    let trimmed = text.trim();
    let lines: Vec<&str> = trimmed.split('\n').collect();
    // ("```" alone is both: nothing is left of it.)
    if lines[0].starts_with("```") && lines[lines.len() - 1].trim() == "```" {
        if lines.len() < 3 {
            return String::new();
        }
        return lines[1..lines.len() - 1].join("\n").trim().to_string();
    }
    trimmed.to_string()
}

/// An answer in JSON: its object (empty for an array). One that starts as an object and is none:
/// an empty object (nothing to read). Anything else — "[WIP] Fix sync" too —: `None` (text).
fn json_answer(text: &str) -> Option<Object> {
    if !text.starts_with('{') && !text.starts_with('[') {
        return None;
    }
    let parsed = parse(text.as_bytes());
    if parsed.is_err() && text.starts_with('[') {
        return None;
    }
    Some(match parsed {
        Ok(Value::Object(object)) => object,
        _ => Object::new(),
    })
}

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a pattern")
}

// (`\s` of these patterns is ASCII's: `QRegularExpression` without the Unicode option.)
static HEADING: LazyLock<Regex> = LazyLock::new(|| pattern(r"^#+(?-u:\s)*"));
static LABEL: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?i)^\**(?-u:\s)*(?:title|tytuł)(?-u:\s)*\**(?-u:\s)*:(?-u:\s)*\**(?-u:\s)*")
});

/// `line` without a heading's "#" in front.
fn without_heading(line: &str) -> String {
    HEADING.replace(line.trim(), "").into_owned()
}

/// What wraps a line: bold, quotes, backticks; the first and the last end.
const PAIRS: [(&str, &str); 8] = [
    ("**", "**"),
    ("\"", "\""),
    ("'", "'"),
    ("`", "`"),
    ("„", "”"),
    ("“", "”"),
    ("«", "»"),
    ("»", "«"),
];

/// `line` without what wraps it: a heading's "#", bold, quotes and backticks around it.
fn unwrapped_line(line: &str) -> String {
    let mut line = without_heading(line);
    let mut again = true;
    while again {
        again = false;
        for (open, close) in PAIRS {
            // (One quote alone is both ends: it goes, and with nothing left, so does the line.)
            if line.starts_with(open) && line.ends_with(close) {
                let room =
                    utf16_len(&line) as i64 - utf16_len(open) as i64 - utf16_len(close) as i64;
                // (`QString::mid` with a negative length: all that is left.)
                let inner = if room >= 0 {
                    &line[open.len()..line.len() - close.len()]
                } else {
                    &line[open.len()..]
                };
                line = inner.trim().to_string();
                again = true;
            }
        }
    }
    line
}

/// `line` without a label ("Title:", "**Tytuł:**") in front, then unwrapped.
fn without_label(line: &str) -> String {
    let heading = without_heading(line);
    unwrapped_line(&LABEL.replace(&heading, ""))
}

/// The first line with words of `text`, and what comes after it (trimmed).
fn first_line(text: &str) -> (String, String) {
    let lines: Vec<&str> = text.split('\n').collect();
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("```") {
            continue;
        }
        return (
            trimmed.to_string(),
            lines[i + 1..].join("\n").trim().to_string(),
        );
    }
    (String::new(), String::new())
}

/// A title as said: single spaces, no trailing period, comma, colon, semicolon or ellipsis; ""
/// when it has no letter or digit ("***", a quote alone).
fn tidy_title(title: &str) -> String {
    let simple = simplified(title);
    let title = simple.trim_end_matches(['.', ',', ';', ':', '…']);
    // (The C++ asks each UTF-16 unit: a letter outside the basic plane is two surrogates, none.)
    if title
        .chars()
        .any(|c| c.len_utf16() == 1 && is_letter_or_number(c))
    {
        title.to_string()
    } else {
        String::new()
    }
}

// ---- A commit message ------------------------------------------------------------------------

/// The most characters of a diff a question sends (a commit's changes, a branch's diff).
pub const MAX_PATCH: usize = 60000;

/// The commit message for `patch` (the checked files' changes) on `branch` ("" a detached HEAD):
/// the subject line, a blank line and a body when needed, plain text in the language of the
/// changes.
pub fn commit_message(branch: &str, patch: &str) -> Request {
    let branch = if branch.is_empty() {
        "(detached HEAD)"
    } else {
        branch
    };
    ask(
        prompts::COMMIT_SYSTEM,
        &format!(
            "Branch: {branch}\n\nThe changes (git diff):\n\n{}",
            bounded(patch, MAX_PATCH)
        ),
        MAX_COMMIT_TOKENS,
    )
}

// ---- A pull request --------------------------------------------------------------------------

/// What a branch has that its base has not.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BranchRange {
    /// The base compared with ("origin/main").
    pub base: String,
    /// The branch.
    pub head: String,
    /// `git log base..HEAD` (a line per commit, its message's body under it).
    pub commits: String,
    /// `git diff --stat base...HEAD`.
    pub stat: String,
    /// `git diff base...HEAD`.
    pub patch: String,
    /// The repository's (`.github/pull_request_template.md` …; "" none).
    pub pull_request_template: String,
    /// The coding thread's messages ([`title_context`]; "" none).
    pub conversation: String,
}

pub const MAX_COMMITS: usize = 12000;
pub const MAX_STAT: usize = 6000;
pub const MAX_TEMPLATE: usize = 6000;

/// The title and description of a pull request of `range`: the title on the first line, then the
/// description in Markdown ("## Summary", "## Testing"; the repository's template's headings when
/// it has one) — the commits, the diff and the template as data.
pub fn pull_request(range: &BranchRange) -> Request {
    let has_template = !range.pull_request_template.trim().is_empty();
    // (The repository's template: its headings and checklist instead of ours.)
    let layout = if has_template {
        prompts::PR_LAYOUT_TEMPLATE
    } else {
        prompts::PR_LAYOUT_PLAIN
    };
    let system = format!(
        "{}{layout}{}",
        prompts::PR_SYSTEM_HEAD,
        prompts::PR_SYSTEM_TAIL
    );
    let mut prompt = format!(
        "Base branch: {}\nHead branch: {}\n\nCommits:\n{}\n\nDiff stat:\n{}\n\nDiff:\n{}",
        range.base,
        range.head,
        bounded(&range.commits, MAX_COMMITS),
        bounded(&range.stat, MAX_STAT),
        bounded(&range.patch, MAX_PATCH)
    );
    if has_template {
        prompt.push_str("\n\nPull request template:\n");
        prompt.push_str(&bounded(&range.pull_request_template, MAX_TEMPLATE));
    }
    if !range.conversation.trim().is_empty() {
        prompt.push_str("\n\nThe coding thread's conversation:\n");
        prompt.push_str(&bounded(&range.conversation, MAX_TITLE_CONTEXT));
    }
    prompt.push_str("\n\nNow write the title and the description of these changes.");
    ask(&system, &prompt, MAX_PULL_REQUEST_TOKENS)
}

/// The pull request template of the work tree `root` where GitHub looks for one — `.github/`, the
/// root, `docs/`; `pull_request_template.md` in either case — its first [`MAX_TEMPLATE`] + 1
/// characters, so [`pull_request`] sees it was longer ("" none).
pub fn pull_request_template_in(root: &str) -> String {
    if root.is_empty() {
        return String::new();
    }
    for folder in [".github/", "", "docs/"] {
        for name in ["pull_request_template.md", "PULL_REQUEST_TEMPLATE.md"] {
            let path = Path::new(root).join(format!("{folder}{name}"));
            // (`QFile::open` fails on a folder.)
            let Ok(file) = File::open(&path) else {
                continue;
            };
            if file.metadata().is_ok_and(|m| m.is_dir()) {
                continue;
            }
            let mut bytes = Vec::new();
            let _ = file.take(MAX_TEMPLATE as u64 * 4).read_to_end(&mut bytes);
            return left(&from_utf8(&bytes), MAX_TEMPLATE + 1).to_string();
        }
    }
    String::new()
}

/// The answer to [`pull_request`], read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PullRequestText {
    /// One line; "" when the answer gives none.
    pub title: String,
    /// Markdown, trimmed ("" none).
    pub body: String,
}

/// The answer to [`pull_request`]: its first line the title (a heading's "#", a "Title:" label,
/// quotes and a trailing period taken off), the rest the description; a JSON object {title, body}
/// read as such; a fence around all of it taken off.
pub fn read_pull_request(answer: &str) -> PullRequestText {
    let text = unwrapped(answer);
    if let Some(json) = json_answer(&text) {
        let title = tidy_title(&without_label(
            &first_line(&json.value("title").to_qstring()).0,
        ));
        return PullRequestText {
            title,
            body: unwrapped(&json.value("body").to_qstring()),
        };
    }
    let (line, body) = first_line(&text);
    let title = tidy_title(&without_label(&line));
    if title.is_empty() {
        return PullRequestText::default();
    }
    PullRequestText { title, body }
}

// ---- A branch name ---------------------------------------------------------------------------

/// The longest name [`read_branch_name`] takes (more is a sentence, not a name).
pub const MAX_BRANCH_CHARS: usize = 64;
/// The most characters of the thread's first message a question sends.
pub const MAX_MESSAGE: usize = 8000;

/// How a new worktree's branch is named (T3 Code's modes): `semantic` — a conventional prefix the
/// AI picks ([`SEMANTIC_TYPES`]: feat/…, fix/…); `instructions` — the user's own rules, as data.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BranchNaming {
    pub semantic: bool,
    pub instructions: String,
}

pub const MAX_BRANCH_INSTRUCTIONS: usize = 2000;
/// The prefixes a semantic name may start with.
pub const SEMANTIC_TYPES: [&str; 10] = [
    "feat", "fix", "docs", "refactor", "test", "chore", "perf", "style", "build", "ci",
];

/// A short branch name for the work `message` asks for (a new worktree thread's first message): a
/// few lowercase words joined by hyphens, without a prefix — the app adds its own —, or with
/// `naming.semantic` after one of [`SEMANTIC_TYPES`] ("feat/add-dark-mode"); `naming.instructions`
/// the user's rules for it.
pub fn branch_name(message: &str, naming: &BranchNaming) -> Request {
    // (Semantic: one conventional type, a slash, the words; else the words alone.)
    let shape = if naming.semantic {
        let types: Vec<String> = SEMANTIC_TYPES.iter().map(|t| format!("{t}/")).collect();
        format!(
            "{}{}{}",
            prompts::BRANCH_SEMANTIC_HEAD,
            types.join(", "),
            prompts::BRANCH_SEMANTIC_TAIL
        )
    } else {
        prompts::BRANCH_PLAIN.to_string()
    };
    let rules = if naming.instructions.trim().is_empty() {
        String::new()
    } else {
        format!(
            "The user's rules for branch names:\n{}\n\n",
            bounded(naming.instructions.trim(), MAX_BRANCH_INSTRUCTIONS)
        )
    };
    ask(
        &format!(
            "You name git branches. {shape}{}",
            prompts::BRANCH_SYSTEM_TAIL
        ),
        &format!(
            "{rules}The user's message:\n{}",
            bounded(message, MAX_MESSAGE)
        ),
        MAX_NAME_TOKENS,
    )
}

/// The name the answer to [`branch_name`] gives: its first line or a JSON object's `branch`, with a
/// fence, quotes, a label ("Branch: …") and a prefix ("feature/…") taken off; "" when it gives none
/// or more than a name (over [`MAX_BRANCH_CHARS`]). Not yet a git branch name: the app makes one of
/// it. `semantic`: a prefix of [`SEMANTIC_TYPES`] kept ("fix/cart-total", lowercased); any other
/// taken off.
pub fn read_branch_name(answer: &str, semantic: bool) -> String {
    let text = unwrapped(answer);
    let mut line = match json_answer(&text) {
        Some(json) => json.value("branch").to_qstring().trim().to_string(),
        None => first_line(&text).0,
    };
    // ("Branch name: x", "Here is a name for it: x" — a branch name has no ": ".)
    if let Some(colon) = line.rfind(": ") {
        line = line[colon + 2..].to_string();
    }
    let line = unwrapped_line(&line);
    // ("feature/x", "brulion/x": the app's prefix is its own; semantic: "fix/x" keeps its type.)
    let fields: Vec<&str> = line.split('/').collect();
    let words = fields[fields.len() - 1].trim();
    let kind = if fields.len() >= 2 {
        to_lower(fields[fields.len() - 2].trim())
    } else {
        String::new()
    };
    let typed = semantic && !words.is_empty() && SEMANTIC_TYPES.contains(&kind.as_str());
    let name = if typed {
        format!("{kind}/{words}")
    } else {
        words.to_string()
    };
    if utf16_len(&name) > MAX_BRANCH_CHARS {
        return String::new();
    }
    name
}

// ---- A thread's title ------------------------------------------------------------------------

pub const MAX_TITLE_CONTEXT: usize = 8000;
pub const MAX_TITLE_MESSAGE: usize = 2000;
/// The longest title [`read_title`] gives (a conversation page's name: `brulion_chat::page_title`'s).
pub const MAX_TITLE_CHARS: usize = 60;

/// A message of a thread as its title's question shows it.
struct Section {
    /// "USER:\n" | "ASSISTANT:\n"
    prefix: &'static str,
    text: String,
    user: bool,
}

/// The messages with words, pictures left out.
fn sections_of(conversation: &Conversation) -> Vec<Section> {
    let mut sections = Vec::new();
    for m in &conversation.messages {
        let text = without_pictures(&m.text).trim().to_string();
        let user = m.role == Role::User;
        if !text.is_empty() {
            sections.push(Section {
                prefix: if user { "USER:\n" } else { "ASSISTANT:\n" },
                text,
                user,
            });
        }
    }
    sections
}

/// The sections chosen within [`MAX_TITLE_CONTEXT`], in their order.
struct Selection {
    sections: Vec<Section>,
    chosen: Vec<String>,
    remaining: i64,
    cut: bool,
}

impl Selection {
    fn new(sections: Vec<Section>) -> Self {
        let chosen = vec![String::new(); sections.len()];
        Self {
            sections,
            chosen,
            remaining: MAX_TITLE_CONTEXT as i64 - utf16_len(EARLIER_LEFT_OUT) as i64,
            cut: false,
        }
    }

    /// The newest sections of the user (`user`) or of the AI, newest first, each at most
    /// [`MAX_TITLE_MESSAGE`] (`keep`: that much left for what comes after them).
    fn add_newest(&mut self, user: bool, keep: i64) {
        for i in (0..self.sections.len()).rev() {
            if self.sections[i].user == user {
                let budget = (MAX_TITLE_MESSAGE as i64).min(self.remaining - keep);
                self.add(i, budget);
            }
        }
    }

    /// Section `i` (unless chosen already), its start and end within `budget` and what is left.
    fn add(&mut self, i: usize, budget: i64) {
        let s = &self.sections[i];
        let room =
            budget.min(self.remaining) - utf16_len(s.prefix) as i64 - utf16_len(SEPARATOR) as i64;
        let contents = head_and_tail_signed(&s.text, room);
        if !self.chosen[i].is_empty() || contents.is_empty() {
            return;
        }
        self.cut = self.cut || utf16_len(&contents) < utf16_len(&s.text);
        self.chosen[i] = format!("{}{contents}", s.prefix);
        self.remaining -= utf16_len(&self.chosen[i]) as i64 + utf16_len(SEPARATOR) as i64;
    }

    fn first_of_user(&self) -> usize {
        self.sections
            .iter()
            .position(|s| s.user)
            .unwrap_or(self.sections.len())
    }

    /// The chosen ones joined, [`EARLIER_LEFT_OUT`] first when something was left out or cut.
    fn text(&self) -> String {
        let out: Vec<&str> = self
            .chosen
            .iter()
            .filter(|c| !c.is_empty())
            .map(String::as_str)
            .collect();
        if out.is_empty() {
            return String::new();
        }
        let lead = if self.cut || out.len() < self.sections.len() {
            EARLIER_LEFT_OUT
        } else {
            ""
        };
        format!("{lead}{}", out.join(SEPARATOR))
    }
}

/// The thread's messages for its title, at most [`MAX_TITLE_CONTEXT`] characters: "USER:" and
/// "ASSISTANT:" sections in their order — its first user message, then the newest user messages,
/// then the newest answers, each at most [`MAX_TITLE_MESSAGE`] (a longer one keeps its start and
/// end) —, pictures left out, "[Earlier content truncated]" first when something was left out or
/// cut; "" for a conversation without words.
pub fn title_context(conversation: &Conversation) -> String {
    // Its first question, the newest questions (room kept for answers), the newest answers.
    let mut selection = Selection::new(sections_of(conversation));
    let first = selection.first_of_user();
    if first < selection.sections.len() {
        selection.add(first, MAX_TITLE_MESSAGE as i64);
    }
    selection.add_newest(true, MAX_TITLE_MESSAGE as i64);
    selection.add_newest(false, 0);
    selection.text()
}

/// A title for the thread whose messages are `context` ([`title_context`]), named `previous_title`
/// now, of the project `project` (which the title leaves out): kept when it is accurate, else a
/// better one — the subject and the outcome, in the language of the user's messages.
pub fn thread_title(previous_title: &str, project: &str, context: &str) -> Request {
    let mut prompt = String::new();
    if !project.trim().is_empty() {
        prompt.push_str(&format!("The project: {}\n", project.trim()));
    }
    prompt.push_str(&format!(
        "The title now: {}\n\nThe thread:\n{context}",
        previous_title.trim()
    ));
    ask(prompts::TITLE_SYSTEM, &prompt, MAX_NAME_TOKENS)
}

/// The title the answer to [`thread_title`] gives: its first line or a JSON object's `title`, with
/// a fence, a heading's "#", a label, quotes and trailing punctuation taken off, its spaces made
/// single, at most [`MAX_TITLE_CHARS`] (cut at a word); "" none.
pub fn read_title(answer: &str) -> String {
    let text = unwrapped(answer);
    let line = match json_answer(&text) {
        Some(json) => first_line(&json.value("title").to_qstring()).0,
        None => first_line(&text).0,
    };
    let title = tidy_title(&without_label(&line));
    let units: Vec<u16> = title.encode_utf16().collect();
    if units.len() <= MAX_TITLE_CHARS {
        return title;
    }
    // At a word, when there is one in the second half.
    let space = units[..=MAX_TITLE_CHARS].iter().rposition(|&u| u == 0x20);
    let mut end = match space {
        Some(at) if at > MAX_TITLE_CHARS / 2 => at,
        _ => MAX_TITLE_CHARS,
    };
    if end > 0 && is_high_surrogate(units[end - 1]) {
        end -= 1;
    }
    tidy_title(&String::from_utf16_lossy(&units[..end]))
}

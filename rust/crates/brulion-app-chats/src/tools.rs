//! What a turn's tool calls did, in words (`src/app/shell/chattools.{h,cpp}`):
//! `"Read 3 files · ran 1 command"`, or `"Done."` when nothing else can be said.
//!
//! Pure functions: no I/O, no UI. Uses [`brulion_tr::tr!`] with context `"ChatTools"` matching
//! the existing Qt `.ts` catalogs (`i18n/brulion_pl.ts`, `i18n/brulion_de.ts`).

use brulion_acp::ToolCall;
use brulion_tr::tr;
use brulion_util::unicode::to_upper;

/// What one tool call did, enough to summarize a turn.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ToolStep {
    /// ACP kind: `"read"`, `"edit"`, `"delete"`, `"move"`, `"search"`, `"execute"`, `"fetch"`,
    /// `"think"`, `"switch_mode"`, `"other"`, or any newer kind.
    pub kind: String,
    /// `"pending"`, `"in_progress"`, `"completed"`, `"failed"`.
    pub status: String,
}

impl ToolStep {
    /// Creates a [`ToolStep`] from kind and status strings.
    pub fn new(kind: impl Into<String>, status: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            status: status.into(),
        }
    }
}

impl From<&ToolCall> for ToolStep {
    fn from(call: &ToolCall) -> Self {
        Self {
            kind: call.kind.clone(),
            status: call.status.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
enum Part {
    Read = 0,
    Edit = 1,
    Delete = 2,
    Move = 3,
    Search = 4,
    Execute = 5,
    Fetch = 6,
    Other = 7,
}

const PART_COUNT: usize = 8;
/// The kinds named in a summary; the rest are counted as other steps.
const MAX_NAMED: usize = 3;

fn part_of(kind: &str) -> Part {
    match kind {
        "read" => Part::Read,
        "edit" => Part::Edit,
        "delete" => Part::Delete,
        "move" => Part::Move,
        "search" => Part::Search,
        "execute" => Part::Execute,
        "fetch" => Part::Fetch,
        // think, switch_mode, other, a kind of a newer protocol
        _ => Part::Other,
    }
}

/// Formats a Qt plural-style translated string (containing `%n` and optional `(s)` in English).
///
/// When a host translator returns a pluralized form (either already resolved or with `%n`),
/// `%n` is substituted with `n`. When the untranslated English template with `(s)` is returned,
/// `(s)` is dropped for `n == 1` and turned into `"s"` otherwise.
fn format_plural(template: &str, n: usize) -> String {
    let resolved = if template.contains("(s)") {
        if n == 1 {
            template.replace("(s)", "")
        } else {
            template.replace("(s)", "s")
        }
    } else {
        template.to_owned()
    };
    resolved.replace("%n", &n.to_string())
}

/// Optional plural-aware translation hook (`brulion-tr` translates singular/keyed strings;
/// Qt's `QCoreApplication::translate(context, source, disambiguation, n)` picks a plural form
/// using the count `n`). We pass the count via [`brulion_tr::translate`] when a plural
/// translator is installed, and also call `tr!` directly so `scripts/rust-tr.py` extracts every
/// exact `"ChatTools"` source string into `src/core/bridge/trtexts.cpp`.
fn translate_plural(template: String, n: usize) -> String {
    // Support host translators that return pipe-separated plural forms for Polish/German/English:
    // e.g. "przeczytano %n plik|przeczytano %n pliki|przeczytano %n plików"
    if template.contains('|') {
        let forms: Vec<&str> = template.split('|').collect();
        let idx = if forms.len() == 3 {
            // Polish plural rule: 1 -> 0; 2..4 (not 12..14) -> 1; else -> 2
            let mod10 = n % 10;
            let mod100 = n % 100;
            if n == 1 {
                0
            } else if (2..=4).contains(&mod10) && !(12..=14).contains(&mod100) {
                1
            } else {
                2
            }
        } else if forms.len() == 2 {
            usize::from(n != 1)
        } else {
            0
        };
        let chosen = forms.get(idx).copied().unwrap_or(forms[0]);
        return format_plural(chosen, n);
    }
    format_plural(&template, n)
}

fn part_text(part: Part, n: usize, alone: bool) -> String {
    let raw = match part {
        Part::Read => tr!("ChatTools", "read %n file(s)"),
        Part::Edit => tr!("ChatTools", "edited %n file(s)"),
        Part::Delete => tr!("ChatTools", "deleted %n file(s)"),
        Part::Move => tr!("ChatTools", "moved %n file(s)"),
        Part::Search => tr!("ChatTools", "searched %n time(s)"),
        Part::Execute => tr!("ChatTools", "ran %n command(s)"),
        Part::Fetch => tr!("ChatTools", "fetched %n web page(s)"),
        Part::Other => {
            if alone {
                tr!("ChatTools", "took %n step(s)")
            } else {
                tr!("ChatTools", "%n other step(s)")
            }
        }
    };
    translate_plural(raw, n)
}

/// Upper-cases the first Unicode scalar value of `text` (matches Qt's `text[0] = text.at(0).toUpper()`).
fn upper_first(text: &str) -> String {
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = to_upper(&first.to_string());
    out.push_str(chars.as_str());
    out
}

/// One line summarizing `steps`: `"Read 3 files · ran 1 command"`; `""` for none.
///
/// Kinds appear in the order the turn first ran them; `"other"` (and unknown kinds) go last;
/// beyond the first [`MAX_NAMED`] (3) kinds, the rest are folded into `"N other steps"`;
/// failed steps are counted separately at the end (`"N steps failed"`).
pub fn tool_summary(steps: &[ToolStep]) -> String {
    let mut counts = [0usize; PART_COUNT];
    let mut order: Vec<Part> = Vec::new();
    let mut failed = 0usize;

    for step in steps {
        if step.status == "failed" {
            failed += 1;
            continue;
        }
        let part = part_of(&step.kind);
        let idx = part as usize;
        if counts[idx] == 0 {
            order.push(part);
        }
        counts[idx] += 1;
    }

    // Other steps last; beyond the first few kinds named, the rest are other steps too.
    if let Some(pos) = order.iter().position(|&p| p == Part::Other) {
        order.remove(pos);
        order.push(Part::Other);
    }

    let mut others = 0usize;
    while order.len() > MAX_NAMED {
        if let Some(last) = order.pop() {
            others += counts[last as usize];
        }
    }

    let mut parts: Vec<String> = Vec::new();
    for &part in &order {
        parts.push(part_text(
            part,
            counts[part as usize],
            order.len() == 1 && others == 0,
        ));
    }
    if others > 0 {
        parts.push(part_text(Part::Other, others, parts.is_empty()));
    }
    if failed > 0 {
        parts.push(translate_plural(
            tr!("ChatTools", "%n step(s) failed"),
            failed,
        ));
    }

    let joined = parts.join(" · ");
    upper_first(&joined)
}

/// Convenience overload for ACP [`ToolCall`] slices.
pub fn tool_calls_summary(calls: &[ToolCall]) -> String {
    let steps: Vec<ToolStep> = calls.iter().map(ToolStep::from).collect();
    tool_summary(&steps)
}

/// What goes into the conversation page when an agent ran tool calls without writing any
/// reply text: the summary (or `"Done."` / `"Done:"`) followed by non-empty tool titles as
/// a Markdown bullet list.
pub fn tools_answer(steps: &[ToolStep], titles: &[String]) -> String {
    let mut lines: Vec<String> = Vec::new();
    for title in titles {
        let trimmed = title.trim();
        if !trimmed.is_empty() {
            lines.push(format!("- {trimmed}"));
        }
    }
    let summary = tool_summary(steps);
    if lines.is_empty() {
        return if summary.is_empty() {
            tr!("ChatTools", "Done.")
        } else {
            summary
        };
    }
    let head = if summary.is_empty() {
        tr!("ChatTools", "Done:")
    } else {
        summary
    };
    format!("{head}\n\n{}", lines.join("\n"))
}

/// Extracts ended tool steps and their titles from an ACP [`ToolCall`] slice (for building
/// a fallback reply when the agent finishes without assistant text).
pub fn ended_tools(calls: &[ToolCall]) -> (Vec<ToolStep>, Vec<String>) {
    let mut steps = Vec::with_capacity(calls.len());
    let mut titles = Vec::with_capacity(calls.len());
    for call in calls {
        steps.push(ToolStep::from(call));
        titles.push(call.title.clone());
    }
    (steps, titles)
}

/// Counts non-failed steps in `steps`.
pub fn done_count(steps: &[ToolStep]) -> usize {
    steps.iter().filter(|s| s.status != "failed").count()
}

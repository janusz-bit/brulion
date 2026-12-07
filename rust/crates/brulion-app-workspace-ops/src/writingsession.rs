//! Editor AI writing assistant session (`src/app/shell/writingsession.h/.cpp`): manages one
//! Rewrite / Continue / Summarize request over [`brulion_writing`] and a lent [`WritingHost`],
//! streaming partial answers through a 100 ms throttle timer, producing word-by-word HTML diffs,
//! and computing byte-offset edits (R5) for the editor.

use brulion_ai::{Partial, Reply, Request, Settings};
use brulion_aireport::model_description;
use brulion_qt::{number_f, to_html_escaped};
use brulion_tr::tr;
use brulion_util::strings::utf16_len;
use brulion_writing::{
    Action, ChangeKind, Edit, Input, MAX_TEXT, action_from, action_name, clean, diff, edit,
    preset_instruction, presets, problem, request,
};

/// Throttle interval (ms) for updating `result` from streamed partial text.
pub const PARTIAL_TIMER_MS: u32 = 100;

/// RGBA color passed to [`WritingSession::changes_html`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RgbaColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    /// Alpha in `0.0..=1.0`.
    pub a: f64,
}

impl RgbaColor {
    pub const fn rgba(r: u8, g: u8, b: u8, a: f64) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    fn css(&self) -> String {
        format!(
            "rgba({},{},{},{})",
            self.r,
            self.g,
            self.b,
            number_f(self.a, 2)
        )
    }
}

/// Host capabilities required by [`WritingSession`] (replaces `Workspace` + `WorkspaceExtensions`).
pub trait WritingHost {
    /// Whether a notebook is currently open.
    fn is_open(&self) -> bool;
    /// Current AI provider/model settings (`Settings → AI`).
    fn ai_settings(&self) -> Settings;
    /// Starts an AI request and returns a unique transport handle.
    ///
    /// The host delivers streaming updates to [`WritingSession::on_partial`] and completion to
    /// [`WritingSession::on_reply`] using the returned handle.
    fn send_ai(&mut self, request: Request) -> u64;
    /// Cancels an in-flight request previously started by [`Self::send_ai`].
    fn stop_ai(&mut self, transport_id: u64);
}

/// Parameters for [`WritingSession::start`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WritingStartParams<'a> {
    pub action: &'a str,
    pub preset: &'a str,
    pub instruction: &'a str,
    pub text: &'a str,
    pub before: &'a str,
    pub after: &'a str,
    pub page: &'a str,
    pub inline_text: bool,
}

/// Target range inside one block's edit text for [`WritingSession::start_inline`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InlineTarget<'a> {
    pub row: i32,
    pub edit_text: &'a str,
    /// Byte offset (R5).
    pub from: usize,
    /// Byte offset (R5).
    pub to: usize,
    pub page: &'a str,
}

/// Selected blocks target for [`WritingSession::start_blocks`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BlocksTarget<'a> {
    pub markdown: &'a str,
    pub first_row: i32,
    pub last_row: i32,
    pub page: &'a str,
}

/// Source-mode text target for [`WritingSession::start_source`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SourceTarget<'a> {
    pub source: &'a str,
    /// Byte offset (R5).
    pub from: usize,
    /// Byte offset (R5).
    pub to: usize,
    pub page: &'a str,
}

/// Signals emitted by [`WritingSession`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WritingEvent {
    StateChanged,
    ResultChanged,
    StartPartialTimer(u32),
    StopPartialTimer,
}

fn floor_boundary(text: &str, at: usize) -> usize {
    let mut i = at.min(text.len());
    while !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// One session of the editor's AI writing assistant (`brulion::shell::WritingSession`).
#[derive(Debug, Clone)]
pub struct WritingSession {
    input: Input,
    preset: String,
    instruction: String,
    state: String,
    result: String,
    error: String,
    raw: String,
    target: String,
    row: i32,
    first_row: i32,
    base: String,
    from: usize,
    to: usize,
    choosing: bool,
    request_seq: u64,
    active_transport: Option<u64>,
    partial_timer_active: bool,
    events: Vec<WritingEvent>,
}

impl Default for WritingSession {
    fn default() -> Self {
        Self::new()
    }
}

impl WritingSession {
    pub fn new() -> Self {
        Self {
            input: Input::default(),
            preset: String::new(),
            instruction: String::new(),
            state: String::new(),
            result: String::new(),
            error: String::new(),
            raw: String::new(),
            target: String::new(),
            row: -1,
            first_row: -1,
            base: String::new(),
            from: 0,
            to: 0,
            choosing: false,
            request_seq: 0,
            active_transport: None,
            partial_timer_active: false,
            events: Vec::new(),
        }
    }

    pub fn state(&self) -> &str {
        &self.state
    }

    pub fn action(&self) -> &'static str {
        action_name(self.input.action)
    }

    pub fn preset(&self) -> &str {
        &self.preset
    }

    pub fn instruction(&self) -> &str {
        &self.instruction
    }

    pub fn original(&self) -> &str {
        &self.input.text
    }

    pub fn result(&self) -> &str {
        &self.result
    }

    pub fn error(&self) -> &str {
        &self.error
    }

    pub fn on_device(&self, host: Option<&(dyn WritingHost + '_)>) -> bool {
        host.is_some_and(|h| h.ai_settings().provider == "local")
    }

    pub fn presets(&self) -> Vec<&'static str> {
        presets()
    }

    pub fn target(&self) -> &str {
        &self.target
    }

    pub fn row(&self) -> i32 {
        self.row
    }

    pub fn first_row(&self) -> i32 {
        self.first_row
    }

    pub fn base_text(&self) -> &str {
        &self.base
    }

    pub fn choosing(&self) -> bool {
        self.choosing
    }

    pub fn partial_timer_active(&self) -> bool {
        self.partial_timer_active
    }

    /// Model description string for AI response reports (English).
    pub fn model_name(&self, host: Option<&(dyn WritingHost + '_)>) -> String {
        let desc = host
            .map(|h| model_description(&h.ai_settings()))
            .unwrap_or_else(|| "not known".to_owned());
        format!("Brulion's writing assistant · {desc}")
    }

    /// Translated UI label for a Rewrite preset id.
    pub fn preset_label(&self, preset: &str) -> String {
        match preset {
            "shorter" => tr!("brulion::shell::WritingSession", "Shorter"),
            "clearer" => tr!("brulion::shell::WritingSession", "Clearer"),
            "grammar" => tr!("brulion::shell::WritingSession", "Fix spelling and grammar"),
            "formal" => tr!("brulion::shell::WritingSession", "More formal"),
            "casual" => tr!("brulion::shell::WritingSession", "More casual"),
            "english" => tr!("brulion::shell::WritingSession", "Translate to English"),
            "polish" => tr!("brulion::shell::WritingSession", "Translate to Polish"),
            _ => preset.to_owned(),
        }
    }

    /// Starts a request on one block's edit text (`[from, to)`, whole block when empty, or up to
    /// caret for Continue).
    pub fn start_inline(
        &mut self,
        host: Option<&mut (dyn WritingHost + '_)>,
        action: &str,
        preset: &str,
        target: InlineTarget<'_>,
    ) -> bool {
        let length = target.edit_text.len();
        let mut a = floor_boundary(target.edit_text, target.from.min(target.to));
        let mut b = floor_boundary(target.edit_text, target.from.max(target.to));
        let more = action_from(action) == Action::Continue;
        if more {
            a = b;
        } else if a == b {
            a = 0;
            b = length;
        }
        self.target = "inline".to_owned();
        self.row = target.row;
        self.first_row = target.row;
        self.base = target.edit_text.to_owned();
        self.from = a;
        self.to = b;
        let text = if more {
            &target.edit_text[..b]
        } else {
            &target.edit_text[a..b]
        };
        let before = if more { "" } else { &target.edit_text[..a] };
        let after = &target.edit_text[b..];
        self.begin(
            host,
            WritingStartParams {
                action,
                preset,
                instruction: "",
                text,
                before,
                after,
                page: target.page,
                inline_text: a > 0 || b < length,
            },
        )
    }

    /// Starts a request on selected blocks (`first_row..=last_row`).
    pub fn start_blocks(
        &mut self,
        host: Option<&mut (dyn WritingHost + '_)>,
        action: &str,
        preset: &str,
        target: BlocksTarget<'_>,
    ) -> bool {
        self.target = "blocks".to_owned();
        self.row = target.last_row;
        self.first_row = target.first_row;
        self.base = target.markdown.to_owned();
        self.from = 0;
        self.to = target.markdown.len();
        self.begin(
            host,
            WritingStartParams {
                action,
                preset,
                instruction: "",
                text: target.markdown,
                before: "",
                after: "",
                page: target.page,
                inline_text: false,
            },
        )
    }

    /// Starts a request on source mode's text (`[from, to)`, or the paragraph at the caret when
    /// they meet).
    pub fn start_source(
        &mut self,
        host: Option<&mut (dyn WritingHost + '_)>,
        action: &str,
        preset: &str,
        target: SourceTarget<'_>,
    ) -> bool {
        let length = target.source.len();
        let mut a = floor_boundary(target.source, target.from.min(target.to));
        let mut b = floor_boundary(target.source, target.from.max(target.to));
        let more = action_from(action) == Action::Continue;
        if a == b && !more {
            let start = target.source[..a].rfind("\n\n");
            let end = target.source[a..].find("\n\n").map(|rel| a + rel);
            a = start.map_or(0, |s| s + 2);
            b = end.unwrap_or(length);
        }
        if more {
            a = b;
        }
        self.target = "source".to_owned();
        self.row = -1;
        self.first_row = -1;
        self.base = target.source.to_owned();
        self.from = a;
        self.to = b;
        let text = if more {
            &target.source[..b]
        } else {
            &target.source[a..b]
        };
        let before = if more { "" } else { &target.source[..a] };
        let after = &target.source[b..];
        self.begin(
            host,
            WritingStartParams {
                action,
                preset,
                instruction: "",
                text,
                before,
                after,
                page: target.page,
                inline_text: false,
            },
        )
    }

    /// Starts a direct request with explicit parameters.
    pub fn start(
        &mut self,
        mut host: Option<&mut (dyn WritingHost + '_)>,
        params: WritingStartParams<'_>,
    ) -> bool {
        self.stop(host.as_deref_mut());
        self.choosing = false;
        self.input = Input {
            action: action_from(params.action),
            instruction: String::new(),
            text: params.text.to_owned(),
            before: params.before.to_owned(),
            after: params.after.to_owned(),
            page: params.page.to_owned(),
            inline: params.inline_text,
        };
        self.preset = if self.input.action == Action::Rewrite {
            params.preset.to_owned()
        } else {
            String::new()
        };
        self.instruction = if self.preset.is_empty() {
            params.instruction.trim().to_owned()
        } else {
            self.preset_label(&self.preset)
        };
        self.input.instruction = if self.preset.is_empty() {
            params.instruction.trim().to_owned()
        } else {
            preset_instruction(&self.preset)
        };
        self.send(host)
    }

    /// Sends the same request again.
    pub fn retry(&mut self, mut host: Option<&mut (dyn WritingHost + '_)>) -> bool {
        if self.input.text.is_empty() {
            return false;
        }
        self.stop(host.as_deref_mut());
        self.send(host)
    }

    /// Sends a Rewrite of the same text with a chosen preset or custom instruction.
    pub fn rewrite_with(
        &mut self,
        mut host: Option<&mut (dyn WritingHost + '_)>,
        preset: &str,
        instruction: &str,
    ) -> bool {
        if self.input.text.is_empty() {
            return false;
        }
        self.stop(host.as_deref_mut());
        self.choosing = false;
        self.input.action = Action::Rewrite;
        self.preset = preset.to_owned();
        self.instruction = if preset.is_empty() {
            instruction.trim().to_owned()
        } else {
            self.preset_label(preset)
        };
        self.input.instruction = if preset.is_empty() {
            instruction.trim().to_owned()
        } else {
            preset_instruction(preset)
        };
        self.send(host)
    }

    /// Stops an in-flight request: keeps cleaned partial text (`"stopped"`), or resets to `""`.
    pub fn stop(&mut self, host: Option<&mut (dyn WritingHost + '_)>) {
        if self.state != "waiting" && self.state != "writing" {
            return;
        }
        self.request_seq = self.request_seq.wrapping_add(1);
        if let Some(tid) = self.active_transport.take()
            && let Some(h) = host
        {
            h.stop_ai(tid);
        }
        self.stop_partial_timer();
        let kept = clean(&self.raw, &self.input, true);
        self.set_result(kept.clone());
        self.set_state(if kept.is_empty() { "" } else { "stopped" }, "");
    }

    /// Resets the session completely (when the dialog closes or workspace changes).
    pub fn clear(&mut self, host: Option<&mut (dyn WritingHost + '_)>) {
        self.stop(host);
        self.choosing = false;
        self.target.clear();
        self.row = -1;
        self.first_row = -1;
        self.base.clear();
        self.from = 0;
        self.to = 0;
        self.input = Input::default();
        self.preset.clear();
        self.instruction.clear();
        self.raw.clear();
        self.set_result(String::new());
        self.set_state("", "");
    }

    /// Delivers a streamed partial answer for `transport_id`.
    pub fn on_partial(&mut self, transport_id: u64, partial: &Partial) {
        if self.active_transport != Some(transport_id) {
            return;
        }
        self.raw.clone_from(&partial.text);
        if !partial.text.is_empty() && self.state == "waiting" {
            self.set_state("writing", "");
        }
        if !self.partial_timer_active {
            self.partial_timer_active = true;
            self.events
                .push(WritingEvent::StartPartialTimer(PARTIAL_TIMER_MS));
        }
    }

    /// Fires the 100 ms partial-result throttle timer.
    pub fn fire_partial_timer(&mut self) {
        self.partial_timer_active = false;
        if self.state == "waiting" || self.state == "writing" {
            let cleaned = clean(&self.raw, &self.input, true);
            self.set_result(cleaned);
        }
    }

    /// Delivers the final AI reply for `transport_id`.
    pub fn on_reply(&mut self, transport_id: u64, reply: &Reply) {
        if self.active_transport != Some(transport_id) {
            return;
        }
        self.active_transport = None;
        self.stop_partial_timer();
        if !reply.ok {
            if reply.error == "stopped" {
                return;
            }
            let msg = tr!("brulion::shell::WritingSession", "AI: %1", reply.error);
            self.set_state("failed", &msg);
            return;
        }
        let text = clean(&reply.text, &self.input, false);
        if text.is_empty() {
            let msg = tr!(
                "brulion::shell::WritingSession",
                "The AI gave no text: try again."
            );
            self.set_state("failed", &msg);
            return;
        }
        self.set_result(text);
        self.set_state("done", "");
    }

    /// Whether the result can be accepted into the note.
    pub fn can_accept(&self) -> bool {
        !self.result.trim().is_empty() && (self.state == "done" || self.state == "stopped")
    }

    /// Edit computed over `base_text` at `[from, to)` (byte offsets, R5).
    pub fn change(&self) -> Edit {
        edit(
            &self.base,
            self.from,
            self.to,
            &self.result,
            self.input.action,
        )
    }

    pub fn change_from(&self) -> usize {
        self.change().from
    }

    pub fn change_to(&self) -> usize {
        self.change().to
    }

    pub fn change_text(&self) -> String {
        self.change().text
    }

    /// Edit computed over arbitrary `text` at byte range `[from, to)`.
    pub fn edit(&self, text: &str, from: usize, to: usize) -> Edit {
        edit(text, from, to, &self.result, self.input.action)
    }

    /// Escaped rich-text word diff between `original` and `result`.
    pub fn changes_html(&self, removed_color: RgbaColor, added_background: RgbaColor) -> String {
        let escaped = |text: &str| to_html_escaped(text).replace('\n', "<br/>");
        let removed_css = removed_color.css();
        let added_css = added_background.css();
        let mut html = String::new();
        for c in diff(&self.input.text, &self.result) {
            match c.kind {
                ChangeKind::Same => html.push_str(&escaped(&c.text)),
                ChangeKind::Removed => {
                    html.push_str(&format!(
                        "<span style=\"color:{removed_css}; text-decoration:line-through;\">{}</span>",
                        escaped(&c.text)
                    ));
                }
                ChangeKind::Added => {
                    html.push_str(&format!(
                        "<span style=\"background-color:{added_css};\">{}</span>",
                        escaped(&c.text)
                    ));
                }
            }
        }
        format!("<p style=\"white-space:pre-wrap; margin:0px;\">{html}</p>")
    }

    /// Drains pending events since the last call.
    pub fn take_events(&mut self) -> Vec<WritingEvent> {
        std::mem::take(&mut self.events)
    }

    fn begin(
        &mut self,
        mut host: Option<&mut (dyn WritingHost + '_)>,
        params: WritingStartParams<'_>,
    ) -> bool {
        if action_from(params.action) == Action::Rewrite && params.preset.is_empty() {
            self.stop(host.as_deref_mut());
            self.input = Input {
                action: Action::Rewrite,
                instruction: String::new(),
                text: params.text.to_owned(),
                before: params.before.to_owned(),
                after: params.after.to_owned(),
                page: params.page.to_owned(),
                inline: params.inline_text,
            };
            self.preset.clear();
            self.instruction.clear();
            self.raw.clear();
            self.choosing = true;
            self.set_result(String::new());
            self.set_state("", "");
            self.events.push(WritingEvent::StateChanged);
            return true;
        }
        self.choosing = false;
        self.start(host, params)
    }

    fn send(&mut self, host: Option<&mut (dyn WritingHost + '_)>) -> bool {
        self.raw.clear();
        self.stop_partial_timer();
        self.set_result(String::new());
        let Some(host) = host.filter(|h| h.is_open()) else {
            let msg = tr!("brulion::shell::WritingSession", "Open a notebook first.");
            self.set_state("failed", &msg);
            return false;
        };
        if !problem(&self.input).is_empty() {
            let msg = if self.input.action == Action::Rewrite
                && self.input.instruction.trim().is_empty()
            {
                tr!(
                    "brulion::shell::WritingSession",
                    "Choose how to rewrite it, or say it in your words."
                )
            } else if utf16_len(&self.input.text) > MAX_TEXT {
                tr!(
                    "brulion::shell::WritingSession",
                    "The text is too long for the AI: at most %1 characters.",
                    MAX_TEXT
                )
            } else {
                tr!(
                    "brulion::shell::WritingSession",
                    "There is no text to work on: select some, or put the caret in a block."
                )
            };
            self.set_state("failed", &msg);
            return false;
        }
        let settings = host.ai_settings();
        if let Err(why) = settings.check() {
            let msg = tr!(
                "brulion::shell::WritingSession",
                "Set up the AI first (Settings → AI): %1",
                why
            );
            self.set_state("failed", &msg);
            return false;
        }
        self.request_seq = self.request_seq.wrapping_add(1);
        self.set_state("waiting", "");
        let transport_id = host.send_ai(request(&self.input));
        self.active_transport = Some(transport_id);
        true
    }

    fn stop_partial_timer(&mut self) {
        if self.partial_timer_active {
            self.partial_timer_active = false;
            self.events.push(WritingEvent::StopPartialTimer);
        }
    }

    fn set_state(&mut self, state: &str, error: &str) {
        if self.state == state && self.error == error {
            return;
        }
        self.state = state.to_owned();
        self.error = error.to_owned();
        self.events.push(WritingEvent::StateChanged);
    }

    fn set_result(&mut self, result: String) {
        if self.result == result {
            return;
        }
        self.result = result;
        self.events.push(WritingEvent::ResultChanged);
    }
}

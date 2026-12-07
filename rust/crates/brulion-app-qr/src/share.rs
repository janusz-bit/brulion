//! `QrShare` (`src/app/qr/qrshare.h`): the text of the QR code dialog — a note's Markdown (or
//! selected blocks) formatted via [`brulion_qr::note_text`] (as written or as plain text, with or
//! without the title), split into as many codes as needed (at most [`brulion_qr::MAX_CODES`]), and
//! the currently shown part.

use std::rc::Rc;

use brulion_qr::{
    MAX_BYTES, MAX_CODES, NoteTextOptions, TextFormat, has_own_title, note_text, split_text,
    utf8_size,
};

use crate::host::QrHost;

/// Whether the text can be shown as QR codes (`QrShare::state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ShareState {
    /// Nothing to share (`count == 0`, `codes_needed == 0`).
    #[default]
    Empty,
    /// `count` codes ready (`1..=MAX_CODES`).
    Ok,
    /// More than `MAX_CODES` codes would be required (`count == 0`, `codes_needed > MAX_CODES`).
    TooLong,
}

impl ShareState {
    /// The string value matching C++ `QrShare::state()`: `"ok"`, `"empty"`, or `"tooLong"`.
    pub const fn as_str(self) -> &'static str {
        match self {
            ShareState::Ok => "ok",
            ShareState::Empty => "empty",
            ShareState::TooLong => "tooLong",
        }
    }
}

/// Signals emitted by [`QrShare`], drained in order via [`QrShare::take_events`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShareEvent {
    HostChanged,
    MarkdownChanged,
    TitleChanged,
    PlainTextChanged,
    WithTitleChanged,
    TextChanged,
    PartChanged,
}

/// Controller for the QR code share dialog (`brulion::qrview::QrShare`).
pub struct QrShare {
    host: Option<Rc<dyn QrHost>>,
    markdown: String,
    title: String,
    plain_text: bool,
    with_title: bool,

    title_optional: bool,
    text: String,
    bytes: usize,
    codes_needed: usize,
    parts: Vec<String>,
    index: usize,
    events: Vec<ShareEvent>,
}

impl std::fmt::Debug for QrShare {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QrShare")
            .field("has_host", &self.host.is_some())
            .field("plain_text", &self.plain_text)
            .field("with_title", &self.with_title)
            .field("title_optional", &self.title_optional)
            .field("state", &self.state())
            .field("count", &self.parts.len())
            .field("codes_needed", &self.codes_needed)
            .field("bytes", &self.bytes)
            .field("index", &self.index)
            .finish()
    }
}

impl Default for QrShare {
    fn default() -> Self {
        Self::new()
    }
}

impl QrShare {
    /// Creates an empty share controller (`plain_text: false`, `with_title: true`).
    pub fn new() -> Self {
        Self {
            host: None,
            markdown: String::new(),
            title: String::new(),
            plain_text: false,
            with_title: true,
            title_optional: false,
            text: String::new(),
            bytes: 0,
            codes_needed: 0,
            parts: Vec::new(),
            index: 0,
            events: Vec::new(),
        }
    }

    /// Drains all events emitted since the last call, in order.
    pub fn take_events(&mut self) -> Vec<ShareEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn host(&self) -> Option<&Rc<dyn QrHost>> {
        self.host.as_ref()
    }

    pub fn set_host(&mut self, host: Option<Rc<dyn QrHost>>) {
        let same = match (&self.host, &host) {
            (None, None) => true,
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            _ => false,
        };
        if same {
            return;
        }
        self.host = host;
        self.events.push(ShareEvent::HostChanged);
        if self.plain_text {
            self.update(); // block references read again
        }
    }

    pub fn markdown(&self) -> &str {
        &self.markdown
    }

    pub fn set_markdown(&mut self, markdown: &str) {
        if self.markdown == markdown {
            return;
        }
        self.markdown = markdown.to_owned();
        self.events.push(ShareEvent::MarkdownChanged);
        self.update();
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn set_title(&mut self, title: &str) {
        if self.title == title {
            return;
        }
        self.title = title.to_owned();
        self.events.push(ShareEvent::TitleChanged);
        self.update();
    }

    pub fn plain_text(&self) -> bool {
        self.plain_text
    }

    pub fn set_plain_text(&mut self, plain_text: bool) {
        if self.plain_text == plain_text {
            return;
        }
        self.plain_text = plain_text;
        self.events.push(ShareEvent::PlainTextChanged);
        self.update();
    }

    pub fn with_title(&self) -> bool {
        self.with_title
    }

    pub fn set_with_title(&mut self, with_title: bool) {
        if self.with_title == with_title {
            return;
        }
        self.with_title = with_title;
        self.events.push(ShareEvent::WithTitleChanged);
        self.update();
    }

    /// True when the title switch makes a difference: there is a non-blank title and the note
    /// does not start with a level-1 heading of its own.
    pub fn title_optional(&self) -> bool {
        self.title_optional
    }

    pub fn state(&self) -> ShareState {
        if !self.parts.is_empty() {
            ShareState::Ok
        } else if self.codes_needed > 0 {
            ShareState::TooLong
        } else {
            ShareState::Empty
        }
    }

    pub fn state_str(&self) -> &'static str {
        self.state().as_str()
    }

    /// Number of QR codes (`1..=MAX_CODES` when `Ok`, else `0`).
    pub fn count(&self) -> usize {
        self.parts.len()
    }

    /// Number of QR codes the text would take (`TooLong`, else equal to `count()`).
    pub fn codes_needed(&self) -> usize {
        self.codes_needed
    }

    /// The whole formatted text carried across all codes.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// UTF-8 byte length of [`Self::text`].
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Maximum number of codes one text is split into (`brulion_qr::MAX_CODES`).
    pub const fn max_codes() -> usize {
        MAX_CODES
    }

    /// Zero-based index of the currently shown code (`0..count`, or `0` when empty).
    pub fn index(&self) -> usize {
        self.index
    }

    /// Sets the shown code index, clamped to `0..count` (or `0` when there are no parts).
    pub fn set_index(&mut self, index: i32) {
        let shown = if self.parts.is_empty() {
            0
        } else {
            let max_idx = self.parts.len() - 1;
            if index <= 0 {
                0
            } else {
                (index as usize).min(max_idx)
            }
        };
        if shown == self.index {
            return;
        }
        self.index = shown;
        self.events.push(ShareEvent::PartChanged);
    }

    /// Text of the currently shown code (`""` unless `Ok`).
    pub fn part_text(&self) -> &str {
        self.parts.get(self.index).map_or("", String::as_str)
    }

    /// All split code texts (empty unless `Ok`).
    pub fn parts(&self) -> &[String] {
        &self.parts
    }

    /// Advances to the next code (clamped at the last).
    pub fn next(&mut self) {
        let next = i32::try_from(self.index)
            .unwrap_or(i32::MAX)
            .saturating_add(1);
        self.set_index(next);
    }

    /// Moves to the previous code (clamped at the first).
    pub fn previous(&mut self) {
        let prev = i32::try_from(self.index)
            .unwrap_or(i32::MAX)
            .saturating_sub(1);
        self.set_index(prev);
    }

    fn update(&mut self) {
        let resolver = if self.plain_text {
            self.host.as_ref().map(|h| {
                let h = Rc::clone(h);
                move |id: &str| h.block_text(id)
            })
        } else {
            None
        };
        let options = NoteTextOptions {
            format: if self.plain_text {
                TextFormat::PlainText
            } else {
                TextFormat::Markdown
            },
            title: if self.with_title {
                self.title.clone()
            } else {
                String::new()
            },
            block_text: resolver.as_ref().map(|f| f as &dyn Fn(&str) -> String),
        };

        let text = note_text(&self.markdown, &options);
        let title_optional = !self.title.trim().is_empty() && !has_own_title(&self.markdown);
        let bytes = utf8_size(&text);

        // A text too long is never cut just to be counted: its size tells how many codes it needs.
        let mut needed = bytes.div_ceil(MAX_BYTES);
        let mut parts = Vec::new();
        if needed > 0 && needed <= MAX_CODES {
            parts = split_text(&text, MAX_BYTES);
            needed = parts.len(); // (one more where a character crosses a limit)
            if needed > MAX_CODES {
                parts.clear();
            }
        }

        let text_changes =
            text != self.text || title_optional != self.title_optional || parts != self.parts;
        let index = if text == self.text {
            if parts.is_empty() {
                0
            } else {
                self.index.min(parts.len() - 1)
            }
        } else {
            0
        };
        let part_changes = text_changes || index != self.index;

        self.text = text;
        self.bytes = bytes;
        self.codes_needed = needed;
        self.parts = parts;
        self.title_optional = title_optional;
        self.index = index;

        if text_changes {
            self.events.push(ShareEvent::TextChanged);
        }
        if part_changes {
            self.events.push(ShareEvent::PartChanged);
        }
    }
}

//! The clipboard the editor writes and reads (`platform/clipboard.h` and the editor's
//! `LazyHtmlMimeData`): a trait the platform implements, set once for the thread
//! ([`set_clipboard`], as the C++'s process-wide `platform::clipboard()`), and
//! [`MemoryClipboard`] for the tests.
//!
//! # Differences
//!
//! * `QMimeData` is [`MimeData`]: text, HTML (rendered when first asked for: `LazyHtmlMimeData`),
//!   a PNG picture, and other formats by name.
//! * The current clipboard is thread-local (the editor lives on its UI thread).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt;
use std::rc::Rc;

/// The system clipboard or X11's primary selection (`Clipboard::Mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClipboardMode {
    Clipboard,
    Selection,
}

/// The HTML flavour rendered when an application asks for it (`LazyHtmlMimeData::Render`).
pub type RenderHtml = Rc<dyn Fn() -> String>;

/// What a clipboard holds (`QMimeData`).
#[derive(Clone, Default)]
pub struct MimeData {
    pub text: Option<String>,
    html: RefCell<Option<String>>,
    render: Option<RenderHtml>,
    /// A picture as PNG bytes (`image/png`).
    pub image_png: Option<Vec<u8>>,
    /// Other formats by MIME type.
    pub formats: BTreeMap<String, Vec<u8>>,
}

impl fmt::Debug for MimeData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MimeData")
            .field("text", &self.text)
            .field("html", &self.html.borrow())
            .field("lazy_html", &self.render.is_some())
            .field("image_png", &self.image_png.as_ref().map(Vec::len))
            .finish()
    }
}

impl MimeData {
    /// Text only.
    pub fn text(text: impl Into<String>) -> Self {
        MimeData {
            text: Some(text.into()),
            ..MimeData::default()
        }
    }

    /// Text and HTML.
    pub fn with_html(text: impl Into<String>, html: impl Into<String>) -> Self {
        let m = MimeData::text(text);
        *m.html.borrow_mut() = Some(html.into());
        m
    }

    /// Text with an HTML flavour rendered on first request (`LazyHtmlMimeData`).
    pub fn lazy_html(text: impl Into<String>, render: RenderHtml) -> Self {
        MimeData {
            text: Some(text.into()),
            render: Some(render),
            ..MimeData::default()
        }
    }

    /// The HTML (rendered now when it is lazy and not rendered yet); `None` without one.
    pub fn html(&self) -> Option<String> {
        if self.html.borrow().is_none()
            && let Some(render) = &self.render
        {
            *self.html.borrow_mut() = Some(render());
        }
        self.html.borrow().clone()
    }

    pub fn has_html(&self) -> bool {
        self.html.borrow().is_some() || self.render.is_some()
    }

    /// The lazy HTML was rendered (`LazyHtmlMimeData::rendered()`).
    pub fn html_rendered(&self) -> bool {
        self.html.borrow().is_some()
    }

    pub fn has_image(&self) -> bool {
        self.image_png.is_some()
    }
}

/// A clipboard (`platform::Clipboard`).
pub trait Clipboard {
    fn mime_data(&self, mode: ClipboardMode) -> Option<MimeData>;
    fn set_mime_data(&self, data: MimeData, mode: ClipboardMode);
    /// The platform takes every flavour at once (Android, the browser, Windows): a lazy HTML is
    /// rendered when it is set.
    fn reads_at_once(&self) -> bool {
        false
    }
    /// There is a primary selection (X11, Wayland).
    fn supports_selection(&self) -> bool {
        false
    }
    /// A picture on the clipboard as PNG bytes (empty without one).
    fn image_png(&self, mode: ClipboardMode) -> Vec<u8> {
        self.mime_data(mode)
            .and_then(|m| m.image_png)
            .unwrap_or_default()
    }
    /// The text on the clipboard ("" without one).
    fn text(&self, mode: ClipboardMode) -> String {
        self.mime_data(mode)
            .and_then(|m| m.text)
            .unwrap_or_default()
    }
    fn set_text(&self, text: &str, mode: ClipboardMode) {
        self.set_mime_data(MimeData::text(text), mode);
    }
}

thread_local! {
    static CLIPBOARD: RefCell<Option<Rc<dyn Clipboard>>> = const { RefCell::new(None) };
}

/// The clipboard (`platform::clipboard()`); `None` when the platform has none.
pub fn clipboard() -> Option<Rc<dyn Clipboard>> {
    CLIPBOARD.with(|c| c.borrow().clone())
}

/// Set the clipboard of this thread (`platform::setClipboard()`).
pub fn set_clipboard(clipboard: Option<Rc<dyn Clipboard>>) {
    CLIPBOARD.with(|c| *c.borrow_mut() = clipboard);
}

/// A clipboard in memory (the tests' `QtClipboard` over an offscreen platform).
#[derive(Debug, Default)]
pub struct MemoryClipboard {
    data: RefCell<BTreeMap<u8, MimeData>>,
    reads_at_once: bool,
    selection: bool,
    /// Refuses everything set (a platform without a clipboard).
    refuses: std::cell::Cell<bool>,
}

impl MemoryClipboard {
    pub fn new() -> Self {
        MemoryClipboard::default()
    }

    /// A clipboard that takes every flavour at once (Android, the browser).
    pub fn reading_at_once() -> Self {
        MemoryClipboard {
            reads_at_once: true,
            ..MemoryClipboard::default()
        }
    }

    /// A clipboard with a primary selection (X11, Wayland).
    pub fn with_selection() -> Self {
        MemoryClipboard {
            selection: true,
            ..MemoryClipboard::default()
        }
    }

    pub fn set_refuses(&self, refuses: bool) {
        self.refuses.set(refuses);
    }

    fn key(mode: ClipboardMode) -> u8 {
        match mode {
            ClipboardMode::Clipboard => 0,
            ClipboardMode::Selection => 1,
        }
    }
}

impl Clipboard for MemoryClipboard {
    fn mime_data(&self, mode: ClipboardMode) -> Option<MimeData> {
        self.data.borrow().get(&Self::key(mode)).cloned()
    }

    fn set_mime_data(&self, data: MimeData, mode: ClipboardMode) {
        if self.refuses.get() || (mode == ClipboardMode::Selection && !self.selection) {
            return;
        }
        if self.reads_at_once {
            let _ = data.html();
        }
        self.data.borrow_mut().insert(Self::key(mode), data);
    }

    fn reads_at_once(&self) -> bool {
        self.reads_at_once
    }

    fn supports_selection(&self) -> bool {
        self.selection
    }
}

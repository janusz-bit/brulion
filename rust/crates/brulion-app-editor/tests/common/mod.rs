//! What the controller's tests share (`tst_editor_controller.cpp`'s `Fixture`): a page over the
//! fake host with the C++ fixture's other page, a fixed clock, saving at once, a clipboard in
//! memory.
#![allow(dead_code)]

use std::rc::Rc;

use brulion_app_editor::clipboard::{self, MemoryClipboard};
use brulion_app_editor::controller::PageController;
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::EditorHost;

pub const PAGE: &str = "Notatki/Strona.md";
pub const NOW: &str = "2026-10-15 10:00";

/// A controller on `content` at [`PAGE`] (`Inna.md` beside it, as the C++ fixture has it).
pub struct Fixture {
    pub host: Rc<FakeEditorHost>,
    pub page: PageController,
    pub clipboard: Rc<MemoryClipboard>,
}

impl Fixture {
    pub fn new(content: &str) -> Self {
        Self::with(content, 0, PAGE, &[])
    }

    /// `others`: pages written "- inna strona o tej nazwie\n".
    pub fn with(content: &str, save_delay: u32, path: &str, others: &[&str]) -> Self {
        let host = Rc::new(FakeEditorHost::new());
        host.set_file(path, content);
        host.set_file(
            "Inna.md",
            "- Blok z innej strony #inne ^inny1\n- Drugi blok\n",
        );
        for other in others {
            host.set_file(other, "- inna strona o tej nazwie\n");
        }
        let clipboard = install_clipboard();
        let mut page = PageController::new();
        page.set_now(NOW);
        page.set_save_delay(save_delay);
        page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
        page.set_path(path);
        Fixture {
            host,
            page,
            clipboard,
        }
    }

    pub fn text(&self) -> String {
        self.page.text()
    }

    pub fn edit(&self, row: usize) -> String {
        self.page.blocks().edit_text_at(row)
    }

    pub fn count(&self) -> usize {
        self.page.blocks().count()
    }

    pub fn html(&self, row: usize) -> String {
        self.page.blocks().html_at(row)
    }

    pub fn view(&self, row: usize) -> &'static str {
        self.page.blocks().view_at(row)
    }

    pub fn body(&self, row: usize) -> String {
        self.page.blocks().document().at(row).body.clone()
    }

    /// The host's signals handed to the page (the C++ tests' event loop).
    pub fn pump(&mut self) {
        for e in self.host.take_events() {
            self.page.handle_host_event(&e);
        }
    }
}

/// A fresh clipboard in memory as this thread's (`platform::clipboard()`).
pub fn install_clipboard() -> Rc<MemoryClipboard> {
    let board = Rc::new(MemoryClipboard::new());
    clipboard::set_clipboard(Some(board.clone() as Rc<dyn clipboard::Clipboard>));
    board
}

/// The text on this thread's clipboard.
pub fn clipboard_text() -> String {
    clipboard::clipboard()
        .map(|c| c.text(clipboard::ClipboardMode::Clipboard))
        .unwrap_or_default()
}

/// The byte offset in `text` of the C++ row's UTF-16 position `units`.
pub fn u8at(text: &str, units: usize) -> usize {
    brulion_text_offsets::utf8_offset(text, units)
}

//! Tests for `brulion-app-canvas`: every test of `tests/app/canvas/tst_canvaseditor.cpp` plus
//! thorough unit and property tests covering gestures (mouse, wheel, native, touch), undo/redo,
//! viewport culling & model events (`ViewMirror`), coordinate transforms, clipboard, `CanvasModels`,
//! `CanvasCards`, `CanvasColors`, `CanvasCardContent`, and `CanvasImageProvider` pure helpers.

use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

use brulion_app_canvas::{
    CANVAS_IMAGE_MAX_SIDE, CanvasCardContent, CanvasCards, CanvasColors, CanvasEdgeModel,
    CanvasEditor, CanvasEvent, CanvasNodeModel, CardContentEvent, CardsEvent, CursorShape,
    EdgeModelEvent, EdgeRow, FileKind, LoadStatus, ModelEvent, Modifiers, MouseButton,
    NativeGesture, NodeModelEvent, NodeRow, PasteKind, TouchEvent, TouchPoint, TouchPointState,
    WheelEvent, arrows_path, canvas_image_layout, canvas_image_url, parse_canvas_image_request,
    text_card_size, title_of,
};
use brulion_app_editor::clipboard::{
    Clipboard, ClipboardMode, MemoryClipboard, MimeData, set_clipboard,
};
use brulion_app_editor::controller::attachments::{local_file_url, with_urls};
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::{EditorHost, HostEvent, PdfThumbnail, ValueMap};
use brulion_canvas::{
    Canvas, Node, bounds, fragment_text, make_text_node, read_canvas, write_canvas,
};
use brulion_markdown::Value;
use brulion_qt::geom::{Point, Rect};
use proptest::prelude::*;

// ---- Fixtures (from tests/core/canvas/fixtures.h) -----------------------------------------------

fn obsidian() -> &'static str {
    r##"{
	"nodes":[
		{"id":"5b4c2f0e9a1d3c7e","type":"group","x":-420,"y":-320,"width":1380,"height":660,"label":"Remont kuchni"},
		{"id":"a1b2c3d4e5f60718","type":"text","text":"# Plan\n\n- [ ] zamówić płytki\n- kupić **farbę** do łazienki\n\nZobacz [[Budżet domowy]] i #remont","x":-400,"y":-280,"width":320,"height":240,"color":"4"},
		{"id":"0f1e2d3c4b5a6978","type":"file","file":"Projekty/Kuchnia.md","x":-40,"y":-280,"width":400,"height":400},
		{"id":"1122334455667788","type":"file","file":"Projekty/Kuchnia.md","subpath":"#Szafki","x":-40,"y":160,"width":400,"height":140,"color":"#ff8800"},
		{"id":"99aabbccddeeff00","type":"file","file":"assets/płytki.jpg","x":-400,"y":0,"width":320,"height":240},
		{"id":"abcdefabcdefabcd","type":"link","url":"https://example.com/żółw","x":520,"y":-280,"width":400,"height":200}
	],
	"edges":[
		{"id":"e1e1e1e1e1e1e1e1","fromNode":"a1b2c3d4e5f60718","fromSide":"right","toNode":"0f1e2d3c4b5a6978","toSide":"left","label":"szczegóły"},
		{"id":"e2e2e2e2e2e2e2e2","fromNode":"0f1e2d3c4b5a6978","fromSide":"bottom","toNode":"1122334455667788","toSide":"top","toEnd":"none","color":"2"},
		{"id":"e3e3e3e3e3e3e3e3","fromNode":"99aabbccddeeff00","fromSide":"top","fromEnd":"arrow","toNode":"a1b2c3d4e5f60718","toSide":"bottom"}
	]
}"##
}

fn spec_sample() -> &'static str {
    r##"{
	"nodes":[
		{"id":"754a8ef995f366bc","type":"group","x":-300,"y":-460,"width":610,"height":200,"label":"JSON Canvas"},
		{"id":"8132d4d894c80022","type":"file","file":"readme.md","x":-280,"y":-200,"width":570,"height":560,"color":"6"},
		{"id":"7efdbbe0c4742315","type":"file","file":"_site/logo.svg","x":-280,"y":-440,"width":217,"height":80},
		{"id":"59e896bc8da20699","type":"text","text":"Learn more:\n\n- [Apps](/docs/apps.md)\n- [Spec](spec/1.0.md)\n- [Github](https://github.com/obsidianmd/jsoncanvas)","x":40,"y":-440,"width":250,"height":160},
		{"id":"0ba565e7f30e0652","type":"file","file":"spec/1.0.md","x":360,"y":-400,"width":400,"height":400}
	],
	"edges":[
		{"id":"6fa11ab87f90b8af","fromNode":"7efdbbe0c4742315","fromSide":"right","toNode":"59e896bc8da20699","toSide":"left"}
	]
}
"##
}

// A minimal 200x100 PNG header (valid IHDR for read_picture_header).
fn png_bytes(width: u32, height: u32) -> Vec<u8> {
    let mut b = vec![
        0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, // signature
        0x00, 0x00, 0x00, 0x0d, // IHDR length = 13
        b'I', b'H', b'D', b'R',
    ];
    b.extend_from_slice(&width.to_be_bytes());
    b.extend_from_slice(&height.to_be_bytes());
    b.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    b
}

// ---- Test harness -------------------------------------------------------------------------------

struct Board {
    editor: CanvasEditor,
}

impl Board {
    fn new(text: &str) -> Self {
        let mut editor = CanvasEditor::new();
        editor.set_size(800.0, 600.0);
        editor.set_animate(false);
        editor.load(text.as_bytes());
        Self { editor }
    }

    fn screen(&self, x: f64, y: f64) -> Point {
        self.editor.to_screen(x, y)
    }

    fn file(&self) -> String {
        String::from_utf8(self.editor.file_bytes()).expect("UTF-8 canvas")
    }
}

fn click(editor: &mut CanvasEditor, at: Point, modifiers: Modifiers, button: MouseButton) {
    editor.mouse_press(at, button, modifiers);
    editor.mouse_release(at, button, modifiers);
}

fn drag(editor: &mut CanvasEditor, from: Point, to: Point, modifiers: Modifiers) {
    editor.hover_move(from);
    editor.mouse_press(from, MouseButton::Left, modifiers);
    for i in 1..=8 {
        let pos = from + (to - from) * (f64::from(i) / 8.0);
        editor.mouse_move(pos);
    }
    editor.mouse_release(to, MouseButton::Left, modifiers);
}

fn listed_nodes(model: &CanvasNodeModel) -> Vec<String> {
    model.rows().iter().map(|r| r.id.clone()).collect()
}

fn set_of(items: &[&str]) -> HashSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

struct ClipboardGuard;

impl ClipboardGuard {
    fn install() -> (Self, Rc<MemoryClipboard>) {
        let cb = Rc::new(MemoryClipboard::new());
        set_clipboard(Some(cb.clone()));
        (ClipboardGuard, cb)
    }
}

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        set_clipboard(None);
    }
}

/// Mirrors a `CanvasNodeModel` solely by replaying its emitted `NodeModelEvent`s and asserts every
/// row matches the live model.
#[derive(Default)]
struct NodeViewMirror {
    rows: Vec<Option<NodeRow>>,
}

impl NodeViewMirror {
    fn apply_and_check(&mut self, model: &mut CanvasNodeModel) {
        let before = self.rows.len();
        let events = model.take_events();
        let mut saw_count_changed = false;
        let last_reset = events
            .iter()
            .rposition(|ev| matches!(ev, NodeModelEvent::Model(ModelEvent::Reset)));
        let start = if let Some(reset_idx) = last_reset {
            let mut delta = 0isize;
            for ev in &events[reset_idx + 1..] {
                match ev {
                    NodeModelEvent::Model(ModelEvent::Inserted { first, last }) => {
                        assert_eq!(first, last, "CanvasNodeModel inserts one row at a time");
                        delta += 1;
                    }
                    NodeModelEvent::Model(ModelEvent::Removed { first, last }) => {
                        assert_eq!(first, last, "CanvasNodeModel removes one row at a time");
                        delta -= 1;
                    }
                    _ => {}
                }
            }
            let reset_len =
                usize::try_from(model.rows().len() as isize - delta).expect("valid reset length");
            self.rows = vec![None; reset_len];
            for ev in &events[..reset_idx] {
                if matches!(ev, NodeModelEvent::CountChanged) {
                    saw_count_changed = true;
                }
            }
            reset_idx + 1
        } else {
            0
        };
        for ev in &events[start..] {
            match ev {
                NodeModelEvent::Model(ModelEvent::Reset) => unreachable!(),
                NodeModelEvent::Model(ModelEvent::Inserted { first, last }) => {
                    assert_eq!(first, last, "CanvasNodeModel inserts one row at a time");
                    assert!(*first <= self.rows.len());
                    self.rows.insert(*first, None);
                }
                NodeModelEvent::Model(ModelEvent::Removed { first, last }) => {
                    assert_eq!(first, last, "CanvasNodeModel removes one row at a time");
                    assert!(*first < self.rows.len());
                    self.rows.remove(*first);
                }
                NodeModelEvent::Model(ModelEvent::Moved { .. }) => {
                    panic!("unexpected move event");
                }
                NodeModelEvent::Model(ModelEvent::Changed { first, last, .. }) => {
                    assert!(*first <= *last && *last < self.rows.len());
                    for slot in &mut self.rows[*first..=*last] {
                        *slot = None;
                    }
                }
                NodeModelEvent::CountChanged => {
                    saw_count_changed = true;
                }
            }
        }
        assert_eq!(self.rows.len(), model.rows().len());
        for (slot, live) in self.rows.iter_mut().zip(model.rows()) {
            if let Some(prev) = slot {
                assert_eq!(prev, live, "row mutated without Changed/Reset event");
            } else {
                *slot = Some(live.clone());
            }
        }
        if self.rows.len() != before {
            assert!(
                saw_count_changed,
                "expected CountChanged when row count changed from {before} to {}",
                self.rows.len()
            );
        }
    }
}

/// Mirrors a `CanvasEdgeModel` solely by replaying its emitted `EdgeModelEvent`s.
#[derive(Default)]
struct EdgeViewMirror {
    rows: Vec<Option<EdgeRow>>,
}

impl EdgeViewMirror {
    fn apply_and_check(&mut self, model: &mut CanvasEdgeModel) {
        let before = self.rows.len();
        let events = model.take_events();
        let mut saw_count_changed = false;
        let last_reset = events
            .iter()
            .rposition(|ev| matches!(ev, EdgeModelEvent::Model(ModelEvent::Reset)));
        let start = if let Some(reset_idx) = last_reset {
            let mut delta = 0isize;
            for ev in &events[reset_idx + 1..] {
                match ev {
                    EdgeModelEvent::Model(ModelEvent::Inserted { first, last }) => {
                        assert_eq!(first, last);
                        delta += 1;
                    }
                    EdgeModelEvent::Model(ModelEvent::Removed { first, last }) => {
                        assert_eq!(first, last);
                        delta -= 1;
                    }
                    _ => {}
                }
            }
            let reset_len =
                usize::try_from(model.rows().len() as isize - delta).expect("valid reset length");
            self.rows = vec![None; reset_len];
            for ev in &events[..reset_idx] {
                if matches!(ev, EdgeModelEvent::CountChanged) {
                    saw_count_changed = true;
                }
            }
            reset_idx + 1
        } else {
            0
        };
        for ev in &events[start..] {
            match ev {
                EdgeModelEvent::Model(ModelEvent::Reset) => unreachable!(),
                EdgeModelEvent::Model(ModelEvent::Inserted { first, last }) => {
                    assert_eq!(first, last);
                    assert!(*first <= self.rows.len());
                    self.rows.insert(*first, None);
                }
                EdgeModelEvent::Model(ModelEvent::Removed { first, last }) => {
                    assert_eq!(first, last);
                    assert!(*first < self.rows.len());
                    self.rows.remove(*first);
                }
                EdgeModelEvent::Model(ModelEvent::Moved { .. }) => {
                    panic!("unexpected move event");
                }
                EdgeModelEvent::Model(ModelEvent::Changed { first, last, .. }) => {
                    assert!(*first <= *last && *last < self.rows.len());
                    for slot in &mut self.rows[*first..=*last] {
                        *slot = None;
                    }
                }
                EdgeModelEvent::CountChanged => {
                    saw_count_changed = true;
                }
            }
        }
        assert_eq!(self.rows.len(), model.rows().len());
        for (slot, live) in self.rows.iter_mut().zip(model.rows()) {
            if let Some(prev) = slot {
                assert_eq!(prev, live, "edge row mutated without Changed/Reset event");
            } else {
                *slot = Some(live.clone());
            }
        }
        if self.rows.len() != before {
            assert!(saw_count_changed);
        }
    }
}

/// Thin wrapper around `FakeEditorHost` whose `asset_url` returns `file:///vault/<path>` so
/// local-file branches (`export_svg` embedded pictures, `add_file` header fallback, `canvas_url`)
/// can be tested purely in memory without touching the filesystem.
struct LocalUrlHost {
    inner: FakeEditorHost,
}

impl LocalUrlHost {
    fn new() -> Self {
        Self {
            inner: FakeEditorHost::new(),
        }
    }
}

impl EditorHost for LocalUrlHost {
    fn read(&self, path: &str) -> Option<String> {
        self.inner.read(path)
    }
    fn write(&self, path: &str, content: &str) -> bool {
        self.inner.write(path, content)
    }
    fn suggest_pages(
        &self,
        prefix: &str,
        limit: usize,
    ) -> Vec<brulion_app_editor::host::PageSuggestion> {
        self.inner.suggest_pages(prefix, limit)
    }
    fn suggest_blocks(
        &self,
        text: &str,
        limit: usize,
    ) -> Vec<brulion_app_editor::host::BlockSuggestion> {
        self.inner.suggest_blocks(text, limit)
    }
    fn suggest_tags(
        &self,
        prefix: &str,
        limit: usize,
    ) -> Vec<brulion_app_editor::host::TagSuggestion> {
        self.inner.suggest_tags(prefix, limit)
    }
    fn resolve_link(&self, target: &str, from_path: &str) -> String {
        self.inner.resolve_link(target, from_path)
    }
    fn block_text(&self, block_id: &str) -> String {
        self.inner.block_text(block_id)
    }
    fn ensure_block_id(&self, path: &str, line: usize) -> String {
        self.inner.ensure_block_id(path, line)
    }
    fn templates(&self) -> Vec<brulion_app_editor::host::TemplateInfo> {
        self.inner.templates()
    }
    fn asset_url(&self, path: &str) -> String {
        if self.inner.asset(path).is_some() || self.inner.has_file(path) {
            local_file_url(&format!("/vault/{path}"))
        } else {
            String::new()
        }
    }
    fn asset_pixel_size(&self, _path: &str) -> Option<(u32, u32)> {
        // Deliberately return None to exercise the local-file picture-header fallback.
        None
    }
    fn read_local_file(&self, file: &str, max_bytes: u64) -> Option<Vec<u8>> {
        if let Some(rel) = file.strip_prefix("/vault/")
            && let Some(bytes) = self.inner.asset(rel)
        {
            return (bytes.len() as u64 <= max_bytes).then_some(bytes);
        }
        self.inner.read_local_file(file, max_bytes)
    }
    fn save_attachment(&self, file_name: &str, data: &[u8]) -> String {
        self.inner.save_attachment(file_name, data)
    }
    fn now(&self) -> jiff::civil::DateTime {
        self.inner.now()
    }
    fn vault_config(&self) -> ValueMap {
        self.inner.vault_config()
    }
    fn navigate(&self, route: &ValueMap, new_pane: bool) {
        self.inner.navigate(route, new_pane);
    }
    fn open_url(&self, url: &str) {
        self.inner.open_url(url);
    }
}

// =================================================================================================
// Part 1: Every test from tests/app/canvas/tst_canvaseditor.cpp (all 9 functions)
// =================================================================================================

#[test]
fn advanced_canvas_shapes() {
    let mut b = Board::new(
        r#"{"nodes":[
{"id":"a","type":"text","text":"Romb","x":0,"y":0,"width":200,"height":80,"styleAttributes":{"shape":"diamond","border":"dashed"}},
{"id":"b","type":"text","text":"Zwykła","x":300,"y":0,"width":200,"height":80}
],"edges":[]}"#,
    );
    let a = b.editor.nodes().row_of("a").expect("row a");
    assert_eq!(b.editor.nodes().row(a).unwrap().shape, "diamond");
    assert_eq!(b.editor.nodes().row(a).unwrap().border, "dashed");
    assert_eq!(
        b.editor.nodes().row(a).unwrap().outline,
        "M100 0 L200 40 L100 80 L0 40 Z"
    );
    let b_row = b.editor.nodes().row_of("b").expect("row b");
    assert_eq!(b.editor.nodes().row(b_row).unwrap().shape, "");

    // The file changed outside (another device): the card's style follows, its row told.
    let _ = b.editor.nodes_mut().take_events();
    b.editor.load(
        r#"{"nodes":[
{"id":"a","type":"text","text":"Romb","x":0,"y":0,"width":200,"height":80,"styleAttributes":{"shape":"pill","border":"dotted","textAlign":"right"}},
{"id":"b","type":"text","text":"Zwykła","x":300,"y":0,"width":200,"height":80}
],"edges":[]}"#
            .as_bytes(),
    );
    let a = b.editor.nodes().row_of("a").expect("row a");
    let b_row = b.editor.nodes().row_of("b").expect("row b");
    assert_eq!(b.editor.nodes().row(a).unwrap().shape, "pill");
    assert_eq!(b.editor.nodes().row(a).unwrap().text_align, "right");
    assert_eq!(b.editor.nodes().row(b_row).unwrap().text_align, "");
    assert_eq!(b.editor.nodes().row(a).unwrap().border, "dotted");
    assert_eq!(b.editor.nodes().row(a).unwrap().outline, "");
    let events = b.editor.nodes_mut().take_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, NodeModelEvent::Model(ModelEvent::Changed { .. })))
    );
}

#[test]
fn load_and_write_back() {
    let b = Board::new(obsidian());
    assert_eq!(b.editor.node_count(), 6);
    assert_eq!(b.editor.edge_count(), 3);
    assert!(!b.editor.modified());
    assert_eq!(b.file(), obsidian());
    // The whole canvas in view, at most 100 %.
    assert!(b.editor.zoom() <= 1.0);
    assert!(
        b.editor
            .view_rect()
            .contains_rect(&bounds(b.editor.document()))
    );
    assert_eq!(listed_nodes(b.editor.nodes()).len(), 6);
    assert_eq!(b.editor.edges().count(), 3);

    // Not a canvas: reported as corrupt, nothing to write.
    let mut broken = Board::new(r#"{"nodes":"#);
    assert_eq!(broken.editor.load(br#"{"nodes":"#), LoadStatus::Corrupt);
    assert_eq!(broken.editor.load(br#"{"nodes":"#).as_str(), "corrupt");
    assert_eq!(broken.editor.node_count(), 0);
    assert_eq!(broken.editor.load(b""), LoadStatus::Ok);
    assert_eq!(broken.editor.load(b"").as_str(), "");
}

#[test]
fn edits_and_undo() {
    let mut b = Board::new(spec_sample());
    let _ = b.editor.take_events();

    let id = b.editor.add_text(0.0, 0.0, "Zażółć gęślą jaźń");
    assert!(!id.is_empty());
    assert!(b.editor.modified());
    assert_eq!(b.editor.selected_nodes(), vec![id.clone()]);
    let evs = b.editor.take_events();
    assert!(evs.iter().any(|e| *e == CanvasEvent::ContentChanged));
    assert!(b.file().contains(r#""text":"Zażółć gęślą jaźń""#));

    b.editor.color_selection("3");
    assert_eq!(b.editor.selection_color(), "3");

    b.editor.set_node_text_fitted(&id, "Krótko", 300.0);
    assert!((b.editor.node_data(&id).unwrap().height - 300.0).abs() < 1e-9);

    b.editor.undo();
    assert_eq!(b.editor.node_data(&id).unwrap().text, "Zażółć gęślą jaźń");
    b.editor.undo();
    b.editor.undo();
    assert_eq!(b.editor.node_count(), 5);
    assert_eq!(b.file(), spec_sample()); // back where it started, byte for byte

    b.editor.redo();
    assert_eq!(b.editor.node_count(), 6);

    // Group, ungroup, duplicate, delete.
    b.editor
        .select(&["7efdbbe0c4742315", "59e896bc8da20699"], &[]);
    let group_id = b.editor.add_group("Etap");
    assert_eq!(b.editor.node_data(&group_id).unwrap().r#type, "group");
    assert_eq!(b.editor.selection_kind(), "group");
    b.editor.ungroup_selection();
    assert!(b.editor.node_data(&group_id).is_none());

    b.editor.select(&["7efdbbe0c4742315"], &[]);
    b.editor.duplicate_selection();
    assert_eq!(b.editor.node_count(), 7);
    b.editor.delete_selection();
    assert_eq!(b.editor.node_count(), 6);

    // A connection between two cards and its arrowheads.
    let edge = b
        .editor
        .connect_cards("8132d4d894c80022", "0ba565e7f30e0652", "", "");
    assert!(!edge.is_empty());
    b.editor.select(&[], &[&edge]);
    assert!(b.editor.selection_arrow_end());
    b.editor.set_arrows(true, true);
    assert!(b.editor.selection_arrow_start());
    b.editor.set_edge_label(&edge, "zależność");
    assert_eq!(b.editor.edge_data(&edge).unwrap().label, "zależność");
}

#[test]
fn view_and_visible_cards() {
    let mut b = Board::new(obsidian());
    // Zoomed into one card: the cards far from it are not listed.
    b.editor.focus_node("abcdefabcdefabcd");
    b.editor.set_zoom(2.0);
    let shown = listed_nodes(b.editor.nodes());
    assert!(shown.iter().any(|id| id == "abcdefabcdefabcd"));
    assert!(!shown.iter().any(|id| id == "99aabbccddeeff00"));

    // Zoom at a point keeps that point where it is.
    let at = Point::new(200.0, 150.0);
    let before = b.editor.to_canvas(at.x, at.y);
    b.editor.zoom_by(3.0, at.x, at.y);
    let after = b.editor.to_canvas(at.x, at.y);
    assert!((before.x - after.x).abs() < 0.01 && (before.y - after.y).abs() < 0.01);
    assert!((b.editor.zoom() - CanvasEditor::MAX_ZOOM).abs() < 1e-9);

    b.editor.zoom_to_fit();
    assert_eq!(listed_nodes(b.editor.nodes()).len(), 6);

    // A search hit's line: its card selected and in view.
    assert!(b.editor.focus_line(4));
    assert_eq!(b.editor.selected_nodes(), vec!["a1b2c3d4e5f60718"]);
}

#[test]
fn mouse_gestures() {
    let mut b = Board::new(spec_sample());

    // A click selects the card under it; Shift adds another; a click on empty canvas clears.
    let p_readme = b.screen(-100.0, 0.0);
    click(&mut b.editor, p_readme, Modifiers::NONE, MouseButton::Left);
    assert_eq!(b.editor.selected_nodes(), vec!["8132d4d894c80022"]);

    let p_spec = b.screen(500.0, -200.0);
    click(&mut b.editor, p_spec, Modifiers::SHIFT, MouseButton::Left);
    assert_eq!(b.editor.selection_count(), 2);

    let p_empty = b.screen(-200.0, 420.0);
    click(&mut b.editor, p_empty, Modifiers::NONE, MouseButton::Left);
    assert_eq!(b.editor.selection_count(), 0);

    // A rubber band from empty canvas over two cards.
    let band_a = b.screen(-320.0, -470.0);
    let band_b = b.screen(300.0, -270.0);
    drag(&mut b.editor, band_a, band_b, Modifiers::NONE);
    assert_eq!(
        *b.editor.selected_node_set(),
        set_of(&["7efdbbe0c4742315", "59e896bc8da20699"])
    );

    // A drag moves the selection: one undo step, saved positions whole numbers.
    let zoom = b.editor.zoom();
    let move_from = b.screen(-200.0, -400.0);
    let move_to = move_from + Point::new(50.0 * zoom, 20.0 * zoom);
    drag(&mut b.editor, move_from, move_to, Modifiers::NONE);
    assert!((b.editor.node_data("7efdbbe0c4742315").unwrap().x - (-230.0)).abs() < 1e-9);
    assert!((b.editor.node_data("59e896bc8da20699").unwrap().y - (-420.0)).abs() < 1e-9);
    assert!(b.editor.can_undo());
    b.editor.undo();
    assert!((b.editor.node_data("7efdbbe0c4742315").unwrap().x - (-280.0)).abs() < 1e-9);

    // Moving a group moves the cards inside it.
    let group_frame = b.screen(-200.0, -455.0);
    click(
        &mut b.editor,
        group_frame,
        Modifiers::NONE,
        MouseButton::Left,
    );
    assert_eq!(b.editor.selected_nodes(), vec!["754a8ef995f366bc"]);
    drag(
        &mut b.editor,
        group_frame,
        group_frame + Point::new(0.0, 40.0 * zoom),
        Modifiers::NONE,
    );
    assert!((b.editor.node_data("754a8ef995f366bc").unwrap().y - (-420.0)).abs() < 1e-9);
    assert!((b.editor.node_data("7efdbbe0c4742315").unwrap().y - (-400.0)).abs() < 1e-9);
    b.editor.undo();

    // A corner of the one selected card resizes it.
    let spec_click = b.screen(400.0, -300.0);
    click(
        &mut b.editor,
        spec_click,
        Modifiers::NONE,
        MouseButton::Left,
    );
    let corner = b.screen(760.0, 0.0);
    drag(
        &mut b.editor,
        corner,
        corner + Point::new(-100.0 * zoom, -50.0 * zoom),
        Modifiers::NONE,
    );
    assert!((b.editor.node_data("0ba565e7f30e0652").unwrap().width - 300.0).abs() < 1e-9);
    assert!((b.editor.node_data("0ba565e7f30e0652").unwrap().height - 350.0).abs() < 1e-9);

    // A side handle dragged onto another card connects them.
    let edges = b.editor.edge_count();
    let logo_mid = b.screen(-150.0, -400.0);
    click(&mut b.editor, logo_mid, Modifiers::NONE, MouseButton::Left);
    let logo_right = b.screen(-63.0, -400.0);
    let spec_target = b.screen(500.0, -200.0);
    drag(&mut b.editor, logo_right, spec_target, Modifiers::NONE);
    assert_eq!(b.editor.edge_count(), edges + 1);
    assert!(b.file().contains(
        r#""fromNode":"7efdbbe0c4742315","fromSide":"right","toNode":"0ba565e7f30e0652""#
    ));

    // … and onto empty canvas: a new card there, connected, to type into.
    let _ = b.editor.take_events();
    let nodes = b.editor.node_count();
    click(&mut b.editor, logo_mid, Modifiers::NONE, MouseButton::Left);
    let logo_left = b.screen(-280.0, -400.0);
    let drop_empty = b.screen(-700.0, -400.0);
    drag(&mut b.editor, logo_left, drop_empty, Modifiers::NONE);
    assert_eq!(b.editor.node_count(), nodes + 1);
    assert_eq!(b.editor.edge_count(), edges + 2);
    let edit_ids: Vec<String> = b
        .editor
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            CanvasEvent::EditRequested { node_id } => Some(node_id),
            _ => None,
        })
        .collect();
    assert_eq!(edit_ids.len(), 1);
    assert_eq!(b.editor.selected_nodes(), edit_ids);

    // The right button asks for the menu of the card under it.
    let _ = b.editor.take_events();
    click(&mut b.editor, p_readme, Modifiers::NONE, MouseButton::Right);
    let menus: Vec<(String, String)> = b
        .editor
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            CanvasEvent::ContextMenuRequested {
                node_id, edge_id, ..
            } => Some((node_id, edge_id)),
            _ => None,
        })
        .collect();
    assert_eq!(menus, vec![("8132d4d894c80022".into(), String::new())]);
}

#[test]
fn wheel() {
    let mut b = Board::new(spec_sample());
    let pan_y = b.editor.pan_y();
    b.editor.wheel(&WheelEvent {
        position: Point::new(400.0, 300.0),
        pixel_delta: Point::default(),
        angle_delta: Point::new(0.0, -120.0),
        modifiers: Modifiers::NONE,
    });
    assert!(b.editor.pan_y() < pan_y);

    let zoom = b.editor.zoom();
    b.editor.wheel(&WheelEvent {
        position: Point::new(400.0, 300.0),
        pixel_delta: Point::default(),
        angle_delta: Point::new(0.0, 120.0),
        modifiers: Modifiers::CTRL,
    });
    assert!(b.editor.zoom() > zoom);
}

#[test]
fn external_versions() {
    let text = obsidian();
    let mut b = Board::new(text);

    // Nothing changed here: taken as it is.
    let theirs = text.replace(r#""label":"Remont kuchni""#, r#""label":"Remont łazienki""#);
    assert!(b.editor.take_external(theirs.as_bytes()));
    assert_eq!(
        b.editor.node_data("5b4c2f0e9a1d3c7e").unwrap().label,
        "Remont łazienki"
    );
    assert!(!b.editor.modified());
    assert!(b.editor.is_known_file(theirs.as_bytes()));

    // Changed here: merged card by card.
    b.editor.set_node_text("a1b2c3d4e5f60718", "Tutaj");
    let again = theirs.replace(
        r#""url":"https://example.com/żółw""#,
        r#""url":"https://example.org""#,
    );
    assert!(b.editor.take_external(again.as_bytes()));
    assert!(b.editor.modified());
    assert_eq!(
        b.editor.node_data("a1b2c3d4e5f60718").unwrap().text,
        "Tutaj"
    );
    assert_eq!(
        b.editor.node_data("abcdefabcdefabcd").unwrap().url,
        "https://example.org"
    );

    // Saved: the file written is what later versions are merged against.
    let bytes = b.editor.file_bytes();
    b.editor.mark_saved(&bytes);
    assert!(!b.editor.modified());
    assert!(b.editor.is_known_file(&bytes));

    // No canvas any more: refused.
    assert!(!b.editor.take_external(b"nie JSON"));
}

#[test]
fn pastes() {
    let mut b = Board::new(spec_sample());
    let source = read_canvas(obsidian()).expect("obsidian canvas");
    let fragment = fragment_text(
        &source,
        &set_of(&["a1b2c3d4e5f60718", "0f1e2d3c4b5a6978"]),
        &HashSet::new(),
    );

    let r = b.editor.paste_text(&fragment, 400.0, 300.0);
    assert_eq!(r.kind, PasteKind::Cards);
    assert_eq!(r.pasted, 2);
    assert_eq!(b.editor.node_count(), 7);
    assert_eq!(b.editor.edge_count(), 2); // the edge between them came along

    let r = b.editor.paste_text("https://jsoncanvas.org", 100.0, 100.0);
    assert_eq!(r.kind, PasteKind::Link);
    assert_eq!(r.pasted, 1);

    let r = b.editor.paste_text("Notatka z [[readme]]", 100.0, 100.0);
    assert_eq!(r.kind, PasteKind::Text);
    assert_eq!(r.pasted, 1);
    let sel = b.editor.selected_nodes();
    assert_eq!(
        b.editor.node_data(&sel[0]).unwrap().text,
        "Notatka z [[readme]]"
    );

    assert_eq!(b.editor.paste_text("   ", 0.0, 0.0).pasted, 0);
}

#[test]
fn export_and_pictures() {
    let b = Board::new(obsidian());
    let svg = b.editor.export_svg(false);
    let svg_str = String::from_utf8(svg).expect("UTF-8 SVG");
    assert!(svg_str.starts_with("<svg"));
    assert!(svg_str.contains("Remont kuchni"));

    // PNG export dimensions are computed purely (host rasterizes SVG -> PNG).
    let (pw, ph) = b.editor.export_png_size(true).expect("png size");
    assert!(pw > 0 && ph > 0 && pw <= 8192 && ph <= 8192);

    // CanvasImageProvider pure layout & URL helpers.
    let layout = canvas_image_layout(obsidian(), false, (400, 0)).expect("layout");
    assert_eq!(layout.size.0, 400);
    assert!(layout.natural.0 > 1000);
    assert!(layout.svg.starts_with("<svg"));
    let clamped = canvas_image_layout(obsidian(), false, (99_999, 99_999)).expect("clamped");
    assert!(clamped.size.0 <= CANVAS_IMAGE_MAX_SIDE && clamped.size.1 <= CANVAS_IMAGE_MAX_SIDE);
    assert!(canvas_image_layout("nie JSON", false, (0, 0)).is_none());

    let url = canvas_image_url("/tmp/a b.canvas", true, 12345, 678);
    assert!(url.starts_with("image://canvas/"));
    assert!(url.contains("v=12345-678"));
    assert!(url.contains("dark=1"));

    let id = url.strip_prefix("image://canvas/").unwrap();
    let req = parse_canvas_image_request(id).expect("valid request");
    assert_eq!(req.path, "/tmp/a b.canvas");
    assert!(req.dark);
    assert!(parse_canvas_image_request("%2Ftmp%2Fnote.md?dark=0").is_none());
}

// =================================================================================================
// Part 2: Thorough unit tests for gestures, undo/redo, culling, models, cards, clipboard, SVG
// =================================================================================================

#[test]
fn undo_redo_cap_and_blocked_during_gesture() {
    let mut b = Board::new("");
    let counter = Rc::new(Cell::new(0usize));
    let c = counter.clone();
    b.editor.set_id_source(Some(Box::new(move || {
        let n = c.get() + 1;
        c.set(n);
        format!("n{n}")
    })));

    for i in 0..210 {
        b.editor
            .add_text(f64::from(i) * 10.0, 0.0, &format!("c{i}"));
    }
    assert_eq!(b.editor.node_count(), 210);
    assert!(b.editor.can_undo());
    assert!(!b.editor.can_redo());

    // Only MAX_UNDO (200) steps are kept.
    let mut undone = 0;
    while b.editor.can_undo() {
        b.editor.undo();
        undone += 1;
    }
    assert_eq!(undone, CanvasEditor::MAX_UNDO);
    assert_eq!(b.editor.node_count(), 10);
    assert!(b.editor.can_redo());

    // A new edit clears redo.
    b.editor.add_text(0.0, 0.0, "fresh");
    assert!(!b.editor.can_redo());

    // Undo and redo are ignored while a pointer gesture is active.
    let before = b.editor.node_count();
    b.editor
        .mouse_press(Point::new(10.0, 10.0), MouseButton::Middle, Modifiers::NONE);
    assert!(b.editor.busy());
    b.editor.undo();
    assert_eq!(b.editor.node_count(), before);
    b.editor
        .mouse_release(Point::new(10.0, 10.0), MouseButton::Middle, Modifiers::NONE);
    assert!(!b.editor.busy());
    b.editor.undo();
    assert_eq!(b.editor.node_count(), before - 1);
}

#[test]
fn viewport_transforms_resize_animation_and_detailed() {
    let mut editor = CanvasEditor::new();
    editor.set_size(800.0, 600.0);
    editor.load(obsidian().as_bytes());
    assert!(editor.detailed());
    assert!(!editor.view_animation_active());

    // Coordinate round-trip.
    let pt = Point::new(123.5, -456.25);
    let scr = editor.to_screen(pt.x, pt.y);
    let back = editor.to_canvas(scr.x, scr.y);
    assert!((back.x - pt.x).abs() < 1e-9 && (back.y - pt.y).abs() < 1e-9);

    // Resizing keeps the canvas centre stationary.
    let center_before = editor.view_center();
    editor.set_size(1200.0, 900.0);
    let center_after = editor.view_center();
    assert!((center_before.x - center_after.x).abs() < 1e-9);
    assert!((center_before.y - center_after.y).abs() < 1e-9);
    assert!(editor.contains_local(100.0, 100.0));
    assert!(!editor.contains_local(1300.0, 100.0));

    // Detailed threshold emits DetailedChanged.
    let _ = editor.take_events();
    editor.set_zoom(0.2);
    assert!(!editor.detailed());
    assert!(editor.take_events().contains(&CanvasEvent::DetailedChanged));
    editor.set_zoom(0.5);
    assert!(editor.detailed());
    assert!(editor.take_events().contains(&CanvasEvent::DetailedChanged));

    // Animated camera move (animate = true by default).
    editor.set_zoom(2.0);
    let zoom_before = editor.zoom();
    editor.zoom_to_fit();
    assert!(editor.view_animation_active());
    editor.advance_view_animation(110.0);
    assert!(editor.view_animation_active());
    assert!(editor.zoom() < zoom_before);
    editor.advance_view_animation(220.0);
    assert!(!editor.view_animation_active());
    assert!(editor.zoom() <= 1.0);

    // zoom_to_selection with an edge only.
    editor.set_animate(false);
    editor.select(&[], &["e1e1e1e1e1e1e1e1"]);
    editor.zoom_to_selection();
    assert!(!editor.selection_screen_rect().is_null());

    // focus_line on an edge label ("szczegóły" is the first edge label in obsidian()).
    let text = brulion_canvas::index_text(editor.document());
    let edge_seg = text
        .segments
        .iter()
        .find(|s| s.edge_id == "e1e1e1e1e1e1e1e1")
        .expect("edge segment");
    assert!(editor.focus_line(edge_seg.first_line));
    assert_eq!(editor.selected_edges(), vec!["e1e1e1e1e1e1e1e1"]);
    assert!(!editor.focus_line(9999));
}

#[test]
fn view_mirror_checks_node_and_edge_model_events() {
    let mut b = Board::new(obsidian());
    let mut node_mirror = NodeViewMirror::default();
    let mut edge_mirror = EdgeViewMirror::default();
    node_mirror.apply_and_check(b.editor.nodes_mut());
    edge_mirror.apply_and_check(b.editor.edges_mut());

    // Zoom in so some cards/edges leave the viewport.
    b.editor.focus_node("abcdefabcdefabcd");
    b.editor.set_zoom(2.5);
    node_mirror.apply_and_check(b.editor.nodes_mut());
    edge_mirror.apply_and_check(b.editor.edges_mut());

    // Pan across the canvas.
    b.editor.pan_by(-500.0, 100.0);
    node_mirror.apply_and_check(b.editor.nodes_mut());
    edge_mirror.apply_and_check(b.editor.edges_mut());

    // Zoom back out so everything enters again.
    b.editor.zoom_to_fit();
    node_mirror.apply_and_check(b.editor.nodes_mut());
    edge_mirror.apply_and_check(b.editor.edges_mut());

    // Select a card (in-place Changed), reorder (Reset), edit text, add & delete.
    b.editor.select(&["a1b2c3d4e5f60718"], &[]);
    node_mirror.apply_and_check(b.editor.nodes_mut());
    edge_mirror.apply_and_check(b.editor.edges_mut());

    b.editor.reorder_selection("front");
    node_mirror.apply_and_check(b.editor.nodes_mut());
    edge_mirror.apply_and_check(b.editor.edges_mut());

    let new_id = b.editor.add_text(100.0, 100.0, "Nowa");
    node_mirror.apply_and_check(b.editor.nodes_mut());
    edge_mirror.apply_and_check(b.editor.edges_mut());

    b.editor.set_node_text(&new_id, "Zmieniona");
    node_mirror.apply_and_check(b.editor.nodes_mut());
    b.editor.delete_selection();
    node_mirror.apply_and_check(b.editor.nodes_mut());
    edge_mirror.apply_and_check(b.editor.edges_mut());
}

#[test]
fn align_distribute_reorder_nudge_and_mutations() {
    let mut b = Board::new("");
    let n1 = b.editor.add_text(0.0, 0.0, "A");
    let n2 = b.editor.add_text(400.0, 50.0, "B");
    let n3 = b.editor.add_text(900.0, 200.0, "C");

    // Align top.
    b.editor.select(&[&n1, &n2, &n3], &[]);
    b.editor.align_selection("top");
    let y1 = b.editor.node_data(&n1).unwrap().y;
    let y2 = b.editor.node_data(&n2).unwrap().y;
    let y3 = b.editor.node_data(&n3).unwrap().y;
    assert!((y1 - y2).abs() < 1e-9 && (y2 - y3).abs() < 1e-9);

    // Invalid align is a no-op.
    let rev = b.editor.revision();
    b.editor.align_selection("diagonal");
    assert_eq!(b.editor.revision(), rev);

    // Distribute horizontally.
    b.editor.distribute_selection("horizontal");
    let x1 = b.editor.node_data(&n1).unwrap().x;
    let x2 = b.editor.node_data(&n2).unwrap().x;
    let x3 = b.editor.node_data(&n3).unwrap().x;
    assert!(((x2 - x1) - (x3 - x2)).abs() <= 1.0);

    // Reorder: bring n1 to front, then back.
    b.editor.select(&[&n1], &[]);
    b.editor.reorder_selection("front");
    assert_eq!(b.editor.document().nodes.last().unwrap().id, n1);
    b.editor.reorder_selection("back");
    assert_eq!(b.editor.document().nodes.first().unwrap().id, n1);
    b.editor.reorder_selection("forward");
    assert_eq!(b.editor.document().nodes[1].id, n1);
    b.editor.reorder_selection("backward");
    assert_eq!(b.editor.document().nodes[0].id, n1);

    // Empty group is placed below every card.
    b.editor.clear_selection();
    let g = b.editor.add_group("Pusta");
    assert_eq!(b.editor.document().nodes[0].id, g);
    b.editor.set_group_label(&g, "Zmieniona");
    b.editor.set_group_background(&g, "assets\\bg.png", "cover");
    let gd = b.editor.node_data(&g).unwrap();
    assert_eq!(gd.label, "Zmieniona");
    assert_eq!(gd.background, "assets/bg.png");
    assert_eq!(gd.background_style, "cover");

    // Link, file, resize, nudge, reverse edge.
    let link = b.editor.add_link("  https://example.com  ", 10.0, 20.0);
    assert_eq!(
        b.editor.node_data(&link).unwrap().url,
        "https://example.com"
    );
    b.editor.set_node_url(&link, " https://brulion.app ");
    assert_eq!(
        b.editor.node_data(&link).unwrap().url,
        "https://brulion.app"
    );
    b.editor.resize_node(&link, 500.0, 250.0);
    let ld = b.editor.node_data(&link).unwrap();
    assert!((ld.width - 500.0).abs() < 1e-9 && (ld.height - 250.0).abs() < 1e-9);

    let file = b.editor.add_file("Notes\\Plan.md", "Cel", 50.0, 60.0);
    assert_eq!(b.editor.node_data(&file).unwrap().file, "Notes/Plan.md");
    assert_eq!(b.editor.node_data(&file).unwrap().subpath, "#Cel");
    b.editor.set_node_file(&file, "Notes/Other.md", "#Nowy");
    assert_eq!(b.editor.node_data(&file).unwrap().file, "Notes/Other.md");
    assert_eq!(b.editor.node_data(&file).unwrap().subpath, "#Nowy");

    b.editor.select(&[&n1], &[]);
    let ox = b.editor.node_data(&n1).unwrap().x;
    b.editor.nudge_selection(15.0, -10.0);
    assert!((b.editor.node_data(&n1).unwrap().x - (ox + 15.0)).abs() < 1e-9);

    let edge = b.editor.connect_cards(&n1, &n2, "right", "left");
    b.editor.select(&[], &[&edge]);
    b.editor.reverse_selected_edges();
    let ed = b.editor.edge_data(&edge).unwrap();
    assert_eq!(ed.from_node, n2);
    assert_eq!(ed.to_node, n1);
}

#[test]
fn mouse_pan_mode_cancel_hover_double_click_and_editing_node() {
    let mut b = Board::new(spec_sample());

    // Pan mode: left drag pans the canvas and updates cursor.
    b.editor.set_pan_mode(true);
    assert_eq!(b.editor.cursor(), CursorShape::OpenHand);
    let pan_before = b.editor.pan();
    drag(
        &mut b.editor,
        Point::new(100.0, 100.0),
        Point::new(180.0, 140.0),
        Modifiers::NONE,
    );
    assert!((b.editor.pan_x() - (pan_before.x + 80.0)).abs() < 1e-6);
    assert!((b.editor.pan_y() - (pan_before.y + 40.0)).abs() < 1e-6);
    b.editor.set_pan_mode(false);
    assert_eq!(b.editor.cursor(), CursorShape::Arrow);

    // Middle-button drag pans even when pan_mode is false.
    let pan_before = b.editor.pan();
    b.editor.mouse_press(
        Point::new(200.0, 200.0),
        MouseButton::Middle,
        Modifiers::NONE,
    );
    assert_eq!(b.editor.cursor(), CursorShape::ClosedHand);
    b.editor.mouse_move(Point::new(230.0, 210.0));
    b.editor.mouse_release(
        Point::new(230.0, 210.0),
        MouseButton::Middle,
        Modifiers::NONE,
    );
    assert!((b.editor.pan_x() - (pan_before.x + 30.0)).abs() < 1e-6);
    assert!((b.editor.pan_y() - (pan_before.y + 10.0)).abs() < 1e-6);

    // Hover over a card sets hover_node; hovering its right handle sets Cross cursor.
    let p_spec = b.screen(500.0, -200.0);
    b.editor.hover_move(p_spec);
    assert_eq!(b.editor.hover_node(), "0ba565e7f30e0652");
    let right_handle = b.screen(760.0, -200.0);
    b.editor.hover_move(right_handle);
    assert_eq!(b.editor.cursor(), CursorShape::Cross);

    // Select spec/1.0.md and check resize cursors; editing_node suppresses handles and resize.
    click(&mut b.editor, p_spec, Modifiers::NONE, MouseButton::Left);
    let corner_br = b.screen(760.0, 0.0);
    b.editor.hover_move(corner_br);
    assert_eq!(b.editor.cursor(), CursorShape::SizeFDiag);
    assert!(!b.editor.single_rect().is_null());

    b.editor.set_editing_node("0ba565e7f30e0652");
    assert!(b.editor.single_rect().is_null());
    assert!(b.editor.hover_rect().is_null());
    b.editor.hover_move(corner_br);
    assert_eq!(b.editor.cursor(), CursorShape::Unset);
    b.editor.set_editing_node("");

    b.editor.hover_leave();
    assert_eq!(b.editor.hover_node(), "");

    // Cancel gesture reverts an in-progress move.
    let orig_x = b.editor.node_data("0ba565e7f30e0652").unwrap().x;
    b.editor
        .mouse_press(p_spec, MouseButton::Left, Modifiers::NONE);
    b.editor.mouse_move(p_spec + Point::new(60.0, 0.0));
    assert!((b.editor.node_data("0ba565e7f30e0652").unwrap().x - orig_x).abs() > 1.0);
    assert!(b.editor.cancel_gesture());
    assert!(!b.editor.cancel_gesture());
    assert!((b.editor.node_data("0ba565e7f30e0652").unwrap().x - orig_x).abs() < 1e-9);
    assert!(!b.editor.can_undo());

    // Double click on card emits DoubleTapped; on resize corner does not.
    let _ = b.editor.take_events();
    b.editor.mouse_double_click(p_spec, MouseButton::Left);
    assert!(b.editor.take_events().iter().any(|e| matches!(
        e,
        CanvasEvent::DoubleTapped { node_id, .. } if node_id == "0ba565e7f30e0652"
    )));
    b.editor.mouse_double_click(corner_br, MouseButton::Left);
    assert!(
        !b.editor
            .take_events()
            .iter()
            .any(|e| matches!(e, CanvasEvent::DoubleTapped { .. }))
    );

    // Shift-click on an already selected card deselects it.
    click(&mut b.editor, p_spec, Modifiers::SHIFT, MouseButton::Left);
    assert_eq!(b.editor.selection_count(), 0);
}

#[test]
fn wheel_shift_scrollable_and_native_gestures() {
    let mut b = Board::new(spec_sample());

    // Shift + vertical wheel pans horizontally.
    let pan_x = b.editor.pan_x();
    let pan_y = b.editor.pan_y();
    b.editor.wheel(&WheelEvent {
        position: Point::new(400.0, 300.0),
        pixel_delta: Point::default(),
        angle_delta: Point::new(0.0, -120.0),
        modifiers: Modifiers::SHIFT,
    });
    assert!(b.editor.pan_x() < pan_x);
    assert!((b.editor.pan_y() - pan_y).abs() < 1e-9);

    // Scrollable selected card consumes vertical wheel and emits CardScrollRequested.
    b.editor.select(&["8132d4d894c80022"], &[]);
    b.editor.set_scrollable("8132d4d894c80022", true);
    let _ = b.editor.take_events();
    let pan_before = b.editor.pan();
    let on_readme = b.screen(-100.0, 0.0);
    b.editor.wheel(&WheelEvent {
        position: on_readme,
        pixel_delta: Point::new(0.0, -40.0),
        angle_delta: Point::default(),
        modifiers: Modifiers::NONE,
    });
    assert_eq!(b.editor.pan(), pan_before);
    let scrolled: Vec<(String, f64)> = b
        .editor
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            CanvasEvent::CardScrollRequested { node_id, dy } => Some((node_id, dy)),
            _ => None,
        })
        .collect();
    assert_eq!(scrolled.len(), 1);
    assert_eq!(scrolled[0].0, "8132d4d894c80022");
    assert!(scrolled[0].1 > 0.0);

    // Native zoom & smart-zoom gestures.
    let z = b.editor.zoom();
    assert!(b.editor.native_gesture(NativeGesture::Zoom {
        value: 0.5,
        position: Point::new(400.0, 300.0),
    }));
    assert!(b.editor.zoom() > z);
    assert!(b.editor.native_gesture(NativeGesture::SmartZoom));
    assert!(b.editor.zoom() <= 1.0);
}

#[test]
fn touch_gestures_tap_double_tap_long_press_select_mode_and_pinch() {
    let mut b = Board::new(spec_sample());
    let p_readme = b.screen(-100.0, 0.0);

    // Single tap selects card; second tap within 350 ms emits DoubleTapped.
    b.editor.touch(&TouchEvent {
        points: vec![TouchPoint {
            position: p_readme,
            state: TouchPointState::Pressed,
        }],
        time_ms: 1000,
        ..TouchEvent::default()
    });
    assert!(b.editor.long_press_timer_active());
    b.editor.touch(&TouchEvent {
        points: vec![TouchPoint {
            position: p_readme,
            state: TouchPointState::Released,
        }],
        time_ms: 1050,
        ..TouchEvent::default()
    });
    assert!(!b.editor.long_press_timer_active());
    assert_eq!(b.editor.selected_nodes(), vec!["8132d4d894c80022"]);

    let _ = b.editor.take_events();
    b.editor.touch(&TouchEvent {
        points: vec![TouchPoint {
            position: p_readme,
            state: TouchPointState::Pressed,
        }],
        time_ms: 1200,
        ..TouchEvent::default()
    });
    b.editor.touch(&TouchEvent {
        points: vec![TouchPoint {
            position: p_readme,
            state: TouchPointState::Released,
        }],
        time_ms: 1250,
        ..TouchEvent::default()
    });
    assert!(b.editor.take_events().iter().any(|e| matches!(
        e,
        CanvasEvent::DoubleTapped { node_id, .. } if node_id == "8132d4d894c80022"
    )));

    // Long press selects card and requests context menu.
    b.editor.clear_selection();
    let _ = b.editor.take_events();
    let p_spec = b.screen(500.0, -200.0);
    b.editor.touch(&TouchEvent {
        points: vec![TouchPoint {
            position: p_spec,
            state: TouchPointState::Pressed,
        }],
        time_ms: 2000,
        ..TouchEvent::default()
    });
    b.editor.fire_long_press();
    assert_eq!(b.editor.selected_nodes(), vec!["0ba565e7f30e0652"]);
    assert!(b.editor.take_events().iter().any(|e| matches!(
        e,
        CanvasEvent::ContextMenuRequested { node_id, .. } if node_id == "0ba565e7f30e0652"
    )));
    b.editor.touch(&TouchEvent {
        points: vec![TouchPoint {
            position: p_spec,
            state: TouchPointState::Released,
        }],
        time_ms: 2600,
        ..TouchEvent::default()
    });

    // Touch drag on unselected card pans the canvas (does not move the card).
    b.editor.clear_selection();
    let pan_before = b.editor.pan();
    let orig_x = b.editor.node_data("8132d4d894c80022").unwrap().x;
    b.editor.touch(&TouchEvent {
        points: vec![TouchPoint {
            position: p_readme,
            state: TouchPointState::Pressed,
        }],
        time_ms: 3000,
        ..TouchEvent::default()
    });
    b.editor.touch(&TouchEvent {
        points: vec![TouchPoint {
            position: p_readme + Point::new(50.0, 0.0),
            state: TouchPointState::Updated,
        }],
        time_ms: 3020,
        ..TouchEvent::default()
    });
    b.editor.touch(&TouchEvent {
        points: vec![TouchPoint {
            position: p_readme + Point::new(50.0, 0.0),
            state: TouchPointState::Released,
        }],
        time_ms: 3040,
        ..TouchEvent::default()
    });
    assert!((b.editor.node_data("8132d4d894c80022").unwrap().x - orig_x).abs() < 1e-9);
    assert!((b.editor.pan_x() - (pan_before.x + 50.0)).abs() < 1e-6);

    // Two-finger pinch zooms around the midpoint, then lifting one finger continues panning.
    let zoom_before = b.editor.zoom();
    let mid_before = b.editor.to_canvas(400.0, 300.0);
    b.editor.touch(&TouchEvent {
        points: vec![
            TouchPoint {
                position: Point::new(350.0, 300.0),
                state: TouchPointState::Pressed,
            },
            TouchPoint {
                position: Point::new(450.0, 300.0),
                state: TouchPointState::Pressed,
            },
        ],
        time_ms: 4000,
        ..TouchEvent::default()
    });
    b.editor.touch(&TouchEvent {
        points: vec![
            TouchPoint {
                position: Point::new(300.0, 300.0),
                state: TouchPointState::Updated,
            },
            TouchPoint {
                position: Point::new(500.0, 300.0),
                state: TouchPointState::Updated,
            },
        ],
        time_ms: 4020,
        ..TouchEvent::default()
    });
    assert!((b.editor.zoom() - (zoom_before * 2.0)).abs() < 1e-6);
    let mid_after = b.editor.to_canvas(400.0, 300.0);
    assert!((mid_before.x - mid_after.x).abs() < 0.01);
    assert!((mid_before.y - mid_after.y).abs() < 0.01);

    // Lift second finger: remaining finger transitions to Pan, then release ends gesture.
    b.editor.touch(&TouchEvent {
        points: vec![
            TouchPoint {
                position: Point::new(300.0, 300.0),
                state: TouchPointState::Stationary,
            },
            TouchPoint {
                position: Point::new(500.0, 300.0),
                state: TouchPointState::Released,
            },
        ],
        time_ms: 4040,
        ..TouchEvent::default()
    });
    assert!(b.editor.busy());
    b.editor.touch(&TouchEvent {
        points: vec![TouchPoint {
            position: Point::new(300.0, 300.0),
            state: TouchPointState::Released,
        }],
        time_ms: 4060,
        ..TouchEvent::default()
    });
    assert!(!b.editor.busy());

    // Select mode: touch drag on empty canvas draws a rubber band.
    b.editor.set_select_mode(true);
    b.editor.zoom_to_fit();
    let band_a = b.screen(-320.0, -470.0);
    let band_b = b.screen(300.0, -270.0);
    b.editor.touch(&TouchEvent {
        points: vec![TouchPoint {
            position: band_a,
            state: TouchPointState::Pressed,
        }],
        time_ms: 5000,
        ..TouchEvent::default()
    });
    b.editor.touch(&TouchEvent {
        points: vec![TouchPoint {
            position: band_b,
            state: TouchPointState::Updated,
        }],
        time_ms: 5020,
        ..TouchEvent::default()
    });
    assert!(!b.editor.rubber_band().is_null());
    b.editor.touch(&TouchEvent {
        points: vec![TouchPoint {
            position: band_b,
            state: TouchPointState::Released,
        }],
        time_ms: 5040,
        ..TouchEvent::default()
    });
    assert_eq!(
        *b.editor.selected_node_set(),
        set_of(&["7efdbbe0c4742315", "59e896bc8da20699"])
    );
}

#[test]
fn pending_external_merge_waits_until_gesture_ends() {
    let text = obsidian();
    let mut b = Board::new(text);
    let p_card = b.screen(-240.0, -160.0);

    // Begin dragging a card.
    b.editor
        .mouse_press(p_card, MouseButton::Left, Modifiers::NONE);
    b.editor.mouse_move(p_card + Point::new(40.0, 0.0));
    assert!(b.editor.busy());

    // External change arrives mid-drag: deferred (returns true, label not yet applied).
    let theirs = text.replace(r#""label":"Remont kuchni""#, r#""label":"Po geście""#);
    assert!(b.editor.take_external(theirs.as_bytes()));
    assert_eq!(
        b.editor.node_data("5b4c2f0e9a1d3c7e").unwrap().label,
        "Remont kuchni"
    );

    // Release finishes the move and merges the deferred external change.
    b.editor.mouse_release(
        p_card + Point::new(40.0, 0.0),
        MouseButton::Left,
        Modifiers::NONE,
    );
    assert_eq!(
        b.editor.node_data("5b4c2f0e9a1d3c7e").unwrap().label,
        "Po geście"
    );
    assert!(b.editor.modified());
}

#[test]
fn clipboard_copy_cut_paste_files_picture_and_aspect_ratio() {
    let (_guard, cb) = ClipboardGuard::install();
    let host = Rc::new(FakeEditorHost::new());
    host.set_now("2026-10-14 09:30");
    host.set_local_file("/tmp/photo.png", &png_bytes(400, 200));

    let mut b = Board::new(obsidian());
    b.editor.set_host(Some(host.clone()));

    // Copy & cut of a group includes its contained cards.
    assert!(!b.editor.copy_selection());
    b.editor.select(&["5b4c2f0e9a1d3c7e"], &[]);
    assert!(b.editor.copy_selection());
    let copied = cb.text(ClipboardMode::Clipboard);
    assert!(copied.contains("Remont kuchni"));
    assert!(copied.contains("a1b2c3d4e5f60718"));
    assert!(b.editor.cut_selection());
    assert_eq!(b.editor.node_count(), 0);

    // Paste fragment back from clipboard.
    let res = b.editor.paste(400.0, 300.0);
    assert_eq!(res.kind, PasteKind::Cards);
    assert_eq!(res.pasted, 6);

    // Paste local file URL via text/uri-list.
    let url = local_file_url("/tmp/photo.png");
    cb.set_mime_data(
        with_urls(MimeData::default(), &[&url]),
        ClipboardMode::Clipboard,
    );
    let res = b.editor.paste(200.0, 200.0);
    assert_eq!(res.kind, PasteKind::Files);
    assert_eq!(res.pasted, 1);
    let added = b.editor.selected_nodes();
    let pic_node = b.editor.node_data(&added[0]).unwrap();
    // 400x200 picture -> 400 wide, 200 high.
    assert!((pic_node.width - 400.0).abs() < 1e-9);
    assert!((pic_node.height - 200.0).abs() < 1e-9);

    // Paste PNG image from clipboard -> saved as "Pasted image 20261014093000.png".
    let mut png_mime = MimeData::default();
    png_mime.image_png = Some(png_bytes(800, 100));
    cb.set_mime_data(png_mime, ClipboardMode::Clipboard);
    let res = b.editor.paste(-1.0, -1.0);
    assert_eq!(res.kind, PasteKind::Picture);
    assert_eq!(res.pasted, 1);
    let pic_id = &b.editor.selected_nodes()[0];
    let pasted_pic = b.editor.node_data(pic_id).unwrap();
    assert!(pasted_pic.file.contains("Pasted image 20261014093000"));
    // 800x100 -> 400 * 100 / 800 = 50, clamped to 80 minimum.
    assert!((pasted_pic.height - 80.0).abs() < 1e-9);

    // add_files creates one undo step for multiple files.
    let before = b.editor.node_count();
    let ids = b.editor.add_files(&["a.md", "b.md", "c.md"], 0.0, 0.0);
    assert_eq!(ids.len(), 3);
    assert_eq!(b.editor.node_count(), before + 3);
    b.editor.undo();
    assert_eq!(b.editor.node_count(), before);

    // add_dropped_files imports local files and ignores non-local URLs.
    let dropped = b
        .editor
        .add_dropped_files(&["https://example.com/nope.png", &url], 0.0, 0.0);
    assert_eq!(dropped.len(), 1);

    // Oversized text paste is rejected.
    let huge = "a".repeat(CanvasEditor::MAX_PASTED_TEXT + 1);
    assert_eq!(b.editor.paste_text(&huge, 0.0, 0.0).pasted, 0);
}

#[test]
fn models_title_of_arrows_path_and_file_kinds() {
    // title_of across all node types.
    let mut n = Node {
        r#type: "file".into(),
        file: "Projekty/Kuchnia.MD".into(),
        subpath: "#Szafki".into(),
        ..Node::default()
    };
    assert_eq!(title_of(&n), "Kuchnia#Szafki");

    n = Node {
        r#type: "link".into(),
        url: "  https://example.com  ".into(),
        ..Node::default()
    };
    assert_eq!(title_of(&n), "https://example.com");

    n = Node {
        r#type: "group".into(),
        label: "  Grupa   numer\t1  ".into(),
        ..Node::default()
    };
    assert_eq!(title_of(&n), "Grupa numer 1");

    n = Node {
        r#type: "text".into(),
        text: "\n  ## **Nagłówek** z `kodem`\nDruga linia".into(),
        ..Node::default()
    };
    // C++ strips leading `#`, `-`, `*`, `>` one by one before stripInlineMarkup, so leading `**`
    // after `## ` is stripped and leaves the closing `**` unmatched.
    assert_eq!(title_of(&n), "Nagłówek** z kodem");

    n = Node {
        r#type: "text".into(),
        text: "\n  ## Nagłówek **ważny** z `kodem`\nDruga linia".into(),
        ..Node::default()
    };
    assert_eq!(title_of(&n), "Nagłówek ważny z kodem");

    // arrows_path.
    assert_eq!(arrows_path(&[], &[]), "");
    let tri = [
        Point::new(10.0, 20.0),
        Point::new(0.0, 15.0),
        Point::new(0.0, 25.0),
    ];
    assert_eq!(
        arrows_path(&[], &tri),
        "M 10.0 20.0 L 0.0 15.0 L 0.0 25.0 Z"
    );

    // File kind classification through FakeEditorHost + refresh on IndexChanged.
    let host = Rc::new(FakeEditorHost::new());
    host.set_file("Notes/Plan.md", "# Plan");
    host.set_text_asset("Boards/Sub.canvas", r#"{"nodes":[],"edges":[]}"#);
    host.set_text_asset("Pics/Pic.png", "png");
    host.set_text_asset("Docs/Doc.pdf", "%PDF");
    host.set_text_asset("Data/Info.txt", "hi");
    host.set_text_asset(
        "Draw/Sketch.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg"><!-- payload-type:application/vnd.excalidraw+json --></svg>"#,
    );

    let mut b = Board::new("");
    b.editor.set_host(Some(host.clone()));
    let f_note = b.editor.add_file("Notes/Plan.md", "", 0.0, 0.0);
    let f_canvas = b.editor.add_file("Boards/Sub.canvas", "", 100.0, 0.0);
    let f_pic = b.editor.add_file("Pics/Pic.png", "", 200.0, 0.0);
    let f_pdf = b.editor.add_file("Docs/Doc.pdf", "", 300.0, 0.0);
    let f_txt = b.editor.add_file("Data/Info.txt", "", 400.0, 0.0);
    let f_draw = b.editor.add_file("Draw/Sketch.svg", "", 500.0, 0.0);
    let f_miss = b.editor.add_file("Missing.md", "", 600.0, 0.0);
    b.editor.zoom_to_fit();

    let kind_of = |editor: &CanvasEditor, id: &str| {
        let r = editor.nodes().row_of(id).expect("row");
        editor.nodes().row(r).unwrap().file_kind.clone()
    };
    assert_eq!(kind_of(&b.editor, &f_note), "note");
    assert_eq!(kind_of(&b.editor, &f_canvas), "canvas");
    assert_eq!(kind_of(&b.editor, &f_pic), "picture");
    assert_eq!(kind_of(&b.editor, &f_pdf), "pdf");
    assert_eq!(kind_of(&b.editor, &f_txt), "file");
    assert_eq!(kind_of(&b.editor, &f_draw), "drawing");
    assert_eq!(kind_of(&b.editor, &f_miss), "missing");

    // Once Missing.md appears and IndexChanged fires, its kind updates to "note".
    host.set_file("Missing.md", "# Found");
    b.editor.handle_host_event(&HostEvent::IndexChanged);
    assert_eq!(kind_of(&b.editor, &f_miss), "note");

    // Standalone text_card_size sanity check.
    let empty_sz = text_card_size("");
    assert!((empty_sz.width - 250.0).abs() < 1e-9 && (empty_sz.height - 60.0).abs() < 1e-9);
    let long_sz = text_card_size(&"w".repeat(100));
    assert!((long_sz.width - 480.0).abs() < 1e-9 && long_sz.height >= 60.0);
}

#[test]
fn cards_rendering_caching_navigation_colors_and_card_content() {
    let host = Rc::new(FakeEditorHost::new());
    host.set_file(
        "Projekty/Kuchnia.md",
        "# Kuchnia\n\n- kupić farbę\n- [ ] zamówić płytki\n\n## Szafki\n\n1. Górne\n2. Dolne\n",
    );
    host.set_text_asset("assets/płytki.jpg", "jpg");
    host.set_pdf_thumbnail(
        "Docs/Spec.pdf",
        PdfThumbnail {
            state: "ready".into(),
            url: "asset:thumb.png".into(),
            pages: 12,
            ..PdfThumbnail::default()
        },
    );

    let mut cards = CanvasCards::new();
    cards.set_host(Some(host.clone()));
    cards.set_path("Tablica.canvas");
    cards.set_locale("pl");
    cards.set_now("2026-10-14");
    let rev_before = cards.revision();
    let evs = cards.take_events();
    assert!(evs.contains(&CardsEvent::HostChanged));
    assert!(evs.contains(&CardsEvent::PathChanged));
    assert!(evs.contains(&CardsEvent::LocaleChanged));
    assert!(evs.contains(&CardsEvent::NowChanged));

    // Text card rendering + list bullets.
    let mut content = CanvasCardContent::new();
    content.set_kind("text");
    content.set_text("- punkt jeden\n3. punkt trzy\n- [ ] zadanie");
    content.update(Some(&mut cards));
    assert!(content.found());
    assert_eq!(content.rows().len(), 3);
    assert_eq!(content.rows()[0].bullet, "•");
    assert_eq!(content.rows()[1].bullet, "3.");
    assert_eq!(content.rows()[2].bullet, ""); // tasks show a checkbox instead of a bullet
    assert!(
        content
            .take_events()
            .contains(&CardContentEvent::ContentChanged)
    );

    // Re-updating with identical inputs emits no ContentChanged.
    content.update(Some(&mut cards));
    assert!(content.take_events().is_empty());

    // Note card & subpath rendering.
    content.set_kind("note");
    content.set_file("Projekty/Kuchnia.md");
    content.set_subpath("#Szafki");
    content.update(Some(&mut cards));
    assert!(content.found());
    assert!(content.title().contains("Szafki"));
    assert_eq!(content.rows().len(), 2);
    assert_eq!(content.rows()[0].bullet, "1.");
    assert_eq!(content.rows()[1].bullet, "2.");

    // Missing note card.
    let missing = cards.note("Brak.md", "");
    assert!(!missing.found);
    assert_eq!(missing.message, "missingPage");

    // Picture, PDF, and inactive content.
    content.set_kind("picture");
    content.set_file("assets/płytki.jpg");
    content.update(Some(&mut cards));
    assert_eq!(content.picture_url(), "asset:assets/płytki.jpg");

    content.set_kind("pdf");
    content.set_file("Docs/Spec.pdf");
    content.update(Some(&mut cards));
    assert_eq!(content.pdf_state(), "ready");
    assert_eq!(content.pdf_pages(), 12);
    assert_eq!(content.picture_url(), "asset:thumb.png");

    content.set_active(false);
    content.update(Some(&mut cards));
    assert_eq!(content.picture_url(), "");
    assert_eq!(content.pdf_state(), "");
    assert_eq!(content.pdf_pages(), 0);

    // Host events bump revision.
    cards.handle_host_event(&HostEvent::PdfThumbnailChanged("Docs/Spec.pdf".into()));
    assert_eq!(cards.revision(), rev_before + 1);
    cards.handle_host_event(&HostEvent::FileChanged("Projekty/Kuchnia.md".into()));
    assert_eq!(cards.revision(), rev_before + 2);

    // file_title & CanvasColors.
    assert_eq!(CanvasCards::file_title("Projekty/Kuchnia.md"), "Kuchnia");
    assert_eq!(CanvasCards::file_title("assets/płytki.jpg"), "płytki.jpg");
    assert_eq!(CanvasColors::hex("1", false), "#e93147");
    assert_eq!(CanvasColors::hex("1", true), "#fb464c");
    assert_eq!(CanvasColors::normalize("#ABC"), "#aabbcc");
    assert_eq!(CanvasColors::normalize("invalid"), "");

    // Link, file and node navigation.
    assert!(cards.open_link("ext:https://example.com", false));
    assert_eq!(host.opened_urls(), vec!["https://example.com"]);

    assert!(cards.open_link("tag:remont", true));
    let (route, new_pane) = host.last_route().unwrap();
    assert!(new_pane);
    assert_eq!(route.get("view"), Some(&Value::from("tag")));
    assert_eq!(route.get("tag"), Some(&Value::from("remont")));

    assert!(cards.open_link("block:abc123", false));
    let (route, _) = host.last_route().unwrap();
    assert_eq!(route.get("blockId"), Some(&Value::from("abc123")));

    assert!(cards.open_file("Projekty/Kuchnia.md", "#Szafki"));
    let (route, _) = host.last_route().unwrap();
    assert_eq!(route.get("path"), Some(&Value::from("Projekty/Kuchnia.md")));
    assert_eq!(route.get("heading"), Some(&Value::from("Szafki")));
    assert!(!cards.open_file("NieMa.md", ""));
    assert!(!cards.open_link("unknown:foo", false));

    let b = Board::new(obsidian());
    let link_data = b.editor.node_data("abcdefabcdefabcd").unwrap();
    assert!(cards.open_node(&link_data));
    assert_eq!(
        host.opened_urls().last().unwrap(),
        "https://example.com/żółw"
    );

    let file_data = b.editor.node_data("1122334455667788").unwrap();
    assert!(cards.open_node(&file_data));

    // Canvas URL with LocalUrlHost and file_stamp callback.
    let local_host = Rc::new(LocalUrlHost::new());
    local_host
        .inner
        .set_text_asset("Sub.canvas", r#"{"nodes":[],"edges":[]}"#);
    let mut local_cards = CanvasCards::new();
    local_cards.set_host(Some(local_host));
    local_cards.set_file_stamp(Some(Box::new(|_| (999, 42))));
    let cu = local_cards.canvas_url("Sub.canvas", true);
    assert!(cu.starts_with("image://canvas/"));
    assert!(cu.contains("v=999-42&dark=1"));
}

#[test]
fn export_svg_with_host_picture_and_note_callbacks() {
    let host = Rc::new(LocalUrlHost::new());
    host.inner
        .set_file("Projekty/Kuchnia.md", "# Kuchnia\n\nKupić płytki");
    host.inner
        .save_attachment("kafelki.png", &png_bytes(600, 300));

    let mut b = Board::new("");
    b.editor.set_host(Some(host));
    assert!(b.editor.export_svg(false).is_empty());
    assert!(b.editor.export_png_size(false).is_none());

    b.editor.add_file("Projekty/Kuchnia.md", "", 0.0, 0.0);
    let pic_id = b.editor.add_file("assets/kafelki.png", "", 500.0, 0.0);
    // Fallback picture header reading sized 600x300 -> 400x200.
    let pd = b.editor.node_data(&pic_id).unwrap();
    assert!((pd.width - 400.0).abs() < 1e-9 && (pd.height - 200.0).abs() < 1e-9);

    let svg = String::from_utf8(b.editor.export_svg(false)).expect("UTF-8 SVG");
    assert!(svg.contains("Kupić płytki"));
    assert!(svg.contains("data:image/png;base64,"));
}

// =================================================================================================
// Part 3: Property tests (proptest)
// =================================================================================================

proptest! {
    #[test]
    fn prop_screen_canvas_roundtrip(
        zoom in 0.05_f64..=4.0,
        pan_x in -5000.0_f64..=5000.0,
        pan_y in -5000.0_f64..=5000.0,
        x in -5000.0_f64..=5000.0,
        y in -5000.0_f64..=5000.0,
    ) {
        let mut editor = CanvasEditor::new();
        editor.set_animate(false);
        editor.set_size(800.0, 600.0);
        editor.set_zoom(zoom);
        editor.pan_by(-pan_x, -pan_y);
        let s = editor.to_screen(x, y);
        let c = editor.to_canvas(s.x, s.y);
        prop_assert!((c.x - x).abs() < 1e-6);
        prop_assert!((c.y - y).abs() < 1e-6);
    }

    #[test]
    fn prop_zoom_by_preserves_anchor_point(
        init_zoom in 0.1_f64..=3.0,
        factor in 0.25_f64..=4.0,
        ax in 0.0_f64..=800.0,
        ay in 0.0_f64..=600.0,
    ) {
        let mut editor = CanvasEditor::new();
        editor.set_animate(false);
        editor.set_size(800.0, 600.0);
        editor.set_zoom(init_zoom);
        let before = editor.to_canvas(ax, ay);
        editor.zoom_by(factor, ax, ay);
        let after = editor.to_canvas(ax, ay);
        prop_assert!((before.x - after.x).abs() < 1e-5);
        prop_assert!((before.y - after.y).abs() < 1e-5);
        prop_assert!(editor.zoom() >= CanvasEditor::MIN_ZOOM);
        prop_assert!(editor.zoom() <= CanvasEditor::MAX_ZOOM);
    }

    #[test]
    fn prop_undo_redo_sequence_invariants(ops in prop::collection::vec(0u8..7, 1..40)) {
        let mut editor = CanvasEditor::new();
        editor.set_animate(false);
        editor.set_size(800.0, 600.0);
        let counter = Rc::new(Cell::new(0usize));
        let c = counter.clone();
        editor.set_id_source(Some(Box::new(move || {
            let n = c.get() + 1;
            c.set(n);
            format!("p{n}")
        })));
        let mut node_mirror = NodeViewMirror::default();
        let mut edge_mirror = EdgeViewMirror::default();
        node_mirror.apply_and_check(editor.nodes_mut());
        edge_mirror.apply_and_check(editor.edges_mut());

        for (step, op) in ops.into_iter().enumerate() {
            match op {
                0 => {
                    editor.add_text(f64::from(step as i32) * 30.0, 0.0, "card");
                }
                1 => {
                    editor.add_link("https://example.com", 0.0, f64::from(step as i32) * 20.0);
                }
                2 => {
                    editor.color_selection("2");
                }
                3 => {
                    editor.nudge_selection(10.0, -5.0);
                }
                4 => {
                    editor.delete_selection();
                }
                5 => {
                    editor.undo();
                }
                _ => {
                    editor.redo();
                }
            }
            node_mirror.apply_and_check(editor.nodes_mut());
            edge_mirror.apply_and_check(editor.edges_mut());
            // Serialized bytes always parse back with identical content.
            let written = write_canvas(editor.document());
            let reparsed = read_canvas(&written).expect("valid written canvas");
            prop_assert!(reparsed.same_content(editor.document()));
        }
    }

    #[test]
    fn prop_viewport_culling_matches_fresh_sync(
        coords in prop::collection::vec((-1000i32..=1000, -1000i32..=1000), 1..25),
        areas in prop::collection::vec((-800i32..=800, -800i32..=800, 100i32..=900, 100i32..=900), 1..8),
    ) {
        let mut canvas = Canvas::default();
        let mut id_n = 0usize;
        for (x, y) in coords {
            id_n += 1;
            let r = Rect::new(f64::from(x), f64::from(y), 200.0, 80.0);
            let node = make_text_node("item", &r, &mut || format!("id{id_n}"));
            canvas.nodes.push(node);
        }
        let mut model = CanvasNodeModel::new();
        let mut mirror = NodeViewMirror::default();
        let kind_fn = |p: &str| FileKind {
            kind: "file".into(),
            path: p.to_owned(),
        };

        for (step, (ax, ay, aw, ah)) in areas.into_iter().enumerate() {
            let area = Rect::new(f64::from(ax), f64::from(ay), f64::from(aw), f64::from(ah));
            let mut selected = HashSet::new();
            if step % 2 == 0 {
                selected.insert("id1".to_owned());
            }
            model.sync(&canvas, &area, &selected, Some(&kind_fn));
            mirror.apply_and_check(&mut model);

            let mut fresh = CanvasNodeModel::new();
            fresh.sync(&canvas, &area, &selected, Some(&kind_fn));
            prop_assert_eq!(model.rows(), fresh.rows());
        }
    }
}

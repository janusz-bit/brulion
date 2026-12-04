//! atrament-ui's first slice drawn and asked: the gallery's layout, its semantic tree and the
//! AccessKit update made from it, clicks dispatched to the topmost listener, focus by click and
//! by Tab, the device scale — and the headless check of the frame: the same scene drawn by the
//! CPU renderer and by the GPU renderer offscreen, every pixel within 2 per channel.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use atrament_base::{Pixel, Point, Size, rgb};
use atrament_gpu::{GpuContext, GpuFrameBuilder, GpuRenderer, Offscreen};
use atrament_raster::{RasterRenderer, RasterTarget};
use atrament_scene::Primitive;
use atrament_text::FontCollection;
use atrament_ui::gallery::{GalleryState, gallery};
use atrament_ui::*;

fn fonts() -> FontCollection {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts");
    let mut fonts = FontCollection::new();
    for f in [
        "ui/BrulionInter-Regular.ttf",
        "ui/BrulionInter-Bold.ttf",
        "BrulionEmoji.ttf",
        "BrulionMath.otf",
    ] {
        assert_eq!(fonts.add_font_file(dir.join(f)).len(), 1, "{f}");
    }
    fonts.set_fallback_families(&["Brulion Emoji", "Brulion Math"]);
    fonts
}

fn window(scale: f32) -> Window {
    Window::new(
        fonts(),
        Size {
            width: 480.0,
            height: 520.0,
        },
        scale,
    )
}

fn node<'a>(w: &'a Window, role: Role, label: &str) -> &'a SemanticNode {
    w.semantics()
        .iter()
        .find(|n| n.role == role && n.label == label)
        .unwrap_or_else(|| panic!("no {role:?} {label:?} in {:#?}", w.semantics()))
}

fn centre(n: &SemanticNode) -> Point {
    n.bounds.center()
}

#[test]
fn gallery_semantics() {
    let state = Rc::new(RefCell::new(GalleryState::default()));
    let mut w = window(1.0);
    w.draw(gallery(&state));
    assert!(w.scene().len() > 100, "{} primitives", w.scene().len());
    let nodes = w.semantics();
    assert_eq!(nodes[0].role, Role::Window);
    assert_eq!(nodes[0].parent, None);
    let heading = node(&w, Role::Heading, "Atrament w Ruście");
    assert_eq!(heading.parent, Some(0));
    let card = node(&w, Role::Group, "Notatka");
    let save = node(&w, Role::Button, "Zapisz");
    let cancel = node(&w, Role::Button, "Anuluj");
    // The buttons sit in the card, side by side, the card below the heading.
    assert!(card.bounds.top() >= heading.bounds.bottom());
    assert!(card.bounds.contains(centre(save)) && card.bounds.contains(centre(cancel)));
    assert!(save.bounds.right() <= cancel.bounds.left());
    assert!((save.bounds.top() - cancel.bounds.top()).abs() < 0.01);
    // Their labels, as text nodes under them.
    let label = &nodes[save.children[0]];
    assert_eq!((label.role, label.label.as_str()), (Role::Label, "Zapisz"));
    let list = node(&w, Role::List, "Lista");
    assert_eq!(list.children.len(), 3);
    for &c in &list.children {
        assert_eq!(nodes[c].role, Role::ListItem);
    }
    node(&w, Role::ListItem, "Spotkanie z Łucją — 14:30");
    // The paragraph wraps inside the card.
    let paragraph = nodes
        .iter()
        .find(|n| n.label.starts_with("Brulion trzyma"))
        .unwrap();
    assert!(paragraph.bounds.height() > 40.0, "{:?}", paragraph.bounds);
    assert!(paragraph.bounds.right() <= card.bounds.right());
}

#[test]
fn clicks_and_focus() {
    let state = Rc::new(RefCell::new(GalleryState::default()));
    let mut w = window(1.0);
    w.draw(gallery(&state));
    let save = centre(node(&w, Role::Button, "Zapisz"));
    let cancel = centre(node(&w, Role::Button, "Anuluj"));
    assert!(w.click(save));
    assert!(w.click(save));
    assert_eq!(state.borrow().clicks, 2);
    assert_eq!(w.focused(), Some(state.borrow().save));
    w.draw(gallery(&state));
    node(&w, Role::Label, "Kliknięto: 2");
    // The focus stays on an element drawn again.
    assert_eq!(w.focused(), Some(state.borrow().save));
    assert!(w.click(cancel));
    assert_eq!(state.borrow().clicks, 0);
    // Nothing under the pointer: nothing called, the focus kept.
    assert!(!w.click(Point { x: 2.0, y: 2.0 }));
    assert_eq!(w.focused(), Some(state.borrow().cancel));
    // The checkbox toggles; its label changes in the next frame.
    let check = centre(node(&w, Role::CheckBox, "Przypomnij jutro o 9:00"));
    assert_eq!(
        node(&w, Role::CheckBox, "Przypomnij jutro o 9:00").toggled,
        Some(false)
    );
    assert!(w.click(check));
    assert!(state.borrow().checked);
    w.draw(gallery(&state));
    assert_eq!(
        node(&w, Role::CheckBox, "Przypomnij jutro o 9:00").toggled,
        Some(true)
    );
    node(&w, Role::Label, "✓");
}

#[test]
fn tab_order_is_paint_order() {
    let state = Rc::new(RefCell::new(GalleryState::default()));
    let mut w = window(1.0);
    w.draw(gallery(&state));
    let s = state.borrow();
    assert_eq!(w.focused(), None);
    w.focus_next();
    assert_eq!(w.focused(), Some(s.check));
    w.focus_next();
    assert_eq!(w.focused(), Some(s.save));
    w.focus_next();
    assert_eq!(w.focused(), Some(s.cancel));
    w.focus_next();
    assert_eq!(w.focused(), Some(s.check));
    w.focus_previous();
    assert_eq!(w.focused(), Some(s.cancel));
    // A focused element no longer drawn loses the focus.
    w.draw(div().child(text("pusto")));
    assert_eq!(w.focused(), None);
}

#[test]
fn accesskit_tree() {
    let state = Rc::new(RefCell::new(GalleryState::default()));
    let mut w = window(2.0);
    w.draw(gallery(&state));
    w.focus(&state.borrow().cancel);
    let update = w.accesskit_update();
    assert_eq!(update.nodes.len(), w.semantics().len());
    let tree = update.tree.as_ref().unwrap();
    assert_eq!(tree.root, update.nodes[0].0);
    assert_eq!(update.nodes[0].1.role(), accesskit::Role::Window);
    let cancel = w
        .semantics()
        .iter()
        .position(|n| n.role == Role::Button && n.label == "Anuluj")
        .unwrap();
    assert_eq!(update.focus, update.nodes[cancel].0);
    let (_, node) = &update.nodes[cancel];
    assert_eq!(node.role(), accesskit::Role::Button);
    assert_eq!(node.label(), Some("Anuluj"));
    let check = w
        .semantics()
        .iter()
        .position(|n| n.role == Role::CheckBox)
        .unwrap();
    assert_eq!(
        update.nodes[check].1.toggled(),
        Some(accesskit::Toggled::False)
    );
    // Bounds in device pixels (scale 2).
    let b = node.bounds().unwrap();
    let logical = w.semantics()[cancel].bounds;
    assert!((b.x0 - 2.0 * logical.left() as f64).abs() < 1e-3);
    assert!((b.y1 - 2.0 * logical.bottom() as f64).abs() < 1e-3);
    // Every child is a node of the update.
    let ids: std::collections::HashSet<_> = update.nodes.iter().map(|(id, _)| *id).collect();
    for (_, n) in &update.nodes {
        assert!(n.children().iter().all(|c| ids.contains(c)));
    }
}

#[test]
fn device_scale() {
    let state = Rc::new(RefCell::new(GalleryState::default()));
    let glyph_heights = |scale: f32| {
        let mut w = window(scale);
        assert_eq!(
            w.device_size(),
            ((480.0 * scale).ceil() as i32, (520.0 * scale).ceil() as i32)
        );
        w.draw(gallery(&state));
        w.scene()
            .primitives()
            .iter()
            .filter_map(|p| match p {
                Primitive::MonochromeSprite(s) => Some(s.bounds.height()),
                _ => None,
            })
            .fold(0.0f32, f32::max)
    };
    let (one, two) = (glyph_heights(1.0), glyph_heights(2.0));
    assert!((two / one - 2.0).abs() < 0.2, "{one} → {two}");
}

/// The frame drawn by both renderers: the GPU's pixels within 2 per channel of the CPU's.
#[test]
fn cpu_and_gpu_draw_the_same_gallery() {
    let state = Rc::new(RefCell::new(GalleryState::default()));
    for scale in [1.0f32, 1.5] {
        let mut w = window(scale);
        w.draw(gallery(&state));
        let (width, height) = w.device_size();
        let clear = rgb(0xffffff);
        let mut cpu = RasterTarget::new(width, height);
        RasterRenderer::new().render_target(w.scene(), w.atlas(), &mut cpu, clear, None);
        let Some(context) = GpuContext::headless() else {
            eprintln!("no GPU adapter: the GPU half is skipped");
            return;
        };
        let mut renderer = GpuRenderer::new(&context, wgpu::TextureFormat::Rgba8Unorm);
        let mut builder = GpuFrameBuilder::new();
        let frame = builder.build(w.scene(), w.atlas(), width, height);
        let target = Offscreen::new(&context, width, height);
        let mut paths = std::mem::take(builder.path_atlas_mut());
        renderer.render(&frame, w.atlas_mut(), &mut paths, target.view(), clear, 1.0);
        let gpu: Vec<Pixel> = target.read(&context);
        let mut largest = 0;
        for (a, b) in gpu.iter().zip(&cpu.pixels) {
            for (x, y) in [(a.r, b.r), (a.g, b.g), (a.b, b.b), (a.a, b.a)] {
                largest = largest.max((x as i32 - y as i32).abs());
            }
        }
        eprintln!(
            "scale {scale}: {} primitives, {} batches on {}; largest difference {largest}",
            w.scene().len(),
            frame.batches.len(),
            context.adapter.name
        );
        assert!(largest <= 2, "scale {scale}: largest difference {largest}");
    }
}

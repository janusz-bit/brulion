//! tst_atrament_accessibility's cases in Rust (`tests/atrament/ui/tst_atrament_accessibility.cpp`;
//! text offsets in UTF-8 bytes): the semantic tree on the test platform — what elements say about
//! themselves (roles, names from text, states, bounds), ids that stay across frames, actions of an
//! assistive technology reaching the elements' listeners, text inputs, list items, scrolling, the
//! events between frames, hit tests, the dump's lines, live regions, pane titles, value texts, a
//! text field's frame, role and description changes, the focused node followed, scroll pages and
//! text attributes — and nothing built while no assistive technology listens.
//!
//! Left out of ported cases: `nothingBuiltWhenDisabled`'s frame arena sizes (the Rust window has
//! no frame arena: `FrameStats` has no `arenaBytes`), and `textAttributesAtRunBoundaries`' row
//! "before the start" (offsets are `usize` here: there is no −3).

mod common;

use std::rc::Rc;

use atrament_base::{Color, Rect, Size, TextRange, pt, rgb};
use atrament_text::{FontCollection, FontStyle, FontWeight};
use atrament_ui::accessibility::{spoken_text, text_attributes_at};
use atrament_ui::testplatform::{TestPlatform, TestWindow};
use atrament_ui::textinput::{TextInput, TextInputOptions};
use atrament_ui::*;

use AccessibilityEventType as Ev;

/// Inter's regular face and Brulion Emoji as the fallback, as the C++ test loads them.
fn fonts() -> FontCollection {
    let dir = common::font_dir();
    let mut f = FontCollection::new();
    for file in ["ui/BrulionInter-Regular.ttf", "BrulionEmoji.ttf"] {
        assert_eq!(f.add_font_file(dir.join(file)).len(), 1, "{file}");
    }
    f.set_fallback_families(&["Brulion Emoji"]);
    f
}

/// Inter's regular, bold and italic faces: text attributes read a run's own face.
fn fonts_with_bold() -> FontCollection {
    let dir = common::font_dir();
    let mut f = FontCollection::new();
    for file in [
        "ui/BrulionInter-Regular.ttf",
        "ui/BrulionInter-Bold.ttf",
        "ui/BrulionInter-Italic.ttf",
    ] {
        assert_eq!(f.add_font_file(dir.join(file)).len(), 1, "{file}");
    }
    f
}

struct H {
    _platform: Rc<TestPlatform>,
    app: App,
    tw: TestWindow,
}

impl H {
    /// A window of `size` showing the view `make` makes; the tree built when `accessible`.
    fn open<T: Render>(
        size: (f32, f32),
        fonts: FontCollection,
        accessible: bool,
        make: impl FnOnce(&mut Context<T>) -> T,
    ) -> (H, Entity<T>) {
        let platform = TestPlatform::new();
        let mut app = App::new(platform.clone(), fonts);
        let view = app.new_entity(make);
        let tw = platform.open_window(
            &mut app,
            Size {
                width: size.0,
                height: size.1,
            },
            1.0,
            view.view(),
        );
        tw.set_rasterize(false); // the tree is what is tested, not pixels
        let mut h = H {
            _platform: platform,
            app,
            tw,
        };
        h.with(|w, _| w.set_accessibility_enabled(accessible));
        h.settle();
        (h, view)
    }
    fn window(&self) -> &Window {
        self.app.window(self.tw.id).expect("the window")
    }
    fn tree(&self) -> &AccessibilityTree {
        self.window().accessibility_tree()
    }
    fn settle(&mut self) -> u32 {
        self.tw.settle(&mut self.app)
    }
    /// `f` with the window, without settling (as the C++ calls the window directly).
    fn with<R>(&mut self, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        self.app.update_window(self.tw.id, f).expect("the window")
    }
    fn events(&self) -> Vec<AccessibilityEvent> {
        self.tw.take_accessibility_events()
    }
    fn act(&mut self, node: AccessNodeId, action: AccessibilityAction) -> bool {
        self.request(node, AccessibilityActionRequest::new(action))
    }
    fn request(&mut self, node: AccessNodeId, request: AccessibilityActionRequest) -> bool {
        self.with(|w, cx| w.perform_accessibility_action(node, &request, cx))
    }
    /// `f` on the view, notified, then a settled frame.
    fn change<T: 'static>(&mut self, view: &Entity<T>, f: impl FnOnce(&mut T)) {
        view.update(&mut self.app, |v, cx| {
            f(v);
            cx.notify();
        });
        self.settle();
    }
    fn refresh(&mut self) -> u32 {
        self.with(|w, _| w.refresh());
        self.settle()
    }
}

/// The first node with `role` (and `name`, unless empty).
fn find<'a>(tree: &'a AccessibilityTree, role: Role, name: &str) -> Option<&'a AccessibilityNode> {
    tree.nodes()
        .iter()
        .find(|n| n.role == role && (name.is_empty() || n.name == name))
}

fn id_of(tree: &AccessibilityTree, role: Role, name: &str) -> AccessNodeId {
    find(tree, role, name)
        .unwrap_or_else(|| panic!("no {role:?} {name:?} in\n{}", tree.dump()))
        .id
}

/// Events of `kind` (about `node`, unless 0).
fn count(events: &[AccessibilityEvent], kind: Ev, node: AccessNodeId) -> usize {
    events
        .iter()
        .filter(|e| e.kind == kind && (node == 0 || e.node == node))
        .count()
}

fn request(
    action: AccessibilityAction,
    text: &str,
    range: TextRange,
) -> AccessibilityActionRequest {
    let mut r = AccessibilityActionRequest::new(action);
    r.text = text.to_string();
    r.range = range;
    r
}

// --- views

struct Settings {
    title: String,
    saves: u32,
    notifications: bool,
    deletes: u32,
    extra: bool,
    name: Entity<TextInput>,
}

impl Settings {
    fn new(cx: &mut Context<Settings>) -> Settings {
        Settings {
            title: "Ustawienia".into(),
            saves: 0,
            notifications: false,
            deletes: 0,
            extra: false,
            name: cx.new_entity(|cx| {
                TextInput::new(
                    cx,
                    TextInputOptions {
                        placeholder: "Twoje imię".into(),
                        label: "Imię".into(),
                        ..Default::default()
                    },
                )
            }),
        }
    }
}

impl Render for Settings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex_col()
            .gap(4.0)
            .p(8.0)
            .child(
                div()
                    .role(Role::Heading)
                    .aria_level(1)
                    .child(self.title.clone()),
            )
            .child(if self.extra {
                div()
                    .id("extra")
                    .h(20.0)
                    .aria_label("Więcej opcji")
                    .on_click(|_, _, _| {})
                    .child("⋯")
                    .into_any()
            } else {
                empty()
            })
            .child(
                div()
                    .id("save")
                    .h(24.0)
                    .flex_row()
                    .on_click(cx.listener(|s: &mut Settings, e: &ClickEvent, _, c| {
                        s.saves += if e.from_accessibility { 1 } else { 100 };
                        c.notify();
                    }))
                    .child(div().aria_hidden(true).child("💾"))
                    .child("Zapisz")
                    .child("zmiany"),
            )
            .child(
                div()
                    .id("notify")
                    .h(24.0)
                    .checked(self.notifications)
                    .on_click(cx.listener(|s: &mut Settings, _: &ClickEvent, _, c| {
                        s.notifications = !s.notifications;
                        c.notify();
                    }))
                    .child("Powiadomienia"),
            )
            .child(
                div()
                    .id("delete")
                    .h(24.0)
                    .disabled(true)
                    .on_click(cx.listener(|s: &mut Settings, _: &ClickEvent, _, c| {
                        s.deletes += 1;
                        c.notify();
                    }))
                    .child("Usuń konto"),
            )
            .child("Zażółć gęślą jaźń")
            .child(div().h(30.0).child(self.name.clone()))
    }
}

fn settings(size: (f32, f32), accessible: bool) -> (H, Entity<Settings>) {
    H::open(size, fonts(), accessible, Settings::new)
}

struct Rows {
    selected: usize,
}

impl Render for Rows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selected;
        let this = cx.weak_entity();
        div().size_full().child(
            list::uniform_list("rows", 1000, move |i, _, _| {
                let this = this.clone();
                div()
                    .id(ElementId::indexed("row", i as u64))
                    .h(20.0)
                    .flex_row()
                    .selected(selected == i)
                    .on_click(move |_, _, app| {
                        this.update(app, |r, c| {
                            r.selected = i;
                            c.notify();
                        });
                    })
                    .child(div().aria_hidden(true).w(10.0).child("•"))
                    .child(format!("Wiersz {}", i + 1))
                    .into_any()
            })
            .item_height(20.0)
            .w_full()
            .h(100.0)
            .aria_label("Notatki"),
        )
    }
}

struct Scroller;

impl Render for Scroller {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let buttons = (0..10u64).map(|i| {
            div()
                .id(ElementId::indexed("b", i))
                .h(40.0)
                .flex_shrink_0()
                .on_click(|_, _, _| {})
                .child(format!("Przycisk {i}"))
        });
        div().size_full().child(
            div()
                .id("scroller")
                .h(100.0)
                .flex_col()
                .overflow_y_scroll()
                .children(buttons),
        )
    }
}

/// A status line read out when it changes (a live region), a section shown as a pane with its
/// title, and a slider whose value is said in words.
struct Regions {
    live: Live,
    status: String,
    pane_shown: bool,
    pane: String,
    level: f32,
    level_text: String,
}

impl Default for Regions {
    fn default() -> Self {
        Regions {
            live: Live::Polite,
            status: "Zapisano 0 razy".into(),
            pane_shown: true,
            pane: "Dziennik".into(),
            level: 40.0,
            level_text: "40 %".into(),
        }
    }
}

impl Render for Regions {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex_col()
            .p(8.0)
            .gap(4.0)
            .child(
                div()
                    .id("status")
                    .h(20.0)
                    .aria_live(self.live)
                    .child(self.status.clone()),
            )
            .child(if self.pane_shown {
                div()
                    .id("pane")
                    .h(40.0)
                    .pane_title(&self.pane)
                    .child("Treść sekcji")
                    .into_any()
            } else {
                empty()
            })
            .child(
                div()
                    .id("level")
                    .h(20.0)
                    .role(Role::Slider)
                    .aria_label("Głośność")
                    .range_value(self.level, 0.0, 100.0, 10.0)
                    .aria_value_text(&self.level_text),
            )
    }
}

/// A text field in a frame of 200 × 40 at (8, 8), padded 12 / 9: drawn (a border, a background),
/// not drawn (nothing, a border's colour without its width, a width without a colour, a drawn box
/// beside the field in it), or drawn around a button before the field.
#[derive(Clone, Copy, Debug, PartialEq)]
enum FieldFrame {
    None,
    Border,
    Background,
    AfterAButton,
    BorderColourOnly,
    BorderWidthOnly,
    BesideABox,
}

struct Field {
    frame: FieldFrame,
    input: Entity<TextInput>,
    /// The frame moved down.
    shift: f32,
}

impl Field {
    fn new(cx: &mut Context<Field>, frame: FieldFrame, options: TextInputOptions) -> Field {
        Field {
            frame,
            input: cx.new_entity(|cx| TextInput::new(cx, options)),
            shift: 0.0,
        }
    }
}

impl Render for Field {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame;
        let mut b = div()
            .id("frame")
            .w(200.0)
            .h(40.0)
            .mt(self.shift)
            .px(12.0)
            .py(9.0)
            .flex_row()
            .items_center();
        if frame == FieldFrame::Border {
            b = b.border(1.0).border_color(rgb(0x8c959f));
        }
        if frame == FieldFrame::Background || frame == FieldFrame::AfterAButton {
            b = b.bg(rgb(0xf0f2f4));
        }
        if frame == FieldFrame::AfterAButton {
            b = b.child(
                div()
                    .id("clear")
                    .w(20.0)
                    .h(20.0)
                    .flex_shrink_0()
                    .on_click(|_, _, _| {})
                    .child("Wyczyść"),
            );
        }
        if frame == FieldFrame::BorderColourOnly {
            b = b.border_color(rgb(0x8c959f));
        }
        if frame == FieldFrame::BorderWidthOnly {
            b = b.border(1.0);
        }
        if frame == FieldFrame::BesideABox {
            b = b.child(div().w(20.0).h(20.0).flex_shrink_0().bg(rgb(0xd27bff)));
        }
        div().size_full().p(8.0).child(b.child(self.input.clone()))
    }
}

/// A node whose role and description change.
struct Changing {
    role: Role,
    description: String,
}

impl Render for Changing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            div()
                .id("n")
                .w(100.0)
                .h(20.0)
                .role(self.role)
                .aria_label("Pole")
                .aria_description(&self.description),
        )
    }
}

/// A scroll view along one axis whose content is `extra` px longer than it.
struct Overflowing {
    horizontal: bool,
    extra: f32,
}

impl Render for Overflowing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let view = div().id("s").w(100.0).h(40.0);
        let view = if self.horizontal {
            view.flex_row()
                .overflow_x_scroll()
                .child(div().w(100.0 + self.extra).h(20.0).flex_shrink_0())
        } else {
            view.flex_col()
                .overflow_y_scroll()
                .child(div().w(50.0).h(40.0 + self.extra).flex_shrink_0())
        };
        div().size_full().child(view)
    }
}

/// One element of a kind, for its line in the dump.
#[derive(Clone, Copy, Debug)]
enum Shown {
    Collapsed,
    Expanded,
    Checked,
    Selected,
    Disabled,
    Heading,
    Value,
    Description,
    LineBreak,
}

struct OneNode {
    kind: Shown,
}

impl Render for OneNode {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let d = div().w(100.0).h(20.0); // (an empty box would be offscreen)
        let d = match self.kind {
            Shown::Collapsed => d
                .id("more")
                .on_click(|_, _, _| {})
                .expanded(false)
                .child("Więcej"),
            Shown::Expanded => d
                .id("more")
                .on_click(|_, _, _| {})
                .expanded(true)
                .child("Więcej"),
            Shown::Checked => d
                .id("done")
                .on_click(|_, _, _| {})
                .checked(true)
                .child("Gotowe"),
            Shown::Selected => d.role(Role::Tab).selected(true).child("Dziennik"),
            Shown::Disabled => d
                .id("del")
                .on_click(|_, _, _| {})
                .disabled(true)
                .child("Usuń"),
            Shown::Heading => d.role(Role::Heading).aria_level(2).child("Zadania"),
            Shown::Value => d.aria_label("Kolor").aria_value("żółty"),
            Shown::Description => d.aria_label("Kolor").aria_description("Wybierz barwę"),
            Shown::LineBreak => d.child("Pierwsza\nDruga"),
        };
        div().size_full().child(d)
    }
}

/// A paragraph in three looks — "Zażółć" red, "gęślą" bold, "jaźń" underlined and struck
/// through, italic — and a text input of its own size and colour.
const STYLED: &str = "Zażółć gęślą jaźń";
const RED: Color = rgb(0xc0392b);
const INK: Color = rgb(0x1f2430);
const BLUE: Color = rgb(0x2c6aa3);

/// The byte range of `piece` in `STYLED`.
fn styled_range(piece: &str) -> TextRange {
    let at = STYLED.find(piece).expect("in the text");
    TextRange::new(at, at + piece.len())
}

struct StyledText {
    field: Entity<TextInput>,
}

impl StyledText {
    fn new(cx: &mut Context<StyledText>) -> StyledText {
        StyledText {
            field: cx.new_entity(|cx| {
                TextInput::new(
                    cx,
                    TextInputOptions {
                        text: "Łucja Żółć".into(),
                        label: "Imię".into(),
                        ..Default::default()
                    },
                )
            }),
        }
    }
}

impl Render for StyledText {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let red = TextStyleRefinement {
            color: Some(RED),
            ..Default::default()
        };
        let bold = TextStyleRefinement {
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        };
        let marked = TextStyleRefinement {
            underline: Some(Some(UnderlineStyle::default())),
            strikethrough: Some(true),
            font_style: Some(FontStyle::Italic),
            ..Default::default()
        };
        div()
            .size_full()
            .flex_col()
            .font_family("Brulion Inter")
            .text_color(INK)
            .child(
                div().w(230.0).h(24.0).text_size(15.0).child(
                    text(STYLED)
                        .span(styled_range("Zażółć"), red)
                        .span(styled_range("gęślą"), bold)
                        .span(styled_range("jaźń"), marked),
                ),
            )
            .child(
                div()
                    .w(200.0)
                    .h(30.0)
                    .text_size(18.0)
                    .text_color(BLUE)
                    .child(self.field.clone()),
            )
    }
}

// --- the cases

#[test]
fn nothing_built_when_disabled() {
    let (mut h, _view) = settings((240.0, 320.0), false);
    assert!(!h.window().accessibility_enabled());
    assert!(h.tree().is_empty());
    assert!(h.events().is_empty());
    assert!(!h.act(1, AccessibilityAction::Click));

    // Turned on: the next frame builds it, and says the tree is new.
    h.with(|w, _| w.set_accessibility_enabled(true));
    assert!(h.tw.frame_requested());
    h.settle();
    assert!(!h.tree().is_empty());
    let events = h.events();
    assert_eq!(count(&events, Ev::TreeReset, 0), 1);

    // Off again: gone with the next frame, no events.
    h.with(|w, _| w.set_accessibility_enabled(false));
    h.settle();
    assert!(h.tree().is_empty());
    assert!(h.events().is_empty());
}

#[test]
fn tree_of_a_small_view() {
    let (h, _view) = settings((240.0, 320.0), true);
    let tree = h.tree();
    assert_eq!(
        tree.dump(),
        "window\n\
         \x20 heading 1 \"Ustawienia\"\n\
         \x20 button \"Zapisz zmiany\"\n\
         \x20 checkBox \"Powiadomienia\" [unchecked]\n\
         \x20 button \"Usuń konto\" [disabled]\n\
         \x20 text \"Zażółć gęślą jaźń\"\n\
         \x20 textInput \"Imię\" (Twoje imię) [focusable, editable]\n"
    );

    let root = tree.root().expect("a root");
    assert_eq!(root.role, Role::Window);
    assert_eq!(root.bounds, Rect::from_xywh(0.0, 0.0, 240.0, 320.0));
    assert_eq!(root.children.len(), 6);

    let save = find(tree, Role::Button, "Zapisz zmiany").expect("save");
    assert_eq!(save.bounds.left(), 8.0);
    assert_eq!(save.bounds.width(), 240.0 - 16.0);
    assert_eq!(save.bounds.height(), 24.0);
    assert_eq!(tree.parent_of(save).map(|p| p.id), Some(root.id));
    assert_eq!(save.children.len(), 0); // its text is its name, not nodes
    assert!(save.has_action(AccessibilityAction::Click));
    assert!(!save.has_action(AccessibilityAction::Focus));

    let disabled = find(tree, Role::Button, "Usuń konto").expect("delete");
    assert!(disabled.states.disabled);
    assert!(!disabled.has_action(AccessibilityAction::Click));

    let heading = find(tree, Role::Heading, "").expect("a heading");
    assert_eq!(heading.level, 1);
    assert!(heading.bounds.top() >= 8.0 && heading.bounds.bottom() <= save.bounds.top());

    let text = find(tree, Role::Text, "Zażółć gęślą jaźń").expect("the text");
    assert!(text.text_layout.is_some());
    assert!(text.bounds.width() > 0.0);

    let input = find(tree, Role::TextInput, "").expect("the input");
    assert_eq!(input.name, "Imię");
    assert_eq!(input.description, "Twoje imię");
    assert!(input.value.is_empty());
    assert!(input.states.editable && !input.states.multiline && !input.states.focused);
    assert!(input.has_action(AccessibilityAction::SetValue));
    assert!(input.text_layout.is_some());
    assert_eq!(
        tree.find(input.id).map(|n| n.tree_index),
        Some(input.tree_index)
    );
    assert!(tree.focused().is_none());
}

#[test]
fn ids_stay_across_frames() {
    let (mut h, view) = settings((240.0, 320.0), true);
    let before: Vec<AccessNodeId> = h.tree().nodes().iter().map(|n| n.id).collect();
    assert_eq!(before.len(), 7);
    assert!(before.iter().all(|&id| id != 0));
    let unique: std::collections::BTreeSet<_> = before.iter().collect();
    assert_eq!(unique.len(), before.len());

    // Another frame, another name: the same nodes.
    h.change(&view, |s| s.title = "Ustawienia konta".into());
    let after: Vec<AccessNodeId> = h.tree().nodes().iter().map(|n| n.id).collect();
    assert_eq!(after, before);
    assert_eq!(
        find(h.tree(), Role::Heading, "").unwrap().name,
        "Ustawienia konta"
    );

    // A node more: the others keep theirs.
    h.change(&view, |s| s.extra = true);
    let tree = h.tree();
    assert_eq!(tree.len(), 8);
    for id in &before {
        assert!(tree.find(*id).is_some());
    }
    let extra = find(tree, Role::Button, "Więcej opcji").expect("the extra button");
    assert_eq!(extra.index_in_parent, 1);
}

#[test]
fn actions_reach_listeners() {
    let (mut h, view) = settings((240.0, 320.0), true);
    let save = id_of(h.tree(), Role::Button, "Zapisz zmiany");
    let notify = id_of(h.tree(), Role::CheckBox, "");
    let del = find(h.tree(), Role::Button, "Usuń konto").unwrap();
    let (delete_id, delete_center) = (del.id, del.bounds.center());
    h.events();

    assert!(h.act(save, AccessibilityAction::Click));
    assert_eq!(view.read(&h.app).saves, 1); // a click from the screen reader, not the mouse
    assert!(!h.act(save, AccessibilityAction::Increment)); // not a slider
    assert!(!h.act(save, AccessibilityAction::Focus)); // not focusable

    assert!(h.act(notify, AccessibilityAction::Click));
    assert!(view.read(&h.app).notifications);
    h.settle();
    let b = h.tree().find(notify).expect("the check box");
    assert!(b.states.checked && b.states.checkable);
    let events = h.events();
    assert_eq!(count(&events, Ev::StateChanged, notify), 1);
    for e in events.iter().filter(|e| e.kind == Ev::StateChanged) {
        assert!(e.changed.checked && !e.changed.disabled);
    }

    // Disabled: neither the tree nor the mouse reaches its listener.
    assert!(!h.act(delete_id, AccessibilityAction::Click));
    h.tw.simulate_click(&mut h.app, delete_center);
    assert_eq!(view.read(&h.app).deletes, 0);

    // A node that is gone does nothing.
    assert!(!h.act(0x1234, AccessibilityAction::Click));
}

#[test]
fn text_input_through_the_tree() {
    let (mut h, view) = settings((240.0, 320.0), true);
    let field = view.read(&h.app).name.clone();
    let input = id_of(h.tree(), Role::TextInput, "");
    h.events();

    assert!(h.act(input, AccessibilityAction::Focus));
    h.settle();
    assert!(field.read(&h.app).focus_handle().is_focused(h.window()));
    assert_eq!(h.tree().focused().map(|n| n.id), Some(input));
    assert!(h.tree().find(input).unwrap().states.focused);
    let events = h.events();
    assert_eq!(count(&events, Ev::Focus, input), 1);

    let set_value = request(
        AccessibilityAction::SetValue,
        "Łucja Żółć",
        TextRange::default(),
    );
    assert!(h.request(input, set_value));
    assert_eq!(field.read(&h.app).text(), "Łucja Żółć");
    h.settle();
    let node = h.tree().find(input).unwrap();
    assert_eq!(node.value, "Łucja Żółć");
    assert_eq!(node.selection.focus, "Łucja Żółć".len());
    let events = h.events();
    assert_eq!(count(&events, Ev::ValueChanged, input), 1);
    for e in events.iter().filter(|e| e.kind == Ev::ValueChanged) {
        assert!(e.old_text.is_empty());
    }

    // (UTF-16 6..10 in the C++: "Żółć".)
    let select = request(
        AccessibilityAction::SetSelection,
        "",
        TextRange::new("Łucja ".len(), "Łucja Żółć".len()),
    );
    assert!(h.request(input, select));
    h.settle();
    let node = h.tree().find(input).unwrap();
    assert_eq!(node.selection.anchor, "Łucja ".len());
    assert_eq!(node.selection.focus, "Łucja Żółć".len());
    let events = h.events();
    assert_eq!(count(&events, Ev::SelectionChanged, input), 1);
    assert_eq!(count(&events, Ev::ValueChanged, 0), 0);

    let replace = request(
        AccessibilityAction::ReplaceText,
        "Lu",
        TextRange::new(0, "Ł".len()),
    );
    assert!(h.request(input, replace));
    assert_eq!(field.read(&h.app).text(), "Luucja Żółć");
    h.settle(); // keys move the caret over the layout on screen
    // Typing goes into the tree as well; a one-line field turns a line break into a space.
    h.tw.simulate_keystrokes(&mut h.app, "end");
    h.tw.simulate_typing(&mut h.app, "!");
    assert!(h.request(
        input,
        request(AccessibilityAction::ReplaceText, "\n", TextRange::new(0, 0))
    ));
    h.settle();
    assert_eq!(h.tree().find(input).unwrap().value, " Luucja Żółć!");
    // The text's characters are where the layout put them.
    let node = h.tree().find(input).unwrap();
    assert!(node.text_layout.is_some());
    assert!(node.bounds.contains(node.text_origin));
    assert!(!h.act(input, AccessibilityAction::Increment));
}

#[test]
fn list_items() {
    let (mut h, view) = H::open((200.0, 120.0), fonts(), true, |_| Rows { selected: 3 });
    {
        let tree = h.tree();
        let list = find(tree, Role::List, "").expect("a list");
        assert_eq!(list.name, "Notatki");
        assert_eq!(list.row_count, 1000);
        assert!(list.scrolls && list.scroll_y);
        assert!(list.has_action(AccessibilityAction::ScrollForward));
        // Only the rows in view are there (and the one the view cuts), each a list item named by
        // its text, the bullet left out.
        assert_eq!(list.children.len(), 6);
        for i in 0..list.children.len() {
            let item = tree.child(list, i).unwrap();
            assert_eq!(item.role, Role::ListItem);
            assert_eq!(item.row_index, i as i64);
            assert_eq!(item.name, format!("Wiersz {}", i + 1));
            assert_eq!(item.children.len(), 0);
            assert_eq!(item.states.selected, i == 3);
            assert!(item.states.selectable);
            assert!(item.has_action(AccessibilityAction::Click));
            assert_eq!(
                item.bounds,
                Rect::from_xywh(0.0, i as f32 * 20.0, 200.0, 20.0)
            );
            assert_eq!(item.scroll_ancestor, Some(list.tree_index));
        }
        assert!(tree.child(list, 5).unwrap().states.offscreen);
        assert!(!tree.child(list, 4).unwrap().states.offscreen);
        // In the dump: the rows' count, each row's index.
        let dump = tree.dump();
        assert!(
            dump.starts_with("window\n  list \"Notatki\" of 1000\n    listItem \"Wiersz 1\" #0\n"),
            "{dump}"
        );
        assert!(
            dump.contains("    listItem \"Wiersz 4\" #3 [selected]\n"),
            "{dump}"
        );
        assert!(
            dump.ends_with("    listItem \"Wiersz 6\" #5 [offscreen]\n"),
            "{dump}"
        );
    }

    // A click through the tree selects the row.
    let row1 = {
        let tree = h.tree();
        tree.child(find(tree, Role::List, "").unwrap(), 1)
            .unwrap()
            .id
    };
    assert!(h.act(row1, AccessibilityAction::Click));
    assert_eq!(view.read(&h.app).selected, 1);
    h.settle();
    assert!(h.tree().find(row1).unwrap().states.selected);

    // A page forward: other rows, each still known by its index.
    let (row4, list_id) = {
        let tree = h.tree();
        let list = find(tree, Role::List, "").unwrap();
        (tree.child(list, 4).unwrap().id, list.id)
    };
    h.events();
    assert!(h.act(list_id, AccessibilityAction::ScrollForward));
    h.settle();
    {
        let tree = h.tree();
        let list = find(tree, Role::List, "").unwrap();
        assert_eq!(list.scroll_offset.y, 87.5);
        assert_eq!(tree.child(list, 0).unwrap().row_index, 4);
        assert_eq!(tree.child(list, 0).unwrap().id, row4);
        assert!(tree.find(row1).is_none());
        let events = h.events();
        assert_eq!(count(&events, Ev::ScrollChanged, list.id), 1);
        assert!(count(&events, Ev::Removed, 0) >= 1);
        assert!(count(&events, Ev::Added, 0) >= 1);
        assert_eq!(count(&events, Ev::ChildrenChanged, list.id), 1);
    }

    // Row 4 is cut at the top: brought into view.
    assert!(h.act(row4, AccessibilityAction::ScrollIntoView));
    h.settle();
    let list = |h: &H| find(h.tree(), Role::List, "").unwrap().clone();
    assert_eq!(list(&h).scroll_offset.y, 80.0);
    assert!(h.act(list(&h).id, AccessibilityAction::ScrollBackward));
    h.settle();
    assert_eq!(list(&h).scroll_offset.y, 0.0);
    // At the start: nothing more to scroll back.
    assert!(!h.act(list(&h).id, AccessibilityAction::ScrollBackward));
}

#[test]
fn scroll_into_view_and_pages() {
    let (mut h, _view) = H::open((200.0, 200.0), fonts(), true, |_| Scroller);
    let b5id = {
        let tree = h.tree();
        let scroller = find(tree, Role::ScrollView, "").expect("a scroll view");
        assert_eq!(scroller.children.len(), 10);
        assert!(scroller.has_action(AccessibilityAction::ScrollForward));
        let b5 = find(tree, Role::Button, "Przycisk 5").expect("button 5");
        assert!(b5.states.offscreen);
        assert_eq!(b5.bounds.top(), 200.0);
        assert!(
            !find(tree, Role::Button, "Przycisk 0")
                .unwrap()
                .states
                .offscreen
        );
        b5.id
    };
    h.events();

    assert!(h.act(b5id, AccessibilityAction::ScrollIntoView));
    h.settle();
    let scroller = |h: &H| find(h.tree(), Role::ScrollView, "").unwrap().clone();
    assert_eq!(scroller(&h).scroll_offset.y, 140.0);
    let b5 = h.tree().find(b5id).unwrap();
    assert!(!b5.states.offscreen);
    assert_eq!(b5.bounds.bottom(), 100.0);
    let events = h.events();
    assert_eq!(count(&events, Ev::ScrollChanged, 0), 1);
    assert_eq!(count(&events, Ev::StateChanged, b5id), 1); // no longer offscreen
    // Already visible: nothing to do.
    assert!(!h.act(b5id, AccessibilityAction::ScrollIntoView));
    // Pages to the end and no further.
    assert!(h.act(scroller(&h).id, AccessibilityAction::ScrollForward));
    h.settle();
    assert_eq!(scroller(&h).scroll_offset.y, 227.5);
    assert!(h.act(scroller(&h).id, AccessibilityAction::ScrollForward));
    h.settle();
    assert_eq!(scroller(&h).scroll_offset.y, 300.0);
    assert!(!h.act(scroller(&h).id, AccessibilityAction::ScrollForward));
}

#[test]
fn events_between_frames() {
    let (mut h, view) = settings((240.0, 320.0), true);
    let events = h.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, Ev::TreeReset);

    // A frame that changes nothing says nothing.
    assert_eq!(h.refresh(), 1);
    assert!(h.events().is_empty());

    let heading = id_of(h.tree(), Role::Heading, "");
    h.change(&view, |s| {
        s.title = "Konto".into();
        s.extra = true;
    });
    let events = h.events();
    assert_eq!(count(&events, Ev::NameChanged, heading), 1);
    assert_eq!(count(&events, Ev::Added, 0), 1);
    let root = h.tree().root().unwrap().id;
    assert_eq!(count(&events, Ev::ChildrenChanged, root), 1);
    for e in events.iter().filter(|e| e.kind == Ev::Added) {
        assert_eq!(e.parent, root);
        assert_eq!(h.tree().find(e.node).unwrap().name, "Więcej opcji");
    }

    h.change(&view, |s| s.extra = false);
    let events = h.events();
    assert_eq!(count(&events, Ev::Removed, 0), 1);
    assert_eq!(count(&events, Ev::Added, 0), 0);

    // The focus leaving the window is an event too.
    let input = id_of(h.tree(), Role::TextInput, "");
    assert!(h.act(input, AccessibilityAction::Click)); // clicking a field focuses it
    h.settle();
    assert_eq!(count(&h.events(), Ev::Focus, input), 1);
    h.with(|w, _| w.blur());
    h.settle();
    let events = h.events();
    assert_eq!(count(&events, Ev::Focus, 0), 1);
    for e in events.iter().filter(|e| e.kind == Ev::Focus) {
        assert_eq!(e.node, 0);
    }
}

#[test]
fn hit_test() {
    let (h, _view) = settings((240.0, 320.0), true);
    let tree = h.tree();
    let save = find(tree, Role::Button, "Zapisz zmiany").unwrap();
    assert_eq!(
        tree.hit_test(save.bounds.center()).map(|n| n.id),
        Some(save.id)
    );
    // The padding: the window itself.
    assert_eq!(
        tree.hit_test(pt(1.0, 1.0)).map(|n| n.id),
        Some(tree.root().unwrap().id)
    );
    assert!(tree.hit_test(pt(-5.0, 10.0)).is_none());
}

#[test]
fn dump_lines() {
    let rows = [
        (Shown::Collapsed, "  button \"Więcej\" [collapsed]\n"),
        (Shown::Expanded, "  button \"Więcej\" [expanded]\n"),
        (Shown::Checked, "  checkBox \"Gotowe\" [checked]\n"),
        (Shown::Selected, "  tab \"Dziennik\" [selected]\n"),
        (Shown::Disabled, "  button \"Usuń\" [disabled]\n"),
        (Shown::Heading, "  heading 2 \"Zadania\"\n"),
        (Shown::Value, "  group \"Kolor\" = \"żółty\"\n"),
        (Shown::Description, "  group \"Kolor\" (Wybierz barwę)\n"),
        (Shown::LineBreak, "  text \"Pierwsza\\nDruga\"\n"),
    ];
    for (kind, line) in rows {
        let (h, _view) = H::open((240.0, 320.0), fonts(), true, |_| OneNode { kind });
        assert_eq!(h.tree().dump(), format!("window\n{line}"), "{kind:?}");
    }
}

fn find_live(tree: &AccessibilityTree) -> Option<&AccessibilityNode> {
    tree.nodes().iter().find(|n| n.live != Live::Off)
}

fn find_pane(tree: &AccessibilityTree) -> Option<&AccessibilityNode> {
    tree.nodes().iter().find(|n| !n.pane_title.is_empty())
}

#[test]
fn live_regions() {
    let rows = [
        (
            Live::Polite,
            "  group live=polite\n    text \"Zapisano 0 razy\"\n",
            1,
        ),
        (
            Live::Assertive,
            "  group live=assertive\n    text \"Zapisano 0 razy\"\n",
            1,
        ),
        // Not live: no node of its own, its text one more text node; nothing said when it
        // changes.
        (Live::Off, "window\n  text \"Zapisano 0 razy\"\n", 0),
    ];
    for (live, dump, announcements) in rows {
        let (mut h, view) = H::open((240.0, 320.0), fonts(), true, |_| Regions {
            live,
            ..Default::default()
        });
        assert!(
            h.tree().dump().contains(dump),
            "{live:?}: {}",
            h.tree().dump()
        );
        let region = find_live(h.tree()).map(|n| n.id);
        assert_eq!(region.is_some(), live != Live::Off);
        let region_id = region.unwrap_or(0);
        // A new tree is read whole: nothing announced.
        assert_eq!(count(&h.events(), Ev::LiveChanged, 0), 0);

        // The text inside changes: said, with the region's politeness.
        h.change(&view, |r| r.status = "Zapisano 1 raz".into());
        let events = h.events();
        assert_eq!(
            count(&events, Ev::LiveChanged, 0),
            announcements,
            "{live:?}"
        );
        assert_eq!(
            count(&events, Ev::LiveChanged, region_id),
            announcements,
            "{live:?}"
        );
        if region.is_some() {
            let r = h.tree().find(region_id).unwrap();
            assert_eq!(r.live, live);
            assert_eq!(spoken_text(h.tree(), r), "Zapisano 1 raz");
        }
        // A frame that changes nothing, or changes something else, says nothing.
        h.refresh();
        assert!(h.events().is_empty());
        h.change(&view, |r| r.pane = "Zadania".into());
        assert_eq!(count(&h.events(), Ev::LiveChanged, 0), 0);
        // Emptied: nothing to say; filled again: said.
        h.change(&view, |r| r.status.clear());
        assert_eq!(count(&h.events(), Ev::LiveChanged, 0), 0);
        h.change(&view, |r| r.status = "Zapisano 2 razy — żółć".into());
        assert_eq!(
            count(&h.events(), Ev::LiveChanged, region_id),
            announcements,
            "{live:?}"
        );
        // A region turned live (or quiet) with the same text says nothing.
        h.change(&view, |r| {
            r.live = if r.live == Live::Off {
                Live::Polite
            } else {
                Live::Off
            }
        });
        assert_eq!(count(&h.events(), Ev::LiveChanged, 0), 0, "{live:?}");
    }
}

#[test]
fn pane_titles() {
    let (mut h, view) = H::open((240.0, 320.0), fonts(), true, |_| Regions::default());
    let dump = h.tree().dump();
    assert!(
        dump.contains("  group paneTitle=\"Dziennik\"\n    text \"Treść sekcji\"\n"),
        "{dump}"
    );
    let pane = find_pane(h.tree()).expect("a pane");
    assert_eq!(pane.role, Role::Group);
    assert!(pane.name.is_empty()); // (a title, not a name: what is inside still says its own)
    let pane_id = pane.id;
    assert_eq!(count(&h.events(), Ev::PaneChanged, 0), 0);

    // Another title: told.
    h.change(&view, |r| r.pane = "Zadania na środę".into());
    let events = h.events();
    assert_eq!(count(&events, Ev::PaneChanged, 0), 1);
    assert_eq!(count(&events, Ev::PaneChanged, pane_id), 1);
    assert_eq!(count(&events, Ev::NameChanged, 0), 0);
    assert_eq!(
        h.tree().find(pane_id).unwrap().pane_title,
        "Zadania na środę"
    );
    // The same title: nothing.
    h.refresh();
    assert!(h.events().is_empty());
    // Gone: its removal is told, not a pane; back: told as it appears.
    h.change(&view, |r| r.pane_shown = false);
    let events = h.events();
    assert_eq!(count(&events, Ev::Removed, 0), 1);
    assert_eq!(count(&events, Ev::PaneChanged, 0), 0);
    assert!(find_pane(h.tree()).is_none());
    h.change(&view, |r| r.pane_shown = true);
    let events = h.events();
    assert_eq!(count(&events, Ev::Added, 0), 1);
    assert_eq!(count(&events, Ev::PaneChanged, 0), 1); // (not the text in it)
    assert_eq!(count(&events, Ev::PaneChanged, pane_id), 1);
    // A title emptied is no pane any more: nothing to tell.
    h.change(&view, |r| r.pane.clear());
    assert_eq!(count(&h.events(), Ev::PaneChanged, 0), 0);
}

#[test]
fn value_texts() {
    let (mut h, view) = H::open((240.0, 320.0), fonts(), true, |_| Regions::default());
    let dump = h.tree().dump();
    assert!(
        dump.contains("  slider \"Głośność\" = 40 valueText=\"40 %\"\n"),
        "{dump}"
    );
    let level = find(h.tree(), Role::Slider, "").expect("a slider");
    assert!(level.range.is_some());
    assert_eq!(level.value_text, "40 %");
    assert!(level.value.is_empty()); // (the value's text, not a value of text)
    assert_eq!(spoken_text(h.tree(), level), "Głośność 40 %");
    let id = level.id;
    h.events();

    // The words alone change: the value did, for a screen reader.
    h.change(&view, |r| r.level_text = "czterdzieści procent".into());
    let events = h.events();
    assert_eq!(count(&events, Ev::ValueChanged, id), 1);
    assert_eq!(events.len(), 1);
    // The number and its words: one change.
    h.change(&view, |r| {
        r.level = 50.0;
        r.level_text = "50 %".into();
    });
    assert_eq!(count(&h.events(), Ev::ValueChanged, id), 1);
    assert_eq!(h.tree().find(id).unwrap().range.unwrap().value, 50.0);
    // No words: none in the dump.
    h.change(&view, |r| r.level_text.clear());
    assert!(h.tree().dump().contains("  slider \"Głośność\" = 50\n"));
    assert_eq!(
        spoken_text(h.tree(), h.tree().find(id).unwrap()),
        "Głośność"
    );
}

/// (The row, the frame, the label, the placeholder, framed, the name, the description, where its
/// text starts.)
type FieldRow = (
    &'static str,
    FieldFrame,
    &'static str,
    &'static str,
    bool,
    &'static str,
    &'static str,
    f32,
);

#[test]
fn text_input_field() {
    // (frame, label, placeholder, framed: its node's bounds the frame's 200 × 40 box, name,
    // description, where its text starts: the padding, a border, a button)
    // The placeholder describes a named field and names an unnamed one (HTML-AAM's rule).
    let rows: [FieldRow; 9] = [
        (
            "a border, a label",
            FieldFrame::Border,
            "Imię",
            "Twoje imię",
            true,
            "Imię",
            "Twoje imię",
            21.0,
        ),
        (
            "a background, no label",
            FieldFrame::Background,
            "",
            "Szukaj w notatkach…",
            true,
            "Szukaj w notatkach…",
            "",
            20.0,
        ),
        (
            "a label, no placeholder",
            FieldFrame::Border,
            "Notatka",
            "",
            true,
            "Notatka",
            "",
            21.0,
        ),
        (
            "neither",
            FieldFrame::Background,
            "",
            "",
            true,
            "",
            "",
            20.0,
        ),
        // Nothing drawn around it: its own box (the text's line).
        (
            "no frame drawn",
            FieldFrame::None,
            "Imię",
            "Twoje imię",
            false,
            "Imię",
            "Twoje imię",
            20.0,
        ),
        (
            "a border's colour, no width",
            FieldFrame::BorderColourOnly,
            "Imię",
            "",
            false,
            "Imię",
            "",
            20.0,
        ),
        (
            "a border's width, no colour",
            FieldFrame::BorderWidthOnly,
            "Imię",
            "",
            false,
            "Imię",
            "",
            21.0,
        ),
        // A box drawn beside it (and closed before it) is not its frame.
        (
            "a drawn box beside it",
            FieldFrame::BesideABox,
            "Kolor",
            "",
            false,
            "Kolor",
            "",
            40.0,
        ),
        // Another node first in the frame: the frame is not the field's alone.
        (
            "a button before it",
            FieldFrame::AfterAButton,
            "Źródło",
            "Ścieżka",
            false,
            "Źródło",
            "Ścieżka",
            40.0,
        ),
    ];
    for (row, frame, label, placeholder, framed, name, description, text_left) in rows {
        let options = TextInputOptions {
            placeholder: placeholder.into(),
            label: label.into(),
            ..Default::default()
        };
        let (h, _view) = H::open((240.0, 320.0), fonts(), true, move |cx| {
            Field::new(cx, frame, options)
        });
        let tree = h.tree();
        let input = find(tree, Role::TextInput, "")
            .unwrap_or_else(|| panic!("{row}: no text input in\n{}", tree.dump()));
        assert_eq!(input.name, name, "{row}");
        assert_eq!(input.description, description, "{row}");
        let frame_box = Rect::from_xywh(8.0, 8.0, 200.0, 40.0);
        if framed {
            assert_eq!(input.bounds, frame_box, "{row}");
        } else {
            assert_ne!(input.bounds, frame_box, "{row}");
            assert_eq!(input.bounds.left(), text_left, "{row}");
            assert!(input.bounds.height() < 40.0 - 18.0 + 0.5, "{row}");
        }
        // Its text stays where it is drawn; the caret's place too.
        assert_eq!(input.text_origin.x, text_left, "{row}");
        assert!(input.bounds.contains(input.text_origin), "{row}");
        assert_eq!(
            tree.hit_test(input.text_origin + pt(2.0, 2.0))
                .map(|n| n.id),
            Some(input.id),
            "{row}"
        );
        // The frame's padding is the field's for a screen reader's touch (where it is the field's
        // box).
        assert_eq!(
            tree.hit_test(pt(frame_box.right() - 2.0, frame_box.top() + 2.0))
                .map(|n| n.id)
                == Some(input.id),
            framed,
            "{row}"
        );
    }
}

#[test]
fn role_and_description_changes() {
    let (mut h, view) = H::open((240.0, 320.0), fonts(), true, |_| Changing {
        role: Role::Group,
        description: "Pole wyboru".into(),
    });
    let id = id_of(h.tree(), Role::Group, "Pole");
    h.events();
    h.change(&view, |c| c.role = Role::Heading);
    let events = h.events();
    assert_eq!(count(&events, Ev::RoleChanged, id), 1);
    assert_eq!(events.len(), 1, "{events:?}");
    h.change(&view, |c| c.description = "Wybierz, co pokazać".into());
    let events = h.events();
    assert_eq!(count(&events, Ev::DescriptionChanged, id), 1);
    assert_eq!(events.len(), 1, "{events:?}");
}

/// The focused node's place is followed (a screen reader's focus frame), whose else is not; a tree
/// turned on with something focused starts with its focus.
#[test]
fn focused_node_followed() {
    let options = TextInputOptions {
        placeholder: "Szukaj".into(),
        label: "Szukaj".into(),
        ..Default::default()
    };
    let (mut h, view) = H::open((240.0, 320.0), fonts(), false, move |cx| {
        Field::new(cx, FieldFrame::Border, options)
    });
    let handle = view.read(&h.app).input.read(&h.app).focus_handle();
    h.with(|w, _| handle.focus(w));
    h.settle();
    h.with(|w, _| w.set_accessibility_enabled(true));
    h.settle();
    let input = id_of(h.tree(), Role::TextInput, "");
    let events = h.events();
    assert_eq!(events.len(), 2, "{events:?}");
    assert_eq!(events[0].kind, Ev::TreeReset);
    assert_eq!(events[1].kind, Ev::Focus);
    assert_eq!(events[1].node, input);
    // Moved: told; not moved: nothing.
    h.change(&view, |f| f.shift = 12.0);
    let events = h.events();
    assert_eq!(count(&events, Ev::BoundsChanged, input), 1);
    assert_eq!(
        h.tree().find(input).unwrap().bounds,
        Rect::from_xywh(8.0, 20.0, 200.0, 40.0)
    );
    h.refresh();
    assert_eq!(count(&h.events(), Ev::BoundsChanged, 0), 0);
    // Not focused: its moves are not told.
    h.with(|w, _| w.blur());
    h.settle();
    h.events();
    h.change(&view, |f| f.shift = 0.0);
    assert_eq!(count(&h.events(), Ev::BoundsChanged, 0), 0);
}

/// A scroll view pages (forward, backward) when there is more to see along its axis, by a pixel
/// even.
#[test]
fn scroll_pages() {
    let rows = [
        ("down, fits", false, 0.0, false),
        ("down, a pixel more", false, 1.0, true),
        ("down, much more", false, 300.0, true),
        ("across, fits", true, 0.0, false),
        ("across, a pixel more", true, 1.0, true),
    ];
    for (row, horizontal, extra, pages) in rows {
        let (h, _view) = H::open((240.0, 320.0), fonts(), true, |_| Overflowing {
            horizontal,
            extra,
        });
        let s = find(h.tree(), Role::ScrollView, "")
            .unwrap_or_else(|| panic!("{row}: no scroll view in\n{}", h.tree().dump()));
        assert_eq!(s.scroll_x, horizontal, "{row}");
        assert_eq!(s.scroll_y, !horizontal, "{row}");
        assert_eq!(
            s.has_action(AccessibilityAction::ScrollForward),
            pages,
            "{row}"
        );
        assert_eq!(
            s.has_action(AccessibilityAction::ScrollBackward),
            pages,
            "{row}"
        );
    }
}

// --- text attributes (one place for UIA's TextPattern, later AT-SPI's and Android's)

fn styled() -> (H, Entity<StyledText>) {
    H::open((240.0, 320.0), fonts_with_bold(), true, StyledText::new)
}

#[test]
fn text_attributes_of_styled_text() {
    let (h, _view) = styled();
    let fonts = h.app.text_system().borrow();
    let fonts = fonts.fonts();
    let text = find(h.tree(), Role::Text, STYLED).expect("the paragraph");
    let inter = "Brulion Inter"; // (the faces' own family name)

    let red = text_attributes_at(text, fonts, "Za".len());
    assert_eq!(red.range, styled_range("Zażółć"));
    assert_eq!(red.family, inter);
    assert_eq!(red.font_size, 15.0);
    assert_eq!(red.weight, FontWeight::NORMAL);
    assert_eq!(red.style, FontStyle::Normal);
    assert_eq!(red.color, RED);
    assert!(!red.underline && !red.strikethrough);

    // The bold word: its weight is its face's (Inter Bold), its colour the paragraph's.
    let bold = text_attributes_at(text, fonts, "Zażółć gę".len());
    assert_eq!(bold.range, styled_range("gęślą"));
    assert_eq!(bold.weight, FontWeight::BOLD);
    assert_eq!(bold.family, inter);
    assert_eq!(bold.color, INK);

    let marked = text_attributes_at(text, fonts, "Zażółć gęślą j".len());
    assert_eq!(marked.range, styled_range("jaźń"));
    assert_eq!(marked.style, FontStyle::Italic);
    assert!(marked.underline && marked.strikethrough);
    assert_eq!(marked.weight, FontWeight::NORMAL);
}

#[test]
fn text_attributes_at_run_boundaries() {
    let (h, _view) = styled();
    let fonts = h.app.text_system().borrow();
    let text = find(h.tree(), Role::Text, STYLED).expect("the paragraph");
    // (UTF-16 offsets 0, 5, 6, 7, 12, 17, 40 in the C++: the same places in bytes.)
    let first = styled_range("Zażółć");
    let bold = styled_range("gęślą");
    let last = styled_range("jaźń");
    let rows = [
        ("the first character", 0, first),
        ("the last of a run", "Zażół".len(), first),
        // The paragraph's own look.
        (
            "a space between runs",
            first.end,
            TextRange::new(first.end, bold.start),
        ),
        ("a run's first character", bold.start, bold),
        (
            "after the bold word",
            bold.end,
            TextRange::new(bold.end, last.start),
        ),
        // (An empty range there: the last run's.)
        ("the text's end", STYLED.len(), last),
        ("past the end", 40, last),
    ];
    for (row, offset, range) in rows {
        let got = text_attributes_at(text, fonts.fonts(), offset).range;
        assert_eq!(got, range, "{row}");
    }
}

#[test]
fn text_attributes_of_a_text_input() {
    let (h, _view) = styled();
    let fonts = h.app.text_system().borrow();
    let input = find(h.tree(), Role::TextInput, "").expect("the input");
    let a = text_attributes_at(input, fonts.fonts(), "Łuc".len());
    assert_eq!(a.range, TextRange::new(0, "Łucja Żółć".len())); // one look
    assert_eq!(a.font_size, 18.0);
    assert_eq!(a.color, BLUE);
    assert_eq!(a.weight, FontWeight::NORMAL);

    // A node without laid-out text has no attributes: an empty range.
    let root = h.tree().root().unwrap();
    assert!(text_attributes_at(root, fonts.fonts(), 0).range.is_empty());
}

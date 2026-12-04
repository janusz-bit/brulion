//! tst_atrament_links's cases in Rust (`tests/atrament/ui/tst_atrament_links.cpp`; text offsets
//! in UTF-8 bytes): a range of a paragraph clicked with the mouse or tapped runs its listener and
//! not the click of the element around it, the pointing hand over it, the underline while
//! hovered, a link across a line break, link nodes for screen readers (named by their text,
//! activated through the tree), a link's own menu before its row's, a link told when the pointer
//! comes onto it and leaves it.

mod common;

use std::rc::Rc;

use atrament_base::{BLACK, Point, Rect, Size, TextRange, WHITE, pt};
use atrament_text::FontCollection;
use atrament_ui::testplatform::{TestPlatform, TestWindow, ms};
use atrament_ui::*;

/// Inter's regular face, its own fallback, as the C++ test loads it.
fn fonts() -> FontCollection {
    let mut f = FontCollection::new();
    assert_eq!(
        f.add_font_file(common::font_dir().join("ui/BrulionInter-Regular.ttf"))
            .len(),
        1
    );
    f.set_fallback_families(&["Brulion Inter"]);
    f
}

/// A link's hover listener (`TextLink::on_hover`).
type HoverListener = Rc<dyn Fn(bool, Point, &mut Window, &mut App)>;

/// Links on "Główna" and "Inną stronę".
const TEXT: &str = "Idź do strony Główna albo zobacz Inną stronę";

fn range_of(word: &str) -> TextRange {
    let start = TEXT.find(word).expect("in the text");
    TextRange::new(start, start + word.len())
}
fn main_link() -> TextRange {
    range_of("Główna") // (UTF-16 14..20)
}
fn other_link() -> TextRange {
    range_of("Inną stronę") // (UTF-16 33..44)
}

struct H {
    _platform: Rc<TestPlatform>,
    app: App,
    tw: TestWindow,
}

impl H {
    fn open<T: Render>(size: Size, make: impl FnOnce(&mut Context<T>) -> T) -> (H, Entity<T>) {
        let platform = TestPlatform::new();
        let mut app = App::new(platform.clone(), fonts());
        let view = app.new_entity(make);
        let tw = platform.open_window(&mut app, size, 1.0, view.view());
        let mut h = H {
            _platform: platform,
            app,
            tw,
        };
        h.app
            .update_window(h.tw.id, |w, _| w.set_accessibility_enabled(true));
        h.tw.settle(&mut h.app);
        (h, view)
    }
    fn window(&self) -> &Window {
        self.app.window(self.tw.id).expect("the window")
    }
    fn link(&self, name: &str) -> Option<AccessibilityNode> {
        self.window()
            .accessibility_tree()
            .nodes()
            .iter()
            .find(|n| n.role == Role::Link && n.name == name)
            .cloned()
    }
    fn act(&mut self, node: AccessNodeId, action: AccessibilityAction) -> bool {
        let done = self
            .app
            .update_window(self.tw.id, |w, cx| {
                w.perform_accessibility_action(node, &AccessibilityActionRequest::new(action), cx)
            })
            .expect("the window");
        self.tw.settle(&mut self.app);
        done
    }
}

fn size(width: f32, height: f32) -> Size {
    Size { width, height }
}

fn centre(r: Rect) -> Point {
    pt(r.left() + r.width() / 2.0, r.top() + r.height() / 2.0)
}

#[derive(Default)]
struct Para {
    main: u32,
    other: u32,
    row: u32,
    width: Option<f32>,
}

impl Render for Para {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bump = |field: fn(&mut Para) -> &mut u32| {
            let this = cx.weak_entity();
            move |_: &ClickEvent, _: &mut Window, app: &mut App| {
                this.update(app, |p, c| {
                    *field(p) += 1;
                    c.notify();
                });
            }
        };
        div().size_full().bg(WHITE).p(10.0).child(
            div()
                .id("row")
                .w(self.width.unwrap_or(400.0))
                .text_size(16.0)
                .text_color(BLACK)
                .font_family("Brulion Inter")
                .on_click(bump(|p| &mut p.row))
                .child(
                    text(TEXT)
                        .id("para")
                        .link(main_link(), bump(|p| &mut p.main))
                        .link(other_link(), bump(|p| &mut p.other)),
                ),
        )
    }
}

/// A link with a menu of its own (a chip's, a tag's) in a row with one too: a right-click or a
/// finger held on the link opens the link's, beside it the row's.
#[derive(Default)]
struct Menus {
    link_menu: u32,
    row_menu: u32,
    row_held: u32,
    at: Point,
}

impl Render for Menus {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let bump = move |app: &mut App, field: fn(&mut Menus) -> &mut u32, at: Option<Point>| {
            this.update(app, |m, c| {
                *field(m) += 1;
                if let Some(at) = at {
                    m.at = at;
                }
                c.notify();
            });
        };
        let (b1, b2, b3) = (bump.clone(), bump.clone(), bump);
        div().size_full().bg(WHITE).p(10.0).child(
            div()
                .id("row")
                .w(400.0)
                .text_size(16.0)
                .text_color(BLACK)
                .font_family("Brulion Inter")
                .on_mouse_down(MouseButton::Right, move |_, _, app| {
                    b1(app, |m| &mut m.row_menu, None)
                })
                .on_long_press(move |_, _, app| b2(app, |m| &mut m.row_held, None))
                .child(text(TEXT).link_with(TextLink {
                    range: main_link(),
                    on_click: Rc::new(|_, _, _| {}),
                    on_menu: Some(Rc::new(move |p, _, app| {
                        b3(app, |m| &mut m.link_menu, Some(p))
                    })),
                    on_hover: None,
                })),
        )
    }
}

/// Two links that log the pointer coming onto them ("Główna on 12,30") and leaving them.
#[derive(Default)]
struct Hovers {
    log: Vec<String>,
}

impl Render for Hovers {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hover = |name: &'static str| -> HoverListener {
            let this = cx.weak_entity();
            Rc::new(move |on, p, _, app| {
                this.update(app, |h, _| {
                    h.log.push(if on {
                        format!("{name} on {},{}", p.x, p.y)
                    } else {
                        format!("{name} off")
                    })
                });
            })
        };
        let link = |range, name| TextLink {
            range,
            on_click: Rc::new(|_, _, _| {}),
            on_menu: None,
            on_hover: Some(hover(name)),
        };
        div().size_full().bg(WHITE).p(10.0).child(
            div()
                .w(400.0)
                .text_size(16.0)
                .text_color(BLACK)
                .font_family("Brulion Inter")
                .child(
                    text(TEXT)
                        .link_with(link(main_link(), "Główna"))
                        .link_with(link(other_link(), "Inną")),
                ),
        )
    }
}

#[test]
fn click_hover_and_accessibility() {
    let (mut h, para) = H::open(size(500.0, 120.0), |_| Para::default());
    let main = h.link("Główna").expect("Główna's node");
    let other = h.link("Inną stronę").expect("Inną stronę's node");
    assert!(main.has_action(AccessibilityAction::Click));
    assert!(main.bounds.left() < other.bounds.left());
    let on_main = centre(main.bounds);
    let on_other = centre(other.bounds);

    // The pointing hand over a link, the arrow beside it.
    h.tw.simulate_mouse_move(&mut h.app, on_main, None);
    assert_eq!(h.tw.cursor(), CursorStyle::PointingHand);
    h.tw.simulate_mouse_move(&mut h.app, pt(15.0, on_main.y), None);
    assert_ne!(h.tw.cursor(), CursorStyle::PointingHand);

    // A click on a link: its listener, not the row's.
    h.tw.simulate_click(&mut h.app, on_main);
    assert_eq!(para.read(&h.app).main, 1);
    assert_eq!(para.read(&h.app).row, 0);
    h.tw.simulate_click(&mut h.app, on_other);
    assert_eq!(para.read(&h.app).other, 1);
    // Beside the links: the row's click.
    h.tw.simulate_click(&mut h.app, pt(15.0, on_main.y));
    assert_eq!(para.read(&h.app).row, 1);
    assert_eq!(para.read(&h.app).main, 1);
    // Pressed on one link, released on the other: nothing.
    let none = Modifiers::NONE;
    h.tw.simulate_mouse_down(&mut h.app, on_main, MouseButton::Left, none, 1);
    h.tw.simulate_mouse_up(&mut h.app, on_other, MouseButton::Left, none, 1);
    assert_eq!(para.read(&h.app).main, 1);
    assert_eq!(para.read(&h.app).other, 1);
    // A finger's tap.
    h.tw.simulate_tap(&mut h.app, on_other);
    h.tw.settle(&mut h.app);
    assert_eq!(para.read(&h.app).other, 2);
    // A screen reader activates it.
    let id = h.link("Główna").unwrap().id;
    assert!(h.act(id, AccessibilityAction::Click));
    assert_eq!(para.read(&h.app).main, 2);

    // Hovered: underlined (ink under the word that is not there otherwise).
    let ink_below = |tw: &TestWindow, r: Rect| {
        let mut dark = 0;
        for y in (r.bottom() as i32 - 6)..(r.bottom() as i32) {
            for x in (r.left() as i32 + 2)..(r.right() as i32 - 2) {
                dark += (tw.pixel(x, y).r < 140) as i32;
            }
        }
        dark
    };
    h.tw.simulate_mouse_move(&mut h.app, pt(15.0, 100.0), None);
    h.tw.settle(&mut h.app);
    let bounds = h.link("Główna").unwrap().bounds;
    let plain = ink_below(&h.tw, bounds);
    h.tw.simulate_mouse_move(&mut h.app, on_main, None);
    h.tw.settle(&mut h.app);
    let hovered = ink_below(&h.tw, bounds);
    assert!(
        hovered > plain + (bounds.width() / 2.0) as i32,
        "{plain} → {hovered}"
    );
}

#[test]
fn link_across_a_line_break() {
    // So narrow that "Inną stronę" breaks over two lines: both parts click.
    let (mut h, para) = H::open(size(200.0, 200.0), |_| Para {
        width: Some(70.0),
        ..Default::default()
    });
    let other = h.link("Inną stronę").expect("Inną stronę's node");
    assert!(other.bounds.height() > 30.0, "on two lines");
    // The bottom line's start.
    h.tw.simulate_click(
        &mut h.app,
        pt(other.bounds.left() + 4.0, other.bounds.bottom() - 4.0),
    );
    assert_eq!(para.read(&h.app).other, 1);
}

#[test]
fn link_menu_before_the_rows() {
    let (mut h, menus) = H::open(size(500.0, 120.0), |_| Menus::default());
    let main = h.link("Główna").expect("Główna's node");
    let on_main = centre(main.bounds);
    let beside = pt(15.0, on_main.y);
    let right = |h: &mut H, p| {
        h.tw.simulate_click_with(&mut h.app, p, MouseButton::Right, Modifiers::NONE, 1)
    };
    right(&mut h, on_main);
    assert_eq!(menus.read(&h.app).link_menu, 1);
    assert_eq!(menus.read(&h.app).row_menu, 0);
    assert_eq!(menus.read(&h.app).at.x, on_main.x);
    right(&mut h, beside);
    assert_eq!(menus.read(&h.app).row_menu, 1);
    assert_eq!(menus.read(&h.app).link_menu, 1);
    // A finger held: the link's menu, not the row's long press.
    let hold = |h: &mut H, p| {
        h.tw.simulate_touch_down(&mut h.app, p, PointerKind::Touch);
        h.tw.advance(&mut h.app, ms(600));
        h.tw.simulate_touch_up(&mut h.app, p, PointerKind::Touch);
    };
    hold(&mut h, on_main);
    assert_eq!(menus.read(&h.app).link_menu, 2);
    assert_eq!(menus.read(&h.app).row_held, 0);
    hold(&mut h, beside);
    assert_eq!(menus.read(&h.app).row_held, 1);
    assert_eq!(menus.read(&h.app).link_menu, 2);
}

/// The pointer onto a link: its hover listener with the pointer's place; moving along it, nothing
/// more; onto the text beside it, onto the other link (the link it came onto told first, then the
/// one it left), out of the window: its leave. A finger hovers nothing.
#[test]
fn hover_comes_and_goes() {
    let (mut h, hovers) = H::open(size(500.0, 120.0), |_| Hovers::default());
    let main = h.link("Główna").unwrap().bounds;
    let other = h.link("Inną stronę").unwrap().bounds;
    let on_main = pt(main.left().floor() + 3.0, centre(main).y.floor());
    let on_other = pt(other.left().floor() + 3.0, on_main.y);
    let log = |h: &H| hovers.read(&h.app).log.clone();
    let at = |p: Point| format!("{},{}", p.x, p.y);

    h.tw.simulate_mouse_move(&mut h.app, pt(15.0, on_main.y), None);
    assert!(log(&h).is_empty());
    h.tw.simulate_mouse_move(&mut h.app, on_main, None);
    assert_eq!(log(&h), vec![format!("Główna on {}", at(on_main))]);
    h.tw.simulate_mouse_move(&mut h.app, pt(on_main.x + 2.0, on_main.y), None);
    assert_eq!(log(&h).len(), 1);
    h.tw.simulate_mouse_move(&mut h.app, pt(15.0, on_main.y), None);
    assert_eq!(log(&h).last().unwrap(), "Główna off");
    h.tw.simulate_mouse_move(&mut h.app, on_other, None);
    assert_eq!(
        log(&h).last().unwrap(),
        &format!("Inną on {}", at(on_other))
    );
    h.tw.simulate_mouse_move(&mut h.app, on_main, None);
    let l = log(&h);
    assert_eq!(
        l[l.len() - 2..],
        [format!("Główna on {}", at(on_main)), "Inną off".to_string()]
    );
    h.tw.simulate_mouse_exit(&mut h.app);
    assert_eq!(log(&h).last().unwrap(), "Główna off");
    let before = log(&h).len();
    h.tw.simulate_tap(&mut h.app, on_other);
    h.tw.settle(&mut h.app);
    assert_eq!(log(&h).len(), before);
}

struct Hidden;

impl Render for Hidden {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().p(10.0).child(
            div()
                .aria_hidden(true)
                .w(400.0)
                .text_size(16.0)
                .font_family("Brulion Inter")
                .child(text(TEXT).link(main_link(), |_, _, _| {})),
        )
    }
}

/// A key pressed while the pointer rests on a link tells its hover nothing more; a screen
/// reader's action other than a click on a link does nothing; a link in a part hidden from screen
/// readers is no node.
#[test]
fn keys_and_other_actions_leave_links_alone() {
    let (mut h, hovers) = H::open(size(500.0, 120.0), |_| Hovers::default());
    let main = h.link("Główna").expect("Główna's node");
    h.tw.simulate_mouse_move(&mut h.app, centre(main.bounds), None);
    assert_eq!(hovers.read(&h.app).log.len(), 1);
    h.tw.simulate_keystrokes(&mut h.app, "a");
    h.tw.settle(&mut h.app);
    assert_eq!(hovers.read(&h.app).log.len(), 1);
    let id = h.link("Główna").unwrap().id;
    assert!(!h.act(id, AccessibilityAction::Focus));

    let (hidden, _part) = H::open(size(500.0, 120.0), |_| Hidden);
    assert!(hidden.link("Główna").is_none());
}

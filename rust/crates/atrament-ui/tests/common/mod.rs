//! What the tests share: the bundled fonts, an app on the test platform, pixel checks.
#![allow(dead_code)]

use std::path::Path;
use std::rc::Rc;

use atrament_base::{Color, Pixel, Size};
use atrament_text::FontCollection;
use atrament_ui::testplatform::{TestPlatform, TestWindow};
use atrament_ui::*;

pub const RED: Color = atrament_base::rgb(0xff0000);
pub const GREEN: Color = atrament_base::rgb(0x00ff00);
pub const BLUE: Color = atrament_base::rgb(0x0000ff);
pub const WHITE: Color = atrament_base::WHITE;
pub const BLACK: Color = atrament_base::BLACK;

pub fn font_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts")
}

/// Inter (regular, bold) with Brulion Emoji as the fallback, as tst_atrament_ui loads them.
pub fn fonts() -> FontCollection {
    let dir = font_dir();
    let mut f = FontCollection::new();
    for file in [
        "ui/BrulionInter-Regular.ttf",
        "ui/BrulionInter-Bold.ttf",
        "BrulionEmoji.ttf",
    ] {
        assert_eq!(f.add_font_file(dir.join(file)).len(), 1, "{file}");
    }
    f.set_fallback_families(&["Brulion Emoji"]);
    f
}

pub struct Harness {
    pub platform: Rc<TestPlatform>,
    pub app: App,
}

impl Harness {
    pub fn new() -> Harness {
        let platform = TestPlatform::new();
        let app = App::new(platform.clone(), fonts());
        Harness { platform, app }
    }
    pub fn open<T: Render>(&mut self, view: &Entity<T>, width: f32, height: f32) -> TestWindow {
        self.open_scaled(view, width, height, 1.0)
    }
    pub fn open_scaled<T: Render>(
        &mut self,
        view: &Entity<T>,
        width: f32,
        height: f32,
        scale: f32,
    ) -> TestWindow {
        self.platform
            .open_window(&mut self.app, Size { width, height }, scale, view.view())
    }
    pub fn window(&self, tw: &TestWindow) -> &Window {
        self.app.window(tw.id).expect("the window")
    }
    pub fn with_window<R>(
        &mut self,
        tw: &TestWindow,
        f: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> R {
        let r = self.app.update_window(tw.id, f).expect("the window");
        tw.settle(&mut self.app);
        r
    }
}

pub fn near(p: Pixel, c: Color) -> bool {
    near_by(p, c, 3)
}

pub fn near_by(p: Pixel, c: Color, tolerance: i32) -> bool {
    let ch = |v: f32| (v * 255.0 + 0.5) as i32;
    (p.r as i32 - ch(c.r)).abs() <= tolerance
        && (p.g as i32 - ch(c.g)).abs() <= tolerance
        && (p.b as i32 - ch(c.b)).abs() <= tolerance
        && (p.a as i32 - ch(c.a)).abs() <= tolerance
}

#[macro_export]
macro_rules! assert_near {
    ($tw:expr, $x:expr, $y:expr, $c:expr) => {{
        let p = $tw.pixel($x, $y);
        assert!(
            common::near(p, $c),
            "pixel ({}, {}) is {:?}, not {:?}",
            $x,
            $y,
            p,
            $c
        );
    }};
}

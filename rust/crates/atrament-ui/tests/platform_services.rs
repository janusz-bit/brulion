//! `tests/atrament/ui/tst_atrament_platform_services.cpp`, ported: the platform's services the
//! core asks for instead of Qt's — a picture decoded by the platform's own decoders, the system's
//! file picker, the app for a URL, a player — none by default (a platform without them changes
//! nothing), the test platform's as tests set them up. Answers come later through the app's
//! tasks (`Answer`), a player's callbacks through wakers (`Waker`).

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use atrament_base::Size;
use atrament_ui::platform::{Platform, TaskId};
use atrament_ui::testplatform::{TestMediaPlayer, TestPlatform};
use atrament_ui::*;
use common::*;

fn s(n: u64) -> Duration {
    Duration::from_secs(n)
}

/// A platform that overrides only what it must: the services' defaults.
struct BarePlatform;

impl Platform for BarePlatform {
    fn post(&self, _: TaskId) {}
    fn post_delayed(&self, _: Duration, _: TaskId) {}
    fn cancel(&self, _: TaskId) {}
    fn now(&self) -> Duration {
        Duration::ZERO
    }
    fn write_clipboard(&self, _: &str) {}
    fn read_clipboard(&self) -> Option<String> {
        None
    }
}

#[test]
fn none_by_default() {
    let mut app = App::new(Rc::new(BarePlatform), fonts());
    let png = [0x89, b'P', b'N', b'G'];
    assert!(app.decode_image(&png, 0).is_none());
    assert!(!app.platform().decodes_image_format("png"));
    let called = Rc::new(Cell::new(false));
    let c = called.clone();
    assert!(!app.pick_files(&FilePickRequest::default(), move |_, _| c.set(true)));
    assert!(app.open_media("film.mp4").is_none());
    let c = called.clone();
    assert!(!app.probe_media("film.mp4", move |_, _| c.set(true)));
    assert!(!app.open_url("https://example.org"));
    assert!(!called.get());
    // (The answers' tasks went with the refusals.)
    assert_eq!(app.pending_tasks(), 0);
}

/// URLs handed over as given, in order; a platform with no way answers false (the caller says so).
#[test]
fn the_test_platforms_urls() {
    let p = TestPlatform::new();
    assert!(p.open_url("https://pl.wikipedia.org/wiki/Za%C5%BC%C3%B3%C5%82%C4%87"));
    assert!(p.open_url("mailto:jan@example.org"));
    p.set_opens_urls(false);
    assert!(!p.open_url("file:///home/u/Notatki"));
    assert_eq!(
        p.opened_urls(),
        [
            "https://pl.wikipedia.org/wiki/Za%C5%BC%C3%B3%C5%82%C4%87",
            "mailto:jan@example.org",
            "file:///home/u/Notatki"
        ]
    );
}

#[test]
fn the_test_platforms_decoder() {
    let p = TestPlatform::new();
    let bytes = [1u8, 2, 3];
    assert!(p.decode_image(&bytes, 64).is_none()); // none set
    p.set_decoder(|b, max_side| {
        Some(DecodedImage {
            width: b.len() as i32,
            height: max_side,
            pixels: vec![255; b.len() * max_side as usize * 4],
        })
    });
    let d = p.decode_image(&bytes, 2).expect("decoded");
    assert_eq!((d.width, d.height, d.pixels.len()), (3, 2, 24));
    assert!(!p.decodes_image_format("png"));
    p.set_decoded_formats(&["png", "jpeg"]);
    assert!(p.decodes_image_format("jpeg"));
    assert!(!p.decodes_image_format("heic"));
}

/// A decoder that cannot read the bytes (an unknown format, a broken file) answers nothing, from
/// many threads at once, and the next picture still decodes.
#[test]
fn a_decoder_that_cannot_read_answers_nothing() {
    let p = TestPlatform::new();
    p.set_decoder(|b, _| {
        if b.len() < 4 || b[0] != 0x89 {
            return None; // not a PNG
        }
        Some(DecodedImage {
            width: 1,
            height: 1,
            pixels: vec![255, 0, 0, 255],
        })
    });
    let decoder = p.image_decoder().expect("a decoder");
    let nothing = Arc::new(AtomicU32::new(0));
    let workers: Vec<_> = (0..8)
        .map(|_| {
            let (decoder, nothing) = (decoder.clone(), nothing.clone());
            std::thread::spawn(move || {
                for _ in 0..100 {
                    if decoder.decode(&[0, 1], 64).is_none() {
                        nothing.fetch_add(1, Ordering::Relaxed);
                    }
                }
            })
        })
        .collect();
    for w in workers {
        w.join().unwrap();
    }
    assert_eq!(nothing.load(Ordering::Relaxed), 800);
    let d = p
        .decode_image(&[0x89, b'P', b'N', b'G'], 64)
        .expect("decoded");
    assert_eq!(d.pixels.len(), 4);
}

/// decode_image_async's default (every platform with a synchronous decoder): the same decoder,
/// its answer later on the main thread (a posted task), never inside the call; nothing decoded
/// answers too; two pictures answer in the order asked.
#[test]
fn asynchronous_decoding_by_default() {
    let p = TestPlatform::new();
    let mut app = App::new(p.clone(), fonts());
    p.set_decoder(|b, _| {
        if b.is_empty() || b[0] == 0 {
            return None; // "broken"
        }
        Some(DecodedImage {
            width: b[0] as i32,
            height: 1,
            pixels: vec![255; b[0] as usize * 4],
        })
    });
    let order = Rc::new(RefCell::new(Vec::<i32>::new()));
    let first = Rc::new(RefCell::new(None::<DecodedImage>));
    let (o, f) = (order.clone(), first.clone());
    app.decode_image_async(&[2], 0, move |d, _| {
        *f.borrow_mut() = d;
        o.borrow_mut().push(2);
    });
    let o = order.clone();
    app.decode_image_async(&[3], 0, move |d, _| {
        o.borrow_mut().push(d.map_or(-1, |d| d.width))
    });
    assert!(first.borrow().is_none()); // never inside the call
    assert!(order.borrow().is_empty());
    p.run_until_parked(&mut app);
    assert_eq!(first.borrow().as_ref().map(|d| d.width), Some(2));
    assert_eq!(*order.borrow(), [2, 3]);
    // Bytes it cannot read: none reaches `done`.
    let reached = Rc::new(Cell::new(false));
    let broken = Rc::new(RefCell::new(Some(DecodedImage::default())));
    let (r, b) = (reached.clone(), broken.clone());
    app.decode_image_async(&[0], 0, move |d, _| {
        r.set(true);
        *b.borrow_mut() = d;
    });
    p.run_until_parked(&mut app);
    assert!(reached.get());
    assert!(broken.borrow().is_none());
}

#[test]
fn the_test_platforms_picker() {
    let p = TestPlatform::new();
    let mut app = App::new(p.clone(), fonts());
    let chosen = Rc::new(RefCell::new(None::<Vec<String>>));
    let folder = FilePickRequest {
        kind: FilePickKind::OpenFolder,
        title: "Wybierz notatnik".into(),
        ..Default::default()
    };
    let c = chosen.clone();
    assert!(app.pick_files(&folder, move |v, _| *c.borrow_mut() = Some(v)));
    let last = p.last_pick().expect("asked");
    assert_eq!(last.kind, FilePickKind::OpenFolder);
    assert_eq!(last.title, "Wybierz notatnik");
    // The answer comes later, on the main thread (a posted task), never inside the call.
    p.answer_pick(vec![
        "content://com.android.externalstorage.documents/tree/primary%3ANotatki".into(),
    ]);
    assert!(chosen.borrow().is_none());
    p.run_until_parked(&mut app);
    assert_eq!(chosen.borrow().as_ref().map(Vec::len), Some(1));
    // Cancelled: an empty choice; a second answer reaches nobody.
    let c = chosen.clone();
    assert!(app.pick_files(&FilePickRequest::default(), move |v, _| {
        *c.borrow_mut() = Some(v)
    }));
    p.answer_pick(vec![]);
    p.answer_pick(vec!["/tmp/x".into()]);
    p.run_until_parked(&mut app);
    assert_eq!(chosen.borrow().as_deref(), Some(&[][..]));
    // No picker on this platform.
    p.set_file_picker(false);
    assert!(!app.pick_files(&FilePickRequest::default(), |_, _| {}));
    assert_eq!(app.pending_tasks(), 0);
}

/// The test platform's player on its virtual clock: its states told later on the main thread, the
/// position moved by the clock and the rate, the end at its duration, a seek and a pause.
#[test]
fn a_players_states_and_position() {
    use MediaState as S;
    let p = TestPlatform::new();
    let mut app = App::new(p.clone(), fonts());
    let player = Rc::new(RefCell::new(TestMediaPlayer::new(
        &p,
        s(10),
        Size {
            width: 1920.0,
            height: 1080.0,
        },
    )));
    let told = Rc::new(RefCell::new(Vec::<S>::new()));
    let (t, pl) = (told.clone(), Rc::downgrade(&player));
    let waker = app.waker(move |_| {
        if let Some(pl) = pl.upgrade() {
            t.borrow_mut().push(pl.borrow().state());
        }
    });
    player.borrow_mut().set_callbacks(MediaCallbacks {
        state_changed: Some(waker),
        frame_ready: None,
    });
    assert_eq!(player.borrow().state(), S::Loading);
    player.borrow_mut().play(); // (not before it is ready)
    assert_eq!(player.borrow().state(), S::Loading);
    player.borrow_mut().set_state(S::Ready, "");
    assert!(told.borrow().is_empty()); // later, never inside the call
    p.run_until_parked(&mut app);
    assert_eq!(*told.borrow(), [S::Ready]);
    assert_eq!(
        player.borrow().video_size(),
        Size {
            width: 1920.0,
            height: 1080.0
        }
    );
    player.borrow_mut().play();
    p.advance_clock(&mut app, s(2));
    assert_eq!(player.borrow().position(), Duration::from_millis(2000));
    player.borrow_mut().set_rate(2.0);
    p.advance_clock(&mut app, s(1));
    assert_eq!(player.borrow().position(), Duration::from_millis(4000));
    player.borrow_mut().pause();
    p.advance_clock(&mut app, s(5));
    assert_eq!(player.borrow().position(), Duration::from_millis(4000));
    player.borrow_mut().seek(s(8));
    player.borrow_mut().play();
    p.advance_clock(&mut app, s(1)); // 2 s of the file at 2×: its end
    p.run_until_parked(&mut app);
    assert_eq!(player.borrow().state(), S::Ended);
    assert_eq!(player.borrow().position(), Duration::from_millis(10000));
    assert_eq!(told.borrow().last(), Some(&S::Ended));
    player.borrow_mut().set_state(S::Failed, "cannot play");
    assert_eq!(player.borrow().error(), "cannot play");
}

/// Frames shared, not copied, and decoded only while a view wants them.
#[test]
fn frames_only_while_wanted() {
    let p = TestPlatform::new();
    let mut app = App::new(p.clone(), fonts());
    let mut player = TestMediaPlayer::new(
        &p,
        s(1),
        Size {
            width: 2.0,
            height: 1.0,
        },
    );
    let ready = Rc::new(Cell::new(0));
    let r = ready.clone();
    let waker = app.waker(move |_| r.set(r.get() + 1));
    player.set_callbacks(MediaCallbacks {
        state_changed: None,
        frame_ready: Some(waker),
    });
    let frame = Arc::new(DecodedImage {
        width: 2,
        height: 1,
        pixels: vec![200; 8],
    });
    player.push_frame(frame.clone());
    p.run_until_parked(&mut app);
    assert_eq!(ready.get(), 0);
    assert!(player.current_frame().is_none());
    player.set_frames_wanted(true);
    player.push_frame(frame.clone());
    // Two frames before the app ran: one wake.
    player.push_frame(frame.clone());
    p.run_until_parked(&mut app);
    assert_eq!(ready.get(), 1);
    assert!(Arc::ptr_eq(&player.current_frame().unwrap(), &frame)); // the same frame, no copy
}

/// Nothing is called back after the player is gone, a frame decoded just before included; the
/// wakers' closures go with it.
#[test]
fn nothing_after_the_player_is_gone() {
    let p = TestPlatform::new();
    let mut app = App::new(p.clone(), fonts());
    let calls = Rc::new(Cell::new(0));
    {
        let mut player = TestMediaPlayer::new(
            &p,
            s(1),
            Size {
                width: 1.0,
                height: 1.0,
            },
        );
        let (a, b) = (calls.clone(), calls.clone());
        let state_changed = app.waker(move |_| a.set(a.get() + 1));
        let frame_ready = app.waker(move |_| b.set(b.get() + 1));
        player.set_callbacks(MediaCallbacks {
            state_changed: Some(state_changed),
            frame_ready: Some(frame_ready),
        });
        player.set_frames_wanted(true);
        player.set_state(MediaState::Ready, "");
        player.play();
        player.push_frame(Arc::new(DecodedImage {
            width: 1,
            height: 1,
            pixels: vec![0, 0, 0, 255],
        }));
        assert_eq!(app.live_wakers(), 2);
    }
    p.run_until_parked(&mut app);
    p.advance_clock(&mut app, s(2));
    assert_eq!(calls.get(), 0);
    assert_eq!(app.live_wakers(), 0);
}

#[test]
fn the_test_platforms_players_and_probe() {
    let p = TestPlatform::new();
    let mut app = App::new(p.clone(), fonts());
    let weak = Rc::downgrade(&p);
    p.set_media_players(move |source| {
        let p = weak.upgrade()?;
        source.ends_with(".mp3").then(|| {
            Box::new(TestMediaPlayer::new(&p, s(180), Size::default())) as Box<dyn MediaPlayer>
        })
    });
    assert!(app.open_media("Nagrania/notatka głosowa.mp3").is_some());
    assert!(app.open_media("dokument.pdf").is_none());
    p.set_media_probe(|_| {
        Some(MediaInfo {
            duration: Duration::from_millis(90_000),
            has_video: true,
            size: Size {
                width: 1280.0,
                height: 720.0,
            },
            poster: None,
        })
    });
    let info = Rc::new(RefCell::new(None::<MediaInfo>));
    let i = info.clone();
    assert!(app.probe_media("film.mp4", move |v, _| *i.borrow_mut() = v));
    assert!(info.borrow().is_none());
    p.run_until_parked(&mut app);
    let info = info.borrow().clone().expect("probed");
    assert!(info.has_video);
    assert_eq!(
        info.size,
        Size {
            width: 1280.0,
            height: 720.0
        }
    );
}

/// tst_atrament_ui's imageFit: where a picture goes in its box for each fit.
#[test]
fn image_fit() {
    use atrament_base::Rect;
    let r = Rect::from_xywh;
    let b = r(0.0, 0.0, 100.0, 50.0);
    let sz = |w, h| Size {
        width: w,
        height: h,
    };
    assert_eq!(
        Img::fit_rect(sz(200.0, 200.0), b, ObjectFit::Contain),
        r(25.0, 0.0, 50.0, 50.0)
    );
    assert_eq!(
        Img::fit_rect(sz(200.0, 200.0), b, ObjectFit::Cover),
        r(0.0, -25.0, 100.0, 100.0)
    );
    assert_eq!(
        Img::fit_rect(sz(20.0, 10.0), b, ObjectFit::ScaleDown),
        r(40.0, 20.0, 20.0, 10.0)
    );
    assert_eq!(Img::fit_rect(sz(20.0, 10.0), b, ObjectFit::Fill), b);
}

/// An `Img` in a view: its own size without one given, the other side from its aspect ratio, its
/// pixels in the frame (covered, cropped to its rounded box), its alt text a screen reader's.
struct Pictures {
    image: Arc<atrament_scene::ImageData>,
}

impl Render for Pictures {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_row()
            .items_start()
            .child(img(Some(self.image.clone())).alt("Zdjęcie: żółta łódź"))
            .child(img(Some(self.image.clone())).w(40.0))
            .child(
                img(Some(self.image.clone()))
                    .w(30.0)
                    .h(30.0)
                    .object_fit(ObjectFit::Cover),
            )
            .child(img(None).w(10.0).h(10.0))
    }
}

#[test]
fn pictures_in_a_frame() {
    // 20 × 10: the left half red, the right half blue.
    let decoded = DecodedImage {
        width: 20,
        height: 10,
        pixels: (0..200)
            .flat_map(|i| {
                if i % 20 < 10 {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 255, 255]
                }
            })
            .collect(),
    };
    let mut h = Harness::new();
    let view = h.app.new_entity(|_| Pictures {
        image: decoded.to_image_data(),
    });
    let tw = h.open(&view, 200.0, 100.0);
    // Its own size at (0, 0): red at the left, blue at the right.
    assert!(near(tw.pixel(2, 5), RED));
    assert!(near(tw.pixel(17, 5), BLUE));
    // 40 wide: 20 high, at x 20.
    assert!(near(tw.pixel(22, 18), RED));
    assert!(near(tw.pixel(58, 18), BLUE));
    assert!(near(tw.pixel(40, 22), WHITE));
    // Covered 30 × 30 at x 60: the picture 60 × 30 centred, its middle third shown.
    assert!(near(tw.pixel(62, 25), RED));
    assert!(near(tw.pixel(88, 25), BLUE));
    assert!(near(tw.pixel(92, 5), WHITE));
    // The alt text reaches the tree; a picture without one is decoration.
    h.with_window(&tw, |w, _| w.set_accessibility_enabled(true));
    tw.draw(&mut h.app);
    let dump = h.window(&tw).accessibility_tree().dump();
    assert!(dump.contains("image \"Zdjęcie: żółta łódź\""), "{dump}");
    assert_eq!(dump.matches("image").count(), 1, "{dump}");
}

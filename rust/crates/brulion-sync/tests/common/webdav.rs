//! What the WebDAV client's tests share: a monotonic clock moved by hand, `await` of an
//! asynchronous operation on the test loop, and a client over the fake server (`Setup`).
#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use brulion_sync::remote::Callback;
use brulion_sync::request::NowMs;
use brulion_sync::webdavclient::WebDavClient;

use super::engine::{EventLoop, FOLDER};
use super::fakeserver::{FakeOptions, FakeWebDavServer};

/// A monotonic clock (ms) moved by hand.
#[derive(Clone, Default)]
pub struct Mono(pub Rc<Cell<i64>>);

impl std::fmt::Debug for Mono {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Mono({})", self.0.get())
    }
}

impl Mono {
    pub fn advance(&self, ms: i64) {
        self.0.set(self.0.get() + ms);
    }

    pub fn now_fn(&self) -> NowMs {
        let cell = Rc::clone(&self.0);
        Rc::new(move || cell.get())
    }
}

/// Runs an asynchronous operation on the loop until its callback ran, and returns its result.
pub fn await_<T: 'static>(event_loop: &EventLoop, start: impl FnOnce(Callback<T>)) -> T {
    let slot: Rc<RefCell<Option<T>>> = Rc::new(RefCell::new(None));
    let put = Rc::clone(&slot);
    start(Box::new(move |result| {
        *put.borrow_mut() = Some(result);
    }));
    let ran = event_loop.run_until(|| slot.borrow().is_some());
    assert!(ran, "the operation never answered");
    let result = slot.borrow_mut().take();
    result.expect("the operation answered")
}

/// A client over `server` with `user` / `password` for the folder `folder` below the user root.
pub fn client_for(
    event_loop: &Rc<EventLoop>,
    server: &Rc<FakeWebDavServer>,
    mono: &Mono,
    folder: &str,
    user: &str,
    password: &str,
) -> WebDavClient {
    WebDavClient::new(
        &server.url(folder),
        user,
        password,
        Some(server.as_transport()),
        event_loop.post(),
        mono.now_fn(),
    )
}

/// A server with the folder "Notatki" and a client for it.
pub struct Setup {
    pub lp: Rc<EventLoop>,
    pub mono: Mono,
    pub server: Rc<FakeWebDavServer>,
    pub client: WebDavClient,
}

impl Setup {
    pub fn new() -> Self {
        Self::with(FakeOptions::default(), FOLDER)
    }

    pub fn with_options(options: FakeOptions) -> Self {
        Self::with(options, FOLDER)
    }

    pub fn with(options: FakeOptions, folder: &str) -> Self {
        let lp = EventLoop::new();
        let mono = Mono::default();
        let server = FakeWebDavServer::with_options(&lp, options);
        let client = client_for(
            &lp,
            &server,
            &mono,
            folder,
            &server.options.username.clone(),
            &server.options.password.clone(),
        );
        server.mkdir(folder);
        Self {
            lp,
            mono,
            server,
            client,
        }
    }

    /// Runs `start` on the loop and waits for its result.
    pub fn run<T: 'static>(&self, start: impl FnOnce(Callback<T>)) -> T {
        await_(&self.lp, start)
    }
}

impl Default for Setup {
    fn default() -> Self {
        Self::new()
    }
}
